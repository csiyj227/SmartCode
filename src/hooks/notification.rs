//! Notification hook management
//!
//! Routes notifications to different output channels based on event filters.

use std::path::PathBuf;

/// Channel through which a notification is delivered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotificationChannel {
    /// Print to standard output
    Stdout,
    /// Append to a file
    File(PathBuf),
    /// Send to a webhook URL
    Webhook(String),
    /// Custom channel identified by name
    Custom(String),
}

/// A notification hook that optionally filters by event name.
#[derive(Debug, Clone)]
pub struct NotificationHook {
    /// Unique identifier for this hook
    pub id: String,
    /// If set, only events matching one of these names trigger the hook
    pub event_filter: Option<Vec<String>>,
    /// Delivery channel
    pub channel: NotificationChannel,
}

/// Manages a collection of notification hooks.
#[derive(Debug)]
pub struct NotificationManager {
    hooks: Vec<NotificationHook>,
}

impl NotificationManager {
    /// Create a new, empty notification manager.
    pub fn new() -> Self {
        Self { hooks: Vec::new() }
    }

    /// Add a notification hook.
    pub fn add_hook(&mut self, hook: NotificationHook) {
        self.hooks.push(hook);
    }

    /// Remove a hook by ID. Returns true if a hook was removed.
    pub fn remove_hook(&mut self, id: &str) -> bool {
        let before = self.hooks.len();
        self.hooks.retain(|h| h.id != id);
        self.hooks.len() < before
    }

    /// Return all hooks that match a given event name.
    ///
    /// A hook matches if it has no filter or if the event name is in its filter list.
    pub fn hooks_for_event(&self, event_name: &str) -> Vec<&NotificationHook> {
        self.hooks
            .iter()
            .filter(|h| match &h.event_filter {
                None => true,
                Some(filter) => filter.iter().any(|f| f == event_name),
            })
            .collect()
    }

    /// Format a simple notification message for a given event and payload.
    pub fn format_notification(event_name: &str, message: &str) -> String {
        format!("[{event_name}] {message}")
    }

    /// Return the total number of registered hooks.
    pub fn count(&self) -> usize {
        self.hooks.len()
    }
}

impl Default for NotificationManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_add_and_count() {
        let mut mgr = NotificationManager::new();
        mgr.add_hook(NotificationHook {
            id: "h1".into(),
            event_filter: None,
            channel: NotificationChannel::Stdout,
        });
        assert_eq!(mgr.count(), 1);
    }

    #[test]
    fn test_remove_hook() {
        let mut mgr = NotificationManager::new();
        mgr.add_hook(NotificationHook {
            id: "h1".into(),
            event_filter: None,
            channel: NotificationChannel::Stdout,
        });
        assert!(mgr.remove_hook("h1"));
        assert!(!mgr.remove_hook("h1"));
        assert_eq!(mgr.count(), 0);
    }

    #[test]
    fn test_hooks_for_event_no_filter() {
        let mut mgr = NotificationManager::new();
        mgr.add_hook(NotificationHook {
            id: "all".into(),
            event_filter: None,
            channel: NotificationChannel::Stdout,
        });
        let hooks = mgr.hooks_for_event("anything");
        assert_eq!(hooks.len(), 1);
    }

    #[test]
    fn test_hooks_for_event_with_filter() {
        let mut mgr = NotificationManager::new();
        mgr.add_hook(NotificationHook {
            id: "filtered".into(),
            event_filter: Some(vec!["error".into(), "warning".into()]),
            channel: NotificationChannel::File(PathBuf::from("/tmp/log.txt")),
        });
        assert_eq!(mgr.hooks_for_event("error").len(), 1);
        assert_eq!(mgr.hooks_for_event("info").len(), 0);
    }

    #[test]
    fn test_format_notification() {
        let msg = NotificationManager::format_notification("tool_error", "timeout");
        assert_eq!(msg, "[tool_error] timeout");
    }

    #[test]
    fn test_channel_variants() {
        let channels = vec![
            NotificationChannel::Stdout,
            NotificationChannel::File(PathBuf::from("/tmp/n.log")),
            NotificationChannel::Webhook("https://hooks.example.com".into()),
            NotificationChannel::Custom("slack".into()),
        ];
        // Ensure PartialEq works
        assert_eq!(channels[0], NotificationChannel::Stdout);
        assert_ne!(channels[0], channels[1]);
    }
}
