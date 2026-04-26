//! Token 超限警告
//!
//! 对标 CC: `components/messages/TokenWarning`

use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Paragraph};

/// Token 使用级别
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenUsageLevel {
    Normal,
    Warning,
    Critical,
    Exceeded,
}

/// Token 警告组件
pub struct TokenWarning {
    pub current_tokens: usize,
    pub max_tokens: usize,
    pub warning_threshold: f64,
    pub critical_threshold: f64,
}

impl TokenWarning {
    pub fn new(max_tokens: usize) -> Self {
        Self {
            current_tokens: 0,
            max_tokens,
            warning_threshold: 0.75,
            critical_threshold: 0.90,
        }
    }

    pub fn update(&mut self, tokens: usize) {
        self.current_tokens = tokens;
    }

    pub fn level(&self) -> TokenUsageLevel {
        let ratio = self.current_tokens as f64 / self.max_tokens as f64;
        if ratio >= 1.0 {
            TokenUsageLevel::Exceeded
        } else if ratio >= self.critical_threshold {
            TokenUsageLevel::Critical
        } else if ratio >= self.warning_threshold {
            TokenUsageLevel::Warning
        } else {
            TokenUsageLevel::Normal
        }
    }

    pub fn usage_percent(&self) -> f64 {
        (self.current_tokens as f64 / self.max_tokens as f64) * 100.0
    }

    pub fn remaining(&self) -> usize {
        self.max_tokens.saturating_sub(self.current_tokens)
    }

    pub fn should_show(&self) -> bool {
        self.level() != TokenUsageLevel::Normal
    }

    /// 格式化为状态栏文本
    pub fn format_status(&self) -> Option<String> {
        match self.level() {
            TokenUsageLevel::Normal => None,
            TokenUsageLevel::Warning => Some(format!(
                "Tokens: {:.0}% ({}/{})",
                self.usage_percent(),
                self.current_tokens,
                self.max_tokens
            )),
            TokenUsageLevel::Critical => Some(format!(
                "TOKENS: {:.0}% — consider /compact",
                self.usage_percent()
            )),
            TokenUsageLevel::Exceeded => Some(format!(
                "TOKEN LIMIT EXCEEDED — auto-compact will trigger"
            )),
        }
    }

    pub fn render(&self, area: Rect, buf: &mut Buffer) {
        if !self.should_show() {
            return;
        }

        let color = match self.level() {
            TokenUsageLevel::Warning => Color::Yellow,
            TokenUsageLevel::Critical => Color::Red,
            TokenUsageLevel::Exceeded => Color::LightRed,
            TokenUsageLevel::Normal => return,
        };

        let bar_width = area.width.saturating_sub(2) as f64;
        let filled = (bar_width * self.current_tokens as f64 / self.max_tokens as f64)
            .min(bar_width) as usize;

        let bar: String = format!(
            "[{}{}]",
            "█".repeat(filled),
            "░".repeat((bar_width as usize).saturating_sub(filled))
        );

        let text = self.format_status().unwrap_or_default();

        let lines = vec![
            Line::from(Span::styled(&text, Style::default().fg(color).bold())),
            Line::from(Span::styled(bar, Style::default().fg(color))),
        ];

        let paragraph = Paragraph::new(lines).block(
            Block::default()
                .title(" Token Usage ")
                .borders(Borders::TOP),
        );

        paragraph.render(area, buf);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_levels() {
        let mut w = TokenWarning::new(100000);
        w.update(50000);
        assert_eq!(w.level(), TokenUsageLevel::Normal);

        w.update(80000);
        assert_eq!(w.level(), TokenUsageLevel::Warning);

        w.update(95000);
        assert_eq!(w.level(), TokenUsageLevel::Critical);

        w.update(110000);
        assert_eq!(w.level(), TokenUsageLevel::Exceeded);
    }

    #[test]
    fn test_should_show() {
        let mut w = TokenWarning::new(100000);
        w.update(50000);
        assert!(!w.should_show());
        w.update(80000);
        assert!(w.should_show());
    }

    #[test]
    fn test_remaining() {
        let mut w = TokenWarning::new(100000);
        w.update(60000);
        assert_eq!(w.remaining(), 40000);
    }

    #[test]
    fn test_format_status() {
        let mut w = TokenWarning::new(100000);
        w.update(50000);
        assert!(w.format_status().is_none());

        w.update(80000);
        assert!(w.format_status().unwrap().contains("80%"));
    }
}
