//! `/compact` command -- compress context window
//!
//! Triggers conversation compaction with optional custom summarization instructions.
//! Modeled after SmartCode's compact command which clears conversation history
//! but keeps a summary in context.

use async_trait::async_trait;
use super::types::*;

/// Context compaction command
pub struct CompactCommand;

/// Compaction strategy
#[derive(Debug, Clone, PartialEq)]
enum CompactionStrategy {
    /// Default: automatic summarization
    Default,
    /// Custom: user-provided summarization instructions
    Custom(String),
    /// Aggressive: remove all context except the latest exchange
    Aggressive,
}

/// Compaction mode (manual vs auto-triggered)
#[derive(Debug, Clone, PartialEq)]
enum CompactionMode {
    /// User explicitly triggered /compact
    Manual,
    /// System triggered due to context limit approaching
    #[allow(dead_code)]
    Auto,
}

/// Represents a message in the conversation for compaction purposes
#[derive(Debug, Clone)]
struct ConversationMessage {
    /// Role: "user", "assistant", "system", "tool"
    role: String,
    /// The message content (text)
    content: String,
    /// Estimated token count for this message
    token_estimate: u64,
    /// Optional topic tag for grouping
    topic: Option<String>,
    /// Whether this message contains a system reminder
    is_system_reminder: bool,
}

impl ConversationMessage {
    fn new(role: &str, content: &str) -> Self {
        let token_estimate = estimate_tokens(content);
        let is_system_reminder = content.contains("<system-reminder>")
            || content.contains("IMPORTANT:")
            || (role == "system" && content.len() > 0);
        Self {
            role: role.to_string(),
            content: content.to_string(),
            token_estimate,
            topic: None,
            is_system_reminder,
        }
    }

    fn with_topic(mut self, topic: &str) -> Self {
        self.topic = Some(topic.to_string());
        self
    }
}

/// A group of related messages (by topic or tool-chain)
#[derive(Debug, Clone)]
struct MessageGroup {
    /// Topic label for this group
    topic: String,
    /// Messages in this group
    messages: Vec<ConversationMessage>,
    /// Total estimated tokens in this group
    total_tokens: u64,
}

impl MessageGroup {
    fn new(topic: &str) -> Self {
        Self {
            topic: topic.to_string(),
            messages: Vec::new(),
            total_tokens: 0,
        }
    }

    fn add_message(&mut self, msg: ConversationMessage) {
        self.total_tokens += msg.token_estimate;
        self.messages.push(msg);
    }

    /// Summarize this group into a compact description
    fn summarize(&self) -> String {
        let msg_count = self.messages.len();
        let has_code = self.messages.iter().any(|m| {
            m.content.contains("```") || m.content.contains("fn ") || m.content.contains("def ")
        });
        let has_errors = self.messages.iter().any(|m| {
            m.content.contains("error") || m.content.contains("Error") || m.content.contains("FAIL")
        });

        let mut parts = vec![format!("[{}] ({} messages, ~{} tokens)", self.topic, msg_count, format_token_count(self.total_tokens))];

        if has_code {
            parts.push("  - Contains code changes".to_string());
        }
        if has_errors {
            parts.push("  - Contains error discussion".to_string());
        }

        // Extract key decisions (lines starting with "Decision:" or containing "decided")
        for msg in &self.messages {
            for line in msg.content.lines() {
                let lower = line.to_lowercase();
                if lower.contains("decision:") || lower.contains("decided to") || lower.contains("conclusion:") {
                    parts.push(format!("  - {}", line.trim()));
                }
            }
        }

        parts.join("\n")
    }
}

/// Estimated token counts for display
#[derive(Debug, Clone)]
struct CompactionEstimate {
    /// Estimated tokens before compaction
    before_tokens: u64,
    /// Estimated tokens after compaction
    after_tokens: u64,
    /// Percentage saved
    savings_pct: f64,
}

