//! Teammate Agent 逻辑
//!
//! Teammate 负责：
//! 1. 初始化身份（从 CLI 参数或 TeamFile 获取）
//! 2. 轮询邮箱接收任务和消息
//! 3. 执行任务（通过 agent loop）
//! 4. 完成后发送 idle 通知给 leader
//! 5. 等待下一个任务或关闭请求
//!
//! 对标 CC:
//! - `utils/swarm/inProcessRunner.ts` — teammate 运行循环
//! - `utils/teammateMailbox.ts` — 邮箱消息处理
//! - `utils/swarm/teammatePromptAddendum.ts` — teammate 系统提示词

use std::time::Duration;
use tokio::sync::mpsc;

use super::registry::*;
use super::types::*;

/// Teammate 轮询结果
#[derive(Debug, Clone)]
pub enum PollResult {
    /// 收到关闭请求
    ShutdownRequest {
        from: String,
        reason: Option<String>,
        request_id: String,
        original_message: String,
    },
    /// 收到新消息/任务
    NewMessage {
        from: String,
        text: String,
        color: Option<String>,
        summary: Option<String>,
    },
    /// 被中断（abort）
    Aborted,
}

/// Teammate 事件（从 Teammate 发送给调用者）
#[derive(Debug, Clone)]
pub enum TeammateEvent {
    /// 邮箱中有新消息
    MessageReceived {
        from: String,
        text: String,
    },
    /// 收到关闭请求
    ShutdownRequested {
        from: String,
        reason: Option<String>,
    },
    /// 任务完成，进入空闲
    BecameIdle {
        reason: IdleReason,
        summary: Option<String>,
    },
    /// 需要权限确认
    PermissionNeeded {
        tool_name: String,
        description: String,
    },
    /// 错误
    Error(String),
}

/// Teammate Agent 上下文
pub struct TeammateAgent {
    /// 身份信息
    pub identity: TeammateIdentity,
    /// 团队名
    pub team_name: String,
    /// 是否处于空闲状态
    pub is_idle: bool,
    /// 是否已请求关闭
    pub shutdown_requested: bool,
    /// 事件发送通道
    event_tx: mpsc::UnboundedSender<TeammateEvent>,
}

impl TeammateAgent {
    /// 创建 Teammate Agent
    pub fn new(
        identity: TeammateIdentity,
        event_tx: mpsc::UnboundedSender<TeammateEvent>,
    ) -> Self {
        let team_name = identity.team_name.clone();
        Self {
            identity,
            team_name,
            is_idle: false,
            shutdown_requested: false,
            event_tx,
        }
    }

    /// 获取 agent ID
    pub fn agent_id(&self) -> String {
        make_agent_id(&self.identity.name, &self.team_name)
    }

