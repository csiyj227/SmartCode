//! Session persistence to disk — save, load, list, and delete full session files.
//!
//! `SessionFile` wraps a complete session snapshot (metadata + messages) that
//! can be serialized to JSON and stored in the session directory. An auto-save
//! timer allows periodic background persistence.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// A complete session snapshot stored as a single JSON file.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SessionFile {
    /// Unique session identifier.
    pub id: String,
    /// Human-readable title (may be auto-generated).
    pub title: Option<String>,
    /// The model used for this session.
    pub model: String,
    /// Unix timestamp (seconds) when the session started.
    pub created_at: u64,
    /// Unix timestamp (seconds) of the last modification.
    pub updated_at: u64,
    /// Serialized messages (opaque JSON values to avoid tight coupling).
    pub messages: Vec<serde_json::Value>,
    /// Arbitrary key-value metadata attached to the session.
    #[serde(default)]
    pub metadata: HashMap<String, String>,
}

impl SessionFile {
    /// Create a new, empty session file.
    pub fn new(id: String, model: String) -> Self {
        let now = chrono::Utc::now().timestamp() as u64;
        Self {
            id,
            title: None,
            model,
            created_at: now,
            updated_at: now,
            messages: Vec::new(),
            metadata: HashMap::new(),
        }
    }

    /// Return the number of stored messages.
    pub fn message_count(&self) -> usize {
        self.messages.len()
    }

    /// Touch the `updated_at` timestamp to the current time.
    pub fn touch(&mut self) {
        self.updated_at = chrono::Utc::now().timestamp() as u64;
    }
}

/// Resolve the default session directory (`~/.config/smart-code/sessions/`).
pub fn default_session_dir() -> anyhow::Result<PathBuf> {
    let dir = dirs::config_dir()
        .ok_or_else(|| anyhow::anyhow!("Cannot determine config directory"))?
        .join("smart-code")
        .join("sessions");
    Ok(dir)
}

/// Ensure the session directory exists, creating it if necessary.
pub fn ensure_session_dir(dir: &Path) -> anyhow::Result<()> {
    if !dir.exists() {
        std::fs::create_dir_all(dir)?;
    }
    Ok(())
}

/// Build the file path for a given session id inside `dir`.
fn session_path(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{}.json", id))
}

/// Save a `SessionFile` to disk as pretty-printed JSON.
pub fn save_session(dir: &Path, session: &SessionFile) -> anyhow::Result<()> {
    ensure_session_dir(dir)?;
    let path = session_path(dir, &session.id);
    let json = serde_json::to_string_pretty(session)?;
    std::fs::write(&path, json)?;
    Ok(())
}

/// Load a `SessionFile` from disk by id.
pub fn load_session(dir: &Path, id: &str) -> anyhow::Result<SessionFile> {
    let path = session_path(dir, id);
    if !path.exists() {
        anyhow::bail!("Session file not found: {}", path.display());
    }
    let content = std::fs::read_to_string(&path)?;
    let session: SessionFile = serde_json::from_str(&content)?;
    Ok(session)
}

/// List all session ids available in the given directory (sorted newest first by filename).
pub fn list_sessions(dir: &Path) -> anyhow::Result<Vec<String>> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut ids = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().map_or(false, |e| e == "json") {
            if let Some(stem) = path.file_stem() {
                ids.push(stem.to_string_lossy().to_string());
            }
        }
    }
    ids.sort();
    ids.reverse();
    Ok(ids)
}

/// Delete a session file from disk. Returns `true` if the file existed.
pub fn delete_session(dir: &Path, id: &str) -> anyhow::Result<bool> {
    let path = session_path(dir, id);
    if path.exists() {
        std::fs::remove_file(&path)?;
        Ok(true)
    } else {
        Ok(false)
    }
}

/// Lightweight auto-save scheduler.
///
/// Tracks elapsed time since the last save and triggers persistence when the
/// configured interval has passed.
pub struct AutoSave {
    /// How often (in seconds) the session should be auto-saved.
    interval_secs: u64,
    /// Unix timestamp of the last save.
    last_save: u64,
    /// Whether auto-save is enabled.
    enabled: bool,
}

