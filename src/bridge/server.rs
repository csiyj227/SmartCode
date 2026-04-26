use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::auth::BridgeAuth;
use super::types::BridgeEvent;

/// Metadata about a single connection to the bridge server.
#[derive(Debug, Clone)]
pub struct ConnectionInfo {
    pub id: String,
    pub connected_at: Instant,
    pub last_active: Instant,
    pub origin: Option<String>,
    /// Whether this connection has been authenticated
    pub authenticated: bool,
    /// Permissions associated with this connection
    pub permissions: Vec<String>,
}

impl ConnectionInfo {
    /// Create a new `ConnectionInfo` with the given id and optional origin.
    pub fn new(id: impl Into<String>, origin: Option<String>) -> Self {
        let now = Instant::now();
        Self {
            id: id.into(),
            connected_at: now,
            last_active: now,
            origin,
            authenticated: false,
            permissions: Vec::new(),
        }
    }

    /// Create an authenticated connection with permissions
    pub fn authenticated(
        id: impl Into<String>,
        origin: Option<String>,
        permissions: Vec<String>,
    ) -> Self {
        let now = Instant::now();
        Self {
            id: id.into(),
            connected_at: now,
            last_active: now,
            origin,
            authenticated: true,
            permissions,
        }
    }

    /// Update the last-active timestamp to now.
    pub fn touch(&mut self) {
        self.last_active = Instant::now();
    }

    /// Check whether this connection has a specific permission
    pub fn has_permission(&self, perm: &str) -> bool {
        self.permissions.iter().any(|p| p == perm || p == "*")
    }

    /// How long this connection has been alive
    pub fn uptime(&self) -> Duration {
        self.connected_at.elapsed()
    }

    /// How long since last activity
    pub fn idle_time(&self) -> Duration {
        self.last_active.elapsed()
    }
}

/// Heartbeat configuration for the bridge server
#[derive(Debug, Clone)]
pub struct HeartbeatConfig {
    /// Interval at which pings are sent to clients
    pub ping_interval: Duration,
    /// How long to wait for a pong response before considering connection dead
    pub pong_timeout: Duration,
}

impl Default for HeartbeatConfig {
    fn default() -> Self {
        Self {
            ping_interval: Duration::from_secs(30),
            pong_timeout: Duration::from_secs(10),
        }
    }
}

/// Per-connection message buffer for when clients cannot consume fast enough
#[derive(Debug, Clone)]
pub struct MessageBuffer {
    /// Buffered events waiting to be sent
    messages: Vec<BridgeEvent>,
    /// Maximum number of messages to buffer before dropping oldest
    capacity: usize,
}

impl MessageBuffer {
    pub fn new(capacity: usize) -> Self {
        Self {
            messages: Vec::new(),
            capacity,
        }
    }

    /// Push a message into the buffer. Returns the number of messages dropped
    /// if the buffer was at capacity.
    pub fn push(&mut self, event: BridgeEvent) -> usize {
        let mut dropped = 0;
        while self.messages.len() >= self.capacity {
            self.messages.remove(0);
            dropped += 1;
        }
        self.messages.push(event);
        dropped
    }

    /// Drain all buffered messages
    pub fn drain(&mut self) -> Vec<BridgeEvent> {
        std::mem::take(&mut self.messages)
    }

    /// Current number of buffered messages
    pub fn len(&self) -> usize {
        self.messages.len()
    }

    /// Whether the buffer is empty
    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }

    /// Remaining capacity
    pub fn remaining_capacity(&self) -> usize {
        self.capacity.saturating_sub(self.messages.len())
    }
}

/// Shutdown state for graceful termination
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShutdownState {
    /// Server is running normally
    Running,
    /// Shutdown initiated: stop accepting new connections, drain existing
    Draining,
    /// All connections closed, server stopped
    Stopped,
}

