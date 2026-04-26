use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Summary of a single message in the conversation.
#[derive(Debug, Clone)]
pub struct MessageSummary {
    /// Role of the message sender (e.g., "user", "assistant").
    pub role: String,
    /// Estimated token count for this message.
    pub token_count: usize,
    /// Whether this message contains tool use blocks.
    pub has_tool_use: bool,
    /// When this message was added.
    pub timestamp: Instant,
}

/// Summary of a single tool call.
#[derive(Debug, Clone)]
pub struct ToolCallSummary {
    /// Name of the tool that was called.
    pub tool_name: String,
    /// Whether the tool call succeeded.
    pub success: bool,
    /// How long the tool call took.
    pub duration: Duration,
}

/// Tracks the state of an ongoing conversation session.
#[derive(Debug)]
pub struct ConversationState {
    /// Summaries of all messages exchanged so far.
    pub messages: Vec<MessageSummary>,
    /// Number of conversational turns (user + assistant pairs).
    pub turn_count: usize,
    /// Total input tokens consumed.
    pub total_input_tokens: u64,
    /// Total output tokens consumed.
    pub total_output_tokens: u64,
    /// Summaries of all tool calls made.
    pub tool_calls: Vec<ToolCallSummary>,
    /// When the conversation started.
    pub started_at: Instant,
    /// When the last activity (message or tool call) occurred.
    pub last_activity: Instant,
}

impl ConversationState {
    /// Create a new empty conversation state.
    pub fn new() -> Self {
        let now = Instant::now();
        Self {
            messages: Vec::new(),
            turn_count: 0,
            total_input_tokens: 0,
            total_output_tokens: 0,
            tool_calls: Vec::new(),
            started_at: now,
            last_activity: now,
        }
    }

    /// Add a message to the conversation.
    ///
    /// Increments the turn count when an assistant message follows a user message.
    pub fn add_message(&mut self, role: &str, token_count: usize, has_tool_use: bool) {
        let now = Instant::now();

        // Count a turn when assistant replies
        if role == "assistant" {
            self.turn_count += 1;
            self.total_output_tokens += token_count as u64;
        } else {
            self.total_input_tokens += token_count as u64;
        }

        self.messages.push(MessageSummary {
            role: role.to_string(),
            token_count,
            has_tool_use,
            timestamp: now,
        });

        self.last_activity = now;
    }

    /// Record a tool call.
    pub fn add_tool_call(&mut self, tool_name: &str, success: bool, duration: Duration) {
        self.tool_calls.push(ToolCallSummary {
            tool_name: tool_name.to_string(),
            success,
            duration,
        });
        self.last_activity = Instant::now();
    }

    /// Total duration of the conversation so far.
    pub fn duration(&self) -> Duration {
        self.started_at.elapsed()
    }

    /// Average tokens per conversational turn (input + output).
    ///
    /// Returns 0 if no turns have been completed.
    pub fn average_tokens_per_turn(&self) -> u64 {
        if self.turn_count == 0 {
            return 0;
        }
        (self.total_input_tokens + self.total_output_tokens) / self.turn_count as u64
    }

    /// Summarize tool usage: map from tool name to (call_count, success_count).
    pub fn tool_usage_summary(&self) -> HashMap<String, (usize, usize)> {
        let mut summary: HashMap<String, (usize, usize)> = HashMap::new();
        for tc in &self.tool_calls {
            let entry = summary.entry(tc.tool_name.clone()).or_insert((0, 0));
            entry.0 += 1;
            if tc.success {
                entry.1 += 1;
            }
        }
        summary
    }

    /// Check whether the conversation has been idle for longer than the threshold.
    pub fn is_idle(&self, threshold: Duration) -> bool {
        self.last_activity.elapsed() >= threshold
    }

    /// Check whether the conversation needs compaction based on total tokens.
    pub fn needs_compact(&self, token_limit: usize) -> bool {
        let total = self.total_input_tokens + self.total_output_tokens;
        total as usize >= token_limit
    }

