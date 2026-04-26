use crossterm::event::{KeyCode, KeyEvent};
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};
use std::collections::HashMap;

/// Permission choice result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PermissionChoice {
    /// Allow this once.
    Allow,
    /// Deny.
    Deny,
    /// Allow for the rest of this session.
    AlwaysAllow,
    /// Allow permanently (written to user settings).
    PermanentAllow,
}

/// Risk level for a tool invocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RiskLevel {
    /// Informational / read-only operations.
    Low,
    /// Modifications to local files.
    Medium,
    /// Shell commands, network access, destructive operations.
    High,
    /// Potentially dangerous: rm -rf, force push, credential access.
    Critical,
}

impl RiskLevel {
    /// Display label for the risk level.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
            Self::Critical => "CRITICAL",
        }
    }

    /// Color associated with this risk level.
    pub fn color(&self) -> Color {
        match self {
            Self::Low => Color::Green,
            Self::Medium => Color::Yellow,
            Self::High => Color::LightRed,
            Self::Critical => Color::Red,
        }
    }
}

/// Permission prompt dialog.
///
/// Displays tool name, arguments, risk level, and offers four choices.
/// Supports keyboard shortcuts (y/n/s/a) and remembering decisions.
pub struct PermissionDialog {
    /// Whether the dialog is visible.
    pub visible: bool,
    /// Tool name.
    pub tool_name: String,
    /// Operation description.
    pub description: String,
    /// File path (if the operation involves a file).
    pub file_path: Option<String>,
    /// Command content (if this is a Bash tool).
    pub command: Option<String>,
    /// Risk level.
    pub risk_level: RiskLevel,
    /// Legacy risk label string (for backward compat).
    pub risk_label: Option<String>,
    /// Parameters summary.
    pub params_summary: Option<String>,
    /// Currently selected option index.
    pub selected: usize,
    /// User's choice result.
    pub choice: Option<PermissionChoice>,
    /// Audit log.
    audit_log: Vec<AuditEntry>,
    /// Remembered decisions: tool_name -> choice.
    remembered: HashMap<String, PermissionChoice>,
}

/// Permission audit log entry.
#[derive(Debug, Clone)]
pub struct AuditEntry {
    /// Timestamp.
    pub timestamp: chrono::DateTime<chrono::Local>,
    /// Tool name.
    pub tool_name: String,
    /// Operation summary.
    pub summary: String,
    /// User decision.
    pub decision: PermissionChoice,
}

const OPTIONS: [&str; 4] = [
    "Allow Once (y)",
    "Deny (n)",
    "Allow Session (s)",
    "Allow Always (a)",
];

const OPTION_CHOICES: [PermissionChoice; 4] = [
    PermissionChoice::Allow,
    PermissionChoice::Deny,
    PermissionChoice::AlwaysAllow,
    PermissionChoice::PermanentAllow,
];

impl PermissionDialog {
    pub fn new() -> Self {
        Self {
            visible: false,
            tool_name: String::new(),
            description: String::new(),
            file_path: None,
            command: None,
            risk_level: RiskLevel::Medium,
            risk_label: None,
            params_summary: None,
            selected: 0,
            choice: None,
            audit_log: Vec::new(),
            remembered: HashMap::new(),
        }
    }

    /// Show a simple permission dialog.
    pub fn show(&mut self, tool_name: impl Into<String>, description: impl Into<String>) {
        let name = tool_name.into();

        // Check remembered decisions.
        if let Some(&choice) = self.remembered.get(&name) {
            self.choice = Some(choice);
            self.visible = false;
            return;
        }

        self.visible = true;
        self.tool_name = name;
        self.description = description.into();
        self.file_path = None;
        self.command = None;
        self.risk_level = RiskLevel::Medium;
        self.risk_label = None;
        self.params_summary = None;
        self.selected = 0;
        self.choice = None;
    }

    /// Show a detailed permission dialog with all metadata.
    pub fn show_detailed(
        &mut self,
        tool_name: impl Into<String>,
        description: impl Into<String>,
        file_path: Option<String>,
        command: Option<String>,
        risk_label: Option<String>,
        params_summary: Option<String>,
    ) {
        let name = tool_name.into();

        if let Some(&choice) = self.remembered.get(&name) {
            self.choice = Some(choice);
            self.visible = false;
            return;
        }

        self.visible = true;
        self.tool_name = name;
        self.description = description.into();
        self.file_path = file_path;
        self.command = command;
        // Infer risk level from label if provided.
        self.risk_level = risk_label.as_deref().map_or(RiskLevel::Medium, |r| {
            if r.contains("Critical") || r.contains("CRITICAL") || r.contains("dangerous") {
                RiskLevel::Critical
            } else if r.contains("High") || r.contains("Dangerous") {
                RiskLevel::High
            } else if r.contains("Low") || r.contains("Safe") || r.contains("safe") {
                RiskLevel::Low
            } else {
                RiskLevel::Medium
            }
        });
        self.risk_label = risk_label;
        self.params_summary = params_summary;
        self.selected = 0;
        self.choice = None;
    }

