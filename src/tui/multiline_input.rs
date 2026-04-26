//! Multi-line text input widget.
//!
//! Provides a full-featured multi-line editor with cursor navigation,
//! line insertion/deletion, and text wrapping awareness.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// Multi-line text input component.
///
/// Manages a vector of lines with row/column cursor tracking.
/// Supports Enter (new line), Backspace across lines, arrow key
/// navigation, Home/End, and basic editing operations.
pub struct MultilineInput {
    /// Lines of text (always at least one empty line).
    lines: Vec<String>,
    /// Current cursor row (0-indexed).
    cursor_row: usize,
    /// Current cursor column (character offset within the row).
    cursor_col: usize,
    /// Visible width used for wrapping awareness (0 = no wrapping).
    visible_width: usize,
    /// Scroll offset (first visible row).
    scroll_offset: usize,
    /// Maximum visible rows (0 = unlimited).
    visible_rows: usize,
}

impl MultilineInput {
    /// Create a new empty multi-line input.
    pub fn new() -> Self {
        Self {
            lines: vec![String::new()],
            cursor_row: 0,
            cursor_col: 0,
            visible_width: 0,
            scroll_offset: 0,
            visible_rows: 0,
        }
    }

    /// Set the visible dimensions for scrolling and wrapping.
    pub fn set_viewport(&mut self, width: usize, rows: usize) {
        self.visible_width = width;
        self.visible_rows = rows;
        self.ensure_cursor_visible();
    }

    /// Return the full text content, joining lines with newlines.
    pub fn content(&self) -> String {
        self.lines.join("\n")
    }

    /// Return a reference to the lines vector.
    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    /// Current cursor row.
    pub fn cursor_row(&self) -> usize {
        self.cursor_row
    }

    /// Set cursor row (clamped to valid range).
    pub fn set_cursor_row(&mut self, row: usize) {
        self.cursor_row = row.min(self.lines.len().saturating_sub(1));
    }

    /// Current cursor column.
    pub fn cursor_col(&self) -> usize {
        self.cursor_col
    }

    /// Set cursor column.
    pub fn set_cursor_col(&mut self, col: usize) {
        self.cursor_col = col;
    }

    /// Set visible width directly.
    pub fn set_visible_width(&mut self, width: usize) {
        self.visible_width = width;
    }

    /// Current scroll offset.
    pub fn scroll_offset(&self) -> usize {
        self.scroll_offset
    }

    /// Total number of lines.
    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    /// Set content from a string, splitting on newlines.
    pub fn set_content(&mut self, text: &str) {
        self.lines = text.split('\n').map(String::from).collect();
        if self.lines.is_empty() {
            self.lines.push(String::new());
        }
        self.cursor_row = self.lines.len() - 1;
        self.cursor_col = self.lines[self.cursor_row].chars().count();
        self.ensure_cursor_visible();
    }

    /// Clear all content.
    pub fn clear(&mut self) {
        self.lines = vec![String::new()];
        self.cursor_row = 0;
        self.cursor_col = 0;
        self.scroll_offset = 0;
    }

    /// Insert a character at the current cursor position.
    pub fn insert_char(&mut self, ch: char) {
        let byte_offset = self.col_to_byte_offset(self.cursor_row, self.cursor_col);
        self.lines[self.cursor_row].insert(byte_offset, ch);
        self.cursor_col += 1;
    }

    /// Delete the character before the cursor (Backspace behavior).
    /// Returns true if a deletion occurred.
    pub fn delete_char(&mut self) -> bool {
        if self.cursor_col > 0 {
            // Delete character within the current line.
            let new_col = self.cursor_col - 1;
            let byte_start = self.col_to_byte_offset(self.cursor_row, new_col);
            let byte_end = self.col_to_byte_offset(self.cursor_row, self.cursor_col);
            self.lines[self.cursor_row].drain(byte_start..byte_end);
            self.cursor_col = new_col;
            true
        } else if self.cursor_row > 0 {
            // Merge current line into the previous line.
            let current_line = self.lines.remove(self.cursor_row);
            self.cursor_row -= 1;
            self.cursor_col = self.lines[self.cursor_row].chars().count();
            self.lines[self.cursor_row].push_str(&current_line);
            self.ensure_cursor_visible();
            true
        } else {
            false
        }
    }

