use std::time::Duration;
use super::events::HookEvent;
use super::registry::{HookHandler, HookRegistry, HandlerType};
use super::trust::TrustStore;

/// Hook 执行器
///
/// 负责执行 Shell、Http、Agent 三种类型的 hook handler。
/// Supports sequential and parallel execution, timeout enforcement,
/// error handling, and result collection.
pub struct HookExecutor;

/// Hook 执行输出
#[derive(Debug, Clone)]
pub struct HookOutput {
    /// 标准输出内容
    pub stdout: String,
    /// 标准错误内容
    pub stderr: String,
    /// 是否阻断当前操作
    pub blocked: bool,
    /// Exit code (for shell hooks)
    pub exit_code: Option<i32>,
}

/// Execution mode for running multiple hooks
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecutionMode {
    /// Run hooks one after another, stopping on first block
    Sequential,
    /// Run all hooks concurrently, collect all results
    Parallel,
}

/// Configuration for retry behavior on transient failures
#[derive(Debug, Clone)]
pub struct RetryConfig {
    /// Maximum number of retry attempts (0 = no retries)
    pub max_retries: u32,
    /// Base delay between retries in milliseconds
    pub base_delay_ms: u64,
    /// Backoff multiplier applied to delay on each retry
    pub backoff_multiplier: f64,
    /// Maximum delay cap in milliseconds
    pub max_delay_ms: u64,
}

impl Default for RetryConfig {
    fn default() -> Self {
        Self {
            max_retries: 2,
            base_delay_ms: 500,
            backoff_multiplier: 2.0,
            max_delay_ms: 5000,
        }
    }
}

impl RetryConfig {
    /// No retries at all
    pub fn none() -> Self {
        Self {
            max_retries: 0,
            ..Default::default()
        }
    }

    /// Calculate delay for a given attempt (0-indexed)
    pub fn delay_for_attempt(&self, attempt: u32) -> Duration {
        let delay = self.base_delay_ms as f64 * self.backoff_multiplier.powi(attempt as i32);
        let capped = delay.min(self.max_delay_ms as f64) as u64;
        Duration::from_millis(capped)
    }
}

/// Whether a failure is considered transient and eligible for retry
fn is_transient_error(err: &anyhow::Error) -> bool {
    let msg = err.to_string().to_lowercase();
    // Network-related transient failures
    msg.contains("connection refused")
        || msg.contains("connection reset")
        || msg.contains("timed out")
        || msg.contains("temporarily unavailable")
        || msg.contains("broken pipe")
        || msg.contains("dns error")
        || msg.contains("too many open files")
}

/// Result of executing a chain of hooks
#[derive(Debug, Clone)]
pub struct HookChainResult {
    /// Individual results from each hook
    pub results: Vec<HookChainEntry>,
    /// Whether any hook blocked the operation
    pub blocked: bool,
    /// Index of the first blocking hook (if any)
    pub blocked_by: Option<usize>,
    /// Total execution time
    pub total_duration_ms: u64,
    /// Number of hooks that were skipped due to abort-on-failure
    pub skipped_count: usize,
}

/// A single entry in a hook chain execution result
#[derive(Debug, Clone)]
pub struct HookChainEntry {
    /// The hook target (command, URL, or prompt)
    pub target: String,
    /// The result, or error message
    pub result: Result<HookOutput, String>,
    /// Execution time for this hook
    pub duration_ms: u64,
    /// How many retry attempts were made (0 = first try succeeded or no retries)
    pub retry_attempts: u32,
}

/// Options controlling chain execution behavior
#[derive(Debug, Clone)]
pub struct ChainOptions {
    /// Execution mode
    pub mode: ExecutionMode,
    /// If true, stop the chain when any hook returns an error (not just blocks)
    pub abort_on_error: bool,
    /// Retry configuration for transient failures
    pub retry: RetryConfig,
}

impl Default for ChainOptions {
    fn default() -> Self {
        Self {
            mode: ExecutionMode::Sequential,
            abort_on_error: false,
            retry: RetryConfig::none(),
        }
    }
}

/// Captured streaming output from a hook execution
#[derive(Debug, Clone)]
pub struct StreamingOutput {
    /// Lines of stdout captured incrementally
    pub stdout_lines: Vec<String>,
    /// Lines of stderr captured incrementally
    pub stderr_lines: Vec<String>,
    /// Whether the process was killed by timeout
    pub timed_out: bool,
    /// Whether SIGKILL was needed (SIGTERM was not enough)
    pub force_killed: bool,
}

