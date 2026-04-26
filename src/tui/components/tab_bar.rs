//! Tab bar component for multiple conversations/sessions
//!
//! Add/close tabs, switch with keyboard shortcuts, active tab highlighting.

/// A single tab in the tab bar
#[derive(Debug, Clone)]
pub struct Tab {
    /// Unique tab identifier
    pub id: u64,
    /// Display title
    pub title: String,
    /// Whether this tab has unsaved changes or unread content
    pub dirty: bool,
    /// Whether this tab is pinned (cannot be closed)
    pub pinned: bool,
}

impl Tab {
    /// Create a new tab
    pub fn new(id: u64, title: impl Into<String>) -> Self {
        Self {
            id,
            title: title.into(),
            dirty: false,
            pinned: false,
        }
    }

    /// Mark the tab as dirty
    pub fn set_dirty(&mut self, dirty: bool) {
        self.dirty = dirty;
    }

    /// Pin/unpin the tab
    pub fn set_pinned(&mut self, pinned: bool) {
        self.pinned = pinned;
    }

    /// Render the tab label
    pub fn render_label(&self, is_active: bool) -> String {
        let dirty_marker = if self.dirty { "*" } else { "" };
        let pin_marker = if self.pinned { "\u{1F4CC}" } else { "" };
        if is_active {
            format!("[ {}{}{} ]", pin_marker, self.title, dirty_marker)
        } else {
            format!("  {}{}{}  ", pin_marker, self.title, dirty_marker)
        }
    }
}

/// Tab bar managing multiple tabs
pub struct TabBar {
    tabs: Vec<Tab>,
    active_index: usize,
    next_id: u64,
    /// Maximum number of tabs allowed
    max_tabs: usize,
}

impl TabBar {
    /// Create a new tab bar with an initial tab
    pub fn new(initial_title: impl Into<String>) -> Self {
        let initial_tab = Tab::new(1, initial_title);
        Self {
            tabs: vec![initial_tab],
            active_index: 0,
            next_id: 2,
            max_tabs: 20,
        }
    }

    /// Create an empty tab bar (no tabs)
    pub fn empty() -> Self {
        Self {
            tabs: Vec::new(),
            active_index: 0,
            next_id: 1,
            max_tabs: 20,
        }
    }

    /// Set maximum number of tabs
    pub fn with_max_tabs(mut self, max: usize) -> Self {
        self.max_tabs = max;
        self
    }

    /// Add a new tab and make it active. Returns the new tab's ID.
    /// Returns None if maximum tabs reached.
    pub fn add_tab(&mut self, title: impl Into<String>) -> Option<u64> {
        if self.tabs.len() >= self.max_tabs {
            return None;
        }
        let id = self.next_id;
        self.next_id += 1;
        let tab = Tab::new(id, title);
        self.tabs.push(tab);
        self.active_index = self.tabs.len() - 1;
        Some(id)
    }

    /// Close the tab at the given index. Returns the closed tab's ID.
    /// Cannot close pinned tabs. Does nothing if only one tab remains.
    pub fn close_tab(&mut self, index: usize) -> Option<u64> {
        if self.tabs.len() <= 1 {
            return None;
        }
        if index >= self.tabs.len() {
            return None;
        }
        if self.tabs[index].pinned {
            return None;
        }
        let closed = self.tabs.remove(index);
        if self.active_index >= self.tabs.len() {
            self.active_index = self.tabs.len().saturating_sub(1);
        } else if self.active_index > index {
            self.active_index -= 1;
        }
        Some(closed.id)
    }

    /// Close the currently active tab
    pub fn close_active_tab(&mut self) -> Option<u64> {
        self.close_tab(self.active_index)
    }

    /// Switch to the next tab (wraps around)
    pub fn next_tab(&mut self) {
        if !self.tabs.is_empty() {
            self.active_index = (self.active_index + 1) % self.tabs.len();
        }
    }

    /// Switch to the previous tab (wraps around)
    pub fn prev_tab(&mut self) {
        if !self.tabs.is_empty() {
            self.active_index = if self.active_index == 0 {
                self.tabs.len() - 1
            } else {
                self.active_index - 1
            };
        }
    }

    /// Switch to a specific tab by index
    pub fn switch_to(&mut self, index: usize) {
        if index < self.tabs.len() {
            self.active_index = index;
        }
    }

    /// Switch to a specific tab by ID
    pub fn switch_to_id(&mut self, id: u64) {
        if let Some(index) = self.tabs.iter().position(|t| t.id == id) {
            self.active_index = index;
        }
    }

