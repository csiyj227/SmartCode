//! Output formatter
//!
//! Defines `OutputStyle` enum and `OutputFormatter` trait with implementations
//! for Plain, Markdown, Json, and Streaming output styles.

use std::collections::HashMap;

/// Available output styles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OutputStyle {
    /// Plain text output, no formatting.
    Plain,
    /// Markdown-formatted output.
    Markdown,
    /// JSON-structured output.
    Json,
    /// Streaming output (partial tokens displayed as they arrive).
    Streaming,
}

impl OutputStyle {
    /// All available styles.
    pub fn all() -> &'static [OutputStyle] {
        &[
            OutputStyle::Plain,
            OutputStyle::Markdown,
            OutputStyle::Json,
            OutputStyle::Streaming,
        ]
    }

    /// Parse from a string name.
    pub fn from_name(name: &str) -> Option<OutputStyle> {
        match name.to_lowercase().as_str() {
            "plain" => Some(OutputStyle::Plain),
            "markdown" | "md" => Some(OutputStyle::Markdown),
            "json" => Some(OutputStyle::Json),
            "streaming" | "stream" => Some(OutputStyle::Streaming),
            _ => None,
        }
    }

    /// Return the name of this style.
    pub fn name(&self) -> &'static str {
        match self {
            OutputStyle::Plain => "plain",
            OutputStyle::Markdown => "markdown",
            OutputStyle::Json => "json",
            OutputStyle::Streaming => "streaming",
        }
    }
}

impl std::fmt::Display for OutputStyle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.name())
    }
}

/// Trait for formatting output in a given style.
pub trait OutputFormatter: Send + Sync {
    /// Format a message from the assistant.
    fn format_message(&self, message: &str) -> String;

    /// Format a tool call invocation.
    fn format_tool_call(&self, tool_name: &str, args: &HashMap<String, String>) -> String;

    /// Format an error message.
    fn format_error(&self, error: &str) -> String;

    /// Name of this formatter.
    fn style_name(&self) -> &str;
}

/// Plain text formatter — no decoration.
pub struct PlainFormatter;

impl OutputFormatter for PlainFormatter {
    fn format_message(&self, message: &str) -> String {
        message.to_string()
    }

    fn format_tool_call(&self, tool_name: &str, args: &HashMap<String, String>) -> String {
        let mut out = format!("Tool: {}\n", tool_name);
        for (k, v) in args {
            out.push_str(&format!("  {}: {}\n", k, v));
        }
        out
    }

    fn format_error(&self, error: &str) -> String {
        format!("Error: {}\n", error)
    }

    fn style_name(&self) -> &str {
        "plain"
    }
}

/// Markdown formatter — wraps output in Markdown syntax.
pub struct MarkdownFormatter;

impl OutputFormatter for MarkdownFormatter {
    fn format_message(&self, message: &str) -> String {
        // Messages are already expected to contain Markdown; just pass through
        format!("{}\n", message)
    }

    fn format_tool_call(&self, tool_name: &str, args: &HashMap<String, String>) -> String {
        let mut out = format!("### Tool: `{}`\n\n", tool_name);
        if !args.is_empty() {
            out.push_str("| Parameter | Value |\n|---|---|\n");
            let mut sorted_args: Vec<_> = args.iter().collect();
            sorted_args.sort_by_key(|(k, _)| k.to_string());
            for (k, v) in sorted_args {
                out.push_str(&format!("| `{}` | `{}` |\n", k, v));
            }
        }
        out.push('\n');
        out
    }

    fn format_error(&self, error: &str) -> String {
        format!("> **Error**: {}\n", error)
    }

    fn style_name(&self) -> &str {
        "markdown"
    }
}

/// JSON formatter — structured output.
pub struct JsonFormatter;

impl OutputFormatter for JsonFormatter {
    fn format_message(&self, message: &str) -> String {
        let obj = serde_json::json!({
            "type": "message",
            "content": message,
        });
        format!("{}\n", serde_json::to_string(&obj).unwrap_or_default())
    }

    fn format_tool_call(&self, tool_name: &str, args: &HashMap<String, String>) -> String {
        let obj = serde_json::json!({
            "type": "tool_call",
            "tool": tool_name,
            "arguments": args,
        });
        format!("{}\n", serde_json::to_string(&obj).unwrap_or_default())
    }

    fn format_error(&self, error: &str) -> String {
        let obj = serde_json::json!({
            "type": "error",
            "message": error,
        });
        format!("{}\n", serde_json::to_string(&obj).unwrap_or_default())
    }

    fn style_name(&self) -> &str {
        "json"
    }
}

/// Streaming formatter — prefixes partial output with stream markers.
pub struct StreamingFormatter;

impl OutputFormatter for StreamingFormatter {
    fn format_message(&self, message: &str) -> String {
        // Each line prefixed with a stream data marker (SSE-like)
        message
            .lines()
            .map(|line| format!("data: {}\n", line))
            .collect::<String>()
    }