impl AutoSave {
    /// Create a new auto-save tracker with the given interval.
    pub fn new(interval_secs: u64) -> Self {
        Self {
            interval_secs,
            last_save: chrono::Utc::now().timestamp() as u64,
            enabled: true,
        }
    }

    /// Disable auto-save.
    pub fn disable(&mut self) {
        self.enabled = false;
    }

    /// Enable auto-save.
    pub fn enable(&mut self) {
        self.enabled = true;
    }

    /// Check whether it is time to save. Returns `true` and resets the timer
    /// if the interval has elapsed (and auto-save is enabled).
    pub fn should_save(&mut self) -> bool {
        if !self.enabled {
            return false;
        }
        let now = chrono::Utc::now().timestamp() as u64;
        if now.saturating_sub(self.last_save) >= self.interval_secs {
            self.last_save = now;
            true
        } else {
            false
        }
    }

    /// Record that a manual save just occurred.
    pub fn mark_saved(&mut self) {
        self.last_save = chrono::Utc::now().timestamp() as u64;
    }

    /// Return the configured interval in seconds.
    pub fn interval(&self) -> u64 {
        self.interval_secs
    }

    /// Return whether auto-save is currently enabled.
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn make_session(id: &str) -> SessionFile {
        SessionFile::new(id.to_string(), "test-model".to_string())
    }

    #[test]
    fn test_session_file_new() {
        let s = SessionFile::new("s1".into(), "gpt-4".into());
        assert_eq!(s.id, "s1");
        assert_eq!(s.model, "gpt-4");
        assert!(s.title.is_none());
        assert!(s.messages.is_empty());
        assert!(s.metadata.is_empty());
        assert!(s.created_at > 0);
        assert_eq!(s.created_at, s.updated_at);
    }

    #[test]
    fn test_session_file_message_count() {
        let mut s = make_session("mc");
        assert_eq!(s.message_count(), 0);
        s.messages.push(serde_json::json!({"role": "user", "content": "hi"}));
        s.messages.push(serde_json::json!({"role": "assistant", "content": "hello"}));
        assert_eq!(s.message_count(), 2);
    }

    #[test]
    fn test_save_and_load_roundtrip() {
        let dir = TempDir::new().unwrap();
        let mut s = make_session("roundtrip");
        s.title = Some("Test Session".into());
        s.messages.push(serde_json::json!({"text": "hello"}));
        s.metadata.insert("key".into(), "value".into());

        save_session(dir.path(), &s).unwrap();
        let loaded = load_session(dir.path(), "roundtrip").unwrap();

        assert_eq!(loaded.id, "roundtrip");
        assert_eq!(loaded.title, Some("Test Session".into()));
        assert_eq!(loaded.messages.len(), 1);
        assert_eq!(loaded.metadata.get("key").unwrap(), "value");
        assert_eq!(loaded.model, "test-model");
    }

    #[test]
    fn test_list_sessions_returns_json_files() {
        let dir = TempDir::new().unwrap();
        save_session(dir.path(), &make_session("aaa")).unwrap();
        save_session(dir.path(), &make_session("bbb")).unwrap();
        std::fs::write(dir.path().join("notes.txt"), "ignore me").unwrap();

        let ids = list_sessions(dir.path()).unwrap();
        assert_eq!(ids.len(), 2);
        assert!(ids.contains(&"aaa".to_string()));
        assert!(ids.contains(&"bbb".to_string()));
    }

    #[test]
    fn test_list_sessions_empty_dir() {
        let dir = TempDir::new().unwrap();
        let ids = list_sessions(dir.path()).unwrap();
        assert!(ids.is_empty());
    }

    #[test]
    fn test_list_sessions_nonexistent_dir() {
        let ids = list_sessions(Path::new("/nonexistent/path")).unwrap();
        assert!(ids.is_empty());
    }

