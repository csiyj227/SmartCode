use std::collections::HashMap;
use std::time::Duration;

/// Represents a tool call to be sent to an MCP server.
#[derive(Debug, Clone)]
pub struct McpToolCall {
    /// Name of the MCP server that hosts the tool.
    pub server_name: String,
    /// Name of the tool to invoke.
    pub tool_name: String,
    /// Arguments as key-value pairs.
    pub arguments: HashMap<String, String>,
    /// Maximum time to wait for a response.
    pub timeout: Duration,
}

impl McpToolCall {
    pub fn new(
        server_name: impl Into<String>,
        tool_name: impl Into<String>,
    ) -> Self {
        Self {
            server_name: server_name.into(),
            tool_name: tool_name.into(),
            arguments: HashMap::new(),
            timeout: Duration::from_secs(30),
        }
    }

    pub fn with_argument(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.arguments.insert(key.into(), value.into());
        self
    }

    pub fn with_arguments(mut self, args: HashMap<String, String>) -> Self {
        self.arguments = args;
        self
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
}

/// Result returned by an MCP tool invocation.
#[derive(Debug, Clone)]
pub struct McpToolResultMsg {
    /// The textual content of the result.
    pub content: String,
    /// Whether the tool reported an error.
    pub is_error: bool,
    /// How long the call took.
    pub duration: Duration,
    /// Optional metadata from the server.
    pub metadata: HashMap<String, String>,
}

impl McpToolResultMsg {
    pub fn success(content: impl Into<String>, duration: Duration) -> Self {
        Self {
            content: content.into(),
            is_error: false,
            duration,
            metadata: HashMap::new(),
        }
    }

    pub fn error(content: impl Into<String>, duration: Duration) -> Self {
        Self {
            content: content.into(),
            is_error: true,
            duration,
            metadata: HashMap::new(),
        }
    }

    pub fn with_metadata(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.metadata.insert(key.into(), value.into());
        self
    }
}

/// Error kinds specific to MCP tool invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpCallError {
    /// The call exceeded its timeout.
    Timeout { elapsed: Duration },
    /// The server could not be reached.
    ConnectionFailed { reason: String },
    /// The server returned an invalid response.
    InvalidResponse { detail: String },
    /// The requested tool was not found on the server.
    ToolNotFound { tool_name: String },
}

impl std::fmt::Display for McpCallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Timeout { elapsed } => {
                write!(f, "MCP call timed out after {:.1}s", elapsed.as_secs_f64())
            }
            Self::ConnectionFailed { reason } => {
                write!(f, "MCP connection failed: {}", reason)
            }
            Self::InvalidResponse { detail } => {
                write!(f, "MCP invalid response: {}", detail)
            }
            Self::ToolNotFound { tool_name } => {
                write!(f, "MCP tool not found: {}", tool_name)
            }
        }
    }
}

/// Format a tool call into a human-readable string for logging or display.
pub fn format_tool_call(call: &McpToolCall) -> String {
    let args_str = if call.arguments.is_empty() {
        "{}".to_string()
    } else {
        let pairs: Vec<String> = call
            .arguments
            .iter()
            .map(|(k, v)| {
                let display_val = if v.len() > 50 {
                    format!("{}...", crate::utils::truncate::safe_truncate(v, 47))
                } else {
                    v.clone()
                };
                format!("{}={}", k, display_val)
            })
            .collect();
        format!("{{ {} }}", pairs.join(", "))
    };

    format!(
        "[{}] {}({}) timeout={}s",
        call.server_name,
        call.tool_name,
        args_str,
        call.timeout.as_secs(),
    )
}

/// Parse a raw response string into an `McpToolResultMsg`.
///
/// Expected format is a simple text body. If the body starts with "ERROR:" it is
/// treated as an error result.
pub fn parse_tool_result(raw: &str, duration: Duration) -> McpToolResultMsg {
    let trimmed = raw.trim();
    if let Some(stripped) = trimmed.strip_prefix("ERROR:") {
        McpToolResultMsg::error(stripped.trim(), duration)
    } else {
        McpToolResultMsg::success(trimmed, duration)
    }
}

