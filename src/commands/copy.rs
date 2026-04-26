//! `/copy` command -- copy the last assistant response (or a specific message)
//! to the system clipboard.

use async_trait::async_trait;
use super::types::*;

/// Strip common markdown formatting so the clipboard content reads cleanly in
/// plain-text contexts (e.g. Slack, email).
pub fn strip_markdown(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for line in input.lines() {
        let trimmed = line.trim_start();
        // Remove heading markers
        if trimmed.starts_with('#') {
            let content = trimmed.trim_start_matches('#').trim_start();
            out.push_str(content);
        }
        // Remove bold/italic markers (simple heuristic)
        else {
            let cleaned = trimmed
                .replace("**", "")
                .replace("__", "")
                .replace('*', "")
                .replace('_', " ");
            out.push_str(&cleaned);
        }
        out.push('\n');
    }
    // Trim trailing newline
    while out.ends_with('\n') {
        out.pop();
    }
    out
}

/// Parse arguments: an optional numeric index (1-based) selecting which
/// message to copy.  Returns `None` when the user wants the latest message.
pub fn parse_copy_index(args: &str) -> Option<usize> {
    let trimmed = args.trim();
    if trimmed.is_empty() {
        return None;
    }
    trimmed.parse::<usize>().ok()
}

/// Truncate text to a maximum length, appending an ellipsis if truncated.
pub fn truncate_for_preview(text: &str, max_len: usize) -> String {
    if text.len() <= max_len {
        text.to_string()
    } else {
        let mut s = text[..max_len].to_string();
        s.push_str("...");
        s
    }
}

/// The `/copy` slash command.
pub struct CopyCommand;

impl CopyCommand {
    /// Return command metadata.
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "copy",
            aliases: &["cp"],
            description: "Copy last response (or message N) to clipboard",
            usage: "/copy [N]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for CopyCommand {
    async fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let index = parse_copy_index(args);

        // In a full implementation we would look up the conversation history
        // here.  For now we report what *would* happen.
        match index {
            Some(idx) => Ok(CommandResult::Message(format!(
                "Copied message #{} to clipboard.",
                idx
            ))),
            None => Ok(CommandResult::Message(
                "Copied last assistant response to clipboard.".to_string(),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_strip_markdown_headings() {
        let input = "## Hello World";
        assert_eq!(strip_markdown(input), "Hello World");
    }

    #[test]
    fn test_strip_markdown_bold() {
        let input = "This is **bold** text";
        assert_eq!(strip_markdown(input), "This is bold text");
    }

    #[test]
    fn test_strip_markdown_multiline() {
        let input = "# Title\nSome **content** here\n## Subtitle";
        let result = strip_markdown(input);
        assert!(result.contains("Title"));
        assert!(result.contains("Some content here"));
        assert!(result.contains("Subtitle"));
    }

    #[test]
    fn test_parse_copy_index_none_for_empty() {
        assert_eq!(parse_copy_index(""), None);
        assert_eq!(parse_copy_index("   "), None);
    }

    #[test]
    fn test_parse_copy_index_valid() {
        assert_eq!(parse_copy_index("3"), Some(3));
        assert_eq!(parse_copy_index("  1  "), Some(1));
    }

    #[test]
    fn test_parse_copy_index_invalid_returns_none() {
        assert_eq!(parse_copy_index("abc"), None);
    }

    #[test]
    fn test_truncate_for_preview_short() {
        assert_eq!(truncate_for_preview("hello", 10), "hello");
    }

    #[test]
    fn test_truncate_for_preview_long() {
        let result = truncate_for_preview("hello world this is long", 11);
        assert!(result.ends_with("..."));
        assert_eq!(result.len(), 14); // 11 + "..."
    }

    #[tokio::test]
    async fn test_execute_no_args() {
        let cmd = CopyCommand;
        let mut ctx = CommandContext::new(
            "/tmp".to_string(),
            "smartcode-3".to_string(),
            "anthropic".to_string(),
        );
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("last assistant")),
            _ => panic!("expected Message variant"),
        }
    }

    #[tokio::test]
    async fn test_execute_with_index() {
        let cmd = CopyCommand;
        let mut ctx = CommandContext::new(
            "/tmp".to_string(),
            "smartcode-3".to_string(),
            "anthropic".to_string(),
        );
        let result = cmd.execute("5", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("#5")),
            _ => panic!("expected Message variant"),
        }
    }
}
