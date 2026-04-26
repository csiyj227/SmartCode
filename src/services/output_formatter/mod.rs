//! Output formatter service
//!
//! Format tool outputs for display. Handles truncation, syntax highlighting
//! hints, diff formatting, error formatting, JSON/JSONL streaming output,
//! Markdown rendering, plain text mode, table formatting, cost/usage
//! summaries, and streaming partial updates.

use serde::{Deserialize, Serialize};
use std::fmt::Write as FmtWrite;

/// Maximum output length before truncation (characters).
const DEFAULT_MAX_OUTPUT_LEN: usize = 10_000;
/// Number of leading characters to keep when truncating.
const TRUNCATE_HEAD: usize = 4_000;
/// Number of trailing characters to keep when truncating.
const TRUNCATE_TAIL: usize = 2_000;

// ---------------------------------------------------------------------------
// Output mode
// ---------------------------------------------------------------------------

/// Output mode selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OutputMode {
    /// Structured JSON (single object).
    Json,
    /// Streaming JSON Lines (one JSON object per line).
    JsonLines,
    /// Markdown with syntax highlighting hints.
    Markdown,
    /// Plain text (all formatting stripped).
    PlainText,
}

// ---------------------------------------------------------------------------
// Syntax hint
// ---------------------------------------------------------------------------

/// Hint about the content type for syntax highlighting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SyntaxHint {
    PlainText,
    Json,
    Diff,
    Rust,
    Python,
    JavaScript,
    TypeScript,
    Markdown,
    Shell,
    Xml,
    Yaml,
    Toml,
    Other(String),
}

impl SyntaxHint {
    /// Detect syntax hint from a file extension.
    pub fn from_extension(ext: &str) -> Self {
        match ext.to_lowercase().as_str() {
            "rs" => Self::Rust,
            "py" => Self::Python,
            "js" | "jsx" | "mjs" | "cjs" => Self::JavaScript,
            "ts" | "tsx" | "mts" | "cts" => Self::TypeScript,
            "json" | "jsonl" => Self::Json,
            "md" | "markdown" => Self::Markdown,
            "sh" | "bash" | "zsh" => Self::Shell,
            "xml" | "html" | "htm" | "svg" => Self::Xml,
            "yaml" | "yml" => Self::Yaml,
            "toml" => Self::Toml,
            "diff" | "patch" => Self::Diff,
            other => Self::Other(other.to_string()),
        }
    }

    /// Detect syntax from content heuristics.
    pub fn detect_from_content(content: &str) -> Self {
        let trimmed = content.trim_start();
        if trimmed.starts_with('{') || trimmed.starts_with('[') {
            return Self::Json;
        }
        if trimmed.starts_with("diff --") || trimmed.starts_with("--- ") {
            return Self::Diff;
        }
        if trimmed.starts_with("<?xml") || trimmed.starts_with("<!DOCTYPE") {
            return Self::Xml;
        }
        if trimmed.starts_with('#') && trimmed.contains('\n') {
            return Self::Markdown;
        }
        Self::PlainText
    }

    /// Return the markdown fence language tag.
    pub fn fence_tag(&self) -> &str {
        match self {
            Self::PlainText => "",
            Self::Json => "json",
            Self::Diff => "diff",
            Self::Rust => "rust",
            Self::Python => "python",
            Self::JavaScript => "javascript",
            Self::TypeScript => "typescript",
            Self::Markdown => "markdown",
            Self::Shell => "bash",
            Self::Xml => "xml",
            Self::Yaml => "yaml",
            Self::Toml => "toml",
            Self::Other(ref s) => s,
        }
    }
}

// ---------------------------------------------------------------------------
// FormattedOutput
// ---------------------------------------------------------------------------

/// A formatted output ready for display.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FormattedOutput {
    /// The (possibly truncated) content.
    pub content: String,
    /// Whether the content was truncated.
    pub truncated: bool,
    /// Original length before truncation.
    pub original_len: usize,
    /// Syntax hint for highlighting.
    pub syntax: SyntaxHint,
    /// Whether this represents an error.
    pub is_error: bool,
}

