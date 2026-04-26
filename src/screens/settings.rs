//! Interactive settings editor
//!
//! Lists configurable settings with current values, supports
//! navigation and editing.

/// Settings screen.
pub struct SettingsScreen {
    /// Current list of settings
    items: Vec<SettingItem>,
    /// Currently selected index
    selected: usize,
    /// Whether we are in edit mode for the selected item
    editing: bool,
    /// Buffer for the value being edited
    edit_buffer: String,
}

/// A configurable setting item.
#[derive(Debug, Clone)]
pub struct SettingItem {
    pub key: String,
    pub value: String,
    pub description: String,
    pub editable: bool,
}

impl SettingItem {
    /// Create a new setting item.
    pub fn new(key: impl Into<String>, value: impl Into<String>, description: impl Into<String>, editable: bool) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
            description: description.into(),
            editable,
        }
    }
}

/// Key events the settings screen can handle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsKey {
    Up,
    Down,
    Enter,
    Escape,
    Char(char),
    Backspace,
}

/// Result of handling a key event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsAction {
    /// Screen was updated, re-render
    Redraw,
    /// No change needed
    Nothing,
    /// User wants to exit settings
    Exit,
    /// A setting was saved (key, new_value)
    Saved(String, String),
}

impl SettingsScreen {
    /// Create a new settings screen with default settings.
    pub fn new() -> Self {
        Self {
            items: Self::list_settings(),
            selected: 0,
            editing: false,
            edit_buffer: String::new(),
        }
    }

    /// Create a settings screen with custom items.
    pub fn with_items(items: Vec<SettingItem>) -> Self {
        Self {
            items,
            selected: 0,
            editing: false,
            edit_buffer: String::new(),
        }
    }

    /// Get the default list of configurable settings.
    pub fn list_settings() -> Vec<SettingItem> {
        vec![
            SettingItem::new(
                "model",
                std::env::var("SMARTCODE_MODEL").unwrap_or_else(|_| "auto".into()),
                "Default model",
                true,
            ),
            SettingItem::new(
                "provider",
                std::env::var("SMARTCODE_PROVIDER").unwrap_or_else(|_| "anthropic".into()),
                "LLM provider",
                true,
            ),
            SettingItem::new(
                "permission_mode",
                "default",
                "Permission mode (default/approved/plan)",
                true,
            ),
            SettingItem::new(
                "language",
                "zh",
                "Interface language (zh/en)",
                true,
            ),
            SettingItem::new(
                "theme",
                "dark",
                "Theme (dark/light)",
                true,
            ),
            SettingItem::new(
                "vim_mode",
                "false",
                "Vim mode",
                true,
            ),
            SettingItem::new(
                "output_style",
                "default",
                "Output style (default/minimal/verbose)",
                true,
            ),
            SettingItem::new(
                "max_tokens",
                "4096",
                "Maximum tokens per response",
                true,
            ),
        ]
    }

    /// Render the settings screen to a string.
    pub fn render(&self) -> String {
        let mut output = String::from("\n  Settings\n  ========\n\n");

        for (i, item) in self.items.iter().enumerate() {
            let cursor = if i == self.selected { ">" } else { " " };
            let editable_marker = if item.editable { "" } else { " (read-only)" };

            if self.editing && i == self.selected {
                output.push_str(&format!(
                    "  {} {:20} = [{}]{}\n",
                    cursor, item.key, self.edit_buffer, editable_marker
                ));
            } else {
                output.push_str(&format!(
                    "  {} {:20} = {:15} # {}{}\n",
                    cursor, item.key, item.value, item.description, editable_marker
                ));
            }
        }

        output.push('\n');
        if self.editing {
            output.push_str("  Type value, Enter to save, Escape to cancel\n");
        } else {
            output.push_str("  Arrow keys to navigate, Enter to edit, Escape to exit\n");
        }

        output
    }

    /// Handle a key press event.
    pub fn handle_key(&mut self, key: SettingsKey) -> SettingsAction {
        if self.editing {
            self.handle_edit_key(key)
        } else {
            self.handle_nav_key(key)
        }
    }

    /// Current selected index.
    pub fn selected_index(&self) -> usize {
        self.selected
    }

    /// Whether the screen is in edit mode.
    pub fn is_editing(&self) -> bool {
        self.editing
    }

    /// Get the current items.
    pub fn items(&self) -> &[SettingItem] {
        &self.items
    }

    /// Format settings list (static, for legacy compatibility).
    pub fn format(settings: &[SettingItem]) -> String {
        let mut output = String::from("\n  Current Settings\n  ================\n\n");
        for item in settings {
            output.push_str(&format!(
                "  {:20} = {:15} # {}\n",
                item.key, item.value, item.description
            ));
        }
        output
    }

    fn handle_nav_key(&mut self, key: SettingsKey) -> SettingsAction {
        match key {
            SettingsKey::Up => {
                if self.selected > 0 {
                    self.selected -= 1;
                    SettingsAction::Redraw
                } else {
                    SettingsAction::Nothing
                }
            }
            SettingsKey::Down => {
                if self.selected + 1 < self.items.len() {
                    self.selected += 1;
                    SettingsAction::Redraw
                } else {
                    SettingsAction::Nothing
                }
            }
            SettingsKey::Enter => {
                if let Some(item) = self.items.get(self.selected) {
                    if item.editable {
                        self.editing = true;
                        self.edit_buffer = item.value.clone();
                        SettingsAction::Redraw
                    } else {
                        SettingsAction::Nothing
                    }
                } else {
                    SettingsAction::Nothing
                }
            }
            SettingsKey::Escape => SettingsAction::Exit,
            _ => SettingsAction::Nothing,
        }
    }

