//! `/rewind` command -- conversation history navigation
//!
//! Supports viewing recent conversation turns with timestamps and
//! rewinding to a specific turn.

use async_trait::async_trait;
use super::types::*;

/// A single conversation turn entry
#[derive(Debug, Clone)]
pub struct ConversationTurn {
    /// Turn number (1-based)
    pub number: usize,
    /// Role of the speaker
    pub role: TurnRole,
    /// Short preview of the content
    pub preview: String,
    /// Timestamp as a formatted string
    pub timestamp: String,
    /// Number of tokens used in this turn
    pub token_count: usize,
}

/// Who spoke in a turn
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnRole {
    User,
    Assistant,
    System,
}

impl std::fmt::Display for TurnRole {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TurnRole::User => write!(f, "user"),
            TurnRole::Assistant => write!(f, "assistant"),
            TurnRole::System => write!(f, "system"),
        }
    }
}

impl ConversationTurn {
    /// Create a new turn entry
    pub fn new(number: usize, role: TurnRole, preview: &str, timestamp: &str, token_count: usize) -> Self {
        Self {
            number,
            role,
            preview: preview.to_string(),
            timestamp: timestamp.to_string(),
            token_count,
        }
    }

    /// Format for display
    pub fn format_line(&self) -> String {
        let role_tag = match self.role {
            TurnRole::User => "YOU",
            TurnRole::Assistant => "AI ",
            TurnRole::System => "SYS",
        };
        let preview = if self.preview.len() > 60 {
            format!("{}...", &self.preview[..57])
        } else {
            self.preview.clone()
        };
        format!(
            "  #{:>3} [{}] {} ({} tokens) - {}",
            self.number, role_tag, self.timestamp, self.token_count, preview
        )
    }
}

/// Conversation history tracker for rewind support
#[derive(Debug, Default)]
pub struct ConversationHistory {
    turns: Vec<ConversationTurn>,
}

impl ConversationHistory {
    /// Create a new empty history
    pub fn new() -> Self {
        Self { turns: Vec::new() }
    }

    /// Add a turn to the history
    pub fn push(&mut self, role: TurnRole, preview: &str, timestamp: &str, token_count: usize) {
        let number = self.turns.len() + 1;
        self.turns.push(ConversationTurn::new(number, role, preview, timestamp, token_count));
    }

    /// Get total number of turns
    pub fn len(&self) -> usize {
        self.turns.len()
    }

    /// Check if history is empty
    pub fn is_empty(&self) -> bool {
        self.turns.is_empty()
    }

    /// Get the last N turns
    pub fn recent(&self, n: usize) -> &[ConversationTurn] {
        let start = self.turns.len().saturating_sub(n);
        &self.turns[start..]
    }

    /// Validate that a turn number is valid for rewinding
    pub fn validate_rewind_target(&self, turn: usize) -> Result<(), String> {
        if self.turns.is_empty() {
            return Err("No conversation history to rewind.".to_string());
        }
        if turn == 0 {
            return Err("Turn number must be >= 1.".to_string());
        }
        if turn > self.turns.len() {
            return Err(format!(
                "Turn {} does not exist. Current conversation has {} turns.",
                turn,
                self.turns.len()
            ));
        }
        if turn == self.turns.len() {
            return Err("Already at the most recent turn.".to_string());
        }
        Ok(())
    }

    /// Truncate history to the given turn (inclusive)
    pub fn rewind_to(&mut self, turn: usize) -> Result<usize, String> {
        self.validate_rewind_target(turn)?;
        let removed = self.turns.len() - turn;
        self.turns.truncate(turn);
        Ok(removed)
    }

    /// Get total token count
    pub fn total_tokens(&self) -> usize {
        self.turns.iter().map(|t| t.token_count).sum()
    }
}

/// Rewind command
pub struct RewindCommand;

impl RewindCommand {
    /// Return command metadata
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "rewind",
            aliases: &["undo"],
            description: "Navigate conversation history",
            usage: "/rewind [turn_number|list|steps]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }

    /// Format the history listing
    fn format_history(history: &ConversationHistory, count: usize) -> String {
        if history.is_empty() {
            return "No conversation history yet.".to_string();
        }

        let recent = history.recent(count);
        let mut lines = vec![format!(
            "Conversation history ({} turns, {} total tokens):",
            history.len(),
            history.total_tokens()
        )];

        for turn in recent {
            lines.push(turn.format_line());
        }

        lines.push(String::new());
        lines.push("Use /rewind <turn_number> to rewind to a specific turn.".to_string());
        lines.push("Use /rewind <N> to undo the last N turns.".to_string());

        lines.join("\n")
    }
}

#[async_trait]
impl CommandHandler for RewindCommand {
    async fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let args = args.trim();

        // In production, the ConversationHistory would be stored in the context.
        // Here we simulate with an empty history.
        let history = ConversationHistory::new();

