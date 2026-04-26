//! Stream processing for agent responses.
//!
//! Provides a `StreamHandler` that consumes SSE stream events, manages
//! stream state transitions, accumulates text deltas and partial tool_use
//! JSON, and emits typed events for TUI consumption.

use crate::llm::types::{ContentBlock, StreamEvent, StopReason, Usage};

/// The current state of stream processing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamState {
    /// No stream is active.
    Idle,
    /// Receiving text deltas from the model.
    ReceivingText,
    /// Receiving a tool_use block (id, name, partial JSON).
    ReceivingToolUse,
    /// Stream completed successfully.
    Complete,
    /// Stream encountered an error.
    Error(String),
}

/// Events emitted by the StreamHandler for external consumers (e.g. TUI).
#[derive(Debug, Clone)]
pub enum HandlerEvent {
    /// A new text chunk was received.
    TextChunk(String),
    /// A tool use block started.
    ToolUseStarted { id: String, name: String },
    /// A partial JSON fragment for the current tool use.
    ToolUseJsonDelta(String),
    /// A complete content block was assembled.
    BlockComplete(ContentBlock),
    /// The stream finished. Contains stop reason and usage.
    StreamDone {
        stop_reason: StopReason,
        usage: Usage,
    },
    /// An error occurred during streaming.
    StreamError(String),
}

/// Processes a stream of SSE events into accumulated content blocks
/// and emits structured events.
#[derive(Debug)]
pub struct StreamHandler {
    /// Current processing state.
    state: StreamState,
    /// Accumulated text for the current text block.
    current_text: String,
    /// Current tool use ID.
    current_tool_id: String,
    /// Current tool use name.
    current_tool_name: String,
    /// Accumulated partial JSON for the current tool use.
    current_tool_json: String,
    /// All completed content blocks.
    completed_blocks: Vec<ContentBlock>,
    /// Final stop reason (set on MessageStop).
    stop_reason: Option<StopReason>,
    /// Final usage (set on MessageStop).
    usage: Option<Usage>,
}

impl StreamHandler {
    /// Create a new idle stream handler.
    pub fn new() -> Self {
        Self {
            state: StreamState::Idle,
            current_text: String::new(),
            current_tool_id: String::new(),
            current_tool_name: String::new(),
            current_tool_json: String::new(),
            completed_blocks: Vec::new(),
            stop_reason: None,
            usage: None,
        }
    }

    /// Get the current stream state.
    pub fn state(&self) -> &StreamState {
        &self.state
    }

    /// Get all completed content blocks so far.
    pub fn completed_blocks(&self) -> &[ContentBlock] {
        &self.completed_blocks
    }

    /// Get the accumulated text for the current (in-progress) text block.
    pub fn current_text(&self) -> &str {
        &self.current_text
    }

    /// Get the accumulated JSON for the current (in-progress) tool use.
    pub fn current_tool_json(&self) -> &str {
        &self.current_tool_json
    }

    /// Get the stop reason (available after stream completes).
    pub fn stop_reason(&self) -> Option<StopReason> {
        self.stop_reason
    }

    /// Get the usage (available after stream completes).
    pub fn final_usage(&self) -> Option<&Usage> {
        self.usage.as_ref()
    }

    /// Whether the stream has completed (successfully or with error).
    pub fn is_done(&self) -> bool {
        matches!(self.state, StreamState::Complete | StreamState::Error(_))
    }

    /// Total number of completed content blocks.
    pub fn block_count(&self) -> usize {
        self.completed_blocks.len()
    }