    /// Handle a key event.
    pub fn handle_key(&mut self, key: &KeyEvent) {
        match key.code {
            KeyCode::Up => {
                self.selected = self.selected.saturating_sub(1);
            }
            KeyCode::Down => {
                if self.selected < OPTIONS.len() - 1 {
                    self.selected += 1;
                }
            }
            KeyCode::Enter => {
                self.commit_choice(OPTION_CHOICES[self.selected]);
            }
            KeyCode::Esc => {
                self.commit_choice(PermissionChoice::Deny);
            }
            // Keyboard shortcuts.
            KeyCode::Char('y') | KeyCode::Char('Y') => {
                self.commit_choice(PermissionChoice::Allow);
            }
            KeyCode::Char('n') | KeyCode::Char('N') => {
                self.commit_choice(PermissionChoice::Deny);
            }
            KeyCode::Char('s') | KeyCode::Char('S') => {
                self.commit_choice(PermissionChoice::AlwaysAllow);
            }
            KeyCode::Char('a') | KeyCode::Char('A') => {
                self.commit_choice(PermissionChoice::PermanentAllow);
            }
            _ => {}
        }
    }

    /// Commit a choice: log it, remember if applicable, close the dialog.
    fn commit_choice(&mut self, choice: PermissionChoice) {
        self.audit_log.push(AuditEntry {
            timestamp: chrono::Local::now(),
            tool_name: self.tool_name.clone(),
            summary: self.build_summary(),
            decision: choice,
        });

        // Remember session-level and permanent decisions.
        match choice {
            PermissionChoice::AlwaysAllow | PermissionChoice::PermanentAllow => {
                self.remembered.insert(self.tool_name.clone(), choice);
            }
            _ => {}
        }

        self.choice = Some(choice);
        self.visible = false;
    }

    /// Take the choice result.
    pub fn take_choice(&mut self) -> Option<PermissionChoice> {
        self.choice.take()
    }

    /// Get the audit log.
    pub fn audit_log(&self) -> &[AuditEntry] {
        &self.audit_log
    }

    /// Audit summary text.
    pub fn audit_summary(&self) -> String {
        if self.audit_log.is_empty() {
            return "No permission decisions recorded".to_string();
        }

        let allow_count = self
            .audit_log
            .iter()
            .filter(|e| {
                matches!(
                    e.decision,
                    PermissionChoice::Allow
                        | PermissionChoice::AlwaysAllow
                        | PermissionChoice::PermanentAllow
                )
            })
            .count();
        let deny_count = self.audit_log.len() - allow_count;

        format!(
            "Permissions: {} allowed / {} denied (total {})",
            allow_count,
            deny_count,
            self.audit_log.len()
        )
    }

    /// Check if a tool has a remembered decision.
    pub fn is_remembered(&self, tool_name: &str) -> bool {
        self.remembered.contains_key(tool_name)
    }

    /// Clear all remembered decisions.
    pub fn clear_remembered(&mut self) {
        self.remembered.clear();
    }

    /// Build an operation summary string.
    fn build_summary(&self) -> String {
        let mut parts = vec![self.description.clone()];
        if let Some(ref path) = self.file_path {
            parts.push(format!("file: {}", path));
        }
        if let Some(ref cmd) = self.command {
            let truncated = if cmd.len() > 80 {
                format!("{}...", crate::utils::truncate::safe_truncate(cmd, 80))
            } else {
                cmd.clone()
            };
            parts.push(format!("cmd: {}", truncated));
        }
        parts.join(" | ")
    }