    /// 轮询邮箱等待消息或关闭请求
    ///
    /// 优先级：
    /// 1. 关闭请求（最高）
    /// 2. team-lead 消息
    /// 3. 其他 peer 消息
    /// 4. 任务列表中未认领的任务
    pub async fn poll_for_message(
        &self,
        abort: &tokio::sync::watch::Receiver<bool>,
    ) -> PollResult {
        let poll_interval = Duration::from_millis(MAILBOX_POLL_INTERVAL_MS);
        let mut poll_count = 0u64;

        loop {
            // 检查是否被中断
            if *abort.borrow() {
                return PollResult::Aborted;
            }

            // 首次轮询立即检查，后续等待间隔
            if poll_count > 0 {
                tokio::time::sleep(poll_interval).await;
            }
            poll_count += 1;

            if *abort.borrow() {
                return PollResult::Aborted;
            }

            // 读取所有邮箱消息
            let messages = read_mailbox(&self.identity.name, &self.team_name).await;

            // 扫描未读消息：优先关闭请求
            for (i, msg) in messages.iter().enumerate() {
                if msg.read {
                    continue;
                }

                if is_shutdown_request(msg) {
                    // 标记为已读
                    let _ =
                        mark_message_as_read(&self.identity.name, &self.team_name, i).await;

                    // 解析关闭请求
                    let parsed: serde_json::Value =
                        serde_json::from_str(&msg.text).unwrap_or_default();
                    let from = parsed
                        .get("from")
                        .and_then(|v| v.as_str())
                        .unwrap_or(TEAM_LEAD_NAME)
                        .to_string();
                    let reason = parsed
                        .get("reason")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    let request_id = parsed
                        .get("request_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();

                    return PollResult::ShutdownRequest {
                        from,
                        reason,
                        request_id,
                        original_message: msg.text.clone(),
                    };
                }
            }

            // 优先 team-lead 消息
            for (i, msg) in messages.iter().enumerate() {
                if msg.read {
                    continue;
                }
                if msg.from == TEAM_LEAD_NAME {
                    let _ =
                        mark_message_as_read(&self.identity.name, &self.team_name, i).await;
                    return PollResult::NewMessage {
                        from: msg.from.clone(),
                        text: msg.text.clone(),
                        color: msg.color.clone(),
                        summary: msg.summary.clone(),
                    };
                }
            }

            // 其他 peer 消息
            for (i, msg) in messages.iter().enumerate() {
                if msg.read {
                    continue;
                }
                let _ =
                    mark_message_as_read(&self.identity.name, &self.team_name, i).await;
                return PollResult::NewMessage {
                    from: msg.from.clone(),
                    text: msg.text.clone(),
                    color: msg.color.clone(),
                    summary: msg.summary.clone(),
                };
            }
        }
    }

    /// 发送空闲通知给 leader
    pub async fn send_idle_notification(
        &mut self,
        reason: IdleReason,
        summary: Option<&str>,
        task_id: Option<&str>,
        status: Option<&str>,
        failure_reason: Option<&str>,
    ) -> Result<(), String> {
        self.is_idle = true;

        let mut msg = create_idle_notification(reason, summary, task_id, status, failure_reason);
        msg.from = self.identity.name.clone();
        msg.color = self.identity.color.clone();

        write_to_mailbox(TEAM_LEAD_NAME, msg, &self.team_name)
            .await
            .map_err(|e| format!("Failed to send idle notification: {}", e))?;

        let _ = self.event_tx.send(TeammateEvent::BecameIdle {
            reason: IdleReason::Available,
            summary: summary.map(|s| s.to_string()),
        });

        Ok(())
    }

    /// 发送消息给另一个 teammate 或 leader
    pub async fn send_message(
        &self,
        recipient_name: &str,
        text: &str,
        summary: Option<&str>,
    ) -> Result<(), String> {
        let msg = TeammateMessage {
            from: self.identity.name.clone(),
            text: text.to_string(),
            timestamp: now_millis(),
            color: self.identity.color.clone(),
            summary: summary.map(|s| s.to_string()),
            read: false,
        };

        write_to_mailbox(recipient_name, msg, &self.team_name)
            .await
            .map_err(|e| format!("Failed to send message: {}", e))
    }

    /// 发送权限请求给 leader
    pub async fn request_permission(
        &self,
        tool_name: &str,
        tool_use_id: &str,
        input: &serde_json::Value,
        description: &str,
    ) -> Result<String, String> {
        let agent_id = self.agent_id();
        let request_id = format!("perm-{}-{}", sanitize_name(&self.identity.name), now_millis());

        let request = SwarmPermissionRequest {
            id: request_id.clone(),
            worker_id: agent_id,
            worker_name: self.identity.name.clone(),
            worker_color: self.identity.color.clone(),
            team_name: self.team_name.clone(),
            tool_name: tool_name.to_string(),
            tool_use_id: tool_use_id.to_string(),
            description: description.to_string(),
            input: input.clone(),
            status: PermissionRequestStatus::Pending,
            resolved_by: None,
            resolved_at: None,
            feedback: None,
            updated_input: None,
            created_at: now_millis(),
        };

        write_permission_request(&self.team_name, &request)
            .await
            .map_err(|e| format!("Failed to write permission request: {}", e))?;

        Ok(request_id)
    }

    /// 等待权限请求的响应（轮询 resolved 目录）
    pub async fn wait_for_permission_response(
        &self,
        request_id: &str,
        abort: &tokio::sync::watch::Receiver<bool>,
    ) -> Option<SwarmPermissionRequest> {
        let poll_interval = Duration::from_millis(MAILBOX_POLL_INTERVAL_MS);

        loop {
            if *abort.borrow() {
                return None;
            }

            if let Some(resolved) =
                check_permission_resolved(&self.team_name, request_id).await
            {
                return Some(resolved);
            }

            tokio::time::sleep(poll_interval).await;
        }
    }

    /// 标记为非空闲（开始工作时调用）
    pub fn start_working(&mut self) {
        self.is_idle = false;
    }
}

/// Teammate 系统提示词附加内容
///
/// 对标 CC: `utils/swarm/teammatePromptAddendum.ts`
pub const TEAMMATE_SYSTEM_PROMPT_ADDENDUM: &str = r#"
# Teammate Context

You are a teammate agent in a multi-agent swarm. You were spawned by a team lead to work on a specific task.

## Important Rules

1. **Focus on your assigned task.** Complete the task described in your initial prompt.
2. **Use SendMessage to communicate.** When you finish a task or need to report progress, use the SendMessage tool to send a message to the team lead or other teammates.
3. **Do not spawn new teammates.** Only the team lead can create new teammates.
4. **Respond to shutdown requests.** When you receive a shutdown request, finish your current work and exit gracefully.
5. **Report completion.** When your task is done, send a summary to the team lead with your results.
6. **Handle permission requests.** If a tool requires permission, the request will be forwarded to the team lead for approval.
"#;

/// 格式化消息为 XML 标签（用于注入到 agent 对话中）
///
/// 对标 CC: `formatAsTeammateMessage()` in `inProcessRunner.ts`
pub fn format_as_teammate_message(
    from: &str,
    content: &str,
    color: Option<&str>,
    summary: Option<&str>,
) -> String {
    let mut attrs = format!("teammate_id=\"{}\"", from);
    if let Some(c) = color {
        attrs.push_str(&format!(" color=\"{}\"", c));
    }
    if let Some(s) = summary {
        attrs.push_str(&format!(" summary=\"{}\"", s));
    }
    format!("<teammate-message {}>\n{}\n</teammate-message>", attrs, content)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_identity(name: &str) -> TeammateIdentity {
        TeammateIdentity {
            name: name.to_string(),
            team_name: "test-team".to_string(),
            color: Some("blue".to_string()),
            plan_mode_required: false,
            parent_session_id: None,
        }
    }

    #[test]
    fn test_agent_id() {
        let (tx, _rx) = mpsc::unbounded_channel();
        let agent = TeammateAgent::new(make_identity("researcher"), tx);
        assert_eq!(agent.agent_id(), "researcher@test-team");
    }

    #[test]
    fn test_format_teammate_message() {
        let msg = format_as_teammate_message("alice", "hello world", Some("blue"), Some("greeting"));
        assert!(msg.contains("teammate_id=\"alice\""));
        assert!(msg.contains("color=\"blue\""));
        assert!(msg.contains("summary=\"greeting\""));
        assert!(msg.contains("hello world"));
    }

    #[test]
    fn test_format_teammate_message_no_attrs() {
        let msg = format_as_teammate_message("bob", "hi", None, None);
        assert!(msg.contains("teammate_id=\"bob\""));
        assert!(!msg.contains("color="));
        assert!(msg.contains("hi"));
    }

    #[test]
    fn test_system_prompt_addendum() {
        assert!(TEAMMATE_SYSTEM_PROMPT_ADDENDUM.contains("Teammate Context"));
        assert!(TEAMMATE_SYSTEM_PROMPT_ADDENDUM.contains("SendMessage"));
    }

    #[tokio::test]
    async fn test_teammate_idle_state() {
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut agent = TeammateAgent::new(make_identity("tester"), tx);

        assert!(!agent.is_idle);
        agent.start_working();
        assert!(!agent.is_idle);
        // Note: send_idle_notification requires filesystem, skip in unit test
    }
}