/// The bridge server manages connections and authentication.
///
/// Supports multi-client connections, message routing, heartbeat,
/// per-connection message buffering, and graceful shutdown.
#[derive(Debug)]
pub struct BridgeServer {
    addr: String,
    auth: BridgeAuth,
    connections: Arc<Mutex<Vec<ConnectionInfo>>>,
    buffers: Arc<Mutex<HashMap<String, MessageBuffer>>>,
    heartbeat: HeartbeatConfig,
    shutdown_state: ShutdownState,
    max_connections: usize,
    buffer_capacity: usize,
}

impl BridgeServer {
    /// Create a new `BridgeServer` bound to the given address.
    pub fn new(addr: &str, auth: BridgeAuth) -> Self {
        Self {
            addr: addr.to_string(),
            auth,
            connections: Arc::new(Mutex::new(Vec::new())),
            buffers: Arc::new(Mutex::new(HashMap::new())),
            heartbeat: HeartbeatConfig::default(),
            shutdown_state: ShutdownState::Stopped,
            max_connections: 64,
            buffer_capacity: 256,
        }
    }

    /// Create a server with custom heartbeat and connection settings
    pub fn with_config(
        addr: &str,
        auth: BridgeAuth,
        heartbeat: HeartbeatConfig,
        max_connections: usize,
        buffer_capacity: usize,
    ) -> Self {
        Self {
            addr: addr.to_string(),
            auth,
            connections: Arc::new(Mutex::new(Vec::new())),
            buffers: Arc::new(Mutex::new(HashMap::new())),
            heartbeat,
            shutdown_state: ShutdownState::Stopped,
            max_connections,
            buffer_capacity,
        }
    }

    /// Return the number of active connections.
    pub fn connection_count(&self) -> usize {
        self.connections.lock().expect("lock poisoned").len()
    }

    /// Whether the server can accept a new connection (not at max, not draining)
    pub fn can_accept_connection(&self) -> bool {
        self.shutdown_state == ShutdownState::Running
            && self.connection_count() < self.max_connections
    }

    /// Register a new connection. Returns an error string if the server
    /// cannot accept connections.
    pub fn add_connection(&self, info: ConnectionInfo) -> Result<(), String> {
        if self.shutdown_state != ShutdownState::Running {
            return Err("server is not accepting connections".to_string());
        }
        let mut conns = self.connections.lock().expect("lock poisoned");
        if conns.len() >= self.max_connections {
            return Err(format!("max connections reached ({})", self.max_connections));
        }
        let id = info.id.clone();
        conns.push(info);
        // Create a message buffer for this connection
        self.buffers
            .lock()
            .expect("lock poisoned")
            .insert(id, MessageBuffer::new(self.buffer_capacity));
        Ok(())
    }

    /// Remove a connection by its id.  Returns `true` if a matching connection
    /// was found and removed.
    pub fn remove_connection(&self, id: &str) -> bool {
        let mut conns = self.connections.lock().expect("lock poisoned");
        let before = conns.len();
        conns.retain(|c| c.id != id);
        let removed = conns.len() < before;
        if removed {
            self.buffers.lock().expect("lock poisoned").remove(id);
        }
        removed
    }

    /// Whether the server considers itself running.
    pub fn is_running(&self) -> bool {
        self.shutdown_state == ShutdownState::Running
    }

    /// Mark the server as running / stopped.  In a real implementation this
    /// would be driven by the networking layer.
    pub fn set_running(&mut self, running: bool) {
        if running {
            self.shutdown_state = ShutdownState::Running;
        } else {
            self.shutdown_state = ShutdownState::Stopped;
        }
    }

    /// Initiate graceful shutdown: stop accepting new connections.
    pub fn initiate_shutdown(&mut self) {
        if self.shutdown_state == ShutdownState::Running {
            self.shutdown_state = ShutdownState::Draining;
            tracing::info!("Bridge server entering drain mode, {} connections active", self.connection_count());
        }
    }

    /// Complete shutdown: clear all connections and buffers.
    pub fn complete_shutdown(&mut self) {
        self.connections.lock().expect("lock poisoned").clear();
        self.buffers.lock().expect("lock poisoned").clear();
        self.shutdown_state = ShutdownState::Stopped;
        tracing::info!("Bridge server shutdown complete");
    }

