/// Configuration for a remote client connection.
#[derive(Debug, Clone)]
pub struct RemoteClientConfig {
    /// URL of the remote SmartCode server.
    pub server_url: String,
    /// Authentication token for the server.
    pub auth_token: String,
    /// Number of reconnection attempts before giving up.
    pub reconnect_attempts: u32,
    /// Interval in seconds between heartbeat messages.
    pub heartbeat_interval_secs: u64,
}

impl RemoteClientConfig {
    /// Creates a new config with the given URL and token, using defaults for other fields.
    pub fn new(server_url: &str, auth_token: &str) -> Self {
        Self {
            server_url: server_url.to_string(),
            auth_token: auth_token.to_string(),
            reconnect_attempts: 3,
            heartbeat_interval_secs: 30,
        }
    }
}

/// The connection state of a remote client.
#[derive(Debug, Clone, PartialEq)]
pub enum RemoteClientState {
    /// Not connected to any server.
    Disconnected,
    /// Currently attempting to connect.
    Connecting,
    /// Connected with the given session ID.
    Connected(String),
    /// Attempting to reconnect; contains the current attempt number.
    Reconnecting(u32),
    /// Connection failed with the given error message.
    Failed(String),
}

/// Type of message that can be queued while disconnected.
#[derive(Debug, Clone, PartialEq)]
pub enum QueuedMessageKind {
    /// A command to be forwarded to the server.
    Command,
    /// A heartbeat/ping message.
    Heartbeat,
    /// An authentication handshake message.
    Auth,
    /// A result stream chunk.
    ResultChunk,
}

/// A message queued during disconnection, to be sent when reconnected.
#[derive(Debug, Clone)]
pub struct QueuedMessage {
    pub kind: QueuedMessageKind,
    pub payload: String,
    pub created_at: std::time::Instant,
    /// Number of times this message has been retried.
    pub retry_count: u32,
}

impl QueuedMessage {
    pub fn new(kind: QueuedMessageKind, payload: impl Into<String>) -> Self {
        Self {
            kind,
            payload: payload.into(),
            created_at: std::time::Instant::now(),
            retry_count: 0,
        }
    }

    /// Returns the age of this message in seconds.
    pub fn age_secs(&self) -> u64 {
        self.created_at.elapsed().as_secs()
    }
}

/// Tracks heartbeat state for connection health monitoring.
#[derive(Debug)]
pub struct HeartbeatMonitor {
    /// Interval between heartbeats in seconds.
    interval_secs: u64,
    /// Timestamp of the last heartbeat sent.
    last_sent: Option<std::time::Instant>,
    /// Timestamp of the last heartbeat response received.
    last_received: Option<std::time::Instant>,
    /// Number of consecutive missed heartbeats.
    missed_count: u32,
    /// Maximum missed heartbeats before declaring connection dead.
    max_missed: u32,
}

impl HeartbeatMonitor {
    pub fn new(interval_secs: u64, max_missed: u32) -> Self {
        Self {
            interval_secs,
            last_sent: None,
            last_received: None,
            missed_count: 0,
            max_missed: max_missed.max(1),
        }
    }

    /// Record that a heartbeat was sent.
    pub fn record_sent(&mut self) {
        self.last_sent = Some(std::time::Instant::now());
    }

    /// Record that a heartbeat response was received.
    pub fn record_received(&mut self) {
        self.last_received = Some(std::time::Instant::now());
        self.missed_count = 0;
    }

    /// Record a missed heartbeat (no response within the expected interval).
    pub fn record_missed(&mut self) {
        self.missed_count += 1;
    }

    /// Returns true if a heartbeat should be sent now (enough time has elapsed).
    pub fn should_send(&self) -> bool {
        match self.last_sent {
            None => true,
            Some(last) => last.elapsed().as_secs() >= self.interval_secs,
        }
    }

    /// Returns true if the connection is considered dead (too many missed heartbeats).
    pub fn is_connection_dead(&self) -> bool {
        self.missed_count >= self.max_missed
    }

    /// Returns the number of consecutive missed heartbeats.
    pub fn missed_count(&self) -> u32 {
        self.missed_count
    }

    /// Returns the interval in seconds.
    pub fn interval_secs(&self) -> u64 {
        self.interval_secs
    }

    /// Reset the monitor state (e.g., on reconnection).
    pub fn reset(&mut self) {
        self.last_sent = None;
        self.last_received = None;
        self.missed_count = 0;
    }
}