impl FormattedOutput {
    /// Render in JSON mode.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| self.content.clone())
    }

    /// Render as a single JSON-Lines record.
    pub fn to_jsonl(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| self.content.clone())
    }

    /// Render as markdown (with code fence if appropriate).
    pub fn to_markdown(&self) -> String {
        if self.is_error {
            return format!("**Error:** {}", self.content);
        }
        let tag = self.syntax.fence_tag();
        if tag.is_empty() || self.syntax == SyntaxHint::PlainText {
            return self.content.clone();
        }
        format!("```{}\n{}\n```", tag, self.content)
    }

    /// Render as plain text (no formatting).
    pub fn to_plain_text(&self) -> String {
        self.content.clone()
    }

    /// Render according to the specified output mode.
    pub fn render(&self, mode: OutputMode) -> String {
        match mode {
            OutputMode::Json => self.to_json(),
            OutputMode::JsonLines => self.to_jsonl(),
            OutputMode::Markdown => self.to_markdown(),
            OutputMode::PlainText => self.to_plain_text(),
        }
    }

    /// Line count of the content.
    pub fn line_count(&self) -> usize {
        self.content.lines().count()
    }
}

// ---------------------------------------------------------------------------
// FormatterConfig
// ---------------------------------------------------------------------------

/// Configuration for the output formatter.
#[derive(Debug, Clone)]
pub struct FormatterConfig {
    /// Maximum output length in characters.
    pub max_output_len: usize,
    /// Characters to keep at the start when truncating.
    pub truncate_head: usize,
    /// Characters to keep at the end when truncating.
    pub truncate_tail: usize,
    /// Whether to strip ANSI escape codes.
    pub strip_ansi: bool,
    /// Default output mode.
    pub output_mode: OutputMode,
}

impl Default for FormatterConfig {
    fn default() -> Self {
        Self {
            max_output_len: DEFAULT_MAX_OUTPUT_LEN,
            truncate_head: TRUNCATE_HEAD,
            truncate_tail: TRUNCATE_TAIL,
            strip_ansi: true,
            output_mode: OutputMode::PlainText,
        }
    }
}

// ---------------------------------------------------------------------------
// Table formatting
// ---------------------------------------------------------------------------

/// A simple table for formatting structured data.
#[derive(Debug, Clone)]
pub struct Table {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub alignment: Vec<Alignment>,
}

/// Column alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alignment {
    Left,
    Right,
    Center,
}

impl Table {
    pub fn new(headers: Vec<String>) -> Self {
        let len = headers.len();
        Self {
            headers,
            rows: Vec::new(),
            alignment: vec![Alignment::Left; len],
        }
    }

    pub fn with_alignment(mut self, alignment: Vec<Alignment>) -> Self {
        self.alignment = alignment;
        self
    }

    pub fn add_row(&mut self, row: Vec<String>) {
        self.rows.push(row);
    }

    /// Compute column widths.
    fn column_widths(&self) -> Vec<usize> {
        let mut widths: Vec<usize> = self.headers.iter().map(|h| h.len()).collect();
        for row in &self.rows {
            for (i, cell) in row.iter().enumerate() {
                if i < widths.len() {
                    widths[i] = widths[i].max(cell.len());
                }
            }
        }
        widths
    }

    /// Pad a cell value to the given width according to alignment.
    fn pad_cell(value: &str, width: usize, align: Alignment) -> String {
        match align {
            Alignment::Left => format!("{:<width$}", value, width = width),
            Alignment::Right => format!("{:>width$}", value, width = width),
            Alignment::Center => {
                let total_pad = width.saturating_sub(value.len());
                let left = total_pad / 2;
                let right = total_pad - left;
                format!("{}{}{}", " ".repeat(left), value, " ".repeat(right))
            }
        }
    }

