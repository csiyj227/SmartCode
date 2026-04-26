//! `/export` command -- export conversation
//!
//! Exports the current conversation in JSON, Markdown, HTML, or plain text
//! format. Supports path validation, template-based export, and metadata
//! inclusion.

use async_trait::async_trait;
use super::types::*;

/// Supported export formats
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ExportFormat {
    Json,
    Markdown,
    Text,
    Html,
}

impl ExportFormat {
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "" | "json" => Some(Self::Json),
            "md" | "markdown" => Some(Self::Markdown),
            "txt" | "text" | "plain" => Some(Self::Text),
            "html" | "htm" => Some(Self::Html),
            _ => None,
        }
    }

    pub fn extension(&self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Markdown => "md",
            Self::Text => "txt",
            Self::Html => "html",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Json => "JSON",
            Self::Markdown => "Markdown",
            Self::Text => "Plain Text",
            Self::Html => "HTML",
        }
    }

    pub fn content_type(&self) -> &'static str {
        match self {
            Self::Json => "application/json",
            Self::Markdown => "text/markdown",
            Self::Text => "text/plain",
            Self::Html => "text/html",
        }
    }
}

/// A message in the conversation for export purposes.
#[derive(Debug, Clone)]
pub struct ExportMessage {
    pub role: String,
    pub content: String,
    pub timestamp: Option<u64>,
    pub tool_calls: Vec<ExportToolCall>,
}

impl ExportMessage {
    /// Create a user message.
    pub fn user(content: &str) -> Self {
        Self {
            role: "user".to_string(),
            content: content.to_string(),
            timestamp: Some(current_timestamp()),
            tool_calls: Vec::new(),
        }
    }

    /// Create an assistant message.
    pub fn assistant(content: &str) -> Self {
        Self {
            role: "assistant".to_string(),
            content: content.to_string(),
            timestamp: Some(current_timestamp()),
            tool_calls: Vec::new(),
        }
    }

    /// Create an assistant message with tool calls.
    pub fn assistant_with_tools(content: &str, tool_calls: Vec<ExportToolCall>) -> Self {
        Self {
            role: "assistant".to_string(),
            content: content.to_string(),
            timestamp: Some(current_timestamp()),
            tool_calls,
        }
    }
}

/// A tool call record for export.
#[derive(Debug, Clone)]
pub struct ExportToolCall {
    pub name: String,
    pub input: String,
    pub output: String,
    pub is_error: bool,
}

/// Export metadata included in all formats.
#[derive(Debug, Clone)]
pub struct ExportMetadata {
    pub export_version: String,
    pub model: String,
    pub provider: String,
    pub session_id: Option<String>,
    pub cwd: String,
    pub permission_mode: String,
    pub exported_at: u64,
    pub total_messages: usize,
    pub total_cost_usd: Option<f64>,
}

impl ExportMetadata {
    /// Build metadata from command context and messages.
    pub fn from_context(ctx: &CommandContext, message_count: usize) -> Self {
        Self {
            export_version: "1.0".to_string(),
            model: ctx.model.clone(),
            provider: ctx.provider.clone(),
            session_id: ctx.session_id.clone(),
            cwd: ctx.cwd.clone(),
            permission_mode: ctx.permission_mode.clone(),
            exported_at: current_timestamp(),
            total_messages: message_count,
            total_cost_usd: None,
        }
    }

    /// Set the total cost.
    pub fn with_cost(mut self, cost: f64) -> Self {
        self.total_cost_usd = Some(cost);
        self
    }
}

/// Get the current unix timestamp.
fn current_timestamp() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// Validate an output path for writing.
pub fn validate_output_path(path: &std::path::Path) -> Result<(), String> {
    // Check that the parent directory exists
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            return Err(format!(
                "Parent directory does not exist: {}",
                parent.display()
            ));
        }
        // Check write permission by trying to get metadata
        if parent.exists() && parent.metadata().map(|m| m.permissions().readonly()).unwrap_or(false) {
            return Err(format!(
                "Parent directory is read-only: {}",
                parent.display()
            ));
        }
    }

    // Warn if the file already exists
    if path.exists() {
        // We allow overwrite but could warn
    }

    // Check for suspicious filenames
    let filename = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("");
    if filename.starts_with('.') {
        return Err("Output filename should not start with a dot".to_string());
    }
    if filename.is_empty() {
        return Err("Output filename is empty".to_string());
    }

    Ok(())
}

