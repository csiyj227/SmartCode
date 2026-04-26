//! Hooks configuration panel for TUI
//!
//! Displays registered hooks with event type, command, and enabled status.
//! Supports adding, editing, deleting, and testing hooks.

use crossterm::event::{KeyCode, KeyEvent};

/// Supported hook event types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookEventType {
    PreToolUse,
    PostToolUse,
    PrePrompt,
    PostPrompt,
    PreSave,
    PostSave,
    OnError,
}

impl HookEventType {
    pub fn label(&self) -> &str {
        match self {
            HookEventType::PreToolUse => "PreToolUse",
            HookEventType::PostToolUse => "PostToolUse",
            HookEventType::PrePrompt => "PrePrompt",
            HookEventType::PostPrompt => "PostPrompt",
            HookEventType::PreSave => "PreSave",
            HookEventType::PostSave => "PostSave",
            HookEventType::OnError => "OnError",
        }
    }

    pub fn all() -> &'static [HookEventType] {
        &[
            HookEventType::PreToolUse,
            HookEventType::PostToolUse,
            HookEventType::PrePrompt,
            HookEventType::PostPrompt,
            HookEventType::PreSave,
            HookEventType::PostSave,
            HookEventType::OnError,
        ]
    }
}

/// Display state for a single hook.
#[derive(Debug, Clone)]
pub struct HookDisplay {
    /// Unique identifier.
    pub id: String,
    /// Event that triggers this hook.
    pub event_type: HookEventType,
    /// Shell command to execute.
    pub command: String,
    /// Whether the hook is enabled.
    pub enabled: bool,
}

impl HookDisplay {
    /// Render a single-line summary for the hook list.
    pub fn render_line(&self, selected: bool) -> String {
        let indicator = if selected { "> " } else { "  " };
        let status = if self.enabled { "[*]" } else { "[ ]" };
        format!(
            "{}{} {:<14} {}",
            indicator,
            status,
            self.event_type.label(),
            self.command,
        )
    }

    /// Render a multi-line detail view.
    pub fn render_detail(&self) -> String {
        [
            format!("Hook: {}", self.id),
            format!("  Event:   {}", self.event_type.label()),
            format!("  Command: {}", self.command),
            format!("  Enabled: {}", self.enabled),
            String::new(),
            "Actions:".to_string(),
            "  [e] Edit  [t] Test  [Space] Toggle  [d] Delete  [Esc] Back".to_string(),
        ]
        .join("\n")
    }
}

/// Actions emitted by the hooks panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HooksAction {
    /// User selected a hook (pressed Enter).
    Select(String),
    /// User wants to add a new hook.
    Add,
    /// User wants to edit a hook.
    Edit(String),
    /// User wants to delete a hook.
    Delete(String),
    /// User wants to toggle a hook's enabled state.
    Toggle(String),
    /// User wants to test a hook.
    Test(String),
    /// User wants to go back / close the panel.
    Back,
}

/// Hooks configuration panel.
///
/// Lists registered hooks, tracks selection, and supports toggling
/// between list and detail views.
pub struct HooksPanel {
    hooks: Vec<HookDisplay>,
    selected_index: usize,
    detail_view: bool,
}

impl HooksPanel {
    /// Create a new empty panel.
    pub fn new() -> Self {
        Self {
            hooks: Vec::new(),
            selected_index: 0,
            detail_view: false,
        }
    }

    /// Replace the hooks list.
    pub fn update_hooks(&mut self, hooks: Vec<HookDisplay>) {
        self.hooks = hooks;
        if self.selected_index >= self.hooks.len() && !self.hooks.is_empty() {
            self.selected_index = self.hooks.len() - 1;
        }
    }

    /// Get the currently selected hook.
    pub fn selected_hook(&self) -> Option<&HookDisplay> {
        self.hooks.get(self.selected_index)
    }

    /// Whether the panel is showing a detail view.
    pub fn is_detail_view(&self) -> bool {
        self.detail_view
    }

    /// Number of hooks.
    pub fn hook_count(&self) -> usize {
        self.hooks.len()
    }

    /// Render the panel content as a string.
    pub fn render(&self) -> String {
        if self.detail_view {
            if let Some(hook) = self.selected_hook() {
                return hook.render_detail();
            }
        }
        self.render_list()
    }

    /// Render the list view.
    fn render_list(&self) -> String {
        let mut lines = vec![
            "Hooks".to_string(),
            "=".repeat(60),
            String::new(),
        ];

        if self.hooks.is_empty() {
            lines.push("  No hooks configured.".to_string());
            lines.push(String::new());
            lines.push("  Press [a] to add a hook.".to_string());
        } else {
            lines.push(format!(
                "  {:<4} {:<14} {}",
                "", "EVENT", "COMMAND"
            ));
            lines.push(format!("  {}", "-".repeat(56)));

            for (i, hook) in self.hooks.iter().enumerate() {
                lines.push(hook.render_line(i == self.selected_index));
            }
        }

        lines.push(String::new());
        lines.push(
            "  [j/Down] Next  [k/Up] Prev  [Enter] Details  [a] Add  [d] Delete  [Esc] Close"
                .to_string(),
        );

        lines.join("\n")
    }