    /// Format a human-readable summary of the conversation state.
    pub fn format_summary(&self) -> String {
        let duration = self.duration();
        let mins = duration.as_secs() / 60;
        let secs = duration.as_secs() % 60;

        let tool_summary = self.tool_usage_summary();
        let tool_lines: Vec<String> = tool_summary
            .iter()
            .map(|(name, (total, success))| format!("  {}: {}/{} succeeded", name, success, total))
            .collect();

        let tool_section = if tool_lines.is_empty() {
            "  (none)".to_string()
        } else {
            tool_lines.join("\n")
        };

        format!(
            "Conversation Summary:\n\
             - Duration: {}m {}s\n\
             - Turns: {}\n\
             - Messages: {}\n\
             - Input tokens: {}\n\
             - Output tokens: {}\n\
             - Avg tokens/turn: {}\n\
             - Tool calls: {}\n\
             Tool usage:\n{}",
            mins,
            secs,
            self.turn_count,
            self.messages.len(),
            self.total_input_tokens,
            self.total_output_tokens,
            self.average_tokens_per_turn(),
            self.tool_calls.len(),
            tool_section,
        )
    }
}

impl Default for ConversationState {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// ConversationTurnIterator
// ---------------------------------------------------------------------------

/// A user-assistant pair representing one conversational turn.
#[derive(Debug, Clone)]
pub struct ConversationTurn {
    /// Index of the user message in the original message list.
    pub user_index: usize,
    /// The user message summary.
    pub user_message: MessageSummary,
    /// The assistant message summary (if present).
    pub assistant_message: Option<MessageSummary>,
    /// Index of the assistant message (if present).
    pub assistant_index: Option<usize>,
}

/// Iterator over user-assistant turn pairs in a conversation.
pub struct ConversationTurnIterator<'a> {
    messages: &'a [MessageSummary],
    pos: usize,
}

impl<'a> ConversationTurnIterator<'a> {
    pub fn new(messages: &'a [MessageSummary]) -> Self {
        Self { messages, pos: 0 }
    }
}

impl<'a> Iterator for ConversationTurnIterator<'a> {
    type Item = ConversationTurn;

    fn next(&mut self) -> Option<Self::Item> {
        // Find the next user message.
        while self.pos < self.messages.len() && self.messages[self.pos].role != "user" {
            self.pos += 1;
        }
        if self.pos >= self.messages.len() {
            return None;
        }
        let user_index = self.pos;
        let user_message = self.messages[user_index].clone();
        self.pos += 1;

        // Look for a following assistant message.
        let (assistant_message, assistant_index) =
            if self.pos < self.messages.len() && self.messages[self.pos].role == "assistant" {
                let ai = self.pos;
                let am = self.messages[ai].clone();
                self.pos += 1;
                (Some(am), Some(ai))
            } else {
                (None, None)
            };

        Some(ConversationTurn {
            user_index,
            user_message,
            assistant_message,
            assistant_index,
        })
    }
}

// ---------------------------------------------------------------------------
// Extended ConversationState methods
// ---------------------------------------------------------------------------