/// Check whether a duration exceeds the tool call's timeout.
pub fn check_timeout(call: &McpToolCall, elapsed: Duration) -> Result<(), McpCallError> {
    if elapsed > call.timeout {
        Err(McpCallError::Timeout { elapsed })
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tool_call_builder() {
        let call = McpToolCall::new("srv", "read_file")
            .with_argument("path", "/tmp/a.txt")
            .with_timeout(Duration::from_secs(10));

        assert_eq!(call.server_name, "srv");
        assert_eq!(call.tool_name, "read_file");
        assert_eq!(call.arguments.get("path").unwrap(), "/tmp/a.txt");
        assert_eq!(call.timeout, Duration::from_secs(10));
    }

    #[test]
    fn test_tool_call_with_arguments_map() {
        let mut args = HashMap::new();
        args.insert("a".into(), "1".into());
        args.insert("b".into(), "2".into());
        let call = McpToolCall::new("s", "t").with_arguments(args);
        assert_eq!(call.arguments.len(), 2);
    }

    #[test]
    fn test_result_success() {
        let r = McpToolResultMsg::success("hello", Duration::from_millis(100));
        assert!(!r.is_error);
        assert_eq!(r.content, "hello");
        assert_eq!(r.duration, Duration::from_millis(100));
    }

    #[test]
    fn test_result_error() {
        let r = McpToolResultMsg::error("fail", Duration::from_millis(50));
        assert!(r.is_error);
        assert_eq!(r.content, "fail");
    }

    #[test]
    fn test_result_with_metadata() {
        let r = McpToolResultMsg::success("ok", Duration::from_millis(10))
            .with_metadata("version", "1.0");
        assert_eq!(r.metadata.get("version").unwrap(), "1.0");
    }

    #[test]
    fn test_format_tool_call_no_args() {
        let call = McpToolCall::new("my_server", "ping");
        let formatted = format_tool_call(&call);
        assert!(formatted.contains("[my_server]"));
        assert!(formatted.contains("ping"));
        assert!(formatted.contains("{}"));
    }

    #[test]
    fn test_format_tool_call_with_args() {
        let call = McpToolCall::new("s", "read")
            .with_argument("path", "/a.txt");
        let formatted = format_tool_call(&call);
        assert!(formatted.contains("path=/a.txt"));
    }

    #[test]
    fn test_format_tool_call_truncates_long_values() {
        let long_val = "x".repeat(100);
        let call = McpToolCall::new("s", "t")
            .with_argument("data", &long_val);
        let formatted = format_tool_call(&call);
        assert!(formatted.contains("..."));
        // The truncated display should be shorter than 55 chars for the value part.
        assert!(!formatted.contains(&long_val));
    }

    #[test]
    fn test_parse_tool_result_success() {
        let r = parse_tool_result("  file contents here  ", Duration::from_millis(20));
        assert!(!r.is_error);
        assert_eq!(r.content, "file contents here");
    }

    #[test]
    fn test_parse_tool_result_error() {
        let r = parse_tool_result("ERROR: not found", Duration::from_millis(5));
        assert!(r.is_error);
        assert_eq!(r.content, "not found");
    }

    #[test]
    fn test_check_timeout_within() {
        let call = McpToolCall::new("s", "t").with_timeout(Duration::from_secs(10));
        assert!(check_timeout(&call, Duration::from_secs(5)).is_ok());
    }

    #[test]
    fn test_check_timeout_exceeded() {
        let call = McpToolCall::new("s", "t").with_timeout(Duration::from_secs(2));
        let result = check_timeout(&call, Duration::from_secs(3));
        assert!(matches!(result, Err(McpCallError::Timeout { .. })));
    }

    #[test]
    fn test_mcp_call_error_display() {
        let e = McpCallError::Timeout {
            elapsed: Duration::from_secs(5),
        };
        assert!(e.to_string().contains("timed out"));

        let e = McpCallError::ToolNotFound {
            tool_name: "xyz".into(),
        };
        assert!(e.to_string().contains("xyz"));
    }
}
