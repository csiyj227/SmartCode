//! Modal dialog component
//!
//! Supports confirm/cancel, multi-option selection, and text input dialogs.
//! Keyboard navigation and focus management.

/// Dialog type
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DialogType {
    /// Yes/No confirmation
    Confirm,
    /// Multi-option selection
    Select,
    /// Informational (single OK button)
    Info,
    /// Error display
    Error,
    /// Warning display
    Warning,
    /// Text input dialog
    Input,
}

/// A single dialog option/button
#[derive(Debug, Clone)]
pub struct DialogOption {
    pub label: String,
    pub value: String,
    pub description: Option<String>,
    pub is_default: bool,
}

impl DialogOption {
    /// Create a simple option with label and value
    pub fn new(label: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            value: value.into(),
            description: None,
            is_default: false,
        }
    }

    /// Set as the default option
    pub fn default(mut self) -> Self {
        self.is_default = true;
        self
    }

    /// Add a description
    pub fn with_description(mut self, desc: impl Into<String>) -> Self {
        self.description = Some(desc.into());
        self
    }
}

/// Dialog result
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DialogResult {
    /// User confirmed / selected a value
    Confirmed(String),
    /// User cancelled
    Cancelled,
    /// Dialog still open
    Pending,
}

/// Focus area within the dialog
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogFocus {
    /// Focus on the options/buttons
    Options,
    /// Focus on the text input field
    InputField,
}

/// Modal dialog component
#[derive(Debug, Clone)]
pub struct Dialog {
    pub title: String,
    pub message: String,
    pub dialog_type: DialogType,
    pub options: Vec<DialogOption>,
    pub selected: usize,
    /// Text input content (for Input dialogs)
    pub input_text: String,
    /// Cursor position in input text
    pub input_cursor: usize,
    /// Current focus area
    pub focus: DialogFocus,
    /// Whether the dialog is visible
    pub visible: bool,
    /// Result once the dialog has been resolved
    pub result: DialogResult,
    /// Maximum width of the dialog (0 = auto)
    pub max_width: usize,
}