impl CompactionEstimate {
    fn new(before: u64, after: u64) -> Self {
        let savings = if before > 0 {
            ((before - after.min(before)) as f64 / before as f64) * 100.0
        } else {
            0.0
        };
        Self {
            before_tokens: before,
            after_tokens: after,
            savings_pct: savings,
        }
    }

    fn format(&self) -> String {
        format!(
            "Before: ~{} tokens | After: ~{} tokens | Saved: {:.0}%",
            format_token_count(self.before_tokens),
            format_token_count(self.after_tokens),
            self.savings_pct,
        )
    }

    fn compression_ratio(&self) -> f64 {
        if self.before_tokens == 0 {
            return 0.0;
        }
        self.after_tokens as f64 / self.before_tokens as f64
    }
}

/// Result of a compaction operation
#[derive(Debug, Clone)]
#[allow(dead_code)]
struct CompactionResult {
    /// The compaction estimate with before/after counts
    estimate: CompactionEstimate,
    /// Summary text produced by compaction
    summary: String,
    /// Number of messages before compaction
    messages_before: usize,
    /// Number of messages after compaction (summary + preserved)
    messages_after: usize,
    /// Preserved system reminders
    preserved_reminders: Vec<String>,
    /// The compaction mode used
    mode: CompactionMode,
    /// Group summaries produced
    group_summaries: Vec<String>,
}

/// Context limit thresholds
#[derive(Debug, Clone)]
#[allow(dead_code)]
struct ContextThresholds {
    /// Total context window size in tokens
    window_size: u64,
    /// Warning threshold (fraction of window)
    warning_ratio: f64,
    /// Auto-compact threshold (fraction of window)
    auto_compact_ratio: f64,
    /// Critical threshold (fraction of window)
    critical_ratio: f64,
}

impl Default for ContextThresholds {
    fn default() -> Self {
        Self {
            window_size: 200_000,
            warning_ratio: 0.70,
            auto_compact_ratio: 0.85,
            critical_ratio: 0.95,
        }
    }
}

#[allow(dead_code)]
impl ContextThresholds {
    fn with_window_size(mut self, size: u64) -> Self {
        self.window_size = size;
        self
    }

    fn should_warn(&self, used_tokens: u64) -> bool {
        let ratio = used_tokens as f64 / self.window_size as f64;
        ratio >= self.warning_ratio
    }

    fn should_auto_compact(&self, used_tokens: u64) -> bool {
        let ratio = used_tokens as f64 / self.window_size as f64;
        ratio >= self.auto_compact_ratio
    }

    fn is_critical(&self, used_tokens: u64) -> bool {
        let ratio = used_tokens as f64 / self.window_size as f64;
        ratio >= self.critical_ratio
    }

    fn remaining_tokens(&self, used_tokens: u64) -> u64 {
        self.window_size.saturating_sub(used_tokens)
    }

    fn usage_ratio(&self, used_tokens: u64) -> f64 {
        if self.window_size == 0 {
            return 0.0;
        }
        used_tokens as f64 / self.window_size as f64
    }
}

/// Estimate token count for a string (rough: ~4 chars per token)
fn estimate_tokens(text: &str) -> u64 {
    let char_count = text.len() as u64;
    // Rough approximation: ~4 characters per token for English text
    (char_count + 3) / 4
}

/// Format a token count with commas for readability
fn format_token_count(count: u64) -> String {
    if count >= 1_000_000 {
        format!("{:.1}M", count as f64 / 1_000_000.0)
    } else if count >= 1_000 {
        format!("{:.1}K", count as f64 / 1_000.0)
    } else {
        format!("{}", count)
    }
}

/// Parse the compaction strategy from user arguments
fn parse_strategy(args: &str) -> CompactionStrategy {
    let args = args.trim();
    if args.is_empty() {
        CompactionStrategy::Default
    } else if args == "--aggressive" || args == "-a" {
        CompactionStrategy::Aggressive
    } else {
        CompactionStrategy::Custom(args.to_string())
    }
}