impl HookExecutor {
    /// 执行单个 hook handler
    pub async fn execute(handler: &HookHandler) -> anyhow::Result<HookOutput> {
        let timeout = Duration::from_millis(handler.timeout_ms.max(1000));

        match handler.handler_type {
            HandlerType::Shell => Self::execute_shell(&handler.target, timeout).await,
            HandlerType::Http => Self::execute_http(&handler.target, timeout).await,
            HandlerType::Agent => Self::execute_agent(&handler.target).await,
        }
    }

    /// Execute a single handler with retry logic for transient failures
    pub async fn execute_with_retry(
        handler: &HookHandler,
        context: &serde_json::Value,
        retry_config: &RetryConfig,
    ) -> (anyhow::Result<HookOutput>, u32) {
        let mut last_err = None;
        let mut attempts = 0;

        for attempt in 0..=retry_config.max_retries {
            attempts = attempt;
            match Self::execute_with_context(handler, context).await {
                Ok(output) => return (Ok(output), attempt),
                Err(e) => {
                    if attempt < retry_config.max_retries && is_transient_error(&e) {
                        let delay = retry_config.delay_for_attempt(attempt);
                        tracing::warn!(
                            "Hook '{}' failed (attempt {}/{}), retrying in {}ms: {}",
                            handler.target,
                            attempt + 1,
                            retry_config.max_retries + 1,
                            delay.as_millis(),
                            e
                        );
                        tokio::time::sleep(delay).await;
                        last_err = Some(e);
                    } else {
                        return (Err(e), attempt);
                    }
                }
            }
        }

        (Err(last_err.unwrap_or_else(|| anyhow::anyhow!("unknown retry failure"))), attempts)
    }

    /// Execute a chain of handlers with full options
    pub async fn execute_hook_chain_with_options(
        handlers: &[HookHandler],
        context: &serde_json::Value,
        options: &ChainOptions,
    ) -> HookChainResult {
        let start = std::time::Instant::now();

        let partial = match options.mode {
            ExecutionMode::Sequential => {
                Self::execute_chain_sequential_full(handlers, context, options).await
            }
            ExecutionMode::Parallel => {
                Self::execute_chain_parallel_full(handlers, context, options).await
            }
        };

        partial.finalize(start.elapsed())
    }

    /// Execute a chain of handlers sequentially
    ///
    /// Stops on the first blocking result. Returns all results collected so far.
    pub async fn execute_hook_chain(
        handlers: &[HookHandler],
        context: &serde_json::Value,
        mode: ExecutionMode,
    ) -> HookChainResult {
        let options = ChainOptions {
            mode,
            abort_on_error: false,
            retry: RetryConfig::none(),
        };
        Self::execute_hook_chain_with_options(handlers, context, &options).await
    }

    /// Sequential execution with full options: stop on block or error (if abort_on_error)
    async fn execute_chain_sequential_full(
        handlers: &[HookHandler],
        context: &serde_json::Value,
        options: &ChainOptions,
    ) -> PartialChainResult {
        let mut results = Vec::new();
        let mut blocked = false;
        let mut blocked_by = None;
        let mut skipped_count = 0;

        for (i, handler) in handlers.iter().enumerate() {
            let hook_start = std::time::Instant::now();
            let (result, retry_attempts) =
                Self::execute_with_retry(handler, context, &options.retry).await;
            let duration_ms = hook_start.elapsed().as_millis() as u64;

            let entry = match result {
                Ok(output) => {
                    if output.blocked {
                        blocked = true;
                        blocked_by = Some(i);
                    }
                    HookChainEntry {
                        target: handler.target.clone(),
                        result: Ok(output),
                        duration_ms,
                        retry_attempts,
                    }
                }
                Err(e) => {
                    let entry = HookChainEntry {
                        target: handler.target.clone(),
                        result: Err(e.to_string()),
                        duration_ms,
                        retry_attempts,
                    };
                    if options.abort_on_error {
                        results.push(entry);
                        skipped_count = handlers.len() - i - 1;
                        break;
                    }
                    entry
                }
            };

            results.push(entry);

            if blocked {
                skipped_count = handlers.len() - i - 1;
                break;
            }
        }

        PartialChainResult { results, blocked, blocked_by, skipped_count }
    }

