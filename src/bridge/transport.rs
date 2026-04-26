use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use async_trait::async_trait;

use super::types::{BridgeEvent, BridgeMessage};

// ---------------------------------------------------------------------------
// Trait
// ---------------------------------------------------------------------------

/// Abstraction over the underlying transport mechanism used to exchange
/// messages between the bridge server and its clients.
#[async_trait]
pub trait BridgeTransport: Send + Sync {
    /// Send a `BridgeEvent` to the remote peer.
    async fn send(&self, event: &BridgeEvent) -> anyhow::Result<()>;

    /// Receive the next `BridgeMessage` from the remote peer.
    async fn receive(&self) -> anyhow::Result<BridgeMessage>;

    /// Whether the transport considers itself connected.
    fn is_connected(&self) -> bool;

    /// Gracefully close the transport.
    fn close(&self);
}

// ---------------------------------------------------------------------------
// TransportConfig
// ---------------------------------------------------------------------------

/// Configuration knobs for a transport implementation.
#[derive(Debug, Clone)]
pub struct TransportConfig {
    /// Size of the internal read/write buffer in bytes.
    pub buffer_size: usize,
    /// Maximum time to wait for a single read/write operation.
    pub timeout: Duration,
    /// Reject messages larger than this (bytes).
    pub max_message_size: usize,
    /// Enable backpressure when the outbound queue exceeds this size.
    pub backpressure_threshold: usize,
    /// Maximum number of concurrent multiplexed channels.
    pub max_channels: usize,
}

impl Default for TransportConfig {
    fn default() -> Self {
        Self {
            buffer_size: 8192,
            timeout: Duration::from_secs(30),
            max_message_size: 1_048_576, // 1 MiB
            backpressure_threshold: 1000,
            max_channels: 64,
        }
    }
}

// ---------------------------------------------------------------------------
// TransportStats
// ---------------------------------------------------------------------------

/// Counters and timing information for a transport instance.
#[derive(Debug, Clone)]
pub struct TransportStats {
    pub sent: u64,
    pub received: u64,
    pub errors: u64,
    pub uptime: Duration,
    pub bytes_sent: u64,
    pub bytes_received: u64,
}

// ---------------------------------------------------------------------------
// MessageFrame
// ---------------------------------------------------------------------------

/// A framed message with header metadata for multiplexing and routing.
#[derive(Debug, Clone)]
pub struct MessageFrame {
    /// Channel ID for multiplexed transports (0 = default/control).
    pub channel_id: u32,
    /// Monotonically increasing sequence number.
    pub sequence: u64,
    /// Payload type: "event", "message", "control".
    pub frame_type: FrameType,
    /// Serialized payload bytes.
    pub payload: Vec<u8>,
    /// Timestamp when the frame was created.
    pub created_at_ms: u64,
}

/// Type of a message frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameType {
    /// Regular event from server to client.
    Event,
    /// Regular message from client to server.
    Message,
    /// Control frame (ping, pong, close, flow control).
    Control,
}

impl FrameType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Event => "event",
            Self::Message => "message",
            Self::Control => "control",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "event" => Some(Self::Event),
            "message" => Some(Self::Message),
            "control" => Some(Self::Control),
            _ => None,
        }
    }
}

impl std::fmt::Display for FrameType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl MessageFrame {
    /// Create a new event frame.
    pub fn event(channel_id: u32, sequence: u64, payload: Vec<u8>) -> Self {
        Self {
            channel_id,
            sequence,
            frame_type: FrameType::Event,
            payload,
            created_at_ms: current_time_ms(),
        }
    }

    /// Create a new message frame.
    pub fn message(channel_id: u32, sequence: u64, payload: Vec<u8>) -> Self {
        Self {
            channel_id,
            sequence,
            frame_type: FrameType::Message,
            payload,
            created_at_ms: current_time_ms(),
        }
    }

    /// Create a control frame.
    pub fn control(channel_id: u32, sequence: u64, payload: Vec<u8>) -> Self {
        Self {
            channel_id,
            sequence,
            frame_type: FrameType::Control,
            payload,
            created_at_ms: current_time_ms(),
        }
    }

    /// Serialize the frame to a JSON line for transmission.
    pub fn to_json_line(&self) -> anyhow::Result<String> {
        let json = serde_json::json!({
            "channel": self.channel_id,
            "seq": self.sequence,
            "type": self.frame_type.as_str(),
            "payload": base64::Engine::encode(
                &base64::engine::general_purpose::STANDARD,
                &self.payload,
            ),
            "ts": self.created_at_ms,
        });
        let mut line = serde_json::to_string(&json)?;
        line.push('\n');
        Ok(line)
    }

