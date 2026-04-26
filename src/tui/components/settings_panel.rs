//! Settings management panel for TUI
//!
//! Displays configuration items grouped by category, supports keyboard
//! navigation and inline editing, and can save to different scopes.

use crossterm::event::{KeyCode, KeyEvent};

/// Configuration scope for saving settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigScope {
    Global,
    Project,
    Local,
}

impl std::fmt::Display for ConfigScope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConfigScope::Global => write!(f, "global"),
            ConfigScope::Project => write!(f, "project"),
            ConfigScope::Local => write!(f, "local"),
        }
    }
}

/// Category for grouping settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsCategory {
    General,
    Model,
    Permissions,
    Display,
}

impl SettingsCategory {
    pub fn label(&self) -> &str {
        match self {
            SettingsCategory::General => "General",
            SettingsCategory::Model => "Model",
            SettingsCategory::Permissions => "Permissions",
            SettingsCategory::Display => "Display",
        }
    }

    pub fn all() -> &'static [SettingsCategory] {
        &[
            SettingsCategory::General,
            SettingsCategory::Model,
            SettingsCategory::Permissions,
            SettingsCategory::Display,
        ]
    }
}

/// A single configuration item.
#[derive(Debug, Clone)]
pub struct SettingsItem {
    /// The config key name.
    pub key: String,
    /// Current value as a string.
    pub value: String,
    /// Human-readable description.
    pub description: String,
    /// Which category this belongs to.
    pub category: SettingsCategory,
    /// Which scope this value came from.
    pub scope: ConfigScope,
}

impl SettingsItem {
    /// Render a single-line summary for the settings list.
    pub fn render_line(&self, selected: bool) -> String {
        let indicator = if selected { "> " } else { "  " };
        format!(
            "{}{:<30} {:<20} [{}]",
            indicator,
            self.key,
            self.value,
            self.scope,
        )
    }

    /// Render a multi-line detail view.
    pub fn render_detail(&self) -> String {
        [
            format!("Key:         {}", self.key),
            format!("Value:       {}", self.value),
            format!("Category:    {}", self.category.label()),
            format!("Scope:       {}", self.scope),
            format!("Description: {}", self.description),
            String::new(),
            "Actions:".to_string(),
            "  [Enter] Edit value  [s] Change scope  [r] Reset  [Esc] Back".to_string(),
        ]
        .join("\n")
    }
}

/// Actions emitted by the settings panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsAction {
    /// User wants to edit a setting.
    Edit(String),
    /// User wants to save a setting with a new value.
    Save { key: String, value: String, scope: ConfigScope },
    /// User wants to reset a setting to default.
    Reset(String),
    /// User wants to filter by category.
    FilterCategory(SettingsCategory),
    /// User wants to close the panel.
    Close,
}

/// Settings management panel.
///
/// Lists configuration items grouped by category, with keyboard navigation
/// and inline editing support.
pub struct SettingsPanel {
    items: Vec<SettingsItem>,
    selected_index: usize,
    editing: bool,
    edit_buffer: String,
    active_category: Option<SettingsCategory>,
}