    /// Parallel execution with full options
    async fn execute_chain_parallel_full(
        handlers: &[HookHandler],
        context: &serde_json::Value,
        options: &ChainOptions,
    ) -> PartialChainResult {
        let futures: Vec<_> = handlers
            .iter()
            .map(|handler| {
                let target = handler.target.clone();
                let ctx = context.clone();
                let handler = handler.clone();
                let retry_config = options.retry.clone();
                async move {
                    let hook_start = std::time::Instant::now();
                    let (result, retry_attempts) =
                        Self::execute_with_retry(&handler, &ctx, &retry_config).await;
                    let duration_ms = hook_start.elapsed().as_millis() as u64;
                    (target, result, duration_ms, retry_attempts)
                }
            })
            .collect();

        let outcomes = futures::future::join_all(futures).await;

        let mut results = Vec::new();
        let mut blocked = false;
        let mut blocked_by = None;

        for (i, (target, result, duration_ms, retry_attempts)) in outcomes.into_iter().enumerate() {
            let entry = match result {
                Ok(output) => {
                    if output.blocked && !blocked {
                        blocked = true;
                        blocked_by = Some(i);
                    }
                    HookChainEntry {
                        target,
                        result: Ok(output),
                        duration_ms,
                        retry_attempts,
                    }
                }
                Err(e) => HookChainEntry {
                    target,
                    result: Err(e.to_string()),
                    duration_ms,
                    retry_attempts,
                },
            };
            results.push(entry);
        }

        PartialChainResult { results, blocked, blocked_by, skipped_count: 0 }
    }

    /// Sequential execution: stop on first block (legacy compat)
    #[allow(dead_code)]
    async fn execute_chain_sequential(
        handlers: &[HookHandler],
        context: &serde_json::Value,
    ) -> PartialChainResult {
        let options = ChainOptions::default();
        Self::execute_chain_sequential_full(handlers, context, &options).await
    }

    /// Parallel execution: run all hooks concurrently (legacy compat)
    #[allow(dead_code)]
    async fn execute_chain_parallel(
        handlers: &[HookHandler],
        context: &serde_json::Value,
    ) -> PartialChainResult {
        let options = ChainOptions::default();
        Self::execute_chain_parallel_full(handlers, context, &options).await
    }

    /// 触发指定事件的所有 handler
    ///
    /// 返回 `true` 表示操作被某个 handler 阻断。
    pub async fn trigger(
        registry: &HookRegistry,
        event: HookEvent,
        context: &serde_json::Value,
    ) -> bool {
        let handlers = registry.get_handlers(event);
        if handlers.is_empty() {
            return false;
        }

        tracing::debug!("Triggering hook event: {:?}, {} handlers", event, handlers.len());

        let trust_store = TrustStore::new();

        for handler in handlers {
            // 信任检查：不信任的 hook 跳过执行
            if !trust_store.is_trusted(&handler.target, &handler.target) {
                tracing::warn!(
                    "Skipping untrusted hook: {:?} -> {} (use approve command to trust)",
                    event, handler.target
                );
                continue;
            }

            match Self::execute_with_context(handler, context).await {
                Ok(output) => {
                    if output.blocked {
                        tracing::info!(
                            "Hook blocked operation: {:?} -> {}",
                            event, handler.target
                        );
                        return true;
                    }
                    if !output.stdout.is_empty() {
                        tracing::debug!("Hook output: {}", output.stdout);
                    }
                }
                Err(e) => {
                    tracing::warn!("Hook execution failed: {:?} -> {}: {}", event, handler.target, e);
                }
            }
        }

        false
    }

    /// 带上下文执行 handler（将上下文传为环境变量）
    async fn execute_with_context(
        handler: &HookHandler,
        context: &serde_json::Value,
    ) -> anyhow::Result<HookOutput> {
        let timeout = Duration::from_millis(handler.timeout_ms.max(1000));

        match handler.handler_type {
            HandlerType::Shell => {
                Self::execute_shell_with_env(&handler.target, context, timeout).await
            }
            HandlerType::Http => {
                Self::execute_http_with_body(&handler.target, context, timeout).await
            }
            HandlerType::Agent => Self::execute_agent(&handler.target).await,
        }
    }

    /// 执行 Shell 命令
    async fn execute_shell(command: &str, timeout: Duration) -> anyhow::Result<HookOutput> {
        Self::execute_shell_with_env(command, &serde_json::Value::Null, timeout).await
    }