    /// Parse a frame from a JSON line.
    pub fn from_json_line(line: &str) -> anyhow::Result<Self> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            anyhow::bail!("empty frame line");
        }
        let val: serde_json::Value = serde_json::from_str(trimmed)?;

        let channel_id = val
            .get("channel")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32;
        let sequence = val.get("seq").and_then(|v| v.as_u64()).unwrap_or(0);
        let frame_type = val
            .get("type")
            .and_then(|v| v.as_str())
            .and_then(FrameType::from_str)
            .unwrap_or(FrameType::Message);
        let payload_b64 = val
            .get("payload")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let payload = base64::Engine::decode(
            &base64::engine::general_purpose::STANDARD,
            payload_b64,
        )
        .unwrap_or_default();
        let created_at_ms = val.get("ts").and_then(|v| v.as_u64()).unwrap_or(0);

        Ok(Self {
            channel_id,
            sequence,
            frame_type,
            payload,
            created_at_ms,
        })
    }

    /// Return the payload size in bytes.
    pub fn payload_size(&self) -> usize {
        self.payload.len()
    }
}

// ---------------------------------------------------------------------------
// Channel (multiplexing)
// ---------------------------------------------------------------------------

/// A multiplexed channel within a transport connection.
#[derive(Debug)]
pub struct TransportChannel {
    pub id: u32,
    pub label: String,
    pub created_at: Instant,
    pub messages_sent: u64,
    pub messages_received: u64,
    pub active: bool,
}

impl TransportChannel {
    /// Create a new channel.
    pub fn new(id: u32, label: &str) -> Self {
        Self {
            id,
            label: label.to_string(),
            created_at: Instant::now(),
            messages_sent: 0,
            messages_received: 0,
            active: true,
        }
    }

    /// Close the channel.
    pub fn close(&mut self) {
        self.active = false;
    }

    /// Record a sent message.
    pub fn record_send(&mut self) {
        self.messages_sent += 1;
    }

    /// Record a received message.
    pub fn record_receive(&mut self) {
        self.messages_received += 1;
    }

    /// Channel uptime.
    pub fn uptime(&self) -> Duration {
        self.created_at.elapsed()
    }
}

// ---------------------------------------------------------------------------
// BackpressureController
// ---------------------------------------------------------------------------

/// Manages backpressure for outbound message queues.
///
/// When the queue size exceeds the threshold, new sends are paused
/// until the queue drains below the resume point.
#[derive(Debug)]
pub struct BackpressureController {
    /// Queue size threshold to activate backpressure.
    pub threshold: usize,
    /// Queue size at which to resume (default: threshold / 2).
    pub resume_at: usize,
    /// Current queue depth.
    pub current_depth: usize,
    /// Whether backpressure is currently active.
    pub is_paused: bool,
    /// Number of times backpressure was activated.
    pub activation_count: u64,
}

impl BackpressureController {
    /// Create a new controller with the given threshold.
    pub fn new(threshold: usize) -> Self {
        Self {
            threshold,
            resume_at: threshold / 2,
            current_depth: 0,
            is_paused: false,
            activation_count: 0,
        }
    }

    /// Create with custom resume point.
    pub fn with_resume_at(threshold: usize, resume_at: usize) -> Self {
        Self {
            threshold,
            resume_at: resume_at.min(threshold),
            current_depth: 0,
            is_paused: false,
            activation_count: 0,
        }
    }

    /// Record that a message was enqueued. Returns true if send is allowed.
    pub fn on_enqueue(&mut self) -> bool {
        self.current_depth += 1;
        if self.current_depth >= self.threshold && !self.is_paused {
            self.is_paused = true;
            self.activation_count += 1;
        }
        !self.is_paused
    }

    /// Record that a message was dequeued.
    pub fn on_dequeue(&mut self) {
        self.current_depth = self.current_depth.saturating_sub(1);
        if self.is_paused && self.current_depth <= self.resume_at {
            self.is_paused = false;
        }
    }

    /// Drain multiple messages at once.
    pub fn on_drain(&mut self, count: usize) {
        for _ in 0..count {
            self.on_dequeue();
        }
    }

    /// Check if sends are currently allowed.
    pub fn can_send(&self) -> bool {
        !self.is_paused
    }

    /// Reset the controller to initial state.
    pub fn reset(&mut self) {
        self.current_depth = 0;
        self.is_paused = false;
    }
}

