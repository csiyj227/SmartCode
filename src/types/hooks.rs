use serde::{Deserialize, Serialize};

/// Types of hook events that can be intercepted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum HookEventType {
    PreToolUse,
    PostToolUse,
    PreQuery,
    PostQuery,
    SessionStart,
    SessionEnd,
    Notification,
    Stop,
}

/// Decision made by a hook after evaluating an event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum HookDecision {
    /// Allow the operation to proceed.
    Allow,
    /// Block the operation with a reason.
    Block(String),
    /// Modify the operation input/output with the provided JSON value.
    Modify(serde_json::Value),
    /// Skip further hook processing.
    Skip,
}

/// Context passed to a hook when an event fires.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HookContext {
    /// The type of event that triggered this hook.
    pub event_type: HookEventType,
    /// The tool name, if the event is tool-related.
    pub tool_name: Option<String>,
    /// Optional input data associated with the event.
    pub input: Option<serde_json::Value>,
    /// The session in which the event occurred.
    pub session_id: String,
    /// Unix timestamp (seconds) when the event was created.
    pub timestamp: u64,
}

/// Result returned by a hook after processing an event.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HookResult {
    /// The decision the hook made.
    pub decision: HookDecision,
    /// Optional output data to pass downstream.
    pub output: Option<serde_json::Value>,
    /// How long the hook took to execute, in milliseconds.
    pub duration_ms: u64,
}

impl HookContext {
    /// Create a new hook context for a given event.
    pub fn new(event_type: HookEventType, session_id: &str, timestamp: u64) -> Self {
        Self {
            event_type,
            tool_name: None,
            input: None,
            session_id: session_id.to_string(),
            timestamp,
        }
    }
}

impl HookResult {
    /// Create an Allow result with no output.
    pub fn allow(duration_ms: u64) -> Self {
        Self {
            decision: HookDecision::Allow,
            output: None,
            duration_ms,
        }
    }

    /// Create a Block result with a reason.
    pub fn block(reason: &str, duration_ms: u64) -> Self {
        Self {
            decision: HookDecision::Block(reason.to_string()),
            output: None,
            duration_ms,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hook_context_creation() {
        let ctx = HookContext::new(HookEventType::PreToolUse, "sess-1", 1000);
        assert_eq!(ctx.event_type, HookEventType::PreToolUse);
        assert_eq!(ctx.session_id, "sess-1");
        assert!(ctx.tool_name.is_none());
    }

    #[test]
    fn test_hook_result_allow() {
        let result = HookResult::allow(42);
        assert_eq!(result.decision, HookDecision::Allow);
        assert_eq!(result.duration_ms, 42);
        assert!(result.output.is_none());
    }

    #[test]
    fn test_hook_result_block() {
        let result = HookResult::block("unsafe operation", 10);
        match &result.decision {
            HookDecision::Block(reason) => assert_eq!(reason, "unsafe operation"),
            _ => panic!("expected Block decision"),
        }
    }

    #[test]
    fn test_hook_decision_serialization() {
        let decision = HookDecision::Modify(serde_json::json!({"key": "value"}));
        let json = serde_json::to_string(&decision).unwrap();
        let back: HookDecision = serde_json::from_str(&json).unwrap();
        assert_eq!(back, decision);
    }

    #[test]
    fn test_hook_event_type_variants() {
        let events = vec![
            HookEventType::PreToolUse,
            HookEventType::PostToolUse,
            HookEventType::PreQuery,
            HookEventType::PostQuery,
            HookEventType::SessionStart,
            HookEventType::SessionEnd,
            HookEventType::Notification,
            HookEventType::Stop,
        ];
        for event in events {
            let json = serde_json::to_string(&event).unwrap();
            let back: HookEventType = serde_json::from_str(&json).unwrap();
            assert_eq!(back, event);
        }
    }
}