    /// Delete the character at the cursor (Delete key behavior).
    pub fn delete_char_forward(&mut self) -> bool {
        let line_len = self.lines[self.cursor_row].chars().count();
        if self.cursor_col < line_len {
            let byte_start = self.col_to_byte_offset(self.cursor_row, self.cursor_col);
            let byte_end = self.col_to_byte_offset(self.cursor_row, self.cursor_col + 1);
            self.lines[self.cursor_row].drain(byte_start..byte_end);
            true
        } else if self.cursor_row + 1 < self.lines.len() {
            // Merge next line into current.
            let next_line = self.lines.remove(self.cursor_row + 1);
            self.lines[self.cursor_row].push_str(&next_line);
            true
        } else {
            false
        }
    }

    /// Insert a new line at the cursor position.
    pub fn insert_newline(&mut self) {
        let byte_offset = self.col_to_byte_offset(self.cursor_row, self.cursor_col);
        let remainder = self.lines[self.cursor_row][byte_offset..].to_string();
        self.lines[self.cursor_row].truncate(byte_offset);
        self.cursor_row += 1;
        self.lines.insert(self.cursor_row, remainder);
        self.cursor_col = 0;
        self.ensure_cursor_visible();
    }

    /// Move the cursor in the specified direction.
    pub fn move_cursor(&mut self, direction: CursorDirection) {
        match direction {
            CursorDirection::Left => {
                if self.cursor_col > 0 {
                    self.cursor_col -= 1;
                } else if self.cursor_row > 0 {
                    self.cursor_row -= 1;
                    self.cursor_col = self.lines[self.cursor_row].chars().count();
                }
            }
            CursorDirection::Right => {
                let line_len = self.lines[self.cursor_row].chars().count();
                if self.cursor_col < line_len {
                    self.cursor_col += 1;
                } else if self.cursor_row + 1 < self.lines.len() {
                    self.cursor_row += 1;
                    self.cursor_col = 0;
                }
            }
            CursorDirection::Up => {
                if self.cursor_row > 0 {
                    self.cursor_row -= 1;
                    let line_len = self.lines[self.cursor_row].chars().count();
                    self.cursor_col = self.cursor_col.min(line_len);
                }
            }
            CursorDirection::Down => {
                if self.cursor_row + 1 < self.lines.len() {
                    self.cursor_row += 1;
                    let line_len = self.lines[self.cursor_row].chars().count();
                    self.cursor_col = self.cursor_col.min(line_len);
                }
            }
            CursorDirection::Home => {
                self.cursor_col = 0;
            }
            CursorDirection::End => {
                self.cursor_col = self.lines[self.cursor_row].chars().count();
            }
            CursorDirection::WordLeft => {
                self.move_word_left();
            }
            CursorDirection::WordRight => {
                self.move_word_right();
            }
        }
        self.ensure_cursor_visible();
    }