    /// Get the currently active tab
    pub fn active_tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active_index)
    }

    /// Get mutable reference to active tab
    pub fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.get_mut(self.active_index)
    }

    /// Get the active tab index
    pub fn active_index(&self) -> usize {
        self.active_index
    }

    /// Get all tabs
    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    /// Number of tabs
    pub fn len(&self) -> usize {
        self.tabs.len()
    }

    /// Check if empty
    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    /// Rename the active tab
    pub fn rename_active(&mut self, title: impl Into<String>) {
        if let Some(tab) = self.tabs.get_mut(self.active_index) {
            tab.title = title.into();
        }
    }

    /// Render the full tab bar
    pub fn render(&self, max_width: usize) -> String {
        if self.tabs.is_empty() {
            return String::new();
        }

        let labels: Vec<String> = self
            .tabs
            .iter()
            .enumerate()
            .map(|(i, tab)| tab.render_label(i == self.active_index))
            .collect();

        let full = labels.join("\u{2502}");

        if full.len() <= max_width {
            return full;
        }

        // If too wide, show tabs around the active one
        let active_label = &labels[self.active_index];
        let mut result = active_label.clone();
        let mut left = self.active_index.wrapping_sub(1);
        let mut right = self.active_index + 1;
        let separator = "\u{2502}";

        loop {
            let mut added = false;

            if right < labels.len() {
                let candidate = format!("{}{}{}", result, separator, labels[right]);
                if candidate.len() + 5 <= max_width {
                    result = candidate;
                    right += 1;
                    added = true;
                }
            }

            if left < self.tabs.len() {
                let candidate = format!("{}{}{}", labels[left], separator, result);
                if candidate.len() + 5 <= max_width {
                    result = candidate;
                    left = left.wrapping_sub(1);
                    added = true;
                }
            }

            if !added {
                break;
            }
        }

        // Add ellipsis indicators
        if self.active_index > 0 && (left == usize::MAX || left >= self.tabs.len()) {
            // We might have skipped some on the left
        }
        if right < self.tabs.len() {
            result.push_str(" ...");
        }

        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tab_bar_new() {
        let bar = TabBar::new("Chat 1");
        assert_eq!(bar.len(), 1);
        assert_eq!(bar.active_index(), 0);
        assert_eq!(bar.active_tab().unwrap().title, "Chat 1");
    }

    #[test]
    fn test_add_tab() {
        let mut bar = TabBar::new("Chat 1");
        let id = bar.add_tab("Chat 2");
        assert!(id.is_some());
        assert_eq!(bar.len(), 2);
        assert_eq!(bar.active_index(), 1); // New tab becomes active
        assert_eq!(bar.active_tab().unwrap().title, "Chat 2");
    }

    #[test]
    fn test_close_tab() {
        let mut bar = TabBar::new("Chat 1");
        bar.add_tab("Chat 2");
        bar.add_tab("Chat 3");
        bar.switch_to(1);
        let closed = bar.close_tab(1);
        assert!(closed.is_some());
        assert_eq!(bar.len(), 2);
    }

    #[test]
    fn test_cannot_close_last_tab() {
        let mut bar = TabBar::new("Only tab");
        let result = bar.close_tab(0);
        assert!(result.is_none());
        assert_eq!(bar.len(), 1);
    }

    #[test]
    fn test_cannot_close_pinned_tab() {
        let mut bar = TabBar::new("Pinned");
        bar.add_tab("Other");
        bar.tabs[0].set_pinned(true);
        let result = bar.close_tab(0);
        assert!(result.is_none());
    }

    #[test]
    fn test_next_prev_tab() {
        let mut bar = TabBar::new("A");
        bar.add_tab("B");
        bar.add_tab("C");
        bar.switch_to(0);
        assert_eq!(bar.active_index(), 0);
        bar.next_tab();
        assert_eq!(bar.active_index(), 1);
        bar.next_tab();
        assert_eq!(bar.active_index(), 2);
        bar.next_tab(); // wraps
        assert_eq!(bar.active_index(), 0);
        bar.prev_tab(); // wraps back
        assert_eq!(bar.active_index(), 2);
    }

    #[test]
    fn test_switch_to_id() {
        let mut bar = TabBar::new("First");
        let id = bar.add_tab("Second").unwrap();
        bar.switch_to(0);
        bar.switch_to_id(id);
        assert_eq!(bar.active_tab().unwrap().title, "Second");
    }

    #[test]
    fn test_rename_active() {
        let mut bar = TabBar::new("Old name");
        bar.rename_active("New name");
        assert_eq!(bar.active_tab().unwrap().title, "New name");
    }

    #[test]
    fn test_tab_dirty_marker() {
        let mut tab = Tab::new(1, "Test");
        assert!(!tab.dirty);
        tab.set_dirty(true);
        let label = tab.render_label(true);
        assert!(label.contains("*"));
    }

    #[test]
    fn test_render_tab_bar() {
        let mut bar = TabBar::new("Chat 1");
        bar.add_tab("Chat 2");
        bar.switch_to(0);
        let rendered = bar.render(100);
        assert!(rendered.contains("Chat 1"));
        assert!(rendered.contains("Chat 2"));
    }

    #[test]
    fn test_max_tabs_limit() {
        let mut bar = TabBar::new("First").with_max_tabs(3);
        bar.add_tab("Second");
        bar.add_tab("Third");
        let result = bar.add_tab("Fourth");
        assert!(result.is_none());
        assert_eq!(bar.len(), 3);
    }

    #[test]
    fn test_empty_tab_bar() {
        let bar = TabBar::empty();
        assert!(bar.is_empty());
        assert!(bar.active_tab().is_none());
    }
}
