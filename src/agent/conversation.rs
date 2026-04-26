//! Conversation management for the agent loop.
//!
//! `ConversationManager` maintains message history, supports adding messages
//! of different roles, trimming to a token budget, and querying conversation state.

use crate::llm::types::{ContentBlock, Message, Role};

/// Estimates tokens for a message (rough heuristic: ~4 chars per token).
const CHARS_PER_TOKEN: usize = 4;

/// Manages a conversation's message history with budget-aware trimming.
#[derive(Debug, Clone)]
pub struct ConversationManager {
    /// The ordered list of messages in the conversation.
    messages: Vec<Message>,
}

impl ConversationManager {
    /// Create a new empty conversation manager.
    pub fn new() -> Self {
        Self {
            messages: Vec::new(),
        }
    }

    /// Create a manager from existing messages.
    pub fn from_messages(messages: Vec<Message>) -> Self {
        Self { messages }
    }

    /// Add a user text message.
    pub fn add_user_message(&mut self, text: &str) -> &Message {
        self.messages.push(Message {
            role: Role::User,
            content: vec![ContentBlock::Text {
                text: text.to_string(),
            }],
            id: None,
            uuid: None,
            parent_uuid: None,
            is_meta: false,
        });
        self.messages.last().unwrap()
    }

    /// Add an assistant text message.
    pub fn add_assistant_message(&mut self, text: &str) -> &Message {
        self.messages.push(Message {
            role: Role::Assistant,
            content: vec![ContentBlock::Text {
                text: text.to_string(),
            }],
            id: None,
            uuid: None,
            parent_uuid: None,
            is_meta: false,
        });
        self.messages.last().unwrap()
    }

    /// Add a tool result message (role = User with ToolResult blocks).
    pub fn add_tool_result(
        &mut self,
        tool_use_id: &str,
        content: &str,
        is_error: bool,
    ) -> &Message {
        self.messages.push(Message {
            role: Role::User,
            content: vec![ContentBlock::ToolResult {
                tool_use_id: tool_use_id.to_string(),
                content: content.to_string(),
                is_error,
            }],
            id: None,
            uuid: None,
            parent_uuid: None,
            is_meta: false,
        });
        self.messages.last().unwrap()
    }

    /// Add a raw pre-built message.
    pub fn add_message(&mut self, message: Message) {
        self.messages.push(message);
    }

    /// Number of messages in the conversation.
    pub fn message_count(&self) -> usize {
        self.messages.len()
    }

