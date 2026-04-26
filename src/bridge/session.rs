use std::collections::HashMap;
use std::fmt;
use std::time::{Duration, Instant};

// ---------------------------------------------------------------------------
// SessionState
// ---------------------------------------------------------------------------

/// Lifecycle state of a bridge session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionState {
    Connecting,
    Active,
    Idle,
    Suspended,
    Closing,
    Closed,
}

impl fmt::Display for SessionState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SessionState::Connecting => write!(f, "connecting"),
            SessionState::Active => write!(f, "active"),
            SessionState::Idle => write!(f, "idle"),
            SessionState::Suspended => write!(f, "suspended"),
            SessionState::Closing => write!(f, "closing"),
            SessionState::Closed => write!(f, "closed"),
        }
    }
}

// ---------------------------------------------------------------------------
// BridgeSession
// ---------------------------------------------------------------------------

/// Represents a single bridge session with a connected client.
#[derive(Debug, Clone)]
pub struct BridgeSession {
    pub id: String,
    pub transport_type: String,
    pub connected_at: Instant,
    pub last_message: Instant,
    pub state: SessionState,
    pub message_count: u64,
    pub metadata: HashMap<String, String>,
}

impl BridgeSession {
    /// Create a new session in the `Connecting` state.
    pub fn new(id: impl Into<String>, transport_type: impl Into<String>) -> Self {
        let now = Instant::now();
        Self {
            id: id.into(),
            transport_type: transport_type.into(),
            connected_at: now,
            last_message: now,
            state: SessionState::Connecting,
            message_count: 0,
            metadata: HashMap::new(),
        }
    }

    /// Whether the session is in a terminal state.
    pub fn is_closed(&self) -> bool {
        matches!(self.state, SessionState::Closed)
    }

    /// How long the session has been idle (since last message).
    pub fn idle_duration(&self) -> Duration {
        self.last_message.elapsed()
    }
}

// ---------------------------------------------------------------------------
// BridgeSessionManager
// ---------------------------------------------------------------------------

/// Manages the set of active bridge sessions.
pub struct BridgeSessionManager {
    sessions: HashMap<String, BridgeSession>,
    max_sessions: usize,
    idle_timeout: Duration,
}

impl BridgeSessionManager {
    /// Create a new manager with the given limits.
    pub fn new(max_sessions: usize, idle_timeout: Duration) -> Self {
        Self {
            sessions: HashMap::new(),
            max_sessions,
            idle_timeout,
        }
    }

    /// Create and register a new session.  Returns an error if the maximum
    /// number of sessions has been reached.
    pub fn create_session(
        &mut self,
        id: impl Into<String>,
        transport_type: impl Into<String>,
    ) -> anyhow::Result<&BridgeSession> {
        if self.sessions.len() >= self.max_sessions {
            anyhow::bail!(
                "maximum number of sessions ({}) reached",
                self.max_sessions
            );
        }
        let id = id.into();
        let mut session = BridgeSession::new(id.clone(), transport_type);
        session.state = SessionState::Active;
        self.sessions.insert(id.clone(), session);
        Ok(self.sessions.get(&id).unwrap())
    }

    /// Look up a session by id.
    pub fn get_session(&self, id: &str) -> Option<&BridgeSession> {
        self.sessions.get(id)
    }

    /// Record activity on a session (bumps `last_message` and
    /// `message_count`).
    pub fn update_activity(&mut self, id: &str) -> bool {
        if let Some(session) = self.sessions.get_mut(id) {
            session.last_message = Instant::now();
            session.message_count += 1;
            if session.state == SessionState::Idle {
                session.state = SessionState::Active;
            }
            true
        } else {
            false
        }
    }

    /// Suspend a session — the client is still connected but inactive.
    pub fn suspend_session(&mut self, id: &str) -> bool {
        if let Some(session) = self.sessions.get_mut(id) {
            if matches!(session.state, SessionState::Active | SessionState::Idle) {
                session.state = SessionState::Suspended;
                return true;
            }
        }
        false
    }

    /// Resume a previously suspended session.
    pub fn resume_session(&mut self, id: &str) -> bool {
        if let Some(session) = self.sessions.get_mut(id) {
            if session.state == SessionState::Suspended {
                session.state = SessionState::Active;
                session.last_message = Instant::now();
                return true;
            }
        }
        false
    }

    /// Close and remove a session.
    pub fn close_session(&mut self, id: &str) -> bool {
        if let Some(session) = self.sessions.get_mut(id) {
            session.state = SessionState::Closed;
            // Remove from the map so it no longer shows up in listings.
            self.sessions.remove(id);
            true
        } else {
            false
        }
    }

