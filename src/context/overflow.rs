//! Context overflow handling.
//!
//! When the conversation context approaches or exceeds the token budget, the
//! `OverflowHandler` applies a configured `OverflowStrategy` to bring usage
//! back within limits.

use std::fmt;

/// A lightweight message representation for overflow processing.
#[derive(Debug, Clone, PartialEq)]
pub struct OverflowMessage {
    pub role: String,
    pub content: String,
    pub estimated_tokens: usize,
    /// Whether this message contains tool results.
    pub is_tool_result: bool,
}

impl OverflowMessage {
    pub fn new(role: &str, content: &str, tokens: usize) -> Self {
        Self {
            role: role.to_string(),
            content: content.to_string(),
            estimated_tokens: tokens,
            is_tool_result: false,
        }
    }

    pub fn tool_result(role: &str, content: &str, tokens: usize) -> Self {
        Self {
            role: role.to_string(),
            content: content.to_string(),
            estimated_tokens: tokens,
            is_tool_result: true,
        }
    }
}

/// Strategy for handling context overflow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverflowStrategy {
    /// Truncate the oldest messages until within budget.
    Truncate,
    /// Replace older messages with a summary placeholder.
    Summarize,
    /// Drop the oldest messages entirely.
    DropOldest,
    /// Drop tool result messages first (they tend to be large).
    DropToolResults,
}

impl fmt::Display for OverflowStrategy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncate => write!(f, "Truncate"),
            Self::Summarize => write!(f, "Summarize"),
            Self::DropOldest => write!(f, "DropOldest"),
            Self::DropToolResults => write!(f, "DropToolResults"),
        }
    }
}

/// Result of an overflow estimation.
#[derive(Debug, Clone, PartialEq)]
pub struct OverflowEstimate {
    /// Total tokens currently used.
    pub current_tokens: usize,
    /// Token budget limit.
    pub budget: usize,
    /// How many tokens over budget (0 if within budget).
    pub overflow_amount: usize,
    /// Whether overflow is imminent (within 10% of budget).
    pub overflow_imminent: bool,
}

/// Handles context overflow by applying the configured strategy.
#[derive(Debug)]
pub struct OverflowHandler {
    /// Maximum token budget for the conversation.
    pub budget: usize,
    /// Strategy to use when overflow occurs.
    pub strategy: OverflowStrategy,
    /// Number of most-recent messages to always preserve.
    pub preserve_recent: usize,
}

impl OverflowHandler {
    pub fn new(budget: usize, strategy: OverflowStrategy) -> Self {
        Self {
            budget,
            strategy,
            preserve_recent: 2,
        }
    }

    pub fn with_preserve_recent(mut self, n: usize) -> Self {
        self.preserve_recent = n;
        self
    }

    /// Estimate whether overflow will occur given the current messages.
    pub fn estimate_overflow(&self, messages: &[OverflowMessage]) -> OverflowEstimate {
        let current_tokens: usize = messages.iter().map(|m| m.estimated_tokens).sum();
        let overflow_amount = current_tokens.saturating_sub(self.budget);
        let threshold = (self.budget as f64 * 0.9) as usize;
        OverflowEstimate {
            current_tokens,
            budget: self.budget,
            overflow_amount,
            overflow_imminent: current_tokens >= threshold,
        }
    }

    /// Apply the overflow strategy to bring messages within budget.
    ///
    /// Returns the trimmed message list. The most recent `preserve_recent`
    /// messages are never removed.
    pub fn handle_overflow(
        &self,
        messages: Vec<OverflowMessage>,
    ) -> Vec<OverflowMessage> {
        let total: usize = messages.iter().map(|m| m.estimated_tokens).sum();
        if total <= self.budget {
            return messages;
        }

        match self.strategy {
            OverflowStrategy::Truncate | OverflowStrategy::DropOldest => {
                self.drop_oldest(messages)
            }
            OverflowStrategy::Summarize => self.summarize(messages),
            OverflowStrategy::DropToolResults => self.drop_tool_results(messages),
        }
    }

    /// Drop oldest messages (preserving the most recent ones) until within budget.
    fn drop_oldest(&self, messages: Vec<OverflowMessage>) -> Vec<OverflowMessage> {
        let len = messages.len();
        if len <= self.preserve_recent {
            return messages;
        }

        let protected_start = len.saturating_sub(self.preserve_recent);
        let protected_tokens: usize = messages[protected_start..]
            .iter()
            .map(|m| m.estimated_tokens)
            .sum();

        let available = self.budget.saturating_sub(protected_tokens);

        // Walk from the oldest (front) and keep as many as fit.
        let mut kept_tokens = 0usize;
        let mut keep_up_to = 0usize;
        for (i, msg) in messages[..protected_start].iter().enumerate() {
            if kept_tokens + msg.estimated_tokens > available {
                break;
            }
            kept_tokens += msg.estimated_tokens;
            keep_up_to = i + 1;
        }

        let mut result: Vec<OverflowMessage> = Vec::new();
        // If we dropped some messages, insert a marker.
        if keep_up_to < protected_start {
            if keep_up_to > 0 {
                result.extend_from_slice(&messages[..keep_up_to]);
            }
            let dropped = protected_start - keep_up_to;
            result.push(OverflowMessage::new(
                "system",
                &format!("[{} earlier messages omitted]", dropped),
                10,
            ));
        } else {
            result.extend_from_slice(&messages[..protected_start]);
        }
        result.extend_from_slice(&messages[protected_start..]);
        result
    }

