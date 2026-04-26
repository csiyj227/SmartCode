//! Tool call visualization component
//!
//! Displays tool name, parameters, result, and timing.
//! Supports expand/collapse, color-coding by tool type, syntax highlighting hints,
//! file diff rendering, progress indicators, and truncation.

use std::collections::HashMap;

/// Tool call execution status
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolStatus {
    /// Currently executing
    Running,
    /// Completed successfully
    Completed,
    /// Failed with an error
    Failed,
}

/// Tool category for color coding
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolCategory {
    /// File system operations (Read, Write, Edit, Glob)
    FileSystem,
    /// Shell/command execution (Bash)
    Shell,
    /// Search operations (Grep, WebSearch)
    Search,
    /// Communication/UI (Ask, Dialog)
    Communication,
    /// Version control (Git operations)
    VersionControl,
    /// Other/unknown tools
    Other,
}

impl ToolCategory {
    /// Classify a tool by its name
    pub fn from_tool_name(name: &str) -> Self {
        match name.to_lowercase().as_str() {
            "read" | "write" | "edit" | "glob" | "notebookedit" => ToolCategory::FileSystem,
            "bash" | "shell" | "exec" => ToolCategory::Shell,
            "grep" | "websearch" | "search" => ToolCategory::Search,
            "ask" | "dialog" | "notification" => ToolCategory::Communication,
            s if s.starts_with("git") => ToolCategory::VersionControl,
            _ => ToolCategory::Other,
        }
    }

    /// Get a display label for this category
    pub fn label(&self) -> &str {
        match self {
            ToolCategory::FileSystem => "FS",
            ToolCategory::Shell => "SH",
            ToolCategory::Search => "SEARCH",
            ToolCategory::Communication => "UI",
            ToolCategory::VersionControl => "GIT",
            ToolCategory::Other => "TOOL",
        }
    }

    /// Get a color hint string (for the renderer to map to actual colors)
    pub fn color_hint(&self) -> &str {
        match self {
            ToolCategory::FileSystem => "blue",
            ToolCategory::Shell => "yellow",
            ToolCategory::Search => "green",
            ToolCategory::Communication => "cyan",
            ToolCategory::VersionControl => "magenta",
            ToolCategory::Other => "white",
        }
    }

    /// Get the prefix icon/emoji for this category
    pub fn icon(&self) -> &str {
        match self {
            ToolCategory::FileSystem => "\u{1F4C1}",  // folder
            ToolCategory::Shell => "\u{26A1}",         // lightning
            ToolCategory::Search => "\u{1F50D}",       // magnifying glass
            ToolCategory::Communication => "\u{1F4AC}", // speech bubble
            ToolCategory::VersionControl => "\u{1F500}", // shuffle arrows (branch)
            ToolCategory::Other => "\u{1F527}",        // wrench
        }
    }
}

/// A single tool call parameter
#[derive(Debug, Clone)]
pub struct ToolParam {
    pub name: String,
    pub value: String,
    /// Whether the value was truncated for display
    pub truncated: bool,
}

impl ToolParam {
    pub fn new(name: impl Into<String>, value: impl Into<String>) -> Self {
        let val: String = value.into();
        let truncated = val.len() > 200;
        Self {
            name: name.into(),
            value: if truncated { format!("{}...", crate::utils::truncate::safe_truncate(&val, 200)) } else { val },
            truncated,
        }
    }

    /// Create from a raw value without truncation
    pub fn raw(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
            truncated: false,
        }
    }
}

/// A single diff hunk for file edit rendering
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffHunk {
    pub old_start: usize,
    pub old_lines: Vec<String>,
    pub new_start: usize,
    pub new_lines: Vec<String>,
}

impl DiffHunk {
    pub fn new(old_start: usize, new_start: usize) -> Self {
        Self {
            old_start,
            old_lines: Vec::new(),
            new_start,
            new_lines: Vec::new(),
        }
    }