    fn handle_edit_key(&mut self, key: SettingsKey) -> SettingsAction {
        match key {
            SettingsKey::Enter => {
                let new_value = self.edit_buffer.clone();
                let key_name = self.items[self.selected].key.clone();
                self.items[self.selected].value = new_value.clone();
                self.editing = false;
                self.edit_buffer.clear();
                SettingsAction::Saved(key_name, new_value)
            }
            SettingsKey::Escape => {
                self.editing = false;
                self.edit_buffer.clear();
                SettingsAction::Redraw
            }
            SettingsKey::Char(c) => {
                self.edit_buffer.push(c);
                SettingsAction::Redraw
            }
            SettingsKey::Backspace => {
                self.edit_buffer.pop();
                SettingsAction::Redraw
            }
            _ => SettingsAction::Nothing,
        }
    }
}

impl Default for SettingsScreen {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_list_settings() {
        let settings = SettingsScreen::list_settings();
        assert!(!settings.is_empty());
        assert!(settings.iter().any(|s| s.key == "model"));
        assert!(settings.iter().any(|s| s.key == "output_style"));
    }

    #[test]
    fn test_format_settings() {
        let settings = SettingsScreen::list_settings();
        let formatted = SettingsScreen::format(&settings);
        assert!(formatted.contains("model"));
        assert!(formatted.contains("Current Settings"));
    }

    #[test]
    fn test_new_screen_defaults() {
        let screen = SettingsScreen::new();
        assert_eq!(screen.selected_index(), 0);
        assert!(!screen.is_editing());
        assert!(!screen.items().is_empty());
    }

    #[test]
    fn test_nav_down() {
        let mut screen = SettingsScreen::new();
        let action = screen.handle_key(SettingsKey::Down);
        assert_eq!(action, SettingsAction::Redraw);
        assert_eq!(screen.selected_index(), 1);
    }

    #[test]
    fn test_nav_up_at_top() {
        let mut screen = SettingsScreen::new();
        let action = screen.handle_key(SettingsKey::Up);
        assert_eq!(action, SettingsAction::Nothing);
        assert_eq!(screen.selected_index(), 0);
    }

    #[test]
    fn test_nav_escape_exits() {
        let mut screen = SettingsScreen::new();
        let action = screen.handle_key(SettingsKey::Escape);
        assert_eq!(action, SettingsAction::Exit);
    }

    #[test]
    fn test_enter_starts_editing() {
        let mut screen = SettingsScreen::new();
        let action = screen.handle_key(SettingsKey::Enter);
        assert_eq!(action, SettingsAction::Redraw);
        assert!(screen.is_editing());
    }

    #[test]
    fn test_edit_and_save() {
        let items = vec![SettingItem::new("color", "", "pick a color", true)];
        let mut screen = SettingsScreen::with_items(items);
        screen.handle_key(SettingsKey::Enter); // start editing
        screen.handle_key(SettingsKey::Char('r'));
        screen.handle_key(SettingsKey::Char('e'));
        screen.handle_key(SettingsKey::Char('d'));
        let action = screen.handle_key(SettingsKey::Enter); // save
        match action {
            SettingsAction::Saved(key, val) => {
                assert_eq!(key, "color");
                assert_eq!(val, "red");
            }
            _ => panic!("Expected Saved action"),
        }
        assert!(!screen.is_editing());
    }

    #[test]
    fn test_edit_cancel() {
        let mut screen = SettingsScreen::new();
        screen.handle_key(SettingsKey::Enter); // start editing
        screen.handle_key(SettingsKey::Char('x'));
        let action = screen.handle_key(SettingsKey::Escape); // cancel
        assert_eq!(action, SettingsAction::Redraw);
        assert!(!screen.is_editing());
        // Value should not have changed
        assert_ne!(screen.items()[0].value, "x");
    }

    #[test]
    fn test_edit_backspace() {
        let items = vec![SettingItem::new("x", "", "test", true)];
        let mut screen = SettingsScreen::with_items(items);
        screen.handle_key(SettingsKey::Enter);
        screen.handle_key(SettingsKey::Char('a'));
        screen.handle_key(SettingsKey::Char('b'));
        screen.handle_key(SettingsKey::Backspace);
        let action = screen.handle_key(SettingsKey::Enter);
        match action {
            SettingsAction::Saved(_, val) => assert_eq!(val, "a"),
            _ => panic!("Expected Saved"),
        }
    }

    #[test]
    fn test_render_contains_items() {
        let screen = SettingsScreen::new();
        let rendered = screen.render();
        assert!(rendered.contains("model"));
        assert!(rendered.contains("Settings"));
    }

    #[test]
    fn test_setting_item_new() {
        let item = SettingItem::new("key", "val", "desc", true);
        assert_eq!(item.key, "key");
        assert_eq!(item.value, "val");
        assert!(item.editable);
    }

    #[test]
    fn test_read_only_cannot_edit() {
        let items = vec![SettingItem::new("ro", "val", "read only", false)];
        let mut screen = SettingsScreen::with_items(items);
        let action = screen.handle_key(SettingsKey::Enter);
        assert_eq!(action, SettingsAction::Nothing);
        assert!(!screen.is_editing());
    }
}
