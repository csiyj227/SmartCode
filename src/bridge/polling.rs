use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::types::BridgeEvent;

// ---------------------------------------------------------------------------
// PollRequest / PollResponse
// ---------------------------------------------------------------------------

/// A request from a client to poll for pending events.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PollRequest {
    /// The session this poll belongs to.
    pub session_id: String,
    /// How long the server should wait (in milliseconds) before returning an
    /// empty response.
    pub timeout_ms: u64,
    /// If set, the server should only return events after this id.
    #[serde(default)]
    pub last_event_id: Option<String>,
}

/// The server's response to a poll request.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PollResponse {
    /// The events delivered in this poll cycle.
    pub events: Vec<BridgeEvent>,
    /// An opaque identifier the client should pass as `last_event_id` in the
    /// next poll.
    pub next_poll_id: String,
    /// Hints that more events are available immediately.
    pub has_more: bool,
}

// ---------------------------------------------------------------------------
// PollingState
// ---------------------------------------------------------------------------

/// Internal state for the long-polling transport.
pub struct PollingState {
    pending_events: VecDeque<BridgeEvent>,
    poll_interval: Duration,
    max_events_per_poll: usize,
    sessions: HashMap<String, Instant>,
    next_id: u64,
}

impl PollingState {
    /// Create a new `PollingState` with default settings.
    pub fn new() -> Self {
        Self {
            pending_events: VecDeque::new(),
            poll_interval: Duration::from_secs(1),
            max_events_per_poll: 50,
            sessions: HashMap::new(),
            next_id: 1,
        }
    }

    /// Create with custom parameters.
    pub fn with_config(poll_interval: Duration, max_events_per_poll: usize) -> Self {
        Self {
            pending_events: VecDeque::new(),
            poll_interval,
            max_events_per_poll,
            sessions: HashMap::new(),
            next_id: 1,
        }
    }

    /// Add an event to the pending queue.
    pub fn enqueue_event(&mut self, event: BridgeEvent) {
        self.pending_events.push_back(event);
    }

    /// Process a poll request: return up to `max_events_per_poll` pending
    /// events and record the session activity.
    pub fn poll(&mut self, request: &PollRequest) -> PollResponse {
        // Record session activity.
        self.sessions
            .insert(request.session_id.clone(), Instant::now());

        let events = self.drain_events();
        let has_more = !self.pending_events.is_empty();
        let poll_id = self.allocate_poll_id();

        PollResponse {
            events,
            next_poll_id: poll_id,
            has_more,
        }
    }

    /// Drain up to `max_events_per_poll` events for a specific session.
    ///
    /// In this simplified implementation every session sees the same global
    /// queue, but the method signature supports future per-session routing.
    pub fn drain_for_session(&mut self, _session_id: &str) -> Vec<BridgeEvent> {
        self.drain_events()
    }

    /// How many events are pending delivery.
    pub fn pending_count(&self) -> usize {
        self.pending_events.len()
    }

    /// Remove sessions that have not polled within `max_idle`.
    pub fn cleanup_stale(&mut self, max_idle: Duration) -> usize {
        let before = self.sessions.len();
        self.sessions
            .retain(|_, last_seen| last_seen.elapsed() < max_idle);
        before - self.sessions.len()
    }

    /// Return the configured poll interval.
    pub fn poll_interval(&self) -> Duration {
        self.poll_interval
    }

    /// Return the number of tracked polling sessions.
    pub fn session_count(&self) -> usize {
        self.sessions.len()
    }

    // -- internal helpers --

    fn drain_events(&mut self) -> Vec<BridgeEvent> {
        let n = self.max_events_per_poll.min(self.pending_events.len());
        self.pending_events.drain(..n).collect()
    }

    fn allocate_poll_id(&mut self) -> String {
        let id = format!("poll-{}", self.next_id);
        self.next_id += 1;
        id
    }
}

impl Default for PollingState {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// PollingBridge
// ---------------------------------------------------------------------------

/// HTTP long-polling transport alternative.
///
/// Wraps `PollingState` and provides the public interface for the bridge.
pub struct PollingBridge {
    state: PollingState,
}

impl PollingBridge {
    pub fn new() -> Self {
        Self {
            state: PollingState::new(),
        }
    }

    pub fn with_config(poll_interval: Duration, max_events_per_poll: usize) -> Self {
        Self {
            state: PollingState::with_config(poll_interval, max_events_per_poll),
        }
    }

    pub fn enqueue_event(&mut self, event: BridgeEvent) {
        self.state.enqueue_event(event);
    }

    pub fn poll(&mut self, request: &PollRequest) -> PollResponse {
        self.state.poll(request)
    }

    pub fn pending_count(&self) -> usize {
        self.state.pending_count()
    }

    pub fn cleanup_stale(&mut self, max_idle: Duration) -> usize {
        self.state.cleanup_stale(max_idle)
    }
}

impl Default for PollingBridge {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn make_request(session: &str) -> PollRequest {
        PollRequest {
            session_id: session.to_string(),
            timeout_ms: 5000,
            last_event_id: None,
        }
    }

    #[test]
    fn test_enqueue_and_poll() {
        let mut state = PollingState::new();
        state.enqueue_event(BridgeEvent::Pong);
        state.enqueue_event(BridgeEvent::Pong);

        let resp = state.poll(&make_request("s1"));
        assert_eq!(resp.events.len(), 2);
        assert!(!resp.has_more);
    }

    #[test]
    fn test_poll_empty_queue() {
        let mut state = PollingState::new();
        let resp = state.poll(&make_request("s1"));
        assert!(resp.events.is_empty());
        assert!(!resp.has_more);
    }

    #[test]
    fn test_max_events_per_poll() {
        let mut state = PollingState::with_config(Duration::from_secs(1), 2);
        for _ in 0..5 {
            state.enqueue_event(BridgeEvent::Pong);
        }
        let resp = state.poll(&make_request("s1"));
        assert_eq!(resp.events.len(), 2);
        assert!(resp.has_more);
        assert_eq!(state.pending_count(), 3);
    }

    #[test]
    fn test_poll_id_increments() {
        let mut state = PollingState::new();
        let r1 = state.poll(&make_request("s1"));
        let r2 = state.poll(&make_request("s1"));
        assert_ne!(r1.next_poll_id, r2.next_poll_id);
    }

    #[test]
    fn test_drain_for_session() {
        let mut state = PollingState::new();
        state.enqueue_event(BridgeEvent::Pong);
        let events = state.drain_for_session("s1");
        assert_eq!(events.len(), 1);
        assert_eq!(state.pending_count(), 0);
    }

    #[test]
    fn test_cleanup_stale_sessions() {
        let mut state = PollingState::new();
        // Insert a session with a timestamp in the past.
        state
            .sessions
            .insert("old".to_string(), Instant::now() - Duration::from_secs(120));
        state
            .sessions
            .insert("new".to_string(), Instant::now());
        let removed = state.cleanup_stale(Duration::from_secs(60));
        assert_eq!(removed, 1);
        assert_eq!(state.session_count(), 1);
    }

    #[test]
    fn test_polling_bridge_wrapper() {
        let mut bridge = PollingBridge::new();
        bridge.enqueue_event(BridgeEvent::Pong);
        assert_eq!(bridge.pending_count(), 1);
        let resp = bridge.poll(&make_request("s1"));
        assert_eq!(resp.events.len(), 1);
        assert_eq!(bridge.pending_count(), 0);
    }
}
