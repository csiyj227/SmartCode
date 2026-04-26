//! 压缩摘要渲染
//!
//! 对标 CC: `components/messages/CompactSummary`

use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};

/// 压缩摘要项
#[derive(Debug, Clone)]
pub struct SummaryItem {
    pub label: String,
    pub value: String,
    pub highlight: bool,
}

/// 压缩摘要视图
pub struct CompactSummaryView {
    pub title: String,
    pub items: Vec<SummaryItem>,
}

impl CompactSummaryView {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            items: Vec::new(),
        }
    }

    pub fn add(&mut self, label: impl Into<String>, value: impl Into<String>) {
        self.items.push(SummaryItem {
            label: label.into(),
            value: value.into(),
            highlight: false,
        });
    }

    pub fn add_highlighted(&mut self, label: impl Into<String>, value: impl Into<String>) {
        self.items.push(SummaryItem {
            label: label.into(),
            value: value.into(),
            highlight: true,
        });
    }

    /// 格式化为紧凑文本
    pub fn format_text(&self) -> String {
        let mut lines = vec![format!("--- {} ---", self.title)];
        for item in &self.items {
            lines.push(format!("{}: {}", item.label, item.value));
        }
        lines.join("\n")
    }

    pub fn render(&self, area: Rect, buf: &mut Buffer) {
        let mut lines = Vec::new();

        for item in &self.items {
            let style = if item.highlight {
                Style::default().fg(Color::Yellow).bold()
            } else {
                Style::default()
            };
            lines.push(Line::from(vec![
                Span::styled(format!("{}: ", item.label), Style::default().fg(Color::Cyan)),
                Span::styled(&item.value, style),
            ]));
        }

        let paragraph = Paragraph::new(lines)
            .block(Block::default().title(format!(" {} ", self.title)).borders(Borders::ALL))
            .wrap(Wrap { trim: true });

        paragraph.render(area, buf);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_add_items() {
        let mut view = CompactSummaryView::new("Session");
        view.add("Turns", "5");
        view.add("Tokens", "12345");
        assert_eq!(view.items.len(), 2);
    }

    #[test]
    fn test_format_text() {
        let mut view = CompactSummaryView::new("Stats");
        view.add("A", "1");
        view.add("B", "2");
        let text = view.format_text();
        assert!(text.contains("--- Stats ---"));
        assert!(text.contains("A: 1"));
    }
}