/// Result of an authentication handshake attempt.
#[derive(Debug, Clone, PartialEq)]
pub enum AuthResult {
    /// Authentication succeeded with the given session ID.
    Success(String),
    /// Authentication failed with the given reason.
    Failed(String),
    /// Authentication is pending (waiting for server response).
    Pending,
}

/// Builds an authentication handshake payload.
pub fn build_auth_handshake(token: &str, client_version: &str) -> String {
    format!(
        r#"{{"type":"auth","token":"{}","client_version":"{}"}}"#,
        token, client_version
    )
}

/// Parses an authentication response payload.
/// Expected format: `{"type":"auth_response","status":"ok","session_id":"..."}` or
/// `{"type":"auth_response","status":"error","message":"..."}`.
pub fn parse_auth_response(payload: &str) -> AuthResult {
    // Simple JSON-like parsing without pulling in full serde for this module
    if payload.contains("\"status\":\"ok\"") || payload.contains("\"status\": \"ok\"") {
        // Extract session_id
        if let Some(start) = payload.find("\"session_id\":\"").or_else(|| payload.find("\"session_id\": \"")) {
            let after_key = &payload[start..];
            // Find the value after the colon and opening quote
            if let Some(val_start) = after_key.find(":\"").or_else(|| after_key.find(": \"")) {
                let val_start = val_start + after_key[val_start..].find('"').unwrap_or(1) + 1;
                // Skip the quote we just found - find the actual value start
                let rest = &after_key[val_start..];
                // Find next quote after the opening one
                if let Some(q1) = rest.find('"') {
                    let inner = &rest[..q1];
                    // Now find the closing quote of the value
                    let value_rest = &rest[q1 + 1..];
                    if let Some(q2) = value_rest.find('"') {
                        return AuthResult::Success(value_rest[..q2].to_string());
                    } else {
                        return AuthResult::Success(inner.to_string());
                    }
                }
            }
        }
        AuthResult::Success("unknown".to_string())
    } else if payload.contains("\"status\":\"error\"") || payload.contains("\"status\": \"error\"") {
        if let Some(start) = payload.find("\"message\":\"").or_else(|| payload.find("\"message\": \"")) {
            let after = &payload[start..];
            if let Some(colon_quote) = after.find(":\"").or_else(|| after.find(": \"")) {
                let rest = &after[colon_quote..];
                let mut in_value = false;
                let mut value = String::new();
                for ch in rest.chars() {
                    if ch == '"' {
                        if in_value {
                            return AuthResult::Failed(value);
                        }
                        in_value = true;
                        continue;
                    }
                    if in_value {
                        value.push(ch);
                    }
                }
            }
        }
        AuthResult::Failed("unknown error".to_string())
    } else {
        AuthResult::Pending
    }
}

/// Represents a command to be forwarded to the remote server.
#[derive(Debug, Clone)]
pub struct RemoteCommand {
    pub id: String,
    pub command: String,
    pub args: Vec<String>,
    pub created_at: std::time::Instant,
}

impl RemoteCommand {
    pub fn new(id: impl Into<String>, command: impl Into<String>, args: Vec<String>) -> Self {
        Self {
            id: id.into(),
            command: command.into(),
            args,
            created_at: std::time::Instant::now(),
        }
    }

    /// Serialize this command to a JSON-like payload string.
    pub fn to_payload(&self) -> String {
        let args_str: Vec<String> = self.args.iter().map(|a| format!("\"{}\"", a)).collect();
        format!(
            r#"{{"type":"command","id":"{}","command":"{}","args":[{}]}}"#,
            self.id,
            self.command,
            args_str.join(",")
        )
    }
}

/// A chunk of streamed result data from the server.
#[derive(Debug, Clone)]
pub struct ResultChunk {
    pub command_id: String,
    pub sequence: u64,
    pub data: String,
    pub is_final: bool,
}

/// Assembles result chunks into a complete result.
#[derive(Debug)]
pub struct ResultAssembler {
    command_id: String,
    chunks: Vec<ResultChunk>,
    complete: bool,
}

impl ResultAssembler {
    pub fn new(command_id: impl Into<String>) -> Self {
        Self {
            command_id: command_id.into(),
            chunks: Vec::new(),
            complete: false,
        }
    }

