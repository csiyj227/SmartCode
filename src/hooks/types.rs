//! Hook 类型定义
//!
//! 定义 Hook 系统的核心类型，包括事件类型、配置、
//! 输入/输出数据和执行结果。

use serde::{Deserialize, Serialize};

/// Complete hook event types (mirrors SmartCode's hook event system)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum HookEventType {
    /// Before a tool is used
    PreToolUse,
    /// After a tool completes
    PostToolUse,
    /// After a tool use fails
    PostToolUseFailure,
    /// Before context compaction
    PreCompact,
    /// After context compaction
    PostCompact,
    /// Notification events (non-blocking)
    Notification,
    /// Before user prompt is submitted
    PrePromptSubmit,
    /// After assistant message is generated
    PostMessage,
    /// Session lifecycle: start
    SessionStart,
    /// Session lifecycle: end
    SessionEnd,
}

impl HookEventType {
    /// Parse from a string (case-insensitive)
    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "PreToolUse" | "pre_tool_use" => Some(Self::PreToolUse),
            "PostToolUse" | "post_tool_use" => Some(Self::PostToolUse),
            "PostToolUseFailure" | "post_tool_use_failure" => Some(Self::PostToolUseFailure),
            "PreCompact" | "pre_compact" => Some(Self::PreCompact),
            "PostCompact" | "post_compact" => Some(Self::PostCompact),
            "Notification" | "notification" => Some(Self::Notification),
            "PrePromptSubmit" | "pre_prompt_submit" | "UserPromptSubmit" => Some(Self::PrePromptSubmit),
            "PostMessage" | "post_message" => Some(Self::PostMessage),
            "SessionStart" | "session_start" => Some(Self::SessionStart),
            "SessionEnd" | "session_end" => Some(Self::SessionEnd),
            _ => None,
        }
    }

    /// Whether this event type is a "pre" event (can block/modify)
    pub fn is_pre_event(&self) -> bool {
        matches!(self, Self::PreToolUse | Self::PreCompact | Self::PrePromptSubmit)
    }

    /// Whether this event type is a "post" event (informational)
    pub fn is_post_event(&self) -> bool {
        matches!(
            self,
            Self::PostToolUse | Self::PostToolUseFailure | Self::PostCompact | Self::PostMessage
        )
    }

    /// Whether this event type is a lifecycle event
    pub fn is_lifecycle_event(&self) -> bool {
        matches!(self, Self::SessionStart | Self::SessionEnd)
    }
}

/// Hook configuration (a single hook definition from settings)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HookConfig {
    /// Shell command, HTTP URL, or prompt template
    pub command: String,
    /// Timeout in milliseconds
    #[serde(default = "default_timeout")]
    pub timeout_ms: u64,
    /// Whether this hook is enabled
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    /// Optional matcher pattern for filtering (e.g., tool name glob)
    pub matcher: Option<String>,
    /// Hook type: "command", "prompt", "http"
    #[serde(default = "default_hook_type")]
    pub hook_type: String,
}

fn default_timeout() -> u64 { DEFAULT_HOOK_TIMEOUT_MS }
fn default_enabled() -> bool { true }
fn default_hook_type() -> String { "command".to_string() }

impl HookConfig {
    /// Create a new command-type hook config
    pub fn command(cmd: impl Into<String>) -> Self {
        Self {
            command: cmd.into(),
            timeout_ms: DEFAULT_HOOK_TIMEOUT_MS,
            enabled: true,
            matcher: None,
            hook_type: "command".to_string(),
        }
    }

    /// Create a new prompt-type hook config
    pub fn prompt(prompt: impl Into<String>) -> Self {
        Self {
            command: prompt.into(),
            timeout_ms: DEFAULT_HOOK_TIMEOUT_MS,
            enabled: true,
            matcher: None,
            hook_type: "prompt".to_string(),
        }
    }

    /// Set the matcher pattern
    pub fn with_matcher(mut self, matcher: impl Into<String>) -> Self {
        self.matcher = Some(matcher.into());
        self
    }

    /// Set the timeout
    pub fn with_timeout(mut self, timeout_ms: u64) -> Self {
        self.timeout_ms = validate_timeout(timeout_ms);
        self
    }

