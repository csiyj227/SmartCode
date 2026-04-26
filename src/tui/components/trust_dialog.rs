//! 首次连接信任确认弹窗
//!
//! 对标 CC: `components/permissions/TrustDialog`

use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};

/// 信任级别
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrustLevel {
    Untrusted,
    AskEveryTime,
    TrustForSession,
    TrustPermanently,
}

/// 信任弹窗
pub struct TrustDialog {
    pub visible: bool,
    pub source: String,
    pub description: String,
    selected: usize,
    pub result: Option<TrustLevel>,
}

impl TrustDialog {
    pub fn new() -> Self {
        Self {
            visible: false,
            source: String::new(),
            description: String::new(),
            selected: 1,
            result: None,
        }
    }

    pub fn show(&mut self, source: impl Into<String>, description: impl Into<String>) {
        self.source = source.into();
        self.description = description.into();
        self.visible = true;
        self.selected = 1;
        self.result = None;
    }

    pub fn dismiss(&mut self) {
        self.visible = false;
    }

    pub fn select_up(&mut self) {
        if self.selected > 0 {
            self.selected -= 1;
        }
    }

    pub fn select_down(&mut self) {
        if self.selected < 3 {
            self.selected += 1;
        }
    }

    pub fn confirm(&mut self) {
        self.result = Some(match self.selected {
            0 => TrustLevel::Untrusted,
            1 => TrustLevel::AskEveryTime,
            2 => TrustLevel::TrustForSession,
            3 => TrustLevel::TrustPermanently,
            _ => TrustLevel::AskEveryTime,
        });
        self.visible = false;
    }

    pub fn take_result(&mut self) -> Option<TrustLevel> {
        self.result.take()
    }

    pub fn render(&self, area: Rect, buf: &mut Buffer) {
        if !self.visible {
            return;
        }

        let dialog_width = 50.min(area.width.saturating_sub(4));
        let dialog_height = 12.min(area.height.saturating_sub(4));
        let x = (area.width.saturating_sub(dialog_width)) / 2;
        let y = (area.height.saturating_sub(dialog_height)) / 2;
        let dialog_area = Rect::new(x, y, dialog_width, dialog_height);

        Clear.render(dialog_area, buf);

        let options = [
            ("Deny", "Block this connection"),
            ("Ask every time", "Prompt for each action"),
            ("Trust for session", "Allow until session ends"),
            ("Trust permanently", "Always allow"),
        ];

        let mut lines = vec![
            Line::from(format!("Source: {}", self.source)),
            Line::from(""),
        ];

        for (i, (label, desc)) in options.iter().enumerate() {
            let marker = if i == self.selected { "▸ " } else { "  " };
            let style = if i == self.selected {
                Style::default().fg(Color::Yellow).bold()
            } else {
                Style::default()
            };
            lines.push(Line::from(Span::styled(
                format!("{}{} — {}", marker, label, desc),
                style,
            )));
        }

        lines.push(Line::from(""));
        lines.push(Line::from("↑↓ to select, Enter to confirm, Esc to deny"));

        let paragraph = Paragraph::new(lines)
            .block(
                Block::default()
                    .title(" Trust Confirmation ")
                    .borders(Borders::ALL),
            )
            .wrap(Wrap { trim: true });

        paragraph.render(dialog_area, buf);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_show_dismiss() {
        let mut dialog = TrustDialog::new();
        assert!(!dialog.visible);
        dialog.show("plugin-foo", "Access file system");
        assert!(dialog.visible);
        dialog.dismiss();
        assert!(!dialog.visible);
    }

    #[test]
    fn test_navigation() {
        let mut dialog = TrustDialog::new();
        dialog.show("test", "desc");
        assert_eq!(dialog.selected, 1);
        dialog.select_down();
        assert_eq!(dialog.selected, 2);
        dialog.select_up();
        assert_eq!(dialog.selected, 1);
    }

    #[test]
    fn test_confirm() {
        let mut dialog = TrustDialog::new();
        dialog.show("test", "desc");
        dialog.select_down(); // -> TrustForSession (index 2)
        dialog.confirm();
        assert!(!dialog.visible);
        assert_eq!(dialog.take_result(), Some(TrustLevel::TrustForSession));
    }
}
