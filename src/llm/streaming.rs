use std::time::Instant;

// ─── Stream Chunk ───

/// A single chunk received from a streaming LLM response.
#[derive(Debug, Clone)]
pub struct StreamChunk {
    /// The text delta in this chunk.
    pub delta: String,
    /// The finish reason, if the stream is done (e.g. "end_turn", "tool_use").
    pub finish_reason: Option<String>,
    /// Token usage information included with this chunk.
    pub usage: Option<ChunkUsage>,
}

/// Token usage reported within a stream chunk.
#[derive(Debug, Clone, Default)]
pub struct ChunkUsage {
    /// Number of input tokens consumed so far.
    pub input_tokens: Option<usize>,
    /// Number of output tokens generated so far.
    pub output_tokens: Option<usize>,
}

// ─── Stream State ───

/// The current state of the stream processor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamState {
    /// No streaming in progress.
    Idle,
    /// Actively receiving text content.
    Receiving,
    /// Receiving tool use input.
    ToolUse,
    /// Stream completed successfully.
    Complete,
    /// Stream ended with an error.
    Error(String),
}

// ─── Partial Tool Call ───

/// Represents a tool call being assembled incrementally from stream chunks.
#[derive(Debug, Clone)]
pub struct PartialToolCall {
    /// Tool call identifier.
    pub id: String,
    /// Tool name.
    pub name: String,
    /// Accumulated JSON arguments (may be incomplete until `is_complete`).
    pub arguments_json: String,
    /// Whether the tool call has been fully received.
    pub is_complete: bool,
}

// ─── Stream Accumulator ───

/// Accumulates streamed chunks into a complete response.
///
/// Tracks text output, partial tool calls, and overall stream state.
pub struct StreamAccumulator {
    /// Accumulated text output.
    text: String,
    /// Tool calls being assembled from partial deltas.
    tool_calls: Vec<PartialToolCall>,
    /// Current state of the stream.
    state: StreamState,
    /// Number of chunks received so far.
    chunks_received: usize,
    /// When streaming started.
    start_time: Instant,
}

impl StreamAccumulator {
    /// Create a new accumulator and mark the start time.
    pub fn new() -> Self {
        Self {
            text: String::new(),
            tool_calls: Vec::new(),
            state: StreamState::Idle,
            chunks_received: 0,
            start_time: Instant::now(),
        }
    }

    /// Process a single incoming stream chunk.
    ///
    /// Text deltas are appended. Finish reasons trigger state transitions.
    pub fn process_chunk(&mut self, chunk: StreamChunk) {
        self.chunks_received += 1;

        // If idle, transition to receiving
        if self.state == StreamState::Idle {
            self.state = StreamState::Receiving;
        }

        // Append text delta
        if !chunk.delta.is_empty() {
            self.text.push_str(&chunk.delta);
        }

        // Handle finish reason
        if let Some(ref reason) = chunk.finish_reason {
            match reason.as_str() {
                "tool_use" => {
                    self.state = StreamState::Complete;
                }
                "end_turn" | "stop" | "max_tokens" | "stop_sequence" => {
                    self.state = StreamState::Complete;
                }
                _ => {
                    self.state = StreamState::Complete;
                }
            }
        }
    }

    /// Start tracking a new tool call.
    pub fn start_tool_call(&mut self, id: String, name: String) {
        self.state = StreamState::ToolUse;
        self.tool_calls.push(PartialToolCall {
            id,
            name,
            arguments_json: String::new(),
            is_complete: false,
        });
    }

    /// Append partial JSON to the most recent tool call.
    pub fn append_tool_arguments(&mut self, partial_json: &str) {
        if let Some(tc) = self.tool_calls.last_mut() {
            tc.arguments_json.push_str(partial_json);
        }
    }

    /// Mark the most recent tool call as complete.
    pub fn complete_tool_call(&mut self) {
        if let Some(tc) = self.tool_calls.last_mut() {
            tc.is_complete = true;
        }
    }

    /// Mark the stream as errored.
    pub fn set_error(&mut self, message: String) {
        self.state = StreamState::Error(message);
    }

    /// Get the accumulated text so far.
    pub fn current_text(&self) -> &str {
        &self.text
    }

    /// Whether the stream has finished (either complete or error).
    pub fn is_complete(&self) -> bool {
        matches!(self.state, StreamState::Complete | StreamState::Error(_))
    }

    /// Finalize the stream and return the accumulated text.
    ///
    /// Returns `Ok(text)` if the stream completed successfully,
    /// or `Err(message)` if it ended with an error.
    pub fn finalize(self) -> Result<String, String> {
        match self.state {
            StreamState::Error(msg) => Err(msg),
            _ => Ok(self.text),
        }
    }

    /// Time elapsed since the stream started.
    pub fn elapsed(&self) -> std::time::Duration {
        self.start_time.elapsed()
    }

    /// Get the list of tool calls accumulated so far.
    pub fn tool_calls(&self) -> &[PartialToolCall] {
        &self.tool_calls
    }

    /// Whether any tool use has been detected in the stream.
    pub fn has_tool_use(&self) -> bool {
        !self.tool_calls.is_empty()
    }

    /// The current stream state.
    pub fn state(&self) -> &StreamState {
        &self.state
    }

    /// Number of chunks received so far.
    pub fn chunks_received(&self) -> usize {
        self.chunks_received
    }
}

/// A processor that wraps accumulation with configurable callbacks.
pub struct StreamProcessor {
    /// The underlying accumulator.
    accumulator: StreamAccumulator,
}

