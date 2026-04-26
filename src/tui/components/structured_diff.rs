//! 结构化 diff 视图
//!
//! 对标 CC: `components/messages/StructuredDiff`

use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Paragraph};

/// Diff 行类型
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffLineType {
    Context,
    Added,
    Removed,
    Header,
}

/// Diff 行
#[derive(Debug, Clone)]
pub struct DiffLine {
    pub line_type: DiffLineType,
    pub content: String,
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
}

/// 结构化 Diff 视图
pub struct StructuredDiffView {
    pub file_path: String,
    pub lines: Vec<DiffLine>,
    scroll: usize,
}

impl StructuredDiffView {
    pub fn new(file_path: impl Into<String>) -> Self {
        Self {
            file_path: file_path.into(),
            lines: Vec::new(),
            scroll: 0,
        }
    }

    /// 从统一 diff 文本解析
    pub fn from_unified(file_path: &str, diff_text: &str) -> Self {
        let mut view = Self::new(file_path);

        for line in diff_text.lines() {
            let (line_type, content) = if line.starts_with("@@") {
                (DiffLineType::Header, line.to_string())
            } else if line.starts_with('+') {
                (DiffLineType::Added, line[1..].to_string())
            } else if line.starts_with('-') {
                (DiffLineType::Removed, line[1..].to_string())
            } else if line.starts_with(' ') {
                (DiffLineType::Context, line[1..].to_string())
            } else {
                (DiffLineType::Context, line.to_string())
            };

            view.lines.push(DiffLine {
                line_type,
                content,
                old_line: None,
                new_line: None,
            });
        }

        view
    }

    pub fn scroll_down(&mut self) {
        if self.scroll < self.lines.len().saturating_sub(1) {
            self.scroll += 1;
        }
    }

    pub fn scroll_up(&mut self) {
        self.scroll = self.scroll.saturating_sub(1);
    }

    /// 统计变更
    pub fn stats(&self) -> DiffStats {
        let added = self.lines.iter().filter(|l| l.line_type == DiffLineType::Added).count();
        let removed = self.lines.iter().filter(|l| l.line_type == DiffLineType::Removed).count();
        DiffStats { added, removed }
    }

    pub fn render(&self, area: Rect, buf: &mut Buffer) {
        let visible_lines = area.height.saturating_sub(2) as usize;
        let mut spans = Vec::new();

        for line in self.lines.iter().skip(self.scroll).take(visible_lines) {
            let (prefix, style) = match line.line_type {
                DiffLineType::Added => ("+", Style::default().fg(Color::Green)),
                DiffLineType::Removed => ("-", Style::default().fg(Color::Red)),
                DiffLineType::Header => ("@", Style::default().fg(Color::Cyan)),
                DiffLineType::Context => (" ", Style::default()),
            };
            spans.push(Line::from(Span::styled(
                format!("{}{}", prefix, line.content),
                style,
            )));
        }

        let stats = self.stats();
        let title = format!(
            " {} (+{} -{}) ",
            self.file_path, stats.added, stats.removed
        );

        let paragraph = Paragraph::new(spans).block(
            Block::default()
                .title(title)
                .borders(Borders::ALL),
        );

        paragraph.render(area, buf);
    }
}

/// Diff 统计
#[derive(Debug, Clone)]
pub struct DiffStats {
    pub added: usize,
    pub removed: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_from_unified() {
        let diff = "@@ -1,3 +1,3 @@\n-old line\n+new line\n context";
        let view = StructuredDiffView::from_unified("test.rs", diff);
        assert_eq!(view.lines.len(), 4);
        assert_eq!(view.lines[0].line_type, DiffLineType::Header);
        assert_eq!(view.lines[1].line_type, DiffLineType::Removed);
        assert_eq!(view.lines[2].line_type, DiffLineType::Added);
        assert_eq!(view.lines[3].line_type, DiffLineType::Context);
    }

    #[test]
    fn test_stats() {
        let diff = "-removed\n+added1\n+added2\n context";
        let view = StructuredDiffView::from_unified("f.rs", diff);
        let stats = view.stats();
        assert_eq!(stats.added, 2);
        assert_eq!(stats.removed, 1);
    }

    #[test]
    fn test_scroll() {
        let mut view = StructuredDiffView::new("f.rs");
        for i in 0..20 {
            view.lines.push(DiffLine {
                line_type: DiffLineType::Context,
                content: format!("line {}", i),
                old_line: None,
                new_line: None,
            });
        }
        view.scroll_down();
        assert_eq!(view.scroll, 1);
        view.scroll_up();
        assert_eq!(view.scroll, 0);
    }
}