    /// Whether the conversation is empty.
    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }

    /// Get a reference to all messages.
    pub fn messages(&self) -> &[Message] {
        &self.messages
    }

    /// Get a mutable reference to all messages.
    pub fn messages_mut(&mut self) -> &mut Vec<Message> {
        &mut self.messages
    }

    /// Consume the manager and return all messages.
    pub fn into_messages(self) -> Vec<Message> {
        self.messages
    }

    /// Estimate total tokens across all messages.
    pub fn total_tokens_estimate(&self) -> usize {
        self.messages.iter().map(|m| estimate_message_tokens(m)).sum()
    }

    /// Trim the conversation to fit within a token budget.
    ///
    /// Removes the oldest non-system messages first while preserving:
    /// - The first message (if it's from the user — typically the initial prompt)
    /// - The most recent messages
    ///
    /// Returns the number of messages removed.
    pub fn trim_to_budget(&mut self, max_tokens: usize) -> usize {
        let original_count = self.messages.len();

        if self.messages.len() <= 2 {
            // Too few messages to trim
            return 0;
        }

        // Keep removing from position 1 (preserve first message) until under budget
        // or only 2 messages remain (first + last)
        while self.total_tokens_estimate() > max_tokens && self.messages.len() > 2 {
            // Remove the second-oldest message (index 1), preserving first
            self.messages.remove(1);
        }

        original_count - self.messages.len()
    }

    /// Get the last message, if any.
    pub fn last_message(&self) -> Option<&Message> {
        self.messages.last()
    }

    /// Get the last assistant message text, if any.
    pub fn last_assistant_text(&self) -> Option<String> {
        self.messages
            .iter()
            .rev()
            .find(|m| m.role == Role::Assistant)
            .map(|m| {
                m.content
                    .iter()
                    .filter_map(|b| {
                        if let ContentBlock::Text { text } = b {
                            Some(text.as_str())
                        } else {
                            None
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("")
            })
    }

    /// Count messages by role.
    pub fn count_by_role(&self, role: Role) -> usize {
        self.messages.iter().filter(|m| m.role == role).count()
    }

    /// Clear all messages.
    pub fn clear(&mut self) {
        self.messages.clear();
    }

    /// Compact the conversation: replace older messages with a summary.
    ///
    /// Keeps the first message (initial prompt) and the N most recent messages,
    /// replacing everything in between with a system-injected summary message.
    /// Returns the summary text and number of messages compacted.
    pub fn compact(&mut self, keep_recent: usize, summary: &str) -> CompactionResult {
        if self.messages.len() <= keep_recent + 1 {
            return CompactionResult {
                messages_removed: 0,
                tokens_before: self.total_tokens_estimate(),
                tokens_after: self.total_tokens_estimate(),
                summary_injected: false,
            };
        }

        let tokens_before = self.total_tokens_estimate();
        let total = self.messages.len();
        let cutoff = total.saturating_sub(keep_recent);

        // Preserve first message and the most recent `keep_recent` messages
        let mut new_messages = Vec::new();
        if !self.messages.is_empty() {
            new_messages.push(self.messages[0].clone());
        }

        // Inject summary as a system-like assistant message
        if !summary.is_empty() {
            new_messages.push(Message {
                role: Role::Assistant,
                content: vec![ContentBlock::Text {
                    text: format!("[Conversation Summary]\n{}", summary),
                }],
                id: None,
                uuid: None,
                parent_uuid: None,
                is_meta: true,
            });
        }

        // Add recent messages
        for msg in &self.messages[cutoff..] {
            new_messages.push(msg.clone());
        }

        let messages_removed = total - new_messages.len();
        self.messages = new_messages;
        let tokens_after = self.total_tokens_estimate();

        CompactionResult {
            messages_removed,
            tokens_before,
            tokens_after,
            summary_injected: !summary.is_empty(),
        }
    }

    /// Inject a system prompt message at the beginning of the conversation.
    ///
    /// If a system prompt already exists (first message with role System),
    /// it will be replaced. Otherwise a new one is inserted at index 0.
    pub fn inject_system_prompt(&mut self, prompt: &str) {
        let system_msg = Message {
            role: Role::User,
            content: vec![ContentBlock::Text {
                text: format!("[System Instructions]\n{}", prompt),
            }],
            id: None,
            uuid: None,
            parent_uuid: None,
            is_meta: true,
        };

        // Check if first message is already a meta system prompt
        if let Some(first) = self.messages.first() {
            if first.is_meta {
                self.messages[0] = system_msg;
                return;
            }
        }

        self.messages.insert(0, system_msg);
    }

    /// Format a tool result for inclusion in the conversation.
    ///
    /// Applies output truncation for very long tool outputs to prevent
    /// context window overflow.
    pub fn add_formatted_tool_result(
        &mut self,
        tool_use_id: &str,
        content: &str,
        is_error: bool,
        max_output_chars: usize,
    ) -> &Message {
        let formatted = format_tool_output(content, max_output_chars);
        self.add_tool_result(tool_use_id, &formatted, is_error)
    }

    /// Track the context window usage for the current conversation.
    pub fn context_window_usage(&self, context_window: usize) -> ContextWindowUsage {
        let used_tokens = self.total_tokens_estimate();
        let used_pct = if context_window > 0 {
            used_tokens as f64 / context_window as f64
        } else {
            0.0
        };

        ContextWindowUsage {
            total_tokens: context_window,
            used_tokens,
            available_tokens: context_window.saturating_sub(used_tokens),
            used_percentage: used_pct,
            needs_compaction: used_pct > 0.75,
        }
    }

    /// Get the number of conversation turns (user-assistant pairs).
    pub fn turn_count(&self) -> usize {
        let user_count = self.count_by_role(Role::User);
        let assistant_count = self.count_by_role(Role::Assistant);
        user_count.min(assistant_count)
    }

    /// Fork the conversation for a sub-agent.
    ///
    /// Creates a new ConversationManager with a subset of the current
    /// conversation (the N most recent messages), plus an optional
    /// sub-agent system prompt.
    pub fn fork_for_subagent(
        &self,
        recent_messages: usize,
        subagent_prompt: Option<&str>,
    ) -> ConversationManager {
        let mut forked = ConversationManager::new();

        // Inject sub-agent system prompt if provided
        if let Some(prompt) = subagent_prompt {
            forked.inject_system_prompt(prompt);
        }

        // Copy the most recent messages
        let start = self.messages.len().saturating_sub(recent_messages);
        for msg in &self.messages[start..] {
            forked.add_message(msg.clone());
        }

        forked
    }

    /// Merge results from a sub-agent fork back into this conversation.
    ///
    /// Adds the sub-agent's response as a tool result message.
    pub fn merge_subagent_result(
        &mut self,
        tool_use_id: &str,
        subagent: &ConversationManager,
    ) {
        // Extract the last assistant response from the sub-agent
        let result_text = subagent.last_assistant_text()
            .unwrap_or_else(|| "[Sub-agent produced no response]".to_string());

        self.add_tool_result(tool_use_id, &result_text, false);
    }

    /// Get messages in a specific range of turns.
    ///
    /// A turn is a user-assistant message pair. Returns messages
    /// from turn `start` to turn `end` (exclusive).
    pub fn messages_in_turn_range(&self, start: usize, end: usize) -> Vec<&Message> {
        let mut result = Vec::new();
        let mut current_turn = 0;
        let mut in_turn = false;

        for msg in &self.messages {
            if msg.role == Role::User {
                if in_turn {
                    current_turn += 1;
                }
                in_turn = true;
            }

            if current_turn >= start && current_turn < end {
                result.push(msg);
            }

            if current_turn >= end {
                break;
            }
        }

        result
    }
}

/// Result of a conversation compaction operation.
#[derive(Debug, Clone)]
pub struct CompactionResult {
    /// Number of messages removed during compaction.
    pub messages_removed: usize,
    /// Estimated token count before compaction.
    pub tokens_before: usize,
    /// Estimated token count after compaction.
    pub tokens_after: usize,
    /// Whether a summary message was injected.
    pub summary_injected: bool,
}

impl CompactionResult {
    /// Tokens saved by compaction.
    pub fn tokens_saved(&self) -> usize {
        self.tokens_before.saturating_sub(self.tokens_after)
    }
}

/// Context window usage statistics.
#[derive(Debug, Clone)]
pub struct ContextWindowUsage {
    /// Total context window size in tokens.
    pub total_tokens: usize,
    /// Currently used tokens.
    pub used_tokens: usize,
    /// Available tokens remaining.
    pub available_tokens: usize,
    /// Percentage of context window used [0.0, 1.0].
    pub used_percentage: f64,
    /// Whether the conversation needs compaction (>75% used).
    pub needs_compaction: bool,
}

/// Format tool output, truncating if too long.
fn format_tool_output(content: &str, max_chars: usize) -> String {
    if content.len() <= max_chars {
        return content.to_string();
    }

    let half = max_chars / 2;
    let start = &content[..half];
    let end = &content[content.len() - half..];
    let omitted = content.len() - max_chars;

    format!(
        "{}\n\n... [{} characters omitted] ...\n\n{}",
        start, omitted, end
    )
}

impl Default for ConversationManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Estimate the token count for a single message.
fn estimate_message_tokens(message: &Message) -> usize {
    let content_chars: usize = message
        .content
        .iter()
        .map(|block| match block {
            ContentBlock::Text { text } => text.len(),
            ContentBlock::ToolUse { name, input, .. } => {
                name.len() + input.to_string().len()
            }
            ContentBlock::ToolResult { content, .. } => content.len(),
            ContentBlock::Image { .. } => 1000, // rough estimate for images
        })
        .sum();

    // Add overhead for role, metadata, etc.
    let overhead = 4;
    (content_chars / CHARS_PER_TOKEN) + overhead
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_is_empty() {
        let mgr = ConversationManager::new();
        assert!(mgr.is_empty());
        assert_eq!(mgr.message_count(), 0);
        assert!(mgr.last_message().is_none());
        assert_eq!(mgr.total_tokens_estimate(), 0);
    }

    #[test]
    fn test_add_user_message() {
        let mut mgr = ConversationManager::new();
        mgr.add_user_message("hello");
        assert_eq!(mgr.message_count(), 1);
        assert!(!mgr.is_empty());

        let msg = mgr.last_message().unwrap();
        assert_eq!(msg.role, Role::User);
        if let ContentBlock::Text { text } = &msg.content[0] {
            assert_eq!(text, "hello");
        } else {
            panic!("Expected text block");
        }
    }

    #[test]
    fn test_add_assistant_message() {
        let mut mgr = ConversationManager::new();
        mgr.add_assistant_message("response");
        assert_eq!(mgr.message_count(), 1);
        assert_eq!(mgr.count_by_role(Role::Assistant), 1);
        assert_eq!(mgr.count_by_role(Role::User), 0);
    }

    #[test]
    fn test_add_tool_result() {
        let mut mgr = ConversationManager::new();
        mgr.add_tool_result("tool_1", "output data", false);
        let msg = mgr.last_message().unwrap();
        assert_eq!(msg.role, Role::User);
        if let ContentBlock::ToolResult {
            tool_use_id,
            content,
            is_error,
        } = &msg.content[0]
        {
            assert_eq!(tool_use_id, "tool_1");
            assert_eq!(content, "output data");
            assert!(!is_error);
        } else {
            panic!("Expected ToolResult block");
        }
    }

    #[test]
    fn test_add_tool_result_error() {
        let mut mgr = ConversationManager::new();
        mgr.add_tool_result("t2", "file not found", true);
        let msg = mgr.last_message().unwrap();
        if let ContentBlock::ToolResult { is_error, .. } = &msg.content[0] {
            assert!(is_error);
        }
    }

    #[test]
    fn test_last_assistant_text() {
        let mut mgr = ConversationManager::new();
        mgr.add_user_message("q1");
        mgr.add_assistant_message("a1");
        mgr.add_user_message("q2");
        mgr.add_assistant_message("a2");
        assert_eq!(mgr.last_assistant_text().unwrap(), "a2");
    }

    #[test]
    fn test_last_assistant_text_none() {
        let mut mgr = ConversationManager::new();
        mgr.add_user_message("hello");
        assert!(mgr.last_assistant_text().is_none());
    }

    #[test]
    fn test_total_tokens_estimate_grows() {
        let mut mgr = ConversationManager::new();
        let t0 = mgr.total_tokens_estimate();
        mgr.add_user_message("hello world this is a test message");
        let t1 = mgr.total_tokens_estimate();
        assert!(t1 > t0);
        mgr.add_assistant_message("here is a long response with many words to increase the estimate");
        let t2 = mgr.total_tokens_estimate();
        assert!(t2 > t1);
    }

    #[test]
    fn test_trim_to_budget_removes_old_messages() {
        let mut mgr = ConversationManager::new();
        // Add several messages to exceed a small budget
        for i in 0..10 {
            if i % 2 == 0 {
                mgr.add_user_message(&format!("User message number {} with some extra text to bulk it up", i));
            } else {
                mgr.add_assistant_message(&format!("Assistant response number {} with extra content", i));
            }
        }

        let before = mgr.message_count();
        let removed = mgr.trim_to_budget(50);
        assert!(removed > 0);
        assert!(mgr.message_count() < before);
        // First message should be preserved
        assert_eq!(mgr.messages()[0].role, Role::User);
    }

    #[test]
    fn test_trim_to_budget_no_trim_needed() {
        let mut mgr = ConversationManager::new();
        mgr.add_user_message("hi");
        mgr.add_assistant_message("hello");
        let removed = mgr.trim_to_budget(100_000);
        assert_eq!(removed, 0);
        assert_eq!(mgr.message_count(), 2);
    }

    #[test]
    fn test_trim_to_budget_very_few_messages() {
        let mut mgr = ConversationManager::new();
        mgr.add_user_message("hi");
        let removed = mgr.trim_to_budget(1);
        assert_eq!(removed, 0); // Can't trim with <= 2 messages
    }

    #[test]
    fn test_from_messages() {
        let msgs = vec![
            Message {
                role: Role::User,
                content: vec![ContentBlock::Text {
                    text: "test".into(),
                }],
                id: None,
                uuid: None,
                parent_uuid: None,
                is_meta: false,
            },
        ];
        let mgr = ConversationManager::from_messages(msgs);
        assert_eq!(mgr.message_count(), 1);
    }

    #[test]
    fn test_clear() {
        let mut mgr = ConversationManager::new();
        mgr.add_user_message("a");
        mgr.add_assistant_message("b");
        assert_eq!(mgr.message_count(), 2);
        mgr.clear();
        assert!(mgr.is_empty());
    }

    #[test]
    fn test_count_by_role() {
        let mut mgr = ConversationManager::new();
        mgr.add_user_message("u1");
        mgr.add_assistant_message("a1");
        mgr.add_user_message("u2");
        assert_eq!(mgr.count_by_role(Role::User), 2);
        assert_eq!(mgr.count_by_role(Role::Assistant), 1);
        assert_eq!(mgr.count_by_role(Role::System), 0);
    }

    #[test]
    fn test_into_messages() {
        let mut mgr = ConversationManager::new();
        mgr.add_user_message("keep");
        let msgs = mgr.into_messages();
        assert_eq!(msgs.len(), 1);
    }

    #[test]
    fn test_default_trait() {
        let mgr = ConversationManager::default();
        assert!(mgr.is_empty());
    }

    #[test]
    fn test_estimate_message_tokens_non_zero() {
        let msg = Message {
            role: Role::User,
            content: vec![ContentBlock::Text {
                text: "hello world".into(),
            }],
            id: None,
            uuid: None,
            parent_uuid: None,
            is_meta: false,
        };
        let tokens = estimate_message_tokens(&msg);
        assert!(tokens > 0);
        // "hello world" is 11 chars, /4 = 2 + 4 overhead = 6
        assert_eq!(tokens, 6);
    }

    // ── New tests: Conversation compaction ──

    #[test]
    fn test_compact_basic() {
        let mut mgr = ConversationManager::new();
        for i in 0..10 {
            if i % 2 == 0 {
                mgr.add_user_message(&format!("User message number {}", i));
            } else {
                mgr.add_assistant_message(&format!("Assistant response number {}", i));
            }
        }
        assert_eq!(mgr.message_count(), 10);

        let result = mgr.compact(3, "This is a summary of the conversation so far.");
        assert!(result.messages_removed > 0);
        assert!(result.summary_injected);
        assert!(result.tokens_saved() > 0);
        // Should have: first message + summary + 3 recent = 5
        assert!(mgr.message_count() <= 6);
    }

    #[test]
    fn test_compact_too_few_messages() {
        let mut mgr = ConversationManager::new();
        mgr.add_user_message("hello");
        mgr.add_assistant_message("hi");
        let result = mgr.compact(3, "summary");
        assert_eq!(result.messages_removed, 0);
        assert!(!result.summary_injected);
    }

    #[test]
    fn test_compact_empty_summary() {
        let mut mgr = ConversationManager::new();
        for i in 0..6 {
            mgr.add_user_message(&format!("msg {}", i));
        }
        let result = mgr.compact(2, "");
        assert!(result.messages_removed > 0);
        assert!(!result.summary_injected);
    }

    // ── New tests: System prompt injection ──

    #[test]
    fn test_inject_system_prompt_empty_conversation() {
        let mut mgr = ConversationManager::new();
        mgr.inject_system_prompt("You are a helpful assistant.");
        assert_eq!(mgr.message_count(), 1);
        assert!(mgr.messages()[0].is_meta);
        if let ContentBlock::Text { text } = &mgr.messages()[0].content[0] {
            assert!(text.contains("helpful assistant"));
        }
    }

    #[test]
    fn test_inject_system_prompt_replaces_existing() {
        let mut mgr = ConversationManager::new();
        mgr.inject_system_prompt("First prompt");
        mgr.inject_system_prompt("Second prompt");
        assert_eq!(mgr.message_count(), 1);
        if let ContentBlock::Text { text } = &mgr.messages()[0].content[0] {
            assert!(text.contains("Second prompt"));
        }
    }

    #[test]
    fn test_inject_system_prompt_before_existing_messages() {
        let mut mgr = ConversationManager::new();
        mgr.add_user_message("hello");
        mgr.inject_system_prompt("Be helpful");
        assert_eq!(mgr.message_count(), 2);
        assert!(mgr.messages()[0].is_meta);
    }

    // ── New tests: Tool result formatting ──

    #[test]
    fn test_add_formatted_tool_result_short() {
        let mut mgr = ConversationManager::new();
        mgr.add_formatted_tool_result("t1", "short output", false, 1000);
        let msg = mgr.last_message().unwrap();
        if let ContentBlock::ToolResult { content, .. } = &msg.content[0] {
            assert_eq!(content, "short output");
        }
    }

    #[test]
    fn test_add_formatted_tool_result_truncated() {
        let mut mgr = ConversationManager::new();
        let long_output = "x".repeat(5000);
        mgr.add_formatted_tool_result("t1", &long_output, false, 100);
        let msg = mgr.last_message().unwrap();
        if let ContentBlock::ToolResult { content, .. } = &msg.content[0] {
            assert!(content.contains("characters omitted"));
            assert!(content.len() < 5000);
        }
    }

    #[test]
    fn test_format_tool_output_no_truncation() {
        let output = format_tool_output("short text", 100);
        assert_eq!(output, "short text");
    }

    #[test]
    fn test_format_tool_output_truncation() {
        let long = "a".repeat(200);
        let output = format_tool_output(&long, 50);
        assert!(output.contains("characters omitted"));
        assert!(output.len() < 200);
    }

    // ── New tests: Context window tracking ──

    #[test]
    fn test_context_window_usage_empty() {
        let mgr = ConversationManager::new();
        let usage = mgr.context_window_usage(200_000);
        assert_eq!(usage.total_tokens, 200_000);
        assert_eq!(usage.used_tokens, 0);
        assert_eq!(usage.available_tokens, 200_000);
        assert!(!usage.needs_compaction);
    }

    #[test]
    fn test_context_window_usage_with_messages() {
        let mut mgr = ConversationManager::new();
        mgr.add_user_message("hello world");
        mgr.add_assistant_message("hi there");
        let usage = mgr.context_window_usage(200_000);
        assert!(usage.used_tokens > 0);
        assert!(usage.available_tokens < 200_000);
        assert!(usage.used_percentage > 0.0);
        assert!(usage.used_percentage < 1.0);
    }

    // ── New tests: Turn counting ──

    #[test]
    fn test_turn_count_empty() {
        let mgr = ConversationManager::new();
        assert_eq!(mgr.turn_count(), 0);
    }

    #[test]
    fn test_turn_count_with_messages() {
        let mut mgr = ConversationManager::new();
        mgr.add_user_message("q1");
        mgr.add_assistant_message("a1");
        mgr.add_user_message("q2");
        mgr.add_assistant_message("a2");
        assert_eq!(mgr.turn_count(), 2);
    }

    #[test]
    fn test_turn_count_unbalanced() {
        let mut mgr = ConversationManager::new();
        mgr.add_user_message("q1");
        mgr.add_assistant_message("a1");
        mgr.add_user_message("q2");
        // No matching assistant message for q2
        assert_eq!(mgr.turn_count(), 1);
    }

    // ── New tests: Conversation forking ──

    #[test]
    fn test_fork_for_subagent() {
        let mut mgr = ConversationManager::new();
        mgr.add_user_message("msg1");
        mgr.add_assistant_message("resp1");
        mgr.add_user_message("msg2");
        mgr.add_assistant_message("resp2");
        mgr.add_user_message("msg3");

        let forked = mgr.fork_for_subagent(2, Some("You are a code reviewer."));
        // Should have system prompt + 2 recent messages
        assert!(forked.message_count() >= 2);
        // First message should be the injected system prompt
        assert!(forked.messages()[0].is_meta);
    }

    #[test]
    fn test_fork_for_subagent_no_prompt() {
        let mut mgr = ConversationManager::new();
        mgr.add_user_message("msg1");
        mgr.add_assistant_message("resp1");

        let forked = mgr.fork_for_subagent(1, None);
        assert_eq!(forked.message_count(), 1);
        assert!(!forked.messages()[0].is_meta);
    }

    #[test]
    fn test_merge_subagent_result() {
        let mut mgr = ConversationManager::new();
        mgr.add_user_message("task");

        let mut subagent = ConversationManager::new();
        subagent.add_user_message("sub-task");
        subagent.add_assistant_message("sub-result: code looks good");

        mgr.merge_subagent_result("tool_123", &subagent);
        assert_eq!(mgr.message_count(), 2);
        let last = mgr.last_message().unwrap();
        if let ContentBlock::ToolResult { content, .. } = &last.content[0] {
            assert!(content.contains("code looks good"));
        }
    }

    // ── New tests: Messages in turn range ──

    #[test]
    fn test_messages_in_turn_range() {
        let mut mgr = ConversationManager::new();
        mgr.add_user_message("turn0-user");
        mgr.add_assistant_message("turn0-assistant");
        mgr.add_user_message("turn1-user");
        mgr.add_assistant_message("turn1-assistant");
        mgr.add_user_message("turn2-user");
        mgr.add_assistant_message("turn2-assistant");

        let msgs = mgr.messages_in_turn_range(1, 2);
        assert!(!msgs.is_empty());
        // Should contain messages from turn 1
        let texts: Vec<String> = msgs.iter().filter_map(|m| {
            m.content.iter().find_map(|b| {
                if let ContentBlock::Text { text } = b { Some(text.clone()) } else { None }
            })
        }).collect();
        assert!(texts.iter().any(|t| t.contains("turn1")));
    }

    // ── New tests: CompactionResult ──

    #[test]
    fn test_compaction_result_tokens_saved() {
        let result = CompactionResult {
            messages_removed: 5,
            tokens_before: 1000,
            tokens_after: 300,
            summary_injected: true,
        };
        assert_eq!(result.tokens_saved(), 700);
    }
}