    /// Return all sessions that are in the `Active` state.
    pub fn list_active(&self) -> Vec<&BridgeSession> {
        self.sessions
            .values()
            .filter(|s| s.state == SessionState::Active)
            .collect()
    }

    /// Move sessions that have been idle longer than `idle_timeout` to the
    /// `Idle` state, and return how many were affected.
    pub fn cleanup_idle(&mut self) -> usize {
        let timeout = self.idle_timeout;
        let mut count = 0;
        for session in self.sessions.values_mut() {
            if session.state == SessionState::Active && session.idle_duration() > timeout {
                session.state = SessionState::Idle;
                count += 1;
            }
        }
        count
    }

    /// Total number of tracked sessions (including idle/suspended).
    pub fn session_count(&self) -> usize {
        self.sessions.len()
    }

    /// Produce a human-readable listing of all sessions.
    pub fn format_session_list(&self) -> String {
        if self.sessions.is_empty() {
            return "No sessions.".to_string();
        }
        let mut lines: Vec<String> = Vec::new();
        for session in self.sessions.values() {
            lines.push(format!(
                "[{}] {} via {} ({} msgs)",
                session.state, session.id, session.transport_type, session.message_count,
            ));
        }
        lines.sort();
        lines.join("\n")
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn manager() -> BridgeSessionManager {
        BridgeSessionManager::new(4, Duration::from_secs(60))
    }

    #[test]
    fn test_create_session() {
        let mut mgr = manager();
        let session = mgr.create_session("s1", "stdio").unwrap();
        assert_eq!(session.id, "s1");
        assert_eq!(session.state, SessionState::Active);
        assert_eq!(mgr.session_count(), 1);
    }

    #[test]
    fn test_create_session_limit() {
        let mut mgr = BridgeSessionManager::new(2, Duration::from_secs(60));
        mgr.create_session("s1", "stdio").unwrap();
        mgr.create_session("s2", "stdio").unwrap();
        let result = mgr.create_session("s3", "stdio");
        assert!(result.is_err());
    }

    #[test]
    fn test_get_session() {
        let mut mgr = manager();
        mgr.create_session("s1", "ws").unwrap();
        assert!(mgr.get_session("s1").is_some());
        assert!(mgr.get_session("missing").is_none());
    }

    #[test]
    fn test_update_activity() {
        let mut mgr = manager();
        mgr.create_session("s1", "stdio").unwrap();
        assert!(mgr.update_activity("s1"));
        assert_eq!(mgr.get_session("s1").unwrap().message_count, 1);
        assert!(!mgr.update_activity("no-such-session"));
    }

    #[test]
    fn test_suspend_and_resume() {
        let mut mgr = manager();
        mgr.create_session("s1", "stdio").unwrap();
        assert!(mgr.suspend_session("s1"));
        assert_eq!(
            mgr.get_session("s1").unwrap().state,
            SessionState::Suspended
        );
        // Cannot suspend an already-suspended session.
        assert!(!mgr.suspend_session("s1"));
        assert!(mgr.resume_session("s1"));
        assert_eq!(mgr.get_session("s1").unwrap().state, SessionState::Active);
    }

    #[test]
    fn test_close_session() {
        let mut mgr = manager();
        mgr.create_session("s1", "stdio").unwrap();
        assert!(mgr.close_session("s1"));
        assert_eq!(mgr.session_count(), 0);
        assert!(!mgr.close_session("s1")); // already removed
    }

    #[test]
    fn test_list_active() {
        let mut mgr = manager();
        mgr.create_session("s1", "stdio").unwrap();
        mgr.create_session("s2", "ws").unwrap();
        mgr.suspend_session("s2");
        let active = mgr.list_active();
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].id, "s1");
    }

    #[test]
    fn test_format_session_list_empty() {
        let mgr = manager();
        assert_eq!(mgr.format_session_list(), "No sessions.");
    }

    #[test]
    fn test_session_state_display() {
        assert_eq!(SessionState::Active.to_string(), "active");
        assert_eq!(SessionState::Closed.to_string(), "closed");
        assert_eq!(SessionState::Connecting.to_string(), "connecting");
    }

    #[test]
    fn test_session_is_closed() {
        let mut session = BridgeSession::new("x", "stdio");
        assert!(!session.is_closed());
        session.state = SessionState::Closed;
        assert!(session.is_closed());
    }
}