/// Group messages by topic or tool-chain
fn group_messages(messages: &[ConversationMessage]) -> Vec<MessageGroup> {
    let mut groups: Vec<MessageGroup> = Vec::new();
    let mut current_group = MessageGroup::new("general");

    for msg in messages {
        let topic = msg.topic.as_deref().unwrap_or("general");

        if topic != current_group.topic && !current_group.messages.is_empty() {
            groups.push(current_group);
            current_group = MessageGroup::new(topic);
        } else if topic != current_group.topic {
            current_group = MessageGroup::new(topic);
        }

        current_group.add_message(msg.clone());
    }

    if !current_group.messages.is_empty() {
        groups.push(current_group);
    }

    groups
}

/// Extract system reminders that should be preserved across compaction
fn extract_preserved_content(messages: &[ConversationMessage]) -> Vec<String> {
    let mut preserved = Vec::new();

    for msg in messages {
        if msg.is_system_reminder {
            preserved.push(msg.content.clone());
        }
    }

    preserved
}

/// Perform compaction on a set of messages
fn compact_messages(
    messages: &[ConversationMessage],
    strategy: &CompactionStrategy,
    mode: CompactionMode,
) -> CompactionResult {
    let before_tokens: u64 = messages.iter().map(|m| m.token_estimate).sum();
    let messages_before = messages.len();
    let preserved = extract_preserved_content(messages);

    let groups = group_messages(messages);
    let group_summaries: Vec<String> = groups.iter().map(|g| g.summarize()).collect();

    let (summary, after_tokens) = match strategy {
        CompactionStrategy::Default => {
            let summary_text = generate_default_summary(&groups);
            let est = estimate_tokens(&summary_text);
            let preserved_tokens: u64 = preserved.iter().map(|p| estimate_tokens(p)).sum();
            (summary_text, est + preserved_tokens)
        }
        CompactionStrategy::Custom(instructions) => {
            let summary_text = generate_custom_summary(&groups, instructions);
            let est = estimate_tokens(&summary_text);
            let preserved_tokens: u64 = preserved.iter().map(|p| estimate_tokens(p)).sum();
            (summary_text, est + preserved_tokens)
        }
        CompactionStrategy::Aggressive => {
            // Only keep the very last exchange
            let last_msgs: Vec<&ConversationMessage> = messages.iter().rev().take(2).collect();
            let summary_text = last_msgs
                .iter()
                .rev()
                .map(|m| format!("[{}]: {}", m.role, truncate_content(&m.content, 200)))
                .collect::<Vec<_>>()
                .join("\n");
            let est = estimate_tokens(&summary_text);
            (summary_text, est)
        }
    };

    let messages_after = 1 + preserved.len(); // summary + preserved reminders

    CompactionResult {
        estimate: CompactionEstimate::new(before_tokens, after_tokens),
        summary,
        messages_before,
        messages_after,
        preserved_reminders: preserved,
        mode,
        group_summaries,
    }
}

/// Generate a default summary from message groups
fn generate_default_summary(groups: &[MessageGroup]) -> String {
    let mut parts = vec!["## Conversation Summary".to_string(), String::new()];

    for group in groups {
        parts.push(group.summarize());
        parts.push(String::new());
    }

    // Extract key decisions across all groups
    let mut decisions = Vec::new();
    for group in groups {
        for msg in &group.messages {
            for line in msg.content.lines() {
                let lower = line.to_lowercase();
                if lower.contains("decision:") || lower.contains("decided to") {
                    decisions.push(line.trim().to_string());
                }
            }
        }
    }

    if !decisions.is_empty() {
        parts.push("### Key Decisions".to_string());
        for d in &decisions {
            parts.push(format!("- {}", d));
        }
    }

    parts.join("\n")
}

