//! Tmux 后端
//!
//! 使用 tmux 管理 teammate panes。
//! 每个 teammate 在独立的 tmux pane 中运行。
//!
//! 对标 CC:
//! - `utils/swarm/backends/TmuxBackend.ts`
//! - `utils/swarm/teammateLayoutManager.ts`

use async_trait::async_trait;
use tokio::process::Command;

use super::backend::{CreatePaneResult, PaneBackend, TeammateExecutor};
use super::detection;
use super::registry::*;
use super::types::*;

/// tmux 命令
const TMUX_COMMAND: &str = "tmux";

/// Tmux 后端
pub struct TmuxBackend {
    /// swarm session 名称
    session_name: String,
    /// swarm 窗口名称
    window_name: String,
    /// 已创建的 pane 数量
    pane_count: std::sync::atomic::AtomicUsize,
}

impl TmuxBackend {
    pub fn new() -> Self {
        Self {
            session_name: SWARM_SESSION_NAME.to_string(),
            window_name: SWARM_VIEW_WINDOW_NAME.to_string(),
            pane_count: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    /// 执行 tmux 命令
    async fn tmux_cmd(&self, args: &[&str]) -> Result<String, String> {
        let output = Command::new(TMUX_COMMAND)
            .args(args)
            .output()
            .await
            .map_err(|e| format!("Failed to execute tmux: {}", e))?;

        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            Err(format!("tmux command failed: {}", stderr))
        }
    }

    /// 使用外部 session socket 执行 tmux 命令
    async fn tmux_cmd_ext(&self, args: &[&str], use_external: bool) -> Result<String, String> {
        if use_external {
            let socket = format!("/tmp/{}", self.session_name);
            let mut full_args = vec!["-S", &socket];
            full_args.extend_from_slice(args);
            self.tmux_cmd(&full_args).await
        } else {
            self.tmux_cmd(args).await
        }
    }

    /// 检查 tmux session 是否存在
    async fn has_session(&self, session_name: &str) -> bool {
        self.tmux_cmd(&["has-session", "-t", session_name])
            .await
            .is_ok()
    }

    /// 创建 tmux session（如果不存在）
    async fn ensure_session(&self, session_name: &str) -> Result<(), String> {
        if !self.has_session(session_name).await {
            self.tmux_cmd(&["new-session", "-d", "-s", session_name])
                .await?;
        }
        Ok(())
    }
}

impl Default for TmuxBackend {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl PaneBackend for TmuxBackend {
    fn backend_type(&self) -> BackendType {
        BackendType::Tmux
    }

    fn display_name(&self) -> &str {
        "tmux"
    }

    fn supports_hide_show(&self) -> bool {
        true
    }

    async fn is_available(&self) -> bool {
        detection::is_tmux_available_async().await
    }

    async fn is_running_inside(&self) -> bool {
        detection::is_inside_tmux()
    }

    async fn create_teammate_pane(
        &self,
        name: &str,
        color: &str,
    ) -> Result<CreatePaneResult, String> {
        let inside_tmux = detection::is_inside_tmux();
        let count = self.pane_count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let is_first = count == 0;

        if inside_tmux {
            // 在现有 tmux session 中 split
            let pane_id = self
                .tmux_cmd(&[
                    "split-window",
                    "-h",
                    "-P",
                    "-F",
                    "#{pane_id}",
                ])
                .await?;

            // 设置标题
            let _ = self.set_pane_title(&pane_id, name, color, false).await;

            Ok(CreatePaneResult {
                pane_id,
                is_first_teammate: is_first,
            })
        } else {
            // 创建或使用外部 swarm session
            self.ensure_session(&self.session_name).await?;

            let pane_id = if is_first {
                // 第一个 teammate 使用 session 默认 pane
                let id = self
                    .tmux_cmd(&[
                        "list-panes",
                        "-t",
                        &self.session_name,
                        "-F",
                        "#{pane_id}",
                    ])
                    .await?;
                id.lines().next().unwrap_or("%0").to_string()
            } else {
                // 后续 teammate split 新 pane
                self.tmux_cmd(&[
                    "split-window",
                    "-t",
                    &self.session_name,
                    "-h",
                    "-P",
                    "-F",
                    "#{pane_id}",
                ])
                .await?
            };

            // 设置标题
            let _ = self
                .set_pane_title(&pane_id, name, color, !inside_tmux)
                .await;

            Ok(CreatePaneResult {
                pane_id,
                is_first_teammate: is_first,
            })
        }
    }