// ---------------------------------------------------------------------------
// ChannelMultiplexer
// ---------------------------------------------------------------------------

/// Manages multiple channels on a single transport connection.
pub struct ChannelMultiplexer {
    channels: HashMap<u32, TransportChannel>,
    next_channel_id: u32,
    max_channels: usize,
    next_sequence: u64,
}

impl ChannelMultiplexer {
    /// Create a new multiplexer with a maximum channel count.
    pub fn new(max_channels: usize) -> Self {
        let mut mux = Self {
            channels: HashMap::new(),
            next_channel_id: 1,
            max_channels,
            next_sequence: 1,
        };
        // Channel 0 is always the control channel.
        mux.channels
            .insert(0, TransportChannel::new(0, "control"));
        mux
    }

    /// Open a new channel. Returns the channel ID on success.
    pub fn open_channel(&mut self, label: &str) -> anyhow::Result<u32> {
        if self.channels.len() >= self.max_channels {
            anyhow::bail!(
                "Maximum channel count ({}) reached",
                self.max_channels
            );
        }
        let id = self.next_channel_id;
        self.next_channel_id += 1;
        self.channels.insert(id, TransportChannel::new(id, label));
        Ok(id)
    }

    /// Close a channel by ID.
    pub fn close_channel(&mut self, id: u32) -> anyhow::Result<()> {
        if id == 0 {
            anyhow::bail!("Cannot close the control channel");
        }
        match self.channels.get_mut(&id) {
            Some(ch) => {
                ch.close();
                Ok(())
            }
            None => anyhow::bail!("Channel {} not found", id),
        }
    }

    /// Check if a channel is active.
    pub fn is_channel_active(&self, id: u32) -> bool {
        self.channels
            .get(&id)
            .map(|ch| ch.active)
            .unwrap_or(false)
    }

    /// Get the next sequence number.
    pub fn next_sequence(&mut self) -> u64 {
        let seq = self.next_sequence;
        self.next_sequence += 1;
        seq
    }

    /// Record a send on a channel.
    pub fn record_send(&mut self, channel_id: u32) {
        if let Some(ch) = self.channels.get_mut(&channel_id) {
            ch.record_send();
        }
    }

    /// Record a receive on a channel.
    pub fn record_receive(&mut self, channel_id: u32) {
        if let Some(ch) = self.channels.get_mut(&channel_id) {
            ch.record_receive();
        }
    }

    /// Return the number of active channels (including control).
    pub fn active_channel_count(&self) -> usize {
        self.channels.values().filter(|ch| ch.active).count()
    }

    /// Return all channel IDs.
    pub fn channel_ids(&self) -> Vec<u32> {
        self.channels.keys().copied().collect()
    }

    /// Remove closed channels from the map.
    pub fn prune_closed(&mut self) -> usize {
        let before = self.channels.len();
        self.channels.retain(|id, ch| *id == 0 || ch.active);
        before - self.channels.len()
    }
}

// ---------------------------------------------------------------------------
// StdioBridgeTransport
// ---------------------------------------------------------------------------

/// A simple JSON-lines transport that reads from stdin and writes to stdout.
///
/// Each message is a single JSON object terminated by a newline character.
/// This is the default transport used when the bridge is spawned as a
/// subprocess.
pub struct StdioBridgeTransport {
    connected: AtomicBool,
    messages_sent: AtomicU64,
    messages_received: AtomicU64,
    errors: AtomicU64,
    bytes_sent: AtomicU64,
    bytes_received: AtomicU64,
    created_at: Instant,
    config: TransportConfig,
}

impl StdioBridgeTransport {
    /// Create a new `StdioBridgeTransport` with default configuration.
    pub fn new() -> Self {
        Self {
            connected: AtomicBool::new(true),
            messages_sent: AtomicU64::new(0),
            messages_received: AtomicU64::new(0),
            errors: AtomicU64::new(0),
            bytes_sent: AtomicU64::new(0),
            bytes_received: AtomicU64::new(0),
            created_at: Instant::now(),
            config: TransportConfig::default(),
        }
    }

    /// Create a new transport with custom configuration.
    pub fn with_config(config: TransportConfig) -> Self {
        Self {
            connected: AtomicBool::new(true),
            messages_sent: AtomicU64::new(0),
            messages_received: AtomicU64::new(0),
            errors: AtomicU64::new(0),
            bytes_sent: AtomicU64::new(0),
            bytes_received: AtomicU64::new(0),
            created_at: Instant::now(),
            config,
        }
    }

