//! Structured output module
//!
//! JSON Lines output for piping SmartCode events to external tools.
//! Supports writing to stdout or a file, with event filtering,
//! batch emission, and stream management. Implements a comprehensive
//! event protocol covering assistant messages, tool use/results,
//! errors, cost updates, and session lifecycle.

use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::Path;

// ---------------------------------------------------------------------------
// Event types
// ---------------------------------------------------------------------------

/// Structured output event
///
/// Represents all event types produced during a SmartCode session.
/// Uses `#[serde(tag = "type")]` so JSON contains a type discriminator.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type")]
pub enum OutputEvent {
    /// Text delta: a chunk of LLM text output
    #[serde(rename = "text_delta")]
    TextDelta { text: String },

    /// Tool start: beginning execution of a tool
    #[serde(rename = "tool_start")]
    ToolStart { name: String, id: String },

    /// Tool result: tool execution completed
    #[serde(rename = "tool_result")]
    ToolResult {
        id: String,
        output: String,
        is_error: bool,
    },

    /// Error event
    #[serde(rename = "error")]
    Error {
        message: String,
        error_id: Option<String>,
    },

    /// Cost update
    #[serde(rename = "cost_update")]
    CostUpdate { total_usd: f64, model: String },

    /// Session end
    #[serde(rename = "session_end")]
    SessionEnd {
        total_cost_usd: f64,
        total_input_tokens: u64,
        total_output_tokens: u64,
    },

    /// System message
    #[serde(rename = "system")]
    System { message: String },

    /// Tool call with input parameters
    #[serde(rename = "tool_call")]
    ToolCall {
        id: String,
        name: String,
        input: serde_json::Value,
    },

    /// Progress indicator
    #[serde(rename = "progress")]
    Progress {
        message: String,
        percentage: Option<f64>,
    },

    /// Assistant message: a complete (non-streaming) assistant turn
    #[serde(rename = "assistant_message")]
    AssistantMessage {
        content: String,
        /// Model used for this message.
        model: Option<String>,
        /// Stop reason (end_turn, max_tokens, tool_use, etc.)
        stop_reason: Option<String>,
    },

    /// Tool use: assistant requested a tool (before execution)
    #[serde(rename = "tool_use")]
    ToolUse {
        id: String,
        name: String,
        input: serde_json::Value,
    },

    /// Status change event
    #[serde(rename = "status")]
    Status {
        /// Status name (e.g. "thinking", "idle", "tool_running")
        status: String,
        /// Optional detail message
        detail: Option<String>,
    },

    /// Turn start: beginning of a new conversational turn
    #[serde(rename = "turn_start")]
    TurnStart {
        turn_number: u32,
        role: String,
    },

    /// Turn end: end of a conversational turn
    #[serde(rename = "turn_end")]
    TurnEnd {
        turn_number: u32,
        role: String,
        input_tokens: u64,
        output_tokens: u64,
    },

    /// Heartbeat: keep-alive for long-running operations
    #[serde(rename = "heartbeat")]
    Heartbeat {
        /// Milliseconds since session start
        elapsed_ms: u64,
    },
}

impl OutputEvent {
    /// Create a text delta event.
    pub fn text_delta(text: impl Into<String>) -> Self {
        Self::TextDelta { text: text.into() }
    }

    /// Create an error event.
    pub fn error(message: impl Into<String>) -> Self {
        Self::Error {
            message: message.into(),
            error_id: None,
        }
    }

    /// Create an error event with an error ID.
    pub fn error_with_id(message: impl Into<String>, error_id: impl Into<String>) -> Self {
        Self::Error {
            message: message.into(),
            error_id: Some(error_id.into()),
        }
    }

    /// Create a system message event.
    pub fn system(message: impl Into<String>) -> Self {
        Self::System {
            message: message.into(),
        }
    }

    /// Create a cost update event.
    pub fn cost_update(total_usd: f64, model: impl Into<String>) -> Self {
        Self::CostUpdate {
            total_usd,
            model: model.into(),
        }
    }

    /// Create a session end event.
    pub fn session_end(
        total_cost_usd: f64,
        total_input_tokens: u64,
        total_output_tokens: u64,
    ) -> Self {
        Self::SessionEnd {
            total_cost_usd,
            total_input_tokens,
            total_output_tokens,
        }
    }

    /// Create a tool call event.
    pub fn tool_call(
        id: impl Into<String>,
        name: impl Into<String>,
        input: serde_json::Value,
    ) -> Self {
        Self::ToolCall {
            id: id.into(),
            name: name.into(),
            input,
        }
    }

    /// Create a progress event.
    pub fn progress(message: impl Into<String>, percentage: Option<f64>) -> Self {
        Self::Progress {
            message: message.into(),
            percentage,
        }
    }

    /// Create an assistant message event.
    pub fn assistant_message(
        content: impl Into<String>,
        model: Option<String>,
        stop_reason: Option<String>,
    ) -> Self {
        Self::AssistantMessage {
            content: content.into(),
            model,
            stop_reason,
        }
    }

