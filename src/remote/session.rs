use std::collections::HashMap;
use std::time::Instant;

use uuid::Uuid;

/// Represents a remote session connected to a SmartCode server.
#[derive(Debug)]
pub struct RemoteSession {
    /// Unique session identifier.
    pub id: String,
    /// URL of the server this session is connected to.
    pub server_url: String,
    /// When this session was created.
    pub created_at: Instant,
    /// Number of messages sent in this session.
    pub messages_sent: usize,
    /// Number of messages received in this session.
    pub messages_received: usize,
    /// The model being used, if known.
    pub model: Option<String>,
}

/// Manages multiple remote sessions.
pub struct RemoteSessionManager {
    sessions: HashMap<String, RemoteSession>,
    max_sessions: usize,
}

impl RemoteSessionManager {
    /// Creates a new session manager with the given maximum session limit.
    pub fn new(max_sessions: usize) -> Self {
        Self {
            sessions: HashMap::new(),
            max_sessions,
        }
    }

    /// Creates a new session for the given server URL and returns its ID.
    ///
    /// Returns an empty string if the maximum number of sessions has been reached.
    pub fn create_session(&mut self, server_url: &str) -> String {
        if self.sessions.len() >= self.max_sessions {
            return String::new();
        }

        let id = Uuid::new_v4().to_string();
        let session = RemoteSession {
            id: id.clone(),
            server_url: server_url.to_string(),
            created_at: Instant::now(),
            messages_sent: 0,
            messages_received: 0,
            model: None,
        };
        self.sessions.insert(id.clone(), session);
        id
    }

    /// Returns a reference to the session with the given ID, if it exists.
    pub fn get_session(&self, id: &str) -> Option<&RemoteSession> {
        self.sessions.get(id)
    }

    /// Removes the session with the given ID. Returns `true` if it existed.
    pub fn remove_session(&mut self, id: &str) -> bool {
        self.sessions.remove(id).is_some()
    }

    /// Returns references to all active sessions.
    pub fn list_sessions(&self) -> Vec<&RemoteSession> {
        self.sessions.values().collect()
    }

    /// Returns the number of active sessions.
    pub fn session_count(&self) -> usize {
        self.sessions.len()
    }

    /// Records that a message was sent in the given session.
    pub fn record_sent(&mut self, id: &str) {
        if let Some(session) = self.sessions.get_mut(id) {
            session.messages_sent += 1;
        }
    }

    /// Records that a message was received in the given session.
    pub fn record_received(&mut self, id: &str) {
        if let Some(session) = self.sessions.get_mut(id) {
            session.messages_received += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_create_session() {
        let mut mgr = RemoteSessionManager::new(5);
        let id = mgr.create_session("ws://localhost:3080");
        assert!(!id.is_empty());
        assert_eq!(mgr.session_count(), 1);
    }

    #[test]
    fn test_get_session() {
        let mut mgr = RemoteSessionManager::new(5);
        let id = mgr.create_session("ws://localhost:3080");
        let session = mgr.get_session(&id).unwrap();
        assert_eq!(session.server_url, "ws://localhost:3080");
        assert_eq!(session.messages_sent, 0);
        assert_eq!(session.messages_received, 0);
        assert!(session.model.is_none());
    }

    #[test]
    fn test_remove_session() {
        let mut mgr = RemoteSessionManager::new(5);
        let id = mgr.create_session("ws://localhost:3080");
        assert!(mgr.remove_session(&id));
        assert_eq!(mgr.session_count(), 0);
        assert!(!mgr.remove_session(&id));
    }

    #[test]
    fn test_list_sessions() {
        let mut mgr = RemoteSessionManager::new(5);
        mgr.create_session("ws://server-a");
        mgr.create_session("ws://server-b");
        let sessions = mgr.list_sessions();
        assert_eq!(sessions.len(), 2);
    }

    #[test]
    fn test_max_sessions_limit() {
        let mut mgr = RemoteSessionManager::new(2);
        let id1 = mgr.create_session("ws://a");
        let id2 = mgr.create_session("ws://b");
        let id3 = mgr.create_session("ws://c");
        assert!(!id1.is_empty());
        assert!(!id2.is_empty());
        assert!(id3.is_empty()); // Should fail - at capacity
        assert_eq!(mgr.session_count(), 2);
    }

    #[test]
    fn test_record_sent_and_received() {
        let mut mgr = RemoteSessionManager::new(5);
        let id = mgr.create_session("ws://localhost:3080");
        mgr.record_sent(&id);
        mgr.record_sent(&id);
        mgr.record_received(&id);

        let session = mgr.get_session(&id).unwrap();
        assert_eq!(session.messages_sent, 2);
        assert_eq!(session.messages_received, 1);
    }

    #[test]
    fn test_record_on_nonexistent_session() {
        let mut mgr = RemoteSessionManager::new(5);
        // Should not panic
        mgr.record_sent("nonexistent");
        mgr.record_received("nonexistent");
    }
}