    /// Get the current shutdown state
    pub fn shutdown_state(&self) -> ShutdownState {
        self.shutdown_state
    }

    /// Return the address this server is (or will be) bound to.
    pub fn addr(&self) -> &str {
        &self.addr
    }

    /// Borrow the auth manager.
    pub fn auth(&self) -> &BridgeAuth {
        &self.auth
    }

    /// Mutably borrow the auth manager (e.g. to generate tokens).
    pub fn auth_mut(&mut self) -> &mut BridgeAuth {
        &mut self.auth
    }

    /// Return a snapshot of all current connections.
    pub fn connections(&self) -> Vec<ConnectionInfo> {
        self.connections.lock().expect("lock poisoned").clone()
    }

    /// Find a connection by id.
    pub fn find_connection(&self, id: &str) -> Option<ConnectionInfo> {
        self.connections
            .lock()
            .expect("lock poisoned")
            .iter()
            .find(|c| c.id == id)
            .cloned()
    }

    /// Update the last-active timestamp for a connection
    pub fn touch_connection(&self, id: &str) -> bool {
        let mut conns = self.connections.lock().expect("lock poisoned");
        if let Some(conn) = conns.iter_mut().find(|c| c.id == id) {
            conn.touch();
            true
        } else {
            false
        }
    }

    /// Remove connections that have been idle longer than `max_idle`.
    pub fn prune_idle(&self, max_idle: Duration) -> usize {
        let mut conns = self.connections.lock().expect("lock poisoned");
        let before = conns.len();
        let ids_to_remove: Vec<String> = conns
            .iter()
            .filter(|c| c.last_active.elapsed() >= max_idle)
            .map(|c| c.id.clone())
            .collect();
        conns.retain(|c| c.last_active.elapsed() < max_idle);
        let pruned = before - conns.len();
        // Clean up buffers for pruned connections
        if pruned > 0 {
            let mut bufs = self.buffers.lock().expect("lock poisoned");
            for id in &ids_to_remove {
                bufs.remove(id);
            }
        }
        pruned
    }

    /// Buffer a message for a specific connection
    pub fn buffer_message(&self, connection_id: &str, event: BridgeEvent) -> Result<usize, String> {
        let mut bufs = self.buffers.lock().expect("lock poisoned");
        match bufs.get_mut(connection_id) {
            Some(buf) => Ok(buf.push(event)),
            None => Err(format!("no buffer for connection '{}'", connection_id)),
        }
    }

    /// Drain all buffered messages for a specific connection
    pub fn drain_buffer(&self, connection_id: &str) -> Vec<BridgeEvent> {
        let mut bufs = self.buffers.lock().expect("lock poisoned");
        match bufs.get_mut(connection_id) {
            Some(buf) => buf.drain(),
            None => Vec::new(),
        }
    }

    /// Broadcast an event to all connections by buffering it in each connection's buffer
    pub fn broadcast(&self, event: &BridgeEvent) -> usize {
        let conns = self.connections.lock().expect("lock poisoned");
        let ids: Vec<String> = conns.iter().map(|c| c.id.clone()).collect();
        drop(conns);

        let mut count = 0;
        let mut bufs = self.buffers.lock().expect("lock poisoned");
        for id in &ids {
            if let Some(buf) = bufs.get_mut(id) {
                buf.push(event.clone());
                count += 1;
            }
        }
        count
    }

    /// Get the count of buffered messages for a connection
    pub fn buffer_count(&self, connection_id: &str) -> usize {
        self.buffers
            .lock()
            .expect("lock poisoned")
            .get(connection_id)
            .map(|b| b.len())
            .unwrap_or(0)
    }

    /// Return heartbeat configuration
    pub fn heartbeat_config(&self) -> &HeartbeatConfig {
        &self.heartbeat
    }

    /// List connection IDs that haven't responded within the pong timeout.
    /// These are candidates for forced disconnection.
    pub fn stale_connections(&self) -> Vec<String> {
        let conns = self.connections.lock().expect("lock poisoned");
        conns
            .iter()
            .filter(|c| c.last_active.elapsed() > self.heartbeat.ping_interval + self.heartbeat.pong_timeout)
            .map(|c| c.id.clone())
            .collect()
    }