    /// Set enabled/disabled
    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

/// Result of executing a hook
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HookResultOutcome {
    /// Hook executed successfully, operation allowed
    Success,
    /// Hook blocked the operation
    Blocking,
    /// Hook encountered a non-fatal error
    NonBlockingError,
    /// Hook was cancelled (e.g., timeout)
    Cancelled,
}

/// Full result from a hook execution
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HookResult {
    /// The outcome of execution
    pub outcome: HookResultOutcome,
    /// Human-readable message (reason for blocking, error details, etc.)
    pub message: Option<String>,
    /// The stdout/output from the hook
    pub output: Option<String>,
    /// The stderr from the hook (if applicable)
    pub stderr: Option<String>,
    /// Exit code (for command hooks)
    pub exit_code: Option<i32>,
    /// Whether to prevent the tool from continuing
    pub prevent_continuation: bool,
    /// Additional context to inject into the conversation
    pub additional_context: Option<String>,
    /// Updated input (for pre-hooks that modify tool input)
    pub updated_input: Option<serde_json::Value>,
    /// Stop reason (shown to user when blocked)
    pub stop_reason: Option<String>,
}

impl HookResult {
    /// Create a successful result
    pub fn success() -> Self {
        Self {
            outcome: HookResultOutcome::Success,
            message: None,
            output: None,
            stderr: None,
            exit_code: Some(0),
            prevent_continuation: false,
            additional_context: None,
            updated_input: None,
            stop_reason: None,
        }
    }

    /// Create a blocking result
    pub fn blocking(reason: impl Into<String>) -> Self {
        let reason = reason.into();
        Self {
            outcome: HookResultOutcome::Blocking,
            message: Some(reason.clone()),
            output: None,
            stderr: None,
            exit_code: None,
            prevent_continuation: true,
            additional_context: None,
            updated_input: None,
            stop_reason: Some(reason),
        }
    }

    /// Create an error result
    pub fn error(message: impl Into<String>) -> Self {
        Self {
            outcome: HookResultOutcome::NonBlockingError,
            message: Some(message.into()),
            output: None,
            stderr: None,
            exit_code: None,
            prevent_continuation: false,
            additional_context: None,
            updated_input: None,
            stop_reason: None,
        }
    }

    /// Create a cancelled result
    pub fn cancelled() -> Self {
        Self {
            outcome: HookResultOutcome::Cancelled,
            message: Some("Hook execution was cancelled".to_string()),
            output: None,
            stderr: None,
            exit_code: None,
            prevent_continuation: false,
            additional_context: None,
            updated_input: None,
            stop_reason: None,
        }
    }

    /// Whether the operation should be allowed to proceed
    pub fn is_allowed(&self) -> bool {
        !self.prevent_continuation
            && !matches!(self.outcome, HookResultOutcome::Blocking)
    }

    /// Set additional context
    pub fn with_context(mut self, context: impl Into<String>) -> Self {
        self.additional_context = Some(context.into());
        self
    }

    /// Set output
    pub fn with_output(mut self, output: impl Into<String>) -> Self {
        self.output = Some(output.into());
        self
    }
}

/// Hook 输入数据
///
/// 传递给 Hook 执行器的上下文信息。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HookInput {
    /// 事件名称（如 "pre_tool_use"、"post_tool_use"）
    pub event: String,
    /// 工具名称（工具相关事件时有值）
    pub tool_name: Option<String>,
    /// 工具输入参数
    pub tool_input: Option<serde_json::Value>,
    /// 工具输出结果
    pub tool_output: Option<String>,
    /// 用户消息
    pub user_message: Option<String>,
    /// 会话 ID
    pub session_id: Option<String>,
}

impl HookInput {
    /// 创建工具相关的 Hook 输入
    pub fn for_tool(event: impl Into<String>, tool_name: impl Into<String>) -> Self {
        Self {
            event: event.into(),
            tool_name: Some(tool_name.into()),
            tool_input: None,
            tool_output: None,
            user_message: None,
            session_id: None,
        }
    }

    /// 创建用户消息相关的 Hook 输入
    pub fn for_message(event: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            event: event.into(),
            tool_name: None,
            tool_input: None,
            tool_output: None,
            user_message: Some(message.into()),
            session_id: None,
        }
    }

    /// Create a session lifecycle Hook input
    pub fn for_session(event: impl Into<String>, session_id: impl Into<String>) -> Self {
        Self {
            event: event.into(),
            tool_name: None,
            tool_input: None,
            tool_output: None,
            user_message: None,
            session_id: Some(session_id.into()),
        }
    }

    /// 设置工具输入
    pub fn with_tool_input(mut self, input: serde_json::Value) -> Self {
        self.tool_input = Some(input);
        self
    }

    /// 设置工具输出
    pub fn with_tool_output(mut self, output: impl Into<String>) -> Self {
        self.tool_output = Some(output.into());
        self
    }

    /// 设置会话 ID
    pub fn with_session_id(mut self, session_id: impl Into<String>) -> Self {
        self.session_id = Some(session_id.into());
        self
    }

    /// Convert to JSON for passing to hooks
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }
}

