use serde::Serialize;

/// A single audit log entry recording a permission decision.
#[derive(Debug, Clone, Serialize)]
pub struct AuditEntry {
    /// Unix timestamp of the event.
    pub timestamp: u64,
    /// Name of the tool that was evaluated.
    pub tool_name: String,
    /// The action that was attempted (e.g. "execute", "read", "write").
    pub action: String,
    /// The decision that was made (e.g. "allow", "deny", "ask").
    pub decision: String,
    /// Optional user who made the decision.
    pub user: Option<String>,
    /// Optional additional details.
    pub details: Option<String>,
}

/// An append-only audit log for permission decisions.
///
/// Keeps at most `max_entries` entries, dropping the oldest when full.
pub struct AuditLog {
    entries: Vec<AuditEntry>,
    max_entries: usize,
}

impl AuditLog {
    /// Create a new audit log with the given capacity.
    pub fn new(max_entries: usize) -> Self {
        Self {
            entries: Vec::new(),
            max_entries,
        }
    }

    /// Log a permission decision.
    pub fn log_decision(
        &mut self,
        tool_name: impl Into<String>,
        action: impl Into<String>,
        decision: impl Into<String>,
        user: Option<String>,
        details: Option<String>,
    ) {
        let entry = AuditEntry {
            timestamp: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
            tool_name: tool_name.into(),
            action: action.into(),
            decision: decision.into(),
            user,
            details,
        };

        if self.entries.len() >= self.max_entries {
            self.entries.remove(0);
        }
        self.entries.push(entry);
    }

    /// Return the most recent `n` entries (newest last).
    pub fn recent(&self, n: usize) -> &[AuditEntry] {
        let start = self.entries.len().saturating_sub(n);
        &self.entries[start..]
    }

    /// Filter entries by tool name.
    pub fn filter_by_tool<'a>(&'a self, tool_name: &'a str) -> Vec<&'a AuditEntry> {
        self.entries.iter().filter(|e| e.tool_name == tool_name).collect()
    }

    /// Filter entries by decision string.
    pub fn filter_by_decision<'a>(&'a self, decision: &'a str) -> Vec<&'a AuditEntry> {
        self.entries.iter().filter(|e| e.decision == decision).collect()
    }

    /// Export all entries as a JSON string.
    pub fn export_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(&self.entries)
            .map_err(|e| format!("Failed to serialize audit log: {}", e))
    }

    /// Remove all entries.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Return the total number of entries.
    pub fn count(&self) -> usize {
        self.entries.len()
    }
}

impl Default for AuditLog {
    fn default() -> Self {
        Self::new(10_000)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_log_with_entries(n: usize) -> AuditLog {
        let mut log = AuditLog::new(100);
        for i in 0..n {
            log.log_decision(
                format!("Tool{}", i % 3),
                "execute",
                if i % 2 == 0 { "allow" } else { "deny" },
                Some("user1".to_string()),
                None,
            );
        }
        log
    }

    #[test]
    fn test_log_decision_and_count() {
        let mut log = AuditLog::new(100);
        assert_eq!(log.count(), 0);
        log.log_decision("Bash", "execute", "allow", None, None);
        assert_eq!(log.count(), 1);
    }

    #[test]
    fn test_max_entries_eviction() {
        let mut log = AuditLog::new(3);
        for i in 0..5 {
            log.log_decision(format!("T{}", i), "exec", "allow", None, None);
        }
        assert_eq!(log.count(), 3);
        // Oldest entries (T0, T1) should have been evicted.
        assert_eq!(log.entries[0].tool_name, "T2");
    }

    #[test]
    fn test_recent() {
        let log = make_log_with_entries(10);
        let recent = log.recent(3);
        assert_eq!(recent.len(), 3);
    }

    #[test]
    fn test_recent_more_than_available() {
        let log = make_log_with_entries(2);
        let recent = log.recent(10);
        assert_eq!(recent.len(), 2);
    }

    #[test]
    fn test_filter_by_tool() {
        let log = make_log_with_entries(9);
        let tool0 = log.filter_by_tool("Tool0");
        assert_eq!(tool0.len(), 3); // indices 0,3,6
    }

    #[test]
    fn test_filter_by_decision() {
        let log = make_log_with_entries(6);
        let allowed = log.filter_by_decision("allow");
        assert_eq!(allowed.len(), 3); // even indices
        let denied = log.filter_by_decision("deny");
        assert_eq!(denied.len(), 3); // odd indices
    }

    #[test]
    fn test_export_json() {
        let mut log = AuditLog::new(100);
        log.log_decision("Bash", "execute", "allow", None, Some("ran ls".to_string()));
        let json = log.export_json().unwrap();
        assert!(json.contains("Bash"));
        assert!(json.contains("allow"));
        assert!(json.contains("ran ls"));
    }

    #[test]
    fn test_clear() {
        let mut log = make_log_with_entries(5);
        assert_eq!(log.count(), 5);
        log.clear();
        assert_eq!(log.count(), 0);
    }
}