    /// Render the hunk header
    pub fn header(&self) -> String {
        format!(
            "@@ -{},{} +{},{} @@",
            self.old_start,
            self.old_lines.len(),
            self.new_start,
            self.new_lines.len()
        )
    }

    /// Render the hunk as a unified diff fragment
    pub fn render(&self) -> String {
        let mut lines = Vec::new();
        lines.push(self.header());
        for line in &self.old_lines {
            lines.push(format!("- {}", line));
        }
        for line in &self.new_lines {
            lines.push(format!("+ {}", line));
        }
        lines.join("\n")
    }
}

/// File diff for edit tool rendering
#[derive(Debug, Clone)]
pub struct FileDiff {
    pub file_path: String,
    pub hunks: Vec<DiffHunk>,
}

impl FileDiff {
    pub fn new(file_path: impl Into<String>) -> Self {
        Self {
            file_path: file_path.into(),
            hunks: Vec::new(),
        }
    }

    pub fn add_hunk(&mut self, hunk: DiffHunk) {
        self.hunks.push(hunk);
    }

    pub fn render(&self) -> String {
        let mut output = format!("--- a/{}\n+++ b/{}\n", self.file_path, self.file_path);
        for hunk in &self.hunks {
            output.push_str(&hunk.render());
            output.push('\n');
        }
        output
    }

    /// Total lines changed (added + removed)
    pub fn total_changed(&self) -> usize {
        self.hunks
            .iter()
            .map(|h| h.old_lines.len() + h.new_lines.len())
            .sum()
    }
}

/// Progress state for running tools
#[derive(Debug, Clone)]
pub struct ToolProgress {
    /// Descriptive message (e.g. "Reading file...", "Searching...")
    pub message: String,
    /// Optional progress percentage (0..=100)
    pub percent: Option<u8>,
    /// Elapsed time since tool started
    pub elapsed_ms: u64,
    /// Spinner frame index (for animation)
    pub spinner_frame: usize,
}

impl ToolProgress {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            percent: None,
            elapsed_ms: 0,
            spinner_frame: 0,
        }
    }

    pub fn with_percent(mut self, pct: u8) -> Self {
        self.percent = Some(pct.min(100));
        self
    }

    pub fn with_elapsed(mut self, ms: u64) -> Self {
        self.elapsed_ms = ms;
        self
    }

    /// Advance the spinner animation frame
    pub fn tick(&mut self) {
        self.spinner_frame = (self.spinner_frame + 1) % 4;
    }

    /// Get the current spinner character
    pub fn spinner_char(&self) -> char {
        const FRAMES: [char; 4] = ['|', '/', '-', '\\'];
        FRAMES[self.spinner_frame % FRAMES.len()]
    }

    /// Render the progress line
    pub fn render(&self) -> String {
        let spinner = self.spinner_char();
        let pct_str = self.percent
            .map(|p| format!(" {}%", p))
            .unwrap_or_default();
        let elapsed = if self.elapsed_ms > 0 {
            if self.elapsed_ms < 1000 {
                format!(" ({}ms)", self.elapsed_ms)
            } else {
                format!(" ({:.1}s)", self.elapsed_ms as f64 / 1000.0)
            }
        } else {
            String::new()
        };
        format!("  {} {}{}{}", spinner, self.message, pct_str, elapsed)
    }
}

/// Syntax hint for output highlighting
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyntaxHint {
    /// Plain text
    Plain,
    /// Source code with a language name
    Code(String),
    /// JSON data
    Json,
    /// Diff output
    Diff,
    /// File path listing
    FilePaths,
}

impl SyntaxHint {
    /// Infer syntax hint from tool name and output content
    pub fn infer(tool_name: &str, output: &str) -> Self {
        match tool_name.to_lowercase().as_str() {
            "read" => {
                // Try to infer language from content
                if output.starts_with('{') || output.starts_with('[') {
                    SyntaxHint::Json
                } else {
                    SyntaxHint::Code("text".into())
                }
            }
            "edit" => SyntaxHint::Diff,
            "grep" | "glob" => SyntaxHint::FilePaths,
            "bash" | "shell" => {
                if output.starts_with('{') || output.starts_with('[') {
                    SyntaxHint::Json
                } else {
                    SyntaxHint::Plain
                }
            }
            _ => SyntaxHint::Plain,
        }
    }
}