    /// Process a single stream event.
    ///
    /// Returns a list of `HandlerEvent`s emitted by processing this event.
    pub fn handle_event(&mut self, event: &StreamEvent) -> Vec<HandlerEvent> {
        let mut emitted = Vec::new();

        match event {
            StreamEvent::Start { .. } => {
                if self.state == StreamState::Idle {
                    self.state = StreamState::ReceivingText;
                }
            }

            StreamEvent::TextDelta { text } => {
                self.state = StreamState::ReceivingText;
                self.current_text.push_str(text);
                emitted.push(HandlerEvent::TextChunk(text.clone()));
            }

            StreamEvent::ToolUseStart { id, name } => {
                // Flush any pending text before starting tool use
                if !self.current_text.is_empty() {
                    let text = std::mem::take(&mut self.current_text);
                    let block = ContentBlock::Text { text: text.clone() };
                    self.completed_blocks.push(block.clone());
                    emitted.push(HandlerEvent::BlockComplete(block));
                }

                self.state = StreamState::ReceivingToolUse;
                self.current_tool_id = id.clone();
                self.current_tool_name = name.clone();
                self.current_tool_json.clear();
                emitted.push(HandlerEvent::ToolUseStarted {
                    id: id.clone(),
                    name: name.clone(),
                });
            }

            StreamEvent::ToolUseDelta { partial_json } => {
                self.current_tool_json.push_str(partial_json);
                emitted.push(HandlerEvent::ToolUseJsonDelta(partial_json.clone()));
            }

            StreamEvent::BlockStop { .. } => {
                if self.state == StreamState::ReceivingToolUse {
                    // Parse the accumulated JSON; fall back to empty object on failure
                    let input: serde_json::Value =
                        serde_json::from_str(&self.current_tool_json)
                            .unwrap_or_else(|_| serde_json::Value::Object(serde_json::Map::new()));

                    let block = ContentBlock::ToolUse {
                        id: std::mem::take(&mut self.current_tool_id),
                        name: std::mem::take(&mut self.current_tool_name),
                        input,
                    };
                    self.completed_blocks.push(block.clone());
                    self.current_tool_json.clear();
                    self.state = StreamState::ReceivingText;
                    emitted.push(HandlerEvent::BlockComplete(block));
                } else if !self.current_text.is_empty() {
                    let text = std::mem::take(&mut self.current_text);
                    let block = ContentBlock::Text { text };
                    self.completed_blocks.push(block.clone());
                    emitted.push(HandlerEvent::BlockComplete(block));
                }
            }

            StreamEvent::MessageStop { stop_reason, usage } => {
                // Flush any remaining text
                if !self.current_text.is_empty() {
                    let text = std::mem::take(&mut self.current_text);
                    let block = ContentBlock::Text { text };
                    self.completed_blocks.push(block.clone());
                    emitted.push(HandlerEvent::BlockComplete(block));
                }

                self.stop_reason = Some(*stop_reason);
                self.usage = Some(usage.clone());
                self.state = StreamState::Complete;
                emitted.push(HandlerEvent::StreamDone {
                    stop_reason: *stop_reason,
                    usage: usage.clone(),
                });
            }

            StreamEvent::Error { error } => {
                self.state = StreamState::Error(error.clone());
                emitted.push(HandlerEvent::StreamError(error.clone()));
            }
        }

        emitted
    }

    /// Consume the handler and return all completed content blocks.
    pub fn into_blocks(mut self) -> Vec<ContentBlock> {
        // Flush any trailing text
        if !self.current_text.is_empty() {
            self.completed_blocks.push(ContentBlock::Text {
                text: self.current_text,
            });
        }
        self.completed_blocks
    }

    /// Reset the handler for reuse with a new stream.
    pub fn reset(&mut self) {
        self.state = StreamState::Idle;
        self.current_text.clear();
        self.current_tool_id.clear();
        self.current_tool_name.clear();
        self.current_tool_json.clear();
        self.completed_blocks.clear();
        self.stop_reason = None;
        self.usage = None;
    }
}

impl Default for StreamHandler {
    fn default() -> Self {
        Self::new()
    }
}

/// SSE (Server-Sent Events) line parser.
///
/// Parses raw SSE text lines into event type + data pairs.
/// Handles multi-line data fields and event type annotations.
#[derive(Debug)]
pub struct SseParser {
    /// Buffer for incomplete lines (when data arrives in chunks).
    buffer: String,
    /// Current event type being assembled.
    current_event_type: Option<String>,
    /// Current data lines being accumulated.
    current_data: Vec<String>,
}

impl SseParser {
    pub fn new() -> Self {
        Self {
            buffer: String::new(),
            current_event_type: None,
            current_data: Vec::new(),
        }
    }

