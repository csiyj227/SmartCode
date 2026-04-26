pub mod ids;
pub mod command;
pub mod hooks;
pub mod logs;
pub mod permissions;
pub mod plugin;

// ---- Common type aliases and utility types ----

use std::collections::HashMap;

/// Generic string-keyed metadata map used throughout the application.
pub type Metadata = HashMap<String, serde_json::Value>;

/// A result type using `String` as the error variant, common across the CLI.
pub type AppResult<T> = Result<T, String>;

/// Timestamp represented as Unix epoch seconds.
pub type Timestamp = u64;

/// Token count type.
pub type TokenCount = u64;

/// Cost in USD.
pub type CostUsd = f64;

/// A key-value pair for configuration entries.
#[derive(Debug, Clone, PartialEq)]
pub struct ConfigEntry {
    pub key: String,
    pub value: String,
}

impl ConfigEntry {
    pub fn new(key: &str, value: &str) -> Self {
        Self {
            key: key.to_string(),
            value: value.to_string(),
        }
    }
}

/// Represents a range of lines in a file (1-based, inclusive).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineRange {
    pub start: usize,
    pub end: usize,
}

impl LineRange {
    /// Create a new line range. Panics if start > end or start == 0.
    pub fn new(start: usize, end: usize) -> Self {
        assert!(start > 0, "line numbers are 1-based");
        assert!(start <= end, "start must be <= end");
        Self { start, end }
    }

    /// Number of lines in this range.
    pub fn len(&self) -> usize {
        self.end - self.start + 1
    }

    /// Whether the range is empty (always false for a valid range).
    pub fn is_empty(&self) -> bool {
        false
    }

    /// Check if a line number falls within this range.
    pub fn contains(&self, line: usize) -> bool {
        line >= self.start && line <= self.end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_entry_new() {
        let e = ConfigEntry::new("key", "value");
        assert_eq!(e.key, "key");
        assert_eq!(e.value, "value");
    }

    #[test]
    fn test_line_range_new() {
        let r = LineRange::new(5, 10);
        assert_eq!(r.start, 5);
        assert_eq!(r.end, 10);
    }

    #[test]
    fn test_line_range_len() {
        let r = LineRange::new(1, 1);
        assert_eq!(r.len(), 1);
        let r2 = LineRange::new(3, 7);
        assert_eq!(r2.len(), 5);
    }

    #[test]
    fn test_line_range_contains() {
        let r = LineRange::new(5, 10);
        assert!(!r.contains(4));
        assert!(r.contains(5));
        assert!(r.contains(7));
        assert!(r.contains(10));
        assert!(!r.contains(11));
    }

    #[test]
    #[should_panic(expected = "1-based")]
    fn test_line_range_zero_start_panics() {
        LineRange::new(0, 5);
    }

    #[test]
    #[should_panic(expected = "start must be <= end")]
    fn test_line_range_inverted_panics() {
        LineRange::new(10, 5);
    }

    #[test]
    fn test_app_result_ok() {
        let r: AppResult<i32> = Ok(42);
        assert_eq!(r.unwrap(), 42);
    }

    #[test]
    fn test_app_result_err() {
        let r: AppResult<i32> = Err("oops".to_string());
        assert_eq!(r.unwrap_err(), "oops");
    }
}