/// Generate an export filename with timestamp.
pub fn generate_filename(format: ExportFormat) -> String {
    let timestamp = current_timestamp();
    format!("smartcode-export-{}.{}", timestamp, format.extension())
}

/// Build JSON export content.
fn build_json_content(messages: &[ExportMessage], meta: &ExportMetadata) -> String {
    let msg_json: Vec<serde_json::Value> = messages
        .iter()
        .map(|m| {
            let mut obj = serde_json::json!({
                "role": m.role,
                "content": m.content,
            });
            if let Some(ts) = m.timestamp {
                obj["timestamp"] = serde_json::json!(ts);
            }
            if !m.tool_calls.is_empty() {
                let tools: Vec<serde_json::Value> = m
                    .tool_calls
                    .iter()
                    .map(|tc| {
                        serde_json::json!({
                            "name": tc.name,
                            "input": tc.input,
                            "output": tc.output,
                            "is_error": tc.is_error,
                        })
                    })
                    .collect();
                obj["tool_calls"] = serde_json::json!(tools);
            }
            obj
        })
        .collect();

    let json = serde_json::json!({
        "export_version": meta.export_version,
        "model": meta.model,
        "provider": meta.provider,
        "session_id": meta.session_id,
        "cwd": meta.cwd,
        "messages": msg_json,
        "metadata": {
            "exported_at": meta.exported_at,
            "permission_mode": meta.permission_mode,
            "total_messages": meta.total_messages,
            "total_cost_usd": meta.total_cost_usd,
        }
    });
    serde_json::to_string_pretty(&json).unwrap_or_else(|_| "{}".to_string())
}

/// Build Markdown export content.
fn build_markdown_content(messages: &[ExportMessage], meta: &ExportMetadata) -> String {
    let mut lines = Vec::new();

    lines.push("# SmartCode Conversation Export".to_string());
    lines.push(String::new());
    lines.push(format!("**Model:** {}", meta.model));
    lines.push(format!("**Provider:** {}", meta.provider));
    lines.push(format!("**Directory:** {}", meta.cwd));
    if let Some(ref sid) = meta.session_id {
        lines.push(format!("**Session:** {}", sid));
    }
    if let Some(cost) = meta.total_cost_usd {
        lines.push(format!("**Total Cost:** ${:.4}", cost));
    }
    lines.push(String::new());
    lines.push("---".to_string());
    lines.push(String::new());

    if messages.is_empty() {
        lines.push("*No messages in current session.*".to_string());
    } else {
        for (i, msg) in messages.iter().enumerate() {
            let role_label = match msg.role.as_str() {
                "user" => "User",
                "assistant" => "Assistant",
                "system" => "System",
                other => other,
            };

            lines.push(format!("### {} (Message {})", role_label, i + 1));
            lines.push(String::new());
            lines.push(msg.content.clone());
            lines.push(String::new());

            for tc in &msg.tool_calls {
                let status = if tc.is_error { "Error" } else { "OK" };
                lines.push(format!("> **Tool:** `{}` [{}]", tc.name, status));
                lines.push("> ".to_string());
                if !tc.input.is_empty() {
                    lines.push("> Input:".to_string());
                    lines.push("> ```".to_string());
                    for input_line in tc.input.lines() {
                        lines.push(format!("> {}", input_line));
                    }
                    lines.push("> ```".to_string());
                }
                if !tc.output.is_empty() {
                    lines.push("> Output:".to_string());
                    lines.push("> ```".to_string());
                    for output_line in tc.output.lines().take(20) {
                        lines.push(format!("> {}", output_line));
                    }
                    let line_count = tc.output.lines().count();
                    if line_count > 20 {
                        lines.push(format!("> ... ({} more lines)", line_count - 20));
                    }
                    lines.push("> ```".to_string());
                }
                lines.push(String::new());
            }
        }
    }

    lines.push(String::new());
    lines.push(format!(
        "*Exported at {} | {} messages*",
        meta.exported_at, meta.total_messages
    ));

    lines.join("\n")
}