    /// Serialize a `BridgeEvent` to a JSON line (single line terminated by `\n`).
    pub fn send_json_line(event: &BridgeEvent) -> anyhow::Result<String> {
        let json = serde_json::to_string(event)?;
        Ok(format!("{json}\n"))
    }

    /// Parse a single JSON line into a `BridgeMessage`.
    pub fn parse_json_line(line: &str) -> anyhow::Result<BridgeMessage> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            anyhow::bail!("empty line");
        }
        let msg: BridgeMessage = serde_json::from_str(trimmed)?;
        Ok(msg)
    }

    /// Validate a message against the config size limits.
    pub fn validate_message_size(&self, payload: &[u8]) -> anyhow::Result<()> {
        if payload.len() > self.config.max_message_size {
            anyhow::bail!(
                "Message size {} exceeds maximum {}",
                payload.len(),
                self.config.max_message_size
            );
        }
        Ok(())
    }

    /// Return current transport statistics.
    pub fn stats(&self) -> TransportStats {
        TransportStats {
            sent: self.messages_sent.load(Ordering::Relaxed),
            received: self.messages_received.load(Ordering::Relaxed),
            errors: self.errors.load(Ordering::Relaxed),
            uptime: self.created_at.elapsed(),
            bytes_sent: self.bytes_sent.load(Ordering::Relaxed),
            bytes_received: self.bytes_received.load(Ordering::Relaxed),
        }
    }

    /// Return a reference to the transport configuration.
    pub fn config(&self) -> &TransportConfig {
        &self.config
    }

    /// Increment the sent counter.
    fn record_send(&self) {
        self.messages_sent.fetch_add(1, Ordering::Relaxed);
    }

    /// Record bytes sent.
    fn record_bytes_sent(&self, bytes: u64) {
        self.bytes_sent.fetch_add(bytes, Ordering::Relaxed);
    }

    /// Increment the received counter.
    #[allow(dead_code)]
    fn record_receive(&self) {
        self.messages_received.fetch_add(1, Ordering::Relaxed);
    }

    /// Record bytes received.
    #[allow(dead_code)]
    fn record_bytes_received(&self, bytes: u64) {
        self.bytes_received.fetch_add(bytes, Ordering::Relaxed);
    }

    /// Increment the error counter.
    fn record_error(&self) {
        self.errors.fetch_add(1, Ordering::Relaxed);
    }
}

impl Default for StdioBridgeTransport {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl BridgeTransport for StdioBridgeTransport {
    async fn send(&self, event: &BridgeEvent) -> anyhow::Result<()> {
        if !self.is_connected() {
            self.record_error();
            anyhow::bail!("transport is closed");
        }
        let line = Self::send_json_line(event)?;
        if line.len() > self.config.max_message_size {
            self.record_error();
            anyhow::bail!("message exceeds max_message_size");
        }
        // In a real implementation this would write to stdout. Here we just
        // record the successful serialization so the data model is exercised.
        self.record_bytes_sent(line.len() as u64);
        self.record_send();
        Ok(())
    }

    async fn receive(&self) -> anyhow::Result<BridgeMessage> {
        if !self.is_connected() {
            self.record_error();
            anyhow::bail!("transport is closed");
        }
        // In a real implementation this would read a line from stdin.
        // For now we return an error indicating no data is available.
        self.record_error();
        anyhow::bail!("stdin reading not wired up in this stub")
    }

    fn is_connected(&self) -> bool {
        self.connected.load(Ordering::SeqCst)
    }