/// Tool call visualization
#[derive(Debug, Clone)]
pub struct ToolView {
    pub name: String,
    pub id: String,
    pub status: ToolStatus,
    pub input_summary: String,
    pub params: Vec<ToolParam>,
    pub output: Option<String>,
    pub error: Option<String>,
    pub duration_ms: Option<u64>,
    pub collapsed: bool,
    pub category: ToolCategory,
    /// Maximum output length before truncation in expanded view
    pub max_output_len: usize,
    /// File diff for edit operations
    pub diff: Option<FileDiff>,
    /// Progress state for running tools
    pub progress: Option<ToolProgress>,
    /// Syntax highlighting hint for the output
    pub syntax_hint: SyntaxHint,
    /// Whether the user has expanded truncated output ("show more")
    pub show_full_output: bool,
}

impl ToolView {
    /// Create a new tool view
    pub fn new(name: impl Into<String>, id: impl Into<String>) -> Self {
        let n: String = name.into();
        let category = ToolCategory::from_tool_name(&n);
        Self {
            name: n,
            id: id.into(),
            status: ToolStatus::Running,
            input_summary: String::new(),
            params: Vec::new(),
            output: None,
            error: None,
            duration_ms: None,
            collapsed: false,
            category,
            max_output_len: 500,
            diff: None,
            progress: Some(ToolProgress::new("Running...")),
            syntax_hint: SyntaxHint::Plain,
            show_full_output: false,
        }
    }

    /// Set the input summary
    pub fn with_input(mut self, summary: impl Into<String>) -> Self {
        self.input_summary = summary.into();
        self
    }

    /// Add a parameter
    pub fn with_param(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.params.push(ToolParam::new(name, value));
        self
    }

    /// Add multiple parameters from a map
    pub fn with_params(mut self, params: HashMap<String, String>) -> Self {
        for (k, v) in params {
            self.params.push(ToolParam::new(k, v));
        }
        self
    }

    /// Set a file diff
    pub fn with_diff(mut self, diff: FileDiff) -> Self {
        self.diff = Some(diff);
        self
    }

    /// Set the max output length
    pub fn with_max_output_len(mut self, len: usize) -> Self {
        self.max_output_len = len;
        self
    }

    /// Update progress state
    pub fn set_progress(&mut self, progress: ToolProgress) {
        self.progress = Some(progress);
    }

    /// Advance progress spinner
    pub fn tick_progress(&mut self) {
        if let Some(ref mut p) = self.progress {
            p.tick();
        }
    }

    /// Mark as completed
    pub fn complete(&mut self, output: String, duration_ms: u64) {
        self.syntax_hint = SyntaxHint::infer(&self.name, &output);
        self.status = ToolStatus::Completed;
        self.output = Some(output);
        self.duration_ms = Some(duration_ms);
        self.progress = None;
    }

    /// Mark as failed
    pub fn fail(&mut self, error: String) {
        self.status = ToolStatus::Failed;
        self.error = Some(error);
        self.progress = None;
    }

    /// Mark as failed with duration
    pub fn fail_with_duration(&mut self, error: String, duration_ms: u64) {
        self.status = ToolStatus::Failed;
        self.error = Some(error);
        self.duration_ms = Some(duration_ms);
        self.progress = None;
    }

    /// Toggle collapsed state
    pub fn toggle_collapsed(&mut self) {
        self.collapsed = !self.collapsed;
    }

    /// Toggle show_full_output
    pub fn toggle_show_full(&mut self) {
        self.show_full_output = !self.show_full_output;
    }

    /// Whether the output is truncated and "show more" should be available
    pub fn is_output_truncated(&self) -> bool {
        if self.show_full_output {
            return false;
        }
        self.output
            .as_ref()
            .map(|o| o.len() > self.max_output_len)
            .unwrap_or(false)
    }