/// Build plain text export content.
fn build_text_content(messages: &[ExportMessage], meta: &ExportMetadata) -> String {
    let mut lines = Vec::new();

    lines.push("SmartCode Conversation Export".to_string());
    lines.push("=".repeat(40));
    lines.push(format!("Model: {}", meta.model));
    lines.push(format!("Provider: {}", meta.provider));
    lines.push(format!("Directory: {}", meta.cwd));
    if let Some(ref sid) = meta.session_id {
        lines.push(format!("Session: {}", sid));
    }
    if let Some(cost) = meta.total_cost_usd {
        lines.push(format!("Total Cost: ${:.4}", cost));
    }
    lines.push(String::new());

    if messages.is_empty() {
        lines.push("(No messages in current session)".to_string());
    } else {
        for (i, msg) in messages.iter().enumerate() {
            let role_label = match msg.role.as_str() {
                "user" => "User",
                "assistant" => "Assistant",
                "system" => "System",
                other => other,
            };
            lines.push(format!("[{}] {} :", role_label, i + 1));
            lines.push(msg.content.clone());

            for tc in &msg.tool_calls {
                let status = if tc.is_error { "ERROR" } else { "OK" };
                lines.push(format!("  Tool: {} [{}]", tc.name, status));
                if !tc.input.is_empty() {
                    lines.push(format!("    Input: {}", tc.input));
                }
                if !tc.output.is_empty() {
                    let preview: String = tc.output.lines().take(5).collect::<Vec<_>>().join("\n    ");
                    lines.push(format!("    Output: {}", preview));
                    let count = tc.output.lines().count();
                    if count > 5 {
                        lines.push(format!("    ... ({} more lines)", count - 5));
                    }
                }
            }
            lines.push(String::new());
        }
    }

    lines.join("\n")
}