impl SettingsPanel {
    /// Create a new empty panel.
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            selected_index: 0,
            editing: false,
            edit_buffer: String::new(),
            active_category: None,
        }
    }

    /// Replace the items list.
    pub fn update_items(&mut self, items: Vec<SettingsItem>) {
        self.items = items;
        if self.selected_index >= self.items.len() && !self.items.is_empty() {
            self.selected_index = self.items.len() - 1;
        }
    }

    /// Set category filter.
    pub fn set_category(&mut self, category: Option<SettingsCategory>) {
        self.active_category = category;
        self.selected_index = 0;
    }

    /// Get the filtered items based on the active category.
    fn filtered_items(&self) -> Vec<&SettingsItem> {
        match self.active_category {
            Some(cat) => self.items.iter().filter(|i| i.category == cat).collect(),
            None => self.items.iter().collect(),
        }
    }

    /// Get the currently selected item from the filtered list.
    pub fn selected_item(&self) -> Option<&SettingsItem> {
        self.filtered_items().get(self.selected_index).copied()
    }

    /// Whether the panel is in editing mode.
    pub fn is_editing(&self) -> bool {
        self.editing
    }

    /// Number of items (filtered).
    pub fn item_count(&self) -> usize {
        self.filtered_items().len()
    }

    /// Render the panel content as a string.
    pub fn render(&self) -> String {
        if self.editing {
            return self.render_edit();
        }
        self.render_list()
    }

    /// Render the list view.
    fn render_list(&self) -> String {
        let mut lines = vec![
            "Settings".to_string(),
            "=".repeat(60),
            String::new(),
        ];

        // Category tabs
        let cat_line: Vec<String> = SettingsCategory::all()
            .iter()
            .map(|c| {
                if self.active_category == Some(*c) {
                    format!("[{}]", c.label())
                } else {
                    c.label().to_string()
                }
            })
            .collect();
        lines.push(format!(
            "  Categories: All  {}",
            cat_line.join("  ")
        ));
        lines.push(String::new());

        let filtered = self.filtered_items();
        if filtered.is_empty() {
            lines.push("  No settings found.".to_string());
        } else {
            lines.push(format!(
                "  {:<30} {:<20} {}",
                "KEY", "VALUE", "SCOPE"
            ));
            lines.push(format!("  {}", "-".repeat(56)));

            for (i, item) in filtered.iter().enumerate() {
                lines.push(item.render_line(i == self.selected_index));
            }
        }

        lines.push(String::new());
        lines.push(
            "  [j/Down] Next  [k/Up] Prev  [Enter] Edit  [1-4] Category  [0] All  [Esc] Close"
                .to_string(),
        );

        lines.join("\n")
    }

    /// Render the edit view.
    fn render_edit(&self) -> String {
        let item = match self.selected_item() {
            Some(i) => i,
            None => return "No item selected.".to_string(),
        };

        [
            format!("Editing: {}", item.key),
            "=".repeat(60),
            String::new(),
            format!("Description: {}", item.description),
            format!("Current:     {}", item.value),
            format!("New value:   {}_", self.edit_buffer),
            String::new(),
            "[Enter] Save  [Esc] Cancel".to_string(),
        ]
        .join("\n")
    }

    /// Handle a key event and return an optional action.
    pub fn handle_input(&mut self, key: KeyEvent) -> Option<SettingsAction> {
        if self.editing {
            return self.handle_edit_input(key);
        }
        self.handle_list_input(key)
    }

    /// Handle input in list view.
    fn handle_list_input(&mut self, key: KeyEvent) -> Option<SettingsAction> {
        let count = self.item_count();
        match key.code {
            KeyCode::Down | KeyCode::Char('j') => {
                if count > 0 {
                    self.selected_index = (self.selected_index + 1) % count;
                }
                None
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if count > 0 {
                    self.selected_index = if self.selected_index == 0 {
                        count - 1
                    } else {
                        self.selected_index - 1
                    };
                }
                None
            }
            KeyCode::Enter => {
                if let Some(item) = self.selected_item() {
                    let key_name = item.key.clone();
                    self.editing = true;
                    self.edit_buffer.clear();
                    Some(SettingsAction::Edit(key_name))
                } else {
                    None
                }
            }
            KeyCode::Char('r') => {
                self.selected_item()
                    .map(|i| SettingsAction::Reset(i.key.clone()))
            }
            KeyCode::Char('1') => {
                self.set_category(Some(SettingsCategory::General));
                Some(SettingsAction::FilterCategory(SettingsCategory::General))
            }
            KeyCode::Char('2') => {
                self.set_category(Some(SettingsCategory::Model));
                Some(SettingsAction::FilterCategory(SettingsCategory::Model))
            }
            KeyCode::Char('3') => {
                self.set_category(Some(SettingsCategory::Permissions));
                Some(SettingsAction::FilterCategory(SettingsCategory::Permissions))
            }
            KeyCode::Char('4') => {
                self.set_category(Some(SettingsCategory::Display));
                Some(SettingsAction::FilterCategory(SettingsCategory::Display))
            }
            KeyCode::Char('0') => {
                self.set_category(None);
                None
            }
            KeyCode::Esc => Some(SettingsAction::Close),
            _ => None,
        }
    }

    /// Handle input in edit view.
    fn handle_edit_input(&mut self, key: KeyEvent) -> Option<SettingsAction> {
        match key.code {
            KeyCode::Enter => {
                self.editing = false;
                let item = self.selected_item()?;
                let action = SettingsAction::Save {
                    key: item.key.clone(),
                    value: self.edit_buffer.clone(),
                    scope: item.scope,
                };
                self.edit_buffer.clear();
                Some(action)
            }
            KeyCode::Esc => {
                self.editing = false;
                self.edit_buffer.clear();
                None
            }
            KeyCode::Backspace => {
                self.edit_buffer.pop();
                None
            }
            KeyCode::Char(c) => {
                self.edit_buffer.push(c);
                None
            }
            _ => None,
        }
    }
}