    /// Create a tool use event (assistant requesting tool execution).
    pub fn tool_use(
        id: impl Into<String>,
        name: impl Into<String>,
        input: serde_json::Value,
    ) -> Self {
        Self::ToolUse {
            id: id.into(),
            name: name.into(),
            input,
        }
    }

    /// Create a tool result event.
    pub fn tool_result(
        id: impl Into<String>,
        output: impl Into<String>,
        is_error: bool,
    ) -> Self {
        Self::ToolResult {
            id: id.into(),
            output: output.into(),
            is_error,
        }
    }

    /// Create a status event.
    pub fn status(status: impl Into<String>, detail: Option<String>) -> Self {
        Self::Status {
            status: status.into(),
            detail,
        }
    }

    /// Create a turn start event.
    pub fn turn_start(turn_number: u32, role: impl Into<String>) -> Self {
        Self::TurnStart {
            turn_number,
            role: role.into(),
        }
    }

    /// Create a turn end event.
    pub fn turn_end(
        turn_number: u32,
        role: impl Into<String>,
        input_tokens: u64,
        output_tokens: u64,
    ) -> Self {
        Self::TurnEnd {
            turn_number,
            role: role.into(),
            input_tokens,
            output_tokens,
        }
    }

    /// Create a heartbeat event.
    pub fn heartbeat(elapsed_ms: u64) -> Self {
        Self::Heartbeat { elapsed_ms }
    }

    /// Get the event type name as a string.
    pub fn event_type(&self) -> &'static str {
        match self {
            Self::TextDelta { .. } => "text_delta",
            Self::ToolStart { .. } => "tool_start",
            Self::ToolResult { .. } => "tool_result",
            Self::Error { .. } => "error",
            Self::CostUpdate { .. } => "cost_update",
            Self::SessionEnd { .. } => "session_end",
            Self::System { .. } => "system",
            Self::ToolCall { .. } => "tool_call",
            Self::Progress { .. } => "progress",
            Self::AssistantMessage { .. } => "assistant_message",
            Self::ToolUse { .. } => "tool_use",
            Self::Status { .. } => "status",
            Self::TurnStart { .. } => "turn_start",
            Self::TurnEnd { .. } => "turn_end",
            Self::Heartbeat { .. } => "heartbeat",
        }
    }

    /// Whether this event represents an error condition.
    pub fn is_error(&self) -> bool {
        matches!(self, Self::Error { .. })
    }

    /// Whether this event is a lifecycle event (turn/session boundaries).
    pub fn is_lifecycle(&self) -> bool {
        matches!(
            self,
            Self::TurnStart { .. }
                | Self::TurnEnd { .. }
                | Self::SessionEnd { .. }
                | Self::Status { .. }
        )
    }

    /// Whether this event carries content (text or tool output).
    pub fn is_content(&self) -> bool {
        matches!(
            self,
            Self::TextDelta { .. }
                | Self::AssistantMessage { .. }
                | Self::ToolResult { .. }
        )
    }
}

// ---------------------------------------------------------------------------
// Event filter
// ---------------------------------------------------------------------------

/// Event filter configuration for structured output.
#[derive(Debug, Clone)]
pub struct EventFilter {
    /// Event types to include (empty = include all).
    include_types: Vec<String>,
    /// Event types to exclude.
    exclude_types: Vec<String>,
}

impl EventFilter {
    /// Create a filter that passes all events.
    pub fn all() -> Self {
        Self {
            include_types: Vec::new(),
            exclude_types: Vec::new(),
        }
    }

    /// Create a filter that only passes the given event types.
    pub fn only(types: Vec<String>) -> Self {
        Self {
            include_types: types,
            exclude_types: Vec::new(),
        }
    }

    /// Create a filter that excludes the given event types.
    pub fn excluding(types: Vec<String>) -> Self {
        Self {
            include_types: Vec::new(),
            exclude_types: types,
        }
    }

    /// Create a filter for content events only.
    pub fn content_only() -> Self {
        Self::only(vec![
            "text_delta".into(),
            "assistant_message".into(),
            "tool_result".into(),
        ])
    }

    /// Create a filter excluding noisy events like heartbeats and progress.
    pub fn no_noise() -> Self {
        Self::excluding(vec![
            "heartbeat".into(),
            "progress".into(),
        ])
    }