    /// Get the status icon
    pub fn status_icon(&self) -> &str {
        match self.status {
            ToolStatus::Running => "\u{27F3}",   // rotating arrow
            ToolStatus::Completed => "\u{2713}",  // check mark
            ToolStatus::Failed => "\u{2717}",     // X mark
        }
    }

    /// Get the category icon
    pub fn category_icon(&self) -> &str {
        self.category.icon()
    }

    /// Format duration for display
    pub fn duration_display(&self) -> String {
        match self.duration_ms {
            Some(ms) if ms < 1000 => format!("{}ms", ms),
            Some(ms) => format!("{:.1}s", ms as f64 / 1000.0),
            None => String::new(),
        }
    }

    /// Render the header line (always shown)
    pub fn render_header(&self) -> String {
        let status_icon = self.status_icon();
        let cat_icon = self.category_icon();
        let category_label = self.category.label();
        let duration = self.duration_display();
        let dur_part = if duration.is_empty() {
            String::new()
        } else {
            format!(" ({})", duration)
        };
        let collapse_indicator = if self.collapsed { "\u{25B6}" } else { "\u{25BC}" };

        format!(
            "{} {} {} [{}] {}{}{}",
            collapse_indicator,
            status_icon,
            cat_icon,
            category_label,
            self.name,
            if self.input_summary.is_empty() {
                String::new()
            } else {
                format!(": {}", self.input_summary)
            },
            dur_part,
        )
    }

    /// Render parameters section
    pub fn render_params(&self) -> String {
        if self.params.is_empty() {
            return String::new();
        }
        let mut lines = Vec::new();
        for p in &self.params {
            let trunc_marker = if p.truncated { " [...]" } else { "" };
            lines.push(format!("  {}: {}{}", p.name, p.value, trunc_marker));
        }
        lines.join("\n")
    }

    /// Render the progress section (for running tools)
    fn render_progress_section(&self) -> String {
        if let Some(ref progress) = self.progress {
            progress.render()
        } else {
            String::new()
        }
    }

    /// Render the diff section
    fn render_diff_section(&self) -> String {
        if let Some(ref diff) = self.diff {
            diff.render()
        } else {
            String::new()
        }
    }

    /// Render the output/error section with truncation
    fn render_result_section(&self) -> String {
        if let Some(ref err) = self.error {
            let preview = if err.len() > self.max_output_len && !self.show_full_output {
                format!("{}...", &err[..self.max_output_len])
            } else {
                err.clone()
            };
            return format!("  ERROR: {}", preview);
        }
        if let Some(ref output) = self.output {
            let effective_max = if self.show_full_output { usize::MAX } else { self.max_output_len };
            let preview = if output.len() > effective_max {
                format!(
                    "{}...\n  [truncated, {} total bytes - press 'e' to expand]",
                    &output[..effective_max],
                    output.len()
                )
            } else {
                output.clone()
            };
            return format!("  {}", preview);
        }
        String::new()
    }

    /// Full render (header + optional expanded content)
    pub fn render(&self) -> String {
        let header = self.render_header();
        if self.collapsed {
            return header;
        }

        let mut parts = vec![header];

        // Progress (for running tools)
        if self.status == ToolStatus::Running {
            let progress = self.render_progress_section();
            if !progress.is_empty() {
                parts.push(progress);
            }
        }

        let params = self.render_params();
        if !params.is_empty() {
            parts.push(params);
        }

        // Diff section
        let diff = self.render_diff_section();
        if !diff.is_empty() {
            parts.push(diff);
        }

        let result = self.render_result_section();
        if !result.is_empty() {
            parts.push(result);
        }

        parts.join("\n")
    }

    /// Render compact single-line summary
    pub fn render_compact(&self) -> String {
        let icon = self.status_icon();
        let cat_icon = self.category_icon();
        let duration = self.duration_display();
        let dur_part = if duration.is_empty() {
            String::new()
        } else {
            format!(" ({})", duration)
        };
        format!("{} {} {}: {}{}", icon, cat_icon, self.name, self.input_summary, dur_part)
    }
}