    /// Add a chunk. Returns true if the result is now complete.
    pub fn add_chunk(&mut self, chunk: ResultChunk) -> bool {
        if chunk.command_id != self.command_id {
            return false;
        }
        if chunk.is_final {
            self.complete = true;
        }
        self.chunks.push(chunk);
        // Sort by sequence
        self.chunks.sort_by_key(|c| c.sequence);
        self.complete
    }

    /// Returns true if all chunks have been received.
    pub fn is_complete(&self) -> bool {
        self.complete
    }

    /// Assemble all chunks into a single string.
    pub fn assemble(&self) -> String {
        self.chunks.iter().map(|c| c.data.as_str()).collect::<Vec<_>>().join("")
    }

    /// Returns the number of chunks received so far.
    pub fn chunk_count(&self) -> usize {
        self.chunks.len()
    }
}

/// A remote client that manages connection state to a SmartCode server.
///
/// This struct handles state management, message queuing, heartbeat tracking,
/// authentication, command forwarding, and result streaming.
/// It does not perform actual WebSocket or HTTP connections -- it is intended
/// to be driven by an external async runtime.
pub struct RemoteClient {
    config: RemoteClientConfig,
    state: RemoteClientState,
    session_id: Option<String>,
    /// Messages queued while disconnected.
    message_queue: Vec<QueuedMessage>,
    /// Maximum number of messages to queue.
    max_queue_size: usize,
    /// Heartbeat monitor.
    heartbeat: HeartbeatMonitor,
    /// Current reconnect attempt number.
    reconnect_attempt: u32,
    /// Active result assemblers keyed by command ID.
    assemblers: std::collections::HashMap<String, ResultAssembler>,
}

impl RemoteClient {
    /// Creates a new remote client in the `Disconnected` state.
    pub fn new(config: RemoteClientConfig) -> Self {
        let hb_interval = config.heartbeat_interval_secs;
        Self {
            config,
            state: RemoteClientState::Disconnected,
            session_id: None,
            message_queue: Vec::new(),
            max_queue_size: 1000,
            heartbeat: HeartbeatMonitor::new(hb_interval, 3),
            reconnect_attempt: 0,
            assemblers: std::collections::HashMap::new(),
        }
    }

    /// Returns the current connection state.
    pub fn state(&self) -> &RemoteClientState {
        &self.state
    }

    /// Returns `true` if the client is in the `Connected` state.
    pub fn is_connected(&self) -> bool {
        matches!(self.state, RemoteClientState::Connected(_))
    }

    /// Returns the current session ID, if connected.
    pub fn session_id(&self) -> Option<&str> {
        self.session_id.as_deref()
    }

    /// Transitions the client to the `Connected` state with the given session ID.
    pub fn set_connected(&mut self, session_id: String) {
        self.session_id = Some(session_id.clone());
        self.state = RemoteClientState::Connected(session_id);
        self.reconnect_attempt = 0;
        self.heartbeat.reset();
    }

    /// Transitions the client to the `Disconnected` state and clears the session.
    pub fn set_disconnected(&mut self) {
        self.session_id = None;
        self.state = RemoteClientState::Disconnected;
    }

    /// Transitions the client to the `Failed` state with the given error message.
    pub fn set_failed(&mut self, error: String) {
        self.session_id = None;
        self.state = RemoteClientState::Failed(error);
    }

    /// Returns the configured server URL.
    pub fn server_url(&self) -> &str {
        &self.config.server_url
    }

    // --- Message Queue ---

    /// Queue a message to be sent when the connection is restored.
    /// Returns false if the queue is full.
    pub fn enqueue_message(&mut self, msg: QueuedMessage) -> bool {
        if self.message_queue.len() >= self.max_queue_size {
            return false;
        }
        self.message_queue.push(msg);
        true
    }

    /// Drain all queued messages (typically called after reconnection).
    pub fn drain_queue(&mut self) -> Vec<QueuedMessage> {
        std::mem::take(&mut self.message_queue)
    }

    /// Returns the number of queued messages.
    pub fn queue_len(&self) -> usize {
        self.message_queue.len()
    }

    /// Remove messages older than the given age in seconds.
    pub fn expire_old_messages(&mut self, max_age_secs: u64) {
        self.message_queue.retain(|m| m.age_secs() < max_age_secs);
    }

    // --- Heartbeat ---

    /// Returns a reference to the heartbeat monitor.
    pub fn heartbeat(&self) -> &HeartbeatMonitor {
        &self.heartbeat
    }