    /// Return the maximum number of connections allowed
    pub fn max_connections(&self) -> usize {
        self.max_connections
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_server() -> BridgeServer {
        let auth = BridgeAuth::new("test-secret");
        let mut server = BridgeServer::new("127.0.0.1:9100", auth);
        server.set_running(true);
        server
    }

    #[test]
    fn test_new_server() {
        let auth = BridgeAuth::new("test-secret");
        let server = BridgeServer::new("127.0.0.1:9100", auth);
        assert_eq!(server.addr(), "127.0.0.1:9100");
        assert!(!server.is_running());
        assert_eq!(server.connection_count(), 0);
    }

    #[test]
    fn test_add_and_count_connections() {
        let server = make_server();
        server.add_connection(ConnectionInfo::new("c1", None)).unwrap();
        server.add_connection(ConnectionInfo::new("c2", Some("vscode".into()))).unwrap();
        assert_eq!(server.connection_count(), 2);
    }

    #[test]
    fn test_remove_connection() {
        let server = make_server();
        server.add_connection(ConnectionInfo::new("c1", None)).unwrap();
        assert!(server.remove_connection("c1"));
        assert_eq!(server.connection_count(), 0);
        assert!(!server.remove_connection("c1")); // already removed
    }

    #[test]
    fn test_find_connection() {
        let server = make_server();
        server.add_connection(ConnectionInfo::new("c1", Some("ide".into()))).unwrap();
        let found = server.find_connection("c1");
        assert!(found.is_some());
        assert_eq!(found.unwrap().origin.as_deref(), Some("ide"));
        assert!(server.find_connection("c99").is_none());
    }

    #[test]
    fn test_set_running() {
        let mut server = make_server();
        assert!(server.is_running());
        server.set_running(false);
        assert!(!server.is_running());
    }

    #[test]
    fn test_connections_snapshot() {
        let server = make_server();
        server.add_connection(ConnectionInfo::new("a", None)).unwrap();
        server.add_connection(ConnectionInfo::new("b", None)).unwrap();
        let snap = server.connections();
        assert_eq!(snap.len(), 2);
    }

    #[test]
    fn test_connection_touch() {
        let mut info = ConnectionInfo::new("x", None);
        let before = info.last_active;
        // Instant resolution may be too fast on some platforms — just ensure
        // touch does not panic and the field is updated or equal.
        info.touch();
        assert!(info.last_active >= before);
    }

    // ── New tests ──

    #[test]
    fn test_authenticated_connection() {
        let conn = ConnectionInfo::authenticated(
            "c1",
            Some("vscode".into()),
            vec!["read".into(), "write".into()],
        );
        assert!(conn.authenticated);
        assert!(conn.has_permission("read"));
        assert!(conn.has_permission("write"));
        assert!(!conn.has_permission("admin"));
    }

    #[test]
    fn test_wildcard_permission() {
        let conn = ConnectionInfo::authenticated("c1", None, vec!["*".into()]);
        assert!(conn.has_permission("anything"));
        assert!(conn.has_permission("admin"));
    }

    #[test]
    fn test_message_buffer_push_and_drain() {
        let mut buf = MessageBuffer::new(3);
        assert!(buf.is_empty());
        assert_eq!(buf.remaining_capacity(), 3);

        buf.push(BridgeEvent::Pong);
        buf.push(BridgeEvent::Pong);
        assert_eq!(buf.len(), 2);
        assert_eq!(buf.remaining_capacity(), 1);

        let drained = buf.drain();
        assert_eq!(drained.len(), 2);
        assert!(buf.is_empty());
    }

    #[test]
    fn test_message_buffer_overflow_drops_oldest() {
        let mut buf = MessageBuffer::new(2);
        buf.push(BridgeEvent::Pong);
        buf.push(BridgeEvent::Pong);
        let dropped = buf.push(BridgeEvent::Pong);
        assert_eq!(dropped, 1);
        assert_eq!(buf.len(), 2);
    }

    #[test]
    fn test_graceful_shutdown() {
        let mut server = make_server();
        server.add_connection(ConnectionInfo::new("c1", None)).unwrap();

        assert_eq!(server.shutdown_state(), ShutdownState::Running);

        server.initiate_shutdown();
        assert_eq!(server.shutdown_state(), ShutdownState::Draining);
        assert!(!server.is_running());

        // Cannot add connections during drain
        let result = server.add_connection(ConnectionInfo::new("c2", None));
        assert!(result.is_err());

        server.complete_shutdown();
        assert_eq!(server.shutdown_state(), ShutdownState::Stopped);
        assert_eq!(server.connection_count(), 0);
    }

    #[test]
    fn test_max_connections_enforced() {
        let auth = BridgeAuth::new("s");
        let mut server = BridgeServer::with_config(
            "127.0.0.1:9100",
            auth,
            HeartbeatConfig::default(),
            2,
            16,
        );
        server.set_running(true);

        server.add_connection(ConnectionInfo::new("c1", None)).unwrap();
        server.add_connection(ConnectionInfo::new("c2", None)).unwrap();
        let result = server.add_connection(ConnectionInfo::new("c3", None));
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("max connections"));
    }