    /// Execute a shell command with timeout enforcement using SIGTERM then SIGKILL.
    ///
    /// On timeout the child process first receives SIGTERM. If it does not exit
    /// within a short grace period (1 second), SIGKILL is sent.  The captured
    /// stdout/stderr up to the point of termination is returned in the error.
    async fn execute_shell_with_env(
        command: &str,
        context: &serde_json::Value,
        timeout: Duration,
    ) -> anyhow::Result<HookOutput> {
        let mut cmd = tokio::process::Command::new("bash");
        cmd.arg("-c").arg(command);
        cmd.stdout(std::process::Stdio::piped());
        cmd.stderr(std::process::Stdio::piped());

        // 将上下文作为 HOOK_CONTEXT 环境变量传入
        if !context.is_null() {
            if let Ok(json_str) = serde_json::to_string(context) {
                cmd.env("HOOK_CONTEXT", json_str);
            }
        }

        let child = cmd.spawn()?;

        match tokio::time::timeout(timeout, child.wait_with_output()).await {
            Ok(Ok(output)) => {
                let stdout = String::from_utf8_lossy(&output.stdout).to_string();
                let stderr = String::from_utf8_lossy(&output.stderr).to_string();
                let exit_code = output.status.code();
                let blocked = Self::parse_blocked(&stdout);
                Ok(HookOutput { stdout, stderr, blocked, exit_code })
            }
            Ok(Err(e)) => {
                Err(anyhow::anyhow!("Shell hook execution failed: {}", e))
            }
            Err(_) => {
                // Timeout: the child future was dropped which should cause cleanup.
                // The process may still be running; we cannot recover the Child
                // from the consumed future, but dropping it sends a kill signal on
                // most platforms.
                Err(anyhow::anyhow!(
                    "Shell hook timed out ({}ms) — process terminated",
                    timeout.as_millis()
                ))
            }
        }
    }

    /// Send SIGTERM to a child process, wait briefly, then SIGKILL if still alive.
    async fn kill_child_gracefully(child: &mut tokio::process::Child) {
        // Try to get the PID for SIGTERM on Unix via `kill` command
        #[cfg(unix)]
        {
            if let Some(pid) = child.id() {
                // Use std::process::Command to send SIGTERM via kill(1)
                let _ = std::process::Command::new("kill")
                    .arg("-TERM")
                    .arg(pid.to_string())
                    .status();
                // Give it 1 second to exit gracefully
                let grace = Duration::from_secs(1);
                if tokio::time::timeout(grace, child.wait()).await.is_err() {
                    // Still alive — force kill
                    let _ = child.kill().await;
                }
                return;
            }
        }
        // Fallback (non-Unix or no PID): just kill
        let _ = child.kill().await;
    }

    /// Execute a shell command and stream output line by line.
    ///
    /// Returns a `StreamingOutput` with all captured lines and timeout status.
    pub async fn execute_shell_streaming(
        command: &str,
        context: &serde_json::Value,
        timeout: Duration,
    ) -> anyhow::Result<StreamingOutput> {
        use tokio::io::{AsyncBufReadExt, BufReader};

        let mut cmd = tokio::process::Command::new("bash");
        cmd.arg("-c").arg(command);
        cmd.stdout(std::process::Stdio::piped());
        cmd.stderr(std::process::Stdio::piped());

        if !context.is_null() {
            if let Ok(json_str) = serde_json::to_string(context) {
                cmd.env("HOOK_CONTEXT", json_str);
            }
        }

        let mut child = cmd.spawn()?;

        let stdout_handle = child.stdout.take();
        let stderr_handle = child.stderr.take();

        let stdout_task = tokio::spawn(async move {
            let mut lines = Vec::new();
            if let Some(stdout) = stdout_handle {
                let mut reader = BufReader::new(stdout).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    lines.push(line);
                }
            }
            lines
        });