    /// Render the dialog.
    pub fn render(&self, frame: &mut Frame, area: Rect) {
        if !self.visible {
            return;
        }

        let dialog_area = centered_rect(70, 50, area);
        frame.render_widget(Clear, dialog_area);

        let mut lines: Vec<Line> = Vec::new();

        // Tool name + risk level (color-coded).
        let risk_color = self.risk_level.color();
        let risk_text = self
            .risk_label
            .as_deref()
            .unwrap_or(self.risk_level.label());
        lines.push(Line::from(vec![
            Span::styled("Tool: ", Style::default().add_modifier(Modifier::BOLD)),
            Span::raw(&self.tool_name),
            Span::raw("  "),
            Span::styled(
                format!("[{}]", risk_text),
                Style::default().fg(risk_color).add_modifier(Modifier::BOLD),
            ),
        ]));
        lines.push(Line::from(""));

        // Description.
        lines.push(Line::from(self.description.as_str()));
        lines.push(Line::from(""));

        // File path.
        if let Some(ref path) = self.file_path {
            lines.push(Line::from(format!("{}: {}", crate::i18n::t(crate::i18n::keys::PERM_FILE), path)));
        }

        // Command.
        if let Some(ref cmd) = self.command {
            let display_cmd = if cmd.len() > 120 {
                format!("{}...", crate::utils::truncate::safe_truncate(cmd, 120))
            } else {
                cmd.clone()
            };
            lines.push(Line::from(format!("{}: {}", crate::i18n::t(crate::i18n::keys::PERM_COMMAND), display_cmd)));
        }

        // Parameters summary.
        if let Some(ref params) = self.params_summary {
            lines.push(Line::from(format!("{}: {}", crate::i18n::t(crate::i18n::keys::PERM_PARAMS), params)));
        }

        lines.push(Line::from(""));

        // Options.
        let options = [
            format!("{} (y)", crate::i18n::t(crate::i18n::keys::PERM_ALLOW)),
            format!("{} (n)", crate::i18n::t(crate::i18n::keys::PERM_DENY)),
            format!("{} (s)", crate::i18n::t(crate::i18n::keys::PERM_ALWAYS_ALLOW)),
            format!("{} (a)", crate::i18n::t(crate::i18n::keys::PERM_PERMANENT_ALLOW)),
        ];
        for (i, opt) in options.iter().enumerate() {
            let style = if i == self.selected {
                Style::default()
                    .add_modifier(Modifier::BOLD | Modifier::REVERSED)
            } else {
                Style::default()
            };
            let prefix = if i == self.selected { "> " } else { "  " };
            lines.push(Line::from(Span::styled(
                format!("{}{}", prefix, opt),
                style,
            )));
        }

        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            crate::i18n::t(crate::i18n::keys::PERM_HINT),
            Style::default().fg(Color::Rgb(130, 135, 150)),
        )));

        let border_color = self.risk_level.color();

        let dialog = Paragraph::new(lines)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(format!(" {} ", crate::i18n::t(crate::i18n::keys::PERM_TITLE).trim()))
                    .border_style(Style::default().fg(border_color)),
            )
            .wrap(Wrap { trim: false });

        frame.render_widget(dialog, dialog_area);
    }
}

