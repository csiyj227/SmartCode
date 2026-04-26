use async_trait::async_trait;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::Duration;

use crate::agent::context::ToolUseContext;
use crate::hooks::events::HookEvent;
use crate::hooks::executor::HookExecutor;
use crate::tools::r#trait::Tool;
use crate::tools::result::ToolResult;

use super::background::BackgroundManager;
use super::session::SessionPool;

/// 对路径进行 shell 转义
fn shell_escape(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Bash 命令执行工具
///
/// 支持两种执行模式：
/// - **持久会话模式**（默认）：通过 `SessionPool` 维护长生命周期的 bash -l
///   子进程，命令间保持 cwd 和环境变量。
/// - **后台执行模式**：通过 `BackgroundManager` 在后台运行，返回 task_id。
///
/// 还包含：超时控制、大输出截断、安全检查、Hook 集成。
pub struct BashTool {
    /// 持久 Shell 会话池
    session_pool: SessionPool,
    /// 后台任务管理器
    background_manager: BackgroundManager,
}

/// 默认超时时间：2 分钟
const DEFAULT_TIMEOUT_MS: u64 = 120_000;
/// 最大超时时间：10 分钟
const MAX_TIMEOUT_MS: u64 = 600_000;
/// 大输出阈值
const MAX_OUTPUT_CHARS: usize = 30_000;

impl BashTool {
    pub fn new() -> Self {
        Self {
            session_pool: SessionPool::new(3),
            background_manager: BackgroundManager::global().clone(),
        }
    }

    /// 获取后台管理器引用（用于外部查询任务状态）
    pub fn background_manager(&self) -> &BackgroundManager {
        &self.background_manager
    }

    /// 获取会话池引用
    pub fn session_pool(&self) -> &SessionPool {
        &self.session_pool
    }

    /// 关闭所有会话
    pub async fn shutdown(&self) {
        self.session_pool.shutdown().await;
    }

    /// 截断大输出，保留首尾，中间省略
    fn truncate_large_output(text: &str, max_chars: usize) -> (String, Option<String>) {
        if text.len() <= max_chars {
            return (text.to_string(), None);
        }

        // 写入完整输出到临时文件
        let output_file = format!(
            "/tmp/smartcode-output-{}.txt",
            &uuid::Uuid::new_v4().to_string()[..8]
        );

        let lines: Vec<&str> = text.lines().collect();
        let total_lines = lines.len();
        let head_lines = 100;
        let tail_lines = 50;

        let truncated = if total_lines > head_lines + tail_lines {
            let head: String = lines[..head_lines].join("\n");
            let tail: String = lines[total_lines - tail_lines..].join("\n");
            format!(
                "{}\n\n... [{} 行已省略，共 {} 行 / {} 字符] ...\n\n{}\n\n完整输出: {}",
                head,
                total_lines - head_lines - tail_lines,
                total_lines,
                text.len(),
                tail,
                output_file
            )
        } else {
            let cut = &text[..max_chars];
            format!(
                "{}\n\n... [输出已截断，共 {} 字符]\n完整输出: {}",
                cut,
                text.len(),
                output_file
            )
        };

        (truncated, Some(output_file))
    }
}

impl Default for BashTool {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Tool for BashTool {
    fn name(&self) -> &str { "Bash" }

    fn description(&self) -> &str {
        "在持久 Shell 会话中执行 bash 命令，命令间保持工作目录和环境变量。"
    }

    fn prompt(&self) -> String {
        r#"Executes a given bash command and returns its output.

The working directory persists between commands, but shell state does not. The shell environment is initialized from the user's profile (bash or zsh).

IMPORTANT: Avoid using this tool to run `find`, `grep`, `cat`, `head`, `tail`, `sed`, `awk`, or `echo` commands, unless explicitly instructed or after you have verified that a dedicated tool cannot accomplish your task. Instead, use the appropriate dedicated tool as this will provide a much better experience for the user:

 - File search: Use Glob (NOT find or ls)
 - Content search: Use Grep (NOT grep or rg)
 - Read files: Use Read (NOT cat/head/tail)
 - Edit files: Use Edit (NOT sed/awk)
 - Write files: Use Write (NOT echo >/cat <<EOF)
 - Communication: Output text directly (NOT echo/printf)
While the Bash tool can do similar things, it's better to use the built-in tools as they provide a better user experience and make it easier to review tool calls and give permission.

# Instructions
 - If your command will create new directories or files, first use this tool to run `ls` to verify the parent directory exists and is the correct location.
 - Always quote file paths that contain spaces with double quotes in your command (e.g., cd "path with spaces/file.txt")
 - Try to maintain your current working directory throughout the session by using absolute paths and avoiding usage of `cd`. You may use `cd` if the User explicitly requests it.
 - You may specify an optional timeout in milliseconds (up to 600000ms / 10 minutes). By default, your command will timeout after 120000ms (2 minutes).
 - You can use the `run_in_background` parameter to run the command in the background.
 - Write a clear, concise description of what your command does. For simple commands, keep it brief (5-10 words). For complex commands (piped commands, obscure flags, or anything hard to understand at a glance), include enough context so that the user can understand what your command will do.
 - When issuing multiple commands:
  - If the commands are independent and can run in parallel, make multiple Bash tool calls in a single message.
  - If the commands depend on each other and must run sequentially, use a single Bash call with '&&' to chain them together.
  - Use ';' only when you need to run commands sequentially but don't care if earlier commands fail.
  - DO NOT use newlines to separate commands (newlines are ok in quoted strings).
 - For git commands:
  - Prefer to create a new commit rather than amending an existing commit.
  - Before running destructive operations (e.g., git reset --hard, git push --force), consider safer alternatives.
  - Never skip hooks (--no-verify) or bypass signing unless the user has explicitly asked for it."#.to_string()
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "command": {
                    "type": "string",
                    "description": "要执行的 bash 命令"
                },
                "description": {
                    "type": "string",
                    "description": "命令用途的简短描述（对于简单命令保持简短，对于复杂命令提供足够上下文）"
                },
                "timeout": {
                    "type": "integer",
                    "description": "超时时间（毫秒），最大 600000"
                },
                "run_in_background": {
                    "type": "boolean",
                    "description": "是否在后台执行（不阻塞当前操作），后台任务完成后会收到通知"
                },
                "dangerouslyDisableSandbox": {
                    "type": "boolean",
                    "description": "禁用沙箱模式（危险操作，需要明确授权）"
                }
            },
            "required": ["command"]
        })
    }

    fn max_result_size_chars(&self) -> usize { MAX_OUTPUT_CHARS }

    fn is_read_only(&self, _input: &Value) -> bool { false }

    fn is_concurrency_safe(&self, _input: &Value) -> bool { false }

    async fn validate_input(
        &self,
        input: &Value,
        _context: &ToolUseContext,
    ) -> anyhow::Result<()> {
        let command = input.get("command")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if command.trim().is_empty() {
            anyhow::bail!("'command' field is required and cannot be empty");
        }
        if command.len() > 1_000_000 {
            anyhow::bail!("command exceeds maximum length (1MB)");
        }
        Ok(())
    }

    async fn call(&self, input: Value, context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let command = input["command"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("缺少 'command' 字段"))?;

        // 解析 dangerouslyDisableSandbox 参数
        let disable_sandbox = input["dangerouslyDisableSandbox"].as_bool().unwrap_or(false);

        // 安全检查（已知安全命令走快速路径）
        if !super::security::SecurityChain::is_known_safe(command) {
            if let Err(violation) = super::security::SecurityChain::validate(command) {
                return Ok(ToolResult::error(format!(
                    "安全检查未通过: {}",
                    violation
                )));
            }

            // 对需要确认的命令，附加风险警告
            let risk = super::security::SecurityChain::classify(command);
            if risk == super::security::CommandRiskLevel::NeedsConfirmation {
                tracing::warn!("命令被标记为需要确认: {}", command);
                // 权限系统会在外层处理确认逻辑
            }
        }

        // ── 后台执行模式 ──
        let run_in_background = input["run_in_background"].as_bool().unwrap_or(false);
        if run_in_background {
            let description = input["description"].as_str().map(String::from);
            let task_id = self
                .background_manager
                .spawn(
                    command.to_string(),
                    description,
                    PathBuf::from(&context.cwd),
                )
                .await;

            let task = self.background_manager.status(&task_id).await.unwrap();
            return Ok(ToolResult::success(format!(
                "命令已在后台启动。\n  task_id: {}\n  输出文件: {}",
                task_id, task.output_path
            )));
        }

        // 解析超时时间
        let timeout_ms = input["timeout"]
            .as_u64()
            .unwrap_or(DEFAULT_TIMEOUT_MS)
            .min(MAX_TIMEOUT_MS);
        let timeout = Duration::from_millis(timeout_ms);

        // 触发 BeforeBashExec hook
        if let Some(ref hooks) = context.hooks {
            let blocked = HookExecutor::trigger(
                hooks,
                HookEvent::BeforeBashExec,
                &json!({ "command": command }),
            ).await;
            if blocked {
                return Ok(ToolResult::error("Hook 阻断: BeforeBashExec"));
            }
        }

        // ── 持久会话执行 ──
        let cwd = PathBuf::from(&context.cwd);
        let session_result = self.session_pool.acquire(&cwd).await;

        let (result_text, exit_code, success) = match session_result {
            Ok(session) => {
                // 使用持久会话执行
                match session.execute(command, timeout).await {
                    Ok(output) => {
                        let mut text = output.stdout;
                        if !output.stderr.is_empty() {
                            if !text.is_empty() {
                                text.push('\n');
                            }
                            text.push_str(&output.stderr);
                        }
                        (text, output.exit_code, output.exit_code == 0)
                    }
                    Err(e) => {
                        // 会话执行失败，降级到一次性子进程
                        match Self::fallback_execute_inner(command, &context.cwd, timeout, disable_sandbox).await {
                            Ok((text, code)) => (text, code, code == 0),
                            Err(e2) => {
                                return Ok(ToolResult::error(format!(
                                    "会话执行失败: {}\n降级执行也失败: {}",
                                    e, e2
                                )));
                            }
                        }
                    }
                }
            }
            Err(_) => {
                // 无法获取会话，降级到一次性子进程
                match Self::fallback_execute_inner(command, &context.cwd, timeout, disable_sandbox).await {
                    Ok((text, code)) => (text, code, code == 0),
                    Err(e) => {
                        return Ok(ToolResult::error(format!("命令执行失败: {}", e)));
                    }
                }
            }
        };

        // 大输出处理
        let mut final_text = result_text;
        let (truncated, output_file) =
            Self::truncate_large_output(&final_text, MAX_OUTPUT_CHARS);
        if let Some(ref path) = output_file {
            let _ = tokio::fs::write(path, &final_text).await;
            final_text = truncated;
        }

        // 触发 AfterBashExec hook
        if let Some(ref hooks) = context.hooks {
            let _ = HookExecutor::trigger(
                hooks,
                HookEvent::AfterBashExec,
                &json!({
                    "command": command,
                    "exit_code": exit_code,
                    "success": success,
                }),
            ).await;
        }

        if success {
            Ok(ToolResult::success(final_text))
        } else {
            Ok(ToolResult::error(format!(
                "退出码: {}\n{}",
                exit_code, final_text
            )))
        }
    }
}

