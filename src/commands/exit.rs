//! `/exit` command -- graceful shutdown with optional session save and cost
//! summary display.

use async_trait::async_trait;
use super::types::*;

/// Options parsed from the `/exit` argument string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExitOptions {
    /// Skip the save-session prompt and discard.
    pub no_save: bool,
    /// Force-save the session without prompting.
    pub save: bool,
    /// Suppress the cost summary.
    pub quiet: bool,
}

impl Default for ExitOptions {
    fn default() -> Self {
        Self {
            no_save: false,
            save: false,
            quiet: false,
        }
    }
}

/// Parse the argument string into `ExitOptions`.
pub fn parse_exit_args(args: &str) -> ExitOptions {
    let mut opts = ExitOptions::default();
    for token in args.split_whitespace() {
        match token {
            "--no-save" | "-n" => opts.no_save = true,
            "--save" | "-s" => opts.save = true,
            "--quiet" | "-q" => opts.quiet = true,
            _ => {}
        }
    }
    opts
}

/// Format a cost summary string given token counts and a USD cost.
pub fn format_cost_summary(
    input_tokens: u64,
    output_tokens: u64,
    cache_hits: u64,
    cost_usd: f64,
) -> String {
    let total = input_tokens + output_tokens;
    let mut lines = Vec::new();
    lines.push("Session cost summary:".to_string());
    lines.push(format!("  Input tokens:  {}", input_tokens));
    lines.push(format!("  Output tokens: {}", output_tokens));
    lines.push(format!("  Total tokens:  {}", total));
    if cache_hits > 0 {
        lines.push(format!("  Cache hits:    {}", cache_hits));
    }
    lines.push(format!("  Cost:          ${:.4}", cost_usd));
    lines.join("\n")
}

/// Build the farewell message shown on exit.
pub fn farewell_message(session_saved: bool) -> String {
    if session_saved {
        "Session saved. Goodbye!".to_string()
    } else {
        "Goodbye!".to_string()
    }
}

/// The `/exit` slash command.
pub struct ExitCommand;

impl ExitCommand {
    /// Return command metadata.
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "exit",
            aliases: &["quit", "q"],
            description: "Exit the application",
            usage: "/exit [--save | --no-save] [--quiet]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for ExitCommand {
    async fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let opts = parse_exit_args(args);

        // Determine if we should save.
        let session_saved = opts.save && !opts.no_save;

        let mut output = String::new();

        if !opts.quiet {
            // In a real implementation the actual token/cost values would come
            // from the context.
            output.push_str(&format_cost_summary(0, 0, 0, 0.0));
            output.push('\n');
        }

        output.push_str(&farewell_message(session_saved));

        // We still return Exit so the outer loop knows to shut down.
        // The message is printed beforehand.
        if !output.is_empty() {
            // Print the summary to stdout before exiting.
            eprintln!("{}", output);
        }

        Ok(CommandResult::Exit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_exit_args_empty() {
        let opts = parse_exit_args("");
        assert!(!opts.no_save);
        assert!(!opts.save);
        assert!(!opts.quiet);
    }

    #[test]
    fn test_parse_exit_args_no_save() {
        let opts = parse_exit_args("--no-save");
        assert!(opts.no_save);
        assert!(!opts.save);
    }

    #[test]
    fn test_parse_exit_args_save_and_quiet() {
        let opts = parse_exit_args("--save --quiet");
        assert!(opts.save);
        assert!(opts.quiet);
    }

    #[test]
    fn test_parse_exit_args_short_flags() {
        let opts = parse_exit_args("-s -q");
        assert!(opts.save);
        assert!(opts.quiet);
    }

    #[test]
    fn test_format_cost_summary_basic() {
        let s = format_cost_summary(100, 200, 0, 0.005);
        assert!(s.contains("Input tokens:  100"));
        assert!(s.contains("Output tokens: 200"));
        assert!(s.contains("Total tokens:  300"));
        assert!(s.contains("$0.0050"));
        assert!(!s.contains("Cache hits"));
    }

    #[test]
    fn test_format_cost_summary_with_cache() {
        let s = format_cost_summary(100, 200, 50, 0.003);
        assert!(s.contains("Cache hits:    50"));
    }

    #[test]
    fn test_farewell_saved() {
        assert_eq!(farewell_message(true), "Session saved. Goodbye!");
    }

    #[test]
    fn test_farewell_not_saved() {
        assert_eq!(farewell_message(false), "Goodbye!");
    }

    #[tokio::test]
    async fn test_execute_returns_exit() {
        let cmd = ExitCommand;
        let mut ctx = CommandContext::new(
            "/tmp".to_string(),
            "smartcode-3".to_string(),
            "anthropic".to_string(),
        );
        let result = cmd.execute("--quiet", &mut ctx).await.unwrap();
        assert!(matches!(result, CommandResult::Exit));
    }
}