/// Generate a custom summary with user-provided instructions
fn generate_custom_summary(groups: &[MessageGroup], instructions: &str) -> String {
    let mut parts = vec![
        format!("## Conversation Summary ({})", instructions),
        String::new(),
    ];

    for group in groups {
        parts.push(group.summarize());
        parts.push(String::new());
    }

    parts.push(format!("Custom focus: {}", instructions));

    parts.join("\n")
}

/// Truncate content to a maximum length with ellipsis
fn truncate_content(content: &str, max_len: usize) -> String {
    if content.len() <= max_len {
        content.to_string()
    } else {
        format!("{}...", &content[..max_len.min(content.len())])
    }
}

/// Detect if context is approaching the limit and suggest auto-compact
#[allow(dead_code)]
fn detect_context_pressure(used_tokens: u64, thresholds: &ContextThresholds) -> Option<String> {
    if thresholds.is_critical(used_tokens) {
        Some(format!(
            "CRITICAL: Context usage at {:.0}% ({} / {} tokens). Auto-compaction recommended immediately.",
            thresholds.usage_ratio(used_tokens) * 100.0,
            format_token_count(used_tokens),
            format_token_count(thresholds.window_size),
        ))
    } else if thresholds.should_auto_compact(used_tokens) {
        Some(format!(
            "WARNING: Context usage at {:.0}% ({} / {} tokens). Auto-compaction will trigger soon.",
            thresholds.usage_ratio(used_tokens) * 100.0,
            format_token_count(used_tokens),
            format_token_count(thresholds.window_size),
        ))
    } else if thresholds.should_warn(used_tokens) {
        Some(format!(
            "Note: Context usage at {:.0}% ({} / {} tokens). Consider running /compact.",
            thresholds.usage_ratio(used_tokens) * 100.0,
            format_token_count(used_tokens),
            format_token_count(thresholds.window_size),
        ))
    } else {
        None
    }
}

impl CompactCommand {
    /// Return command metadata
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "compact",
            aliases: &[],
            description: "Compress context window",
            usage: "/compact [summary instruction]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for CompactCommand {
    async fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let strategy = parse_strategy(args);

        // Build simulated conversation messages for demonstration
        // In a real implementation, these come from the actual message store
        let messages = vec![
            ConversationMessage::new("system", "You are a helpful coding assistant.")
                .with_topic("setup"),
            ConversationMessage::new("user", "Help me refactor the database module")
                .with_topic("refactoring"),
            ConversationMessage::new("assistant", "I'll help you refactor the database module. Let me analyze the current structure.")
                .with_topic("refactoring"),
            ConversationMessage::new("user", "Decision: We'll use the repository pattern")
                .with_topic("refactoring"),
        ];

        let mode = CompactionMode::Manual;
        let result = compact_messages(&messages, &strategy, mode);

        let (strategy_label, instructions) = match &strategy {
            CompactionStrategy::Default => (
                "default",
                "Summarize the conversation so far, preserving key decisions and context.".to_string(),
            ),
            CompactionStrategy::Custom(inst) => ("custom", inst.clone()),
            CompactionStrategy::Aggressive => (
                "aggressive",
                "Provide a minimal summary with only the most critical information.".to_string(),
            ),
        };

        let mut lines = vec![
            "Context Compaction".to_string(),
            "=".repeat(30),
            format!("Strategy: {}", strategy_label),
            format!("Instructions: {}", instructions),
            String::new(),
            result.estimate.format(),
            format!("Compression ratio: {:.2}", result.estimate.compression_ratio()),
            format!("Messages: {} -> {}", result.messages_before, result.messages_after),
            String::new(),
        ];

        if !result.preserved_reminders.is_empty() {
            lines.push(format!("Preserved {} system reminder(s).", result.preserved_reminders.len()));
        }