impl BashTool {
    /// 降级执行：当持久会话不可用时，使用一次性子进程
    ///
    /// 如果沙箱可用且 `disable_sandbox` 为 false，命令将在 OS 级沙箱内执行。
    #[allow(dead_code)]
    async fn fallback_execute(
        command: &str,
        cwd: &str,
        timeout: Duration,
    ) -> anyhow::Result<(String, i32)> {
        Self::fallback_execute_inner(command, cwd, timeout, false).await
    }

    /// 降级执行（含沙箱控制）
    async fn fallback_execute_inner(
        command: &str,
        cwd: &str,
        timeout: Duration,
        disable_sandbox: bool,
    ) -> anyhow::Result<(String, i32)> {
        // 尝试沙箱化执行
        if !disable_sandbox && super::sandbox::SandboxConfig::should_sandbox(command) {
            let sandbox = super::sandbox::SandboxConfig::developer(cwd);
            // 沙箱执行：将 cwd 切换包含在命令中
            let sandboxed_cmd = format!("cd {} && {}", shell_escape(cwd), command);
            match tokio::time::timeout(
                timeout,
                sandbox.execute_sandboxed(&sandboxed_cmd),
            ).await {
                Ok(Ok(output)) => {
                    let stdout = String::from_utf8_lossy(&output.stdout);
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    let mut text = String::new();
                    if !stdout.is_empty() { text.push_str(&stdout); }
                    if !stderr.is_empty() {
                        if !text.is_empty() { text.push('\n'); }
                        text.push_str(&stderr);
                    }
                    let exit_code = output.status.code().unwrap_or(-1);
                    return Ok((text, exit_code));
                }
                Ok(Err(e)) => {
                    tracing::warn!("沙箱执行失败，降级为直接执行: {}", e);
                    // 降级到无沙箱执行
                }
                Err(_) => {
                    anyhow::bail!("命令超时");
                }
            }
        }

        // 直接执行（无沙箱或沙箱降级）
        let child = tokio::process::Command::new("bash")
            .arg("-c")
            .arg(command)
            .current_dir(cwd)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()?;

        let output = match tokio::time::timeout(timeout, child.wait_with_output()).await {
            Ok(Ok(output)) => output,
            Ok(Err(e)) => anyhow::bail!("命令执行失败: {}", e),
            Err(_) => anyhow::bail!("命令超时"),
        };

        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);

