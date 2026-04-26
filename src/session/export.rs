//! Session export — convert message history to various output formats.
//!
//! Supports JSON, Markdown, plain text, and basic HTML output.

/// Target export format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Json,
    Markdown,
    Text,
    Html,
}

/// Options controlling what is included in the export.
#[derive(Debug, Clone)]
pub struct ExportConfig {
    pub format: ExportFormat,
    pub include_system: bool,
    pub include_tool_calls: bool,
    pub include_timestamps: bool,
}

impl Default for ExportConfig {
    fn default() -> Self {
        Self {
            format: ExportFormat::Markdown,
            include_system: false,
            include_tool_calls: true,
            include_timestamps: true,
        }
    }
}

/// Export messages according to the given config.
pub fn export_session(messages: &[serde_json::Value], config: &ExportConfig) -> String {
    match config.format {
        ExportFormat::Json => export_to_json(messages),
        ExportFormat::Markdown => export_to_markdown(messages, config),
        ExportFormat::Text => export_to_text(messages),
        ExportFormat::Html => export_to_html(messages),
    }
}

/// Export as pretty-printed JSON.
pub fn export_to_json(messages: &[serde_json::Value]) -> String {
    serde_json::to_string_pretty(messages).unwrap_or_else(|_| "[]".to_string())
}

/// Export as Markdown.
pub fn export_to_markdown(messages: &[serde_json::Value], config: &ExportConfig) -> String {
    let mut out = String::from("# Chat Session\n\n");
    for msg in messages {
        let role = msg
            .get("role")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown");

        if role == "system" && !config.include_system {
            continue;
        }

        out.push_str(&format!("## {}\n\n", capitalize(role)));

        if config.include_timestamps {
            if let Some(ts) = msg.get("timestamp").and_then(|v| v.as_str()) {
                out.push_str(&format!("*{}*\n\n", ts));
            }
        }

        let text = extract_text(msg);
        if !text.is_empty() {
            out.push_str(&text);
            out.push_str("\n\n");
        }

        if config.include_tool_calls {
            if let Some(tools) = msg.get("tool_calls").and_then(|v| v.as_array()) {
                for tool in tools {
                    let name = tool
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("tool");
                    out.push_str(&format!("**Tool: {}**\n\n", name));
                }
            }
        }

        out.push_str("---\n\n");
    }
    out
}

/// Export as plain text.
pub fn export_to_text(messages: &[serde_json::Value]) -> String {
    let mut out = String::new();
    for msg in messages {
        let role = msg
            .get("role")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown");
        let text = extract_text(msg);
        out.push_str(&format!("[{}]\n{}\n\n", role.to_uppercase(), text));
    }
    out
}

/// Export as basic HTML.
pub fn export_to_html(messages: &[serde_json::Value]) -> String {
    let mut out = String::from(
        "<!DOCTYPE html>\n<html>\n<head>\n\
         <meta charset=\"utf-8\">\n\
         <title>Chat Session</title>\n\
         <style>\n\
         body { font-family: sans-serif; max-width: 800px; margin: 0 auto; padding: 20px; }\n\
         .message { margin-bottom: 16px; padding: 12px; border-radius: 8px; }\n\
         .user { background: #e3f2fd; }\n\
         .assistant { background: #f5f5f5; }\n\
         .system { background: #fff3e0; }\n\
         .role { font-weight: bold; margin-bottom: 4px; }\n\
         </style>\n\
         </head>\n<body>\n<h1>Chat Session</h1>\n",
    );

    for msg in messages {
        let role = msg
            .get("role")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown");
        let text = extract_text(msg);
        let escaped = html_escape(&text);
        out.push_str(&format!(
            "<div class=\"message {}\">\n\
             <div class=\"role\">{}</div>\n\
             <div>{}</div>\n\
             </div>\n",
            role,
            capitalize(role),
            escaped.replace('\n', "<br>"),
        ));
    }

    out.push_str("</body>\n</html>\n");
    out
}

// ── helpers ─────────────────────────────────────────────────────────

fn extract_text(msg: &serde_json::Value) -> String {
    // Try "content" as string
    if let Some(s) = msg.get("content").and_then(|v| v.as_str()) {
        return s.to_string();
    }
    // Try "content" as array of blocks
    if let Some(arr) = msg.get("content").and_then(|v| v.as_array()) {
        let parts: Vec<String> = arr
            .iter()
            .filter_map(|b| {
                if b.get("type").and_then(|v| v.as_str()) == Some("text") {
                    b.get("text").and_then(|v| v.as_str()).map(String::from)
                } else {
                    b.get("text").and_then(|v| v.as_str()).map(String::from)
                }
            })
            .collect();
        return parts.join("\n");
    }
    String::new()
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        None => String::new(),
        Some(f) => f.to_uppercase().to_string() + c.as_str(),
    }
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample_messages() -> Vec<serde_json::Value> {
        vec![
            json!({"role": "user", "content": "Hello"}),
            json!({"role": "assistant", "content": "Hi there!"}),
        ]
    }

    #[test]
    fn test_export_json() {
        let msgs = sample_messages();
        let out = export_to_json(&msgs);
        assert!(out.contains("\"Hello\""));
        assert!(out.contains("\"Hi there!\""));
        // Should be valid JSON
        let parsed: Vec<serde_json::Value> = serde_json::from_str(&out).unwrap();
        assert_eq!(parsed.len(), 2);
    }

    #[test]
    fn test_export_markdown() {
        let msgs = sample_messages();
        let config = ExportConfig {
            format: ExportFormat::Markdown,
            include_system: false,
            include_tool_calls: true,
            include_timestamps: false,
        };
        let out = export_to_markdown(&msgs, &config);
        assert!(out.contains("## User"));
        assert!(out.contains("## Assistant"));
        assert!(out.contains("Hello"));
    }

    #[test]
    fn test_export_text() {
        let msgs = sample_messages();
        let out = export_to_text(&msgs);
        assert!(out.contains("[USER]"));
        assert!(out.contains("[ASSISTANT]"));
        assert!(out.contains("Hello"));
    }

    #[test]
    fn test_export_html() {
        let msgs = sample_messages();
        let out = export_to_html(&msgs);
        assert!(out.contains("<!DOCTYPE html>"));
        assert!(out.contains("Hello"));
        assert!(out.contains("Hi there!"));
    }

    #[test]
    fn test_export_session_dispatches() {
        let msgs = sample_messages();
        let config = ExportConfig {
            format: ExportFormat::Text,
            ..Default::default()
        };
        let out = export_session(&msgs, &config);
        assert!(out.contains("[USER]"));
    }

    #[test]
    fn test_export_markdown_excludes_system() {
        let msgs = vec![
            json!({"role": "system", "content": "secret"}),
            json!({"role": "user", "content": "hi"}),
        ];
        let config = ExportConfig {
            format: ExportFormat::Markdown,
            include_system: false,
            include_tool_calls: false,
            include_timestamps: false,
        };
        let out = export_to_markdown(&msgs, &config);
        assert!(!out.contains("secret"));
        assert!(out.contains("hi"));
    }

    #[test]
    fn test_html_escapes_special_chars() {
        let msgs = vec![json!({"role": "user", "content": "<script>alert('xss')</script>"})];
        let out = export_to_html(&msgs);
        assert!(!out.contains("<script>"));
        assert!(out.contains("&lt;script&gt;"));
    }

    #[test]
    fn test_export_empty_messages() {
        let out = export_to_json(&[]);
        assert_eq!(out, "[]");
    }
}