    #[test]
    fn test_broadcast() {
        let server = make_server();
        server.add_connection(ConnectionInfo::new("c1", None)).unwrap();
        server.add_connection(ConnectionInfo::new("c2", None)).unwrap();

        let count = server.broadcast(&BridgeEvent::Pong);
        assert_eq!(count, 2);

        assert_eq!(server.buffer_count("c1"), 1);
        assert_eq!(server.buffer_count("c2"), 1);
    }

    #[test]
    fn test_drain_buffer() {
        let server = make_server();
        server.add_connection(ConnectionInfo::new("c1", None)).unwrap();

        server.buffer_message("c1", BridgeEvent::Pong).unwrap();
        server.buffer_message("c1", BridgeEvent::Pong).unwrap();

        let msgs = server.drain_buffer("c1");
        assert_eq!(msgs.len(), 2);
        assert_eq!(server.buffer_count("c1"), 0);
    }

    #[test]
    fn test_buffer_message_unknown_connection() {
        let server = make_server();
        let result = server.buffer_message("nonexistent", BridgeEvent::Pong);
        assert!(result.is_err());
    }

    #[test]
    fn test_touch_connection() {
        let server = make_server();
        server.add_connection(ConnectionInfo::new("c1", None)).unwrap();
        assert!(server.touch_connection("c1"));
        assert!(!server.touch_connection("nonexistent"));
    }

    #[test]
    fn test_remove_connection_cleans_buffer() {
        let server = make_server();
        server.add_connection(ConnectionInfo::new("c1", None)).unwrap();
        server.buffer_message("c1", BridgeEvent::Pong).unwrap();
        server.remove_connection("c1");
        // Buffer should be gone
        assert_eq!(server.buffer_count("c1"), 0);
    }

    #[test]
    fn test_stale_connections_empty_initially() {
        let server = make_server();
        server.add_connection(ConnectionInfo::new("c1", None)).unwrap();
        // Freshly connected — should not be stale
        let stale = server.stale_connections();
        assert!(stale.is_empty());
    }

    #[test]
    fn test_heartbeat_config_default() {
        let hb = HeartbeatConfig::default();
        assert_eq!(hb.ping_interval, Duration::from_secs(30));
        assert_eq!(hb.pong_timeout, Duration::from_secs(10));
    }

    #[test]
    fn test_can_accept_connection() {
        let mut server = make_server();
        assert!(server.can_accept_connection());

        server.initiate_shutdown();
        assert!(!server.can_accept_connection());
    }

    #[test]
    fn test_connection_idle_time() {
        let conn = ConnectionInfo::new("x", None);
        // Idle time should be very small (just created)
        assert!(conn.idle_time() < Duration::from_secs(1));
    }
}