    /// Render as a plain-text table with borders.
    pub fn render_plain(&self) -> String {
        let widths = self.column_widths();
        let mut out = String::new();

        // Header
        let header_cells: Vec<String> = self
            .headers
            .iter()
            .enumerate()
            .map(|(i, h)| {
                let align = self.alignment.get(i).copied().unwrap_or(Alignment::Left);
                Self::pad_cell(h, widths[i], align)
            })
            .collect();
        let _ = writeln!(out, "| {} |", header_cells.join(" | "));

        // Separator
        let sep_cells: Vec<String> = widths.iter().map(|w| "-".repeat(*w)).collect();
        let _ = writeln!(out, "|-{}-|", sep_cells.join("-|-"));

        // Rows
        for row in &self.rows {
            let cells: Vec<String> = row
                .iter()
                .enumerate()
                .map(|(i, cell)| {
                    let w = widths.get(i).copied().unwrap_or(cell.len());
                    let align = self.alignment.get(i).copied().unwrap_or(Alignment::Left);
                    Self::pad_cell(cell, w, align)
                })
                .collect();
            let _ = writeln!(out, "| {} |", cells.join(" | "));
        }
        out
    }

    /// Render as a markdown table.
    pub fn render_markdown(&self) -> String {
        let widths = self.column_widths();
        let mut out = String::new();

        // Header
        let header_cells: Vec<String> = self
            .headers
            .iter()
            .enumerate()
            .map(|(i, h)| Self::pad_cell(h, widths[i], Alignment::Left))
            .collect();
        let _ = writeln!(out, "| {} |", header_cells.join(" | "));

        // Separator with alignment indicators
        let sep_cells: Vec<String> = self
            .alignment
            .iter()
            .enumerate()
            .map(|(i, a)| {
                let w = widths.get(i).copied().unwrap_or(3).max(3);
                match a {
                    Alignment::Left => format!(":{}", "-".repeat(w - 1)),
                    Alignment::Right => format!("{}:", "-".repeat(w - 1)),
                    Alignment::Center => format!(":{}:", "-".repeat(w.saturating_sub(2))),
                }
            })
            .collect();
        let _ = writeln!(out, "| {} |", sep_cells.join(" | "));

        // Rows
        for row in &self.rows {
            let cells: Vec<String> = row
                .iter()
                .enumerate()
                .map(|(i, cell)| {
                    let w = widths.get(i).copied().unwrap_or(cell.len());
                    Self::pad_cell(cell, w, Alignment::Left)
                })
                .collect();
            let _ = writeln!(out, "| {} |", cells.join(" | "));
        }
        out
    }
}

// ---------------------------------------------------------------------------
// Cost/usage summary
// ---------------------------------------------------------------------------

/// API usage summary for cost reporting.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageSummary {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub total_requests: u64,
    pub cost_usd: f64,
    pub model: String,
    pub duration_secs: f64,
}

impl UsageSummary {
    pub fn total_tokens(&self) -> u64 {
        self.input_tokens + self.output_tokens
    }

    /// Format as a human-readable summary string.
    pub fn format_summary(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "Model: {}", self.model);
        let _ = writeln!(
            out,
            "Tokens: {} input + {} output = {} total",
            self.input_tokens,
            self.output_tokens,
            self.total_tokens()
        );
        if self.cache_read_tokens > 0 || self.cache_write_tokens > 0 {
            let _ = writeln!(
                out,
                "Cache: {} read, {} written",
                self.cache_read_tokens, self.cache_write_tokens
            );
        }
        let _ = writeln!(out, "Requests: {}", self.total_requests);
        let _ = writeln!(out, "Cost: ${:.4}", self.cost_usd);
        let _ = writeln!(out, "Duration: {:.1}s", self.duration_secs);
        out
    }

    /// Format as a compact one-line string.
    pub fn format_compact(&self) -> String {
        format!(
            "{} | {}+{} tokens | ${:.4} | {:.1}s",
            self.model,
            self.input_tokens,
            self.output_tokens,
            self.cost_usd,
            self.duration_secs
        )
    }
}

// ---------------------------------------------------------------------------
// Streaming output
// ---------------------------------------------------------------------------

/// Accumulates streaming output chunks and provides partial rendering.
#[derive(Debug)]
pub struct StreamingBuffer {
    chunks: Vec<String>,
    total_len: usize,
    max_display_lines: usize,
}

impl StreamingBuffer {
    pub fn new(max_display_lines: usize) -> Self {
        Self {
            chunks: Vec::new(),
            total_len: 0,
            max_display_lines,
        }
    }

    /// Append a chunk of text.
    pub fn push(&mut self, chunk: &str) {
        self.total_len += chunk.len();
        self.chunks.push(chunk.to_string());
    }