    fn format_tool_call(&self, tool_name: &str, args: &HashMap<String, String>) -> String {
        let mut out = format!("event: tool_call\ndata: {}\n", tool_name);
        for (k, v) in args {
            out.push_str(&format!(" {}={}\n", k, v));
        }
        out.push('\n');
        out
    }

    fn format_error(&self, error: &str) -> String {
        format!("event: error\ndata: {}\n\n", error)
    }

    fn style_name(&self) -> &str {
        "streaming"
    }
}

/// Create a formatter for the given output style.
pub fn create_formatter(style: OutputStyle) -> Box<dyn OutputFormatter> {
    match style {
        OutputStyle::Plain => Box::new(PlainFormatter),
        OutputStyle::Markdown => Box::new(MarkdownFormatter),
        OutputStyle::Json => Box::new(JsonFormatter),
        OutputStyle::Streaming => Box::new(StreamingFormatter),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_output_style_from_name() {
        assert_eq!(OutputStyle::from_name("plain"), Some(OutputStyle::Plain));
        assert_eq!(OutputStyle::from_name("markdown"), Some(OutputStyle::Markdown));
        assert_eq!(OutputStyle::from_name("md"), Some(OutputStyle::Markdown));
        assert_eq!(OutputStyle::from_name("json"), Some(OutputStyle::Json));
        assert_eq!(OutputStyle::from_name("streaming"), Some(OutputStyle::Streaming));
        assert_eq!(OutputStyle::from_name("stream"), Some(OutputStyle::Streaming));
        assert_eq!(OutputStyle::from_name("unknown"), None);
    }

    #[test]
    fn test_output_style_name() {
        assert_eq!(OutputStyle::Plain.name(), "plain");
        assert_eq!(OutputStyle::Json.name(), "json");
    }

    #[test]
    fn test_output_style_display() {
        assert_eq!(format!("{}", OutputStyle::Markdown), "markdown");
    }

    #[test]
    fn test_output_style_all() {
        let all = OutputStyle::all();
        assert_eq!(all.len(), 4);
    }

    #[test]
    fn test_plain_format_message() {
        let f = PlainFormatter;
        assert_eq!(f.format_message("hello"), "hello");
    }

    #[test]
    fn test_plain_format_error() {
        let f = PlainFormatter;
        assert_eq!(f.format_error("oops"), "Error: oops\n");
    }

    #[test]
    fn test_plain_format_tool_call() {
        let f = PlainFormatter;
        let mut args = HashMap::new();
        args.insert("file".into(), "test.rs".into());
        let result = f.format_tool_call("read", &args);
        assert!(result.contains("Tool: read"));
        assert!(result.contains("file: test.rs"));
    }

    #[test]
    fn test_markdown_format_message() {
        let f = MarkdownFormatter;
        let result = f.format_message("hello world");
        assert!(result.contains("hello world"));
    }

    #[test]
    fn test_markdown_format_error() {
        let f = MarkdownFormatter;
        let result = f.format_error("something failed");
        assert!(result.contains("**Error**"));
        assert!(result.contains("something failed"));
    }

    #[test]
    fn test_markdown_format_tool_call() {
        let f = MarkdownFormatter;
        let mut args = HashMap::new();
        args.insert("path".into(), "/tmp".into());
        let result = f.format_tool_call("list_files", &args);
        assert!(result.contains("`list_files`"));
        assert!(result.contains("`path`"));
    }

    #[test]
    fn test_json_format_message() {
        let f = JsonFormatter;
        let result = f.format_message("test message");
        assert!(result.contains("\"type\":\"message\""));
        assert!(result.contains("test message"));
    }

    #[test]
    fn test_json_format_error() {
        let f = JsonFormatter;
        let result = f.format_error("bad request");
        assert!(result.contains("\"type\":\"error\""));
        assert!(result.contains("bad request"));
    }

    #[test]
    fn test_json_format_tool_call() {
        let f = JsonFormatter;
        let args = HashMap::new();
        let result = f.format_tool_call("search", &args);
        assert!(result.contains("\"type\":\"tool_call\""));
        assert!(result.contains("\"tool\":\"search\""));
    }

    #[test]
    fn test_streaming_format_message() {
        let f = StreamingFormatter;
        let result = f.format_message("line1\nline2");
        assert!(result.contains("data: line1"));
        assert!(result.contains("data: line2"));
    }

    #[test]
    fn test_streaming_format_error() {
        let f = StreamingFormatter;
        let result = f.format_error("timeout");
        assert!(result.contains("event: error"));
        assert!(result.contains("data: timeout"));
    }

    #[test]
    fn test_create_formatter_returns_correct_style() {
        let f = create_formatter(OutputStyle::Plain);
        assert_eq!(f.style_name(), "plain");

        let f = create_formatter(OutputStyle::Json);
        assert_eq!(f.style_name(), "json");
    }

    #[test]
    fn test_output_style_case_insensitive() {
        assert_eq!(OutputStyle::from_name("PLAIN"), Some(OutputStyle::Plain));
        assert_eq!(OutputStyle::from_name("Json"), Some(OutputStyle::Json));
        assert_eq!(OutputStyle::from_name("MARKDOWN"), Some(OutputStyle::Markdown));
    }
}