impl Default for SettingsPanel {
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

    fn sample_items() -> Vec<SettingsItem> {
        vec![
            SettingsItem {
                key: "theme".to_string(),
                value: "dark".to_string(),
                description: "Color theme".to_string(),
                category: SettingsCategory::Display,
                scope: ConfigScope::Global,
            },
            SettingsItem {
                key: "model".to_string(),
                value: "smartcode-opus-4-20250514".to_string(),
                description: "Default model".to_string(),
                category: SettingsCategory::Model,
                scope: ConfigScope::Project,
            },
            SettingsItem {
                key: "auto_approve".to_string(),
                value: "false".to_string(),
                description: "Auto-approve tool use".to_string(),
                category: SettingsCategory::Permissions,
                scope: ConfigScope::Local,
            },
            SettingsItem {
                key: "max_tokens".to_string(),
                value: "4096".to_string(),
                description: "Max output tokens".to_string(),
                category: SettingsCategory::General,
                scope: ConfigScope::Global,
            },
        ]
    }

    #[test]
    fn test_new_panel() {
        let panel = SettingsPanel::new();
        assert_eq!(panel.item_count(), 0);
        assert!(!panel.is_editing());
    }

    #[test]
    fn test_update_items() {
        let mut panel = SettingsPanel::new();
        panel.update_items(sample_items());
        assert_eq!(panel.item_count(), 4);
        assert_eq!(panel.selected_item().unwrap().key, "theme");
    }

    #[test]
    fn test_navigate_down() {
        let mut panel = SettingsPanel::new();
        panel.update_items(sample_items());
        panel.handle_input(make_key(KeyCode::Down));
        assert_eq!(panel.selected_item().unwrap().key, "model");
        panel.handle_input(make_key(KeyCode::Char('j')));
        assert_eq!(panel.selected_item().unwrap().key, "auto_approve");
    }

    #[test]
    fn test_navigate_up_wraps() {
        let mut panel = SettingsPanel::new();
        panel.update_items(sample_items());
        panel.handle_input(make_key(KeyCode::Up));
        assert_eq!(panel.selected_item().unwrap().key, "max_tokens");
    }

    #[test]
    fn test_enter_edit_mode() {
        let mut panel = SettingsPanel::new();
        panel.update_items(sample_items());
        let action = panel.handle_input(make_key(KeyCode::Enter));
        assert_eq!(action, Some(SettingsAction::Edit("theme".to_string())));
        assert!(panel.is_editing());
    }

    #[test]
    fn test_edit_and_save() {
        let mut panel = SettingsPanel::new();
        panel.update_items(sample_items());
        panel.handle_input(make_key(KeyCode::Enter)); // enter edit
        panel.handle_input(make_key(KeyCode::Char('l')));
        panel.handle_input(make_key(KeyCode::Char('i')));
        panel.handle_input(make_key(KeyCode::Char('g')));
        panel.handle_input(make_key(KeyCode::Char('h')));
        panel.handle_input(make_key(KeyCode::Char('t')));
        let action = panel.handle_input(make_key(KeyCode::Enter));
        assert_eq!(
            action,
            Some(SettingsAction::Save {
                key: "theme".to_string(),
                value: "light".to_string(),
                scope: ConfigScope::Global,
            })
        );
        assert!(!panel.is_editing());
    }

    #[test]
    fn test_edit_cancel() {
        let mut panel = SettingsPanel::new();
        panel.update_items(sample_items());
        panel.handle_input(make_key(KeyCode::Enter)); // enter edit
        panel.handle_input(make_key(KeyCode::Char('x')));
        panel.handle_input(make_key(KeyCode::Esc)); // cancel
        assert!(!panel.is_editing());
    }