impl ConversationState {
    /// Return an iterator over user-assistant turn pairs.
    pub fn turns(&self) -> ConversationTurnIterator<'_> {
        ConversationTurnIterator::new(&self.messages)
    }

    /// Extract indices of the last N messages that contain tool use.
    pub fn extract_last_tool_results(&self, n: usize) -> Vec<usize> {
        self.messages
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, m)| m.has_tool_use)
            .take(n)
            .map(|(i, _)| i)
            .collect()
    }

    /// Count the number of messages that contain images (approximated by
    /// looking for messages tagged with tool use from the "user" role, which
    /// in practice carry image content blocks).
    ///
    /// Since `MessageSummary` does not track image presence directly, this
    /// uses a heuristic: user messages with `has_tool_use == true` are treated
    /// as image-bearing. Callers needing exact counts should inspect the
    /// underlying message content blocks.
    pub fn count_images(&self) -> usize {
        self.messages
            .iter()
            .filter(|m| m.role == "user" && m.has_tool_use)
            .count()
    }

    /// Estimate input token cost for the next turn based on average usage.
    ///
    /// Uses the rolling average of input tokens per turn. Returns 0 when no
    /// turns have been recorded yet.
    pub fn estimate_cost_for_next_turn(&self) -> u64 {
        if self.turn_count == 0 {
            return 0;
        }
        // Average input tokens per turn.
        let avg_input = self.total_input_tokens / self.turn_count as u64;
        // The next turn will roughly need: all accumulated input + one more
        // average user message, plus the growing conversation context.
        avg_input + (self.total_input_tokens / 2)
    }

    /// Find the optimal compaction point: the message index at which the
    /// conversation could be split so that everything before the point is
    /// summarized while everything after is kept verbatim.
    ///
    /// Heuristics:
    /// - Never split inside a tool-use sequence (keep tool call + result together).
    /// - Prefer splitting at a user-assistant boundary.
    /// - Target keeping the most recent ~`keep_tokens` tokens intact.
    pub fn find_compaction_point(&self, keep_tokens: usize) -> Option<usize> {
        if self.messages.is_empty() {
            return None;
        }

        // Walk backwards, accumulating tokens until we reach `keep_tokens`.
        let mut accumulated = 0usize;
        let mut candidate: Option<usize> = None;

        for i in (0..self.messages.len()).rev() {
            accumulated += self.messages[i].token_count;
            if accumulated >= keep_tokens {
                // Find a clean boundary at or after `i`.
                candidate = Some(self.find_clean_boundary(i));
                break;
            }
        }

        // If we never exceeded keep_tokens, the whole conversation fits.
        candidate
    }

    /// Starting from `index`, walk forward to find a clean user-message
    /// boundary that is not inside a tool-use sequence.
    fn find_clean_boundary(&self, index: usize) -> usize {
        let mut pos = index;
        while pos < self.messages.len() {
            // If this is a user message and the previous message (if any) is
            // not a tool-use message, this is a clean boundary.
            if self.messages[pos].role == "user" {
                if pos == 0 || !self.messages[pos - 1].has_tool_use {
                    return pos;
                }
            }
            pos += 1;
        }
        // Fallback: return the original index.
        index
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_conversation_state() {
        let state = ConversationState::new();
        assert_eq!(state.messages.len(), 0);
        assert_eq!(state.turn_count, 0);
        assert_eq!(state.total_input_tokens, 0);
        assert_eq!(state.total_output_tokens, 0);
        assert_eq!(state.tool_calls.len(), 0);
    }

    #[test]
    fn test_add_message_user() {
        let mut state = ConversationState::new();
        state.add_message("user", 100, false);
        assert_eq!(state.messages.len(), 1);
        assert_eq!(state.turn_count, 0);
        assert_eq!(state.total_input_tokens, 100);
        assert_eq!(state.total_output_tokens, 0);
    }

    #[test]
    fn test_add_message_assistant_increments_turn() {
        let mut state = ConversationState::new();
        state.add_message("user", 100, false);
        state.add_message("assistant", 200, false);
        assert_eq!(state.turn_count, 1);
        assert_eq!(state.total_input_tokens, 100);
        assert_eq!(state.total_output_tokens, 200);
    }

    #[test]
    fn test_add_tool_call() {
        let mut state = ConversationState::new();
        state.add_tool_call("Bash", true, Duration::from_millis(150));
        state.add_tool_call("Read", false, Duration::from_millis(50));
        assert_eq!(state.tool_calls.len(), 2);
        assert!(state.tool_calls[0].success);
        assert!(!state.tool_calls[1].success);
    }

    #[test]
    fn test_average_tokens_per_turn_no_turns() {
        let state = ConversationState::new();
        assert_eq!(state.average_tokens_per_turn(), 0);
    }

    #[test]
    fn test_average_tokens_per_turn() {
        let mut state = ConversationState::new();
        state.add_message("user", 100, false);
        state.add_message("assistant", 300, false);
        state.add_message("user", 100, false);
        state.add_message("assistant", 300, false);
        // 2 turns, total 800 tokens => avg 400
        assert_eq!(state.average_tokens_per_turn(), 400);
    }

    #[test]
    fn test_tool_usage_summary() {
        let mut state = ConversationState::new();
        state.add_tool_call("Bash", true, Duration::from_millis(100));
        state.add_tool_call("Bash", false, Duration::from_millis(200));
        state.add_tool_call("Read", true, Duration::from_millis(50));

        let summary = state.tool_usage_summary();
        assert_eq!(summary.get("Bash"), Some(&(2, 1)));
        assert_eq!(summary.get("Read"), Some(&(1, 1)));
    }

    #[test]
    fn test_needs_compact() {
        let mut state = ConversationState::new();
        state.add_message("user", 5000, false);
        state.add_message("assistant", 5000, false);
        assert!(state.needs_compact(8000));
        assert!(!state.needs_compact(20000));
    }

    #[test]
    fn test_is_idle() {
        let state = ConversationState::new();
        // Just created, should not be idle for a long threshold
        assert!(!state.is_idle(Duration::from_secs(60)));
        // But should be idle for a zero threshold
        assert!(state.is_idle(Duration::from_secs(0)));
    }

    #[test]
    fn test_format_summary() {
        let mut state = ConversationState::new();
        state.add_message("user", 100, false);
        state.add_message("assistant", 200, true);
        state.add_tool_call("Bash", true, Duration::from_millis(100));

        let summary = state.format_summary();
        assert!(summary.contains("Conversation Summary:"));
        assert!(summary.contains("Turns: 1"));
        assert!(summary.contains("Messages: 2"));
        assert!(summary.contains("Bash"));
    }

    #[test]
    fn test_format_summary_empty() {
        let state = ConversationState::new();
        let summary = state.format_summary();
        assert!(summary.contains("Turns: 0"));
        assert!(summary.contains("(none)"));
    }

    #[test]
    fn test_default_trait() {
        let state = ConversationState::default();
        assert_eq!(state.turn_count, 0);
        assert_eq!(state.messages.len(), 0);
    }

    // --- Tests for new methods ---

    #[test]
    fn test_turn_iterator_basic() {
        let mut state = ConversationState::new();
        state.add_message("user", 50, false);
        state.add_message("assistant", 100, false);
        state.add_message("user", 60, false);
        state.add_message("assistant", 110, false);

        let turns: Vec<_> = state.turns().collect();
        assert_eq!(turns.len(), 2);
        assert_eq!(turns[0].user_index, 0);
        assert!(turns[0].assistant_message.is_some());
        assert_eq!(turns[1].user_index, 2);
    }

    #[test]
    fn test_turn_iterator_trailing_user() {
        let mut state = ConversationState::new();
        state.add_message("user", 50, false);
        state.add_message("assistant", 100, false);
        state.add_message("user", 60, false);
        // No assistant reply for the last user message.

        let turns: Vec<_> = state.turns().collect();
        assert_eq!(turns.len(), 2);
        assert!(turns[1].assistant_message.is_none());
    }

    #[test]
    fn test_turn_iterator_empty() {
        let state = ConversationState::new();
        let turns: Vec<_> = state.turns().collect();
        assert!(turns.is_empty());
    }

    #[test]
    fn test_extract_last_tool_results() {
        let mut state = ConversationState::new();
        state.add_message("user", 50, false);
        state.add_message("assistant", 100, true); // tool use at index 1
        state.add_message("user", 40, false);
        state.add_message("assistant", 80, true); // tool use at index 3
        state.add_message("user", 30, false);

        let indices = state.extract_last_tool_results(1);
        assert_eq!(indices, vec![3]);

        let indices_all = state.extract_last_tool_results(10);
        assert_eq!(indices_all, vec![3, 1]);
    }

    #[test]
    fn test_extract_last_tool_results_none() {
        let mut state = ConversationState::new();
        state.add_message("user", 50, false);
        state.add_message("assistant", 100, false);

        let indices = state.extract_last_tool_results(5);
        assert!(indices.is_empty());
    }

    #[test]
    fn test_count_images() {
        let mut state = ConversationState::new();
        state.add_message("user", 50, true); // image-bearing
        state.add_message("assistant", 100, false);
        state.add_message("user", 60, false); // no image
        state.add_message("user", 70, true); // image-bearing

        assert_eq!(state.count_images(), 2);
    }

    #[test]
    fn test_estimate_cost_for_next_turn_no_turns() {
        let state = ConversationState::new();
        assert_eq!(state.estimate_cost_for_next_turn(), 0);
    }

    #[test]
    fn test_estimate_cost_for_next_turn() {
        let mut state = ConversationState::new();
        state.add_message("user", 200, false);
        state.add_message("assistant", 300, false);
        // 1 turn, avg input = 200, total_input = 200
        let cost = state.estimate_cost_for_next_turn();
        // 200 + 200/2 = 300
        assert_eq!(cost, 300);
    }

    #[test]
    fn test_find_compaction_point_empty() {
        let state = ConversationState::new();
        assert_eq!(state.find_compaction_point(100), None);
    }

    #[test]
    fn test_find_compaction_point() {
        let mut state = ConversationState::new();
        state.add_message("user", 100, false);
        state.add_message("assistant", 200, false);
        state.add_message("user", 100, false);
        state.add_message("assistant", 200, false);
        state.add_message("user", 100, false);

        // Keep last 300 tokens -> should split around index 2 or 3
        let point = state.find_compaction_point(300);
        assert!(point.is_some());
        let p = point.unwrap();
        // Should land on a user message boundary.
        assert_eq!(state.messages[p].role, "user");
    }

    #[test]
    fn test_find_compaction_point_all_fits() {
        let mut state = ConversationState::new();
        state.add_message("user", 10, false);
        state.add_message("assistant", 20, false);
        // Total 30, keep 100 -> everything fits, no compaction needed.
        assert_eq!(state.find_compaction_point(100), None);
    }
}