impl Dialog {
    /// Create a confirmation dialog (Yes/No)
    pub fn confirm(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            message: message.into(),
            dialog_type: DialogType::Confirm,
            options: vec![
                DialogOption::new("Yes", "yes").default(),
                DialogOption::new("No", "no"),
            ],
            selected: 0,
            input_text: String::new(),
            input_cursor: 0,
            focus: DialogFocus::Options,
            visible: true,
            result: DialogResult::Pending,
            max_width: 0,
        }
    }

    /// Create an informational dialog
    pub fn info(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            message: message.into(),
            dialog_type: DialogType::Info,
            options: vec![DialogOption::new("OK", "ok").default()],
            selected: 0,
            input_text: String::new(),
            input_cursor: 0,
            focus: DialogFocus::Options,
            visible: true,
            result: DialogResult::Pending,
            max_width: 0,
        }
    }

    /// Create an error dialog
    pub fn error(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            message: message.into(),
            dialog_type: DialogType::Error,
            options: vec![DialogOption::new("OK", "ok").default()],
            selected: 0,
            input_text: String::new(),
            input_cursor: 0,
            focus: DialogFocus::Options,
            visible: true,
            result: DialogResult::Pending,
            max_width: 0,
        }
    }

    /// Create a warning dialog
    pub fn warning(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            message: message.into(),
            dialog_type: DialogType::Warning,
            options: vec![
                DialogOption::new("OK", "ok").default(),
                DialogOption::new("Cancel", "cancel"),
            ],
            selected: 0,
            input_text: String::new(),
            input_cursor: 0,
            focus: DialogFocus::Options,
            visible: true,
            result: DialogResult::Pending,
            max_width: 0,
        }
    }

    /// Create a selection dialog with custom options
    pub fn select(title: impl Into<String>, options: Vec<DialogOption>) -> Self {
        Self {
            title: title.into(),
            message: String::new(),
            dialog_type: DialogType::Select,
            options,
            selected: 0,
            input_text: String::new(),
            input_cursor: 0,
            focus: DialogFocus::Options,
            visible: true,
            result: DialogResult::Pending,
            max_width: 0,
        }
    }

    /// Create a text input dialog
    pub fn input(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            message: message.into(),
            dialog_type: DialogType::Input,
            options: vec![
                DialogOption::new("OK", "ok").default(),
                DialogOption::new("Cancel", "cancel"),
            ],
            selected: 0,
            input_text: String::new(),
            input_cursor: 0,
            focus: DialogFocus::InputField,
            visible: true,
            result: DialogResult::Pending,
            max_width: 0,
        }
    }

    /// Set maximum width for the dialog
    pub fn with_max_width(mut self, width: usize) -> Self {
        self.max_width = width;
        self
    }

    /// Move selection up
    pub fn move_up(&mut self) {
        if self.focus == DialogFocus::Options && self.selected > 0 {
            self.selected -= 1;
        }
    }

    /// Move selection down
    pub fn move_down(&mut self) {
        if self.focus == DialogFocus::Options
            && self.selected < self.options.len().saturating_sub(1)
        {
            self.selected += 1;
        }
    }

    /// Toggle focus between input field and options (for Input dialogs)
    pub fn toggle_focus(&mut self) {
        if self.dialog_type == DialogType::Input {
            self.focus = match self.focus {
                DialogFocus::InputField => DialogFocus::Options,
                DialogFocus::Options => DialogFocus::InputField,
            };
        }
    }

    /// Insert a character into the input field
    pub fn input_char(&mut self, ch: char) {
        if self.focus == DialogFocus::InputField {
            self.input_text.insert(self.input_cursor, ch);
            self.input_cursor += ch.len_utf8();
        }
    }

    /// Delete the character before the cursor
    pub fn input_backspace(&mut self) {
        if self.focus == DialogFocus::InputField && self.input_cursor > 0 {
            // Find the previous char boundary
            let prev = self.input_text[..self.input_cursor]
                .char_indices()
                .last()
                .map(|(i, _)| i)
                .unwrap_or(0);
            self.input_text.remove(prev);
            self.input_cursor = prev;
        }
    }

    /// Move input cursor left
    pub fn input_cursor_left(&mut self) {
        if self.input_cursor > 0 {
            let prev = self.input_text[..self.input_cursor]
                .char_indices()
                .last()
                .map(|(i, _)| i)
                .unwrap_or(0);
            self.input_cursor = prev;
        }
    }

    /// Move input cursor right
    pub fn input_cursor_right(&mut self) {
        if self.input_cursor < self.input_text.len() {
            let next = self.input_text[self.input_cursor..]
                .char_indices()
                .nth(1)
                .map(|(i, _)| self.input_cursor + i)
                .unwrap_or(self.input_text.len());
            self.input_cursor = next;
        }
    }

    /// Confirm the current selection or input
    pub fn confirm_selection(&mut self) {
        if self.dialog_type == DialogType::Input {
            self.result = DialogResult::Confirmed(self.input_text.clone());
        } else if let Some(opt) = self.options.get(self.selected) {
            self.result = DialogResult::Confirmed(opt.value.clone());
        }
        self.visible = false;
    }

    /// Cancel the dialog
    pub fn cancel(&mut self) {
        self.result = DialogResult::Cancelled;
        self.visible = false;
    }

    /// Get the currently selected option value
    pub fn selected_value(&self) -> Option<&str> {
        self.options.get(self.selected).map(|o| o.value.as_str())
    }

    /// Check if the dialog has been resolved
    pub fn is_resolved(&self) -> bool {
        self.result != DialogResult::Pending
    }

    /// Render the dialog as a text string
    pub fn render(&self) -> String {
        let title_line = format!("\u{250C}\u{2500} {} \u{2500}\u{2510}", self.title);
        let mut lines = vec![title_line];

        if !self.message.is_empty() {
            lines.push(format!("\u{2502} {} \u{2502}", self.message));
        }

        // Input field for Input dialogs
        if self.dialog_type == DialogType::Input {
            let cursor_indicator = if self.focus == DialogFocus::InputField { "_" } else { "" };
            lines.push(format!(
                "\u{2502} > {}{} \u{2502}",
                self.input_text, cursor_indicator
            ));
        }

        lines.push("\u{2502}".to_string());

        for (i, opt) in self.options.iter().enumerate() {
            let marker = if i == self.selected && self.focus == DialogFocus::Options {
                "\u{25B8}"
            } else {
                " "
            };
            let mut line = format!("\u{2502} {} {}", marker, opt.label);
            if let Some(desc) = &opt.description {
                line.push_str(&format!(" \u{2014} {}", desc));
            }
            line.push_str(" \u{2502}");
            lines.push(line);
        }

        lines.push("\u{2514}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2518}".to_string());
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_confirm_dialog_defaults() {
        let d = Dialog::confirm("Confirm", "Proceed?");
        assert_eq!(d.dialog_type, DialogType::Confirm);
        assert_eq!(d.options.len(), 2);
        assert_eq!(d.selected_value(), Some("yes"));
        assert!(d.visible);
        assert!(!d.is_resolved());
    }

    #[test]
    fn test_select_navigation() {
        let opts = vec![
            DialogOption::new("A", "a"),
            DialogOption::new("B", "b"),
            DialogOption::new("C", "c"),
        ];
        let mut d = Dialog::select("Pick", opts);
        assert_eq!(d.selected_value(), Some("a"));
        d.move_down();
        assert_eq!(d.selected_value(), Some("b"));
        d.move_down();
        assert_eq!(d.selected_value(), Some("c"));
        d.move_down(); // should not go past end
        assert_eq!(d.selected_value(), Some("c"));
        d.move_up();
        assert_eq!(d.selected_value(), Some("b"));
    }

    #[test]
    fn test_confirm_and_cancel() {
        let mut d = Dialog::confirm("Test", "?");
        d.confirm_selection();
        assert_eq!(d.result, DialogResult::Confirmed("yes".into()));
        assert!(!d.visible);

        let mut d2 = Dialog::confirm("Test2", "?");
        d2.cancel();
        assert_eq!(d2.result, DialogResult::Cancelled);
    }

    #[test]
    fn test_input_dialog_typing() {
        let mut d = Dialog::input("Name", "Enter your name:");
        assert_eq!(d.focus, DialogFocus::InputField);
        d.input_char('H');
        d.input_char('i');
        assert_eq!(d.input_text, "Hi");
        d.input_backspace();
        assert_eq!(d.input_text, "H");
    }

    #[test]
    fn test_input_dialog_confirm_returns_text() {
        let mut d = Dialog::input("Name", "Enter:");
        d.input_char('A');
        d.input_char('B');
        d.confirm_selection();
        assert_eq!(d.result, DialogResult::Confirmed("AB".into()));
    }

    #[test]
    fn test_toggle_focus() {
        let mut d = Dialog::input("Test", "msg");
        assert_eq!(d.focus, DialogFocus::InputField);
        d.toggle_focus();
        assert_eq!(d.focus, DialogFocus::Options);
        d.toggle_focus();
        assert_eq!(d.focus, DialogFocus::InputField);
    }

    #[test]
    fn test_error_dialog() {
        let d = Dialog::error("Error", "Something went wrong");
        assert_eq!(d.dialog_type, DialogType::Error);
        assert_eq!(d.options.len(), 1);
    }

    #[test]
    fn test_warning_dialog() {
        let d = Dialog::warning("Warning", "Are you sure?");
        assert_eq!(d.dialog_type, DialogType::Warning);
        assert_eq!(d.options.len(), 2);
    }

    #[test]
    fn test_render_contains_title_and_message() {
        let d = Dialog::info("Info Title", "Info message body");
        let r = d.render();
        assert!(r.contains("Info Title"));
        assert!(r.contains("Info message body"));
    }

    #[test]
    fn test_dialog_option_builder() {
        let opt = DialogOption::new("Save", "save")
            .default()
            .with_description("Save changes");
        assert!(opt.is_default);
        assert_eq!(opt.description, Some("Save changes".into()));
    }

    #[test]
    fn test_input_cursor_movement() {
        let mut d = Dialog::input("Test", "msg");
        d.input_char('a');
        d.input_char('b');
        d.input_char('c');
        assert_eq!(d.input_cursor, 3);
        d.input_cursor_left();
        assert_eq!(d.input_cursor, 2);
        d.input_cursor_right();
        assert_eq!(d.input_cursor, 3);
    }

    #[test]
    fn test_max_width() {
        let d = Dialog::info("Test", "msg").with_max_width(40);
        assert_eq!(d.max_width, 40);
    }
}
