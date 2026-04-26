//! Leader Agent 逻辑
//!
//! Leader 负责：
//! 1. 创建团队（TeamFile）
//! 2. 分配任务给 teammates
//! 3. 轮询邮箱接收 idle 通知和权限请求
//! 4. 处理 teammate 关闭请求
//! 5. 聚合最终结果
//!
//! 对标 CC:
//! - `tools/TeamCreateTool/` — 创建团队
//! - `utils/swarm/inProcessRunner.ts` — leader 角色
//! - `hooks/useSwarmPermissionPoller.ts` — 权限轮询

use std::collections::HashMap;
use std::path::Path;
use tokio::sync::mpsc;

use super::backend::TeammateExecutor;
use super::registry::*;
use super::types::*;

/// Leader 事件（从 Leader 发送给调用者/TUI）
#[derive(Debug, Clone)]
pub enum LeaderEvent {
    /// 团队创建成功
    TeamCreated {
        team_name: String,
        lead_agent_id: String,
    },
    /// Teammate 已启动
    TeammateSpawned {
        agent_id: String,
        name: String,
        color: String,
    },
    /// Teammate 空闲（完成任务或失败）
    TeammateIdle {
        agent_id: String,
        reason: IdleReason,
        summary: Option<String>,
    },
    /// Teammate 关闭
    TeammateShutdown {
        agent_id: String,
    },
    /// 权限请求需要处理
    PermissionRequest(SwarmPermissionRequest),
    /// 所有 teammates 完成
    AllTeammatesIdle,
    /// 错误
    Error(String),
}

/// Leader Agent
pub struct LeaderAgent {
    /// 团队注册表
    pub registry: TeammateRegistry,
    /// 事件发送通道
    event_tx: mpsc::UnboundedSender<LeaderEvent>,
    /// 后端执行器
    executor: Box<dyn TeammateExecutor>,
}

impl LeaderAgent {
    /// 创建新的 Leader Agent
    pub fn new(
        executor: Box<dyn TeammateExecutor>,
        event_tx: mpsc::UnboundedSender<LeaderEvent>,
    ) -> Self {
        Self {
            registry: TeammateRegistry::new(),
            event_tx,
            executor,
        }
    }

    /// 创建团队
    pub async fn create_team(
        &mut self,
        team_name: &str,
        description: Option<&str>,
    ) -> Result<String, String> {
        if self.registry.is_in_team() {
            return Err(format!(
                "Already leading team \"{}\". A leader can only manage one team at a time.",
                self.registry.team_name().unwrap_or("unknown")
            ));
        }

        let lead_agent_id = make_agent_id(TEAM_LEAD_NAME, team_name);
        let team_file = TeamFile::new(team_name, &lead_agent_id, description);
        let team_file_path = get_team_file_path(team_name);

        write_team_file_async(team_name, &team_file)
            .await
            .map_err(|e| format!("Failed to write team file: {}", e))?;

        self.registry
            .create_team(team_name, &lead_agent_id, &team_file_path);
        self.registry.register_team_for_cleanup(team_name);

        let _ = self.event_tx.send(LeaderEvent::TeamCreated {
            team_name: team_name.to_string(),
            lead_agent_id: lead_agent_id.clone(),
        });

        Ok(lead_agent_id)
    }

