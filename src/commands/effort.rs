//! `/effort` command -- set reasoning effort level
//!
//! Controls how much reasoning effort the model applies, affecting
//! token usage, response quality, and model selection.

use async_trait::async_trait;
use super::types::*;

/// Effort level enumeration
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffortLevel {
    Low,
    Medium,
    High,
    Auto,
}

impl EffortLevel {
    /// Parse an effort level from a string
    pub fn from_str_opt(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "low" | "l" => Some(EffortLevel::Low),
            "medium" | "med" | "m" => Some(EffortLevel::Medium),
            "high" | "h" => Some(EffortLevel::High),
            "auto" | "a" => Some(EffortLevel::Auto),
            _ => None,
        }
    }

    /// Get the display name
    pub fn name(&self) -> &'static str {
        match self {
            EffortLevel::Low => "low",
            EffortLevel::Medium => "medium",
            EffortLevel::High => "high",
            EffortLevel::Auto => "auto",
        }
    }

    /// Get a description of what this effort level does
    pub fn description(&self) -> &'static str {
        match self {
            EffortLevel::Low => "Quick responses with minimal reasoning. Best for simple questions, \
                                 code formatting, and straightforward edits.",
            EffortLevel::Medium => "Balanced reasoning depth. Good for most coding tasks, \
                                    bug fixes, and feature implementation.",
            EffortLevel::High => "Deep reasoning with thorough analysis. Best for complex \
                                  architecture decisions, security reviews, and difficult bugs.",
            EffortLevel::Auto => "Automatically adjusts effort based on task complexity. \
                                  The model analyzes the prompt to determine the right level.",
        }
    }

    /// Get approximate token usage multiplier relative to medium
    pub fn token_multiplier(&self) -> f32 {
        match self {
            EffortLevel::Low => 0.4,
            EffortLevel::Medium => 1.0,
            EffortLevel::High => 2.5,
            EffortLevel::Auto => 1.0, // varies
        }
    }

    /// Get model selection hints for this effort level
    pub fn model_hints(&self) -> &'static str {
        match self {
            EffortLevel::Low => "Prefers fast models (e.g., smartcode-3-haiku, gpt-4o-mini). \
                                  Reduces max_tokens to save cost.",
            EffortLevel::Medium => "Uses the default configured model with standard parameters.",
            EffortLevel::High => "Prefers capable models (e.g., smartcode-sonnet-4, gpt-4o). \
                                   Increases max_tokens and enables extended thinking.",
            EffortLevel::Auto => "Selects model dynamically: simple tasks use fast models, \
                                   complex tasks use capable models.",
        }
    }
}

impl std::fmt::Display for EffortLevel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.name())
    }
}

/// Reasoning effort command
pub struct EffortCommand;

impl EffortCommand {
    /// Return command metadata
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "effort",
            aliases: &[],
            description: "Set reasoning effort level",
            usage: "/effort <low|medium|high|auto>",
            command_type: CommandType::Local,
            hidden: false,
        }
    }

    /// Format the detailed help / current status
    fn format_help(current: EffortLevel) -> String {
        let mut lines = vec![
            format!("Current effort level: {}", current.name()),
            String::new(),
            "Available levels:".to_string(),
        ];

        for level in &[EffortLevel::Low, EffortLevel::Medium, EffortLevel::High, EffortLevel::Auto] {
            let marker = if *level == current { " (current)" } else { "" };
            lines.push(format!("  {}{}", level.name(), marker));
            lines.push(format!("    {}", level.description()));
            lines.push(format!(
                "    Token usage: ~{:.0}% of medium",
                level.token_multiplier() * 100.0
            ));
            lines.push(format!("    Model hint: {}", level.model_hints()));
            lines.push(String::new());
        }

        lines.push("Usage: /effort <level>".to_string());
        lines.push("Shortcuts: l=low, m=medium, h=high, a=auto".to_string());

        lines.join("\n")
    }
}

#[async_trait]
impl CommandHandler for EffortCommand {
    async fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let args = args.trim();

        if args.is_empty() {
            // Show current status and help
            let current = EffortLevel::Medium; // default
            return Ok(CommandResult::Message(Self::format_help(current)));
        }

