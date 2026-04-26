//! `/clear` command -- clear conversation history and/or terminal screen.

use async_trait::async_trait;
use super::types::*;

/// Supported clear targets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClearTarget {
    /// Clear only the conversation history.
    History,
    /// Clear only the terminal screen.
    Screen,
    /// Clear both history and screen (default).
    All,
}

/// Parse the user-supplied arguments into a `ClearTarget`.
pub fn parse_clear_args(args: &str) -> ClearTarget {
    let trimmed = args.trim().to_lowercase();
    match trimmed.as_str() {
        "--history" | "-h" | "history" => ClearTarget::History,
        "--screen" | "-s" | "screen" => ClearTarget::Screen,
        "--all" | "-a" | "all" | "" => ClearTarget::All,
        _ => ClearTarget::All,
    }
}

/// Build the ANSI escape sequence that clears the visible terminal.
pub fn clear_screen_sequence() -> &'static str {
    // ESC[2J clears the screen; ESC[H moves cursor to top-left.
    "\x1b[2J\x1b[H"
}

/// Build a human-readable summary of what was cleared.
pub fn clear_summary(target: &ClearTarget, history_len: usize) -> String {
    match target {
        ClearTarget::History => {
            format!("Cleared {} message(s) from conversation history.", history_len)
        }
        ClearTarget::Screen => "Terminal screen cleared.".to_string(),
        ClearTarget::All => {
            format!(
                "Terminal screen cleared. Cleared {} message(s) from conversation history.",
                history_len
            )
        }
    }
}

/// The `/clear` slash command.
pub struct ClearCommand;

impl ClearCommand {
    /// Return command metadata.
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "clear",
            aliases: &[],
            description: "Clear conversation history and/or terminal screen",
            usage: "/clear [--history | --screen | --all]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for ClearCommand {
    async fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let target = parse_clear_args(args);

        // In a real implementation the context would hold a mutable reference to
        // the conversation history.  Here we simulate the count as 0 because
        // the stub context does not carry history.
        let history_len: usize = 0;

        let needs_screen_clear = matches!(target, ClearTarget::Screen | ClearTarget::All);

        let mut output = String::new();
        if needs_screen_clear {
            output.push_str(clear_screen_sequence());
        }
        output.push_str(&clear_summary(&target, history_len));

        Ok(CommandResult::Message(output))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_clear_args_empty_defaults_to_all() {
        assert_eq!(parse_clear_args(""), ClearTarget::All);
    }

    #[test]
    fn test_parse_clear_args_history_flag() {
        assert_eq!(parse_clear_args("--history"), ClearTarget::History);
        assert_eq!(parse_clear_args("-h"), ClearTarget::History);
        assert_eq!(parse_clear_args("history"), ClearTarget::History);
    }

    #[test]
    fn test_parse_clear_args_screen_flag() {
        assert_eq!(parse_clear_args("--screen"), ClearTarget::Screen);
        assert_eq!(parse_clear_args("-s"), ClearTarget::Screen);
    }

    #[test]
    fn test_parse_clear_args_unknown_defaults_to_all() {
        assert_eq!(parse_clear_args("foobar"), ClearTarget::All);
    }

    #[test]
    fn test_clear_screen_sequence_non_empty() {
        let seq = clear_screen_sequence();
        assert!(seq.contains("\x1b[2J"));
        assert!(seq.contains("\x1b[H"));
    }

    #[test]
    fn test_clear_summary_history_only() {
        let s = clear_summary(&ClearTarget::History, 5);
        assert!(s.contains("5 message(s)"));
        assert!(!s.contains("screen"));
    }

    #[test]
    fn test_clear_summary_screen_only() {
        let s = clear_summary(&ClearTarget::Screen, 0);
        assert!(s.contains("screen"));
        assert!(!s.contains("message"));
    }

    #[test]
    fn test_clear_summary_all() {
        let s = clear_summary(&ClearTarget::All, 3);
        assert!(s.contains("screen"));
        assert!(s.contains("3 message(s)"));
    }

    #[tokio::test]
    async fn test_execute_returns_message() {
        let cmd = ClearCommand;
        let mut ctx = CommandContext::new(
            "/tmp".to_string(),
            "smartcode-3".to_string(),
            "anthropic".to_string(),
        );
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Cleared"));
            }
            _ => panic!("expected Message variant"),
        }
    }
}