    /// Full accumulated content.
    pub fn content(&self) -> String {
        self.chunks.join("")
    }

    /// Number of chunks received.
    pub fn chunk_count(&self) -> usize {
        self.chunks.len()
    }

    /// Total character count.
    pub fn total_chars(&self) -> usize {
        self.total_len
    }

    /// Render the visible portion (last N lines) with a "N more lines" header.
    pub fn render_visible(&self) -> String {
        let full = self.content();
        let lines: Vec<&str> = full.lines().collect();
        let total_lines = lines.len();

        if total_lines <= self.max_display_lines {
            return full;
        }

        let hidden = total_lines - self.max_display_lines;
        let visible: Vec<&str> = lines[hidden..].to_vec();
        format!("... {} more lines above ...\n{}", hidden, visible.join("\n"))
    }

    /// Clear the buffer.
    pub fn clear(&mut self) {
        self.chunks.clear();
        self.total_len = 0;
    }

    /// Check if empty.
    pub fn is_empty(&self) -> bool {
        self.total_len == 0
    }
}

// ---------------------------------------------------------------------------
// Line truncation helper
// ---------------------------------------------------------------------------

/// Truncate content to a maximum number of lines, appending an indicator.
pub fn truncate_lines(content: &str, max_lines: usize) -> String {
    let lines: Vec<&str> = content.lines().collect();
    if lines.len() <= max_lines {
        return content.to_string();
    }
    let kept: Vec<&str> = lines[..max_lines].to_vec();
    let remaining = lines.len() - max_lines;
    format!("{}\n... {} more lines", kept.join("\n"), remaining)
}

// ---------------------------------------------------------------------------
// OutputFormatter
// ---------------------------------------------------------------------------

/// Output formatter for tool results.
pub struct OutputFormatter {
    config: FormatterConfig,
}

impl OutputFormatter {
    /// Create a formatter with default configuration.
    pub fn new() -> Self {
        Self {
            config: FormatterConfig::default(),
        }
    }

    /// Create a formatter with custom configuration.
    pub fn with_config(config: FormatterConfig) -> Self {
        Self { config }
    }

    /// Format a tool output string.
    pub fn format_output(&self, output: &str, syntax: SyntaxHint) -> FormattedOutput {
        let cleaned = if self.config.strip_ansi {
            strip_ansi_codes(output)
        } else {
            output.to_string()
        };

        let original_len = cleaned.len();
        let (content, truncated) = self.truncate(&cleaned);

        FormattedOutput {
            content,
            truncated,
            original_len,
            syntax,
            is_error: false,
        }
    }

    /// Format an error message.
    pub fn format_error(&self, error: &str) -> FormattedOutput {
        let cleaned = if self.config.strip_ansi {
            strip_ansi_codes(error)
        } else {
            error.to_string()
        };

        FormattedOutput {
            original_len: cleaned.len(),
            content: cleaned,
            truncated: false,
            syntax: SyntaxHint::PlainText,
            is_error: true,
        }
    }

    /// Format a diff output.
    pub fn format_diff(&self, diff: &str) -> FormattedOutput {
        self.format_output(diff, SyntaxHint::Diff)
    }

    /// Format JSON output with optional pretty-printing.
    pub fn format_json(&self, json_str: &str) -> FormattedOutput {
        let content = match serde_json::from_str::<serde_json::Value>(json_str) {
            Ok(value) => {
                serde_json::to_string_pretty(&value).unwrap_or_else(|_| json_str.to_string())
            }
            Err(_) => json_str.to_string(),
        };
        self.format_output(&content, SyntaxHint::Json)
    }

    /// Format as streaming JSON Lines (one JSON object per line).
    pub fn format_jsonl(&self, items: &[serde_json::Value]) -> FormattedOutput {
        let lines: Vec<String> = items
            .iter()
            .filter_map(|v| serde_json::to_string(v).ok())
            .collect();
        let content = lines.join("\n");
        self.format_output(&content, SyntaxHint::Json)
    }

    /// Auto-detect syntax and format.
    pub fn format_auto(&self, output: &str) -> FormattedOutput {
        let syntax = SyntaxHint::detect_from_content(output);
        self.format_output(output, syntax)
    }

