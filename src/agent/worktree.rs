//! Git worktree management.
//!
//! Creates isolated worktrees in `.smartcode/worktrees/`, manages branches,
//! and tracks worktree sessions for cleanup on exit.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Represents a single git worktree session.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorktreeSession {
    /// Unique session identifier.
    pub id: String,
    /// Name given to this worktree.
    pub name: String,
    /// Absolute path to the worktree directory.
    pub path: PathBuf,
    /// Branch name used by this worktree.
    pub branch: String,
    /// The base commit (HEAD at creation time).
    pub base_commit: String,
    /// Creation timestamp (seconds since epoch).
    pub created_at: u64,
    /// Whether the worktree is currently active.
    pub active: bool,
}

impl WorktreeSession {
    /// Check if the worktree directory still exists on disk.
    pub fn exists_on_disk(&self) -> bool {
        self.path.exists()
    }

    /// Human-readable age description.
    pub fn age_description(&self) -> String {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let elapsed = now.saturating_sub(self.created_at);
        if elapsed < 60 {
            format!("{}s ago", elapsed)
        } else if elapsed < 3600 {
            format!("{}m ago", elapsed / 60)
        } else if elapsed < 86400 {
            format!("{}h ago", elapsed / 3600)
        } else {
            format!("{}d ago", elapsed / 86400)
        }
    }
}

/// Manages worktree creation, tracking, and cleanup.
pub struct WorktreeManager {
    /// Root of the git repository.
    repo_root: PathBuf,
    /// Directory where worktrees are stored (.smartcode/worktrees/).
    worktrees_dir: PathBuf,
    /// Active sessions indexed by session ID.
    sessions: HashMap<String, WorktreeSession>,
}

impl WorktreeManager {
    /// Create a new worktree manager for the given repository root.
    pub fn new(repo_root: impl Into<PathBuf>) -> Self {
        let root: PathBuf = repo_root.into();
        let worktrees_dir = root.join(".smartcode").join("worktrees");
        Self {
            repo_root: root,
            worktrees_dir,
            sessions: HashMap::new(),
        }
    }

    /// Get the worktrees directory path.
    pub fn worktrees_dir(&self) -> &Path {
        &self.worktrees_dir
    }

    /// Get the repository root path.
    pub fn repo_root(&self) -> &Path {
        &self.repo_root
    }

    /// Generate a unique branch name for a worktree.
    pub fn generate_branch_name(&self, name: &str) -> String {
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let safe_name: String = name
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        format!("smartcode-worktree/{}-{}", safe_name, ts)
    }