/// Compute a centered rectangle within the given area.
fn centered_rect(percent_x: u16, percent_y: u16, area: Rect) -> Rect {
    let popup_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(area);

    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(popup_layout[1])[1]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyModifiers;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn test_new_defaults() {
        let dialog = PermissionDialog::new();
        assert!(!dialog.visible);
        assert!(dialog.choice.is_none());
        assert!(dialog.audit_log().is_empty());
    }

    #[test]
    fn test_show_makes_visible() {
        let mut dialog = PermissionDialog::new();
        dialog.show("Bash", "Run command");
        assert!(dialog.visible);
        assert_eq!(dialog.tool_name, "Bash");
        assert_eq!(dialog.description, "Run command");
    }

    #[test]
    fn test_key_y_allows() {
        let mut dialog = PermissionDialog::new();
        dialog.show("Bash", "test");
        dialog.handle_key(&key(KeyCode::Char('y')));
        assert!(!dialog.visible);
        assert_eq!(dialog.take_choice(), Some(PermissionChoice::Allow));
    }

    #[test]
    fn test_key_n_denies() {
        let mut dialog = PermissionDialog::new();
        dialog.show("Bash", "test");
        dialog.handle_key(&key(KeyCode::Char('n')));
        assert_eq!(dialog.take_choice(), Some(PermissionChoice::Deny));
    }

    #[test]
    fn test_key_s_session_allow() {
        let mut dialog = PermissionDialog::new();
        dialog.show("Read", "test");
        dialog.handle_key(&key(KeyCode::Char('s')));
        assert_eq!(dialog.take_choice(), Some(PermissionChoice::AlwaysAllow));
    }

    #[test]
    fn test_key_a_permanent_allow() {
        let mut dialog = PermissionDialog::new();
        dialog.show("Read", "test");
        dialog.handle_key(&key(KeyCode::Char('a')));
        assert_eq!(dialog.take_choice(), Some(PermissionChoice::PermanentAllow));
    }

    #[test]
    fn test_escape_denies() {
        let mut dialog = PermissionDialog::new();
        dialog.show("Write", "test");
        dialog.handle_key(&key(KeyCode::Esc));
        assert_eq!(dialog.take_choice(), Some(PermissionChoice::Deny));
    }

    #[test]
    fn test_arrow_selection_and_enter() {
        let mut dialog = PermissionDialog::new();
        dialog.show("Bash", "test");
        assert_eq!(dialog.selected, 0);

        dialog.handle_key(&key(KeyCode::Down));
        assert_eq!(dialog.selected, 1);

        dialog.handle_key(&key(KeyCode::Down));
        assert_eq!(dialog.selected, 2);

        dialog.handle_key(&key(KeyCode::Enter));
        assert_eq!(dialog.take_choice(), Some(PermissionChoice::AlwaysAllow));
    }

    #[test]
    fn test_arrow_bounds() {
        let mut dialog = PermissionDialog::new();
        dialog.show("Bash", "test");
        dialog.handle_key(&key(KeyCode::Up)); // Already at 0.
        assert_eq!(dialog.selected, 0);

        for _ in 0..10 {
            dialog.handle_key(&key(KeyCode::Down));
        }
        assert_eq!(dialog.selected, OPTIONS.len() - 1);
    }

    #[test]
    fn test_remembered_decisions() {
        let mut dialog = PermissionDialog::new();
        dialog.show("Bash", "first time");
        dialog.handle_key(&key(KeyCode::Char('s'))); // Always allow session.
        assert!(dialog.is_remembered("Bash"));

        // Second time should auto-approve.
        dialog.show("Bash", "second time");
        assert!(!dialog.visible);
        assert_eq!(dialog.take_choice(), Some(PermissionChoice::AlwaysAllow));
    }

    #[test]
    fn test_clear_remembered() {
        let mut dialog = PermissionDialog::new();
        dialog.show("Bash", "test");
        dialog.handle_key(&key(KeyCode::Char('a')));
        assert!(dialog.is_remembered("Bash"));

        dialog.clear_remembered();
        assert!(!dialog.is_remembered("Bash"));
    }

    #[test]
    fn test_audit_log_records() {
        let mut dialog = PermissionDialog::new();
        dialog.show("Tool1", "op1");
        dialog.handle_key(&key(KeyCode::Char('y')));
        dialog.show("Tool2", "op2");
        dialog.handle_key(&key(KeyCode::Char('n')));

        assert_eq!(dialog.audit_log().len(), 2);
        assert_eq!(dialog.audit_log()[0].tool_name, "Tool1");
        assert_eq!(dialog.audit_log()[1].decision, PermissionChoice::Deny);
    }

    #[test]
    fn test_audit_summary() {
        let dialog = PermissionDialog::new();
        assert_eq!(dialog.audit_summary(), "No permission decisions recorded");

        let mut dialog = PermissionDialog::new();
        dialog.show("A", "x");
        dialog.handle_key(&key(KeyCode::Char('y')));
        dialog.show("B", "x");
        dialog.handle_key(&key(KeyCode::Char('n')));

        let summary = dialog.audit_summary();
        assert!(summary.contains("1 allowed"));
        assert!(summary.contains("1 denied"));
    }

    #[test]
    fn test_risk_level_labels_and_colors() {
        assert_eq!(RiskLevel::Low.label(), "Low");
        assert_eq!(RiskLevel::Critical.label(), "CRITICAL");
        assert_eq!(RiskLevel::Low.color(), Color::Green);
        assert_eq!(RiskLevel::Critical.color(), Color::Red);
    }

    #[test]
    fn test_show_detailed_risk_inference() {
        let mut dialog = PermissionDialog::new();
        dialog.show_detailed(
            "Bash",
            "rm -rf /",
            None,
            Some("rm -rf /".into()),
            Some("CRITICAL".into()),
            None,
        );
        assert_eq!(dialog.risk_level, RiskLevel::Critical);
    }

    #[test]
    fn test_build_summary() {
        let mut dialog = PermissionDialog::new();
        dialog.show_detailed(
            "Write",
            "Write file",
            Some("/tmp/test.txt".into()),
            None,
            None,
            Some("path=/tmp/test.txt".into()),
        );
        let summary = dialog.build_summary();
        assert!(summary.contains("Write file"));
        assert!(summary.contains("/tmp/test.txt"));
    }
}