    /// Feed raw bytes/text into the parser. Returns any complete SSE events.
    pub fn feed(&mut self, chunk: &str) -> Vec<SseEvent> {
        self.buffer.push_str(chunk);
        let mut events = Vec::new();

        // Process complete lines
        while let Some(newline_pos) = self.buffer.find('\n') {
            let line = self.buffer[..newline_pos].trim_end_matches('\r').to_string();
            self.buffer = self.buffer[newline_pos + 1..].to_string();

            if line.is_empty() {
                // Empty line = end of event
                if !self.current_data.is_empty() {
                    let data = self.current_data.join("\n");
                    events.push(SseEvent {
                        event_type: self.current_event_type.take()
                            .unwrap_or_else(|| "message".to_string()),
                        data,
                    });
                    self.current_data.clear();
                }
                self.current_event_type = None;
            } else if let Some(rest) = line.strip_prefix("event:") {
                self.current_event_type = Some(rest.trim().to_string());
            } else if let Some(rest) = line.strip_prefix("data:") {
                self.current_data.push(rest.trim_start().to_string());
            } else if line.starts_with(':') {
                // Comment line, ignore
            } else if let Some(rest) = line.strip_prefix("id:") {
                // Event ID, currently not used but parsed
                let _ = rest.trim();
            } else if let Some(rest) = line.strip_prefix("retry:") {
                // Retry interval, currently not used
                let _ = rest.trim();
            }
        }

        events
    }

    /// Reset the parser state.
    pub fn reset(&mut self) {
        self.buffer.clear();
        self.current_event_type = None;
        self.current_data.clear();
    }

    /// Whether the parser has buffered data waiting for more input.
    pub fn has_pending_data(&self) -> bool {
        !self.buffer.is_empty() || !self.current_data.is_empty()
    }
}

impl Default for SseParser {
    fn default() -> Self {
        Self::new()
    }
}

/// A parsed SSE event.
#[derive(Debug, Clone)]
pub struct SseEvent {
    /// The event type (from "event:" field, defaults to "message").
    pub event_type: String,
    /// The event data (from "" field(s)).
    pub data: String,
}

/// Assembles chunked response text into complete responses.
///
/// Handles cases where JSON or text is split across multiple chunks.
#[derive(Debug)]
pub struct ChunkedAssembler {
    /// Buffer for partial content.
    buffer: String,
    /// Running total of bytes received.
    total_bytes: usize,
    /// Number of chunks received.
    chunk_count: usize,
}

impl ChunkedAssembler {
    pub fn new() -> Self {
        Self {
            buffer: String::new(),
            total_bytes: 0,
            chunk_count: 0,
        }
    }

    /// Add a chunk of text. Returns the assembled text if it forms
    /// a complete unit (e.g., complete JSON).
    pub fn add_chunk(&mut self, chunk: &str) -> Option<String> {
        self.buffer.push_str(chunk);
        self.total_bytes += chunk.len();
        self.chunk_count += 1;

        // Check if buffer contains complete JSON
        if self.is_complete_json() {
            let result = std::mem::take(&mut self.buffer);
            return Some(result);
        }

        None
    }

    /// Force flush the buffer, returning whatever is accumulated.
    pub fn flush(&mut self) -> String {
        std::mem::take(&mut self.buffer)
    }

    /// Check if the current buffer is valid complete JSON.
    fn is_complete_json(&self) -> bool {
        let trimmed = self.buffer.trim();
        if trimmed.is_empty() {
            return false;
        }
        serde_json::from_str::<serde_json::Value>(trimmed).is_ok()
    }

    /// Get statistics about the assembly.
    pub fn stats(&self) -> AssemblerStats {
        AssemblerStats {
            total_bytes: self.total_bytes,
            chunk_count: self.chunk_count,
            buffer_size: self.buffer.len(),
        }
    }

    /// Reset the assembler.
    pub fn reset(&mut self) {
        self.buffer.clear();
        self.total_bytes = 0;
        self.chunk_count = 0;
    }
}

impl Default for ChunkedAssembler {
    fn default() -> Self {
        Self::new()
    }
}

/// Statistics from the chunked assembler.
#[derive(Debug, Clone)]
pub struct AssemblerStats {
    pub total_bytes: usize,
    pub chunk_count: usize,
    pub buffer_size: usize,
}