        let mut text = String::new();
        if !stdout.is_empty() {
            text.push_str(&stdout);
        }
        if !stderr.is_empty() {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(&stderr);
        }

        let exit_code = output.status.code().unwrap_or(-1);
        Ok((text, exit_code))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_truncate_small_output() {
        let text = "hello world";
        let (result, file) = BashTool::truncate_large_output(text, 1000);
        assert_eq!(result, text);
        assert!(file.is_none());
    }

    #[test]
    fn test_truncate_large_output() {
        let text = "x".repeat(50_000);
        let (result, file) = BashTool::truncate_large_output(&text, 30_000);
        assert!(result.len() < text.len());
        assert!(file.is_some());
        assert!(result.contains("输出已截断"));
    }

    #[test]
    fn test_truncate_many_lines() {
        let mut lines = Vec::new();
        for i in 0..500 {
            lines.push(format!("line {}", i));
        }
        let text = lines.join("\n");
        let (result, file) = BashTool::truncate_large_output(&text, 100);
        assert!(file.is_some());
        assert!(result.contains("行已省略"));
    }

    #[test]
    fn test_bash_tool_default() {
        let tool = BashTool::default();
        assert_eq!(tool.name(), "Bash");
        assert_eq!(tool.max_result_size_chars(), MAX_OUTPUT_CHARS);
    }