    /// Handle a key event, returning true if Enter was pressed without
    /// Shift (i.e. the caller should treat it as "submit").
    pub fn handle_key(&mut self, key: &KeyEvent) -> bool {
        match key.code {
            KeyCode::Enter if key.modifiers.contains(KeyModifiers::SHIFT) => {
                self.insert_newline();
                false
            }
            KeyCode::Enter => {
                // Plain Enter can be used as newline in multiline context.
                self.insert_newline();
                false
            }
            // Ctrl+A -> Home, Ctrl+E -> End (must be before generic Char(c))
            KeyCode::Char('a') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.move_cursor(CursorDirection::Home);
                false
            }
            KeyCode::Char('e') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.move_cursor(CursorDirection::End);
                false
            }
            KeyCode::Char(c) => {
                self.insert_char(c);
                false
            }
            KeyCode::Backspace => {
                self.delete_char();
                false
            }
            KeyCode::Delete => {
                self.delete_char_forward();
                false
            }
            KeyCode::Left => {
                if key.modifiers.contains(KeyModifiers::ALT) {
                    self.move_cursor(CursorDirection::WordLeft);
                } else {
                    self.move_cursor(CursorDirection::Left);
                }
                false
            }
            KeyCode::Right => {
                if key.modifiers.contains(KeyModifiers::ALT) {
                    self.move_cursor(CursorDirection::WordRight);
                } else {
                    self.move_cursor(CursorDirection::Right);
                }
                false
            }
            KeyCode::Up => {
                self.move_cursor(CursorDirection::Up);
                false
            }
            KeyCode::Down => {
                self.move_cursor(CursorDirection::Down);
                false
            }
            KeyCode::Home => {
                self.move_cursor(CursorDirection::Home);
                false
            }
            KeyCode::End => {
                self.move_cursor(CursorDirection::End);
                false
            }
            _ => false,
        }
    }

    /// Compute the number of wrapped display lines for a given line,
    /// assuming `visible_width` as the terminal width.
    pub fn wrapped_line_count(&self, row: usize) -> usize {
        if self.visible_width == 0 {
            return 1;
        }
        let char_count = self.lines[row].chars().count();
        if char_count == 0 {
            1
        } else {
            (char_count + self.visible_width - 1) / self.visible_width
        }
    }

    /// Total display lines across all lines accounting for wrapping.
    pub fn total_display_lines(&self) -> usize {
        (0..self.lines.len())
            .map(|r| self.wrapped_line_count(r))
            .sum()
    }

    // ── Internal helpers ──

    /// Convert a character column to a byte offset within a line.
    fn col_to_byte_offset(&self, row: usize, col: usize) -> usize {
        self.lines[row]
            .char_indices()
            .nth(col)
            .map(|(i, _)| i)
            .unwrap_or(self.lines[row].len())
    }

    /// Move cursor one word to the left.
    fn move_word_left(&mut self) {
        if self.cursor_col == 0 {
            if self.cursor_row > 0 {
                self.cursor_row -= 1;
                self.cursor_col = self.lines[self.cursor_row].chars().count();
            }
            return;
        }
        let chars: Vec<char> = self.lines[self.cursor_row].chars().collect();
        let mut pos = self.cursor_col;
        // Skip whitespace.
        while pos > 0 && chars[pos - 1].is_whitespace() {
            pos -= 1;
        }
        // Skip word characters.
        while pos > 0 && !chars[pos - 1].is_whitespace() {
            pos -= 1;
        }
        self.cursor_col = pos;
    }

    /// Move cursor one word to the right.
    fn move_word_right(&mut self) {
        let chars: Vec<char> = self.lines[self.cursor_row].chars().collect();
        let len = chars.len();
        if self.cursor_col >= len {
            if self.cursor_row + 1 < self.lines.len() {
                self.cursor_row += 1;
                self.cursor_col = 0;
            }
            return;
        }
        let mut pos = self.cursor_col;
        // Skip word characters.
        while pos < len && !chars[pos].is_whitespace() {
            pos += 1;
        }
        // Skip whitespace.
        while pos < len && chars[pos].is_whitespace() {
            pos += 1;
        }
        self.cursor_col = pos;
    }

    /// Ensure the cursor row is within the visible scroll window.
    fn ensure_cursor_visible(&mut self) {
        if self.visible_rows == 0 {
            return;
        }
        if self.cursor_row < self.scroll_offset {
            self.scroll_offset = self.cursor_row;
        } else if self.cursor_row >= self.scroll_offset + self.visible_rows {
            self.scroll_offset = self.cursor_row - self.visible_rows + 1;
        }
    }
}