/// Progress callback system for streaming responses.
///
/// Allows registering callbacks that are invoked at various stages
/// of stream processing: on text, on tool use, on completion, on error.
pub struct ProgressCallbackSystem {
    /// Callbacks invoked on each text chunk.
    on_text: Vec<Box<dyn Fn(&str) + Send>>,
    /// Callbacks invoked when a tool use starts.
    on_tool_start: Vec<Box<dyn Fn(&str, &str) + Send>>,
    /// Callbacks invoked when the stream completes.
    on_complete: Vec<Box<dyn Fn(StopReason) + Send>>,
    /// Callbacks invoked on error.
    on_error: Vec<Box<dyn Fn(&str) + Send>>,
    /// Whether callbacks are currently enabled.
    enabled: bool,
}

impl ProgressCallbackSystem {
    pub fn new() -> Self {
        Self {
            on_text: Vec::new(),
            on_tool_start: Vec::new(),
            on_complete: Vec::new(),
            on_error: Vec::new(),
            enabled: true,
        }
    }

    /// Register a callback for text chunks.
    pub fn on_text(&mut self, callback: impl Fn(&str) + Send + 'static) {
        self.on_text.push(Box::new(callback));
    }

    /// Register a callback for tool use starts.
    pub fn on_tool_start(&mut self, callback: impl Fn(&str, &str) + Send + 'static) {
        self.on_tool_start.push(Box::new(callback));
    }

    /// Register a callback for stream completion.
    pub fn on_complete(&mut self, callback: impl Fn(StopReason) + Send + 'static) {
        self.on_complete.push(Box::new(callback));
    }

    /// Register a callback for errors.
    pub fn on_error(&mut self, callback: impl Fn(&str) + Send + 'static) {
        self.on_error.push(Box::new(callback));
    }

    /// Process a handler event through the callback system.
    pub fn process_event(&self, event: &HandlerEvent) {
        if !self.enabled {
            return;
        }

        match event {
            HandlerEvent::TextChunk(text) => {
                for cb in &self.on_text {
                    cb(text);
                }
            }
            HandlerEvent::ToolUseStarted { id, name } => {
                for cb in &self.on_tool_start {
                    cb(id, name);
                }
            }
            HandlerEvent::StreamDone { stop_reason, .. } => {
                for cb in &self.on_complete {
                    cb(*stop_reason);
                }
            }
            HandlerEvent::StreamError(err) => {
                for cb in &self.on_error {
                    cb(err);
                }
            }
            _ => {}
        }
    }

    /// Enable or disable all callbacks.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Whether callbacks are enabled.
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }
}

impl Default for ProgressCallbackSystem {
    fn default() -> Self {
        Self::new()
    }
}

/// Cancellation support for streaming responses.
#[derive(Debug, Clone)]
pub struct CancellationState {
    /// Whether cancellation has been requested.
    cancelled: bool,
    /// Reason for cancellation (if any).
    reason: Option<String>,
    /// Content blocks completed before cancellation.
    partial_blocks: Vec<ContentBlock>,
}

impl CancellationState {
    pub fn new() -> Self {
        Self {
            cancelled: false,
            reason: None,
            partial_blocks: Vec::new(),
        }
    }

    /// Request cancellation with an optional reason.
    pub fn cancel(&mut self, reason: Option<String>) {
        self.cancelled = true;
        self.reason = reason;
    }

    /// Check if cancellation has been requested.
    pub fn is_cancelled(&self) -> bool {
        self.cancelled
    }

    /// Get the cancellation reason.
    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }

    /// Save partial blocks from a cancelled stream.
    pub fn save_partial(&mut self, blocks: Vec<ContentBlock>) {
        self.partial_blocks = blocks;
    }

    /// Get the partial blocks saved before cancellation.
    pub fn partial_blocks(&self) -> &[ContentBlock] {
        &self.partial_blocks
    }

    /// Reset the cancellation state.
    pub fn reset(&mut self) {
        self.cancelled = false;
        self.reason = None;
        self.partial_blocks.clear();
    }
}

impl Default for CancellationState {
    fn default() -> Self {
        Self::new()
    }
}

/// Backpressure controller for streaming responses.
///
/// Tracks the rate of incoming events and can signal when
/// the consumer is falling behind.
#[derive(Debug, Clone)]
pub struct BackpressureController {
    /// Maximum events per second before signaling backpressure.
    max_events_per_sec: f64,
    /// Events received in the current window.
    events_in_window: u64,
    /// Start of the current measurement window.
    window_start: std::time::Instant,
    /// Window duration for rate calculation.
    window_duration: std::time::Duration,
    /// Whether backpressure is currently active.
    backpressure_active: bool,
    /// Total events processed.
    total_events: u64,
}