    /// Returns a mutable reference to the heartbeat monitor.
    pub fn heartbeat_mut(&mut self) -> &mut HeartbeatMonitor {
        &mut self.heartbeat
    }

    /// Check heartbeat status and trigger reconnect if connection appears dead.
    /// Returns true if the connection was declared dead and reconnect initiated.
    pub fn check_heartbeat(&mut self) -> bool {
        if !self.is_connected() {
            return false;
        }
        if self.heartbeat.is_connection_dead() {
            self.initiate_reconnect();
            return true;
        }
        false
    }

    // --- Reconnection ---

    /// Initiate a reconnection attempt.
    pub fn initiate_reconnect(&mut self) {
        self.reconnect_attempt += 1;
        if self.reconnect_attempt > self.config.reconnect_attempts {
            self.set_failed(format!(
                "exceeded maximum reconnect attempts ({})",
                self.config.reconnect_attempts
            ));
        } else {
            self.state = RemoteClientState::Reconnecting(self.reconnect_attempt);
        }
    }

    /// Returns the current reconnect attempt number.
    pub fn reconnect_attempt(&self) -> u32 {
        self.reconnect_attempt
    }

    /// Calculates the backoff delay for the current reconnect attempt using
    /// exponential backoff: base_delay * 2^(attempt-1), capped at 60 seconds.
    pub fn reconnect_backoff_secs(&self) -> u64 {
        if self.reconnect_attempt == 0 {
            return 0;
        }
        let base: u64 = 1;
        let delay = base.saturating_mul(1u64 << (self.reconnect_attempt - 1).min(6));
        delay.min(60)
    }

    // --- Authentication ---

    /// Build an auth handshake message using this client's token.
    pub fn build_auth_message(&self, client_version: &str) -> String {
        build_auth_handshake(&self.config.auth_token, client_version)
    }

    /// Process an authentication response and update state accordingly.
    pub fn process_auth_response(&mut self, payload: &str) -> AuthResult {
        let result = parse_auth_response(payload);
        match &result {
            AuthResult::Success(session_id) => {
                self.set_connected(session_id.clone());
            }
            AuthResult::Failed(reason) => {
                self.set_failed(format!("auth failed: {}", reason));
            }
            AuthResult::Pending => {}
        }
        result
    }

    // --- Command Forwarding ---

    /// Forward a command to the server. If disconnected, queues the message.
    /// Returns the serialized payload.
    pub fn forward_command(&mut self, cmd: RemoteCommand) -> String {
        let payload = cmd.to_payload();
        if !self.is_connected() {
            self.enqueue_message(QueuedMessage::new(QueuedMessageKind::Command, payload.clone()));
        }
        // Create an assembler for the command result
        self.assemblers
            .insert(cmd.id.clone(), ResultAssembler::new(cmd.id));
        payload
    }

    // --- Result Streaming ---

    /// Feed a result chunk into the appropriate assembler.
    /// Returns Some(assembled_result) if the result is now complete.
    pub fn feed_result_chunk(&mut self, chunk: ResultChunk) -> Option<String> {
        let cmd_id = chunk.command_id.clone();
        if let Some(assembler) = self.assemblers.get_mut(&cmd_id) {
            let complete = assembler.add_chunk(chunk);
            if complete {
                let result = assembler.assemble();
                self.assemblers.remove(&cmd_id);
                return Some(result);
            }
        }
        None
    }

    /// Returns the number of in-flight command results being assembled.
    pub fn pending_results(&self) -> usize {
        self.assemblers.len()
    }