    /// Parse a filter spec string. Format: "+type1,+type2,-type3" or "type1,type2".
    /// Leading '+' means include, '-' means exclude. Without prefix, treated as include.
    pub fn parse(spec: &str) -> Self {
        let mut include = Vec::new();
        let mut exclude = Vec::new();
        for part in spec.split(',') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            if let Some(name) = part.strip_prefix('-') {
                exclude.push(name.to_string());
            } else if let Some(name) = part.strip_prefix('+') {
                include.push(name.to_string());
            } else {
                include.push(part.to_string());
            }
        }
        if include.is_empty() && !exclude.is_empty() {
            Self::excluding(exclude)
        } else if !include.is_empty() {
            Self {
                include_types: include,
                exclude_types: exclude,
            }
        } else {
            Self::all()
        }
    }

    /// Check whether an event passes this filter.
    pub fn matches(&self, event: &OutputEvent) -> bool {
        let event_type = event.event_type().to_string();
        if !self.include_types.is_empty() && !self.include_types.contains(&event_type) {
            return false;
        }
        if self.exclude_types.contains(&event_type) {
            return false;
        }
        true
    }

    /// Number of include rules.
    pub fn include_count(&self) -> usize {
        self.include_types.len()
    }

    /// Number of exclude rules.
    pub fn exclude_count(&self) -> usize {
        self.exclude_types.len()
    }
}

impl Default for EventFilter {
    fn default() -> Self {
        Self::all()
    }
}

// ---------------------------------------------------------------------------
// Event stream statistics
// ---------------------------------------------------------------------------

/// Statistics about events emitted through a stream.
#[derive(Debug, Clone, Default)]
pub struct StreamStats {
    /// Number of events emitted.
    pub events_emitted: u64,
    /// Number of events filtered out.
    pub events_filtered: u64,
    /// Number of errors encountered during emission.
    pub emit_errors: u64,
    /// Count by event type.
    pub type_counts: std::collections::HashMap<String, u64>,
    /// Total bytes written.
    pub bytes_written: u64,
}

impl StreamStats {
    /// Record that an event was emitted.
    pub fn record_emit(&mut self, event_type: &str, bytes: u64) {
        self.events_emitted += 1;
        self.bytes_written += bytes;
        *self.type_counts.entry(event_type.to_string()).or_insert(0) += 1;
    }

    /// Record that an event was filtered out.
    pub fn record_filtered(&mut self) {
        self.events_filtered += 1;
    }

    /// Record an emission error.
    pub fn record_error(&mut self) {
        self.emit_errors += 1;
    }

    /// Format statistics for display.
    pub fn format_summary(&self) -> String {
        let mut lines = Vec::new();
        lines.push(format!(
            "Stream stats: {} emitted, {} filtered, {} errors, {} bytes",
            self.events_emitted,
            self.events_filtered,
            self.emit_errors,
            self.bytes_written,
        ));
        if !self.type_counts.is_empty() {
            let mut types: Vec<(&String, &u64)> = self.type_counts.iter().collect();
            types.sort_by(|a, b| b.1.cmp(a.1));
            let breakdown: Vec<String> = types
                .iter()
                .map(|(k, v)| format!("{}:{}", k, v))
                .collect();
            lines.push(format!("  By type: {}", breakdown.join(", ")));
        }
        lines.join("\n")
    }
}

// ---------------------------------------------------------------------------
// Structured output writer
// ---------------------------------------------------------------------------

/// Structured output writer
///
/// Emits events as JSON Lines to stdout or a file, with optional
/// event filtering and stream statistics.
pub struct StructuredOutput {
    writer: Box<dyn Write + Send>,
    filter: EventFilter,
    stats: StreamStats,
    /// Whether to include a timestamp field in each event.
    include_timestamps: bool,
    /// Session ID to include in events, if set.
    session_id: Option<String>,
}

impl StructuredOutput {
    /// Create a writer that outputs to stdout.
    pub fn stdout() -> Self {
        Self {
            writer: Box::new(std::io::stdout()),
            filter: EventFilter::all(),
            stats: StreamStats::default(),
            include_timestamps: false,
            session_id: None,
        }
    }

    /// Create a writer that outputs to stderr.
    pub fn stderr() -> Self {
        Self {
            writer: Box::new(std::io::stderr()),
            filter: EventFilter::all(),
            stats: StreamStats::default(),
            include_timestamps: false,
            session_id: None,
        }
    }

    /// Create a writer that outputs to a file.
    pub fn to_file(path: &Path) -> anyhow::Result<Self> {
        let file = std::fs::File::create(path)?;
        let writer = std::io::BufWriter::new(file);
        Ok(Self {
            writer: Box::new(writer),
            filter: EventFilter::all(),
            stats: StreamStats::default(),
            include_timestamps: false,
            session_id: None,
        })
    }

    /// Create a writer that outputs to an in-memory buffer.
    pub fn to_buffer(buf: Vec<u8>) -> Self {
        Self {
            writer: Box::new(buf),
            filter: EventFilter::all(),
            stats: StreamStats::default(),
            include_timestamps: false,
            session_id: None,
        }
    }

    /// Set the event filter.
    pub fn with_filter(mut self, filter: EventFilter) -> Self {
        self.filter = filter;
        self
    }

    /// Enable timestamp inclusion in events.
    pub fn with_timestamps(mut self) -> Self {
        self.include_timestamps = true;
        self
    }