impl BackpressureController {
    pub fn new(max_events_per_sec: f64) -> Self {
        Self {
            max_events_per_sec,
            events_in_window: 0,
            window_start: std::time::Instant::now(),
            window_duration: std::time::Duration::from_secs(1),
            backpressure_active: false,
            total_events: 0,
        }
    }

    /// Record an incoming event. Returns true if backpressure should be applied.
    pub fn record_event(&mut self) -> bool {
        self.total_events += 1;
        self.events_in_window += 1;

        let elapsed = self.window_start.elapsed();
        if elapsed >= self.window_duration {
            // Check rate and reset window
            let rate = self.events_in_window as f64 / elapsed.as_secs_f64();
            self.backpressure_active = rate > self.max_events_per_sec;
            self.events_in_window = 0;
            self.window_start = std::time::Instant::now();
        }

        self.backpressure_active
    }

    /// Whether backpressure is currently signaled.
    pub fn is_backpressured(&self) -> bool {
        self.backpressure_active
    }

    /// Get the current event rate (events per second).
    pub fn current_rate(&self) -> f64 {
        let elapsed = self.window_start.elapsed().as_secs_f64();
        if elapsed > 0.0 {
            self.events_in_window as f64 / elapsed
        } else {
            0.0
        }
    }

    /// Total events processed.
    pub fn total_events(&self) -> u64 {
        self.total_events
    }

