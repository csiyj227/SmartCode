//! Session history management — track, search, and persist session records.
//!
//! `SessionHistory` maintains a list of `SessionRecord` entries on disk,
//! supporting listing, searching, cleanup, and aggregate statistics.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Metadata for a single past session.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SessionRecord {
    pub id: String,
    pub title: Option<String>,
    pub model: String,
    pub started_at: u64,
    pub ended_at: Option<u64>,
    pub message_count: usize,
    pub cost_usd: f64,
    pub cwd: String,
    pub git_branch: Option<String>,
    pub tags: Vec<String>,
    pub summary: Option<String>,
}

/// Manages a collection of session records.
#[derive(Debug)]
pub struct SessionHistory {
    sessions: Vec<SessionRecord>,
    storage_dir: PathBuf,
    max_sessions: usize,
}

impl SessionHistory {
    /// Create a new history backed by the given directory.
    pub fn new(storage_dir: PathBuf, max_sessions: usize) -> Self {
        Self {
            sessions: Vec::new(),
            storage_dir,
            max_sessions,
        }
    }

    /// Add a session record. Enforces max_sessions by removing the oldest.
    pub fn add_session(&mut self, record: SessionRecord) {
        self.sessions.push(record);
        if self.sessions.len() > self.max_sessions {
            self.sessions.remove(0);
        }
    }

    /// Get a session by ID.
    pub fn get_session(&self, id: &str) -> Option<&SessionRecord> {
        self.sessions.iter().find(|s| s.id == id)
    }

    /// List the N most recent sessions (by started_at descending).
    pub fn list_recent(&self, n: usize) -> Vec<&SessionRecord> {
        let mut sorted: Vec<&SessionRecord> = self.sessions.iter().collect();
        sorted.sort_by(|a, b| b.started_at.cmp(&a.started_at));
        sorted.truncate(n);
        sorted
    }

    /// Search sessions by keyword (matches id, title, summary, tags, cwd).
    pub fn search(&self, keyword: &str) -> Vec<&SessionRecord> {
        let kw = keyword.to_lowercase();
        self.sessions
            .iter()
            .filter(|s| {
                s.id.to_lowercase().contains(&kw)
                    || s.title
                        .as_deref()
                        .unwrap_or("")
                        .to_lowercase()
                        .contains(&kw)
                    || s.summary
                        .as_deref()
                        .unwrap_or("")
                        .to_lowercase()
                        .contains(&kw)
                    || s.cwd.to_lowercase().contains(&kw)
                    || s.tags.iter().any(|t| t.to_lowercase().contains(&kw))
            })
            .collect()
    }

    /// Delete a session by ID. Returns true if found and removed.
    pub fn delete_session(&mut self, id: &str) -> bool {
        let before = self.sessions.len();
        self.sessions.retain(|s| s.id != id);
        self.sessions.len() < before
    }

    /// Update fields of an existing session. Returns true if found.
    pub fn update_session(&mut self, id: &str, f: impl FnOnce(&mut SessionRecord)) -> bool {
        if let Some(rec) = self.sessions.iter_mut().find(|s| s.id == id) {
            f(rec);
            true
        } else {
            false
        }
    }

    /// Persist history to disk as JSON.
    pub fn save(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.storage_dir)?;
        let path = self.storage_dir.join("session_history.json");
        let json = serde_json::to_string_pretty(&self.sessions)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        std::fs::write(path, json)
    }

    /// Load history from disk.
    pub fn load(&mut self) -> std::io::Result<()> {
        let path = self.storage_dir.join("session_history.json");
        if !path.exists() {
            return Ok(());
        }
        let content = std::fs::read_to_string(&path)?;
        self.sessions = serde_json::from_str(&content)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        Ok(())
    }

    /// Remove sessions older than `max_age_secs` from the current time.
    pub fn cleanup_old(&mut self, now_secs: u64, max_age_secs: u64) {
        let cutoff = now_secs.saturating_sub(max_age_secs);
        self.sessions.retain(|s| s.started_at >= cutoff);
    }

    /// Total cost across all tracked sessions.
    pub fn total_cost(&self) -> f64 {
        self.sessions.iter().map(|s| s.cost_usd).sum()
    }

    /// Total number of tracked sessions.
    pub fn total_sessions(&self) -> usize {
        self.sessions.len()
    }
}