    /// Set the session ID.
    pub fn with_session_id(mut self, id: impl Into<String>) -> Self {
        self.session_id = Some(id.into());
        self
    }

    /// Emit a single event (one JSON line).
    pub fn emit(&mut self, event: &OutputEvent) -> anyhow::Result<()> {
        if !self.filter.matches(event) {
            self.stats.record_filtered();
            return Ok(());
        }

        let json = if self.include_timestamps || self.session_id.is_some() {
            // Serialize to Value, add extra fields, then re-serialize
            let mut value = serde_json::to_value(event)?;
            if let Some(obj) = value.as_object_mut() {
                if self.include_timestamps {
                    let ts = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis() as u64;
                    obj.insert("timestamp_ms".to_string(), serde_json::json!(ts));
                }
                if let Some(ref sid) = self.session_id {
                    obj.insert("session_id".to_string(), serde_json::json!(sid));
                }
            }
            serde_json::to_string(&value)?
        } else {
            serde_json::to_string(event)?
        };

        let bytes = json.len() as u64 + 1; // +1 for newline
        match writeln!(self.writer, "{}", json) {
            Ok(_) => {
                self.stats.record_emit(event.event_type(), bytes);
                Ok(())
            }
            Err(e) => {
                self.stats.record_error();
                Err(e.into())
            }
        }
    }

    /// Emit multiple events in batch, then flush.
    pub fn emit_batch(&mut self, events: &[OutputEvent]) -> anyhow::Result<()> {
        for event in events {
            self.emit(event)?;
        }
        self.flush()?;
        Ok(())
    }

    /// Flush the writer buffer.
    pub fn flush(&mut self) -> anyhow::Result<()> {
        self.writer.flush()?;
        Ok(())
    }

    /// Number of events emitted so far.
    pub fn events_emitted(&self) -> u64 {
        self.stats.events_emitted
    }

    /// Get the stream statistics.
    pub fn stats(&self) -> &StreamStats {
        &self.stats
    }

    /// Get the current filter.
    pub fn filter(&self) -> &EventFilter {
        &self.filter
    }

    /// Replace the filter.
    pub fn set_filter(&mut self, filter: EventFilter) {
        self.filter = filter;
    }
}

// ---------------------------------------------------------------------------
// Event stream manager
// ---------------------------------------------------------------------------

/// Manages a structured event stream, tracking turn state and providing
/// convenience methods for common event patterns.
pub struct EventStreamManager {
    output: StructuredOutput,
    /// Current turn number.
    current_turn: u32,
    /// Whether a turn is currently active.
    in_turn: bool,
    /// Accumulated text for the current turn.
    turn_text: String,
    /// Session start time.
    start_time: std::time::Instant,
}

impl EventStreamManager {
    /// Create a new stream manager wrapping a StructuredOutput.
    pub fn new(output: StructuredOutput) -> Self {
        Self {
            output,
            current_turn: 0,
            in_turn: false,
            turn_text: String::new(),
            start_time: std::time::Instant::now(),
        }
    }

    /// Begin a new turn.
    pub fn begin_turn(&mut self, role: &str) -> anyhow::Result<()> {
        if self.in_turn {
            // Auto-end previous turn
            self.end_turn(0, 0)?;
        }
        self.current_turn += 1;
        self.in_turn = true;
        self.turn_text.clear();
        self.output
            .emit(&OutputEvent::turn_start(self.current_turn, role))
    }

    /// End the current turn.
    pub fn end_turn(
        &mut self,
        input_tokens: u64,
        output_tokens: u64,
    ) -> anyhow::Result<()> {
        if !self.in_turn {
            return Ok(());
        }
        self.in_turn = false;
        self.output.emit(&OutputEvent::turn_end(
            self.current_turn,
            "assistant",
            input_tokens,
            output_tokens,
        ))
    }

    /// Emit a text delta and accumulate it for the current turn.
    pub fn emit_text(&mut self, text: &str) -> anyhow::Result<()> {
        self.turn_text.push_str(text);
        self.output.emit(&OutputEvent::text_delta(text))
    }

    /// Emit a complete assistant message.
    pub fn emit_assistant_message(
        &mut self,
        content: &str,
        model: Option<String>,
        stop_reason: Option<String>,
    ) -> anyhow::Result<()> {
        self.output
            .emit(&OutputEvent::assistant_message(content, model, stop_reason))
    }

    /// Emit a tool use event followed by a tool start.
    pub fn emit_tool_use(
        &mut self,
        id: &str,
        name: &str,
        input: serde_json::Value,
    ) -> anyhow::Result<()> {
        self.output
            .emit(&OutputEvent::tool_use(id, name, input.clone()))?;
        self.output.emit(&OutputEvent::ToolStart {
            name: name.to_string(),
            id: id.to_string(),
        })
    }

    /// Emit a tool result.
    pub fn emit_tool_result(
        &mut self,
        id: &str,
        output: &str,
        is_error: bool,
    ) -> anyhow::Result<()> {
        self.output
            .emit(&OutputEvent::tool_result(id, output, is_error))
    }

