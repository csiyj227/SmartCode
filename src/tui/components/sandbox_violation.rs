//! 沙箱违规详情视图
//!
//! 对标 CC: `components/permissions/SandboxViolationView`

use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};

/// 违规类型
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViolationType {
    PathTraversal,
    ForbiddenCommand,
    NetworkAccess,
    PrivilegeEscalation,
    FileSystemWrite,
}

impl std::fmt::Display for ViolationType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ViolationType::PathTraversal => write!(f, "Path Traversal"),
            ViolationType::ForbiddenCommand => write!(f, "Forbidden Command"),
            ViolationType::NetworkAccess => write!(f, "Network Access"),
            ViolationType::PrivilegeEscalation => write!(f, "Privilege Escalation"),
            ViolationType::FileSystemWrite => write!(f, "File System Write"),
        }
    }
}

/// 违规记录
#[derive(Debug, Clone)]
pub struct Violation {
    pub violation_type: ViolationType,
    pub tool: String,
    pub detail: String,
    pub timestamp: String,
}

/// 沙箱违规视图
pub struct SandboxViolationView {
    violations: Vec<Violation>,
    scroll: usize,
}

impl SandboxViolationView {
    pub fn new() -> Self {
        Self {
            violations: Vec::new(),
            scroll: 0,
        }
    }

    pub fn add_violation(&mut self, violation: Violation) {
        self.violations.push(violation);
    }

    pub fn count(&self) -> usize {
        self.violations.len()
    }

    pub fn clear(&mut self) {
        self.violations.clear();
        self.scroll = 0;
    }

    pub fn scroll_down(&mut self) {
        if self.scroll < self.violations.len().saturating_sub(1) {
            self.scroll += 1;
        }
    }

    pub fn scroll_up(&mut self) {
        self.scroll = self.scroll.saturating_sub(1);
    }

    pub fn render(&self, area: Rect, buf: &mut Buffer) {
        let mut lines = Vec::new();

        if self.violations.is_empty() {
            lines.push(Line::from("No sandbox violations recorded."));
        } else {
            lines.push(Line::from(Span::styled(
                format!("{} violation(s):", self.violations.len()),
                Style::default().fg(Color::Red).bold(),
            )));
            lines.push(Line::from(""));

            for (i, v) in self.violations.iter().skip(self.scroll).take(area.height as usize - 4).enumerate() {
                let num = self.scroll + i + 1;
                lines.push(Line::from(Span::styled(
                    format!("{}. [{}] {}", num, v.violation_type, v.tool),
                    Style::default().fg(Color::Yellow),
                )));
                lines.push(Line::from(format!("   {}", v.detail)));
                lines.push(Line::from(""));
            }
        }

        let paragraph = Paragraph::new(lines)
            .block(
                Block::default()
                    .title(" Sandbox Violations ")
                    .borders(Borders::ALL),
            )
            .wrap(Wrap { trim: true });

        paragraph.render(area, buf);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_add_violation() {
        let mut view = SandboxViolationView::new();
        assert_eq!(view.count(), 0);
        view.add_violation(Violation {
            violation_type: ViolationType::ForbiddenCommand,
            tool: "Bash".to_string(),
            detail: "rm -rf /".to_string(),
            timestamp: String::new(),
        });
        assert_eq!(view.count(), 1);
    }

    #[test]
    fn test_clear() {
        let mut view = SandboxViolationView::new();
        view.add_violation(Violation {
            violation_type: ViolationType::PathTraversal,
            tool: "Read".to_string(),
            detail: "/etc/passwd".to_string(),
            timestamp: String::new(),
        });
        view.clear();
        assert_eq!(view.count(), 0);
    }

    #[test]
    fn test_scroll() {
        let mut view = SandboxViolationView::new();
        for i in 0..10 {
            view.add_violation(Violation {
                violation_type: ViolationType::NetworkAccess,
                tool: format!("Tool{}", i),
                detail: String::new(),
                timestamp: String::new(),
            });
        }
        view.scroll_down();
        assert_eq!(view.scroll, 1);
        view.scroll_up();
        assert_eq!(view.scroll, 0);
    }
}