/// Tool view group manager
pub struct ToolViewGroup {
    tools: Vec<ToolView>,
}

impl ToolViewGroup {
    pub fn new() -> Self {
        Self { tools: Vec::new() }
    }

    /// Add a tool view
    pub fn add(&mut self, view: ToolView) {
        self.tools.push(view);
    }

    /// Update a tool view by ID
    pub fn update(&mut self, id: &str, f: impl FnOnce(&mut ToolView)) {
        if let Some(view) = self.tools.iter_mut().find(|v| v.id == id) {
            f(view);
        }
    }

    /// Get a tool view by ID
    pub fn get(&self, id: &str) -> Option<&ToolView> {
        self.tools.iter().find(|v| v.id == id)
    }

    /// Get a mutable tool view by ID
    pub fn get_mut(&mut self, id: &str) -> Option<&mut ToolView> {
        self.tools.iter_mut().find(|v| v.id == id)
    }

    /// Tick all running tool progress spinners
    pub fn tick_running(&mut self) {
        for tool in &mut self.tools {
            if tool.status == ToolStatus::Running {
                tool.tick_progress();
            }
        }
    }

    /// Render all tool views
    pub fn render_all(&self) -> String {
        self.tools.iter().map(|v| v.render()).collect::<Vec<_>>().join("\n\n")
    }

    /// Render compact summary of all tools
    pub fn render_compact(&self) -> String {
        self.tools.iter().map(|v| v.render_compact()).collect::<Vec<_>>().join("\n")
    }

    /// Count tools currently running
    pub fn running_count(&self) -> usize {
        self.tools.iter().filter(|v| v.status == ToolStatus::Running).count()
    }

    /// Count completed tools
    pub fn completed_count(&self) -> usize {
        self.tools.iter().filter(|v| v.status == ToolStatus::Completed).count()
    }

    /// Count failed tools
    pub fn failed_count(&self) -> usize {
        self.tools.iter().filter(|v| v.status == ToolStatus::Failed).count()
    }

    /// Get all tool views
    pub fn tools(&self) -> &[ToolView] {
        &self.tools
    }

    /// Total count
    pub fn len(&self) -> usize {
        self.tools.len()
    }