    #[test]
    fn test_edit_backspace() {
        let mut panel = SettingsPanel::new();
        panel.update_items(sample_items());
        panel.handle_input(make_key(KeyCode::Enter));
        panel.handle_input(make_key(KeyCode::Char('a')));
        panel.handle_input(make_key(KeyCode::Char('b')));
        panel.handle_input(make_key(KeyCode::Backspace));
        let action = panel.handle_input(make_key(KeyCode::Enter));
        assert_eq!(
            action,
            Some(SettingsAction::Save {
                key: "theme".to_string(),
                value: "a".to_string(),
                scope: ConfigScope::Global,
            })
        );
    }

    #[test]
    fn test_filter_by_category() {
        let mut panel = SettingsPanel::new();
        panel.update_items(sample_items());
        let action = panel.handle_input(make_key(KeyCode::Char('2'))); // Model
        assert_eq!(
            action,
            Some(SettingsAction::FilterCategory(SettingsCategory::Model))
        );
        assert_eq!(panel.item_count(), 1);
        assert_eq!(panel.selected_item().unwrap().key, "model");
    }

    #[test]
    fn test_filter_all() {
        let mut panel = SettingsPanel::new();
        panel.update_items(sample_items());
        panel.handle_input(make_key(KeyCode::Char('2'))); // filter
        panel.handle_input(make_key(KeyCode::Char('0'))); // all
        assert_eq!(panel.item_count(), 4);
    }

    #[test]
    fn test_reset_action() {
        let mut panel = SettingsPanel::new();
        panel.update_items(sample_items());
        let action = panel.handle_input(make_key(KeyCode::Char('r')));
        assert_eq!(action, Some(SettingsAction::Reset("theme".to_string())));
    }

    #[test]
    fn test_escape_closes() {
        let mut panel = SettingsPanel::new();
        let action = panel.handle_input(make_key(KeyCode::Esc));
        assert_eq!(action, Some(SettingsAction::Close));
    }

    #[test]
    fn test_render_list_empty() {
        let panel = SettingsPanel::new();
        let output = panel.render();
        assert!(output.contains("No settings found"));
    }

    #[test]
    fn test_render_list_with_items() {
        let mut panel = SettingsPanel::new();
        panel.update_items(sample_items());
        let output = panel.render();
        assert!(output.contains("theme"));
        assert!(output.contains("model"));
        assert!(output.contains("> ")); // selection indicator
    }

    #[test]
    fn test_render_edit_mode() {
        let mut panel = SettingsPanel::new();
        panel.update_items(sample_items());
        panel.handle_input(make_key(KeyCode::Enter));
        let output = panel.render();
        assert!(output.contains("Editing: theme"));
        assert!(output.contains("Current:"));
    }

    #[test]
    fn test_empty_navigation_no_panic() {
        let mut panel = SettingsPanel::new();
        panel.handle_input(make_key(KeyCode::Down));
        panel.handle_input(make_key(KeyCode::Up));
        panel.handle_input(make_key(KeyCode::Char('r')));
    }

    #[test]
    fn test_default_impl() {
        let panel = SettingsPanel::default();
        assert_eq!(panel.item_count(), 0);
    }

    #[test]
    fn test_config_scope_display() {
        assert_eq!(format!("{}", ConfigScope::Global), "global");
        assert_eq!(format!("{}", ConfigScope::Project), "project");
        assert_eq!(format!("{}", ConfigScope::Local), "local");
    }

    #[test]
    fn test_settings_item_render_line() {
        let item = SettingsItem {
            key: "theme".to_string(),
            value: "dark".to_string(),
            description: "Color theme".to_string(),
            category: SettingsCategory::Display,
            scope: ConfigScope::Global,
        };
        let selected = item.render_line(true);
        assert!(selected.starts_with("> "));
        assert!(selected.contains("theme"));
        let unselected = item.render_line(false);
        assert!(unselected.starts_with("  "));
    }

    #[test]
    fn test_settings_item_render_detail() {
        let item = SettingsItem {
            key: "theme".to_string(),
            value: "dark".to_string(),
            description: "Color theme".to_string(),
            category: SettingsCategory::Display,
            scope: ConfigScope::Global,
        };
        let detail = item.render_detail();
        assert!(detail.contains("Key:"));
        assert!(detail.contains("theme"));
        assert!(detail.contains("Actions:"));
    }

    #[test]
    fn test_update_items_clamps_selection() {
        let mut panel = SettingsPanel::new();
        panel.update_items(sample_items());
        panel.selected_index = 3;
        panel.update_items(vec![sample_items()[0].clone()]);
        assert_eq!(panel.selected_index, 0);
    }
}
