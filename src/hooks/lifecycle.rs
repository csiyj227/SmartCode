//! Lifecycle hook management
//!
//! Provides hooks that fire at key points in the application lifecycle
//! (session, query, turn, compact, tool execution).

/// Events in the application lifecycle that can trigger hooks.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum LifecycleEvent {
    SessionStart,
    SessionEnd,
    QueryStart,
    QueryEnd,
    TurnStart,
    TurnEnd,
    CompactStart,
    CompactEnd,
    ToolStart(String),
    ToolEnd(String),
}

impl LifecycleEvent {
    /// Return a string tag for grouping (tool events use "tool_start"/"tool_end").
    pub fn tag(&self) -> &str {
        match self {
            Self::SessionStart => "session_start",
            Self::SessionEnd => "session_end",
            Self::QueryStart => "query_start",
            Self::QueryEnd => "query_end",
            Self::TurnStart => "turn_start",
            Self::TurnEnd => "turn_end",
            Self::CompactStart => "compact_start",
            Self::CompactEnd => "compact_end",
            Self::ToolStart(_) => "tool_start",
            Self::ToolEnd(_) => "tool_end",
        }
    }
}

/// A registered lifecycle hook.
#[derive(Debug, Clone)]
pub struct LifecycleHook {
    /// The event this hook listens for
    pub event: LifecycleEvent,
    /// Unique identifier for this hook registration
    pub handler_id: String,
    /// Execution priority (lower runs first)
    pub priority: i32,
}

/// Manages registration and lookup of lifecycle hooks.
#[derive(Debug)]
pub struct LifecycleManager {
    hooks: Vec<LifecycleHook>,
    enabled: bool,
}

impl LifecycleManager {
    /// Create a new, enabled lifecycle manager.
    pub fn new() -> Self {
        Self {
            hooks: Vec::new(),
            enabled: true,
        }
    }

    /// Register a lifecycle hook.
    pub fn register(&mut self, hook: LifecycleHook) {
        self.hooks.push(hook);
        // Keep sorted by priority so list_for_event returns in order
        self.hooks.sort_by_key(|h| h.priority);
    }

    /// Unregister a hook by handler ID. Returns true if a hook was removed.
    pub fn unregister(&mut self, handler_id: &str) -> bool {
        let before = self.hooks.len();
        self.hooks.retain(|h| h.handler_id != handler_id);
        self.hooks.len() < before
    }

    /// Return hooks registered for a specific event, ordered by priority.
    ///
    /// For `ToolStart`/`ToolEnd`, this matches hooks with the same tool name
    /// as well as hooks registered for any tool (matching by tag).
    pub fn list_for_event(&self, event: &LifecycleEvent) -> Vec<&LifecycleHook> {
        if !self.enabled {
            return Vec::new();
        }
        self.hooks
            .iter()
            .filter(|h| &h.event == event || h.event.tag() == event.tag() && matches!(&h.event, LifecycleEvent::ToolStart(s) | LifecycleEvent::ToolEnd(s) if s.is_empty()))
            .collect()
    }

    /// Return the total number of registered hooks.
    pub fn trigger_count(&self) -> usize {
        self.hooks.len()
    }

    /// Check whether the manager is enabled.
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Enable or disable the manager.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Remove all registered hooks.
    pub fn clear(&mut self) {
        self.hooks.clear();
    }
}

impl Default for LifecycleManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_register_and_count() {
        let mut mgr = LifecycleManager::new();
        mgr.register(LifecycleHook {
            event: LifecycleEvent::SessionStart,
            handler_id: "h1".into(),
            priority: 0,
        });
        mgr.register(LifecycleHook {
            event: LifecycleEvent::SessionEnd,
            handler_id: "h2".into(),
            priority: 10,
        });
        assert_eq!(mgr.trigger_count(), 2);
    }

    #[test]
    fn test_unregister() {
        let mut mgr = LifecycleManager::new();
        mgr.register(LifecycleHook {
            event: LifecycleEvent::QueryStart,
            handler_id: "h1".into(),
            priority: 0,
        });
        assert!(mgr.unregister("h1"));
        assert!(!mgr.unregister("h1")); // already removed
        assert_eq!(mgr.trigger_count(), 0);
    }

    #[test]
    fn test_list_for_event_filters() {
        let mut mgr = LifecycleManager::new();
        mgr.register(LifecycleHook {
            event: LifecycleEvent::TurnStart,
            handler_id: "a".into(),
            priority: 0,
        });
        mgr.register(LifecycleHook {
            event: LifecycleEvent::TurnEnd,
            handler_id: "b".into(),
            priority: 0,
        });
        let hooks = mgr.list_for_event(&LifecycleEvent::TurnStart);
        assert_eq!(hooks.len(), 1);
        assert_eq!(hooks[0].handler_id, "a");
    }

    #[test]
    fn test_priority_ordering() {
        let mut mgr = LifecycleManager::new();
        mgr.register(LifecycleHook {
            event: LifecycleEvent::SessionStart,
            handler_id: "low".into(),
            priority: 100,
        });
        mgr.register(LifecycleHook {
            event: LifecycleEvent::SessionStart,
            handler_id: "high".into(),
            priority: -10,
        });
        let hooks = mgr.list_for_event(&LifecycleEvent::SessionStart);
        assert_eq!(hooks[0].handler_id, "high");
        assert_eq!(hooks[1].handler_id, "low");
    }

    #[test]
    fn test_disabled_returns_empty() {
        let mut mgr = LifecycleManager::new();
        mgr.register(LifecycleHook {
            event: LifecycleEvent::SessionStart,
            handler_id: "h".into(),
            priority: 0,
        });
        mgr.set_enabled(false);
        assert!(mgr.list_for_event(&LifecycleEvent::SessionStart).is_empty());
    }

    #[test]
    fn test_clear() {
        let mut mgr = LifecycleManager::new();
        mgr.register(LifecycleHook {
            event: LifecycleEvent::SessionStart,
            handler_id: "h".into(),
            priority: 0,
        });
        mgr.clear();
        assert_eq!(mgr.trigger_count(), 0);
    }

    #[test]
    fn test_tool_event_tag() {
        let event = LifecycleEvent::ToolStart("bash".into());
        assert_eq!(event.tag(), "tool_start");
    }
}