    /// Handle a key event and return an optional action.
    pub fn handle_input(&mut self, key: KeyEvent) -> Option<HooksAction> {
        if self.detail_view {
            return self.handle_detail_input(key);
        }
        self.handle_list_input(key)
    }

    /// Handle input in list view.
    fn handle_list_input(&mut self, key: KeyEvent) -> Option<HooksAction> {
        match key.code {
            KeyCode::Down | KeyCode::Char('j') => {
                if !self.hooks.is_empty() {
                    self.selected_index = (self.selected_index + 1) % self.hooks.len();
                }
                None
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if !self.hooks.is_empty() {
                    self.selected_index = if self.selected_index == 0 {
                        self.hooks.len() - 1
                    } else {
                        self.selected_index - 1
                    };
                }
                None
            }
            KeyCode::Enter => {
                if let Some(hook) = self.selected_hook() {
                    let id = hook.id.clone();
                    self.detail_view = true;
                    Some(HooksAction::Select(id))
                } else {
                    None
                }
            }
            KeyCode::Char('a') => Some(HooksAction::Add),
            KeyCode::Char('d') => {
                self.selected_hook()
                    .map(|h| HooksAction::Delete(h.id.clone()))
            }
            KeyCode::Char(' ') => {
                self.selected_hook()
                    .map(|h| HooksAction::Toggle(h.id.clone()))
            }
            KeyCode::Esc => Some(HooksAction::Back),
            _ => None,
        }
    }

    /// Handle input in detail view.
    fn handle_detail_input(&mut self, key: KeyEvent) -> Option<HooksAction> {
        let hook_id = self
            .selected_hook()
            .map(|h| h.id.clone())
            .unwrap_or_default();

        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => {
                self.detail_view = false;
                Some(HooksAction::Back)
            }
            KeyCode::Char('e') => Some(HooksAction::Edit(hook_id)),
            KeyCode::Char('t') => Some(HooksAction::Test(hook_id)),
            KeyCode::Char(' ') => Some(HooksAction::Toggle(hook_id)),
            KeyCode::Char('d') => Some(HooksAction::Delete(hook_id)),
            _ => None,
        }
    }
}

impl Default for HooksPanel {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    fn make_key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn sample_hooks() -> Vec<HookDisplay> {
        vec![
            HookDisplay {
                id: "hook-1".to_string(),
                event_type: HookEventType::PreToolUse,
                command: "echo pre-tool".to_string(),
                enabled: true,
            },
            HookDisplay {
                id: "hook-2".to_string(),
                event_type: HookEventType::PostPrompt,
                command: "notify-send done".to_string(),
                enabled: false,
            },
            HookDisplay {
                id: "hook-3".to_string(),
                event_type: HookEventType::OnError,
                command: "log-error.sh".to_string(),
                enabled: true,
            },
        ]
    }

    #[test]
    fn test_new_panel() {
        let panel = HooksPanel::new();
        assert_eq!(panel.hook_count(), 0);
        assert!(!panel.is_detail_view());
    }

    #[test]
    fn test_update_hooks() {
        let mut panel = HooksPanel::new();
        panel.update_hooks(sample_hooks());
        assert_eq!(panel.hook_count(), 3);
        assert_eq!(panel.selected_hook().unwrap().id, "hook-1");
    }

    #[test]
    fn test_update_hooks_clamps_selection() {
        let mut panel = HooksPanel::new();
        panel.update_hooks(sample_hooks());
        panel.selected_index = 2;
        panel.update_hooks(vec![sample_hooks()[0].clone()]);
        assert_eq!(panel.selected_index, 0);
    }

    #[test]
    fn test_navigate_down() {
        let mut panel = HooksPanel::new();
        panel.update_hooks(sample_hooks());
        panel.handle_input(make_key(KeyCode::Down));
        assert_eq!(panel.selected_index, 1);
        panel.handle_input(make_key(KeyCode::Char('j')));
        assert_eq!(panel.selected_index, 2);
        // wraps
        panel.handle_input(make_key(KeyCode::Down));
        assert_eq!(panel.selected_index, 0);
    }

    #[test]
    fn test_navigate_up() {
        let mut panel = HooksPanel::new();
        panel.update_hooks(sample_hooks());
        panel.handle_input(make_key(KeyCode::Up));
        assert_eq!(panel.selected_index, 2);
        panel.handle_input(make_key(KeyCode::Char('k')));
        assert_eq!(panel.selected_index, 1);
    }

    #[test]
    fn test_enter_detail_view() {
        let mut panel = HooksPanel::new();
        panel.update_hooks(sample_hooks());
        let action = panel.handle_input(make_key(KeyCode::Enter));
        assert_eq!(action, Some(HooksAction::Select("hook-1".to_string())));
        assert!(panel.is_detail_view());
    }