    /// Reset the controller.
    pub fn reset(&mut self) {
        self.events_in_window = 0;
        self.window_start = std::time::Instant::now();
        self.backpressure_active = false;
        self.total_events = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::types::Usage;

    fn make_usage() -> Usage {
        Usage {
            input_tokens: 100,
            output_tokens: 50,
            cache_creation_input_tokens: 0,
            cache_read_input_tokens: 0,
        }
    }

    #[test]
    fn test_initial_state_is_idle() {
        let handler = StreamHandler::new();
        assert_eq!(*handler.state(), StreamState::Idle);
        assert!(!handler.is_done());
        assert_eq!(handler.block_count(), 0);
        assert!(handler.completed_blocks().is_empty());
        assert!(handler.stop_reason().is_none());
        assert!(handler.final_usage().is_none());
    }

    #[test]
    fn test_text_delta_accumulation() {
        let mut handler = StreamHandler::new();
        handler.handle_event(&StreamEvent::Start {
            message_id: "msg_1".into(),
            model: "test".into(),
        });
        assert_eq!(*handler.state(), StreamState::ReceivingText);

        let events = handler.handle_event(&StreamEvent::TextDelta {
            text: "Hello".into(),
        });
        assert_eq!(events.len(), 1);
        assert!(matches!(&events[0], HandlerEvent::TextChunk(t) if t == "Hello"));

        handler.handle_event(&StreamEvent::TextDelta {
            text: ", world!".into(),
        });
        assert_eq!(handler.current_text(), "Hello, world!");

        // BlockStop flushes text
        let events = handler.handle_event(&StreamEvent::BlockStop { index: 0 });
        assert_eq!(events.len(), 1);
        assert!(matches!(&events[0], HandlerEvent::BlockComplete(ContentBlock::Text { text }) if text == "Hello, world!"));
        assert_eq!(handler.block_count(), 1);
        assert!(handler.current_text().is_empty());
    }

    #[test]
    fn test_tool_use_handling() {
        let mut handler = StreamHandler::new();
        handler.handle_event(&StreamEvent::Start {
            message_id: "msg_1".into(),
            model: "test".into(),
        });

        // Some text first
        handler.handle_event(&StreamEvent::TextDelta {
            text: "Let me check.".into(),
        });

        // Tool use start flushes text
        let events = handler.handle_event(&StreamEvent::ToolUseStart {
            id: "tool_1".into(),
            name: "Read".into(),
        });
        // Should emit BlockComplete for text + ToolUseStarted
        assert_eq!(events.len(), 2);
        assert!(matches!(&events[0], HandlerEvent::BlockComplete(ContentBlock::Text { .. })));
        assert!(matches!(&events[1], HandlerEvent::ToolUseStarted { name, .. } if name == "Read"));
        assert_eq!(*handler.state(), StreamState::ReceivingToolUse);

        // Tool JSON deltas
        handler.handle_event(&StreamEvent::ToolUseDelta {
            partial_json: "{\"file_path\":".into(),
        });
        handler.handle_event(&StreamEvent::ToolUseDelta {
            partial_json: "\"/tmp/test.rs\"}".into(),
        });
        assert_eq!(
            handler.current_tool_json(),
            "{\"file_path\":\"/tmp/test.rs\"}"
        );

        // BlockStop assembles tool use
        let events = handler.handle_event(&StreamEvent::BlockStop { index: 1 });
        assert_eq!(events.len(), 1);
        assert!(
            matches!(&events[0], HandlerEvent::BlockComplete(ContentBlock::ToolUse { name, .. }) if name == "Read")
        );
        assert_eq!(handler.block_count(), 2); // text + tool_use
    }

    #[test]
    fn test_tool_use_invalid_json_fallback() {
        let mut handler = StreamHandler::new();
        handler.handle_event(&StreamEvent::Start {
            message_id: "msg_1".into(),
            model: "test".into(),
        });
        handler.handle_event(&StreamEvent::ToolUseStart {
            id: "t1".into(),
            name: "Bash".into(),
        });
        handler.handle_event(&StreamEvent::ToolUseDelta {
            partial_json: "{invalid!!!".into(),
        });
        let events = handler.handle_event(&StreamEvent::BlockStop { index: 0 });
        assert_eq!(events.len(), 1);
        // Should fall back to empty object
        if let HandlerEvent::BlockComplete(ContentBlock::ToolUse { input, .. }) = &events[0] {
            assert!(input.is_object());
            assert_eq!(input.as_object().unwrap().len(), 0);
        } else {
            panic!("Expected ToolUse block");
        }
    }

    #[test]
    fn test_message_stop_completes_stream() {
        let mut handler = StreamHandler::new();
        handler.handle_event(&StreamEvent::Start {
            message_id: "msg_1".into(),
            model: "test".into(),
        });
        handler.handle_event(&StreamEvent::TextDelta {
            text: "Done".into(),
        });
        let events = handler.handle_event(&StreamEvent::MessageStop {
            stop_reason: StopReason::EndTurn,
            usage: make_usage(),
        });

        // Should emit BlockComplete for text + StreamDone
        assert_eq!(events.len(), 2);
        assert!(handler.is_done());
        assert_eq!(*handler.state(), StreamState::Complete);
        assert_eq!(handler.stop_reason(), Some(StopReason::EndTurn));
        assert_eq!(handler.final_usage().unwrap().input_tokens, 100);
    }

    #[test]
    fn test_error_event() {
        let mut handler = StreamHandler::new();
        let events = handler.handle_event(&StreamEvent::Error {
            error: "server overloaded".into(),
        });
        assert_eq!(events.len(), 1);
        assert!(matches!(&events[0], HandlerEvent::StreamError(e) if e == "server overloaded"));
        assert!(handler.is_done());
        assert_eq!(
            *handler.state(),
            StreamState::Error("server overloaded".into())
        );
    }

    #[test]
    fn test_reset() {
        let mut handler = StreamHandler::new();
        handler.handle_event(&StreamEvent::Start {
            message_id: "msg_1".into(),
            model: "test".into(),
        });
        handler.handle_event(&StreamEvent::TextDelta {
            text: "text".into(),
        });
        handler.handle_event(&StreamEvent::BlockStop { index: 0 });
        assert_eq!(handler.block_count(), 1);

        handler.reset();
        assert_eq!(*handler.state(), StreamState::Idle);
        assert_eq!(handler.block_count(), 0);
        assert!(handler.current_text().is_empty());
        assert!(handler.stop_reason().is_none());
    }

    #[test]
    fn test_into_blocks_flushes_trailing_text() {
        let mut handler = StreamHandler::new();
        handler.handle_event(&StreamEvent::TextDelta {
            text: "trailing".into(),
        });
        // No BlockStop — text is still in accumulator
        let blocks = handler.into_blocks();
        assert_eq!(blocks.len(), 1);
        assert!(matches!(&blocks[0], ContentBlock::Text { text } if text == "trailing"));
    }

    #[test]
    fn test_default_trait() {
        let handler = StreamHandler::default();
        assert_eq!(*handler.state(), StreamState::Idle);
    }

    #[test]
    fn test_multiple_text_blocks() {
        let mut handler = StreamHandler::new();
        handler.handle_event(&StreamEvent::TextDelta {
            text: "first".into(),
        });
        handler.handle_event(&StreamEvent::BlockStop { index: 0 });
        handler.handle_event(&StreamEvent::TextDelta {
            text: "second".into(),
        });
        handler.handle_event(&StreamEvent::BlockStop { index: 1 });
        assert_eq!(handler.block_count(), 2);
    }

    // ── New tests: SSE Parser ──

    #[test]
    fn test_sse_parser_simple_event() {
        let mut parser = SseParser::new();
        let events = parser.feed("event: message_start\ndata: {\"type\":\"message_start\"}\n\n");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, "message_start");
        assert!(events[0].data.contains("message_start"));
    }

