use serde::{Deserialize, Serialize};
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};

/// Global counter for generating unique IDs when no UUID crate randomness is desired.
static ID_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Macro to reduce boilerplate when defining type-safe ID newtypes.
///
/// Each generated type wraps a `String` and implements:
/// `Display`, `Clone`, `Hash`, `Eq`, `PartialEq`, `Debug`, `Serialize`, `Deserialize`
///
/// It also provides `new()` (counter-based) and `from_str(s)` constructors.
macro_rules! define_id {
    ($name:ident, $prefix:expr) => {
        #[derive(Clone, Debug, Hash, Eq, PartialEq, Serialize, Deserialize)]
        pub struct $name(String);

        impl $name {
            /// Create a new ID using a global atomic counter with a type prefix.
            pub fn new() -> Self {
                let count = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
                Self(format!("{}_{}", $prefix, count))
            }

            /// Create an ID from an existing string value.
            pub fn from_str(s: &str) -> Self {
                Self(s.to_string())
            }

            /// Return the inner string value as a slice.
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}", self.0)
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }
    };
}

define_id!(SessionId, "sess");
define_id!(AgentId, "agent");
define_id!(MessageId, "msg");
define_id!(ToolCallId, "tc");
define_id!(ConversationId, "conv");
define_id!(TaskId, "task");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_session_id_new_generates_unique() {
        let id1 = SessionId::new();
        let id2 = SessionId::new();
        assert_ne!(id1, id2);
    }

    #[test]
    fn test_session_id_from_str() {
        let id = SessionId::from_str("my-session-123");
        assert_eq!(id.as_str(), "my-session-123");
        assert_eq!(format!("{}", id), "my-session-123");
    }

    #[test]
    fn test_agent_id_display() {
        let id = AgentId::from_str("agent-abc");
        assert_eq!(id.to_string(), "agent-abc");
    }

    #[test]
    fn test_message_id_clone_eq() {
        let id1 = MessageId::from_str("msg-1");
        let id2 = id1.clone();
        assert_eq!(id1, id2);
    }

    #[test]
    fn test_tool_call_id_hash() {
        use std::collections::HashSet;
        let mut set = HashSet::new();
        let id1 = ToolCallId::from_str("tc-1");
        let id2 = ToolCallId::from_str("tc-2");
        set.insert(id1.clone());
        set.insert(id2.clone());
        assert!(set.contains(&id1));
        assert!(set.contains(&id2));
        assert_eq!(set.len(), 2);
    }

    #[test]
    fn test_conversation_id_default() {
        let id = ConversationId::default();
        assert!(id.as_str().starts_with("conv_"));
    }

    #[test]
    fn test_task_id_serialization() {
        let id = TaskId::from_str("task-xyz");
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, "\"task-xyz\"");
        let deserialized: TaskId = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized, id);
    }
}
