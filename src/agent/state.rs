use crate::llm::types::{Message, Usage};

/// Why the agent loop terminated.
#[derive(Debug, Clone)]
pub enum Terminal {
    Completed,
    BlockingLimit,
    PromptTooLong,
    ModelError(String),
    AbortedStreaming,
    AbortedTools,
    HookStopped(String),
    MaxTurns,
    UserCancel,
}

/// Why the agent loop continues to the next iteration.
#[derive(Debug, Clone)]
pub enum Continue {
    /// Normal: tool results need to be processed.
    NextTurn,
    /// Model fallback triggered, retrying with fallback model.
    FallbackRetry { fallback_model: String },
    /// Context collapse freed tokens, retrying.
    CollapseDrainRetry,
    /// Reactive compact succeeded, retrying.
    ReactiveCompactRetry,
    /// Max output tokens escalated (e.g. 8k → 64k).
    MaxOutputTokensEscalate,
    /// Max output tokens recovery (append recovery prompt).
    MaxOutputTokensRecovery { attempt: u32 },
    /// Stop hook returned blocking errors, appending error message.
    StopHookBlocking,
    /// Token budget not exhausted, nudging model to continue.
    TokenBudgetContinuation { continuation_count: u32 },
}

/// Mutable state carried across loop iterations.
#[derive(Debug)]
pub struct LoopState {
    /// Current message array.
    pub messages: Vec<Message>,
    /// Cumulative usage across iterations.
    pub total_usage: Usage,
    /// Max output tokens recovery count (≤ 3).
    pub max_output_recovery_count: u32,
    /// Has reactive compact been attempted?
    pub has_attempted_reactive_compact: bool,
    /// Max output tokens override (e.g. escalated to 64k).
    pub max_output_override: Option<u32>,
    /// Current turn number.
    pub turn_count: u32,
    /// Why the last iteration continued (None on first iteration).
    pub transition: Option<Continue>,
    /// Stop hook active flag (prevents re-entrancy).
    pub stop_hook_active: bool,
    /// 连续权限拒绝次数（用于自动升级提示）
    pub consecutive_denials: u32,
}

impl LoopState {
    pub fn new(initial_messages: Vec<Message>) -> Self {
        Self {
            messages: initial_messages,
            total_usage: Usage::default(),
            max_output_recovery_count: 0,
            has_attempted_reactive_compact: false,
            max_output_override: None,
            turn_count: 0,
            transition: None,
            stop_hook_active: false,
            consecutive_denials: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::types::{ContentBlock, Role};

    fn make_message(role: Role, text: &str) -> Message {
        Message {
            role,
            content: vec![ContentBlock::Text { text: text.to_string() }],
            id: None,
            uuid: None,
            parent_uuid: None,
            is_meta: false,
        }
    }

    #[test]
    fn test_loop_state_new() {
        let msgs = vec![make_message(Role::User, "hello")];
        let state = LoopState::new(msgs);
        assert_eq!(state.messages.len(), 1);
        assert_eq!(state.turn_count, 0);
        assert_eq!(state.max_output_recovery_count, 0);
        assert!(!state.has_attempted_reactive_compact);
        assert!(state.max_output_override.is_none());
        assert!(state.transition.is_none());
        assert!(!state.stop_hook_active);
        assert_eq!(state.consecutive_denials, 0);
    }

    #[test]
    fn test_loop_state_empty_messages() {
        let state = LoopState::new(Vec::new());
        assert!(state.messages.is_empty());
    }

    #[test]
    fn test_terminal_variants_debug() {
        // Ensure all variants are constructible and debuggable
        let _t1 = Terminal::Completed;
        let _t2 = Terminal::BlockingLimit;
        let _t3 = Terminal::PromptTooLong;
        let _t4 = Terminal::ModelError("test".into());
        let _t5 = Terminal::AbortedStreaming;
        let _t6 = Terminal::AbortedTools;
        let _t7 = Terminal::HookStopped("hook".into());
        let _t8 = Terminal::MaxTurns;
        // Just verify they can be formatted
        assert!(!format!("{:?}", _t4).is_empty());
    }

    #[test]
    fn test_continue_variants_debug() {
        let _c1 = Continue::NextTurn;
        let _c2 = Continue::FallbackRetry { fallback_model: "gpt-4".into() };
        let _c3 = Continue::CollapseDrainRetry;
        let _c4 = Continue::ReactiveCompactRetry;
        let _c5 = Continue::MaxOutputTokensEscalate;
        let _c6 = Continue::MaxOutputTokensRecovery { attempt: 1 };
        let _c7 = Continue::StopHookBlocking;
        let _c8 = Continue::TokenBudgetContinuation { continuation_count: 5 };
        assert!(!format!("{:?}", _c2).is_empty());
    }

    #[test]
    fn test_usage_default() {
        let state = LoopState::new(Vec::new());
        assert_eq!(state.total_usage.input_tokens, 0);
        assert_eq!(state.total_usage.output_tokens, 0);
    }
}
