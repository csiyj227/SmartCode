//! In-chat search functionality for the TUI.
//!
//! Provides incremental text search across chat messages with
//! forward/backward navigation and match highlighting.

/// Direction of search traversal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchDirection {
    Forward,
    Backward,
}

/// A single search hit location.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchMatch {
    /// Index of the message in the message list.
    pub message_index: usize,
    /// Byte offset within the message content.
    pub offset: usize,
    /// Length of the matched text in bytes.
    pub length: usize,
}

/// Stateful search across chat messages.
#[derive(Debug, Clone)]
pub struct SearchState {
    pub query: String,
    pub results: Vec<SearchMatch>,
    pub current_index: usize,
    pub is_active: bool,
    pub direction: SearchDirection,
}

impl SearchState {
    /// Create a new inactive search state.
    pub fn new() -> Self {
        Self {
            query: String::new(),
            results: Vec::new(),
            current_index: 0,
            is_active: false,
            direction: SearchDirection::Forward,
        }
    }

    /// Activate the search overlay.
    pub fn activate(&mut self) {
        self.is_active = true;
        self.query.clear();
        self.results.clear();
        self.current_index = 0;
    }

    /// Deactivate and clear results.
    pub fn deactivate(&mut self) {
        self.is_active = false;
        self.query.clear();
        self.results.clear();
        self.current_index = 0;
    }

    /// Set the query string and re-run search against provided messages.
    pub fn set_query(&mut self, query: &str, messages: &[&str]) {
        self.query = query.to_string();
        self.search_in_messages(messages);
        self.current_index = 0;
    }

    /// Search all messages for the current query (case-insensitive).
    pub fn search_in_messages(&mut self, messages: &[&str]) {
        self.results.clear();
        if self.query.is_empty() {
            return;
        }
        let query_lower = self.query.to_lowercase();
        for (msg_idx, msg) in messages.iter().enumerate() {
            let msg_lower = msg.to_lowercase();
            let mut start = 0;
            while let Some(pos) = msg_lower[start..].find(&query_lower) {
                let offset = start + pos;
                self.results.push(SearchMatch {
                    message_index: msg_idx,
                    offset,
                    length: self.query.len(),
                });
                start = offset + 1;
            }
        }
    }

    /// Navigate to the next match. Wraps around.
    pub fn next_match(&mut self) -> Option<&SearchMatch> {
        if self.results.is_empty() {
            return None;
        }
        self.current_index = (self.current_index + 1) % self.results.len();
        self.results.get(self.current_index)
    }

    /// Navigate to the previous match. Wraps around.
    pub fn prev_match(&mut self) -> Option<&SearchMatch> {
        if self.results.is_empty() {
            return None;
        }
        if self.current_index == 0 {
            self.current_index = self.results.len() - 1;
        } else {
            self.current_index -= 1;
        }
        self.results.get(self.current_index)
    }

    /// Get the current match, if any.
    pub fn current_match(&self) -> Option<&SearchMatch> {
        self.results.get(self.current_index)
    }

    /// Total number of matches.
    pub fn total_matches(&self) -> usize {
        self.results.len()
    }

    /// Produce a display-friendly string with match positions highlighted
    /// using bracket markers, e.g. `"hello <<wor>>ld"`.
    pub fn highlight_text<'a>(&self, text: &'a str, message_index: usize) -> String {
        let matches: Vec<&SearchMatch> = self
            .results
            .iter()
            .filter(|m| m.message_index == message_index)
            .collect();

        if matches.is_empty() {
            return text.to_string();
        }

        let mut out = String::with_capacity(text.len() + matches.len() * 4);
        let mut last = 0;
        for m in &matches {
            if m.offset > last {
                out.push_str(&text[last..m.offset]);
            }
            let end = (m.offset + m.length).min(text.len());
            out.push_str("<<");
            out.push_str(&text[m.offset..end]);
            out.push_str(">>");
            last = end;
        }
        if last < text.len() {
            out.push_str(&text[last..]);
        }
        out
    }
}

impl Default for SearchState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_is_inactive() {
        let s = SearchState::new();
        assert!(!s.is_active);
        assert_eq!(s.total_matches(), 0);
    }

    #[test]
    fn test_activate_deactivate() {
        let mut s = SearchState::new();
        s.activate();
        assert!(s.is_active);
        s.deactivate();
        assert!(!s.is_active);
    }

    #[test]
    fn test_search_finds_matches() {
        let mut s = SearchState::new();
        s.activate();
        let messages = vec!["hello world", "world cup", "goodbye"];
        s.set_query("world", &messages);
        assert_eq!(s.total_matches(), 2);
    }

    #[test]
    fn test_search_case_insensitive() {
        let mut s = SearchState::new();
        s.activate();
        let messages = vec!["Hello World"];
        s.set_query("hello", &messages);
        assert_eq!(s.total_matches(), 1);
    }

    #[test]
    fn test_next_prev_wrap() {
        let mut s = SearchState::new();
        let messages = vec!["aaa", "bbb aaa"];
        s.set_query("aaa", &messages);
        assert_eq!(s.total_matches(), 2);

        let m1 = s.next_match().unwrap().clone();
        assert_eq!(m1.message_index, 1);
        let m2 = s.next_match().unwrap().clone();
        assert_eq!(m2.message_index, 0); // wrapped

        let m3 = s.prev_match().unwrap().clone();
        assert_eq!(m3.message_index, 1);
    }

    #[test]
    fn test_highlight_text() {
        let mut s = SearchState::new();
        let messages = vec!["find the needle here"];
        s.set_query("needle", &messages);
        let highlighted = s.highlight_text("find the needle here", 0);
        assert!(highlighted.contains("<<needle>>"));
    }

    #[test]
    fn test_empty_query_no_matches() {
        let mut s = SearchState::new();
        let messages = vec!["something"];
        s.set_query("", &messages);
        assert_eq!(s.total_matches(), 0);
    }

    #[test]
    fn test_current_match_none_when_empty() {
        let s = SearchState::new();
        assert!(s.current_match().is_none());
    }
}