    /// 启动一个 teammate
    pub async fn spawn_teammate(
        &mut self,
        name: &str,
        prompt: &str,
        cwd: &str,
        model: Option<&str>,
        agent_type: Option<&str>,
        plan_mode_required: bool,
    ) -> Result<TeammateSpawnResult, String> {
        let team_name = self
            .registry
            .team_name()
            .ok_or_else(|| "No team created. Call create_team first.".to_string())?
            .to_string();

        if self.registry.is_full() {
            return Err(format!(
                "Maximum number of teammates ({}) reached.",
                MAX_TEAMMATES
            ));
        }

        // 生成唯一名称
        let unique_name = self.registry.generate_unique_name(name);
        let sanitized_name = sanitize_name(&unique_name);
        let agent_id = make_agent_id(&sanitized_name, &team_name);
        let color = self.registry.assign_color();

        let config = TeammateSpawnConfig {
            identity: TeammateIdentity {
                name: sanitized_name.clone(),
                team_name: team_name.clone(),
                color: Some(color.clone()),
                plan_mode_required,
                parent_session_id: None,
            },
            prompt: prompt.to_string(),
            cwd: cwd.to_string(),
            model: model.map(|s| s.to_string()),
            agent_type: agent_type.map(|s| s.to_string()),
            system_prompt: None,
            worktree_path: None,
        };

        let result = self.executor.spawn(config).await;

        if result.success {
            // 注册到内存状态
            let state = TeammateState {
                name: sanitized_name.clone(),
                agent_type: agent_type.map(|s| s.to_string()),
                color: Some(color.clone()),
                pane_id: result.pane_id.clone(),
                cwd: cwd.to_string(),
                worktree_path: None,
                spawned_at: now_millis(),
                backend_type: self.executor.backend_type(),
            };
            self.registry.register_teammate(&agent_id, state);

            // 更新 TeamFile
            if let Some(mut team_file) = read_team_file_async(&team_name).await {
                let member = TeamMember {
                    agent_id: agent_id.clone(),
                    name: sanitized_name.clone(),
                    agent_type: agent_type.map(|s| s.to_string()),
                    model: model.map(|s| s.to_string()),
                    prompt: Some(prompt.to_string()),
                    color: Some(color.clone()),
                    plan_mode_required,
                    joined_at: now_millis(),
                    tmux_pane_id: result.pane_id.clone().unwrap_or_default(),
                    cwd: cwd.to_string(),
                    worktree_path: None,
                    session_id: None,
                    subscriptions: Vec::new(),
                    backend_type: Some(self.executor.backend_type()),
                    is_active: Some(true),
                    mode: None,
                };
                team_file.add_member(member);
                let _ = write_team_file_async(&team_name, &team_file).await;
            }

            // 发送初始提示词到 teammate 邮箱
            let initial_msg = TeammateMessage {
                from: TEAM_LEAD_NAME.to_string(),
                text: prompt.to_string(),
                timestamp: now_millis(),
                color: None,
                summary: Some("initial task assignment".to_string()),
                read: false,
            };
            let _ = write_to_mailbox(&sanitized_name, initial_msg, &team_name).await;

            let _ = self.event_tx.send(LeaderEvent::TeammateSpawned {
                agent_id: agent_id.clone(),
                name: sanitized_name,
                color,
            });
        }

        Ok(result)
    }

    /// 发送消息给 teammate
    pub async fn send_message_to_teammate(
        &self,
        recipient_name: &str,
        text: &str,
    ) -> Result<(), String> {
        let team_name = self
            .registry
            .team_name()
            .ok_or_else(|| "No team".to_string())?;

        let msg = TeammateMessage {
            from: TEAM_LEAD_NAME.to_string(),
            text: text.to_string(),
            timestamp: now_millis(),
            color: None,
            summary: None,
            read: false,
        };

        write_to_mailbox(recipient_name, msg, team_name)
            .await
            .map_err(|e| format!("Failed to write to mailbox: {}", e))
    }

    /// 轮询邮箱检查 idle 通知和权限请求
    ///
    /// 应在后台 tokio task 中定期调用
    pub async fn poll_mailbox(&self) -> Vec<LeaderEvent> {
        let mut events = Vec::new();

        let team_name = match self.registry.team_name() {
            Some(t) => t.to_string(),
            None => return events,
        };

        // 读取 leader 邮箱
        let messages = read_unread_messages(TEAM_LEAD_NAME, &team_name).await;

        for msg in messages {
            if is_idle_notification(&msg) {
                // 解析 idle 通知
                if let Ok(notification) =
                    serde_json::from_str::<serde_json::Value>(&msg.text)
                {
                    let reason = notification
                        .get("data")
                        .and_then(|d| d.get("idle_reason"))
                        .and_then(|r| r.as_str())
                        .map(|r| match r {
                            "interrupted" => IdleReason::Interrupted,
                            "failed" => IdleReason::Failed,
                            _ => IdleReason::Available,
                        })
                        .unwrap_or(IdleReason::Available);

                    let summary = notification
                        .get("data")
                        .and_then(|d| d.get("summary"))
                        .and_then(|s| s.as_str())
                        .map(|s| s.to_string());

                    let agent_id = make_agent_id(&msg.from, &team_name);
                    events.push(LeaderEvent::TeammateIdle {
                        agent_id,
                        reason,
                        summary,
                    });
                }
            } else if is_shutdown_request(&msg) {
                let agent_id = make_agent_id(&msg.from, &team_name);
                events.push(LeaderEvent::TeammateShutdown { agent_id });
            }
        }

        // 标记已读
        let _ = mark_all_as_read(TEAM_LEAD_NAME, &team_name).await;

        // 检查权限请求
        let pending = read_pending_permissions(&team_name).await;
        for req in pending {
            events.push(LeaderEvent::PermissionRequest(req));
        }

        // 检查是否所有 teammates 都已 idle
        // （此处简化：如果邮箱中有 idle 通知且没有活跃 teammates，发送 AllIdle）
        if !events.is_empty() {
            let all_idle = events.iter().all(|e| matches!(e, LeaderEvent::TeammateIdle { .. }));
            if all_idle && events.len() == self.registry.teammate_count() {
                events.push(LeaderEvent::AllTeammatesIdle);
            }
        }

        events
    }

    /// 解决权限请求
    pub async fn resolve_permission(
        &self,
        request_id: &str,
        approved: bool,
        feedback: Option<&str>,
    ) -> Result<(), String> {
        let team_name = self
            .registry
            .team_name()
            .ok_or_else(|| "No team".to_string())?;

        resolve_permission_request(team_name, request_id, approved, feedback)
            .await
            .map_err(|e| format!("Failed to resolve permission: {}", e))
    }