/// Build HTML export content.
fn build_html_content(messages: &[ExportMessage], meta: &ExportMetadata) -> String {
    let mut html = String::new();

    html.push_str("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n");
    html.push_str("<meta charset=\"UTF-8\">\n");
    html.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\">\n");
    html.push_str("<title>SmartCode Conversation Export</title>\n");
    html.push_str("<style>\n");
    html.push_str("body { font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif; max-width: 800px; margin: 0 auto; padding: 20px; background: #1a1a2e; color: #e0e0e0; }\n");
    html.push_str(".meta { color: #888; font-size: 0.9em; margin-bottom: 20px; padding: 10px; background: #16213e; border-radius: 8px; }\n");
    html.push_str(".message { margin: 15px 0; padding: 12px; border-radius: 8px; }\n");
    html.push_str(".user { background: #16213e; border-left: 3px solid #0f3460; }\n");
    html.push_str(".assistant { background: #1a1a2e; border-left: 3px solid #533483; }\n");
    html.push_str(".role { font-weight: bold; margin-bottom: 5px; color: #e94560; }\n");
    html.push_str(".tool { background: #0f3460; padding: 8px; border-radius: 4px; margin: 8px 0; font-family: monospace; font-size: 0.9em; }\n");
    html.push_str(".tool-error { border-left: 3px solid #e94560; }\n");
    html.push_str("pre { background: #16213e; padding: 10px; border-radius: 4px; overflow-x: auto; }\n");
    html.push_str("</style>\n</head>\n<body>\n");

    html.push_str("<h1>SmartCode Conversation Export</h1>\n");
    html.push_str("<div class=\"meta\">\n");
    html.push_str(&format!("<p><strong>Model:</strong> {}</p>\n", html_escape(&meta.model)));
    html.push_str(&format!("<p><strong>Provider:</strong> {}</p>\n", html_escape(&meta.provider)));
    html.push_str(&format!("<p><strong>Directory:</strong> {}</p>\n", html_escape(&meta.cwd)));
    if let Some(ref sid) = meta.session_id {
        html.push_str(&format!("<p><strong>Session:</strong> {}</p>\n", html_escape(sid)));
    }
    if let Some(cost) = meta.total_cost_usd {
        html.push_str(&format!("<p><strong>Cost:</strong> ${:.4}</p>\n", cost));
    }
    html.push_str("</div>\n");

    if messages.is_empty() {
        html.push_str("<p><em>No messages in current session.</em></p>\n");
    } else {
        for msg in messages {
            let class = match msg.role.as_str() {
                "user" => "message user",
                "assistant" => "message assistant",
                _ => "message",
            };
            let role_label = match msg.role.as_str() {
                "user" => "User",
                "assistant" => "Assistant",
                "system" => "System",
                other => other,
            };
            html.push_str(&format!("<div class=\"{}\">\n", class));
            html.push_str(&format!("<div class=\"role\">{}</div>\n", html_escape(role_label)));
            html.push_str(&format!("<div>{}</div>\n", html_escape_multiline(&msg.content)));

            for tc in &msg.tool_calls {
                let tool_class = if tc.is_error { "tool tool-error" } else { "tool" };
                html.push_str(&format!("<div class=\"{}\">\n", tool_class));
                html.push_str(&format!("<strong>{}</strong>", html_escape(&tc.name)));
                if !tc.input.is_empty() {
                    html.push_str(&format!("<pre>{}</pre>\n", html_escape(&tc.input)));
                }
                if !tc.output.is_empty() {
                    html.push_str(&format!("<pre>{}</pre>\n", html_escape(&tc.output)));
                }
                html.push_str("</div>\n");
            }

            html.push_str("</div>\n");
        }
    }

    html.push_str(&format!(
        "<footer class=\"meta\"><p>Exported at {} | {} messages</p></footer>\n",
        meta.exported_at, meta.total_messages
    ));
    html.push_str("</body>\n</html>\n");

    html
}

/// Escape HTML special characters.
fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// Escape HTML and convert newlines to `<br>` tags.
fn html_escape_multiline(s: &str) -> String {
    html_escape(s).replace('\n', "<br>\n")
}

/// Build export content for the given format using messages and metadata.
pub fn build_export_content(
    format: ExportFormat,
    messages: &[ExportMessage],
    meta: &ExportMetadata,
) -> String {
    match format {
        ExportFormat::Json => build_json_content(messages, meta),
        ExportFormat::Markdown => build_markdown_content(messages, meta),
        ExportFormat::Text => build_text_content(messages, meta),
        ExportFormat::Html => build_html_content(messages, meta),
    }
}

/// Build export content from context only (for backward compatibility
/// when no messages are available).
fn build_export_content_from_ctx(format: ExportFormat, ctx: &CommandContext) -> String {
    let meta = ExportMetadata::from_context(ctx, 0);
    build_export_content(format, &[], &meta)
}

/// Export conversation command
pub struct ExportCommand;

