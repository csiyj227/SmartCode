//! In-Process 后端
//!
//! 在同一进程中使用 tokio task 运行 teammate。
//! 适用于没有 tmux/iTerm2 的环境。
//!
//! 对标 CC:
//! - `utils/swarm/spawnInProcess.ts`
//! - `utils/swarm/inProcessRunner.ts`

use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{Mutex, RwLock};

use async_trait::async_trait;

use super::backend::TeammateExecutor;
use super::registry::*;
use super::types::*;

/// In-process teammate 状态
#[derive(Debug)]
struct InProcessTeammateState {
    /// Agent ID
    agent_id: String,
    /// Agent 名称
    name: String,
    /// 中断信号发送端
    abort_tx: tokio::sync::watch::Sender<bool>,
    /// 是否仍在运行
    is_running: bool,
    /// JoinHandle（用于等待完成）
    join_handle: Option<tokio::task::JoinHandle<()>>,
}

/// In-Process 后端执行器
///
/// 每个 teammate 在独立的 tokio task 中运行。
/// 通过 `abort_tx` 通知 teammate 关闭。
pub struct InProcessBackend {
    /// 活跃 teammates 状态
    teammates: Arc<RwLock<HashMap<String, InProcessTeammateState>>>,
}

impl InProcessBackend {
    pub fn new() -> Self {
        Self {
            teammates: Arc::new(RwLock::new(HashMap::new())),
        }
    }
}

impl Default for InProcessBackend {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl TeammateExecutor for InProcessBackend {
    fn backend_type(&self) -> BackendType {
        BackendType::InProcess
    }

    async fn is_available(&self) -> bool {
        true // 始终可用
    }

    async fn spawn(&self, config: TeammateSpawnConfig) -> TeammateSpawnResult {
        let agent_id = make_agent_id(&config.identity.name, &config.identity.team_name);
        let task_id = format!("in-process-{}-{}", sanitize_name(&config.identity.name), now_millis());

        // 创建中断通道
        let (abort_tx, abort_rx) = tokio::sync::watch::channel(false);

        let name = config.identity.name.clone();
        let team_name = config.identity.team_name.clone();
        let prompt = config.prompt.clone();
        let agent_id_clone = agent_id.clone();
        let teammates = Arc::clone(&self.teammates);

        // 启动 teammate 的 agent 循环
        let join_handle = tokio::spawn(async move {
            run_in_process_teammate(
                agent_id_clone.clone(),
                name.clone(),
                team_name.clone(),
                prompt,
                abort_rx,
            )
            .await;

            // 标记为非运行
            if let Some(state) = teammates.write().await.get_mut(&agent_id_clone) {
                state.is_running = false;
            }
        });

        // 注册状态
        let state = InProcessTeammateState {
            agent_id: agent_id.clone(),
            name: config.identity.name.clone(),
            abort_tx,
            is_running: true,
            join_handle: Some(join_handle),
        };

        self.teammates
            .write()
            .await
            .insert(agent_id.clone(), state);

        TeammateSpawnResult::success(agent_id, None, Some(task_id))
    }

    async fn send_message(
        &self,
        agent_id: &str,
        message: TeammateMessage,
    ) -> Result<(), String> {
        // 解析 agent_id → (name, team_name)
        let parts: Vec<&str> = agent_id.splitn(2, '@').collect();
        if parts.len() != 2 {
            return Err(format!("Invalid agent_id format: {}", agent_id));
        }
        let (name, team_name) = (parts[0], parts[1]);

        write_to_mailbox(name, message, team_name)
            .await
            .map_err(|e| format!("Failed to write to mailbox: {}", e))
    }

    async fn terminate(&self, agent_id: &str, reason: Option<&str>) -> Result<bool, String> {
        let teammates = self.teammates.read().await;
        if let Some(state) = teammates.get(agent_id) {
            if !state.is_running {
                return Ok(false);
            }

            // 发送关闭请求到邮箱（优雅关闭）
            let parts: Vec<&str> = agent_id.splitn(2, '@').collect();
            if parts.len() == 2 {
                let shutdown_msg = serde_json::json!({
                    "type": "shutdown_request",
                    "from": TEAM_LEAD_NAME,
                    "reason": reason.unwrap_or("Teammate terminated"),
                    "request_id": format!("shutdown-{}", now_millis()),
                });

                let msg = TeammateMessage {
                    from: TEAM_LEAD_NAME.to_string(),
                    text: shutdown_msg.to_string(),
                    timestamp: now_millis(),
                    color: None,
                    summary: Some("shutdown request".to_string()),
                    read: false,
                };

                let _ = write_to_mailbox(parts[0], msg, parts[1]).await;
            }

            Ok(true)
        } else {
            Ok(false)
        }
    }

