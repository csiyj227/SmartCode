//! Input history for the TUI prompt.
//!
//! Maintains a ring of previous inputs with cursor navigation,
//! prefix search, and optional on-disk persistence.

use std::path::PathBuf;

/// Stores previous user inputs with navigable cursor.
#[derive(Debug, Clone)]
pub struct InputHistory {
    entries: Vec<String>,
    cursor: Option<usize>,
    max_size: usize,
    file_path: Option<PathBuf>,
}

impl InputHistory {
    /// Create a new empty history with the given capacity.
    pub fn new(max_size: usize) -> Self {
        Self {
            entries: Vec::new(),
            cursor: None,
            max_size,
            file_path: None,
        }
    }

    /// Push a new entry. Duplicates of the most recent entry are ignored.
    /// Resets the cursor.
    pub fn push(&mut self, entry: String) {
        if entry.is_empty() {
            return;
        }
        // Avoid consecutive duplicates
        if self.entries.last().map_or(false, |e| e == &entry) {
            self.cursor = None;
            return;
        }
        self.entries.push(entry);
        if self.entries.len() > self.max_size {
            self.entries.remove(0);
        }
        self.cursor = None;
    }

    /// Move cursor to the previous (older) entry. Returns the entry text.
    pub fn prev(&mut self) -> Option<&str> {
        if self.entries.is_empty() {
            return None;
        }
        let idx = match self.cursor {
            Some(c) if c > 0 => c - 1,
            Some(0) => return self.entries.first().map(|s| s.as_str()),
            None => self.entries.len() - 1,
            _ => return None,
        };
        self.cursor = Some(idx);
        self.entries.get(idx).map(|s| s.as_str())
    }

    /// Move cursor to the next (newer) entry. Returns `None` when past the end.
    pub fn next(&mut self) -> Option<&str> {
        let c = match self.cursor {
            Some(c) => c,
            None => return None,
        };
        let next_idx = c + 1;
        if next_idx >= self.entries.len() {
            self.cursor = None;
            return None;
        }
        self.cursor = Some(next_idx);
        self.entries.get(next_idx).map(|s| s.as_str())
    }

    /// Return the entry currently pointed at by the cursor.
    pub fn current(&self) -> Option<&str> {
        self.cursor
            .and_then(|c| self.entries.get(c))
            .map(|s| s.as_str())
    }

    /// Search entries by prefix (newest first).
    pub fn search(&self, prefix: &str) -> Vec<&str> {
        self.entries
            .iter()
            .rev()
            .filter(|e| e.starts_with(prefix))
            .map(|s| s.as_str())
            .collect()
    }

    /// Load history from the configured file path.
    pub fn load(&mut self) -> std::io::Result<()> {
        let path = match &self.file_path {
            Some(p) => p.clone(),
            None => return Ok(()),
        };
        if !path.exists() {
            return Ok(());
        }
        let content = std::fs::read_to_string(&path)?;
        self.entries = content
            .lines()
            .filter(|l| !l.is_empty())
            .map(String::from)
            .collect();
        if self.entries.len() > self.max_size {
            let excess = self.entries.len() - self.max_size;
            self.entries.drain(0..excess);
        }
        self.cursor = None;
        Ok(())
    }

    /// Save history to the configured file path.
    pub fn save(&self) -> std::io::Result<()> {
        let path = match &self.file_path {
            Some(p) => p,
            None => return Ok(()),
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let content = self.entries.join("\n");
        std::fs::write(path, content)
    }

    /// Clear all entries and reset cursor.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.cursor = None;
    }

    /// Number of entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the history is empty.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Set the file path for persistence.
    pub fn set_file_path(&mut self, path: PathBuf) {
        self.file_path = Some(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_push_and_len() {
        let mut h = InputHistory::new(100);
        h.push("hello".into());
        h.push("world".into());
        assert_eq!(h.len(), 2);
    }

    #[test]
    fn test_push_ignores_empty() {
        let mut h = InputHistory::new(100);
        h.push("".into());
        assert_eq!(h.len(), 0);
    }

    #[test]
    fn test_push_deduplicates_consecutive() {
        let mut h = InputHistory::new(100);
        h.push("same".into());
        h.push("same".into());
        assert_eq!(h.len(), 1);
    }

    #[test]
    fn test_prev_next_navigation() {
        let mut h = InputHistory::new(100);
        h.push("a".into());
        h.push("b".into());
        h.push("c".into());

        assert_eq!(h.prev(), Some("c"));
        assert_eq!(h.prev(), Some("b"));
        assert_eq!(h.prev(), Some("a"));
        // At start, stays at first
        assert_eq!(h.prev(), Some("a"));

        assert_eq!(h.next(), Some("b"));
        assert_eq!(h.next(), Some("c"));
        // Past end returns None and resets
        assert_eq!(h.next(), None);
    }

    #[test]
    fn test_current() {
        let mut h = InputHistory::new(100);
        h.push("x".into());
        assert_eq!(h.current(), None);
        h.prev();
        assert_eq!(h.current(), Some("x"));
    }

    #[test]
    fn test_search() {
        let mut h = InputHistory::new(100);
        h.push("git status".into());
        h.push("cargo build".into());
        h.push("git log".into());

        let results = h.search("git");
        assert_eq!(results.len(), 2);
        assert_eq!(results[0], "git log"); // newest first
    }

    #[test]
    fn test_max_size_eviction() {
        let mut h = InputHistory::new(3);
        h.push("a".into());
        h.push("b".into());
        h.push("c".into());
        h.push("d".into());
        assert_eq!(h.len(), 3);
        // "a" should have been evicted
        assert!(h.search("a").is_empty());
    }

    #[test]
    fn test_clear() {
        let mut h = InputHistory::new(100);
        h.push("x".into());
        h.clear();
        assert!(h.is_empty());
        assert_eq!(h.current(), None);
    }

    #[test]
    fn test_save_and_load() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("history.txt");

        let mut h1 = InputHistory::new(100);
        h1.set_file_path(path.clone());
        h1.push("first".into());
        h1.push("second".into());
        h1.save().unwrap();

        let mut h2 = InputHistory::new(100);
        h2.set_file_path(path);
        h2.load().unwrap();
        assert_eq!(h2.len(), 2);
    }

    #[test]
    fn test_load_nonexistent_is_ok() {
        let mut h = InputHistory::new(100);
        h.set_file_path(PathBuf::from("/tmp/nonexistent_hist_file_xyz"));
        assert!(h.load().is_ok());
        assert!(h.is_empty());
    }
}
