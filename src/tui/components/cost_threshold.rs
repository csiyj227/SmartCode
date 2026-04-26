//! 费用阈值警告弹窗
//!
//! 对标 CC: `components/permissions/CostThresholdDialog`

use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};

/// 费用警告级别
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CostWarningLevel {
    Info,
    Warning,
    Critical,
}

/// 费用阈值弹窗
pub struct CostThresholdDialog {
    pub visible: bool,
    pub current_cost: f64,
    pub threshold: f64,
    pub level: CostWarningLevel,
    pub acknowledged: bool,
}

impl CostThresholdDialog {
    pub fn new(threshold: f64) -> Self {
        Self {
            visible: false,
            current_cost: 0.0,
            threshold,
            level: CostWarningLevel::Info,
            acknowledged: false,
        }
    }

    /// 检查并显示警告
    pub fn check_cost(&mut self, cost: f64) {
        self.current_cost = cost;
        let ratio = cost / self.threshold;

        if ratio >= 1.0 {
            self.level = CostWarningLevel::Critical;
            if !self.acknowledged {
                self.visible = true;
            }
        } else if ratio >= 0.8 {
            self.level = CostWarningLevel::Warning;
        } else {
            self.level = CostWarningLevel::Info;
        }
    }

    pub fn acknowledge(&mut self) {
        self.acknowledged = true;
        self.visible = false;
    }

    pub fn dismiss(&mut self) {
        self.visible = false;
    }

    pub fn render(&self, area: Rect, buf: &mut Buffer) {
        if !self.visible {
            return;
        }

        let w = 45.min(area.width.saturating_sub(4));
        let h = 8.min(area.height.saturating_sub(4));
        let x = (area.width.saturating_sub(w)) / 2;
        let y = (area.height.saturating_sub(h)) / 2;
        let dialog_area = Rect::new(x, y, w, h);

        Clear.render(dialog_area, buf);

        let color = match self.level {
            CostWarningLevel::Critical => Color::Red,
            CostWarningLevel::Warning => Color::Yellow,
            CostWarningLevel::Info => Color::White,
        };

        let lines = vec![
            Line::from(Span::styled(
                format!("Current cost: ${:.2}", self.current_cost),
                Style::default().fg(color).bold(),
            )),
            Line::from(format!("Threshold:    ${:.2}", self.threshold)),
            Line::from(""),
            Line::from("Continue using tokens beyond the threshold?"),
            Line::from(""),
            Line::from("Enter: Continue | Esc: Stop"),
        ];

        let paragraph = Paragraph::new(lines)
            .block(
                Block::default()
                    .title(" Cost Warning ")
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
    fn test_below_threshold() {
        let mut dialog = CostThresholdDialog::new(10.0);
        dialog.check_cost(5.0);
        assert!(!dialog.visible);
        assert_eq!(dialog.level, CostWarningLevel::Info);
    }

    #[test]
    fn test_warning_level() {
        let mut dialog = CostThresholdDialog::new(10.0);
        dialog.check_cost(8.5);
        assert_eq!(dialog.level, CostWarningLevel::Warning);
        assert!(!dialog.visible);
    }

    #[test]
    fn test_critical_shows_dialog() {
        let mut dialog = CostThresholdDialog::new(10.0);
        dialog.check_cost(12.0);
        assert_eq!(dialog.level, CostWarningLevel::Critical);
        assert!(dialog.visible);
    }

    #[test]
    fn test_acknowledge() {
        let mut dialog = CostThresholdDialog::new(10.0);
        dialog.check_cost(12.0);
        assert!(dialog.visible);
        dialog.acknowledge();
        assert!(!dialog.visible);
        // Should not show again after acknowledge
        dialog.check_cost(15.0);
        assert!(!dialog.visible);
    }
}
