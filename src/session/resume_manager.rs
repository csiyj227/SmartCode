//! Resume manager — discover and prepare sessions for resumption.
//!
//! `ResumeManager` scans the sessions directory for JSONL files and
//! provides a list of resumable sessions with preview information.

use std::path::PathBuf;

/// Summary information about a session that can be resumed.
#[derive(Debug, Clone)]
pub struct ResumableSession {
    pub id: String,
    pub model: String,
    pub message_count: usize,
    pub last_active: u64,
    pub cwd: String,
    pub preview: String,
}

/// Manages discovery and preparation of resumable sessions.
#[derive(Debug)]
pub struct ResumeManager {
    sessions_dir: PathBuf,
}

impl ResumeManager {
    /// Create a new manager pointing at the given sessions directory.
    pub fn new(sessions_dir: PathBuf) -> Self {
        Self { sessions_dir }
    }

    /// List sessions that can be resumed, sorted by last_active descending.
    pub fn list_resumable(&self) -> std::io::Result<Vec<ResumableSession>> {
        if !self.sessions_dir.exists() {
            return Ok(Vec::new());
        }
        let mut results = Vec::new();
        for entry in std::fs::read_dir(&self.sessions_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().map_or(true, |e| e != "jsonl") {
                continue;
            }
            if let Some(session) = self.scan_session_file(&path) {
                results.push(session);
            }
        }
        results.sort_by(|a, b| b.last_active.cmp(&a.last_active));
        Ok(results)
    }

    /// Check whether a specific session ID can be resumed.
    pub fn can_resume(&self, session_id: &str) -> bool {
        let path = self.sessions_dir.join(format!("{}.jsonl", session_id));
        path.exists() && std::fs::metadata(&path).map_or(false, |m| m.len() > 0)
    }

    /// Load all raw JSONL lines for a session (to be deserialized by caller).
    pub fn prepare_resume(&self, session_id: &str) -> std::io::Result<Vec<String>> {
        let path = self.sessions_dir.join(format!("{}.jsonl", session_id));
        let content = std::fs::read_to_string(&path)?;
        Ok(content
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(String::from)
            .collect())
    }

    /// Write a marker file indicating the session was resumed.
    pub fn mark_resumed(&self, session_id: &str) -> std::io::Result<()> {
        let marker = self
            .sessions_dir
            .join(format!("{}.resumed", session_id));
        std::fs::write(marker, "")
    }

    /// Format resumable sessions into a human-readable list.
    pub fn format_session_list(&self, sessions: &[ResumableSession]) -> String {
        if sessions.is_empty() {
            return "No resumable sessions found.".to_string();
        }
        let mut out = String::new();
        for (i, s) in sessions.iter().enumerate() {
            out.push_str(&format!(
                "{}. [{}] {} ({} msgs) - {}\n",
                i + 1,
                s.id,
                s.model,
                s.message_count,
                s.preview,
            ));
        }
        out
    }

    /// Return the most recently active resumable session, if any.
    pub fn most_recent(&self) -> std::io::Result<Option<ResumableSession>> {
        let list = self.list_resumable()?;
        Ok(list.into_iter().next())
    }

    // ── internal ────────────────────────────────────────────────────

    /// Scan a JSONL file for basic metadata without full deserialization.
    fn scan_session_file(&self, path: &std::path::Path) -> Option<ResumableSession> {
        let content = std::fs::read_to_string(path).ok()?;
        let lines: Vec<&str> = content.lines().filter(|l| !l.trim().is_empty()).collect();
        if lines.is_empty() {
            return None;
        }
        let id = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();

        // Extract preview from first line (best-effort JSON peek)
        let preview = Self::extract_preview(lines.first().copied().unwrap_or(""));

        // Extract model from first line (best-effort)
        let model = Self::extract_field(lines.first().copied().unwrap_or(""), "model")
            .unwrap_or_else(|| "unknown".to_string());

        // Use file modification time as last_active
        let last_active = std::fs::metadata(path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);

        Some(ResumableSession {
            id,
            model,
            message_count: lines.len(),
            last_active,
            cwd: String::new(),
            preview,
        })
    }

    /// Best-effort extraction of a text preview from a JSONL line.
    fn extract_preview(line: &str) -> String {
        // Try to find "text":"..." pattern
        if let Some(pos) = line.find("\"text\":\"") {
            let start = pos + 8;
            let rest = &line[start..];
            let end = rest.find('"').unwrap_or(rest.len().min(80));
            let text = &rest[..end.min(80)];
            return if text.len() >= 80 {
                format!("{}...", text)
            } else {
                text.to_string()
            };
        }
        "(no preview)".to_string()
    }

    fn extract_field(line: &str, field: &str) -> Option<String> {
        let pattern = format!("\"{}\":\"", field);
        if let Some(pos) = line.find(&pattern) {
            let start = pos + pattern.len();
            let rest = &line[start..];
            let end = rest.find('"').unwrap_or(rest.len());
            return Some(rest[..end].to_string());
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new() {
        let rm = ResumeManager::new(PathBuf::from("/tmp/sessions"));
        assert!(rm.sessions_dir.ends_with("sessions"));
    }

    #[test]
    fn test_list_resumable_empty_dir() {
        let dir = tempfile::TempDir::new().unwrap();
        let rm = ResumeManager::new(dir.path().to_path_buf());
        let list = rm.list_resumable().unwrap();
        assert!(list.is_empty());
    }

    #[test]
    fn test_list_resumable_nonexistent_dir() {
        let rm = ResumeManager::new(PathBuf::from("/tmp/nonexistent_rm_dir_xyz"));
        let list = rm.list_resumable().unwrap();
        assert!(list.is_empty());
    }

    #[test]
    fn test_can_resume() {
        let dir = tempfile::TempDir::new().unwrap();
        std::fs::write(dir.path().join("sess1.jsonl"), "{\"uuid\":\"u1\"}\n").unwrap();
        let rm = ResumeManager::new(dir.path().to_path_buf());
        assert!(rm.can_resume("sess1"));
        assert!(!rm.can_resume("nonexistent"));
    }

    #[test]
    fn test_prepare_resume() {
        let dir = tempfile::TempDir::new().unwrap();
        let content = "{\"line\":1}\n{\"line\":2}\n";
        std::fs::write(dir.path().join("s1.jsonl"), content).unwrap();
        let rm = ResumeManager::new(dir.path().to_path_buf());
        let lines = rm.prepare_resume("s1").unwrap();
        assert_eq!(lines.len(), 2);
    }

    #[test]
    fn test_format_session_list() {
        let rm = ResumeManager::new(PathBuf::from("/tmp"));
        let sessions = vec![ResumableSession {
            id: "abc".into(),
            model: "smartcode-3".into(),
            message_count: 5,
            last_active: 1000,
            cwd: "/home".into(),
            preview: "hello world".into(),
        }];
        let out = rm.format_session_list(&sessions);
        assert!(out.contains("abc"));
        assert!(out.contains("5 msgs"));
    }

    #[test]
    fn test_format_empty_list() {
        let rm = ResumeManager::new(PathBuf::from("/tmp"));
        let out = rm.format_session_list(&[]);
        assert!(out.contains("No resumable"));
    }

    #[test]
    fn test_mark_resumed() {
        let dir = tempfile::TempDir::new().unwrap();
        std::fs::write(dir.path().join("s1.jsonl"), "data\n").unwrap();
        let rm = ResumeManager::new(dir.path().to_path_buf());
        rm.mark_resumed("s1").unwrap();
        assert!(dir.path().join("s1.resumed").exists());
    }
}
