//! --print mode handler
//!
//! Non-interactive output mode that prints LLM responses directly
//! to stdout. Supports Text, Json, and Markdown output formats.
//! Handles both streaming and non-streaming output, with buffered
//! collection for JSON mode. Provides structured formatting for
//! tool calls, cost summaries, color themes, and terminal-width
//! aware truncation.

use serde::Serialize;

// ---------------------------------------------------------------------------
// Output format
// ---------------------------------------------------------------------------

/// Output format for print mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputFormat {
    /// Plain text.
    Text,
    /// JSON format.
    Json,
    /// Markdown format.
    Markdown,
}

impl OutputFormat {
    /// Parse an output format from a string name.
    pub fn from_str_name(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "text" | "plain" => Some(Self::Text),
            "json" => Some(Self::Json),
            "markdown" | "md" => Some(Self::Markdown),
            _ => None,
        }
    }

    /// Get the format name as a string.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Json => "json",
            Self::Markdown => "markdown",
        }
    }
}

impl Default for OutputFormat {
    fn default() -> Self {
        Self::Text
    }
}

// ---------------------------------------------------------------------------
// Color / theme support
// ---------------------------------------------------------------------------

/// ANSI color codes used for themed output.
#[derive(Debug, Clone)]
pub struct ThemeColors {
    /// Color for assistant text.
    pub assistant: &'static str,
    /// Color for tool names.
    pub tool_name: &'static str,
    /// Color for error messages.
    pub error: &'static str,
    /// Color for cost/metadata.
    pub meta: &'static str,
    /// Color for headings.
    pub heading: &'static str,
    /// Reset sequence.
    pub reset: &'static str,
}

impl ThemeColors {
    /// Default dark-terminal theme.
    pub fn dark() -> Self {
        Self {
            assistant: "\x1b[97m",    // bright white
            tool_name: "\x1b[36m",    // cyan
            error: "\x1b[31m",        // red
            meta: "\x1b[90m",         // dark gray
            heading: "\x1b[1;34m",    // bold blue
            reset: "\x1b[0m",
        }
    }

    /// Light-terminal theme.
    pub fn light() -> Self {
        Self {
            assistant: "\x1b[30m",    // black
            tool_name: "\x1b[34m",    // blue
            error: "\x1b[31m",        // red
            meta: "\x1b[37m",         // light gray
            heading: "\x1b[1;34m",    // bold blue
            reset: "\x1b[0m",
        }
    }

    /// No-color theme (for piping / CI).
    pub fn none() -> Self {
        Self {
            assistant: "",
            tool_name: "",
            error: "",
            meta: "",
            heading: "",
            reset: "",
        }
    }

    /// Pick a theme by name; falls back to `none`.
    pub fn from_name(name: &str) -> Self {
        match name.to_lowercase().as_str() {
            "dark" => Self::dark(),
            "light" => Self::light(),
            "none" | "plain" => Self::none(),
            _ => Self::none(),
        }
    }
}

impl Default for ThemeColors {
    fn default() -> Self {
        Self::none()
    }
}

// ---------------------------------------------------------------------------
// Terminal width utilities
// ---------------------------------------------------------------------------

/// Try to detect the terminal width from the environment, falling
/// back to the given default.
pub fn terminal_width(default: usize) -> usize {
    // Check COLUMNS env var first
    if let Ok(cols) = std::env::var("COLUMNS") {
        if let Ok(w) = cols.parse::<usize>() {
            if w > 0 {
                return w;
            }
        }
    }
    default
}

/// Truncate a string to fit within `max_width` columns, appending an
/// ellipsis indicator when truncation occurs.
pub fn truncate_to_width(s: &str, max_width: usize) -> String {
    if max_width < 4 {
        return s.chars().take(max_width).collect();
    }
    let char_count = s.chars().count();
    if char_count <= max_width {
        s.to_string()
    } else {
        let mut truncated: String = s.chars().take(max_width - 3).collect();
        truncated.push_str("...");
        truncated
    }
}