    /// Emit an error event.
    pub fn emit_error(&mut self, message: &str) -> anyhow::Result<()> {
        self.output.emit(&OutputEvent::error(message))
    }

    /// Emit a cost update.
    pub fn emit_cost_update(&mut self, total_usd: f64, model: &str) -> anyhow::Result<()> {
        self.output
            .emit(&OutputEvent::cost_update(total_usd, model))
    }

    /// Emit a status change.
    pub fn emit_status(
        &mut self,
        status: &str,
        detail: Option<String>,
    ) -> anyhow::Result<()> {
        self.output
            .emit(&OutputEvent::status(status, detail))
    }

    /// Emit a heartbeat with elapsed time since session start.
    pub fn emit_heartbeat(&mut self) -> anyhow::Result<()> {
        let elapsed = self.start_time.elapsed().as_millis() as u64;
        self.output.emit(&OutputEvent::heartbeat(elapsed))
    }

    /// End the session.
    pub fn end_session(
        &mut self,
        total_cost_usd: f64,
        total_input_tokens: u64,
        total_output_tokens: u64,
    ) -> anyhow::Result<()> {
        if self.in_turn {
            self.end_turn(0, 0)?;
        }
        self.output.emit(&OutputEvent::session_end(
            total_cost_usd,
            total_input_tokens,
            total_output_tokens,
        ))?;
        self.output.flush()
    }

    /// Get accumulated text for the current turn.
    pub fn turn_text(&self) -> &str {
        &self.turn_text
    }

    /// Current turn number.
    pub fn current_turn(&self) -> u32 {
        self.current_turn
    }

    /// Whether a turn is currently active.
    pub fn in_turn(&self) -> bool {
        self.in_turn
    }

    /// Get the stream statistics.
    pub fn stats(&self) -> &StreamStats {
        self.output.stats()
    }

    /// Flush the output.
    pub fn flush(&mut self) -> anyhow::Result<()> {
        self.output.flush()
    }
}

// ---------------------------------------------------------------------------
// Parsing
// ---------------------------------------------------------------------------

/// Parse a JSON line back into an OutputEvent.
pub fn parse_event_line(line: &str) -> anyhow::Result<OutputEvent> {
    let event: OutputEvent = serde_json::from_str(line)?;
    Ok(event)
}

/// Parse multiple JSON lines (e.g., from a file).
pub fn parse_event_lines(text: &str) -> Vec<anyhow::Result<OutputEvent>> {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(parse_event_line)
        .collect()
}

