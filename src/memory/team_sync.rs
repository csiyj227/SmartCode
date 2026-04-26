use std::path::PathBuf;

/// Configuration for team memory synchronization.
#[derive(Debug, Clone)]
pub struct TeamMemoryConfig {
    /// Unique team identifier.
    pub team_id: String,
    /// Directory used for syncing shared memory files.
    pub sync_dir: PathBuf,
    /// Whether to automatically sync on changes.
    pub auto_sync: bool,
    /// List of team member identifiers.
    pub members: Vec<String>,
}

/// A shared memory entry contributed by a team member.
#[derive(Debug, Clone)]
pub struct TeamEntry {
    /// Unique entry identifier.
    pub id: String,
    /// Author who created this entry.
    pub author: String,
    /// Entry content text.
    pub content: String,
    /// Type classification (e.g., "decision", "context", "instruction").
    pub memory_type: String,
    /// Unix timestamp when the entry was shared.
    pub shared_at: u64,
    /// Visibility scope of this entry.
    pub scope: TeamScope,
}

/// Visibility scope for a team entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TeamScope {
    /// Only visible to the author.
    Private,
    /// Visible to all team members.
    Team,
    /// Visible to anyone with access to the repository.
    Public,
}

/// Synchronization status of the team memory store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncStatus {
    /// All entries are synchronized.
    UpToDate,
    /// There are entries pending synchronization.
    Pending(usize),
    /// Synchronization is currently in progress.
    Syncing,
    /// Synchronization failed with a reason.
    Failed(String),
}

/// Manages team-shared memory entries with sync tracking.
pub struct TeamSyncMemory {
    pub config: TeamMemoryConfig,
    pub local_entries: Vec<TeamEntry>,
    pub sync_status: SyncStatus,
}

impl TeamSyncMemory {
    /// Create a new TeamSyncMemory with the given configuration.
    pub fn new(config: TeamMemoryConfig) -> Self {
        Self {
            config,
            local_entries: Vec::new(),
            sync_status: SyncStatus::UpToDate,
        }
    }

    /// Add a new entry to the local store.
    pub fn add_entry(&mut self, entry: TeamEntry) {
        self.local_entries.push(entry);
        // Mark as pending if auto_sync is enabled
        if self.config.auto_sync {
            let pending = self.pending_count();
            self.sync_status = SyncStatus::Pending(pending + 1);
        }
    }

    /// List all entries with Team or Public scope.
    pub fn list_shared(&self) -> Vec<&TeamEntry> {
        self.local_entries
            .iter()
            .filter(|e| e.scope == TeamScope::Team || e.scope == TeamScope::Public)
            .collect()
    }

    /// List entries by a specific author.
    pub fn list_by_author(&self, author: &str) -> Vec<&TeamEntry> {
        self.local_entries
            .iter()
            .filter(|e| e.author == author)
            .collect()
    }

    /// Mark all current entries for synchronization.
    pub fn mark_for_sync(&mut self) {
        let count = self
            .local_entries
            .iter()
            .filter(|e| e.scope != TeamScope::Private)
            .count();
        self.sync_status = if count > 0 {
            SyncStatus::Pending(count)
        } else {
            SyncStatus::UpToDate
        };
    }

    /// Return the current sync status.
    pub fn sync_status(&self) -> &SyncStatus {
        &self.sync_status
    }

    /// Count entries pending synchronization.
    pub fn pending_count(&self) -> usize {
        match &self.sync_status {
            SyncStatus::Pending(n) => *n,
            _ => 0,
        }
    }

    /// Total number of local entries.
    pub fn entry_count(&self) -> usize {
        self.local_entries.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_config() -> TeamMemoryConfig {
        TeamMemoryConfig {
            team_id: "team-alpha".into(),
            sync_dir: PathBuf::from("/tmp/team-sync"),
            auto_sync: false,
            members: vec!["alice".into(), "bob".into()],
        }
    }

    fn make_entry(id: &str, author: &str, scope: TeamScope) -> TeamEntry {
        TeamEntry {
            id: id.into(),
            author: author.into(),
            content: format!("Content for {}", id),
            memory_type: "context".into(),
            shared_at: 1000,
            scope,
        }
    }

    #[test]
    fn test_new_team_memory() {
        let tm = TeamSyncMemory::new(test_config());
        assert!(tm.local_entries.is_empty());
        assert_eq!(tm.sync_status, SyncStatus::UpToDate);
        assert_eq!(tm.config.team_id, "team-alpha");
    }

    #[test]
    fn test_add_entry() {
        let mut tm = TeamSyncMemory::new(test_config());
        tm.add_entry(make_entry("1", "alice", TeamScope::Team));
        assert_eq!(tm.entry_count(), 1);
    }

    #[test]
    fn test_add_entry_auto_sync() {
        let mut config = test_config();
        config.auto_sync = true;
        let mut tm = TeamSyncMemory::new(config);
        tm.add_entry(make_entry("1", "alice", TeamScope::Team));
        assert_eq!(tm.sync_status, SyncStatus::Pending(1));
    }

    #[test]
    fn test_list_shared() {
        let mut tm = TeamSyncMemory::new(test_config());
        tm.add_entry(make_entry("1", "alice", TeamScope::Private));
        tm.add_entry(make_entry("2", "bob", TeamScope::Team));
        tm.add_entry(make_entry("3", "alice", TeamScope::Public));

        let shared = tm.list_shared();
        assert_eq!(shared.len(), 2);
        assert!(shared.iter().all(|e| e.scope != TeamScope::Private));
    }

    #[test]
    fn test_list_by_author() {
        let mut tm = TeamSyncMemory::new(test_config());
        tm.add_entry(make_entry("1", "alice", TeamScope::Team));
        tm.add_entry(make_entry("2", "bob", TeamScope::Team));
        tm.add_entry(make_entry("3", "alice", TeamScope::Private));

        let alice = tm.list_by_author("alice");
        assert_eq!(alice.len(), 2);
        let bob = tm.list_by_author("bob");
        assert_eq!(bob.len(), 1);
        let carol = tm.list_by_author("carol");
        assert!(carol.is_empty());
    }

    #[test]
    fn test_mark_for_sync() {
        let mut tm = TeamSyncMemory::new(test_config());
        tm.add_entry(make_entry("1", "alice", TeamScope::Team));
        tm.add_entry(make_entry("2", "bob", TeamScope::Private));
        tm.add_entry(make_entry("3", "alice", TeamScope::Public));

        tm.mark_for_sync();
        assert_eq!(tm.sync_status, SyncStatus::Pending(2));
    }

    #[test]
    fn test_pending_count() {
        let mut tm = TeamSyncMemory::new(test_config());
        assert_eq!(tm.pending_count(), 0);

        tm.sync_status = SyncStatus::Pending(5);
        assert_eq!(tm.pending_count(), 5);

        tm.sync_status = SyncStatus::Syncing;
        assert_eq!(tm.pending_count(), 0);
    }
}