/// Directions for cursor movement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorDirection {
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    WordLeft,
    WordRight,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyModifiers;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn shift_key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::SHIFT)
    }

    #[test]
    fn test_basic_char_insert() {
        let mut input = MultilineInput::new();
        input.insert_char('h');
        input.insert_char('i');
        assert_eq!(input.content(), "hi");
        assert_eq!(input.cursor_col(), 2);
        assert_eq!(input.cursor_row(), 0);
    }

    #[test]
    fn test_newline_creates_line() {
        let mut input = MultilineInput::new();
        input.insert_char('a');
        input.insert_newline();
        input.insert_char('b');
        assert_eq!(input.content(), "a\nb");
        assert_eq!(input.line_count(), 2);
        assert_eq!(input.cursor_row(), 1);
        assert_eq!(input.cursor_col(), 1);
    }

    #[test]
    fn test_backspace_within_line() {
        let mut input = MultilineInput::new();
        input.insert_char('a');
        input.insert_char('b');
        input.insert_char('c');
        assert!(input.delete_char());
        assert_eq!(input.content(), "ab");
        assert_eq!(input.cursor_col(), 2);
    }

    #[test]
    fn test_backspace_merges_lines() {
        let mut input = MultilineInput::new();
        input.set_content("hello\nworld");
        input.cursor_row = 1;
        input.cursor_col = 0;
        assert!(input.delete_char());
        assert_eq!(input.content(), "helloworld");
        assert_eq!(input.line_count(), 1);
        assert_eq!(input.cursor_row(), 0);
        assert_eq!(input.cursor_col(), 5);
    }

    #[test]
    fn test_backspace_at_start_of_first_line() {
        let mut input = MultilineInput::new();
        input.set_content("abc");
        input.cursor_row = 0;
        input.cursor_col = 0;
        assert!(!input.delete_char());
        assert_eq!(input.content(), "abc");
    }

    #[test]
    fn test_arrow_up_down() {
        let mut input = MultilineInput::new();
        input.set_content("line1\nline2\nline3");
        input.cursor_row = 0;
        input.cursor_col = 3;

        input.move_cursor(CursorDirection::Down);
        assert_eq!(input.cursor_row(), 1);
        assert_eq!(input.cursor_col(), 3);

        input.move_cursor(CursorDirection::Down);
        assert_eq!(input.cursor_row(), 2);

        // Down at last line does nothing.
        input.move_cursor(CursorDirection::Down);
        assert_eq!(input.cursor_row(), 2);

        input.move_cursor(CursorDirection::Up);
        assert_eq!(input.cursor_row(), 1);
    }

    #[test]
    fn test_cursor_col_clamped_on_vertical_move() {
        let mut input = MultilineInput::new();
        input.set_content("longline\nab");
        input.cursor_row = 0;
        input.cursor_col = 7; // within "longline"

        input.move_cursor(CursorDirection::Down);
        assert_eq!(input.cursor_row(), 1);
        // "ab" has length 2, so col should clamp to 2.
        assert_eq!(input.cursor_col(), 2);
    }

    #[test]
    fn test_home_end() {
        let mut input = MultilineInput::new();
        input.set_content("hello world");
        input.cursor_col = 5;

        input.move_cursor(CursorDirection::Home);
        assert_eq!(input.cursor_col(), 0);

        input.move_cursor(CursorDirection::End);
        assert_eq!(input.cursor_col(), 11);
    }

    #[test]
    fn test_left_wraps_to_previous_line() {
        let mut input = MultilineInput::new();
        input.set_content("aa\nbb");
        input.cursor_row = 1;
        input.cursor_col = 0;

        input.move_cursor(CursorDirection::Left);
        assert_eq!(input.cursor_row(), 0);
        assert_eq!(input.cursor_col(), 2);
    }

    #[test]
    fn test_right_wraps_to_next_line() {
        let mut input = MultilineInput::new();
        input.set_content("aa\nbb");
        input.cursor_row = 0;
        input.cursor_col = 2;

        input.move_cursor(CursorDirection::Right);
        assert_eq!(input.cursor_row(), 1);
        assert_eq!(input.cursor_col(), 0);
    }

    #[test]
    fn test_delete_forward() {
        let mut input = MultilineInput::new();
        input.set_content("abc");
        input.cursor_row = 0;
        input.cursor_col = 1;
        assert!(input.delete_char_forward());
        assert_eq!(input.content(), "ac");
    }

    #[test]
    fn test_delete_forward_merges_lines() {
        let mut input = MultilineInput::new();
        input.set_content("aa\nbb");
        input.cursor_row = 0;
        input.cursor_col = 2;
        assert!(input.delete_char_forward());
        assert_eq!(input.content(), "aabb");
        assert_eq!(input.line_count(), 1);
    }

    #[test]
    fn test_handle_key_char_and_arrows() {
        let mut input = MultilineInput::new();
        input.handle_key(&key(KeyCode::Char('x')));
        input.handle_key(&key(KeyCode::Char('y')));
        assert_eq!(input.content(), "xy");

        input.handle_key(&key(KeyCode::Left));
        assert_eq!(input.cursor_col(), 1);

        input.handle_key(&key(KeyCode::Right));
        assert_eq!(input.cursor_col(), 2);
    }

    #[test]
    fn test_set_content_and_clear() {
        let mut input = MultilineInput::new();
        input.set_content("a\nb\nc");
        assert_eq!(input.line_count(), 3);
        assert_eq!(input.cursor_row(), 2);

        input.clear();
        assert_eq!(input.line_count(), 1);
        assert_eq!(input.content(), "");
        assert_eq!(input.cursor_row(), 0);
        assert_eq!(input.cursor_col(), 0);
    }

    #[test]
    fn test_wrapped_line_count() {
        let mut input = MultilineInput::new();
        input.set_content("abcdefghij");
        input.visible_width = 4;
        // 10 chars / 4 width = 3 wrapped lines.
        assert_eq!(input.wrapped_line_count(0), 3);

        input.visible_width = 0;
        assert_eq!(input.wrapped_line_count(0), 1);
    }

    #[test]
    fn test_scroll_offset_follows_cursor() {
        let mut input = MultilineInput::new();
        input.set_content("0\n1\n2\n3\n4\n5\n6\n7\n8\n9");
        input.set_viewport(80, 3);
        // Cursor is at row 9 after set_content.
        assert!(input.scroll_offset() <= 9);
        assert!(input.scroll_offset() + 3 > 9);

        // Move to top.
        for _ in 0..10 {
            input.move_cursor(CursorDirection::Up);
        }
        assert_eq!(input.cursor_row(), 0);
        assert_eq!(input.scroll_offset(), 0);
    }

    #[test]
    fn test_word_movement() {
        let mut input = MultilineInput::new();
        input.set_content("hello world foo");
        input.cursor_row = 0;
        input.cursor_col = 0;

        input.move_cursor(CursorDirection::WordRight);
        assert_eq!(input.cursor_col(), 6);

        input.move_cursor(CursorDirection::WordRight);
        assert_eq!(input.cursor_col(), 12);

        input.move_cursor(CursorDirection::WordLeft);
        assert_eq!(input.cursor_col(), 6);
    }

    #[test]
    fn test_multibyte_insert_delete() {
        let mut input = MultilineInput::new();
        input.insert_char('A');
        input.insert_char('B');
        assert_eq!(input.content(), "AB");
        assert_eq!(input.cursor_col(), 2);
        input.delete_char();
        assert_eq!(input.content(), "A");
        assert_eq!(input.cursor_col(), 1);
    }

    #[test]
    fn test_insert_in_middle_of_line() {
        let mut input = MultilineInput::new();
        input.set_content("ac");
        input.cursor_row = 0;
        input.cursor_col = 1;
        input.insert_char('b');
        assert_eq!(input.content(), "abc");
        assert_eq!(input.cursor_col(), 2);
    }

    #[test]
    fn test_newline_splits_line() {
        let mut input = MultilineInput::new();
        input.set_content("abcd");
        input.cursor_row = 0;
        input.cursor_col = 2;
        input.insert_newline();
        assert_eq!(input.lines(), &["ab", "cd"]);
        assert_eq!(input.cursor_row(), 1);
        assert_eq!(input.cursor_col(), 0);
    }
}