    /// Returns the config.
    pub fn config(&self) -> &RemoteClientConfig {
        &self.config
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_client() -> RemoteClient {
        let config = RemoteClientConfig::new("ws://localhost:3080", "test-token");
        RemoteClient::new(config)
    }

    #[test]
    fn test_initial_state_is_disconnected() {
        let client = make_client();
        assert_eq!(*client.state(), RemoteClientState::Disconnected);
        assert!(!client.is_connected());
        assert!(client.session_id().is_none());
    }

    #[test]
    fn test_set_connected() {
        let mut client = make_client();
        client.set_connected("sess-1".to_string());
        assert!(client.is_connected());
        assert_eq!(client.session_id(), Some("sess-1"));
        assert_eq!(*client.state(), RemoteClientState::Connected("sess-1".to_string()));
    }

    #[test]
    fn test_set_disconnected() {
        let mut client = make_client();
        client.set_connected("sess-1".to_string());
        client.set_disconnected();
        assert!(!client.is_connected());
        assert!(client.session_id().is_none());
    }

    #[test]
    fn test_set_failed() {
        let mut client = make_client();
        client.set_connected("sess-1".to_string());
        client.set_failed("timeout".to_string());
        assert!(!client.is_connected());
        assert!(client.session_id().is_none());
        assert_eq!(*client.state(), RemoteClientState::Failed("timeout".to_string()));
    }

    #[test]
    fn test_server_url() {
        let client = make_client();
        assert_eq!(client.server_url(), "ws://localhost:3080");
    }

    #[test]
    fn test_config_defaults() {
        let config = RemoteClientConfig::new("ws://example.com", "tok");
        assert_eq!(config.reconnect_attempts, 3);
        assert_eq!(config.heartbeat_interval_secs, 30);
    }

    #[test]
    fn test_reconnecting_state() {
        let mut client = make_client();
        client.state = RemoteClientState::Reconnecting(2);
        assert!(!client.is_connected());
        assert_eq!(*client.state(), RemoteClientState::Reconnecting(2));
    }

    #[test]
    fn test_message_queue_enqueue_and_drain() {
        let mut client = make_client();
        let msg = QueuedMessage::new(QueuedMessageKind::Command, "test payload");
        assert!(client.enqueue_message(msg));
        assert_eq!(client.queue_len(), 1);

        let drained = client.drain_queue();
        assert_eq!(drained.len(), 1);
        assert_eq!(drained[0].payload, "test payload");
        assert_eq!(client.queue_len(), 0);
    }

    #[test]
    fn test_message_queue_respects_max_size() {
        let mut client = make_client();
        client.max_queue_size = 2;
        assert!(client.enqueue_message(QueuedMessage::new(QueuedMessageKind::Command, "a")));
        assert!(client.enqueue_message(QueuedMessage::new(QueuedMessageKind::Command, "b")));
        assert!(!client.enqueue_message(QueuedMessage::new(QueuedMessageKind::Command, "c")));
        assert_eq!(client.queue_len(), 2);
    }

    #[test]
    fn test_heartbeat_monitor_should_send() {
        let monitor = HeartbeatMonitor::new(30, 3);
        assert!(monitor.should_send()); // No heartbeat sent yet
    }

    #[test]
    fn test_heartbeat_monitor_missed_count() {
        let mut monitor = HeartbeatMonitor::new(30, 3);
        assert!(!monitor.is_connection_dead());
        monitor.record_missed();
        monitor.record_missed();
        assert!(!monitor.is_connection_dead());
        monitor.record_missed();
        assert!(monitor.is_connection_dead());
    }

    #[test]
    fn test_heartbeat_monitor_reset() {
        let mut monitor = HeartbeatMonitor::new(30, 3);
        monitor.record_missed();
        monitor.record_missed();
        monitor.reset();
        assert_eq!(monitor.missed_count(), 0);
        assert!(!monitor.is_connection_dead());
    }

    #[test]
    fn test_heartbeat_received_clears_missed() {
        let mut monitor = HeartbeatMonitor::new(30, 3);
        monitor.record_missed();
        monitor.record_missed();
        monitor.record_received();
        assert_eq!(monitor.missed_count(), 0);
    }

    #[test]
    fn test_reconnect_backoff() {
        let mut client = make_client();
        assert_eq!(client.reconnect_backoff_secs(), 0);
        client.initiate_reconnect();
        assert_eq!(client.reconnect_attempt(), 1);
        assert_eq!(client.reconnect_backoff_secs(), 1); // 1 * 2^0
        client.reconnect_attempt = 3;
        assert_eq!(client.reconnect_backoff_secs(), 4); // 1 * 2^2
    }

    #[test]
    fn test_reconnect_exceeds_max_sets_failed() {
        let mut client = make_client();
        // Config default: reconnect_attempts = 3
        client.initiate_reconnect(); // attempt 1
        client.initiate_reconnect(); // attempt 2
        client.initiate_reconnect(); // attempt 3
        assert!(matches!(*client.state(), RemoteClientState::Reconnecting(3)));
        client.initiate_reconnect(); // attempt 4 > max
        assert!(matches!(*client.state(), RemoteClientState::Failed(_)));
    }

    #[test]
    fn test_build_auth_handshake() {
        let payload = build_auth_handshake("my-token", "1.0.0");
        assert!(payload.contains("\"token\":\"my-token\""));
        assert!(payload.contains("\"client_version\":\"1.0.0\""));
    }

    #[test]
    fn test_parse_auth_response_success() {
        let payload = r#"{"type":"auth_response","status":"ok","session_id":"sess-42"}"#;
        let result = parse_auth_response(payload);
        assert!(matches!(result, AuthResult::Success(ref s) if s == "sess-42"));
    }

    #[test]
    fn test_parse_auth_response_error() {
        let payload = r#"{"type":"auth_response","status":"error","message":"invalid token"}"#;
        let result = parse_auth_response(payload);
        assert!(matches!(result, AuthResult::Failed(ref s) if s == "invalid token"));
    }

    #[test]
    fn test_parse_auth_response_pending() {
        let payload = r#"{"type":"auth_response","status":"pending"}"#;
        let result = parse_auth_response(payload);
        assert_eq!(result, AuthResult::Pending);
    }

    #[test]
    fn test_remote_command_to_payload() {
        let cmd = RemoteCommand::new("cmd-1", "run", vec!["arg1".to_string(), "arg2".to_string()]);
        let payload = cmd.to_payload();
        assert!(payload.contains("\"id\":\"cmd-1\""));
        assert!(payload.contains("\"command\":\"run\""));
        assert!(payload.contains("\"arg1\""));
    }

    #[test]
    fn test_result_assembler() {
        let mut asm = ResultAssembler::new("cmd-1");
        assert!(!asm.is_complete());

        let chunk1 = ResultChunk {
            command_id: "cmd-1".to_string(),
            sequence: 0,
            data: "hello ".to_string(),
            is_final: false,
        };
        let chunk2 = ResultChunk {
            command_id: "cmd-1".to_string(),
            sequence: 1,
            data: "world".to_string(),
            is_final: true,
        };

        assert!(!asm.add_chunk(chunk1));
        assert!(asm.add_chunk(chunk2));
        assert!(asm.is_complete());
        assert_eq!(asm.assemble(), "hello world");
        assert_eq!(asm.chunk_count(), 2);
    }

    #[test]
    fn test_result_assembler_ignores_wrong_command() {
        let mut asm = ResultAssembler::new("cmd-1");
        let chunk = ResultChunk {
            command_id: "cmd-2".to_string(),
            sequence: 0,
            data: "wrong".to_string(),
            is_final: true,
        };
        assert!(!asm.add_chunk(chunk));
        assert!(!asm.is_complete());
    }

    #[test]
    fn test_forward_command_when_disconnected_queues() {
        let mut client = make_client();
        let cmd = RemoteCommand::new("c1", "exec", vec![]);
        let _payload = client.forward_command(cmd);
        assert_eq!(client.queue_len(), 1);
        assert_eq!(client.pending_results(), 1);
    }

    #[test]
    fn test_feed_result_chunk_completes() {
        let mut client = make_client();
        client.set_connected("sess-1".to_string());
        let cmd = RemoteCommand::new("c1", "exec", vec![]);
        client.forward_command(cmd);

        let chunk = ResultChunk {
            command_id: "c1".to_string(),
            sequence: 0,
            data: "done".to_string(),
            is_final: true,
        };
        let result = client.feed_result_chunk(chunk);
        assert_eq!(result, Some("done".to_string()));
        assert_eq!(client.pending_results(), 0);
    }

    #[test]
    fn test_check_heartbeat_triggers_reconnect() {
        let mut client = make_client();
        client.set_connected("sess-1".to_string());
        // Simulate dead connection
        client.heartbeat_mut().record_missed();
        client.heartbeat_mut().record_missed();
        client.heartbeat_mut().record_missed();
        assert!(client.check_heartbeat());
        assert!(matches!(*client.state(), RemoteClientState::Reconnecting(1)));
    }

    #[test]
    fn test_set_connected_resets_reconnect_state() {
        let mut client = make_client();
        client.initiate_reconnect();
        client.initiate_reconnect();
        assert_eq!(client.reconnect_attempt(), 2);
        client.set_connected("new-sess".to_string());
        assert_eq!(client.reconnect_attempt(), 0);
    }

    #[test]
    fn test_queued_message_kind() {
        let msg = QueuedMessage::new(QueuedMessageKind::Heartbeat, "ping");
        assert_eq!(msg.kind, QueuedMessageKind::Heartbeat);
        assert_eq!(msg.payload, "ping");
        assert_eq!(msg.retry_count, 0);
    }
}