    /// 发送关闭请求给 teammate
    pub async fn request_teammate_shutdown(
        &self,
        agent_name: &str,
        reason: Option<&str>,
    ) -> Result<(), String> {
        let team_name = self
            .registry
            .team_name()
            .ok_or_else(|| "No team".to_string())?;

        let shutdown_msg = serde_json::json!({
            "type": "shutdown_request",
            "from": TEAM_LEAD_NAME,
            "reason": reason.unwrap_or("Team is being disbanded"),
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

        write_to_mailbox(agent_name, msg, team_name)
            .await
            .map_err(|e| format!("Failed to send shutdown request: {}", e))
    }

    /// 关闭所有 teammates 并清理团队
    pub async fn shutdown_team(&mut self) -> Result<(), String> {
        let team_name = match self.registry.team_name() {
            Some(t) => t.to_string(),
            None => return Ok(()),
        };

        // 发送关闭请求给所有 teammates
        let teammate_ids = self.registry.teammate_ids();
        for agent_id in &teammate_ids {
            if let Some(state) = self.registry.get_teammate(agent_id) {
                let _ = self
                    .request_teammate_shutdown(&state.name, Some("Team shutdown"))
                    .await;
            }
        }

        // 强制终止所有 teammates
        for agent_id in &teammate_ids {
            let _ = self.executor.kill(agent_id).await;
            self.registry.unregister_teammate(agent_id);
        }

        // 清理团队目录
        let _ = cleanup_team_directories(&team_name).await;

        self.registry.reset();

        Ok(())
    }

    /// 获取团队状态摘要
    pub fn team_summary(&self) -> Option<TeamSummary> {
        let team_name = self.registry.team_name()?;
        Some(TeamSummary {
            team_name: team_name.to_string(),
            lead_agent_id: self
                .registry
                .context
                .lead_agent_id
                .clone()
                .unwrap_or_default(),
            teammate_count: self.registry.teammate_count(),
            teammates: self
                .registry
                .context
                .teammates
                .iter()
                .map(|(id, state)| TeammateInfo {
                    agent_id: id.clone(),
                    name: state.name.clone(),
                    color: state.color.clone(),
                    backend_type: state.backend_type,
                    cwd: state.cwd.clone(),
                })
                .collect(),
        })
    }
}

/// 团队状态摘要
#[derive(Debug, Clone)]
pub struct TeamSummary {
    pub team_name: String,
    pub lead_agent_id: String,
    pub teammate_count: usize,
    pub teammates: Vec<TeammateInfo>,
}

/// Teammate 信息摘要
#[derive(Debug, Clone)]
pub struct TeammateInfo {
    pub agent_id: String,
    pub name: String,
    pub color: Option<String>,
    pub backend_type: BackendType,
    pub cwd: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::swarm::backend::TeammateExecutor;
    use async_trait::async_trait;

    /// Mock executor for testing
    struct MockExecutor;

    #[async_trait]
    impl TeammateExecutor for MockExecutor {
        fn backend_type(&self) -> BackendType {
            BackendType::InProcess
        }

        async fn is_available(&self) -> bool {
            true
        }

        async fn spawn(&self, config: TeammateSpawnConfig) -> TeammateSpawnResult {
            let agent_id = make_agent_id(&config.identity.name, &config.identity.team_name);
            TeammateSpawnResult::success(agent_id, None, Some("mock-task-1".to_string()))
        }

        async fn send_message(
            &self,
            _agent_id: &str,
            _message: TeammateMessage,
        ) -> Result<(), String> {
            Ok(())
        }

        async fn terminate(&self, _agent_id: &str, _reason: Option<&str>) -> Result<bool, String> {
            Ok(true)
        }

        async fn kill(&self, _agent_id: &str) -> Result<bool, String> {
            Ok(true)
        }

        async fn is_active(&self, _agent_id: &str) -> bool {
            false
        }
    }

    #[tokio::test]
    async fn test_leader_create_team() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut leader = LeaderAgent::new(Box::new(MockExecutor), tx);

        let result = leader.create_team("test-team", Some("A test")).await;
        assert!(result.is_ok());
        assert!(leader.registry.is_leader());
        assert_eq!(leader.registry.team_name(), Some("test-team"));

        // 应收到 TeamCreated 事件
        let event = rx.try_recv().unwrap();
        assert!(matches!(event, LeaderEvent::TeamCreated { .. }));

        // 不能重复创建
        let result2 = leader.create_team("another-team", None).await;
        assert!(result2.is_err());
    }

    #[test]
    fn test_team_summary_none_before_create() {
        let (tx, _rx) = mpsc::unbounded_channel();
        let leader = LeaderAgent::new(Box::new(MockExecutor), tx);
        assert!(leader.team_summary().is_none());
    }
}