    /// Format output and render according to the configured output mode.
    pub fn format_and_render(&self, output: &str, syntax: SyntaxHint) -> String {
        let formatted = self.format_output(output, syntax);
        formatted.render(self.config.output_mode)
    }

    /// Format a table.
    pub fn format_table(&self, table: &Table) -> FormattedOutput {
        let content = match self.config.output_mode {
            OutputMode::Markdown => table.render_markdown(),
            _ => table.render_plain(),
        };
        FormattedOutput {
            original_len: content.len(),
            content,
            truncated: false,
            syntax: SyntaxHint::PlainText,
            is_error: false,
        }
    }

    /// Format a usage summary.
    pub fn format_usage(&self, summary: &UsageSummary) -> FormattedOutput {
        let content = match self.config.output_mode {
            OutputMode::Json | OutputMode::JsonLines => {
                serde_json::to_string_pretty(summary).unwrap_or_else(|_| summary.format_summary())
            }
            _ => summary.format_summary(),
        };
        FormattedOutput {
            original_len: content.len(),
            content,
            truncated: false,
            syntax: SyntaxHint::PlainText,
            is_error: false,
        }
    }

    /// Truncate content with a line-count indicator.
    pub fn format_with_line_limit(&self, output: &str, max_lines: usize) -> FormattedOutput {
        let content = truncate_lines(output, max_lines);
        let truncated = content.len() != output.len();
        FormattedOutput {
            original_len: output.len(),
            content,
            truncated,
            syntax: SyntaxHint::detect_from_content(output),
            is_error: false,
        }
    }

    /// Truncate content if it exceeds the max length.
    fn truncate(&self, content: &str) -> (String, bool) {
        if content.len() <= self.config.max_output_len {
            return (content.to_string(), false);
        }

        let head = safe_slice(content, 0, self.config.truncate_head);
        let tail = safe_slice(
            content,
            content.len().saturating_sub(self.config.truncate_tail),
            content.len(),
        );
        let omitted = content.len() - head.len() - tail.len();
        let truncated = format!(
            "{}\n\n... ({} characters omitted) ...\n\n{}",
            head, omitted, tail
        );
        (truncated, true)
    }
}

impl Default for OutputFormatter {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Utility functions
// ---------------------------------------------------------------------------

/// Safely slice a string at character boundaries.
fn safe_slice(s: &str, start: usize, end: usize) -> &str {
    let start = start.min(s.len());
    let end = end.min(s.len());
    let mut actual_start = start;
    while actual_start < s.len() && !s.is_char_boundary(actual_start) {
        actual_start += 1;
    }
    let mut actual_end = end;
    while actual_end > 0 && !s.is_char_boundary(actual_end) {
        actual_end -= 1;
    }
    if actual_start >= actual_end {
        return "";
    }
    &s[actual_start..actual_end]
}

/// Strip ANSI escape sequences from a string.
fn strip_ansi_codes(input: &str) -> String {
    let mut result = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            if let Some(&'[') = chars.peek() {
                chars.next();
                while let Some(&c) = chars.peek() {
                    chars.next();
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
        } else {
            result.push(ch);
        }
    }

    result
}

/// Format a byte count as a human-readable string.
pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{} B", bytes)
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.1} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