    async fn kill(&self, agent_id: &str) -> Result<bool, String> {
        let mut teammates = self.teammates.write().await;
        if let Some(state) = teammates.get_mut(agent_id) {
            if !state.is_running {
                teammates.remove(agent_id);
                return Ok(false);
            }

            // 发送中断信号
            let _ = state.abort_tx.send(true);
            state.is_running = false;

            // 等待 task 完成（带超时）
            if let Some(handle) = state.join_handle.take() {
                let _ = tokio::time::timeout(
                    tokio::time::Duration::from_secs(5),
                    handle,
                )
                .await;
            }

            teammates.remove(agent_id);
            Ok(true)
        } else {
            Ok(false)
        }
    }

    async fn is_active(&self, agent_id: &str) -> bool {
        self.teammates
            .read()
            .await
            .get(agent_id)
            .map(|s| s.is_running)
            .unwrap_or(false)
    }
}

/// 运行 in-process teammate 的主循环
///
/// 这是每个 teammate tokio task 的入口点。
/// 简化版本：轮询邮箱 → 处理消息 → 发送 idle 通知 → 重复
///
/// 完整版本会调用 agent_loop 执行真正的 LLM 对话，
/// 但这需要 AgentEngine 集成（在后续 Phase 中完成）。
async fn run_in_process_teammate(
    agent_id: String,
    name: String,
    team_name: String,
    initial_prompt: String,
    mut abort_rx: tokio::sync::watch::Receiver<bool>,
) {
    tracing::info!(
        "[in-process-teammate] Started {} ({})",
        name,
        agent_id
    );

    // 标记初始提示词已收到
    tracing::debug!(
        "[in-process-teammate] {} received initial prompt: {}...",
        name,
        &initial_prompt[..initial_prompt.len().min(50)]
    );

    let poll_interval = tokio::time::Duration::from_millis(MAILBOX_POLL_INTERVAL_MS);

    loop {
        // 检查中断
        if *abort_rx.borrow() {
            tracing::info!("[in-process-teammate] {} aborted", name);
            break;
        }

        // 轮询邮箱
        let messages = read_unread_messages(&name, &team_name).await;

        for msg in &messages {
            if is_shutdown_request(msg) {
                tracing::info!(
                    "[in-process-teammate] {} received shutdown request",
                    name
                );
                // 发送关闭确认
                let confirm = TeammateMessage {
                    from: name.clone(),
                    text: serde_json::json!({
                        "type": "shutdown_approved",
                        "from": name,
                    })
                    .to_string(),
                    timestamp: now_millis(),
                    color: None,
                    summary: Some("shutdown approved".to_string()),
                    read: false,
                };
                let _ = write_to_mailbox(TEAM_LEAD_NAME, confirm, &team_name).await;
                let _ = mark_all_as_read(&name, &team_name).await;
                return;
            }

            // 处理普通消息（TODO: 接入 agent_loop）
            tracing::debug!(
                "[in-process-teammate] {} received message from {}: {}...",
                name,
                msg.from,
                &msg.text[..msg.text.len().min(50)]
            );
        }

        if !messages.is_empty() {
            let _ = mark_all_as_read(&name, &team_name).await;
        }

        // 等待下一轮轮询
        tokio::select! {
            _ = tokio::time::sleep(poll_interval) => {}
            _ = abort_rx.changed() => {
                if *abort_rx.borrow() {
                    break;
                }
            }
        }
    }

    tracing::info!("[in-process-teammate] {} exiting", name);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_in_process_backend_available() {
        let backend = InProcessBackend::new();
        assert!(backend.is_available().await);
        assert_eq!(backend.backend_type(), BackendType::InProcess);
    }

    #[tokio::test]
    async fn test_in_process_not_active_unknown() {
        let backend = InProcessBackend::new();
        assert!(!backend.is_active("nonexistent@team").await);
    }

    #[tokio::test]
    async fn test_in_process_kill_unknown() {
        let backend = InProcessBackend::new();
        let result = backend.kill("nonexistent@team").await;
        assert!(result.is_ok());
        assert!(!result.unwrap());
    }
}