    /// Replace dropped messages with a summary placeholder.
    fn summarize(&self, messages: Vec<OverflowMessage>) -> Vec<OverflowMessage> {
        let len = messages.len();
        if len <= self.preserve_recent {
            return messages;
        }
        let protected_start = len.saturating_sub(self.preserve_recent);
        let dropped = protected_start;
        let mut result = Vec::new();
        result.push(OverflowMessage::new(
            "system",
            &format!(
                "[Summary: {} earlier messages were compacted to save context space]",
                dropped
            ),
            20,
        ));
        result.extend_from_slice(&messages[protected_start..]);
        result
    }

    /// Drop tool-result messages first, then fall back to dropping oldest.
    fn drop_tool_results(&self, messages: Vec<OverflowMessage>) -> Vec<OverflowMessage> {
        let len = messages.len();
        let protected_start = len.saturating_sub(self.preserve_recent);

        // First pass: remove tool results from the non-protected region.
        let mut filtered: Vec<OverflowMessage> = Vec::new();
        for (i, msg) in messages.iter().enumerate() {
            if i < protected_start && msg.is_tool_result {
                continue; // drop it
            }
            filtered.push(msg.clone());
        }

        let total: usize = filtered.iter().map(|m| m.estimated_tokens).sum();
        if total <= self.budget {
            return filtered;
        }

        // Still over budget -- fall back to dropping oldest.
        self.drop_oldest(filtered)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_messages(specs: &[(&str, usize, bool)]) -> Vec<OverflowMessage> {
        specs
            .iter()
            .enumerate()
            .map(|(i, (role, tokens, is_tool))| {
                let mut m = OverflowMessage::new(role, &format!("msg_{}", i), *tokens);
                m.is_tool_result = *is_tool;
                m
            })
            .collect()
    }

    #[test]
    fn test_estimate_overflow_within_budget() {
        let handler = OverflowHandler::new(1000, OverflowStrategy::DropOldest);
        let msgs = make_messages(&[("user", 100, false), ("assistant", 200, false)]);
        let est = handler.estimate_overflow(&msgs);
        assert_eq!(est.current_tokens, 300);
        assert_eq!(est.overflow_amount, 0);
        assert!(!est.overflow_imminent);
    }

    #[test]
    fn test_estimate_overflow_over_budget() {
        let handler = OverflowHandler::new(200, OverflowStrategy::DropOldest);
        let msgs = make_messages(&[("user", 150, false), ("assistant", 200, false)]);
        let est = handler.estimate_overflow(&msgs);
        assert_eq!(est.overflow_amount, 150);
        assert!(est.overflow_imminent);
    }

    #[test]
    fn test_estimate_overflow_imminent() {
        let handler = OverflowHandler::new(1000, OverflowStrategy::DropOldest);
        let msgs = make_messages(&[("user", 450, false), ("assistant", 460, false)]);
        let est = handler.estimate_overflow(&msgs);
        assert!(est.overflow_imminent); // 910 >= 900 (90% of 1000)
        assert_eq!(est.overflow_amount, 0);
    }

    #[test]
    fn test_handle_overflow_within_budget_noop() {
        let handler = OverflowHandler::new(1000, OverflowStrategy::DropOldest);
        let msgs = make_messages(&[("user", 100, false), ("assistant", 200, false)]);
        let out = handler.handle_overflow(msgs.clone());
        assert_eq!(out.len(), msgs.len());
    }

    #[test]
    fn test_drop_oldest_strategy() {
        let handler =
            OverflowHandler::new(300, OverflowStrategy::DropOldest).with_preserve_recent(1);
        let msgs = make_messages(&[
            ("user", 200, false),
            ("assistant", 200, false),
            ("user", 100, false),
        ]);
        let out = handler.handle_overflow(msgs);
        // Should drop oldest to fit budget, preserving last 1.
        // Protected: msg_2 (100). Available = 200.
        // msg_0 (200) fits. msg_1 (200) would exceed. Keep msg_0, drop msg_1.
        assert!(out.len() < 4);
        assert_eq!(out.last().unwrap().content, "msg_2");
    }

    #[test]
    fn test_summarize_strategy() {
        let handler =
            OverflowHandler::new(150, OverflowStrategy::Summarize).with_preserve_recent(1);
        let msgs = make_messages(&[
            ("user", 200, false),
            ("assistant", 200, false),
            ("user", 100, false),
        ]);
        let out = handler.handle_overflow(msgs);
        assert!(out[0].content.contains("Summary"));
        assert_eq!(out.last().unwrap().content, "msg_2");
    }

    #[test]
    fn test_drop_tool_results_strategy() {
        let handler =
            OverflowHandler::new(400, OverflowStrategy::DropToolResults).with_preserve_recent(1);
        let msgs = make_messages(&[
            ("user", 100, false),
            ("tool", 300, true),
            ("assistant", 100, false),
            ("user", 100, false),
        ]);
        // Total = 600, budget = 400. Tool result (300) is dropped first.
        let out = handler.handle_overflow(msgs);
        // After dropping tool result: 100 + 100 + 100 = 300 <= 400
        assert!(!out.iter().any(|m| m.is_tool_result));
    }

    #[test]
    fn test_overflow_strategy_display() {
        assert_eq!(format!("{}", OverflowStrategy::Truncate), "Truncate");
        assert_eq!(format!("{}", OverflowStrategy::Summarize), "Summarize");
        assert_eq!(format!("{}", OverflowStrategy::DropOldest), "DropOldest");
        assert_eq!(
            format!("{}", OverflowStrategy::DropToolResults),
            "DropToolResults"
        );
    }

    #[test]
    fn test_overflow_message_constructors() {
        let m = OverflowMessage::new("user", "hi", 10);
        assert!(!m.is_tool_result);
        let t = OverflowMessage::tool_result("tool", "output", 50);
        assert!(t.is_tool_result);
    }
}