fn _make_record(id: &str, started_at: u64) -> SessionRecord {
    SessionRecord {
        id: id.to_string(),
        title: None,
        model: "smartcode-3".to_string(),
        started_at,
        ended_at: None,
        message_count: 0,
        cost_usd: 0.0,
        cwd: "/tmp".to_string(),
        git_branch: None,
        tags: Vec::new(),
        summary: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_record(id: &str, started_at: u64) -> SessionRecord {
        _make_record(id, started_at)
    }

    #[test]
    fn test_add_and_get() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut h = SessionHistory::new(dir.path().to_path_buf(), 100);
        h.add_session(make_record("s1", 1000));
        assert!(h.get_session("s1").is_some());
        assert!(h.get_session("s2").is_none());
    }

    #[test]
    fn test_max_sessions_eviction() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut h = SessionHistory::new(dir.path().to_path_buf(), 2);
        h.add_session(make_record("s1", 1));
        h.add_session(make_record("s2", 2));
        h.add_session(make_record("s3", 3));
        assert_eq!(h.total_sessions(), 2);
        assert!(h.get_session("s1").is_none()); // evicted
    }

    #[test]
    fn test_list_recent() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut h = SessionHistory::new(dir.path().to_path_buf(), 100);
        h.add_session(make_record("old", 100));
        h.add_session(make_record("new", 200));
        let recent = h.list_recent(1);
        assert_eq!(recent.len(), 1);
        assert_eq!(recent[0].id, "new");
    }

    #[test]
    fn test_search() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut h = SessionHistory::new(dir.path().to_path_buf(), 100);
        let mut r = make_record("abc", 1);
        r.title = Some("Fix login bug".into());
        h.add_session(r);
        h.add_session(make_record("def", 2));

        let results = h.search("login");
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].id, "abc");
    }

    #[test]
    fn test_delete_session() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut h = SessionHistory::new(dir.path().to_path_buf(), 100);
        h.add_session(make_record("s1", 1));
        assert!(h.delete_session("s1"));
        assert_eq!(h.total_sessions(), 0);
        assert!(!h.delete_session("s1"));
    }

    #[test]
    fn test_update_session() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut h = SessionHistory::new(dir.path().to_path_buf(), 100);
        h.add_session(make_record("s1", 1));
        assert!(h.update_session("s1", |r| r.cost_usd = 0.05));
        assert_eq!(h.get_session("s1").unwrap().cost_usd, 0.05);
    }

    #[test]
    fn test_save_and_load() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut h = SessionHistory::new(dir.path().to_path_buf(), 100);
        h.add_session(make_record("s1", 1));
        h.save().unwrap();

        let mut h2 = SessionHistory::new(dir.path().to_path_buf(), 100);
        h2.load().unwrap();
        assert_eq!(h2.total_sessions(), 1);
        assert_eq!(h2.get_session("s1").unwrap().id, "s1");
    }

    #[test]
    fn test_cleanup_old() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut h = SessionHistory::new(dir.path().to_path_buf(), 100);
        h.add_session(make_record("old", 100));
        h.add_session(make_record("new", 900));
        h.cleanup_old(1000, 500); // keep sessions from t=500+
        assert_eq!(h.total_sessions(), 1);
        assert_eq!(h.get_session("new").unwrap().id, "new");
    }

    #[test]
    fn test_total_cost() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut h = SessionHistory::new(dir.path().to_path_buf(), 100);
        let mut r1 = make_record("s1", 1);
        r1.cost_usd = 0.10;
        let mut r2 = make_record("s2", 2);
        r2.cost_usd = 0.25;
        h.add_session(r1);
        h.add_session(r2);
        assert!((h.total_cost() - 0.35).abs() < 1e-10);
    }

    #[test]
    fn test_load_nonexistent_is_ok() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut h = SessionHistory::new(dir.path().join("nope").to_path_buf(), 100);
        assert!(h.load().is_ok());
        assert_eq!(h.total_sessions(), 0);
    }
}