    #[test]
    fn test_sse_parser_multiple_events() {
        let mut parser = SseParser::new();
        let input = "event: delta\ndata: {\"text\":\"hello\"}\n\nevent: delta\ndata: {\"text\":\"world\"}\n\n";
        let events = parser.feed(input);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].event_type, "delta");
        assert_eq!(events[1].event_type, "delta");
    }

    #[test]
    fn test_sse_parser_chunked_input() {
        let mut parser = SseParser::new();
        // First chunk: incomplete
        let events1 = parser.feed("event: delta\nda");
        assert_eq!(events1.len(), 0);
        assert!(parser.has_pending_data());

        // Second chunk: completes the event
        let events2 = parser.feed("ta: {\"text\":\"hi\"}\n\n");
        assert_eq!(events2.len(), 1);
        assert_eq!(events2[0].data, "{\"text\":\"hi\"}");
    }

    #[test]
    fn test_sse_parser_comment_lines_ignored() {
        let mut parser = SseParser::new();
        let events = parser.feed(": this is a comment\ndata: actual data\n\n");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].data, "actual data");
    }

    #[test]
    fn test_sse_parser_multi_line_data() {
        let mut parser = SseParser::new();
        let events = parser.feed("data: line1\ndata: line2\ndata: line3\n\n");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].data, "line1\nline2\nline3");
    }

    #[test]
    fn test_sse_parser_default_event_type() {
        let mut parser = SseParser::new();
        let events = parser.feed("data: just data\n\n");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, "message"); // default
    }

    #[test]
    fn test_sse_parser_reset() {
        let mut parser = SseParser::new();
        parser.feed("event: delta\n partial");
        assert!(parser.has_pending_data());
        parser.reset();
        assert!(!parser.has_pending_data());
    }

    // ── New tests: Chunked Assembler ──

    #[test]
    fn test_chunked_assembler_complete_json() {
        let mut assembler = ChunkedAssembler::new();
        assert!(assembler.add_chunk("{\"key\"").is_none());
        let result = assembler.add_chunk(": \"value\"}");
        assert!(result.is_some());
        assert_eq!(result.unwrap(), "{\"key\": \"value\"}");
    }

    #[test]
    fn test_chunked_assembler_non_json() {
        let mut assembler = ChunkedAssembler::new();
        assembler.add_chunk("this is not json");
        let flushed = assembler.flush();
        assert_eq!(flushed, "this is not json");
    }

    #[test]
    fn test_chunked_assembler_stats() {
        let mut assembler = ChunkedAssembler::new();
        assembler.add_chunk("hello");
        assembler.add_chunk(" world");
        let stats = assembler.stats();
        assert_eq!(stats.chunk_count, 2);
        assert_eq!(stats.total_bytes, 11);
        assert_eq!(stats.buffer_size, 11);
    }

    #[test]
    fn test_chunked_assembler_reset() {
        let mut assembler = ChunkedAssembler::new();
        assembler.add_chunk("data");
        assembler.reset();
        let stats = assembler.stats();
        assert_eq!(stats.total_bytes, 0);
        assert_eq!(stats.chunk_count, 0);
        assert_eq!(stats.buffer_size, 0);
    }

    // ── New tests: Progress Callback System ──

    #[test]
    fn test_progress_callback_text() {
        use std::sync::{Arc, Mutex};
        let collected = Arc::new(Mutex::new(Vec::new()));
        let collected_clone = collected.clone();

        let mut system = ProgressCallbackSystem::new();
        system.on_text(move |text| {
            collected_clone.lock().unwrap().push(text.to_string());
        });

        system.process_event(&HandlerEvent::TextChunk("hello".into()));
        system.process_event(&HandlerEvent::TextChunk(" world".into()));

        let texts = collected.lock().unwrap();
        assert_eq!(texts.len(), 2);
        assert_eq!(texts[0], "hello");
        assert_eq!(texts[1], " world");
    }

    #[test]
    fn test_progress_callback_disabled() {
        use std::sync::{Arc, Mutex};
        let collected = Arc::new(Mutex::new(Vec::new()));
        let collected_clone = collected.clone();

        let mut system = ProgressCallbackSystem::new();
        system.on_text(move |text| {
            collected_clone.lock().unwrap().push(text.to_string());
        });
        system.set_enabled(false);

        system.process_event(&HandlerEvent::TextChunk("ignored".into()));
        assert!(collected.lock().unwrap().is_empty());
    }

    #[test]
    fn test_progress_callback_tool_start() {
        use std::sync::{Arc, Mutex};
        let tools = Arc::new(Mutex::new(Vec::new()));
        let tools_clone = tools.clone();

        let mut system = ProgressCallbackSystem::new();
        system.on_tool_start(move |id, name| {
            tools_clone.lock().unwrap().push(format!("{}/{}", id, name));
        });

        system.process_event(&HandlerEvent::ToolUseStarted {
            id: "t1".into(),
            name: "Bash".into(),
        });

        let tool_list = tools.lock().unwrap();
        assert_eq!(tool_list.len(), 1);
        assert_eq!(tool_list[0], "t1/Bash");
    }

    #[test]
    fn test_progress_callback_enabled_toggle() {
        let mut system = ProgressCallbackSystem::new();
        assert!(system.is_enabled());
        system.set_enabled(false);
        assert!(!system.is_enabled());
        system.set_enabled(true);
        assert!(system.is_enabled());
    }

    // ── New tests: Cancellation State ──

    #[test]
    fn test_cancellation_state_new() {
        let state = CancellationState::new();
        assert!(!state.is_cancelled());
        assert!(state.reason().is_none());
        assert!(state.partial_blocks().is_empty());
    }

    #[test]
    fn test_cancellation_state_cancel() {
        let mut state = CancellationState::new();
        state.cancel(Some("user requested".to_string()));
        assert!(state.is_cancelled());
        assert_eq!(state.reason(), Some("user requested"));
    }

    #[test]
    fn test_cancellation_state_cancel_no_reason() {
        let mut state = CancellationState::new();
        state.cancel(None);
        assert!(state.is_cancelled());
        assert!(state.reason().is_none());
    }

    #[test]
    fn test_cancellation_save_partial() {
        let mut state = CancellationState::new();
        let blocks = vec![
            ContentBlock::Text { text: "partial response".into() },
        ];
        state.save_partial(blocks);
        assert_eq!(state.partial_blocks().len(), 1);
    }

    #[test]
    fn test_cancellation_reset() {
        let mut state = CancellationState::new();
        state.cancel(Some("reason".to_string()));
        state.save_partial(vec![ContentBlock::Text { text: "x".into() }]);

        state.reset();
        assert!(!state.is_cancelled());
        assert!(state.reason().is_none());
        assert!(state.partial_blocks().is_empty());
    }

    // ── New tests: Backpressure Controller ──

    #[test]
    fn test_backpressure_new() {
        let controller = BackpressureController::new(100.0);
        assert!(!controller.is_backpressured());
        assert_eq!(controller.total_events(), 0);
    }

    #[test]
    fn test_backpressure_record_events() {
        let mut controller = BackpressureController::new(1000.0);
        for _ in 0..10 {
            controller.record_event();
        }
        assert_eq!(controller.total_events(), 10);
        assert!(controller.current_rate() > 0.0);
    }

    #[test]
    fn test_backpressure_reset() {
        let mut controller = BackpressureController::new(100.0);
        controller.record_event();
        controller.record_event();
        controller.reset();
        assert_eq!(controller.total_events(), 0);
        assert!(!controller.is_backpressured());
    }
}
