//! Session state management
//!
//! Provides session persistence, listing, and cleanup for the CLI.

use std::path::{Path, PathBuf};
use std::fs;
use serde::{Serialize, Deserialize};

/// Represents the state of a CLI session.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SessionState {
    pub session_id: String,
    pub model: String,
    pub cwd: String,
    pub started_at: u64,
    pub messages_count: usize,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cost_usd: f64,
    pub git_branch: Option<String>,
    pub tags: Vec<String>,
}

impl SessionState {
    /// Create a new session with defaults.
    pub fn new(session_id: String, model: String, cwd: String) -> Self {
        let started_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        Self {
            session_id,
            model,
            cwd,
            started_at,
            messages_count: 0,
            input_tokens: 0,
            output_tokens: 0,
            cost_usd: 0.0,
            git_branch: None,
            tags: Vec::new(),
        }
    }

    /// Total tokens used in this session.
    pub fn total_tokens(&self) -> u64 {
        self.input_tokens + self.output_tokens
    }
}

/// Save a session state to a JSON file in the given directory.
pub fn save_session(state: &SessionState, dir: &Path) -> anyhow::Result<()> {
    fs::create_dir_all(dir)?;
    let path = dir.join(format!("{}.json", state.session_id));
    let json = serde_json::to_string_pretty(state)?;
    fs::write(path, json)?;
    Ok(())
}

/// Load a session state by ID from the given directory.
pub fn load_session(dir: &Path, session_id: &str) -> anyhow::Result<SessionState> {
    let path = dir.join(format!("{}.json", session_id));
    let data = fs::read_to_string(&path)
        .map_err(|e| anyhow::anyhow!("Failed to read session {}: {}", session_id, e))?;
    let state: SessionState = serde_json::from_str(&data)?;
    Ok(state)
}

/// List all sessions stored in the given directory.
pub fn list_sessions(dir: &Path) -> anyhow::Result<Vec<SessionState>> {
    let mut sessions = Vec::new();
    if !dir.exists() {
        return Ok(sessions);
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("json") {
            match fs::read_to_string(&path) {
                Ok(data) => {
                    if let Ok(state) = serde_json::from_str::<SessionState>(&data) {
                        sessions.push(state);
                    }
                }
                Err(_) => continue,
            }
        }
    }
    sessions.sort_by(|a, b| b.started_at.cmp(&a.started_at));
    Ok(sessions)
}

/// Return the default session storage directory.
pub fn session_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("smart-code")
        .join("sessions")
}

/// Generate a UUID-like session ID.
pub fn generate_session_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Remove session files older than `max_age_days`.
/// Returns the number of sessions removed.
pub fn cleanup_old_sessions(dir: &Path, max_age_days: u32) -> anyhow::Result<usize> {
    if !dir.exists() {
        return Ok(0);
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let max_age_secs = max_age_days as u64 * 24 * 60 * 60;
    let mut removed = 0usize;

    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let data = match fs::read_to_string(&path) {
            Ok(d) => d,
            Err(_) => continue,
        };
        let state: SessionState = match serde_json::from_str(&data) {
            Ok(s) => s,
            Err(_) => continue,
        };
        if now.saturating_sub(state.started_at) > max_age_secs {
            if fs::remove_file(&path).is_ok() {
                removed += 1;
            }
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn make_session(id: &str, started_at: u64) -> SessionState {
        SessionState {
            session_id: id.to_string(),
            model: "test-model".to_string(),
            cwd: "/tmp".to_string(),
            started_at,
            messages_count: 5,
            input_tokens: 100,
            output_tokens: 200,
            cost_usd: 0.01,
            git_branch: Some("main".to_string()),
            tags: vec!["test".to_string()],
        }
    }

    #[test]
    fn test_save_and_load_session() {
        let dir = TempDir::new().unwrap();
        let state = make_session("abc-123", 1000);
        save_session(&state, dir.path()).unwrap();
        let loaded = load_session(dir.path(), "abc-123").unwrap();
        assert_eq!(loaded, state);
    }

    #[test]
    fn test_load_nonexistent_session() {
        let dir = TempDir::new().unwrap();
        assert!(load_session(dir.path(), "no-such-id").is_err());
    }

    #[test]
    fn test_list_sessions_empty() {
        let dir = TempDir::new().unwrap();
        let sessions = list_sessions(dir.path()).unwrap();
        assert!(sessions.is_empty());
    }

    #[test]
    fn test_list_sessions() {
        let dir = TempDir::new().unwrap();
        let s1 = make_session("s1", 1000);
        let s2 = make_session("s2", 2000);
        save_session(&s1, dir.path()).unwrap();
        save_session(&s2, dir.path()).unwrap();
        let sessions = list_sessions(dir.path()).unwrap();
        assert_eq!(sessions.len(), 2);
        // Most recent first
        assert_eq!(sessions[0].session_id, "s2");
    }

    #[test]
    fn test_list_sessions_nonexistent_dir() {
        let sessions = list_sessions(Path::new("/tmp/nonexistent-dir-xyz")).unwrap();
        assert!(sessions.is_empty());
    }

    #[test]
    fn test_generate_session_id() {
        let id1 = generate_session_id();
        let id2 = generate_session_id();
        assert_ne!(id1, id2);
        assert!(id1.len() >= 32);
    }

    #[test]
    fn test_session_dir() {
        let dir = session_dir();
        assert!(dir.to_string_lossy().contains("smart-code"));
    }

    #[test]
    fn test_cleanup_old_sessions() {
        let dir = TempDir::new().unwrap();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        // Old session: 100 days ago
        let old = make_session("old", now - 100 * 86400);
        // Recent session: 1 day ago
        let recent = make_session("recent", now - 86400);
        save_session(&old, dir.path()).unwrap();
        save_session(&recent, dir.path()).unwrap();

        let removed = cleanup_old_sessions(dir.path(), 30).unwrap();
        assert_eq!(removed, 1);

        let remaining = list_sessions(dir.path()).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].session_id, "recent");
    }

    #[test]
    fn test_total_tokens() {
        let s = make_session("t", 1000);
        assert_eq!(s.total_tokens(), 300);
    }

    #[test]
    fn test_session_new() {
        let s = SessionState::new("id1".into(), "gpt-4".into(), "/home".into());
        assert_eq!(s.session_id, "id1");
        assert_eq!(s.messages_count, 0);
        assert!(s.started_at > 0);
    }
}