    fn close(&self) {
        self.connected.store(false, Ordering::SeqCst);
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn current_time_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_send_json_line_produces_newline() {
        let event = BridgeEvent::Pong;
        let line = StdioBridgeTransport::send_json_line(&event).unwrap();
        assert!(line.ends_with('\n'));
        assert!(!line.starts_with('\n'));
    }

    #[test]
    fn test_parse_json_line_valid() {
        let input = r#"{"type":"ping"}"#;
        let msg = StdioBridgeTransport::parse_json_line(input).unwrap();
        assert!(matches!(msg, BridgeMessage::Ping));
    }

    #[test]
    fn test_parse_json_line_with_whitespace() {
        let input = "  {\"type\":\"ping\"}  \n";
        let msg = StdioBridgeTransport::parse_json_line(input).unwrap();
        assert!(matches!(msg, BridgeMessage::Ping));
    }

    #[test]
    fn test_parse_json_line_empty() {
        let result = StdioBridgeTransport::parse_json_line("");
        assert!(result.is_err());
    }

    #[test]
    fn test_parse_json_line_invalid_json() {
        let result = StdioBridgeTransport::parse_json_line("not json");
        assert!(result.is_err());
    }

    #[test]
    fn test_transport_stats_initial() {
        let transport = StdioBridgeTransport::new();
        let stats = transport.stats();
        assert_eq!(stats.sent, 0);
        assert_eq!(stats.received, 0);
        assert_eq!(stats.errors, 0);
    }

    #[test]
    fn test_transport_close() {
        let transport = StdioBridgeTransport::new();
        assert!(transport.is_connected());
        transport.close();
        assert!(!transport.is_connected());
    }

    #[tokio::test]
    async fn test_send_after_close_fails() {
        let transport = StdioBridgeTransport::new();
        transport.close();
        let event = BridgeEvent::Pong;
        let result = transport.send(&event).await;
        assert!(result.is_err());
        assert_eq!(transport.stats().errors, 1);
    }

    #[tokio::test]
    async fn test_send_increments_counter() {
        let transport = StdioBridgeTransport::new();
        let event = BridgeEvent::Pong;
        transport.send(&event).await.unwrap();
        transport.send(&event).await.unwrap();
        assert_eq!(transport.stats().sent, 2);
    }

    #[test]
    fn test_transport_config_defaults() {
        let config = TransportConfig::default();
        assert_eq!(config.buffer_size, 8192);
        assert_eq!(config.timeout, Duration::from_secs(30));
        assert_eq!(config.max_message_size, 1_048_576);
    }

    // ---- New tests ----

    #[test]
    fn test_message_frame_event() {
        let frame = MessageFrame::event(1, 42, b"hello".to_vec());
        assert_eq!(frame.channel_id, 1);
        assert_eq!(frame.sequence, 42);
        assert_eq!(frame.frame_type, FrameType::Event);
        assert_eq!(frame.payload, b"hello");
        assert!(frame.created_at_ms > 0);
    }

    #[test]
    fn test_message_frame_json_roundtrip() {
        let frame = MessageFrame::message(3, 7, b"test payload".to_vec());
        let line = frame.to_json_line().unwrap();
        assert!(line.ends_with('\n'));

        let parsed = MessageFrame::from_json_line(&line).unwrap();
        assert_eq!(parsed.channel_id, 3);
        assert_eq!(parsed.sequence, 7);
        assert_eq!(parsed.frame_type, FrameType::Message);
        assert_eq!(parsed.payload, b"test payload");
    }

    #[test]
    fn test_message_frame_control() {
        let frame = MessageFrame::control(0, 1, b"ping".to_vec());
        assert_eq!(frame.frame_type, FrameType::Control);
        assert_eq!(frame.payload_size(), 4);
    }

    #[test]
    fn test_frame_type_roundtrip() {
        for ft in &[FrameType::Event, FrameType::Message, FrameType::Control] {
            let s = ft.as_str();
            let parsed = FrameType::from_str(s).unwrap();
            assert_eq!(&parsed, ft);
        }
        assert!(FrameType::from_str("unknown").is_none());
    }

    #[test]
    fn test_frame_type_display() {
        assert_eq!(format!("{}", FrameType::Event), "event");
        assert_eq!(format!("{}", FrameType::Message), "message");
        assert_eq!(format!("{}", FrameType::Control), "control");
    }

    #[test]
    fn test_parse_empty_frame() {
        assert!(MessageFrame::from_json_line("").is_err());
        assert!(MessageFrame::from_json_line("  ").is_err());
    }

    #[test]
    fn test_channel_new_and_close() {
        let mut ch = TransportChannel::new(5, "test-channel");
        assert_eq!(ch.id, 5);
        assert_eq!(ch.label, "test-channel");
        assert!(ch.active);
        assert_eq!(ch.messages_sent, 0);
        assert_eq!(ch.messages_received, 0);

        ch.record_send();
        ch.record_receive();
        assert_eq!(ch.messages_sent, 1);
        assert_eq!(ch.messages_received, 1);

        ch.close();
        assert!(!ch.active);
    }

    #[test]
    fn test_channel_uptime() {
        let ch = TransportChannel::new(1, "uptime");
        // Uptime should be very small
        assert!(ch.uptime().as_secs() < 1);
    }

    #[test]
    fn test_backpressure_basic() {
        let mut bp = BackpressureController::new(3);
        assert!(bp.can_send());

        assert!(bp.on_enqueue()); // depth 1
        assert!(bp.on_enqueue()); // depth 2
        assert!(!bp.on_enqueue()); // depth 3 -> paused

        assert!(!bp.can_send());
        assert_eq!(bp.activation_count, 1);

        // Drain below resume_at (3/2 = 1)
        bp.on_dequeue(); // depth 2
        assert!(!bp.can_send()); // still above resume_at
        bp.on_dequeue(); // depth 1
        assert!(bp.can_send()); // at resume_at, unpaused
    }

    #[test]
    fn test_backpressure_custom_resume() {
        let mut bp = BackpressureController::with_resume_at(10, 5);
        assert_eq!(bp.resume_at, 5);
        for _ in 0..10 {
            bp.on_enqueue();
        }
        assert!(!bp.can_send());

        bp.on_drain(5); // depth goes to 5
        assert!(bp.can_send());
    }

    #[test]
    fn test_backpressure_reset() {
        let mut bp = BackpressureController::new(2);
        bp.on_enqueue();
        bp.on_enqueue();
        assert!(!bp.can_send());

        bp.reset();
        assert!(bp.can_send());
        assert_eq!(bp.current_depth, 0);
    }

    #[test]
    fn test_multiplexer_open_and_close() {
        let mut mux = ChannelMultiplexer::new(4);
        // Control channel (0) is always present
        assert_eq!(mux.active_channel_count(), 1);
        assert!(mux.is_channel_active(0));

        let ch1 = mux.open_channel("data").unwrap();
        assert_eq!(ch1, 1);
        assert!(mux.is_channel_active(ch1));
        assert_eq!(mux.active_channel_count(), 2);

        mux.close_channel(ch1).unwrap();
        assert!(!mux.is_channel_active(ch1));
    }

    #[test]
    fn test_multiplexer_cannot_close_control() {
        let mut mux = ChannelMultiplexer::new(4);
        assert!(mux.close_channel(0).is_err());
    }

    #[test]
    fn test_multiplexer_max_channels() {
        let mut mux = ChannelMultiplexer::new(3); // 3 total including control
        mux.open_channel("a").unwrap();
        mux.open_channel("b").unwrap();
        // Already at max (control + a + b = 3)
        assert!(mux.open_channel("c").is_err());
    }

    #[test]
    fn test_multiplexer_sequence() {
        let mut mux = ChannelMultiplexer::new(4);
        assert_eq!(mux.next_sequence(), 1);
        assert_eq!(mux.next_sequence(), 2);
        assert_eq!(mux.next_sequence(), 3);
    }

    #[test]
    fn test_multiplexer_record_send_receive() {
        let mut mux = ChannelMultiplexer::new(4);
        let ch = mux.open_channel("test").unwrap();
        mux.record_send(ch);
        mux.record_send(ch);
        mux.record_receive(ch);

        let ids = mux.channel_ids();
        assert!(ids.contains(&ch));
    }

    #[test]
    fn test_multiplexer_prune_closed() {
        let mut mux = ChannelMultiplexer::new(10);
        let ch1 = mux.open_channel("a").unwrap();
        let _ch2 = mux.open_channel("b").unwrap();
        mux.close_channel(ch1).unwrap();

        let pruned = mux.prune_closed();
        assert_eq!(pruned, 1);
        // Control + b should remain
        assert_eq!(mux.channel_ids().len(), 2);
    }

    #[test]
    fn test_multiplexer_close_nonexistent() {
        let mut mux = ChannelMultiplexer::new(4);
        assert!(mux.close_channel(999).is_err());
    }

    #[tokio::test]
    async fn test_bytes_sent_tracking() {
        let transport = StdioBridgeTransport::new();
        let event = BridgeEvent::Pong;
        transport.send(&event).await.unwrap();
        let stats = transport.stats();
        assert!(stats.bytes_sent > 0);
        assert_eq!(stats.bytes_received, 0);
    }

    #[test]
    fn test_validate_message_size() {
        let config = TransportConfig {
            max_message_size: 10,
            ..TransportConfig::default()
        };
        let transport = StdioBridgeTransport::with_config(config);
        assert!(transport.validate_message_size(b"short").is_ok());
        assert!(transport.validate_message_size(&[0u8; 20]).is_err());
    }

    #[test]
    fn test_transport_config_extended_defaults() {
        let config = TransportConfig::default();
        assert_eq!(config.backpressure_threshold, 1000);
        assert_eq!(config.max_channels, 64);
    }
}