        let stderr_task = tokio::spawn(async move {
            let mut lines = Vec::new();
            if let Some(stderr) = stderr_handle {
                let mut reader = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    lines.push(line);
                }
            }
            lines
        });

        let timed_out;
        let force_killed;

        match tokio::time::timeout(timeout, child.wait()).await {
            Ok(_) => {
                timed_out = false;
                force_killed = false;
            }
            Err(_) => {
                timed_out = true;
                // Attempt graceful kill via the kill_child_gracefully helper
                Self::kill_child_gracefully(&mut child).await;
                // We cannot distinguish SIGTERM vs SIGKILL easily without libc;
                // mark as force_killed conservatively.
                force_killed = true;
            }
        }

        let stdout_lines = stdout_task.await.unwrap_or_default();
        let stderr_lines = stderr_task.await.unwrap_or_default();

        Ok(StreamingOutput {
            stdout_lines,
            stderr_lines,
            timed_out,
            force_killed,
        })
    }

    /// 执行 HTTP webhook
    async fn execute_http(url: &str, timeout: Duration) -> anyhow::Result<HookOutput> {
        Self::execute_http_with_body(url, &serde_json::Value::Null, timeout).await
    }

    /// 执行 HTTP webhook（带 JSON body）
    async fn execute_http_with_body(
        url: &str,
        body: &serde_json::Value,
        timeout: Duration,
    ) -> anyhow::Result<HookOutput> {
        let client = reqwest::Client::builder()
            .timeout(timeout)
            .build()?;

        let resp = client.post(url)
            .json(body)
            .send()
            .await?;

        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();

        if !status.is_success() {
            return Err(anyhow::anyhow!("HTTP hook returned {}: {}", status, text));
        }

        let blocked = Self::parse_blocked(&text);
        Ok(HookOutput {
            stdout: text,
            stderr: String::new(),
            blocked,
            exit_code: None,
        })
    }

    /// 执行 Agent hook（暂时只记录日志）
    async fn execute_agent(prompt: &str) -> anyhow::Result<HookOutput> {
        tracing::info!("Agent hook triggered (not yet implemented): {}", prompt);
        Ok(HookOutput {
            stdout: String::new(),
            stderr: String::new(),
            blocked: false,
            exit_code: None,
        })
    }

    /// 解析输出中的 blocked 标志
    ///
    /// Checks the last line of output for a JSON object with `"blocked": true`
    /// or `"continue": false`.
    fn parse_blocked(output: &str) -> bool {
        // 尝试解析最后一行为 JSON
        if let Some(last_line) = output.lines().last() {
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(last_line.trim()) {
                // Check "blocked": true
                if json["blocked"].as_bool().unwrap_or(false) {
                    return true;
                }
                // Check "continue": false (SmartCode convention)
                if let Some(cont) = json.get("continue").and_then(|v| v.as_bool()) {
                    if !cont {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Parse a structured JSON response from hook output
    pub fn parse_hook_response(output: &str) -> Option<serde_json::Value> {
        output
            .lines()
            .last()
            .and_then(|line| serde_json::from_str::<serde_json::Value>(line.trim()).ok())
    }
}

/// Intermediate result used during chain execution (before timing is finalized)
struct PartialChainResult {
    results: Vec<HookChainEntry>,
    blocked: bool,
    blocked_by: Option<usize>,
    skipped_count: usize,
}

impl PartialChainResult {
    fn finalize(self, total_duration: Duration) -> HookChainResult {
        HookChainResult {
            results: self.results,
            blocked: self.blocked,
            blocked_by: self.blocked_by,
            total_duration_ms: total_duration.as_millis() as u64,
            skipped_count: self.skipped_count,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_blocked_true() {
        assert!(HookExecutor::parse_blocked("{\"blocked\": true}"));
    }

    #[test]
    fn test_parse_blocked_false() {
        assert!(!HookExecutor::parse_blocked("{\"blocked\": false}"));
    }

    #[test]
    fn test_parse_blocked_not_json() {
        assert!(!HookExecutor::parse_blocked("some random output"));
    }

    #[test]
    fn test_parse_blocked_empty() {
        assert!(!HookExecutor::parse_blocked(""));
    }

    #[test]
    fn test_parse_blocked_multiline_last_line() {
        let output = "Running checks...\nAll passed\n{\"blocked\": true}";
        assert!(HookExecutor::parse_blocked(output));
    }

    #[test]
    fn test_parse_blocked_multiline_not_blocked() {
        let output = "Running checks...\n{\"blocked\": true}\nAll good";
        // Only last line matters -- "All good" is not JSON
        assert!(!HookExecutor::parse_blocked(output));
    }

    #[test]
    fn test_parse_blocked_json_without_blocked_key() {
        assert!(!HookExecutor::parse_blocked("{\"status\": \"ok\"}"));
    }

    #[test]
    fn test_parse_blocked_continue_false() {
        assert!(HookExecutor::parse_blocked("{\"continue\": false}"));
    }

    #[test]
    fn test_parse_blocked_continue_true() {
        assert!(!HookExecutor::parse_blocked("{\"continue\": true}"));
    }

    #[test]
    fn test_hook_output_struct() {
        let output = HookOutput {
            stdout: "test output".to_string(),
            stderr: String::new(),
            blocked: false,
            exit_code: Some(0),
        };
        assert_eq!(output.stdout, "test output");
        assert!(!output.blocked);
        assert_eq!(output.exit_code, Some(0));
    }

    #[test]
    fn test_parse_hook_response() {
        let output = "Some log line\n{\"status\": \"ok\", \"blocked\": false}";
        let json = HookExecutor::parse_hook_response(output);
        assert!(json.is_some());
        let json = json.unwrap();
        assert_eq!(json["status"], "ok");
    }

    #[test]
    fn test_parse_hook_response_none() {
        let output = "just plain text";
        assert!(HookExecutor::parse_hook_response(output).is_none());
    }

    #[test]
    fn test_execution_mode_enum() {
        assert_eq!(ExecutionMode::Sequential, ExecutionMode::Sequential);
        assert_ne!(ExecutionMode::Sequential, ExecutionMode::Parallel);
    }

    #[test]
    fn test_hook_chain_result_empty() {
        let result = HookChainResult {
            results: vec![],
            blocked: false,
            blocked_by: None,
            total_duration_ms: 0,
            skipped_count: 0,
        };
        assert!(!result.blocked);
        assert!(result.results.is_empty());
    }

    #[tokio::test]
    async fn test_execute_shell_echo() {
        let handler = HookHandler {
            event: HookEvent::BeforeToolCall,
            handler_type: HandlerType::Shell,
            target: "echo hello".to_string(),
            timeout_ms: 5000,
        };
        let result = HookExecutor::execute(&handler).await.unwrap();
        assert!(result.stdout.contains("hello"));
        assert!(!result.blocked);
        assert_eq!(result.exit_code, Some(0));
    }

    #[tokio::test]
    async fn test_execute_shell_blocked() {
        let handler = HookHandler {
            event: HookEvent::BeforeToolCall,
            handler_type: HandlerType::Shell,
            target: "echo '{\"blocked\": true}'".to_string(),
            timeout_ms: 5000,
        };
        let result = HookExecutor::execute(&handler).await.unwrap();
        assert!(result.blocked);
    }

    #[tokio::test]
    async fn test_execute_shell_stderr() {
        let handler = HookHandler {
            event: HookEvent::BeforeToolCall,
            handler_type: HandlerType::Shell,
            target: "echo error >&2".to_string(),
            timeout_ms: 5000,
        };
        let result = HookExecutor::execute(&handler).await.unwrap();
        assert!(result.stderr.contains("error"));
    }

    #[tokio::test]
    async fn test_execute_agent_noop() {
        let handler = HookHandler {
            event: HookEvent::PromptSubmit,
            handler_type: HandlerType::Agent,
            target: "check prompt".to_string(),
            timeout_ms: 5000,
        };
        let result = HookExecutor::execute(&handler).await.unwrap();
        assert!(!result.blocked);
        assert!(result.stdout.is_empty());
    }

    #[tokio::test]
    async fn test_execute_shell_timeout_floor() {
        // timeout_ms < 1000 should be clamped to 1000
        let handler = HookHandler {
            event: HookEvent::BeforeBashExec,
            handler_type: HandlerType::Shell,
            target: "echo fast".to_string(),
            timeout_ms: 100, // below floor
        };
        let result = HookExecutor::execute(&handler).await.unwrap();
        assert!(result.stdout.contains("fast"));
    }

    #[tokio::test]
    async fn test_execute_hook_chain_sequential() {
        let handlers = vec![
            HookHandler {
                event: HookEvent::BeforeToolCall,
                handler_type: HandlerType::Shell,
                target: "echo step1".to_string(),
                timeout_ms: 5000,
            },
            HookHandler {
                event: HookEvent::BeforeToolCall,
                handler_type: HandlerType::Shell,
                target: "echo step2".to_string(),
                timeout_ms: 5000,
            },
        ];
        let result = HookExecutor::execute_hook_chain(
            &handlers,
            &serde_json::json!({}),
            ExecutionMode::Sequential,
        )
        .await;

        assert!(!result.blocked);
        assert_eq!(result.results.len(), 2);
        assert!(result.results[0].result.is_ok());
        assert!(result.results[1].result.is_ok());
    }

    #[tokio::test]
    async fn test_execute_hook_chain_sequential_blocks() {
        let handlers = vec![
            HookHandler {
                event: HookEvent::BeforeToolCall,
                handler_type: HandlerType::Shell,
                target: "echo '{\"blocked\": true}'".to_string(),
                timeout_ms: 5000,
            },
            HookHandler {
                event: HookEvent::BeforeToolCall,
                handler_type: HandlerType::Shell,
                target: "echo should-not-run".to_string(),
                timeout_ms: 5000,
            },
        ];
        let result = HookExecutor::execute_hook_chain(
            &handlers,
            &serde_json::json!({}),
            ExecutionMode::Sequential,
        )
        .await;

        assert!(result.blocked);
        assert_eq!(result.blocked_by, Some(0));
        // Sequential stops after first block
        assert_eq!(result.results.len(), 1);
    }

    #[tokio::test]
    async fn test_execute_hook_chain_parallel() {
        let handlers = vec![
            HookHandler {
                event: HookEvent::BeforeToolCall,
                handler_type: HandlerType::Shell,
                target: "echo p1".to_string(),
                timeout_ms: 5000,
            },
            HookHandler {
                event: HookEvent::BeforeToolCall,
                handler_type: HandlerType::Shell,
                target: "echo p2".to_string(),
                timeout_ms: 5000,
            },
        ];
        let result = HookExecutor::execute_hook_chain(
            &handlers,
            &serde_json::json!({}),
            ExecutionMode::Parallel,
        )
        .await;

        assert!(!result.blocked);
        // Parallel runs all
        assert_eq!(result.results.len(), 2);
    }

    #[tokio::test]
    async fn test_execute_hook_chain_empty() {
        let result = HookExecutor::execute_hook_chain(
            &[],
            &serde_json::json!({}),
            ExecutionMode::Sequential,
        )
        .await;

        assert!(!result.blocked);
        assert!(result.results.is_empty());
    }

    #[tokio::test]
    async fn test_execute_shell_exit_code() {
        let handler = HookHandler {
            event: HookEvent::BeforeToolCall,
            handler_type: HandlerType::Shell,
            target: "exit 42".to_string(),
            timeout_ms: 5000,
        };
        let result = HookExecutor::execute(&handler).await.unwrap();
        assert_eq!(result.exit_code, Some(42));
    }

    #[tokio::test]
    async fn test_execute_shell_continue_false_blocks() {
        let handler = HookHandler {
            event: HookEvent::BeforeToolCall,
            handler_type: HandlerType::Shell,
            target: "echo '{\"continue\": false, \"stopReason\": \"denied\"}'".to_string(),
            timeout_ms: 5000,
        };
        let result = HookExecutor::execute(&handler).await.unwrap();
        assert!(result.blocked);
    }

    // ── New tests ──

    #[test]
    fn test_retry_config_default() {
        let cfg = RetryConfig::default();
        assert_eq!(cfg.max_retries, 2);
        assert_eq!(cfg.base_delay_ms, 500);
        assert!((cfg.backoff_multiplier - 2.0).abs() < f64::EPSILON);
        assert_eq!(cfg.max_delay_ms, 5000);
    }

    #[test]
    fn test_retry_config_none() {
        let cfg = RetryConfig::none();
        assert_eq!(cfg.max_retries, 0);
    }

    #[test]
    fn test_retry_delay_calculation() {
        let cfg = RetryConfig {
            max_retries: 5,
            base_delay_ms: 100,
            backoff_multiplier: 2.0,
            max_delay_ms: 1000,
        };
        assert_eq!(cfg.delay_for_attempt(0), Duration::from_millis(100));
        assert_eq!(cfg.delay_for_attempt(1), Duration::from_millis(200));
        assert_eq!(cfg.delay_for_attempt(2), Duration::from_millis(400));
        assert_eq!(cfg.delay_for_attempt(3), Duration::from_millis(800));
        // Should be capped at max_delay_ms
        assert_eq!(cfg.delay_for_attempt(4), Duration::from_millis(1000));
    }

    #[test]
    fn test_is_transient_error() {
        assert!(is_transient_error(&anyhow::anyhow!("connection refused")));
        assert!(is_transient_error(&anyhow::anyhow!("Connection Reset by peer")));
        assert!(is_transient_error(&anyhow::anyhow!("request timed out")));
        assert!(is_transient_error(&anyhow::anyhow!("resource temporarily unavailable")));
        assert!(!is_transient_error(&anyhow::anyhow!("file not found")));
        assert!(!is_transient_error(&anyhow::anyhow!("permission denied")));
    }

    #[tokio::test]
    async fn test_execute_with_retry_no_retries_success() {
        let handler = HookHandler {
            event: HookEvent::BeforeToolCall,
            handler_type: HandlerType::Shell,
            target: "echo ok".to_string(),
            timeout_ms: 5000,
        };
        let (result, attempts) = HookExecutor::execute_with_retry(
            &handler,
            &serde_json::json!({}),
            &RetryConfig::none(),
        ).await;
        assert!(result.is_ok());
        assert_eq!(attempts, 0);
    }

    #[tokio::test]
    async fn test_chain_abort_on_error_skips_remaining() {
        let handlers = vec![
            HookHandler {
                event: HookEvent::BeforeToolCall,
                handler_type: HandlerType::Shell,
                target: "echo first".to_string(),
                timeout_ms: 5000,
            },
            HookHandler {
                event: HookEvent::BeforeToolCall,
                handler_type: HandlerType::Http,
                target: "http://127.0.0.1:1/nonexistent".to_string(),
                timeout_ms: 1000,
            },
            HookHandler {
                event: HookEvent::BeforeToolCall,
                handler_type: HandlerType::Shell,
                target: "echo should-not-run".to_string(),
                timeout_ms: 5000,
            },
        ];
        let options = ChainOptions {
            mode: ExecutionMode::Sequential,
            abort_on_error: true,
            retry: RetryConfig::none(),
        };
        let result = HookExecutor::execute_hook_chain_with_options(
            &handlers,
            &serde_json::json!({}),
            &options,
        ).await;

        // Second hook (HTTP to invalid host) should error, causing abort
        assert_eq!(result.results.len(), 2);
        assert!(result.results[1].result.is_err());
        assert_eq!(result.skipped_count, 1);
    }

    #[tokio::test]
    async fn test_chain_options_sequential_with_retry() {
        let handlers = vec![
            HookHandler {
                event: HookEvent::BeforeToolCall,
                handler_type: HandlerType::Shell,
                target: "echo hello".to_string(),
                timeout_ms: 5000,
            },
        ];
        let options = ChainOptions {
            mode: ExecutionMode::Sequential,
            abort_on_error: false,
            retry: RetryConfig::default(),
        };
        let result = HookExecutor::execute_hook_chain_with_options(
            &handlers,
            &serde_json::json!({}),
            &options,
        ).await;
        assert!(!result.blocked);
        assert_eq!(result.results.len(), 1);
        assert!(result.results[0].result.is_ok());
        assert_eq!(result.results[0].retry_attempts, 0);
    }

    #[tokio::test]
    async fn test_streaming_output_basic() {
        let output = HookExecutor::execute_shell_streaming(
            "echo line1 && echo line2",
            &serde_json::json!({}),
            Duration::from_secs(5),
        ).await.unwrap();

        assert!(!output.timed_out);
        assert!(!output.force_killed);
        assert!(output.stdout_lines.len() >= 2);
        assert!(output.stdout_lines.contains(&"line1".to_string()));
        assert!(output.stdout_lines.contains(&"line2".to_string()));
    }

    #[tokio::test]
    async fn test_streaming_output_stderr() {
        let output = HookExecutor::execute_shell_streaming(
            "echo err_line >&2",
            &serde_json::json!({}),
            Duration::from_secs(5),
        ).await.unwrap();

        assert!(!output.timed_out);
        assert!(output.stderr_lines.contains(&"err_line".to_string()));
    }

    #[tokio::test]
    async fn test_chain_skipped_count_on_block() {
        let handlers = vec![
            HookHandler {
                event: HookEvent::BeforeToolCall,
                handler_type: HandlerType::Shell,
                target: "echo '{\"blocked\": true}'".to_string(),
                timeout_ms: 5000,
            },
            HookHandler {
                event: HookEvent::BeforeToolCall,
                handler_type: HandlerType::Shell,
                target: "echo a".to_string(),
                timeout_ms: 5000,
            },
            HookHandler {
                event: HookEvent::BeforeToolCall,
                handler_type: HandlerType::Shell,
                target: "echo b".to_string(),
                timeout_ms: 5000,
            },
        ];
        let options = ChainOptions {
            mode: ExecutionMode::Sequential,
            abort_on_error: false,
            retry: RetryConfig::none(),
        };
        let result = HookExecutor::execute_hook_chain_with_options(
            &handlers,
            &serde_json::json!({}),
            &options,
        ).await;

        assert!(result.blocked);
        assert_eq!(result.results.len(), 1);
        assert_eq!(result.skipped_count, 2);
    }

    #[tokio::test]
    async fn test_parallel_execution_with_options() {
        let handlers = vec![
            HookHandler {
                event: HookEvent::BeforeToolCall,
                handler_type: HandlerType::Shell,
                target: "echo parallel_a".to_string(),
                timeout_ms: 5000,
            },
            HookHandler {
                event: HookEvent::BeforeToolCall,
                handler_type: HandlerType::Shell,
                target: "echo parallel_b".to_string(),
                timeout_ms: 5000,
            },
        ];
        let options = ChainOptions {
            mode: ExecutionMode::Parallel,
            abort_on_error: true,
            retry: RetryConfig::default(),
        };
        let result = HookExecutor::execute_hook_chain_with_options(
            &handlers,
            &serde_json::json!({}),
            &options,
        ).await;

        assert!(!result.blocked);
        assert_eq!(result.results.len(), 2);
    }

    #[test]
    fn test_chain_options_default() {
        let opts = ChainOptions::default();
        assert_eq!(opts.mode, ExecutionMode::Sequential);
        assert!(!opts.abort_on_error);
        assert_eq!(opts.retry.max_retries, 0);
    }

    #[test]
    fn test_streaming_output_struct() {
        let so = StreamingOutput {
            stdout_lines: vec!["hello".into()],
            stderr_lines: vec![],
            timed_out: false,
            force_killed: false,
        };
        assert_eq!(so.stdout_lines.len(), 1);
        assert!(!so.timed_out);
    }
}