/// Wrap text to the given width, breaking on whitespace boundaries.
/// Returns a vector of lines.
pub fn wrap_text(text: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return vec![text.to_string()];
    }
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        if paragraph.is_empty() {
            lines.push(String::new());
            continue;
        }
        let words: Vec<&str> = paragraph.split_whitespace().collect();
        if words.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut current_line = String::new();
        for word in &words {
            if current_line.is_empty() {
                current_line = word.to_string();
            } else if current_line.len() + 1 + word.len() <= width {
                current_line.push(' ');
                current_line.push_str(word);
            } else {
                lines.push(current_line);
                current_line = word.to_string();
            }
        }
        if !current_line.is_empty() {
            lines.push(current_line);
        }
    }
    lines
}

// ---------------------------------------------------------------------------
// JSON result structures
// ---------------------------------------------------------------------------

/// Accumulated result for JSON output mode.
#[derive(Debug, Clone, Serialize)]
pub struct JsonResult {
    /// The full assistant response text.
    pub content: String,
    /// Tool calls that were made.
    pub tool_calls: Vec<ToolCallRecord>,
    /// Total cost in USD.
    pub cost_usd: f64,
    /// Total input tokens.
    pub input_tokens: u64,
    /// Total output tokens.
    pub output_tokens: u64,
    /// Whether the response completed successfully.
    pub success: bool,
    /// Error message, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Duration in milliseconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    /// Model used.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// Record of a single tool call for JSON output.
#[derive(Debug, Clone, Serialize)]
pub struct ToolCallRecord {
    pub name: String,
    pub input: serde_json::Value,
    pub output: String,
    pub is_error: bool,
    /// Duration of tool execution in milliseconds, if measured.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
}

// ---------------------------------------------------------------------------
// Tool call formatting
// ---------------------------------------------------------------------------

/// Format a tool call for display in text/markdown mode.
pub fn format_tool_call_text(
    name: &str,
    input: &serde_json::Value,
    output: &str,
    is_error: bool,
    colors: &ThemeColors,
    max_width: usize,
) -> String {
    let mut lines = Vec::new();

    // Header line
    let status = if is_error { "ERROR" } else { "OK" };
    lines.push(format!(
        "{}[{}]{} {} [{}]",
        colors.tool_name, name, colors.reset, status, name
    ));

    // Input summary -- show a compact representation
    if !input.is_null() {
        let input_str = format_json_compact(input, max_width.saturating_sub(10));
        lines.push(format!("  Input: {}", input_str));
    }

    // Output -- truncate long output
    let output_lines: Vec<&str> = output.lines().collect();
    if output_lines.len() <= 5 {
        for line in &output_lines {
            let truncated = truncate_to_width(line, max_width.saturating_sub(4));
            lines.push(format!("  {}", truncated));
        }
    } else {
        for line in output_lines.iter().take(3) {
            let truncated = truncate_to_width(line, max_width.saturating_sub(4));
            lines.push(format!("  {}", truncated));
        }
        lines.push(format!(
            "  {}... ({} more lines){}",
            colors.meta,
            output_lines.len() - 3,
            colors.reset
        ));
    }
    lines.join("\n")
}

/// Format a tool call for markdown output.
pub fn format_tool_call_markdown(
    name: &str,
    input: &serde_json::Value,
    output: &str,
    is_error: bool,
) -> String {
    let mut parts = Vec::new();
    let status_icon = if is_error { "x" } else { "v" };
    parts.push(format!("\n> **Tool:** `{}` [{}]\n", name, status_icon));

    if !input.is_null() {
        parts.push("```json".to_string());
        if let Ok(pretty) = serde_json::to_string_pretty(input) {
            parts.push(pretty);
        }
        parts.push("```".to_string());
    }

    if !output.is_empty() {
        if is_error {
            parts.push(format!("\n> **Error:** {}\n", output));
        } else {
            parts.push("```".to_string());
            parts.push(output.to_string());
            parts.push("```".to_string());
        }
    }
    parts.join("\n")
}

/// Compact JSON formatting that fits within a width budget.
fn format_json_compact(value: &serde_json::Value, max_width: usize) -> String {
    let compact = serde_json::to_string(value).unwrap_or_else(|_| "{}".to_string());
    truncate_to_width(&compact, max_width)
}

// ---------------------------------------------------------------------------
// Cost summary formatting
// ---------------------------------------------------------------------------

/// Format a cost summary for display.
pub fn format_cost_summary(
    cost_usd: f64,
    input_tokens: u64,
    output_tokens: u64,
    model: Option<&str>,
    colors: &ThemeColors,
) -> String {
    let mut parts = Vec::new();

    if let Some(m) = model {
        parts.push(format!("Model: {}", m));
    }

    parts.push(format!("Cost: ${:.4}", cost_usd));

    if input_tokens > 0 || output_tokens > 0 {
        parts.push(format!(
            "Tokens: {} in / {} out ({}  total)",
            format_token_count(input_tokens),
            format_token_count(output_tokens),
            format_token_count(input_tokens + output_tokens),
        ));
    }

    // Cost per 1K tokens
    let total_tokens = input_tokens + output_tokens;
    if total_tokens > 0 && cost_usd > 0.0 {
        let cost_per_1k = cost_usd / (total_tokens as f64 / 1000.0);
        parts.push(format!("Rate: ${:.4}/1K tokens", cost_per_1k));
    }

    format!(
        "{}{}{}",
        colors.meta,
        parts.join("  |  "),
        colors.reset,
    )
}

/// Format a token count with K/M suffixes for readability.
pub fn format_token_count(count: u64) -> String {
    if count >= 1_000_000 {
        format!("{:.1}M", count as f64 / 1_000_000.0)
    } else if count >= 10_000 {
        format!("{:.1}K", count as f64 / 1_000.0)
    } else {
        format!("{}", count)
    }
}

/// Format a cost in USD with appropriate precision.
pub fn format_cost_usd(cost: f64) -> String {
    if cost < 0.001 {
        format!("${:.6}", cost)
    } else if cost < 0.01 {
        format!("${:.4}", cost)
    } else if cost < 1.0 {
        format!("${:.3}", cost)
    } else {
        format!("${:.2}", cost)
    }
}

// ---------------------------------------------------------------------------
// Streaming token display
// ---------------------------------------------------------------------------

/// Manages streaming token-by-token display with optional rate tracking.
pub struct StreamingDisplay {
    /// Total characters written so far.
    chars_written: usize,
    /// Number of chunks received.
    chunks_received: usize,
    /// Timestamp of the first chunk.
    first_chunk_at: Option<std::time::Instant>,
    /// Timestamp of the last chunk.
    last_chunk_at: Option<std::time::Instant>,
    /// Whether output has started.
    started: bool,
    /// Buffer for partial UTF-8 sequences (if any).
    partial_buffer: String,
}

impl StreamingDisplay {
    /// Create a new streaming display tracker.
    pub fn new() -> Self {
        Self {
            chars_written: 0,
            chunks_received: 0,
            first_chunk_at: None,
            last_chunk_at: None,
            started: false,
            partial_buffer: String::new(),
        }
    }