    #[test]
    fn test_input_schema() {
        let tool = BashTool::new();
        let schema = tool.input_schema();
        let required = schema["required"].as_array().unwrap();
        assert_eq!(required.len(), 1);
        assert_eq!(required[0], "command");
    }

    #[test]
    fn test_input_schema_has_sandbox_param() {
        let tool = BashTool::new();
        let schema = tool.input_schema();
        assert!(schema["properties"]["dangerouslyDisableSandbox"].is_object());
    }

    #[test]
    fn test_shell_escape() {
        assert_eq!(shell_escape("/tmp/test"), "'/tmp/test'");
        assert_eq!(shell_escape("it's"), "'it'\\''s'");
        assert_eq!(shell_escape("simple"), "'simple'");
    }

    #[tokio::test]
    async fn test_fallback_execute_basic() {
        let (text, code) = BashTool::fallback_execute_inner(
            "echo hello",
            "/tmp",
            Duration::from_secs(5),
            true, // disable sandbox for test
        ).await.unwrap();
        assert_eq!(code, 0);
        assert!(text.contains("hello"));
    }

    #[tokio::test]
    async fn test_fallback_execute_exit_code() {
        let (_, code) = BashTool::fallback_execute_inner(
            "exit 42",
            "/tmp",
            Duration::from_secs(5),
            true,
        ).await.unwrap();
        assert_eq!(code, 42);
    }
}