/// Hook 输出数据
///
/// Hook 执行后返回的结果。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HookOutput {
    /// 要执行的操作
    pub action: HookAction,
    /// 附加消息（用于日志或用户提示）
    pub message: Option<String>,
    /// 修改后的输入（用于 pre hooks 的 Modify 操作）
    pub modified_input: Option<serde_json::Value>,
}

impl HookOutput {
    /// 创建允许操作的输出
    pub fn allow() -> Self {
        Self {
            action: HookAction::Allow,
            message: None,
            modified_input: None,
        }
    }

    /// 创建阻止操作的输出
    pub fn block(message: impl Into<String>) -> Self {
        Self {
            action: HookAction::Block,
            message: Some(message.into()),
            modified_input: None,
        }
    }

    /// 创建跳过操作的输出
    pub fn skip() -> Self {
        Self {
            action: HookAction::Skip,
            message: None,
            modified_input: None,
        }
    }

    /// 创建修改操作的输出
    pub fn modify(modified_input: serde_json::Value) -> Self {
        Self {
            action: HookAction::Modify,
            message: None,
            modified_input: Some(modified_input),
        }
    }

    /// 是否允许继续
    pub fn is_allowed(&self) -> bool {
        matches!(self.action, HookAction::Allow | HookAction::Modify)
    }
}

/// Hook 操作类型
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HookAction {
    /// 允许继续执行
    Allow,
    /// 阻止操作
    Block,
    /// 跳过（静默忽略）
    Skip,
    /// 修改输入后继续
    Modify,
}

impl Default for HookAction {
    fn default() -> Self {
        Self::Allow
    }
}

/// Hook 超时默认值（毫秒）
pub const DEFAULT_HOOK_TIMEOUT_MS: u64 = 10_000;

/// Hook 超时最大值（毫秒）
pub const MAX_HOOK_TIMEOUT_MS: u64 = 60_000;