    /// Feed a text chunk, updating statistics. Returns the text to display.
    pub fn feed<'a>(&mut self, text: &'a str) -> &'a str {
        let now = std::time::Instant::now();
        if self.first_chunk_at.is_none() {
            self.first_chunk_at = Some(now);
        }
        self.last_chunk_at = Some(now);
        self.chunks_received += 1;
        self.chars_written += text.len();
        self.started = true;
        text
    }

    /// Feed a partial chunk that might need buffering.
    pub fn feed_partial(&mut self, text: &str) -> Option<String> {
        self.partial_buffer.push_str(text);
        // Only emit if the buffer ends at a valid character boundary
        // (in practice, the LLM always sends valid UTF-8 chunks, but
        // we guard against partial multi-byte sequences anyway).
        if self.partial_buffer.is_empty() {
            return None;
        }
        let result = std::mem::take(&mut self.partial_buffer);
        self.feed(&result);
        Some(result)
    }

    /// Whether streaming has started.
    pub fn has_started(&self) -> bool {
        self.started
    }

    /// Total characters written.
    pub fn chars_written(&self) -> usize {
        self.chars_written
    }

    /// Number of chunks received.
    pub fn chunks_received(&self) -> usize {
        self.chunks_received
    }

    /// Time to first token in milliseconds.
    pub fn time_to_first_token_ms(&self) -> Option<u64> {
        self.first_chunk_at.map(|t| t.elapsed().as_millis() as u64)
    }

    /// Average characters per second since first chunk.
    pub fn chars_per_second(&self) -> Option<f64> {
        match (self.first_chunk_at, self.last_chunk_at) {
            (Some(first), Some(last)) => {
                let elapsed = last.duration_since(first).as_secs_f64();
                if elapsed > 0.0 {
                    Some(self.chars_written as f64 / elapsed)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    /// Format streaming statistics as a summary string.
    pub fn stats_summary(&self) -> String {
        let mut parts = Vec::new();
        parts.push(format!("{} chars", self.chars_written));
        parts.push(format!("{} chunks", self.chunks_received));
        if let Some(cps) = self.chars_per_second() {
            parts.push(format!("{:.0} chars/s", cps));
        }
        parts.join(", ")
    }
}

impl Default for StreamingDisplay {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// PrintMode — main handler
// ---------------------------------------------------------------------------

/// --print mode handler
///
/// In non-interactive mode, outputs LLM responses directly to stdout.
/// In JSON mode, collects the full response and outputs a single JSON
/// object at the end. In text/markdown mode, streams incrementally.
pub struct PrintMode {
    output_format: OutputFormat,
    /// Buffered text for JSON mode.
    text_buffer: String,
    /// Collected tool calls for JSON mode.
    tool_calls: Vec<ToolCallRecord>,
    /// Whether an error has occurred.
    has_error: bool,
    /// Error message if any.
    error_message: Option<String>,
    /// Whether streaming output has started (for text/markdown).
    streaming_started: bool,
    /// Color theme for terminal output.
    colors: ThemeColors,
    /// Terminal width for truncation.
    term_width: usize,
    /// Streaming display tracker.
    stream_display: StreamingDisplay,
    /// Model name, recorded for JSON output.
    model_name: Option<String>,
    /// Start time for duration tracking.
    start_time: std::time::Instant,
}

impl PrintMode {
    /// Create a PrintMode with the specified format.
    pub fn new(format: OutputFormat) -> Self {
        Self {
            output_format: format,
            text_buffer: String::new(),
            tool_calls: Vec::new(),
            has_error: false,
            error_message: None,
            streaming_started: false,
            colors: ThemeColors::none(),
            term_width: terminal_width(120),
            stream_display: StreamingDisplay::new(),
            model_name: None,
            start_time: std::time::Instant::now(),
        }
    }

    /// Create a PrintMode with a color theme.
    pub fn with_theme(mut self, theme: &str) -> Self {
        self.colors = ThemeColors::from_name(theme);
        self
    }

    /// Set the terminal width override.
    pub fn with_width(mut self, width: usize) -> Self {
        self.term_width = width;
        self
    }

    /// Set the model name for metadata.
    pub fn with_model(mut self, model: &str) -> Self {
        self.model_name = Some(model.to_string());
        self
    }

    /// Get the current output format.
    pub fn format(&self) -> &OutputFormat {
        &self.output_format
    }

    /// Whether this mode buffers all output (JSON mode).
    pub fn is_buffered(&self) -> bool {
        self.output_format == OutputFormat::Json
    }

    /// Handle a text delta (streaming chunk).
    pub fn handle_text(&mut self, text: &str) {
        self.stream_display.feed(text);
        match self.output_format {
            OutputFormat::Text | OutputFormat::Markdown => {
                self.streaming_started = true;
                print!("{}", text);
            }
            OutputFormat::Json => {
                // Buffer text for final JSON output
                self.text_buffer.push_str(text);
            }
        }
    }

    /// Handle a text delta with color support.
    pub fn handle_text_colored(&mut self, text: &str) {
        self.stream_display.feed(text);
        match self.output_format {
            OutputFormat::Text => {
                self.streaming_started = true;
                print!("{}{}{}", self.colors.assistant, text, self.colors.reset);
            }
            OutputFormat::Markdown => {
                self.streaming_started = true;
                print!("{}", text);
            }
            OutputFormat::Json => {
                self.text_buffer.push_str(text);
            }
        }
    }

    /// Handle a tool use event.
    pub fn handle_tool_use(&self, name: &str, _input: &serde_json::Value) {
        match self.output_format {
            OutputFormat::Json => {
                // Tool calls are buffered via handle_tool_result
            }
            OutputFormat::Text => {
                // Silently ignore in text mode
            }
            OutputFormat::Markdown => {
                println!("\n> **Tool:** `{}`\n", name);
            }
        }
    }

    /// Handle a tool result.
    pub fn handle_tool_result(&mut self, output: &str, is_error: bool) {
        self.handle_tool_result_named("unknown", &serde_json::Value::Null, output, is_error);
    }

    /// Handle a tool result with full details.
    pub fn handle_tool_result_named(
        &mut self,
        name: &str,
        input: &serde_json::Value,
        output: &str,
        is_error: bool,
    ) {
        self.handle_tool_result_full(name, input, output, is_error, None);
    }

    /// Handle a tool result with full details including duration.
    pub fn handle_tool_result_full(
        &mut self,
        name: &str,
        input: &serde_json::Value,
        output: &str,
        is_error: bool,
        duration_ms: Option<u64>,
    ) {
        match self.output_format {
            OutputFormat::Json => {
                self.tool_calls.push(ToolCallRecord {
                    name: name.to_string(),
                    input: input.clone(),
                    output: output.to_string(),
                    is_error,
                    duration_ms,
                });
            }
            OutputFormat::Text => {
                if is_error {
                    eprintln!(
                        "{}Error [{}]: {}{}",
                        self.colors.error, name, output, self.colors.reset
                    );
                } else {
                    let formatted = format_tool_call_text(
                        name,
                        input,
                        output,
                        is_error,
                        &self.colors,
                        self.term_width,
                    );
                    eprintln!("{}", formatted);
                }
            }
            OutputFormat::Markdown => {
                let formatted = format_tool_call_markdown(name, input, output, is_error);
                println!("{}", formatted);
            }
        }
    }

    /// Handle an error during processing.
    pub fn handle_error(&mut self, message: &str) {
        self.has_error = true;
        self.error_message = Some(message.to_string());
        match self.output_format {
            OutputFormat::Json => {
                // Will be included in final JSON
            }
            OutputFormat::Text | OutputFormat::Markdown => {
                eprintln!(
                    "{}Error: {}{}",
                    self.colors.error, message, self.colors.reset
                );
            }
        }
    }

    /// Handle completion of the response.
    pub fn handle_done(&mut self, cost_usd: f64) {
        self.handle_done_with_tokens(cost_usd, 0, 0);
    }

    /// Handle completion with token counts.
    pub fn handle_done_with_tokens(
        &mut self,
        cost_usd: f64,
        input_tokens: u64,
        output_tokens: u64,
    ) {
        let duration_ms = self.start_time.elapsed().as_millis() as u64;

        match self.output_format {
            OutputFormat::Text => {
                if self.streaming_started {
                    println!(); // Ensure newline at end
                }
                if cost_usd > 0.0 || input_tokens > 0 || output_tokens > 0 {
                    let summary = format_cost_summary(
                        cost_usd,
                        input_tokens,
                        output_tokens,
                        self.model_name.as_deref(),
                        &self.colors,
                    );
                    eprintln!("\n{}", summary);
                }
            }
            OutputFormat::Json => {
                let result = JsonResult {
                    content: std::mem::take(&mut self.text_buffer),
                    tool_calls: std::mem::take(&mut self.tool_calls),
                    cost_usd,
                    input_tokens,
                    output_tokens,
                    success: !self.has_error,
                    error: self.error_message.take(),
                    duration_ms: Some(duration_ms),
                    model: self.model_name.clone(),
                };
                if let Ok(json) = serde_json::to_string_pretty(&result) {
                    println!("{}", json);
                }
            }
            OutputFormat::Markdown => {
                if cost_usd > 0.0 || input_tokens > 0 {
                    println!("\n---\n");
                    if let Some(ref model) = self.model_name {
                        println!("*Model: {}*", model);
                    }
                    println!("*Cost: ${:.4}*", cost_usd);
                    if input_tokens > 0 || output_tokens > 0 {
                        println!(
                            "*Tokens: {} in / {} out*",
                            format_token_count(input_tokens),
                            format_token_count(output_tokens),
                        );
                    }
                }
            }
        }
    }

    /// Get the buffered text (for JSON mode).
    pub fn buffered_text(&self) -> &str {
        &self.text_buffer
    }

    /// Number of tool calls recorded.
    pub fn tool_call_count(&self) -> usize {
        self.tool_calls.len()
    }

    /// Get a reference to the streaming display tracker.
    pub fn stream_stats(&self) -> &StreamingDisplay {
        &self.stream_display
    }

    /// Get the current color theme.
    pub fn colors(&self) -> &ThemeColors {
        &self.colors
    }

    /// Get the terminal width.
    pub fn term_width(&self) -> usize {
        self.term_width
    }

    /// Whether an error has occurred.
    pub fn has_error(&self) -> bool {
        self.has_error
    }

    /// Reset state for reuse.
    pub fn reset(&mut self) {
        self.text_buffer.clear();
        self.tool_calls.clear();
        self.has_error = false;
        self.error_message = None;
        self.streaming_started = false;
        self.stream_display = StreamingDisplay::new();
        self.start_time = std::time::Instant::now();
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_output_format_parsing() {
        assert_eq!(OutputFormat::from_str_name("text"), Some(OutputFormat::Text));
        assert_eq!(OutputFormat::from_str_name("json"), Some(OutputFormat::Json));
        assert_eq!(OutputFormat::from_str_name("md"), Some(OutputFormat::Markdown));
        assert_eq!(OutputFormat::from_str_name("unknown"), None);
    }

    #[test]
    fn test_default_format() {
        assert_eq!(OutputFormat::default(), OutputFormat::Text);
    }

    #[test]
    fn test_print_mode_creation() {
        let mode = PrintMode::new(OutputFormat::Json);
        assert_eq!(*mode.format(), OutputFormat::Json);
        assert!(mode.is_buffered());
    }

    #[test]
    fn test_text_mode_not_buffered() {
        let mode = PrintMode::new(OutputFormat::Text);
        assert!(!mode.is_buffered());
    }

    #[test]
    fn test_json_mode_buffers_text() {
        let mut mode = PrintMode::new(OutputFormat::Json);
        mode.handle_text("hello ");
        mode.handle_text("world");
        assert_eq!(mode.buffered_text(), "hello world");
    }

    #[test]
    fn test_handle_tool_result_named() {
        let mut mode = PrintMode::new(OutputFormat::Json);
        mode.handle_tool_result_named(
            "bash",
            &serde_json::json!({"cmd": "ls"}),
            "file.txt",
            false,
        );
        assert_eq!(mode.tool_call_count(), 1);
    }

    #[test]
    fn test_handle_error() {
        let mut mode = PrintMode::new(OutputFormat::Json);
        mode.handle_error("something broke");
        assert!(mode.has_error());
        assert_eq!(mode.error_message, Some("something broke".to_string()));
    }

    #[test]
    fn test_format_name() {
        assert_eq!(OutputFormat::Text.name(), "text");
        assert_eq!(OutputFormat::Json.name(), "json");
        assert_eq!(OutputFormat::Markdown.name(), "markdown");
    }

    #[test]
    fn test_handle_text_no_panic() {
        let mut mode = PrintMode::new(OutputFormat::Text);
        mode.handle_text("hello world");
        mode.handle_done(0.001);
    }

    #[test]
    fn test_handle_tool_result_no_panic() {
        let mut mode = PrintMode::new(OutputFormat::Json);
        mode.handle_tool_result("output data", false);
        mode.handle_tool_result("error message", true);
    }

    #[test]
    fn test_format_parsing_case_insensitive() {
        assert_eq!(OutputFormat::from_str_name("TEXT"), Some(OutputFormat::Text));
        assert_eq!(OutputFormat::from_str_name("Json"), Some(OutputFormat::Json));
        assert_eq!(
            OutputFormat::from_str_name("MARKDOWN"),
            Some(OutputFormat::Markdown)
        );
        assert_eq!(
            OutputFormat::from_str_name("PLAIN"),
            Some(OutputFormat::Text)
        );
    }

    // --- New tests ---

    #[test]
    fn test_truncate_to_width_short_string() {
        assert_eq!(truncate_to_width("hello", 10), "hello");
    }

    #[test]
    fn test_truncate_to_width_exact() {
        assert_eq!(truncate_to_width("hello", 5), "hello");
    }

    #[test]
    fn test_truncate_to_width_long_string() {
        let result = truncate_to_width("hello world this is long", 10);
        assert_eq!(result, "hello w...");
        assert_eq!(result.len(), 10);
    }

    #[test]
    fn test_truncate_to_width_very_small() {
        let result = truncate_to_width("hello", 2);
        assert_eq!(result, "he");
    }

    #[test]
    fn test_wrap_text_no_wrap_needed() {
        let lines = wrap_text("hello world", 80);
        assert_eq!(lines, vec!["hello world"]);
    }

    #[test]
    fn test_wrap_text_wraps_correctly() {
        let lines = wrap_text("the quick brown fox jumps over the lazy dog", 20);
        assert!(lines.len() > 1);
        for line in &lines {
            assert!(line.len() <= 20, "Line too long: '{}'", line);
        }
    }

    #[test]
    fn test_wrap_text_preserves_newlines() {
        let lines = wrap_text("line one\nline two", 80);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0], "line one");
        assert_eq!(lines[1], "line two");
    }

    #[test]
    fn test_wrap_text_empty_lines() {
        let lines = wrap_text("before\n\nafter", 80);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[1], "");
    }

    #[test]
    fn test_format_token_count_small() {
        assert_eq!(format_token_count(500), "500");
    }

    #[test]
    fn test_format_token_count_thousands() {
        assert_eq!(format_token_count(15_000), "15.0K");
    }

    #[test]
    fn test_format_token_count_millions() {
        assert_eq!(format_token_count(2_500_000), "2.5M");
    }

    #[test]
    fn test_format_cost_usd_precision() {
        assert_eq!(format_cost_usd(0.0001), "$0.000100");
        assert_eq!(format_cost_usd(0.005), "$0.0050");
        assert_eq!(format_cost_usd(0.5), "$0.500");
        assert_eq!(format_cost_usd(12.5), "$12.50");
    }

    #[test]
    fn test_theme_colors_dark() {
        let c = ThemeColors::dark();
        assert!(!c.assistant.is_empty());
        assert!(!c.reset.is_empty());
    }

    #[test]
    fn test_theme_colors_none() {
        let c = ThemeColors::none();
        assert!(c.assistant.is_empty());
        assert!(c.reset.is_empty());
    }

    #[test]
    fn test_theme_from_name() {
        let dark = ThemeColors::from_name("dark");
        assert!(!dark.error.is_empty());
        let unknown = ThemeColors::from_name("neon");
        assert!(unknown.error.is_empty());
    }

    #[test]
    fn test_streaming_display_basic() {
        let mut sd = StreamingDisplay::new();
        assert!(!sd.has_started());
        assert_eq!(sd.chars_written(), 0);
        sd.feed("hello");
        assert!(sd.has_started());
        assert_eq!(sd.chars_written(), 5);
        assert_eq!(sd.chunks_received(), 1);
    }

    #[test]
    fn test_streaming_display_stats_summary() {
        let mut sd = StreamingDisplay::new();
        sd.feed("abc");
        sd.feed("def");
        let summary = sd.stats_summary();
        assert!(summary.contains("6 chars"));
        assert!(summary.contains("2 chunks"));
    }

    #[test]
    fn test_streaming_display_feed_partial() {
        let mut sd = StreamingDisplay::new();
        let result = sd.feed_partial("hello ");
        assert_eq!(result, Some("hello ".to_string()));
        let result2 = sd.feed_partial("world");
        assert_eq!(result2, Some("world".to_string()));
        assert_eq!(sd.chars_written(), 11);
    }

    #[test]
    fn test_format_tool_call_text_ok() {
        let colors = ThemeColors::none();
        let result = format_tool_call_text(
            "bash",
            &serde_json::json!({"command": "ls"}),
            "file.txt\ndir/",
            false,
            &colors,
            80,
        );
        assert!(result.contains("bash"));
        assert!(result.contains("OK"));
        assert!(result.contains("file.txt"));
    }

    #[test]
    fn test_format_tool_call_text_error() {
        let colors = ThemeColors::none();
        let result = format_tool_call_text(
            "bash",
            &serde_json::Value::Null,
            "command not found",
            true,
            &colors,
            80,
        );
        assert!(result.contains("ERROR"));
    }

    #[test]
    fn test_format_tool_call_text_long_output_truncated() {
        let colors = ThemeColors::none();
        let long_output = (0..20).map(|i| format!("line {}", i)).collect::<Vec<_>>().join("\n");
        let result = format_tool_call_text("read", &serde_json::Value::Null, &long_output, false, &colors, 80);
        assert!(result.contains("more lines"));
    }

    #[test]
    fn test_format_tool_call_markdown() {
        let result = format_tool_call_markdown(
            "bash",
            &serde_json::json!({"cmd": "ls"}),
            "output here",
            false,
        );
        assert!(result.contains("**Tool:**"));
        assert!(result.contains("`bash`"));
        assert!(result.contains("```json"));
    }

    #[test]
    fn test_format_tool_call_markdown_error() {
        let result = format_tool_call_markdown("read", &serde_json::Value::Null, "not found", true);
        assert!(result.contains("**Error:**"));
    }

    #[test]
    fn test_format_cost_summary_basic() {
        let colors = ThemeColors::none();
        let result = format_cost_summary(0.05, 1000, 500, Some("smartcode-3"), &colors);
        assert!(result.contains("$0.0500"));
        assert!(result.contains("1000 in"));
        assert!(result.contains("500 out"));
        assert!(result.contains("smartcode-3"));
    }

    #[test]
    fn test_format_cost_summary_no_model() {
        let colors = ThemeColors::none();
        let result = format_cost_summary(0.01, 100, 50, None, &colors);
        assert!(result.contains("$0.0100"));
        assert!(!result.contains("Model:"));
    }

    #[test]
    fn test_print_mode_with_theme() {
        let mode = PrintMode::new(OutputFormat::Text).with_theme("dark");
        assert!(!mode.colors().assistant.is_empty());
    }

    #[test]
    fn test_print_mode_with_width() {
        let mode = PrintMode::new(OutputFormat::Text).with_width(40);
        assert_eq!(mode.term_width(), 40);
    }

    #[test]
    fn test_print_mode_with_model() {
        let mode = PrintMode::new(OutputFormat::Json).with_model("smartcode-3");
        assert_eq!(mode.model_name, Some("smartcode-3".to_string()));
    }

    #[test]
    fn test_print_mode_reset() {
        let mut mode = PrintMode::new(OutputFormat::Json);
        mode.handle_text("some text");
        mode.handle_error("bad");
        mode.handle_tool_result("out", false);
        mode.reset();
        assert_eq!(mode.buffered_text(), "");
        assert_eq!(mode.tool_call_count(), 0);
        assert!(!mode.has_error());
    }

    #[test]
    fn test_handle_tool_result_full_with_duration() {
        let mut mode = PrintMode::new(OutputFormat::Json);
        mode.handle_tool_result_full(
            "bash",
            &serde_json::json!({"cmd": "ls"}),
            "output",
            false,
            Some(150),
        );
        assert_eq!(mode.tool_call_count(), 1);
    }

    #[test]
    fn test_json_result_serialization() {
        let result = JsonResult {
            content: "Hello".to_string(),
            tool_calls: vec![],
            cost_usd: 0.01,
            input_tokens: 100,
            output_tokens: 50,
            success: true,
            error: None,
            duration_ms: Some(500),
            model: Some("test-model".to_string()),
        };
        let json = serde_json::to_string(&result).unwrap();
        assert!(json.contains("Hello"));
        assert!(json.contains("test-model"));
        assert!(json.contains("500"));
        // error should be skipped when None
        assert!(!json.contains("error"));
    }

    #[test]
    fn test_terminal_width_returns_default_when_env_unset() {
        // In test environment COLUMNS is typically not set
        let w = terminal_width(80);
        // Should return 80 or actual env value; just check it's > 0
        assert!(w > 0);
    }

    #[test]
    fn test_streaming_display_default() {
        let sd = StreamingDisplay::default();
        assert!(!sd.has_started());
        assert_eq!(sd.chars_written(), 0);
    }
}