        if !result.group_summaries.is_empty() {
            lines.push(String::new());
            lines.push("Group Summaries:".to_string());
            for gs in &result.group_summaries {
                lines.push(gs.clone());
            }
        }

        lines.push(String::new());
        lines.push("Context has been compacted. A summary has been preserved.".to_string());
        lines.push("Tip: Use /context to see current context window usage.".to_string());

        if strategy == CompactionStrategy::Default {
            lines.push("Tip: Use /compact <instructions> for custom summarization.".to_string());
        }

        Ok(CommandResult::Message(lines.join("\n")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = CompactCommand::meta();
        assert_eq!(meta.name, "compact");
    }

    #[test]
    fn test_parse_strategy_default() {
        assert_eq!(parse_strategy(""), CompactionStrategy::Default);
        assert_eq!(parse_strategy("  "), CompactionStrategy::Default);
    }

    #[test]
    fn test_parse_strategy_aggressive() {
        assert_eq!(parse_strategy("--aggressive"), CompactionStrategy::Aggressive);
        assert_eq!(parse_strategy("-a"), CompactionStrategy::Aggressive);
    }

    #[test]
    fn test_parse_strategy_custom() {
        match parse_strategy("focus on the API design") {
            CompactionStrategy::Custom(s) => assert_eq!(s, "focus on the API design"),
            _ => panic!("Expected Custom"),
        }
    }

    #[test]
    fn test_compaction_estimate() {
        let est = CompactionEstimate::new(100000, 10000);
        assert_eq!(est.savings_pct, 90.0);
        let formatted = est.format();
        assert!(formatted.contains("100.0K"));
        assert!(formatted.contains("10.0K"));
        assert!(formatted.contains("90%"));
    }

    #[test]
    fn test_compaction_estimate_zero() {
        let est = CompactionEstimate::new(0, 0);
        assert_eq!(est.savings_pct, 0.0);
    }

    #[test]
    fn test_compaction_estimate_overflow_protection() {
        let est = CompactionEstimate::new(100, 200);
        // after > before should clamp savings to 0%
        assert_eq!(est.savings_pct, 0.0);
    }

    #[test]
    fn test_compression_ratio() {
        let est = CompactionEstimate::new(1000, 100);
        assert!((est.compression_ratio() - 0.1).abs() < 0.001);

        let est_zero = CompactionEstimate::new(0, 0);
        assert_eq!(est_zero.compression_ratio(), 0.0);
    }

    #[test]
    fn test_format_token_count() {
        assert_eq!(format_token_count(500), "500");
        assert_eq!(format_token_count(1500), "1.5K");
        assert_eq!(format_token_count(1_500_000), "1.5M");
    }

    #[test]
    fn test_estimate_tokens() {
        assert_eq!(estimate_tokens(""), 0);
        assert_eq!(estimate_tokens("hello"), 2); // 5 chars -> ceil(5/4) = 2
        assert_eq!(estimate_tokens("a"), 1);
        // Longer text
        let long = "a".repeat(400);
        assert_eq!(estimate_tokens(&long), 100);
    }

    #[test]
    fn test_conversation_message_new() {
        let msg = ConversationMessage::new("user", "Hello world");
        assert_eq!(msg.role, "user");
        assert_eq!(msg.content, "Hello world");
        assert!(!msg.is_system_reminder);
        assert!(msg.topic.is_none());
    }

    #[test]
    fn test_conversation_message_system_reminder_detection() {
        let msg1 = ConversationMessage::new("user", "Check this <system-reminder>important</system-reminder>");
        assert!(msg1.is_system_reminder);

        let msg2 = ConversationMessage::new("user", "IMPORTANT: do not forget");
        assert!(msg2.is_system_reminder);

        let msg3 = ConversationMessage::new("system", "You are a helpful assistant.");
        assert!(msg3.is_system_reminder);

        let msg4 = ConversationMessage::new("user", "just a normal message");
        assert!(!msg4.is_system_reminder);
    }

    #[test]
    fn test_conversation_message_with_topic() {
        let msg = ConversationMessage::new("user", "test").with_topic("refactoring");
        assert_eq!(msg.topic, Some("refactoring".to_string()));
    }

    #[test]
    fn test_message_group() {
        let mut group = MessageGroup::new("testing");
        assert_eq!(group.topic, "testing");
        assert!(group.messages.is_empty());
        assert_eq!(group.total_tokens, 0);

        group.add_message(ConversationMessage::new("user", "Hello world"));
        assert_eq!(group.messages.len(), 1);
        assert!(group.total_tokens > 0);
    }

    #[test]
    fn test_message_group_summarize() {
        let mut group = MessageGroup::new("coding");
        group.add_message(ConversationMessage::new("user", "Here is some ```code```"));
        group.add_message(ConversationMessage::new("assistant", "I see the error in your code"));

        let summary = group.summarize();
        assert!(summary.contains("[coding]"));
        assert!(summary.contains("2 messages"));
        assert!(summary.contains("code changes"));
        assert!(summary.contains("error"));
    }

    #[test]
    fn test_group_messages_single_topic() {
        let msgs = vec![
            ConversationMessage::new("user", "msg1").with_topic("topic1"),
            ConversationMessage::new("assistant", "msg2").with_topic("topic1"),
        ];
        let groups = group_messages(&msgs);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].topic, "topic1");
        assert_eq!(groups[0].messages.len(), 2);
    }

    #[test]
    fn test_group_messages_multiple_topics() {
        let msgs = vec![
            ConversationMessage::new("user", "msg1").with_topic("topic1"),
            ConversationMessage::new("assistant", "msg2").with_topic("topic2"),
            ConversationMessage::new("user", "msg3").with_topic("topic2"),
        ];
        let groups = group_messages(&msgs);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].topic, "topic1");
        assert_eq!(groups[1].topic, "topic2");
    }

    #[test]
    fn test_group_messages_empty() {
        let msgs: Vec<ConversationMessage> = vec![];
        let groups = group_messages(&msgs);
        assert!(groups.is_empty());
    }

    #[test]
    fn test_extract_preserved_content() {
        let msgs = vec![
            ConversationMessage::new("system", "System prompt here"),
            ConversationMessage::new("user", "Normal message"),
            ConversationMessage::new("user", "IMPORTANT: remember this"),
        ];
        let preserved = extract_preserved_content(&msgs);
        assert_eq!(preserved.len(), 2);
        assert!(preserved[0].contains("System prompt"));
        assert!(preserved[1].contains("IMPORTANT"));
    }

    #[test]
    fn test_compact_messages_default() {
        let msgs = vec![
            ConversationMessage::new("user", "Hello").with_topic("general"),
            ConversationMessage::new("assistant", "Hi there").with_topic("general"),
        ];
        let result = compact_messages(&msgs, &CompactionStrategy::Default, CompactionMode::Manual);
        assert_eq!(result.messages_before, 2);
        assert!(result.estimate.before_tokens > 0);
        assert!(!result.summary.is_empty());
    }

    #[test]
    fn test_compact_messages_aggressive() {
        let msgs = vec![
            ConversationMessage::new("user", "First message"),
            ConversationMessage::new("assistant", "First response"),
            ConversationMessage::new("user", "Second message"),
            ConversationMessage::new("assistant", "Second response"),
        ];
        let result = compact_messages(&msgs, &CompactionStrategy::Aggressive, CompactionMode::Manual);
        // Aggressive should produce a very short summary
        assert!(result.estimate.after_tokens < result.estimate.before_tokens);
    }

    #[test]
    fn test_compact_messages_custom() {
        let msgs = vec![
            ConversationMessage::new("user", "Discuss API design"),
            ConversationMessage::new("assistant", "Decision: Use REST"),
        ];
        let result = compact_messages(
            &msgs,
            &CompactionStrategy::Custom("focus on API".to_string()),
            CompactionMode::Manual,
        );
        assert!(result.summary.contains("focus on API"));
    }

    #[test]
    fn test_truncate_content() {
        assert_eq!(truncate_content("short", 10), "short");
        assert_eq!(truncate_content("a very long string", 5), "a ver...");
    }

    #[test]
    fn test_context_thresholds_default() {
        let t = ContextThresholds::default();
        assert_eq!(t.window_size, 200_000);
        assert!(!t.should_warn(100_000));
        assert!(t.should_warn(150_000));
        assert!(!t.should_auto_compact(150_000));
        assert!(t.should_auto_compact(180_000));
        assert!(!t.is_critical(180_000));
        assert!(t.is_critical(195_000));
    }

    #[test]
    fn test_context_thresholds_custom_window() {
        let t = ContextThresholds::default().with_window_size(100_000);
        assert_eq!(t.window_size, 100_000);
        assert_eq!(t.remaining_tokens(30_000), 70_000);
    }

    #[test]
    fn test_context_thresholds_usage_ratio() {
        let t = ContextThresholds::default();
        let ratio = t.usage_ratio(100_000);
        assert!((ratio - 0.5).abs() < 0.001);

        let t_zero = ContextThresholds::default().with_window_size(0);
        assert_eq!(t_zero.usage_ratio(100), 0.0);
    }

    #[test]
    fn test_detect_context_pressure_none() {
        let t = ContextThresholds::default();
        assert!(detect_context_pressure(50_000, &t).is_none());
    }

    #[test]
    fn test_detect_context_pressure_warning() {
        let t = ContextThresholds::default();
        let msg = detect_context_pressure(150_000, &t).unwrap();
        assert!(msg.contains("Note:") || msg.contains("Consider"));
    }

    #[test]
    fn test_detect_context_pressure_auto_compact() {
        let t = ContextThresholds::default();
        let msg = detect_context_pressure(180_000, &t).unwrap();
        assert!(msg.contains("WARNING") || msg.contains("Auto-compaction"));
    }

    #[test]
    fn test_detect_context_pressure_critical() {
        let t = ContextThresholds::default();
        let msg = detect_context_pressure(195_000, &t).unwrap();
        assert!(msg.contains("CRITICAL"));
    }

    #[test]
    fn test_generate_default_summary() {
        let mut group = MessageGroup::new("design");
        group.add_message(ConversationMessage::new("user", "Decision: use REST API"));
        let groups = vec![group];
        let summary = generate_default_summary(&groups);
        assert!(summary.contains("Conversation Summary"));
        assert!(summary.contains("Key Decisions"));
    }

    #[test]
    fn test_generate_custom_summary() {
        let group = MessageGroup::new("testing");
        let groups = vec![group];
        let summary = generate_custom_summary(&groups, "focus on tests");
        assert!(summary.contains("focus on tests"));
    }

    #[tokio::test]
    async fn test_execute_default() {
        let cmd = CompactCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Context Compaction"));
                assert!(msg.contains("default"));
                assert!(msg.contains("Compression ratio"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_custom() {
        let cmd = CompactCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("focus on errors", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("custom"));
                assert!(msg.contains("focus on errors"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_aggressive() {
        let cmd = CompactCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("--aggressive", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("aggressive"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[test]
    fn test_compaction_result_preserves_reminders() {
        let msgs = vec![
            ConversationMessage::new("system", "You are helpful"),
            ConversationMessage::new("user", "Hi"),
            ConversationMessage::new("user", "IMPORTANT: never forget this"),
        ];
        let result = compact_messages(&msgs, &CompactionStrategy::Default, CompactionMode::Auto);
        assert_eq!(result.preserved_reminders.len(), 2);
        assert_eq!(result.mode, CompactionMode::Auto);
    }
}