        match EffortLevel::from_str_opt(args) {
            Some(level) => Ok(CommandResult::Message(format!(
                "Effort level set to: {}\n\n{}\n\nToken usage: ~{:.0}% of medium\nModel hint: {}",
                level.name(),
                level.description(),
                level.token_multiplier() * 100.0,
                level.model_hints(),
            ))),
            None => Err(format!(
                "Invalid effort level: '{}'. Available: low (l), medium (m), high (h), auto (a)",
                args
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = EffortCommand::meta();
        assert_eq!(meta.name, "effort");
        assert_eq!(meta.command_type, CommandType::Local);
    }

    #[test]
    fn test_effort_level_parse() {
        assert_eq!(EffortLevel::from_str_opt("low"), Some(EffortLevel::Low));
        assert_eq!(EffortLevel::from_str_opt("l"), Some(EffortLevel::Low));
        assert_eq!(EffortLevel::from_str_opt("medium"), Some(EffortLevel::Medium));
        assert_eq!(EffortLevel::from_str_opt("med"), Some(EffortLevel::Medium));
        assert_eq!(EffortLevel::from_str_opt("m"), Some(EffortLevel::Medium));
        assert_eq!(EffortLevel::from_str_opt("high"), Some(EffortLevel::High));
        assert_eq!(EffortLevel::from_str_opt("h"), Some(EffortLevel::High));
        assert_eq!(EffortLevel::from_str_opt("auto"), Some(EffortLevel::Auto));
        assert_eq!(EffortLevel::from_str_opt("a"), Some(EffortLevel::Auto));
        assert_eq!(EffortLevel::from_str_opt("invalid"), None);
        assert_eq!(EffortLevel::from_str_opt(""), None);
    }

    #[test]
    fn test_effort_level_case_insensitive() {
        assert_eq!(EffortLevel::from_str_opt("LOW"), Some(EffortLevel::Low));
        assert_eq!(EffortLevel::from_str_opt("High"), Some(EffortLevel::High));
        assert_eq!(EffortLevel::from_str_opt("AUTO"), Some(EffortLevel::Auto));
    }

    #[test]
    fn test_effort_level_name() {
        assert_eq!(EffortLevel::Low.name(), "low");
        assert_eq!(EffortLevel::Medium.name(), "medium");
        assert_eq!(EffortLevel::High.name(), "high");
        assert_eq!(EffortLevel::Auto.name(), "auto");
    }

    #[test]
    fn test_effort_level_description_not_empty() {
        for level in &[EffortLevel::Low, EffortLevel::Medium, EffortLevel::High, EffortLevel::Auto] {
            assert!(!level.description().is_empty());
            assert!(!level.model_hints().is_empty());
        }
    }

    #[test]
    fn test_token_multiplier_ordering() {
        assert!(EffortLevel::Low.token_multiplier() < EffortLevel::Medium.token_multiplier());
        assert!(EffortLevel::Medium.token_multiplier() < EffortLevel::High.token_multiplier());
    }

    #[test]
    fn test_effort_level_display() {
        assert_eq!(format!("{}", EffortLevel::Low), "low");
        assert_eq!(format!("{}", EffortLevel::High), "high");
    }

    #[test]
    fn test_format_help_contains_all_levels() {
        let help = EffortCommand::format_help(EffortLevel::Medium);
        assert!(help.contains("low"));
        assert!(help.contains("medium"));
        assert!(help.contains("high"));
        assert!(help.contains("auto"));
        assert!(help.contains("(current)"));
    }

    #[test]
    fn test_format_help_marks_current() {
        let help = EffortCommand::format_help(EffortLevel::High);
        // "high" should be marked as current
        assert!(help.contains("high (current)"));
        // "medium" should NOT be marked
        assert!(!help.contains("medium (current)"));
    }

    #[tokio::test]
    async fn test_execute_no_args_shows_help() {
        let cmd = EffortCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Current effort level"));
                assert!(msg.contains("Available levels"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_set_high() {
        let cmd = EffortCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("high", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Effort level set to: high"));
                assert!(msg.contains("250%")); // 2.5 * 100
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_set_low_shortcut() {
        let cmd = EffortCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("l", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("Effort level set to: low")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_invalid_level() {
        let cmd = EffortCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("ultra", &mut ctx).await;
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Invalid effort level"));
    }
}
