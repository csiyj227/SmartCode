//! Rendering data model for a single chat message in the TUI.
//!
//! `MessageViewData` captures everything needed to display a message:
//! role, content, timestamps, tool-call sub-views, streaming state,
//! and collapse/expand toggles.

use std::time::Duration;

/// Status of a tool invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolStatus {
    Pending,
    Running,
    Success,
    Failed,
    Cancelled,
}

impl ToolStatus {
    /// A short sigil for compact display.
    pub fn icon(&self) -> &'static str {
        match self {
            Self::Pending => "...",
            Self::Running => ">>>",
            Self::Success => "[ok]",
            Self::Failed => "[!!]",
            Self::Cancelled => "[--]",
        }
    }
}

/// View model for a single tool call inside a message.
#[derive(Debug, Clone)]
pub struct ToolCallView {
    pub tool_name: String,
    pub status: ToolStatus,
    pub summary: String,
    pub duration: Option<Duration>,
    pub is_expanded: bool,
}

impl ToolCallView {
    /// Render a compact one-line summary, e.g. `[ok] Read file.rs (120ms)`.
    pub fn render_line(&self) -> String {
        let dur = self
            .duration
            .map(|d| format!(" ({:.0?})", d))
            .unwrap_or_default();
        format!(
            "{} {} {}{}",
            self.status.icon(),
            self.tool_name,
            self.summary,
            dur,
        )
    }
}

/// View model for a complete chat message.
#[derive(Debug, Clone)]
pub struct MessageViewData {
    pub role: String,
    pub content: String,
    pub timestamp: Option<String>,
    pub tool_calls: Vec<ToolCallView>,
    pub tokens: Option<usize>,
    pub is_streaming: bool,
    pub is_collapsed: bool,
}

impl MessageViewData {
    /// Create a new view with the given role and content.
    pub fn new(role: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: role.into(),
            content: content.into(),
            timestamp: None,
            tool_calls: Vec::new(),
            tokens: None,
            is_streaming: false,
            is_collapsed: false,
        }
    }

    /// Toggle collapsed state of the entire message body.
    pub fn toggle_collapse(&mut self) {
        self.is_collapsed = !self.is_collapsed;
    }

    /// Toggle expand/collapse for a tool call by index.
    pub fn toggle_tool_expand(&mut self, index: usize) {
        if let Some(tc) = self.tool_calls.get_mut(index) {
            tc.is_expanded = !tc.is_expanded;
        }
    }

    /// Return the displayable content, respecting collapse state.
    pub fn formatted_content(&self) -> String {
        if self.is_collapsed {
            let preview = if self.content.len() > 60 {
                format!("{}...", &self.content[..60])
            } else {
                self.content.clone()
            };
            return preview;
        }
        self.content.clone()
    }

    /// Render the full message into a list of display lines.
    pub fn render(&self) -> Vec<String> {
        let mut lines = Vec::new();

        // Header line
        let mut header = format!("[{}]", self.role);
        if let Some(ts) = &self.timestamp {
            header.push_str(&format!(" {}", ts));
        }
        if let Some(tok) = self.tokens {
            header.push_str(&format!(" ({}tok)", tok));
        }
        if self.is_streaming {
            header.push_str(" ...");
        }
        lines.push(header);

        // Content
        let body = self.formatted_content();
        for line in body.lines() {
            lines.push(line.to_string());
        }

        // Tool calls
        for tc in &self.tool_calls {
            lines.push(tc.render_line());
        }

        lines
    }

    /// Estimate the rendered height in terminal rows.
    pub fn height(&self) -> usize {
        // header(1) + content lines + tool call lines
        let content_lines = if self.is_collapsed {
            1
        } else {
            self.content.lines().count().max(1)
        };
        1 + content_lines + self.tool_calls.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_defaults() {
        let mv = MessageViewData::new("user", "hello");
        assert_eq!(mv.role, "user");
        assert!(!mv.is_collapsed);
        assert!(!mv.is_streaming);
    }

    #[test]
    fn test_toggle_collapse() {
        let mut mv = MessageViewData::new("user", "hi");
        assert!(!mv.is_collapsed);
        mv.toggle_collapse();
        assert!(mv.is_collapsed);
        mv.toggle_collapse();
        assert!(!mv.is_collapsed);
    }

    #[test]
    fn test_formatted_content_collapsed_truncates() {
        let long = "a".repeat(100);
        let mut mv = MessageViewData::new("user", long);
        mv.toggle_collapse();
        let fc = mv.formatted_content();
        assert!(fc.ends_with("..."));
        assert!(fc.len() < 70);
    }

    #[test]
    fn test_render_includes_header() {
        let mut mv = MessageViewData::new("assistant", "response text");
        mv.timestamp = Some("12:00".into());
        mv.tokens = Some(42);
        let lines = mv.render();
        assert!(lines[0].contains("[assistant]"));
        assert!(lines[0].contains("12:00"));
        assert!(lines[0].contains("42tok"));
    }

    #[test]
    fn test_height_calculation() {
        let mut mv = MessageViewData::new("user", "line1\nline2\nline3");
        assert_eq!(mv.height(), 4); // 1 header + 3 content
        mv.tool_calls.push(ToolCallView {
            tool_name: "Read".into(),
            status: ToolStatus::Success,
            summary: "file.rs".into(),
            duration: Some(Duration::from_millis(50)),
            is_expanded: false,
        });
        assert_eq!(mv.height(), 5);
    }

    #[test]
    fn test_tool_status_icon() {
        assert_eq!(ToolStatus::Success.icon(), "[ok]");
        assert_eq!(ToolStatus::Failed.icon(), "[!!]");
        assert_eq!(ToolStatus::Running.icon(), ">>>");
    }

    #[test]
    fn test_tool_call_render_line() {
        let tc = ToolCallView {
            tool_name: "Bash".into(),
            status: ToolStatus::Success,
            summary: "ls".into(),
            duration: Some(Duration::from_millis(120)),
            is_expanded: false,
        };
        let line = tc.render_line();
        assert!(line.contains("[ok]"));
        assert!(line.contains("Bash"));
        assert!(line.contains("120ms"));
    }
}