/// Format a duration in seconds as a human-readable string.
pub fn format_duration(secs: f64) -> String {
    if secs < 1.0 {
        format!("{}ms", (secs * 1000.0) as u64)
    } else if secs < 60.0 {
        format!("{:.1}s", secs)
    } else {
        let mins = (secs / 60.0) as u64;
        let remaining = secs - (mins as f64 * 60.0);
        format!("{}m {:.0}s", mins, remaining)
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_syntax_from_extension() {
        assert_eq!(SyntaxHint::from_extension("rs"), SyntaxHint::Rust);
        assert_eq!(SyntaxHint::from_extension("py"), SyntaxHint::Python);
        assert_eq!(SyntaxHint::from_extension("ts"), SyntaxHint::TypeScript);
        assert_eq!(SyntaxHint::from_extension("json"), SyntaxHint::Json);
        assert_eq!(SyntaxHint::from_extension("toml"), SyntaxHint::Toml);
    }

    #[test]
    fn test_syntax_detect_json() {
        assert_eq!(
            SyntaxHint::detect_from_content(r#"{"key": "value"}"#),
            SyntaxHint::Json
        );
        assert_eq!(
            SyntaxHint::detect_from_content(r#"[1, 2, 3]"#),
            SyntaxHint::Json
        );
    }

    #[test]
    fn test_syntax_detect_diff() {
        assert_eq!(
            SyntaxHint::detect_from_content("diff --git a/foo b/foo\n--- a/foo"),
            SyntaxHint::Diff
        );
    }

    #[test]
    fn test_format_no_truncation() {
        let formatter = OutputFormatter::new();
        let result = formatter.format_output("short output", SyntaxHint::PlainText);
        assert!(!result.truncated);
        assert_eq!(result.content, "short output");
        assert_eq!(result.original_len, 12);
    }

    #[test]
    fn test_format_with_truncation() {
        let config = FormatterConfig {
            max_output_len: 100,
            truncate_head: 30,
            truncate_tail: 20,
            strip_ansi: false,
            output_mode: OutputMode::PlainText,
        };
        let formatter = OutputFormatter::with_config(config);
        let long_content = "x".repeat(200);
        let result = formatter.format_output(&long_content, SyntaxHint::PlainText);
        assert!(result.truncated);
        assert_eq!(result.original_len, 200);
        assert!(result.content.contains("characters omitted"));
    }

    #[test]
    fn test_strip_ansi_codes() {
        let input = "\x1b[31mred text\x1b[0m normal";
        let stripped = strip_ansi_codes(input);
        assert_eq!(stripped, "red text normal");
    }

    #[test]
    fn test_strip_ansi_no_codes() {
        let input = "plain text";
        let stripped = strip_ansi_codes(input);
        assert_eq!(stripped, "plain text");
    }

    #[test]
    fn test_format_error() {
        let formatter = OutputFormatter::new();
        let result = formatter.format_error("file not found");
        assert!(result.is_error);
        assert_eq!(result.content, "file not found");
    }

    #[test]
    fn test_format_json_pretty() {
        let formatter = OutputFormatter::new();
        let result = formatter.format_json(r#"{"a":1,"b":2}"#);
        assert_eq!(result.syntax, SyntaxHint::Json);
        assert!(result.content.contains('\n'));
    }

    #[test]
    fn test_format_json_invalid() {
        let formatter = OutputFormatter::new();
        let result = formatter.format_json("not json at all");
        assert_eq!(result.content, "not json at all");
    }

    #[test]
    fn test_format_auto() {
        let formatter = OutputFormatter::new();
        let result = formatter.format_auto(r#"{"key": "value"}"#);
        assert_eq!(result.syntax, SyntaxHint::Json);
    }

    #[test]
    fn test_format_bytes() {
        assert_eq!(format_bytes(500), "500 B");
        assert_eq!(format_bytes(1536), "1.5 KB");
        assert_eq!(format_bytes(2 * 1024 * 1024), "2.0 MB");
    }

    #[test]
    fn test_format_diff() {
        let formatter = OutputFormatter::new();
        let diff = "--- a/file.rs\n+++ b/file.rs\n@@ -1 +1 @@\n-old\n+new";
        let result = formatter.format_diff(diff);
        assert_eq!(result.syntax, SyntaxHint::Diff);
        assert!(!result.truncated);
    }

    // --- New tests ---

    #[test]
    fn test_output_to_json() {
        let output = FormattedOutput {
            content: "hello".into(),
            truncated: false,
            original_len: 5,
            syntax: SyntaxHint::PlainText,
            is_error: false,
        };
        let json = output.to_json();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["content"], "hello");
        assert_eq!(parsed["truncated"], false);
    }

    #[test]
    fn test_output_to_jsonl() {
        let output = FormattedOutput {
            content: "line".into(),
            truncated: false,
            original_len: 4,
            syntax: SyntaxHint::PlainText,
            is_error: false,
        };
        let jsonl = output.to_jsonl();
        assert!(!jsonl.contains('\n'));
        let parsed: serde_json::Value = serde_json::from_str(&jsonl).unwrap();
        assert_eq!(parsed["content"], "line");
    }

    #[test]
    fn test_output_to_markdown_code_fence() {
        let output = FormattedOutput {
            content: "fn main() {}".into(),
            truncated: false,
            original_len: 13,
            syntax: SyntaxHint::Rust,
            is_error: false,
        };
        let md = output.to_markdown();
        assert!(md.starts_with("```rust\n"));
        assert!(md.ends_with("\n```"));
    }

    #[test]
    fn test_output_to_markdown_error() {
        let output = FormattedOutput {
            content: "oops".into(),
            truncated: false,
            original_len: 4,
            syntax: SyntaxHint::PlainText,
            is_error: true,
        };
        let md = output.to_markdown();
        assert!(md.starts_with("**Error:**"));
    }

    #[test]
    fn test_output_to_markdown_plain() {
        let output = FormattedOutput {
            content: "just text".into(),
            truncated: false,
            original_len: 9,
            syntax: SyntaxHint::PlainText,
            is_error: false,
        };
        let md = output.to_markdown();
        assert_eq!(md, "just text");
    }

    #[test]
    fn test_render_modes() {
        let output = FormattedOutput {
            content: "test".into(),
            truncated: false,
            original_len: 4,
            syntax: SyntaxHint::Rust,
            is_error: false,
        };
        let plain = output.render(OutputMode::PlainText);
        assert_eq!(plain, "test");
        let md = output.render(OutputMode::Markdown);
        assert!(md.contains("```rust"));
        let json = output.render(OutputMode::Json);
        assert!(json.contains(r#""content": "test""#));
    }

    #[test]
    fn test_line_count() {
        let output = FormattedOutput {
            content: "a\nb\nc".into(),
            truncated: false,
            original_len: 5,
            syntax: SyntaxHint::PlainText,
            is_error: false,
        };
        assert_eq!(output.line_count(), 3);
    }

    #[test]
    fn test_fence_tag() {
        assert_eq!(SyntaxHint::Rust.fence_tag(), "rust");
        assert_eq!(SyntaxHint::Python.fence_tag(), "python");
        assert_eq!(SyntaxHint::Shell.fence_tag(), "bash");
        assert_eq!(SyntaxHint::PlainText.fence_tag(), "");
    }

    #[test]
    fn test_table_render_plain() {
        let mut table = Table::new(vec!["Name".into(), "Age".into()]);
        table.add_row(vec!["Alice".into(), "30".into()]);
        table.add_row(vec!["Bob".into(), "25".into()]);
        let rendered = table.render_plain();
        assert!(rendered.contains("Alice"));
        assert!(rendered.contains("Bob"));
        assert!(rendered.contains("|"));
        assert!(rendered.contains("---"));
    }

    #[test]
    fn test_table_render_markdown() {
        let mut table = Table::new(vec!["Col1".into(), "Col2".into()]);
        table.add_row(vec!["a".into(), "b".into()]);
        let md = table.render_markdown();
        assert!(md.contains("|"));
        assert!(md.contains(":---"));
    }

    #[test]
    fn test_table_alignment() {
        let table = Table::new(vec!["Left".into(), "Right".into(), "Center".into()])
            .with_alignment(vec![Alignment::Left, Alignment::Right, Alignment::Center]);
        let md = table.render_markdown();
        assert!(md.contains(":---")); // left
        assert!(md.contains("---:")); // right
    }

    #[test]
    fn test_usage_summary_format() {
        let summary = UsageSummary {
            input_tokens: 1000,
            output_tokens: 500,
            cache_read_tokens: 200,
            cache_write_tokens: 100,
            total_requests: 3,
            cost_usd: 0.0125,
            model: "smartcode-3".into(),
            duration_secs: 5.2,
        };
        assert_eq!(summary.total_tokens(), 1500);
        let formatted = summary.format_summary();
        assert!(formatted.contains("smartcode-3"));
        assert!(formatted.contains("1000"));
        assert!(formatted.contains("500"));
        assert!(formatted.contains("Cache:"));
        assert!(formatted.contains("$0.0125"));
    }

    #[test]
    fn test_usage_summary_compact() {
        let summary = UsageSummary {
            input_tokens: 100,
            output_tokens: 50,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
            total_requests: 1,
            cost_usd: 0.001,
            model: "test".into(),
            duration_secs: 1.0,
        };
        let compact = summary.format_compact();
        assert!(compact.contains("test"));
        assert!(compact.contains("100+50"));
    }

    #[test]
    fn test_streaming_buffer() {
        let mut buf = StreamingBuffer::new(3);
        assert!(buf.is_empty());
        buf.push("line 1\n");
        buf.push("line 2\n");
        buf.push("line 3\n");
        buf.push("line 4\n");
        buf.push("line 5\n");
        assert_eq!(buf.chunk_count(), 5);
        assert!(!buf.is_empty());

        let visible = buf.render_visible();
        assert!(visible.contains("more lines above"));
        assert!(visible.contains("line 5"));
    }

    #[test]
    fn test_streaming_buffer_short() {
        let mut buf = StreamingBuffer::new(10);
        buf.push("only one line");
        let visible = buf.render_visible();
        assert_eq!(visible, "only one line");
    }

    #[test]
    fn test_streaming_buffer_clear() {
        let mut buf = StreamingBuffer::new(5);
        buf.push("data");
        buf.clear();
        assert!(buf.is_empty());
        assert_eq!(buf.total_chars(), 0);
    }

    #[test]
    fn test_truncate_lines() {
        let content = "line1\nline2\nline3\nline4\nline5";
        let result = truncate_lines(content, 3);
        assert!(result.contains("line1"));
        assert!(result.contains("line3"));
        assert!(result.contains("2 more lines"));
        assert!(!result.contains("line4"));
    }

    #[test]
    fn test_truncate_lines_no_truncation() {
        let content = "a\nb";
        let result = truncate_lines(content, 10);
        assert_eq!(result, content);
    }

    #[test]
    fn test_format_with_line_limit() {
        let formatter = OutputFormatter::new();
        let content = (0..20).map(|i| format!("line {}", i)).collect::<Vec<_>>().join("\n");
        let result = formatter.format_with_line_limit(&content, 5);
        assert!(result.truncated);
        assert!(result.content.contains("more lines"));
    }

    #[test]
    fn test_format_jsonl() {
        let formatter = OutputFormatter::new();
        let items = vec![
            serde_json::json!({"a": 1}),
            serde_json::json!({"b": 2}),
        ];
        let result = formatter.format_jsonl(&items);
        let lines: Vec<&str> = result.content.lines().collect();
        assert_eq!(lines.len(), 2);
    }

    #[test]
    fn test_format_and_render() {
        let config = FormatterConfig {
            output_mode: OutputMode::Markdown,
            ..FormatterConfig::default()
        };
        let formatter = OutputFormatter::with_config(config);
        let rendered = formatter.format_and_render("fn main() {}", SyntaxHint::Rust);
        assert!(rendered.contains("```rust"));
    }

    #[test]
    fn test_format_table() {
        let formatter = OutputFormatter::new();
        let mut table = Table::new(vec!["A".into(), "B".into()]);
        table.add_row(vec!["1".into(), "2".into()]);
        let result = formatter.format_table(&table);
        assert!(!result.truncated);
        assert!(result.content.contains("A"));
    }

    #[test]
    fn test_format_usage_json() {
        let config = FormatterConfig {
            output_mode: OutputMode::Json,
            ..FormatterConfig::default()
        };
        let formatter = OutputFormatter::with_config(config);
        let summary = UsageSummary {
            input_tokens: 10,
            output_tokens: 5,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
            total_requests: 1,
            cost_usd: 0.001,
            model: "test".into(),
            duration_secs: 0.5,
        };
        let result = formatter.format_usage(&summary);
        let parsed: serde_json::Value = serde_json::from_str(&result.content).unwrap();
        assert_eq!(parsed["input_tokens"], 10);
    }

    #[test]
    fn test_format_duration() {
        assert_eq!(format_duration(0.5), "500ms");
        assert_eq!(format_duration(5.0), "5.0s");
        assert_eq!(format_duration(90.0), "1m 30s");
    }

    #[test]
    fn test_pad_cell_alignments() {
        assert_eq!(Table::pad_cell("hi", 6, Alignment::Left), "hi    ");
        assert_eq!(Table::pad_cell("hi", 6, Alignment::Right), "    hi");
        assert_eq!(Table::pad_cell("hi", 6, Alignment::Center), "  hi  ");
    }
}