impl StreamProcessor {
    /// Create a new stream processor.
    pub fn new() -> Self {
        Self {
            accumulator: StreamAccumulator::new(),
        }
    }

    /// Feed a chunk into the processor.
    pub fn process_chunk(&mut self, chunk: StreamChunk) {
        self.accumulator.process_chunk(chunk);
    }

    /// Start tracking a tool call.
    pub fn start_tool_call(&mut self, id: String, name: String) {
        self.accumulator.start_tool_call(id, name);
    }

    /// Append partial arguments to the current tool call.
    pub fn append_tool_arguments(&mut self, partial_json: &str) {
        self.accumulator.append_tool_arguments(partial_json);
    }

    /// Mark the current tool call as complete.
    pub fn complete_tool_call(&mut self) {
        self.accumulator.complete_tool_call();
    }

    /// Get the accumulated text.
    pub fn current_text(&self) -> &str {
        self.accumulator.current_text()
    }

    /// Whether the stream is complete.
    pub fn is_complete(&self) -> bool {
        self.accumulator.is_complete()
    }

    /// Finalize and return accumulated text or error.
    pub fn finalize(self) -> Result<String, String> {
        self.accumulator.finalize()
    }

    /// Time elapsed since processing started.
    pub fn elapsed(&self) -> std::time::Duration {
        self.accumulator.elapsed()
    }

    /// Get the tool calls.
    pub fn tool_calls(&self) -> &[PartialToolCall] {
        self.accumulator.tool_calls()
    }

    /// Whether any tool use was detected.
    pub fn has_tool_use(&self) -> bool {
        self.accumulator.has_tool_use()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_chunk(s: &str) -> StreamChunk {
        StreamChunk {
            delta: s.to_string(),
            finish_reason: None,
            usage: None,
        }
    }

    fn finish_chunk(reason: &str) -> StreamChunk {
        StreamChunk {
            delta: String::new(),
            finish_reason: Some(reason.to_string()),
            usage: None,
        }
    }

    #[test]
    fn test_new_accumulator_is_idle() {
        let acc = StreamAccumulator::new();
        assert_eq!(*acc.state(), StreamState::Idle);
        assert!(!acc.is_complete());
        assert_eq!(acc.current_text(), "");
        assert_eq!(acc.chunks_received(), 0);
    }

    #[test]
    fn test_process_text_chunks() {
        let mut acc = StreamAccumulator::new();
        acc.process_chunk(text_chunk("Hello"));
        acc.process_chunk(text_chunk(", world!"));
        assert_eq!(acc.current_text(), "Hello, world!");
        assert_eq!(acc.chunks_received(), 2);
        assert_eq!(*acc.state(), StreamState::Receiving);
    }

    #[test]
    fn test_finish_reason_completes() {
        let mut acc = StreamAccumulator::new();
        acc.process_chunk(text_chunk("Done"));
        acc.process_chunk(finish_chunk("end_turn"));
        assert!(acc.is_complete());
        assert_eq!(*acc.state(), StreamState::Complete);
    }

    #[test]
    fn test_finalize_success() {
        let mut acc = StreamAccumulator::new();
        acc.process_chunk(text_chunk("Result"));
        acc.process_chunk(finish_chunk("stop"));
        let result = acc.finalize();
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), "Result");
    }

    #[test]
    fn test_finalize_error() {
        let mut acc = StreamAccumulator::new();
        acc.set_error("rate limit exceeded".to_string());
        let result = acc.finalize();
        assert!(result.is_err());
        assert_eq!(result.unwrap_err(), "rate limit exceeded");
    }

    #[test]
    fn test_tool_call_tracking() {
        let mut acc = StreamAccumulator::new();
        acc.start_tool_call("tc_1".to_string(), "Bash".to_string());
        assert!(acc.has_tool_use());
        assert_eq!(*acc.state(), StreamState::ToolUse);

        acc.append_tool_arguments("{\"cmd\":");
        acc.append_tool_arguments("\"ls\"}");
        acc.complete_tool_call();

        let calls = acc.tool_calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].name, "Bash");
        assert_eq!(calls[0].arguments_json, "{\"cmd\":\"ls\"}");
        assert!(calls[0].is_complete);
    }

    #[test]
    fn test_elapsed_is_positive() {
        let acc = StreamAccumulator::new();
        // elapsed should be non-negative (essentially immediate)
        assert!(acc.elapsed().as_nanos() >= 0);
    }

    #[test]
    fn test_stream_processor_delegates() {
        let mut proc = StreamProcessor::new();
        proc.process_chunk(text_chunk("hi"));
        assert_eq!(proc.current_text(), "hi");
        assert!(!proc.is_complete());
        assert!(!proc.has_tool_use());
    }

    #[test]
    fn test_stream_processor_tool_use() {
        let mut proc = StreamProcessor::new();
        proc.start_tool_call("t1".to_string(), "Read".to_string());
        proc.append_tool_arguments("{\"path\":\"/tmp\"}");
        proc.complete_tool_call();
        assert!(proc.has_tool_use());
        assert_eq!(proc.tool_calls().len(), 1);
        assert!(proc.tool_calls()[0].is_complete);
    }

    #[test]
    fn test_chunk_usage() {
        let chunk = StreamChunk {
            delta: "x".to_string(),
            finish_reason: None,
            usage: Some(ChunkUsage {
                input_tokens: Some(100),
                output_tokens: Some(5),
            }),
        };
        let usage = chunk.usage.as_ref().unwrap();
        assert_eq!(usage.input_tokens, Some(100));
        assert_eq!(usage.output_tokens, Some(5));
    }
}