    async fn send_command_to_pane(
        &self,
        pane_id: &str,
        command: &str,
        use_external_session: bool,
    ) -> Result<(), String> {
        self.tmux_cmd_ext(
            &["send-keys", "-t", pane_id, command, "Enter"],
            use_external_session,
        )
        .await?;
        Ok(())
    }

    async fn set_pane_border_color(
        &self,
        pane_id: &str,
        color: &str,
        use_external_session: bool,
    ) -> Result<(), String> {
        // tmux 使用 select-pane -P 设置前景色
        let style = format!("fg={}", color);
        self.tmux_cmd_ext(
            &[
                "select-pane",
                "-t",
                pane_id,
                "-P",
                &style,
            ],
            use_external_session,
        )
        .await?;
        Ok(())
    }

    async fn set_pane_title(
        &self,
        pane_id: &str,
        name: &str,
        _color: &str,
        use_external_session: bool,
    ) -> Result<(), String> {
        self.tmux_cmd_ext(
            &["select-pane", "-t", pane_id, "-T", name],
            use_external_session,
        )
        .await?;
        Ok(())
    }

    async fn enable_pane_border_status(
        &self,
        window_target: Option<&str>,
        use_external_session: bool,
    ) -> Result<(), String> {
        let target = window_target.unwrap_or("");
        let args = if target.is_empty() {
            vec![
                "set-option",
                "pane-border-status",
                "top",
            ]
        } else {
            vec![
                "set-option",
                "-t",
                target,
                "pane-border-status",
                "top",
            ]
        };
        self.tmux_cmd_ext(
            &args.iter().map(|s| *s).collect::<Vec<_>>(),
            use_external_session,
        )
        .await?;
        Ok(())
    }

    async fn rebalance_panes(
        &self,
        window_target: &str,
        has_leader: bool,
    ) -> Result<(), String> {
        let layout = if has_leader {
            "main-vertical"
        } else {
            "tiled"
        };
        self.tmux_cmd(&[
            "select-layout",
            "-t",
            window_target,
            layout,
        ])
        .await?;
        Ok(())
    }

    async fn kill_pane(
        &self,
        pane_id: &str,
        use_external_session: bool,
    ) -> Result<bool, String> {
        self.tmux_cmd_ext(
            &["kill-pane", "-t", pane_id],
            use_external_session,
        )
        .await
        .map(|_| true)
        .or(Ok(false))
    }

    async fn hide_pane(
        &self,
        pane_id: &str,
        use_external_session: bool,
    ) -> Result<bool, String> {
        // break-pane 将 pane 分离到隐藏窗口
        self.tmux_cmd_ext(
            &["break-pane", "-d", "-t", pane_id],
            use_external_session,
        )
        .await
        .map(|_| true)
        .or(Ok(false))
    }

    async fn show_pane(
        &self,
        pane_id: &str,
        target_window_or_pane: &str,
        use_external_session: bool,
    ) -> Result<bool, String> {
        // join-pane 将 pane 合并回目标窗口
        self.tmux_cmd_ext(
            &[
                "join-pane",
                "-s",
                pane_id,
                "-t",
                target_window_or_pane,
                "-h",
            ],
            use_external_session,
        )
        .await
        .map(|_| true)
        .or(Ok(false))
    }
}

/// Tmux 后端的 TeammateExecutor 实现
///
/// 在 tmux pane 中启动 smartcode 进程作为 teammate。
pub struct TmuxTeammateExecutor {
    pane_backend: TmuxBackend,
}

impl TmuxTeammateExecutor {
    pub fn new() -> Self {
        Self {
            pane_backend: TmuxBackend::new(),
        }
    }
}

impl Default for TmuxTeammateExecutor {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl TeammateExecutor for TmuxTeammateExecutor {
    fn backend_type(&self) -> BackendType {
        BackendType::Tmux
    }

    async fn is_available(&self) -> bool {
        self.pane_backend.is_available().await
    }