    /// Check if empty
    pub fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }

    /// Collapse all tool views
    pub fn collapse_all(&mut self) {
        for tool in &mut self.tools {
            tool.collapsed = true;
        }
    }

    /// Expand all tool views
    pub fn expand_all(&mut self) {
        for tool in &mut self.tools {
            tool.collapsed = false;
        }
    }

    /// Toggle collapsed state on a tool by ID
    pub fn toggle_collapsed(&mut self, id: &str) {
        if let Some(view) = self.tools.iter_mut().find(|v| v.id == id) {
            view.toggle_collapsed();
        }
    }

    /// Get tools filtered by status
    pub fn by_status(&self, status: &ToolStatus) -> Vec<&ToolView> {
        self.tools.iter().filter(|v| &v.status == status).collect()
    }

    /// Get tools filtered by category
    pub fn by_category(&self, category: ToolCategory) -> Vec<&ToolView> {
        self.tools.iter().filter(|v| v.category == category).collect()
    }

    /// Get the last N tools
    pub fn last_n(&self, n: usize) -> &[ToolView] {
        let start = self.tools.len().saturating_sub(n);
        &self.tools[start..]
    }

    /// Summary line: "3 tools: 2 completed, 1 running"
    pub fn summary(&self) -> String {
        let total = self.len();
        let running = self.running_count();
        let completed = self.completed_count();
        let failed = self.failed_count();
        let mut parts = Vec::new();
        if completed > 0 {
            parts.push(format!("{} completed", completed));
        }
        if running > 0 {
            parts.push(format!("{} running", running));
        }
        if failed > 0 {
            parts.push(format!("{} failed", failed));
        }
        format!("{} tools: {}", total, parts.join(", "))
    }

    /// Total execution time of all completed tools
    pub fn total_duration_ms(&self) -> u64 {
        self.tools
            .iter()
            .filter_map(|v| v.duration_ms)
            .sum()
    }

    /// Total duration as a display string
    pub fn total_duration_display(&self) -> String {
        let ms = self.total_duration_ms();
        if ms == 0 {
            return String::new();
        }
        if ms < 1000 {
            format!("{}ms", ms)
        } else {
            format!("{:.1}s", ms as f64 / 1000.0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tool_view_new_sets_category() {
        let tv = ToolView::new("Read", "1");
        assert_eq!(tv.category, ToolCategory::FileSystem);
        assert_eq!(tv.status, ToolStatus::Running);
        assert!(tv.progress.is_some());
    }

    #[test]
    fn test_tool_view_complete() {
        let mut tv = ToolView::new("Bash", "2").with_input("ls -la");
        tv.complete("file list".into(), 150);
        assert_eq!(tv.status, ToolStatus::Completed);
        assert_eq!(tv.duration_display(), "150ms");
        assert!(tv.render().contains("\u{2713}"));
        assert!(tv.progress.is_none());
    }

    #[test]
    fn test_tool_view_fail() {
        let mut tv = ToolView::new("Bash", "3");
        tv.fail("command not found".into());
        assert_eq!(tv.status, ToolStatus::Failed);
        assert!(tv.render().contains("\u{2717}"));
        assert!(tv.render().contains("command not found"));
    }

    #[test]
    fn test_tool_view_collapsed() {
        let mut tv = ToolView::new("Read", "4");
        tv.complete("long output here".into(), 100);
        assert!(!tv.collapsed);
        assert!(tv.render().contains("long output here"));
        tv.toggle_collapsed();
        assert!(tv.collapsed);
        assert!(!tv.render().contains("long output here"));
    }

    #[test]
    fn test_tool_view_params() {
        let tv = ToolView::new("Edit", "5")
            .with_param("file", "main.rs")
            .with_param("line", "42");
        let params = tv.render_params();
        assert!(params.contains("file: main.rs"));
        assert!(params.contains("line: 42"));
    }

    #[test]
    fn test_tool_category_classification() {
        assert_eq!(ToolCategory::from_tool_name("Read"), ToolCategory::FileSystem);
        assert_eq!(ToolCategory::from_tool_name("Bash"), ToolCategory::Shell);
        assert_eq!(ToolCategory::from_tool_name("Grep"), ToolCategory::Search);
        assert_eq!(ToolCategory::from_tool_name("git_commit"), ToolCategory::VersionControl);
        assert_eq!(ToolCategory::from_tool_name("Unknown"), ToolCategory::Other);
    }

    #[test]
    fn test_tool_category_icons() {
        assert!(!ToolCategory::FileSystem.icon().is_empty());
        assert!(!ToolCategory::Shell.icon().is_empty());
        assert!(!ToolCategory::Search.icon().is_empty());
        assert!(!ToolCategory::Communication.icon().is_empty());
        assert!(!ToolCategory::VersionControl.icon().is_empty());
        assert!(!ToolCategory::Other.icon().is_empty());
    }

    #[test]
    fn test_tool_view_group_operations() {
        let mut group = ToolViewGroup::new();
        assert!(group.is_empty());
        group.add(ToolView::new("Read", "1"));
        group.add(ToolView::new("Bash", "2"));
        assert_eq!(group.len(), 2);
        assert_eq!(group.running_count(), 2);
        group.update("1", |v| v.complete("ok".into(), 50));
        assert_eq!(group.running_count(), 1);
        assert_eq!(group.completed_count(), 1);
    }

    #[test]
    fn test_tool_view_group_summary() {
        let mut group = ToolViewGroup::new();
        group.add(ToolView::new("Read", "1"));
        group.add(ToolView::new("Bash", "2"));
        group.update("1", |v| v.complete("ok".into(), 50));
        let summary = group.summary();
        assert!(summary.contains("2 tools"));
        assert!(summary.contains("1 completed"));
        assert!(summary.contains("1 running"));
    }

    #[test]
    fn test_tool_view_group_collapse_expand() {
        let mut group = ToolViewGroup::new();
        group.add(ToolView::new("Read", "1"));
        group.add(ToolView::new("Bash", "2"));
        group.collapse_all();
        assert!(group.tools().iter().all(|t| t.collapsed));
        group.expand_all();
        assert!(group.tools().iter().all(|t| !t.collapsed));
    }

    #[test]
    fn test_tool_view_duration_formats() {
        let mut tv = ToolView::new("Read", "1");
        tv.complete("ok".into(), 500);
        assert_eq!(tv.duration_display(), "500ms");

        let mut tv2 = ToolView::new("Bash", "2");
        tv2.complete("ok".into(), 2500);
        assert_eq!(tv2.duration_display(), "2.5s");
    }

    #[test]
    fn test_tool_param_truncation() {
        let long_val = "x".repeat(300);
        let param = ToolParam::new("data", long_val);
        assert!(param.truncated);
        assert!(param.value.ends_with("..."));
        assert!(param.value.len() < 210);
    }

    #[test]
    fn test_tool_view_render_compact() {
        let tv = ToolView::new("Read", "1").with_input("main.rs");
        let compact = tv.render_compact();
        assert!(compact.contains("Read"));
        assert!(compact.contains("main.rs"));
    }

    // ── new feature tests ──

    #[test]
    fn test_diff_hunk_render() {
        let mut hunk = DiffHunk::new(10, 10);
        hunk.old_lines.push("old line".into());
        hunk.new_lines.push("new line".into());
        let rendered = hunk.render();
        assert!(rendered.contains("@@ -10,1 +10,1 @@"));
        assert!(rendered.contains("- old line"));
        assert!(rendered.contains("+ new line"));
    }

    #[test]
    fn test_file_diff_render() {
        let mut diff = FileDiff::new("src/main.rs");
        let mut hunk = DiffHunk::new(1, 1);
        hunk.old_lines.push("fn old()".into());
        hunk.new_lines.push("fn new()".into());
        diff.add_hunk(hunk);
        let rendered = diff.render();
        assert!(rendered.contains("--- a/src/main.rs"));
        assert!(rendered.contains("+++ b/src/main.rs"));
        assert!(rendered.contains("- fn old()"));
        assert!(rendered.contains("+ fn new()"));
    }

    #[test]
    fn test_file_diff_total_changed() {
        let mut diff = FileDiff::new("file.rs");
        let mut h = DiffHunk::new(1, 1);
        h.old_lines.push("a".into());
        h.old_lines.push("b".into());
        h.new_lines.push("c".into());
        diff.add_hunk(h);
        assert_eq!(diff.total_changed(), 3);
    }

    #[test]
    fn test_tool_view_with_diff() {
        let diff = FileDiff::new("test.rs");
        let tv = ToolView::new("Edit", "1").with_diff(diff);
        assert!(tv.diff.is_some());
    }

    #[test]
    fn test_tool_progress_render() {
        let p = ToolProgress::new("Searching files...")
            .with_percent(50)
            .with_elapsed(1200);
        let rendered = p.render();
        assert!(rendered.contains("Searching files..."));
        assert!(rendered.contains("50%"));
        assert!(rendered.contains("1.2s"));
    }

    #[test]
    fn test_tool_progress_spinner_tick() {
        let mut p = ToolProgress::new("Working...");
        let c1 = p.spinner_char();
        p.tick();
        let c2 = p.spinner_char();
        assert_ne!(c1, c2);
    }

    #[test]
    fn test_progress_shown_when_running() {
        let tv = ToolView::new("Bash", "1");
        assert_eq!(tv.status, ToolStatus::Running);
        let rendered = tv.render();
        assert!(rendered.contains("Running..."));
    }

    #[test]
    fn test_syntax_hint_infer() {
        assert_eq!(SyntaxHint::infer("edit", ""), SyntaxHint::Diff);
        assert_eq!(SyntaxHint::infer("grep", ""), SyntaxHint::FilePaths);
        assert_eq!(SyntaxHint::infer("read", "{\"key\": 1}"), SyntaxHint::Json);
        assert_eq!(SyntaxHint::infer("bash", "hello"), SyntaxHint::Plain);
    }

    #[test]
    fn test_output_truncation_show_more() {
        let mut tv = ToolView::new("Bash", "1").with_max_output_len(10);
        tv.complete("a".repeat(100), 50);
        assert!(tv.is_output_truncated());
        let rendered = tv.render();
        assert!(rendered.contains("truncated"));
        assert!(rendered.contains("expand"));

        tv.toggle_show_full();
        assert!(!tv.is_output_truncated());
        let rendered_full = tv.render();
        assert!(!rendered_full.contains("truncated"));
    }

    #[test]
    fn test_error_display_with_red_label() {
        let mut tv = ToolView::new("Bash", "1");
        tv.fail("Permission denied".into());
        let rendered = tv.render();
        assert!(rendered.contains("ERROR:"));
        assert!(rendered.contains("Permission denied"));
    }

    #[test]
    fn test_header_contains_category_icon() {
        let tv = ToolView::new("Bash", "1").with_input("echo hi");
        let header = tv.render_header();
        assert!(header.contains(ToolCategory::Shell.icon()));
    }

    #[test]
    fn test_group_by_status() {
        let mut group = ToolViewGroup::new();
        group.add(ToolView::new("Read", "1"));
        group.add(ToolView::new("Bash", "2"));
        group.update("1", |v| v.complete("ok".into(), 50));
        let completed = group.by_status(&ToolStatus::Completed);
        assert_eq!(completed.len(), 1);
        let running = group.by_status(&ToolStatus::Running);
        assert_eq!(running.len(), 1);
    }

    #[test]
    fn test_group_by_category() {
        let mut group = ToolViewGroup::new();
        group.add(ToolView::new("Read", "1"));
        group.add(ToolView::new("Write", "2"));
        group.add(ToolView::new("Bash", "3"));
        let fs = group.by_category(ToolCategory::FileSystem);
        assert_eq!(fs.len(), 2);
        let shell = group.by_category(ToolCategory::Shell);
        assert_eq!(shell.len(), 1);
    }

    #[test]
    fn test_group_last_n() {
        let mut group = ToolViewGroup::new();
        for i in 0..5 {
            group.add(ToolView::new("Read", format!("{}", i)));
        }
        let last2 = group.last_n(2);
        assert_eq!(last2.len(), 2);
        assert_eq!(last2[0].id, "3");
        assert_eq!(last2[1].id, "4");
    }

    #[test]
    fn test_group_total_duration() {
        let mut group = ToolViewGroup::new();
        group.add(ToolView::new("Read", "1"));
        group.add(ToolView::new("Bash", "2"));
        group.update("1", |v| v.complete("ok".into(), 100));
        group.update("2", |v| v.complete("ok".into(), 250));
        assert_eq!(group.total_duration_ms(), 350);
        assert_eq!(group.total_duration_display(), "350ms");
    }

    #[test]
    fn test_group_get_mut() {
        let mut group = ToolViewGroup::new();
        group.add(ToolView::new("Read", "1"));
        let tv = group.get_mut("1");
        assert!(tv.is_some());
        tv.unwrap().input_summary = "modified".into();
        assert_eq!(group.get("1").unwrap().input_summary, "modified");
    }

    #[test]
    fn test_group_tick_running() {
        let mut group = ToolViewGroup::new();
        group.add(ToolView::new("Bash", "1"));
        // Should not panic
        group.tick_running();
    }

    #[test]
    fn test_tool_view_fail_with_duration() {
        let mut tv = ToolView::new("Bash", "1");
        tv.fail_with_duration("timeout".into(), 5000);
        assert_eq!(tv.status, ToolStatus::Failed);
        assert_eq!(tv.duration_display(), "5.0s");
    }
}