/// 校验超时值，确保在合法范围内
pub fn validate_timeout(timeout_ms: u64) -> u64 {
    if timeout_ms == 0 {
        DEFAULT_HOOK_TIMEOUT_MS
    } else {
        timeout_ms.min(MAX_HOOK_TIMEOUT_MS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试 HookInput 工具相关构造
    #[test]
    fn test_hook_input_for_tool() {
        let input = HookInput::for_tool("pre_tool_use", "bash")
            .with_tool_input(serde_json::json!({"command": "ls"}))
            .with_session_id("sess-1");

        assert_eq!(input.event, "pre_tool_use");
        assert_eq!(input.tool_name.as_deref(), Some("bash"));
        assert!(input.tool_input.is_some());
        assert_eq!(input.session_id.as_deref(), Some("sess-1"));
    }

    /// 测试 HookOutput 序列化
    #[test]
    fn test_hook_output_serialize() {
        let output = HookOutput::block("not allowed");
        let json = serde_json::to_string(&output).unwrap();
        assert!(json.contains(r#""action":"block""#));
        assert!(json.contains("not allowed"));
    }

    /// 测试 HookAction 默认值
    #[test]
    fn test_hook_action_default() {
        assert_eq!(HookAction::default(), HookAction::Allow);
    }

    /// 测试 HookOutput 便捷方法
    #[test]
    fn test_hook_output_convenience() {
        assert!(HookOutput::allow().is_allowed());
        assert!(!HookOutput::block("no").is_allowed());
        assert!(!HookOutput::skip().is_allowed());
        assert!(HookOutput::modify(serde_json::json!({})).is_allowed());
    }

    /// 测试超时校验
    #[test]
    fn test_validate_timeout() {
        assert_eq!(validate_timeout(0), DEFAULT_HOOK_TIMEOUT_MS);
        assert_eq!(validate_timeout(5000), 5000);
        assert_eq!(validate_timeout(100_000), MAX_HOOK_TIMEOUT_MS);
    }

    // ── HookEventType tests ──

    #[test]
    fn test_hook_event_type_from_str_pascal() {
        assert_eq!(HookEventType::from_str("PreToolUse"), Some(HookEventType::PreToolUse));
        assert_eq!(HookEventType::from_str("PostToolUse"), Some(HookEventType::PostToolUse));
        assert_eq!(HookEventType::from_str("SessionStart"), Some(HookEventType::SessionStart));
        assert_eq!(HookEventType::from_str("SessionEnd"), Some(HookEventType::SessionEnd));
        assert_eq!(HookEventType::from_str("Notification"), Some(HookEventType::Notification));
    }

    #[test]
    fn test_hook_event_type_from_str_snake() {
        assert_eq!(HookEventType::from_str("pre_tool_use"), Some(HookEventType::PreToolUse));
        assert_eq!(HookEventType::from_str("post_message"), Some(HookEventType::PostMessage));
        assert_eq!(HookEventType::from_str("session_start"), Some(HookEventType::SessionStart));
    }

    #[test]
    fn test_hook_event_type_from_str_invalid() {
        assert_eq!(HookEventType::from_str("unknown"), None);
        assert_eq!(HookEventType::from_str(""), None);
    }

    #[test]
    fn test_hook_event_type_classification() {
        assert!(HookEventType::PreToolUse.is_pre_event());
        assert!(!HookEventType::PreToolUse.is_post_event());
        assert!(HookEventType::PostToolUse.is_post_event());
        assert!(!HookEventType::PostToolUse.is_pre_event());
        assert!(HookEventType::SessionStart.is_lifecycle_event());
        assert!(HookEventType::SessionEnd.is_lifecycle_event());
        assert!(!HookEventType::Notification.is_lifecycle_event());
    }

    #[test]
    fn test_hook_event_type_serde_roundtrip() {
        let event = HookEventType::PreToolUse;
        let json = serde_json::to_string(&event).unwrap();
        assert_eq!(json, "\"PreToolUse\"");
        let de: HookEventType = serde_json::from_str(&json).unwrap();
        assert_eq!(de, event);
    }

    // ── HookConfig tests ──

    #[test]
    fn test_hook_config_command() {
        let config = HookConfig::command("echo hello")
            .with_matcher("bash")
            .with_timeout(5000);
        assert_eq!(config.command, "echo hello");
        assert_eq!(config.matcher.as_deref(), Some("bash"));
        assert_eq!(config.timeout_ms, 5000);
        assert!(config.enabled);
        assert_eq!(config.hook_type, "command");
    }

    #[test]
    fn test_hook_config_prompt() {
        let config = HookConfig::prompt("Is this safe?");
        assert_eq!(config.hook_type, "prompt");
        assert!(config.enabled);
    }

    #[test]
    fn test_hook_config_disabled() {
        let config = HookConfig::command("echo hi").with_enabled(false);
        assert!(!config.enabled);
    }

    #[test]
    fn test_hook_config_serde() {
        let config = HookConfig::command("echo test").with_matcher("bash");
        let json = serde_json::to_string(&config).unwrap();
        let de: HookConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(de.command, "echo test");
        assert_eq!(de.matcher.as_deref(), Some("bash"));
    }

    #[test]
    fn test_hook_config_timeout_validation() {
        let config = HookConfig::command("echo").with_timeout(999_999);
        assert_eq!(config.timeout_ms, MAX_HOOK_TIMEOUT_MS);
    }

    // ── HookResult tests ──

    #[test]
    fn test_hook_result_success() {
        let result = HookResult::success();
        assert!(result.is_allowed());
        assert_eq!(result.outcome, HookResultOutcome::Success);
        assert!(!result.prevent_continuation);
    }

    #[test]
    fn test_hook_result_blocking() {
        let result = HookResult::blocking("not allowed");
        assert!(!result.is_allowed());
        assert_eq!(result.outcome, HookResultOutcome::Blocking);
        assert!(result.prevent_continuation);
        assert_eq!(result.stop_reason.as_deref(), Some("not allowed"));
    }

    #[test]
    fn test_hook_result_error() {
        let result = HookResult::error("something went wrong");
        assert!(result.is_allowed()); // non-blocking errors still allow
        assert_eq!(result.outcome, HookResultOutcome::NonBlockingError);
    }

    #[test]
    fn test_hook_result_cancelled() {
        let result = HookResult::cancelled();
        assert!(result.is_allowed());
        assert_eq!(result.outcome, HookResultOutcome::Cancelled);
    }

    #[test]
    fn test_hook_result_with_context() {
        let result = HookResult::success().with_context("extra info");
        assert_eq!(result.additional_context.as_deref(), Some("extra info"));
    }

    // ── HookInput extensions ──

    #[test]
    fn test_hook_input_for_session() {
        let input = HookInput::for_session("session_start", "sess-123");
        assert_eq!(input.event, "session_start");
        assert_eq!(input.session_id.as_deref(), Some("sess-123"));
        assert!(input.tool_name.is_none());
    }

    #[test]
    fn test_hook_input_to_json() {
        let input = HookInput::for_tool("pre_tool_use", "bash");
        let json = input.to_json();
        assert_eq!(json["event"], "pre_tool_use");
        assert_eq!(json["tool_name"], "bash");
    }

    // ── HookResultOutcome serde ──

    #[test]
    fn test_hook_result_outcome_serde() {
        let outcome = HookResultOutcome::Blocking;
        let json = serde_json::to_string(&outcome).unwrap();
        assert_eq!(json, "\"blocking\"");
        let de: HookResultOutcome = serde_json::from_str(&json).unwrap();
        assert_eq!(de, outcome);
    }
}