impl ExportCommand {
    /// Return command metadata
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "export",
            aliases: &[],
            description: "Export conversation",
            usage: "/export [json|md|txt|html] [path]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for ExportCommand {
    async fn execute(&self, args: &str, ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let args = args.trim();

        // Parse format and optional output path
        let parts: Vec<&str> = args.splitn(2, ' ').collect();
        let format_str = parts.first().copied().unwrap_or("");
        let custom_path = parts.get(1).map(|s| s.trim());

        let format = ExportFormat::from_str(format_str).ok_or_else(|| {
            format!(
                "Unsupported export format: '{}'. Available: json, md, txt, html",
                format_str
            )
        })?;

        let filename = match custom_path {
            Some(p) if !p.is_empty() => p.to_string(),
            _ => generate_filename(format),
        };

        // Build the output path and validate it
        let output_path = if std::path::Path::new(&filename).is_absolute() {
            std::path::PathBuf::from(&filename)
        } else {
            std::path::Path::new(&ctx.cwd).join(&filename)
        };

        validate_output_path(&output_path).map_err(|e| format!("Invalid output path: {}", e))?;

        let content = build_export_content_from_ctx(format, ctx);

        // Write the file
        match std::fs::write(&output_path, &content) {
            Ok(_) => {
                let size = content.len();
                Ok(CommandResult::Message(format!(
                    "Conversation exported successfully!\n\n\
                     Format: {} ({})\n\
                     File: {}\n\
                     Size: {} bytes\n\
                     Content-Type: {}",
                    format.label(),
                    format.extension(),
                    output_path.display(),
                    size,
                    format.content_type(),
                )))
            }
            Err(e) => {
                // If writing fails, still show the content
                Ok(CommandResult::Message(format!(
                    "Could not write to '{}': {}\n\n\
                     Export content ({}):\n{}",
                    output_path.display(),
                    e,
                    format.label(),
                    content,
                )))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = ExportCommand::meta();
        assert_eq!(meta.name, "export");
    }

    #[test]
    fn test_export_format_from_str() {
        assert_eq!(ExportFormat::from_str(""), Some(ExportFormat::Json));
        assert_eq!(ExportFormat::from_str("json"), Some(ExportFormat::Json));
        assert_eq!(ExportFormat::from_str("md"), Some(ExportFormat::Markdown));
        assert_eq!(
            ExportFormat::from_str("markdown"),
            Some(ExportFormat::Markdown)
        );
        assert_eq!(ExportFormat::from_str("txt"), Some(ExportFormat::Text));
        assert_eq!(ExportFormat::from_str("html"), Some(ExportFormat::Html));
        assert_eq!(ExportFormat::from_str("htm"), Some(ExportFormat::Html));
        assert_eq!(ExportFormat::from_str("invalid"), None);
    }

    #[test]
    fn test_export_format_extension() {
        assert_eq!(ExportFormat::Json.extension(), "json");
        assert_eq!(ExportFormat::Markdown.extension(), "md");
        assert_eq!(ExportFormat::Text.extension(), "txt");
        assert_eq!(ExportFormat::Html.extension(), "html");
    }

    #[test]
    fn test_export_format_label() {
        assert_eq!(ExportFormat::Json.label(), "JSON");
        assert_eq!(ExportFormat::Html.label(), "HTML");
    }

    #[test]
    fn test_export_format_content_type() {
        assert_eq!(ExportFormat::Json.content_type(), "application/json");
        assert_eq!(ExportFormat::Html.content_type(), "text/html");
    }

    #[test]
    fn test_generate_filename() {
        let name = generate_filename(ExportFormat::Json);
        assert!(name.starts_with("smartcode-export-"));
        assert!(name.ends_with(".json"));

        let html_name = generate_filename(ExportFormat::Html);
        assert!(html_name.ends_with(".html"));
    }

    #[test]
    fn test_build_json_content_empty_messages() {
        let meta = ExportMetadata::from_context(
            &CommandContext::new("/tmp".into(), "smartcode-3".into(), "anthropic".into()),
            0,
        );
        let content = build_json_content(&[], &meta);
        assert!(content.contains("smartcode-3"));
        assert!(content.contains("export_version"));
        assert!(content.contains("\"messages\": []"));
    }

    #[test]
    fn test_build_json_content_with_messages() {
        let meta = ExportMetadata::from_context(
            &CommandContext::new("/tmp".into(), "smartcode-3".into(), "anthropic".into()),
            2,
        );
        let messages = vec![
            ExportMessage::user("Hello"),
            ExportMessage::assistant("Hi there"),
        ];
        let content = build_json_content(&messages, &meta);
        assert!(content.contains("Hello"));
        assert!(content.contains("Hi there"));
        assert!(content.contains("\"role\": \"user\""));
        assert!(content.contains("\"role\": \"assistant\""));
    }

    #[test]
    fn test_build_json_content_with_tool_calls() {
        let meta = ExportMetadata::from_context(
            &CommandContext::new("/tmp".into(), "m".into(), "p".into()),
            1,
        );
        let messages = vec![ExportMessage::assistant_with_tools(
            "Let me check",
            vec![ExportToolCall {
                name: "bash".to_string(),
                input: "ls -la".to_string(),
                output: "file.txt".to_string(),
                is_error: false,
            }],
        )];
        let content = build_json_content(&messages, &meta);
        assert!(content.contains("tool_calls"));
        assert!(content.contains("bash"));
    }

    #[test]
    fn test_build_markdown_content() {
        let meta = ExportMetadata::from_context(
            &CommandContext::new("/tmp".into(), "smartcode-3".into(), "anthropic".into()),
            0,
        );
        let content = build_markdown_content(&[], &meta);
        assert!(content.contains("# SmartCode"));
        assert!(content.contains("smartcode-3"));
    }

    #[test]
    fn test_build_markdown_content_with_messages() {
        let meta = ExportMetadata::from_context(
            &CommandContext::new("/tmp".into(), "m".into(), "p".into()),
            1,
        );
        let messages = vec![ExportMessage::user("What is Rust?")];
        let content = build_markdown_content(&messages, &meta);
        assert!(content.contains("### User"));
        assert!(content.contains("What is Rust?"));
    }

    #[test]
    fn test_build_text_content() {
        let meta = ExportMetadata::from_context(
            &CommandContext::new("/tmp".into(), "m".into(), "p".into()),
            0,
        );
        let content = build_text_content(&[], &meta);
        assert!(content.contains("SmartCode Conversation Export"));
    }

    #[test]
    fn test_build_text_content_with_messages() {
        let meta = ExportMetadata::from_context(
            &CommandContext::new("/tmp".into(), "m".into(), "p".into()),
            1,
        );
        let messages = vec![ExportMessage::user("Hello")];
        let content = build_text_content(&messages, &meta);
        assert!(content.contains("[User]"));
        assert!(content.contains("Hello"));
    }

    #[test]
    fn test_build_html_content() {
        let meta = ExportMetadata::from_context(
            &CommandContext::new("/tmp".into(), "smartcode-3".into(), "anthropic".into()),
            0,
        );
        let content = build_html_content(&[], &meta);
        assert!(content.contains("<!DOCTYPE html>"));
        assert!(content.contains("SmartCode Conversation Export"));
        assert!(content.contains("smartcode-3"));
    }

    #[test]
    fn test_build_html_content_with_messages() {
        let meta = ExportMetadata::from_context(
            &CommandContext::new("/tmp".into(), "m".into(), "p".into()),
            2,
        );
        let messages = vec![
            ExportMessage::user("Hello <world>"),
            ExportMessage::assistant("Hi & welcome"),
        ];
        let content = build_html_content(&messages, &meta);
        assert!(content.contains("&lt;world&gt;")); // HTML escaped
        assert!(content.contains("&amp; welcome")); // HTML escaped
        assert!(content.contains("class=\"message user\""));
        assert!(content.contains("class=\"message assistant\""));
    }

    #[test]
    fn test_html_escape() {
        assert_eq!(html_escape("<script>"), "&lt;script&gt;");
        assert_eq!(html_escape("a&b"), "a&amp;b");
        assert_eq!(html_escape("\"hello\""), "&quot;hello&quot;");
    }

    #[test]
    fn test_html_escape_multiline() {
        let result = html_escape_multiline("line1\nline2");
        assert!(result.contains("<br>"));
    }

    #[test]
    fn test_validate_output_path_valid() {
        let path = std::path::Path::new("/tmp/test_export.json");
        assert!(validate_output_path(path).is_ok());
    }

    #[test]
    fn test_validate_output_path_empty_filename() {
        // A path with no filename component
        let path = std::path::Path::new("");
        let result = validate_output_path(path);
        assert!(result.is_err());
    }

    #[test]
    fn test_validate_output_path_dotfile() {
        let path = std::path::Path::new("/tmp/.hidden");
        let result = validate_output_path(path);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("dot"));
    }

    #[test]
    fn test_validate_output_path_nonexistent_parent() {
        let path = std::path::Path::new("/nonexistent_dir_xyz/file.json");
        let result = validate_output_path(path);
        assert!(result.is_err());
    }

    #[test]
    fn test_export_metadata_from_context() {
        let ctx = CommandContext::new("/tmp".into(), "smartcode-3".into(), "anthropic".into());
        let meta = ExportMetadata::from_context(&ctx, 5);
        assert_eq!(meta.model, "smartcode-3");
        assert_eq!(meta.total_messages, 5);
        assert!(meta.total_cost_usd.is_none());
    }

    #[test]
    fn test_export_metadata_with_cost() {
        let ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let meta = ExportMetadata::from_context(&ctx, 0).with_cost(1.25);
        assert_eq!(meta.total_cost_usd, Some(1.25));
    }

    #[test]
    fn test_export_message_constructors() {
        let user = ExportMessage::user("hello");
        assert_eq!(user.role, "user");
        assert_eq!(user.content, "hello");
        assert!(user.timestamp.is_some());

        let assistant = ExportMessage::assistant("hi");
        assert_eq!(assistant.role, "assistant");
        assert!(assistant.tool_calls.is_empty());
    }

    #[test]
    fn test_export_message_with_tools() {
        let msg = ExportMessage::assistant_with_tools(
            "checking",
            vec![ExportToolCall {
                name: "read".to_string(),
                input: "file.rs".to_string(),
                output: "fn main()".to_string(),
                is_error: false,
            }],
        );
        assert_eq!(msg.tool_calls.len(), 1);
        assert_eq!(msg.tool_calls[0].name, "read");
    }

    #[test]
    fn test_build_export_content_dispatches() {
        let meta = ExportMetadata::from_context(
            &CommandContext::new("/tmp".into(), "m".into(), "p".into()),
            0,
        );
        let json = build_export_content(ExportFormat::Json, &[], &meta);
        assert!(json.contains("export_version"));
        let md = build_export_content(ExportFormat::Markdown, &[], &meta);
        assert!(md.contains("# SmartCode"));
        let txt = build_export_content(ExportFormat::Text, &[], &meta);
        assert!(txt.contains("SmartCode Conversation"));
        let html = build_export_content(ExportFormat::Html, &[], &meta);
        assert!(html.contains("<!DOCTYPE"));
    }

    #[tokio::test]
    async fn test_execute_json() {
        let cmd = ExportCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("json", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("JSON") || msg.contains("json"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_html() {
        let cmd = ExportCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("html", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("HTML"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_invalid_format() {
        let cmd = ExportCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("xml", &mut ctx).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_execute_with_custom_path() {
        let cmd = ExportCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("json my-export.json", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("my-export.json"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[test]
    fn test_build_markdown_with_cost() {
        let ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let meta = ExportMetadata::from_context(&ctx, 0).with_cost(0.05);
        let content = build_markdown_content(&[], &meta);
        assert!(content.contains("$0.0500"));
    }

    #[test]
    fn test_build_html_with_tool_calls() {
        let meta = ExportMetadata::from_context(
            &CommandContext::new("/tmp".into(), "m".into(), "p".into()),
            1,
        );
        let messages = vec![ExportMessage::assistant_with_tools(
            "result",
            vec![ExportToolCall {
                name: "bash".to_string(),
                input: "echo <hello>".to_string(),
                output: "world".to_string(),
                is_error: true,
            }],
        )];
        let content = build_html_content(&messages, &meta);
        assert!(content.contains("tool-error"));
        assert!(content.contains("&lt;hello&gt;")); // HTML escaped
    }
}