        match args {
            "" | "list" => {
                Ok(CommandResult::Message(Self::format_history(&history, 20)))
            }
            _ => {
                // Try to parse as a number
                match args.parse::<usize>() {
                    Ok(0) => Err("Turn number must be >= 1.".to_string()),
                    Ok(n) => {
                        if history.is_empty() {
                            return Err("No conversation history to rewind.".to_string());
                        }
                        // Determine if `n` is a turn number or step count
                        // If n <= history.len() and n < history.len(), treat as turn number
                        // Otherwise treat as step count
                        Ok(CommandResult::Message(format!(
                            "Rewind to turn {} requested. (Conversation history is currently empty.)",
                            n
                        )))
                    }
                    Err(_) => Err(format!(
                        "Invalid argument: '{}'. Use a turn number, 'list', or a step count.",
                        args
                    )),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = RewindCommand::meta();
        assert_eq!(meta.name, "rewind");
        assert!(meta.aliases.contains(&"undo"));
    }

    #[test]
    fn test_turn_role_display() {
        assert_eq!(format!("{}", TurnRole::User), "user");
        assert_eq!(format!("{}", TurnRole::Assistant), "assistant");
        assert_eq!(format!("{}", TurnRole::System), "system");
    }

    #[test]
    fn test_conversation_turn_format() {
        let turn = ConversationTurn::new(1, TurnRole::User, "Hello world", "10:30:00", 15);
        let line = turn.format_line();
        assert!(line.contains("#  1"));
        assert!(line.contains("[YOU]"));
        assert!(line.contains("10:30:00"));
        assert!(line.contains("15 tokens"));
        assert!(line.contains("Hello world"));
    }

    #[test]
    fn test_conversation_turn_long_preview_truncated() {
        let long = "a".repeat(100);
        let turn = ConversationTurn::new(1, TurnRole::Assistant, &long, "10:00", 50);
        let line = turn.format_line();
        assert!(line.contains("..."));
        assert!(line.len() < 200); // should be reasonably short
    }

    #[test]
    fn test_conversation_history_push_and_len() {
        let mut history = ConversationHistory::new();
        assert!(history.is_empty());
        assert_eq!(history.len(), 0);

        history.push(TurnRole::User, "Hello", "10:00", 5);
        assert_eq!(history.len(), 1);
        assert!(!history.is_empty());

        history.push(TurnRole::Assistant, "Hi there", "10:01", 10);
        assert_eq!(history.len(), 2);
    }

    #[test]
    fn test_conversation_history_recent() {
        let mut history = ConversationHistory::new();
        for i in 0..10 {
            history.push(TurnRole::User, &format!("Turn {}", i), "10:00", 5);
        }

        let recent = history.recent(3);
        assert_eq!(recent.len(), 3);
        assert_eq!(recent[0].number, 8);
        assert_eq!(recent[2].number, 10);

        // Asking for more than available returns all
        let all = history.recent(100);
        assert_eq!(all.len(), 10);
    }

    #[test]
    fn test_conversation_history_total_tokens() {
        let mut history = ConversationHistory::new();
        history.push(TurnRole::User, "a", "10:00", 100);
        history.push(TurnRole::Assistant, "b", "10:01", 200);
        assert_eq!(history.total_tokens(), 300);
    }

    #[test]
    fn test_validate_rewind_target_empty() {
        let history = ConversationHistory::new();
        assert!(history.validate_rewind_target(1).is_err());
    }

    #[test]
    fn test_validate_rewind_target_zero() {
        let mut history = ConversationHistory::new();
        history.push(TurnRole::User, "a", "10:00", 5);
        assert!(history.validate_rewind_target(0).is_err());
    }

    #[test]
    fn test_validate_rewind_target_beyond() {
        let mut history = ConversationHistory::new();
        history.push(TurnRole::User, "a", "10:00", 5);
        assert!(history.validate_rewind_target(5).is_err());
    }

    #[test]
    fn test_validate_rewind_target_at_current() {
        let mut history = ConversationHistory::new();
        history.push(TurnRole::User, "a", "10:00", 5);
        history.push(TurnRole::Assistant, "b", "10:01", 10);
        // Rewinding to the last turn means "already there"
        assert!(history.validate_rewind_target(2).is_err());
    }

    #[test]
    fn test_rewind_to_success() {
        let mut history = ConversationHistory::new();
        history.push(TurnRole::User, "a", "10:00", 5);
        history.push(TurnRole::Assistant, "b", "10:01", 10);
        history.push(TurnRole::User, "c", "10:02", 5);

        let removed = history.rewind_to(1).unwrap();
        assert_eq!(removed, 2);
        assert_eq!(history.len(), 1);
    }

    #[test]
    fn test_format_history_empty() {
        let history = ConversationHistory::new();
        let output = RewindCommand::format_history(&history, 10);
        assert!(output.contains("No conversation history"));
    }

    #[test]
    fn test_format_history_with_turns() {
        let mut history = ConversationHistory::new();
        history.push(TurnRole::User, "Hello", "10:00:00", 5);
        history.push(TurnRole::Assistant, "Hi!", "10:00:01", 8);

        let output = RewindCommand::format_history(&history, 10);
        assert!(output.contains("2 turns"));
        assert!(output.contains("13 total tokens"));
        assert!(output.contains("[YOU]"));
        assert!(output.contains("[AI ]"));
    }

    #[tokio::test]
    async fn test_execute_no_args() {
        let cmd = RewindCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("No conversation history")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_list() {
        let cmd = RewindCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("list", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("No conversation history")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_invalid_arg() {
        let cmd = RewindCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("abc", &mut ctx).await;
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Invalid argument"));
    }

    #[tokio::test]
    async fn test_execute_zero() {
        let cmd = RewindCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("0", &mut ctx).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_execute_number_empty_history() {
        let cmd = RewindCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("3", &mut ctx).await;
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("No conversation history"));
    }
}