    /// Generate a unique worktree directory path.
    pub fn generate_worktree_path(&self, name: &str) -> PathBuf {
        let safe_name: String = name
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '-' || c == '_' || c == '.' {
                    c
                } else {
                    '_'
                }
            })
            .take(64)
            .collect();
        self.worktrees_dir.join(safe_name)
    }

    /// Record a new worktree session (after external creation).
    pub fn record_session(
        &mut self,
        name: impl Into<String>,
        path: PathBuf,
        branch: impl Into<String>,
        base_commit: impl Into<String>,
    ) -> String {
        let name = name.into();
        let id = format!(
            "wt-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        );
        let session = WorktreeSession {
            id: id.clone(),
            name,
            path,
            branch: branch.into(),
            base_commit: base_commit.into(),
            created_at: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
            active: true,
        };
        self.sessions.insert(id.clone(), session);
        id
    }

    /// Get a session by ID.
    pub fn get_session(&self, id: &str) -> Option<&WorktreeSession> {
        self.sessions.get(id)
    }

    /// Get the currently active session, if any.
    pub fn active_session(&self) -> Option<&WorktreeSession> {
        self.sessions.values().find(|s| s.active)
    }

    /// Mark a session as inactive.
    pub fn deactivate_session(&mut self, id: &str) -> bool {
        if let Some(session) = self.sessions.get_mut(id) {
            session.active = false;
            true
        } else {
            false
        }
    }

    /// Remove a session from tracking.
    pub fn remove_session(&mut self, id: &str) -> Option<WorktreeSession> {
        self.sessions.remove(id)
    }

    /// List all tracked sessions.
    pub fn list_sessions(&self) -> Vec<&WorktreeSession> {
        let mut sessions: Vec<_> = self.sessions.values().collect();
        sessions.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        sessions
    }

    /// Count active sessions.
    pub fn active_count(&self) -> usize {
        self.sessions.values().filter(|s| s.active).count()
    }

    /// Clean up sessions whose worktree directories no longer exist on disk.
    pub fn prune_stale_sessions(&mut self) -> Vec<String> {
        let stale_ids: Vec<String> = self
            .sessions
            .iter()
            .filter(|(_, s)| !s.exists_on_disk())
            .map(|(id, _)| id.clone())
            .collect();
        for id in &stale_ids {
            self.sessions.remove(id);
        }
        stale_ids
    }

    /// Check whether a worktree with the given name already exists.
    pub fn has_worktree_named(&self, name: &str) -> bool {
        self.sessions.values().any(|s| s.name == name)
    }

    /// Serialize all sessions to JSON for persistence.
    pub fn serialize_sessions(&self) -> anyhow::Result<String> {
        let sessions: Vec<&WorktreeSession> = self.sessions.values().collect();
        Ok(serde_json::to_string_pretty(&sessions)?)
    }

    /// Load sessions from JSON.
    pub fn load_sessions(&mut self, json: &str) -> anyhow::Result<usize> {
        let sessions: Vec<WorktreeSession> = serde_json::from_str(json)?;
        let count = sessions.len();
        for session in sessions {
            self.sessions.insert(session.id.clone(), session);
        }
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_manager() -> (tempfile::TempDir, WorktreeManager) {
        let tmp = tempfile::TempDir::new().unwrap();
        let manager = WorktreeManager::new(tmp.path());
        (tmp, manager)
    }

    #[test]
    fn test_worktree_manager_new() {
        let (_tmp, manager) = make_manager();
        assert!(manager.sessions.is_empty());
        assert!(manager.worktrees_dir().ends_with(".smartcode/worktrees"));
    }

    #[test]
    fn test_generate_branch_name() {
        let (_tmp, manager) = make_manager();
        let branch = manager.generate_branch_name("feature-x");
        assert!(branch.starts_with("smartcode-worktree/feature-x-"));
    }

    #[test]
    fn test_generate_branch_name_sanitizes() {
        let (_tmp, manager) = make_manager();
        let branch = manager.generate_branch_name("my feature/test");
        assert!(branch.starts_with("smartcode-worktree/my-feature-test-"));
        assert!(!branch.contains(' '));
        assert!(!branch.contains("//"));
    }

    #[test]
    fn test_generate_worktree_path() {
        let (_tmp, manager) = make_manager();
        let path = manager.generate_worktree_path("my-worktree");
        assert!(path.ends_with("my-worktree"));
        assert!(path.starts_with(manager.worktrees_dir()));
    }

    #[test]
    fn test_generate_worktree_path_truncates() {
        let (_tmp, manager) = make_manager();
        let long_name = "a".repeat(100);
        let path = manager.generate_worktree_path(&long_name);
        let file_name = path.file_name().unwrap().to_string_lossy();
        assert!(file_name.len() <= 64);
    }

    #[test]
    fn test_record_and_get_session() {
        let (tmp, mut manager) = make_manager();
        let wt_path = tmp.path().join("wt1");
        std::fs::create_dir_all(&wt_path).unwrap();

        let id = manager.record_session("test-wt", wt_path.clone(), "branch-1", "abc123");
        assert!(id.starts_with("wt-"));

        let session = manager.get_session(&id).unwrap();
        assert_eq!(session.name, "test-wt");
        assert_eq!(session.branch, "branch-1");
        assert_eq!(session.base_commit, "abc123");
        assert!(session.active);
        assert!(session.exists_on_disk());
    }

    #[test]
    fn test_active_session() {
        let (tmp, mut manager) = make_manager();
        assert!(manager.active_session().is_none());

        let wt_path = tmp.path().join("wt1");
        std::fs::create_dir_all(&wt_path).unwrap();
        manager.record_session("wt1", wt_path, "b1", "c1");

        assert!(manager.active_session().is_some());
        assert_eq!(manager.active_session().unwrap().name, "wt1");
    }

    #[test]
    fn test_deactivate_session() {
        let (tmp, mut manager) = make_manager();
        let wt_path = tmp.path().join("wt1");
        std::fs::create_dir_all(&wt_path).unwrap();
        let id = manager.record_session("wt1", wt_path, "b1", "c1");

        assert!(manager.deactivate_session(&id));
        assert!(!manager.get_session(&id).unwrap().active);
        assert!(manager.active_session().is_none());
    }

    #[test]
    fn test_deactivate_nonexistent() {
        let (_tmp, mut manager) = make_manager();
        assert!(!manager.deactivate_session("no-such-id"));
    }

    #[test]
    fn test_remove_session() {
        let (tmp, mut manager) = make_manager();
        let wt_path = tmp.path().join("wt1");
        std::fs::create_dir_all(&wt_path).unwrap();
        let id = manager.record_session("wt1", wt_path, "b1", "c1");

        let removed = manager.remove_session(&id);
        assert!(removed.is_some());
        assert_eq!(removed.unwrap().name, "wt1");
        assert!(manager.get_session(&id).is_none());
    }

    #[test]
    fn test_list_sessions_ordering() {
        let (tmp, mut manager) = make_manager();
        let p1 = tmp.path().join("wt1");
        let p2 = tmp.path().join("wt2");
        std::fs::create_dir_all(&p1).unwrap();
        std::fs::create_dir_all(&p2).unwrap();

        let id1 = manager.record_session("first", p1, "b1", "c1");
        // Ensure different millisecond timestamp for unique IDs
        std::thread::sleep(std::time::Duration::from_millis(2));
        let id2 = manager.record_session("second", p2, "b2", "c2");
        // Force different created_at for deterministic ordering
        manager.sessions.get_mut(&id1).unwrap().created_at = 1000;
        manager.sessions.get_mut(&id2).unwrap().created_at = 2000;

        let list = manager.list_sessions();
        assert_eq!(list.len(), 2);
        // Most recent first
        assert_eq!(list[0].name, "second");
        assert_eq!(list[1].name, "first");
    }

    #[test]
    fn test_active_count() {
        let (tmp, mut manager) = make_manager();
        assert_eq!(manager.active_count(), 0);

        let p1 = tmp.path().join("wt1");
        std::fs::create_dir_all(&p1).unwrap();
        let id1 = manager.record_session("wt1", p1, "b1", "c1");
        assert_eq!(manager.active_count(), 1);

        let p2 = tmp.path().join("wt2");
        std::fs::create_dir_all(&p2).unwrap();
        manager.record_session("wt2", p2, "b2", "c2");
        assert_eq!(manager.active_count(), 2);

        manager.deactivate_session(&id1);
        assert_eq!(manager.active_count(), 1);
    }

    #[test]
    fn test_prune_stale_sessions() {
        let (tmp, mut manager) = make_manager();
        // Create a session with a non-existent path
        let fake_path = tmp.path().join("nonexistent_worktree");
        manager.record_session("stale", fake_path, "b", "c");

        // Create a session with a real path
        let real_path = tmp.path().join("real_wt");
        std::fs::create_dir_all(&real_path).unwrap();
        manager.record_session("real", real_path, "b2", "c2");

        let pruned = manager.prune_stale_sessions();
        assert_eq!(pruned.len(), 1);
        assert_eq!(manager.list_sessions().len(), 1);
        assert_eq!(manager.list_sessions()[0].name, "real");
    }

    #[test]
    fn test_has_worktree_named() {
        let (tmp, mut manager) = make_manager();
        let p = tmp.path().join("wt1");
        std::fs::create_dir_all(&p).unwrap();

        assert!(!manager.has_worktree_named("my-wt"));
        manager.record_session("my-wt", p, "b", "c");
        assert!(manager.has_worktree_named("my-wt"));
        assert!(!manager.has_worktree_named("other"));
    }

    #[test]
    fn test_serialize_and_load_sessions() {
        let (tmp, mut manager) = make_manager();
        let p = tmp.path().join("wt1");
        std::fs::create_dir_all(&p).unwrap();
        manager.record_session("wt1", p.clone(), "branch-1", "abc");

        let json = manager.serialize_sessions().unwrap();
        assert!(json.contains("wt1"));
        assert!(json.contains("branch-1"));

        // Load into a fresh manager
        let mut manager2 = WorktreeManager::new(tmp.path());
        let count = manager2.load_sessions(&json).unwrap();
        assert_eq!(count, 1);
        assert!(manager2.has_worktree_named("wt1"));
    }

    #[test]
    fn test_session_age_description() {
        let session = WorktreeSession {
            id: "test".into(),
            name: "test".into(),
            path: PathBuf::from("/tmp/test"),
            branch: "b".into(),
            base_commit: "c".into(),
            created_at: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs(),
            active: true,
        };
        let age = session.age_description();
        assert!(age.contains("s ago") || age.contains("0s ago"));
    }

    #[test]
    fn test_session_serde_roundtrip() {
        let session = WorktreeSession {
            id: "wt-123".into(),
            name: "test-wt".into(),
            path: PathBuf::from("/tmp/wt/test"),
            branch: "smartcode-worktree/test-123".into(),
            base_commit: "deadbeef".into(),
            created_at: 1700000000,
            active: true,
        };
        let json = serde_json::to_string(&session).unwrap();
        let parsed: WorktreeSession = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.id, "wt-123");
        assert_eq!(parsed.name, "test-wt");
        assert_eq!(parsed.branch, "smartcode-worktree/test-123");
        assert_eq!(parsed.created_at, 1700000000);
    }

    #[test]
    fn test_repo_root_accessor() {
        let (_tmp, manager) = make_manager();
        assert!(manager.repo_root().exists());
    }
}
