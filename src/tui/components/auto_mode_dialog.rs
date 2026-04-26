//! 自动模式确认弹窗
//!
//! 对标 CC: `components/permissions/AutoModeOptInDialog`

use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};

/// 自动模式选择
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoModeChoice {
    EnableAutoMode,
    StayManual,
}

/// 自动模式确认弹窗
pub struct AutoModeDialog {
    pub visible: bool,
    selected: usize,
    pub result: Option<AutoModeChoice>,
}

impl AutoModeDialog {
    pub fn new() -> Self {
        Self {
            visible: false,
            selected: 0,
            result: None,
        }
    }

    pub fn show(&mut self) {
        self.visible = true;
        self.selected = 0;
        self.result = None;
    }

    pub fn toggle(&mut self) {
        self.selected = 1 - self.selected;
    }

    pub fn confirm(&mut self) {
        self.result = Some(if self.selected == 0 {
            AutoModeChoice::EnableAutoMode
        } else {
            AutoModeChoice::StayManual
        });
        self.visible = false;
    }

    pub fn dismiss(&mut self) {
        self.result = Some(AutoModeChoice::StayManual);
        self.visible = false;
    }

    pub fn take_result(&mut self) -> Option<AutoModeChoice> {
        self.result.take()
    }

    pub fn render(&self, area: Rect, buf: &mut Buffer) {
        if !self.visible {
            return;
        }

        let w = 50.min(area.width.saturating_sub(4));
        let h = 10.min(area.height.saturating_sub(4));
        let x = (area.width.saturating_sub(w)) / 2;
        let y = (area.height.saturating_sub(h)) / 2;
        let dialog_area = Rect::new(x, y, w, h);

        Clear.render(dialog_area, buf);

        let options = [
            "Enable auto mode (tools run without asking)",
            "Stay in manual mode (ask for each tool)",
        ];

        let mut lines = vec![
            Line::from("Would you like to enable auto mode?"),
            Line::from(""),
            Line::from("Auto mode allows tools to execute without"),
            Line::from("asking for permission each time."),
            Line::from(""),
        ];

        for (i, opt) in options.iter().enumerate() {
            let marker = if i == self.selected { "▸ " } else { "  " };
            let style = if i == self.selected {
                Style::default().fg(Color::Cyan).bold()
            } else {
                Style::default()
            };
            lines.push(Line::from(Span::styled(format!("{}{}", marker, opt), style)));
        }

        lines.push(Line::from(""));
        lines.push(Line::from("Tab to switch, Enter to confirm"));

        let paragraph = Paragraph::new(lines)
            .block(
                Block::default()
                    .title(" Auto Mode ")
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
    fn test_show_confirm_auto() {
        let mut dialog = AutoModeDialog::new();
        dialog.show();
        assert!(dialog.visible);
        dialog.confirm(); // selected=0 → EnableAutoMode
        assert!(!dialog.visible);
        assert_eq!(dialog.take_result(), Some(AutoModeChoice::EnableAutoMode));
    }

    #[test]
    fn test_toggle_confirm_manual() {
        let mut dialog = AutoModeDialog::new();
        dialog.show();
        dialog.toggle(); // → StayManual
        dialog.confirm();
        assert_eq!(dialog.take_result(), Some(AutoModeChoice::StayManual));
    }

    #[test]
    fn test_dismiss() {
        let mut dialog = AutoModeDialog::new();
        dialog.show();
        dialog.dismiss();
        assert!(!dialog.visible);
        assert_eq!(dialog.take_result(), Some(AutoModeChoice::StayManual));
    }
}