    async fn spawn(&self, config: TeammateSpawnConfig) -> TeammateSpawnResult {
        let color = config.identity.color.as_deref().unwrap_or("default");

        // 创建 pane
        let pane_result = match self
            .pane_backend
            .create_teammate_pane(&config.identity.name, color)
            .await
        {
            Ok(r) => r,
            Err(e) => return TeammateSpawnResult::failure(e),
        };

        let agent_id = make_agent_id(&config.identity.name, &config.identity.team_name);

        // 构建启动命令
        let binary = std::env::current_exe()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| "smartcode".to_string());

        let cmd = format!(
            "cd {} && {} --agent-id {} --agent-name {} --team-name {}",
            shell_quote(&config.cwd),
            shell_quote(&binary),
            shell_quote(&agent_id),
            shell_quote(&config.identity.name),
            shell_quote(&config.identity.team_name),
        );

        // 发送命令到 pane
        let use_external = !detection::is_inside_tmux();
        if let Err(e) = self
            .pane_backend
            .send_command_to_pane(&pane_result.pane_id, &cmd, use_external)
            .await
        {
            return TeammateSpawnResult::failure(format!("Failed to send command to pane: {}", e));
        }

        TeammateSpawnResult::success(agent_id, Some(pane_result.pane_id), None)
    }

    async fn send_message(
        &self,
        agent_id: &str,
        message: TeammateMessage,
    ) -> Result<(), String> {
        let parts: Vec<&str> = agent_id.splitn(2, '@').collect();
        if parts.len() != 2 {
            return Err(format!("Invalid agent_id: {}", agent_id));
        }
        write_to_mailbox(parts[0], message, parts[1])
            .await
            .map_err(|e| e.to_string())
    }

    async fn terminate(&self, agent_id: &str, reason: Option<&str>) -> Result<bool, String> {
        let parts: Vec<&str> = agent_id.splitn(2, '@').collect();
        if parts.len() != 2 {
            return Err(format!("Invalid agent_id: {}", agent_id));
        }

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

        write_to_mailbox(parts[0], msg, parts[1])
            .await
            .map_err(|e| e.to_string())?;

        Ok(true)
    }

    async fn kill(&self, agent_id: &str) -> Result<bool, String> {
        // 需要从 TeamFile 获取 pane_id
        let parts: Vec<&str> = agent_id.splitn(2, '@').collect();
        if parts.len() != 2 {
            return Ok(false);
        }

        let team_name = parts[1];
        if let Some(team_file) = read_team_file_async(team_name).await {
            if let Some(member) = team_file.members.iter().find(|m| m.agent_id == agent_id) {
                if !member.tmux_pane_id.is_empty() {
                    let use_external = !detection::is_inside_tmux();
                    return self
                        .pane_backend
                        .kill_pane(&member.tmux_pane_id, use_external)
                        .await;
                }
            }
        }

        Ok(false)
    }

    async fn is_active(&self, agent_id: &str) -> bool {
        let parts: Vec<&str> = agent_id.splitn(2, '@').collect();
        if parts.len() != 2 {
            return false;
        }

        let team_name = parts[1];
        if let Some(team_file) = read_team_file_async(team_name).await {
            team_file
                .members
                .iter()
                .find(|m| m.agent_id == agent_id)
                .map(|m| m.is_active != Some(false))
                .unwrap_or(false)
        } else {
            false
        }
    }
}

/// 简易 shell 引号转义
fn shell_quote(s: &str) -> String {
    if s.contains(char::is_whitespace) || s.contains('\'') || s.contains('"') {
        format!("'{}'", s.replace('\'', "'\\''"))
    } else {
        s.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_shell_quote() {
        assert_eq!(shell_quote("hello"), "hello");
        assert_eq!(shell_quote("hello world"), "'hello world'");
        assert_eq!(shell_quote("/path/to/file"), "/path/to/file");
    }

    #[tokio::test]
    async fn test_tmux_backend_type() {
        let backend = TmuxBackend::new();
        assert_eq!(backend.backend_type(), BackendType::Tmux);
        assert_eq!(backend.display_name(), "tmux");
        assert!(backend.supports_hide_show());
    }

    #[tokio::test]
    async fn test_tmux_executor_type() {
        let executor = TmuxTeammateExecutor::new();
        assert_eq!(executor.backend_type(), BackendType::Tmux);
    }
}