    #[test]
    fn test_escape_from_detail() {
        let mut panel = HooksPanel::new();
        panel.update_hooks(sample_hooks());
        panel.handle_input(make_key(KeyCode::Enter));
        assert!(panel.is_detail_view());
        let action = panel.handle_input(make_key(KeyCode::Esc));
        assert_eq!(action, Some(HooksAction::Back));
        assert!(!panel.is_detail_view());
    }

    #[test]
    fn test_add_action() {
        let mut panel = HooksPanel::new();
        let action = panel.handle_input(make_key(KeyCode::Char('a')));
        assert_eq!(action, Some(HooksAction::Add));
    }

    #[test]
    fn test_delete_action() {
        let mut panel = HooksPanel::new();
        panel.update_hooks(sample_hooks());
        let action = panel.handle_input(make_key(KeyCode::Char('d')));
        assert_eq!(action, Some(HooksAction::Delete("hook-1".to_string())));
    }

    #[test]
    fn test_toggle_action() {
        let mut panel = HooksPanel::new();
        panel.update_hooks(sample_hooks());
        let action = panel.handle_input(make_key(KeyCode::Char(' ')));
        assert_eq!(action, Some(HooksAction::Toggle("hook-1".to_string())));
    }

    #[test]
    fn test_detail_edit_action() {
        let mut panel = HooksPanel::new();
        panel.update_hooks(sample_hooks());
        panel.handle_input(make_key(KeyCode::Enter)); // enter detail
        let action = panel.handle_input(make_key(KeyCode::Char('e')));
        assert_eq!(action, Some(HooksAction::Edit("hook-1".to_string())));
    }

    #[test]
    fn test_detail_test_action() {
        let mut panel = HooksPanel::new();
        panel.update_hooks(sample_hooks());
        panel.handle_input(make_key(KeyCode::Enter)); // enter detail
        let action = panel.handle_input(make_key(KeyCode::Char('t')));
        assert_eq!(action, Some(HooksAction::Test("hook-1".to_string())));
    }

    #[test]
    fn test_escape_list_view() {
        let mut panel = HooksPanel::new();
        let action = panel.handle_input(make_key(KeyCode::Esc));
        assert_eq!(action, Some(HooksAction::Back));
    }

    #[test]
    fn test_render_list_empty() {
        let panel = HooksPanel::new();
        let output = panel.render();
        assert!(output.contains("No hooks configured"));
        assert!(output.contains("[a] to add"));
    }

    #[test]
    fn test_render_list_with_hooks() {
        let mut panel = HooksPanel::new();
        panel.update_hooks(sample_hooks());
        let output = panel.render();
        assert!(output.contains("PreToolUse"));
        assert!(output.contains("PostPrompt"));
        assert!(output.contains("> ")); // selection
    }

    #[test]
    fn test_render_detail_view() {
        let mut panel = HooksPanel::new();
        panel.update_hooks(sample_hooks());
        panel.handle_input(make_key(KeyCode::Enter));
        let output = panel.render();
        assert!(output.contains("Hook: hook-1"));
        assert!(output.contains("Event:"));
        assert!(output.contains("Actions:"));
    }

    #[test]
    fn test_hook_display_render_line() {
        let hook = HookDisplay {
            id: "h1".to_string(),
            event_type: HookEventType::PreToolUse,
            command: "echo test".to_string(),
            enabled: true,
        };
        let line = hook.render_line(true);
        assert!(line.starts_with("> "));
        assert!(line.contains("[*]"));

        let disabled_hook = HookDisplay {
            id: "h2".to_string(),
            event_type: HookEventType::OnError,
            command: "err.sh".to_string(),
            enabled: false,
        };
        let line2 = disabled_hook.render_line(false);
        assert!(line2.starts_with("  "));
        assert!(line2.contains("[ ]"));
    }

    #[test]
    fn test_empty_navigation_no_panic() {
        let mut panel = HooksPanel::new();
        panel.handle_input(make_key(KeyCode::Down));
        panel.handle_input(make_key(KeyCode::Up));
        panel.handle_input(make_key(KeyCode::Enter));
        panel.handle_input(make_key(KeyCode::Char(' ')));
    }

    #[test]
    fn test_default_impl() {
        let panel = HooksPanel::default();
        assert_eq!(panel.hook_count(), 0);
    }

    #[test]
    fn test_hook_event_type_all() {
        let all = HookEventType::all();
        assert_eq!(all.len(), 7);
        assert_eq!(all[0], HookEventType::PreToolUse);
    }

    #[test]
    fn test_hook_event_type_labels() {
        assert_eq!(HookEventType::PreToolUse.label(), "PreToolUse");
        assert_eq!(HookEventType::PostSave.label(), "PostSave");
        assert_eq!(HookEventType::OnError.label(), "OnError");
    }
}