/// Serialize an event to a JSON line string.
pub fn serialize_event(event: &OutputEvent) -> anyhow::Result<String> {
    let json = serde_json::to_string(event)?;
    Ok(json)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_text_delta_serialization() {
        let event = OutputEvent::text_delta("hello");
        let json = serde_json::to_string(&event).unwrap();
        assert!(json.contains(r#""type":"text_delta""#));
        assert!(json.contains(r#""text":"hello""#));
    }

    #[test]
    fn test_error_event_serialization() {
        let event = OutputEvent::Error {
            message: "something failed".into(),
            error_id: Some("E001".into()),
        };
        let json = serde_json::to_string(&event).unwrap();
        assert!(json.contains(r#""type":"error""#));
        assert!(json.contains(r#""error_id":"E001""#));
    }

    #[test]
    fn test_event_deserialization() {
        let json = r#"{"type":"text_delta","text":"hi"}"#;
        let event: OutputEvent = serde_json::from_str(json).unwrap();
        match event {
            OutputEvent::TextDelta { text } => assert_eq!(text, "hi"),
            _ => panic!("expected TextDelta"),
        }
    }

    #[test]
    fn test_structured_output_to_buffer() {
        let buf: Vec<u8> = Vec::new();
        let mut output = StructuredOutput::to_buffer(buf);
        let event = OutputEvent::system("test message");
        output.emit(&event).unwrap();
        assert_eq!(output.events_emitted(), 1);
    }

    #[test]
    fn test_session_end_event() {
        let event = OutputEvent::session_end(1.5, 1000, 2000);
        let json = serde_json::to_string(&event).unwrap();
        assert!(json.contains(r#""type":"session_end""#));
        assert!(json.contains(r#""total_cost_usd":1.5"#));
    }

    #[test]
    fn test_tool_call_event() {
        let event = OutputEvent::tool_call("tc-1", "bash", serde_json::json!({"command": "ls"}));
        let json = serde_json::to_string(&event).unwrap();
        assert!(json.contains(r#""type":"tool_call""#));
        assert!(json.contains(r#""name":"bash""#));
    }

    #[test]
    fn test_progress_event() {
        let event = OutputEvent::progress("Reading files", Some(50.0));
        let json = serde_json::to_string(&event).unwrap();
        assert!(json.contains(r#""type":"progress""#));
        assert!(json.contains("50.0"));
    }

    #[test]
    fn test_event_type_method() {
        assert_eq!(OutputEvent::text_delta("x").event_type(), "text_delta");
        assert_eq!(OutputEvent::error("x").event_type(), "error");
        assert_eq!(OutputEvent::system("x").event_type(), "system");
    }

    #[test]
    fn test_is_error() {
        assert!(OutputEvent::error("fail").is_error());
        assert!(!OutputEvent::text_delta("ok").is_error());
    }

    #[test]
    fn test_error_with_id() {
        let event = OutputEvent::error_with_id("bad request", "ERR_400");
        match event {
            OutputEvent::Error { message, error_id } => {
                assert_eq!(message, "bad request");
                assert_eq!(error_id, Some("ERR_400".to_string()));
            }
            _ => panic!("expected Error"),
        }
    }

    #[test]
    fn test_event_filter_all() {
        let filter = EventFilter::all();
        assert!(filter.matches(&OutputEvent::text_delta("x")));
        assert!(filter.matches(&OutputEvent::error("x")));
    }

    #[test]
    fn test_event_filter_only() {
        let filter = EventFilter::only(vec!["text_delta".into()]);
        assert!(filter.matches(&OutputEvent::text_delta("x")));
        assert!(!filter.matches(&OutputEvent::error("x")));
    }

    #[test]
    fn test_event_filter_excluding() {
        let filter = EventFilter::excluding(vec!["progress".into()]);
        assert!(filter.matches(&OutputEvent::text_delta("x")));
        assert!(!filter.matches(&OutputEvent::progress("loading", None)));
    }

    #[test]
    fn test_emit_with_filter() {
        let buf: Vec<u8> = Vec::new();
        let filter = EventFilter::only(vec!["error".into()]);
        let mut output = StructuredOutput::to_buffer(buf).with_filter(filter);
        output.emit(&OutputEvent::text_delta("ignored")).unwrap();
        assert_eq!(output.events_emitted(), 0);
        output.emit(&OutputEvent::error("kept")).unwrap();
        assert_eq!(output.events_emitted(), 1);
    }

    #[test]
    fn test_parse_event_line() {
        let json = r#"{"type":"system","message":"hello"}"#;
        let event = parse_event_line(json).unwrap();
        match event {
            OutputEvent::System { message } => assert_eq!(message, "hello"),
            _ => panic!("expected System"),
        }
    }

    #[test]
    fn test_parse_event_line_invalid() {
        let result = parse_event_line("not json");
        assert!(result.is_err());
    }

    // --- New tests ---

    #[test]
    fn test_assistant_message_event() {
        let event = OutputEvent::assistant_message(
            "Hello there",
            Some("smartcode-3".to_string()),
            Some("end_turn".to_string()),
        );
        let json = serde_json::to_string(&event).unwrap();
        assert!(json.contains(r#""type":"assistant_message""#));
        assert!(json.contains("Hello there"));
        assert!(json.contains("smartcode-3"));
        assert!(json.contains("end_turn"));
    }

    #[test]
    fn test_tool_use_event() {
        let event = OutputEvent::tool_use("tu-1", "read", serde_json::json!({"path": "a.rs"}));
        let json = serde_json::to_string(&event).unwrap();
        assert!(json.contains(r#""type":"tool_use""#));
        assert!(json.contains("read"));
    }

    #[test]
    fn test_tool_result_constructor() {
        let event = OutputEvent::tool_result("tr-1", "success output", false);
        match event {
            OutputEvent::ToolResult {
                id,
                output,
                is_error,
            } => {
                assert_eq!(id, "tr-1");
                assert_eq!(output, "success output");
                assert!(!is_error);
            }
            _ => panic!("expected ToolResult"),
        }
    }

    #[test]
    fn test_status_event() {
        let event = OutputEvent::status("thinking", Some("processing query".to_string()));
        let json = serde_json::to_string(&event).unwrap();
        assert!(json.contains(r#""type":"status""#));
        assert!(json.contains("thinking"));
    }

    #[test]
    fn test_turn_start_event() {
        let event = OutputEvent::turn_start(1, "user");
        let json = serde_json::to_string(&event).unwrap();
        assert!(json.contains(r#""type":"turn_start""#));
        assert!(json.contains(r#""turn_number":1"#));
    }

    #[test]
    fn test_turn_end_event() {
        let event = OutputEvent::turn_end(1, "assistant", 500, 200);
        let json = serde_json::to_string(&event).unwrap();
        assert!(json.contains(r#""type":"turn_end""#));
        assert!(json.contains(r#""input_tokens":500"#));
    }

    #[test]
    fn test_heartbeat_event() {
        let event = OutputEvent::heartbeat(5000);
        let json = serde_json::to_string(&event).unwrap();
        assert!(json.contains(r#""type":"heartbeat""#));
        assert!(json.contains("5000"));
    }

    #[test]
    fn test_is_lifecycle() {
        assert!(OutputEvent::turn_start(1, "user").is_lifecycle());
        assert!(OutputEvent::turn_end(1, "assistant", 0, 0).is_lifecycle());
        assert!(OutputEvent::session_end(0.0, 0, 0).is_lifecycle());
        assert!(OutputEvent::status("idle", None).is_lifecycle());
        assert!(!OutputEvent::text_delta("x").is_lifecycle());
    }

    #[test]
    fn test_is_content() {
        assert!(OutputEvent::text_delta("x").is_content());
        assert!(OutputEvent::assistant_message("x", None, None).is_content());
        assert!(OutputEvent::tool_result("id", "out", false).is_content());
        assert!(!OutputEvent::heartbeat(0).is_content());
        assert!(!OutputEvent::error("x").is_content());
    }

    #[test]
    fn test_event_filter_content_only() {
        let filter = EventFilter::content_only();
        assert!(filter.matches(&OutputEvent::text_delta("x")));
        assert!(filter.matches(&OutputEvent::assistant_message("x", None, None)));
        assert!(!filter.matches(&OutputEvent::error("x")));
        assert!(!filter.matches(&OutputEvent::heartbeat(0)));
    }

    #[test]
    fn test_event_filter_no_noise() {
        let filter = EventFilter::no_noise();
        assert!(filter.matches(&OutputEvent::text_delta("x")));
        assert!(filter.matches(&OutputEvent::error("x")));
        assert!(!filter.matches(&OutputEvent::heartbeat(0)));
        assert!(!filter.matches(&OutputEvent::progress("x", None)));
    }

    #[test]
    fn test_event_filter_parse_include() {
        let filter = EventFilter::parse("text_delta,error");
        assert!(filter.matches(&OutputEvent::text_delta("x")));
        assert!(filter.matches(&OutputEvent::error("x")));
        assert!(!filter.matches(&OutputEvent::system("x")));
    }

    #[test]
    fn test_event_filter_parse_exclude() {
        let filter = EventFilter::parse("-heartbeat,-progress");
        assert!(filter.matches(&OutputEvent::text_delta("x")));
        assert!(!filter.matches(&OutputEvent::heartbeat(0)));
        assert!(!filter.matches(&OutputEvent::progress("x", None)));
    }

    #[test]
    fn test_event_filter_parse_mixed() {
        let filter = EventFilter::parse("+text_delta,+error,-heartbeat");
        assert!(filter.matches(&OutputEvent::text_delta("x")));
        assert!(filter.matches(&OutputEvent::error("x")));
        assert!(!filter.matches(&OutputEvent::system("x")));
    }

    #[test]
    fn test_event_filter_parse_empty() {
        let filter = EventFilter::parse("");
        assert!(filter.matches(&OutputEvent::text_delta("x")));
    }

    #[test]
    fn test_event_filter_counts() {
        let filter = EventFilter::parse("text_delta,error,-heartbeat");
        assert_eq!(filter.include_count(), 2);
        assert_eq!(filter.exclude_count(), 1);
    }

    #[test]
    fn test_stream_stats_record() {
        let mut stats = StreamStats::default();
        stats.record_emit("text_delta", 50);
        stats.record_emit("text_delta", 30);
        stats.record_emit("error", 40);
        stats.record_filtered();
        stats.record_error();

        assert_eq!(stats.events_emitted, 3);
        assert_eq!(stats.events_filtered, 1);
        assert_eq!(stats.emit_errors, 1);
        assert_eq!(stats.bytes_written, 120);
        assert_eq!(stats.type_counts.get("text_delta"), Some(&2));
        assert_eq!(stats.type_counts.get("error"), Some(&1));
    }

    #[test]
    fn test_stream_stats_format_summary() {
        let mut stats = StreamStats::default();
        stats.record_emit("text_delta", 100);
        let s = stats.format_summary();
        assert!(s.contains("1 emitted"));
        assert!(s.contains("100 bytes"));
    }

    #[test]
    fn test_structured_output_with_filter_stats() {
        let buf: Vec<u8> = Vec::new();
        let filter = EventFilter::only(vec!["error".into()]);
        let mut output = StructuredOutput::to_buffer(buf).with_filter(filter);
        output.emit(&OutputEvent::text_delta("ignored")).unwrap();
        output.emit(&OutputEvent::error("kept")).unwrap();
        assert_eq!(output.stats().events_emitted, 1);
        assert_eq!(output.stats().events_filtered, 1);
    }

    #[test]
    fn test_structured_output_set_filter() {
        let buf: Vec<u8> = Vec::new();
        let mut output = StructuredOutput::to_buffer(buf);
        output.set_filter(EventFilter::only(vec!["error".into()]));
        assert_eq!(output.filter().include_count(), 1);
    }

    #[test]
    fn test_parse_event_lines() {
        let text = r#"{"type":"text_delta","text":"hi"}
{"type":"system","message":"done"}
"#;
        let events = parse_event_lines(text);
        assert_eq!(events.len(), 2);
        assert!(events[0].is_ok());
        assert!(events[1].is_ok());
    }

    #[test]
    fn test_parse_event_lines_with_errors() {
        let text = "invalid\n{\"type\":\"system\",\"message\":\"ok\"}\n";
        let events = parse_event_lines(text);
        assert_eq!(events.len(), 2);
        assert!(events[0].is_err());
        assert!(events[1].is_ok());
    }

    #[test]
    fn test_serialize_event() {
        let event = OutputEvent::system("hello");
        let json = serialize_event(&event).unwrap();
        assert!(json.contains("system"));
        assert!(json.contains("hello"));
    }

    #[test]
    fn test_event_roundtrip() {
        let events = vec![
            OutputEvent::text_delta("hello"),
            OutputEvent::error_with_id("bad", "E1"),
            OutputEvent::tool_use("tu-1", "bash", serde_json::json!({})),
            OutputEvent::tool_result("tr-1", "ok", false),
            OutputEvent::assistant_message("hi", Some("model".into()), None),
            OutputEvent::status("idle", None),
            OutputEvent::turn_start(1, "user"),
            OutputEvent::turn_end(1, "assistant", 100, 50),
            OutputEvent::heartbeat(1000),
        ];
        for event in &events {
            let json = serde_json::to_string(event).unwrap();
            let parsed: OutputEvent = serde_json::from_str(&json).unwrap();
            assert_eq!(event, &parsed);
        }
    }

    #[test]
    fn test_event_stream_manager_basic() {
        let buf: Vec<u8> = Vec::new();
        let output = StructuredOutput::to_buffer(buf);
        let mut mgr = EventStreamManager::new(output);

        assert_eq!(mgr.current_turn(), 0);
        assert!(!mgr.in_turn());

        mgr.begin_turn("user").unwrap();
        assert_eq!(mgr.current_turn(), 1);
        assert!(mgr.in_turn());

        mgr.emit_text("hello ").unwrap();
        mgr.emit_text("world").unwrap();
        assert_eq!(mgr.turn_text(), "hello world");

        mgr.end_turn(100, 50).unwrap();
        assert!(!mgr.in_turn());
    }

    #[test]
    fn test_event_stream_manager_auto_end_turn() {
        let buf: Vec<u8> = Vec::new();
        let output = StructuredOutput::to_buffer(buf);
        let mut mgr = EventStreamManager::new(output);

        mgr.begin_turn("user").unwrap();
        mgr.begin_turn("assistant").unwrap(); // auto-ends previous
        assert_eq!(mgr.current_turn(), 2);
    }

    #[test]
    fn test_event_stream_manager_tool_flow() {
        let buf: Vec<u8> = Vec::new();
        let output = StructuredOutput::to_buffer(buf);
        let mut mgr = EventStreamManager::new(output);

        mgr.begin_turn("assistant").unwrap();
        mgr.emit_tool_use("tu-1", "bash", serde_json::json!({"cmd": "ls"})).unwrap();
        mgr.emit_tool_result("tr-1", "file.txt", false).unwrap();
        mgr.end_turn(0, 0).unwrap();

        assert!(mgr.stats().events_emitted > 0);
    }

    #[test]
    fn test_event_stream_manager_session() {
        let buf: Vec<u8> = Vec::new();
        let output = StructuredOutput::to_buffer(buf);
        let mut mgr = EventStreamManager::new(output);

        mgr.begin_turn("user").unwrap();
        mgr.emit_text("hello").unwrap();
        mgr.end_session(0.05, 500, 200).unwrap();
        assert!(!mgr.in_turn());
    }

    #[test]
    fn test_event_stream_manager_heartbeat() {
        let buf: Vec<u8> = Vec::new();
        let output = StructuredOutput::to_buffer(buf);
        let mut mgr = EventStreamManager::new(output);
        mgr.emit_heartbeat().unwrap();
        assert_eq!(mgr.stats().events_emitted, 1);
    }

    #[test]
    fn test_event_stream_manager_error_and_status() {
        let buf: Vec<u8> = Vec::new();
        let output = StructuredOutput::to_buffer(buf);
        let mut mgr = EventStreamManager::new(output);
        mgr.emit_error("something broke").unwrap();
        mgr.emit_status("idle", None).unwrap();
        mgr.emit_cost_update(0.01, "smartcode-3").unwrap();
        assert_eq!(mgr.stats().events_emitted, 3);
    }

    #[test]
    fn test_structured_output_emit_batch() {
        let buf: Vec<u8> = Vec::new();
        let mut output = StructuredOutput::to_buffer(buf);
        let events = vec![
            OutputEvent::text_delta("a"),
            OutputEvent::text_delta("b"),
            OutputEvent::system("done"),
        ];
        output.emit_batch(&events).unwrap();
        assert_eq!(output.events_emitted(), 3);
    }
}