    #[test]
    fn test_delete_session_existing() {
        let dir = TempDir::new().unwrap();
        save_session(dir.path(), &make_session("del")).unwrap();
        assert!(delete_session(dir.path(), "del").unwrap());
        assert!(load_session(dir.path(), "del").is_err());
    }

    #[test]
    fn test_delete_session_nonexistent() {
        let dir = TempDir::new().unwrap();
        assert!(!delete_session(dir.path(), "nope").unwrap());
    }

    #[test]
    fn test_load_nonexistent_returns_error() {
        let dir = TempDir::new().unwrap();
        assert!(load_session(dir.path(), "missing").is_err());
    }

    #[test]
    fn test_session_file_touch() {
        let mut s = make_session("touch");
        let before = s.updated_at;
        s.updated_at = before.saturating_sub(2);
        s.touch();
        assert!(s.updated_at >= before.saturating_sub(1));
    }

    #[test]
    fn test_session_file_serde() {
        let mut s = make_session("serde");
        s.messages.push(serde_json::json!({"role": "user"}));
        let json = serde_json::to_string(&s).unwrap();
        let de: SessionFile = serde_json::from_str(&json).unwrap();
        assert_eq!(s, de);
    }

    #[test]
    fn test_ensure_session_dir_creates_dir() {
        let dir = TempDir::new().unwrap();
        let nested = dir.path().join("a").join("b").join("c");
        assert!(!nested.exists());
        ensure_session_dir(&nested).unwrap();
        assert!(nested.exists());
    }

    #[test]
    fn test_auto_save_new() {
        let auto = AutoSave::new(60);
        assert!(auto.is_enabled());
        assert_eq!(auto.interval(), 60);
    }

    #[test]
    fn test_auto_save_disable_enable() {
        let mut auto = AutoSave::new(10);
        auto.disable();
        assert!(!auto.is_enabled());
        assert!(!auto.should_save());
        auto.enable();
        assert!(auto.is_enabled());
    }

    #[test]
    fn test_auto_save_should_save_respects_interval() {
        let mut auto = AutoSave::new(3600);
        assert!(!auto.should_save());
    }

    #[test]
    fn test_auto_save_fires_when_interval_elapsed() {
        let mut auto = AutoSave::new(0);
        assert!(auto.should_save());
    }

    #[test]
    fn test_auto_save_mark_saved_resets_timer() {
        let mut auto = AutoSave::new(0);
        auto.mark_saved();
        assert!(auto.should_save());
    }

    #[test]
    fn test_default_session_dir_is_under_config() {
        if let Ok(dir) = default_session_dir() {
            let dir_str = dir.to_string_lossy();
            assert!(dir_str.contains("smart-code"));
            assert!(dir_str.contains("sessions"));
        }
    }

    #[test]
    fn test_session_path_format() {
        let p = session_path(Path::new("/tmp/sessions"), "my-session");
        assert_eq!(p, PathBuf::from("/tmp/sessions/my-session.json"));
    }

    #[test]
    fn test_save_creates_directory() {
        let dir = TempDir::new().unwrap();
        let nested = dir.path().join("deep").join("nested");
        save_session(&nested, &make_session("deep")).unwrap();
        assert!(nested.join("deep.json").exists());
    }

    #[test]
    fn test_overwrite_existing_session() {
        let dir = TempDir::new().unwrap();
        let mut s = make_session("overwrite");
        s.title = Some("v1".into());
        save_session(dir.path(), &s).unwrap();

        s.title = Some("v2".into());
        save_session(dir.path(), &s).unwrap();

        let loaded = load_session(dir.path(), "overwrite").unwrap();
        assert_eq!(loaded.title, Some("v2".into()));
    }

    #[test]
    fn test_list_sessions_sorted_reverse() {
        let dir = TempDir::new().unwrap();
        save_session(dir.path(), &make_session("alpha")).unwrap();
        save_session(dir.path(), &make_session("beta")).unwrap();
        save_session(dir.path(), &make_session("gamma")).unwrap();

        let ids = list_sessions(dir.path()).unwrap();
        assert_eq!(ids, vec!["gamma", "beta", "alpha"]);
    }
}
