//! Team Memory Sync
//!
//! Provides push/pull/merge synchronization for team memory entries,
//! with conflict detection and resolution strategies.

use std::collections::HashMap;

/// Action to perform during sync.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncAction {
    /// Push local changes to the remote store.
    Push,
    /// Pull remote changes into the local store.
    Pull,
    /// Merge both directions, detecting conflicts.
    Merge,
}

/// Strategy for resolving a sync conflict.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictStrategy {
    /// Keep the local value.
    LocalWins,
    /// Keep the remote value.
    RemoteWins,
    /// Leave unresolved for manual review.
    Manual,
}

/// A conflict detected during merge.
#[derive(Debug, Clone)]
pub struct SyncConflict {
    pub key: String,
    pub local_value: String,
    pub remote_value: String,
}

/// Result of a sync operation.
#[derive(Debug, Clone)]
pub struct SyncResult {
    pub pushed: usize,
    pub pulled: usize,
    pub conflicts: Vec<SyncConflict>,
}

/// Manages synchronization of team memory between local and remote stores.
///
/// This is a skeleton implementation with an in-memory placeholder backend,
/// similar to the auth module's `LocalAuthProvider`.
pub struct TeamMemorySync {
    /// Local key-value entries.
    local: HashMap<String, String>,
    /// Simulated remote key-value entries.
    remote: HashMap<String, String>,
    /// Unresolved conflicts from the last merge.
    unresolved_conflicts: Vec<SyncConflict>,
}

impl TeamMemorySync {
    /// Create a new sync manager with empty local and remote stores.
    pub fn new() -> Self {
        Self {
            local: HashMap::new(),
            remote: HashMap::new(),
            unresolved_conflicts: Vec::new(),
        }
    }

    /// Set a local memory entry.
    pub fn set_local(&mut self, key: &str, value: &str) {
        self.local.insert(key.to_string(), value.to_string());
    }

    /// Set a remote memory entry (simulated).
    pub fn set_remote(&mut self, key: &str, value: &str) {
        self.remote.insert(key.to_string(), value.to_string());
    }

    /// Get a local memory entry.
    pub fn get_local(&self, key: &str) -> Option<&String> {
        self.local.get(key)
    }

    /// Get a remote memory entry.
    pub fn get_remote(&self, key: &str) -> Option<&String> {
        self.remote.get(key)
    }

    /// Return any unresolved conflicts from the last merge.
    pub fn unresolved_conflicts(&self) -> &[SyncConflict] {
        &self.unresolved_conflicts
    }

    /// Perform a sync operation.
    pub fn sync(&mut self, action: SyncAction) -> anyhow::Result<SyncResult> {
        match action {
            SyncAction::Push => self.do_push(),
            SyncAction::Pull => self.do_pull(),
            SyncAction::Merge => self.do_merge(),
        }
    }

    /// Resolve a conflict using the given strategy.
    pub fn resolve_conflict(
        &mut self,
        conflict: &SyncConflict,
        strategy: ConflictStrategy,
    ) -> anyhow::Result<()> {
        match strategy {
            ConflictStrategy::LocalWins => {
                self.remote.insert(conflict.key.clone(), conflict.local_value.clone());
            }
            ConflictStrategy::RemoteWins => {
                self.local.insert(conflict.key.clone(), conflict.remote_value.clone());
            }
            ConflictStrategy::Manual => {
                // Leave both sides unchanged; caller is responsible for manual resolution.
                return Ok(());
            }
        }

        // Remove from unresolved list.
        self.unresolved_conflicts.retain(|c| c.key != conflict.key);
        Ok(())
    }

    // ── Internal helpers ──

    fn do_push(&mut self) -> anyhow::Result<SyncResult> {
        let mut pushed = 0;
        for (k, v) in &self.local {
            if self.remote.get(k) != Some(v) {
                self.remote.insert(k.clone(), v.clone());
                pushed += 1;
            }
        }
        Ok(SyncResult {
            pushed,
            pulled: 0,
            conflicts: Vec::new(),
        })
    }

    fn do_pull(&mut self) -> anyhow::Result<SyncResult> {
        let mut pulled = 0;
        for (k, v) in &self.remote {
            if self.local.get(k) != Some(v) {
                self.local.insert(k.clone(), v.clone());
                pulled += 1;
            }
        }
        Ok(SyncResult {
            pushed: 0,
            pulled,
            conflicts: Vec::new(),
        })
    }

    fn do_merge(&mut self) -> anyhow::Result<SyncResult> {
        let mut pushed = 0;
        let mut pulled = 0;
        let mut conflicts = Vec::new();

        // Collect all keys from both sides.
        let all_keys: Vec<String> = self
            .local
            .keys()
            .chain(self.remote.keys())
            .cloned()
            .collect::<std::collections::HashSet<_>>()
            .into_iter()
            .collect();

        for key in &all_keys {
            match (self.local.get(key), self.remote.get(key)) {
                (Some(lv), Some(rv)) if lv != rv => {
                    // Both sides have different values: conflict.
                    conflicts.push(SyncConflict {
                        key: key.clone(),
                        local_value: lv.clone(),
                        remote_value: rv.clone(),
                    });
                }
                (Some(lv), None) => {
                    // Only local has it: push to remote.
                    self.remote.insert(key.clone(), lv.clone());
                    pushed += 1;
                }
                (None, Some(rv)) => {
                    // Only remote has it: pull to local.
                    self.local.insert(key.clone(), rv.clone());
                    pulled += 1;
                }
                _ => {
                    // Same value or both None: nothing to do.
                }
            }
        }

        self.unresolved_conflicts = conflicts.clone();

        Ok(SyncResult {
            pushed,
            pulled,
            conflicts,
        })
    }
}

impl Default for TeamMemorySync {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_sync_is_empty() {
        let sync = TeamMemorySync::new();
        assert!(sync.local.is_empty());
        assert!(sync.remote.is_empty());
        assert!(sync.unresolved_conflicts().is_empty());
    }

    #[test]
    fn test_set_and_get_local() {
        let mut sync = TeamMemorySync::new();
        sync.set_local("key1", "value1");
        assert_eq!(sync.get_local("key1"), Some(&"value1".to_string()));
        assert_eq!(sync.get_local("missing"), None);
    }

    #[test]
    fn test_set_and_get_remote() {
        let mut sync = TeamMemorySync::new();
        sync.set_remote("key1", "value1");
        assert_eq!(sync.get_remote("key1"), Some(&"value1".to_string()));
    }

    #[test]
    fn test_push_copies_local_to_remote() {
        let mut sync = TeamMemorySync::new();
        sync.set_local("a", "1");
        sync.set_local("b", "2");

        let result = sync.sync(SyncAction::Push).unwrap();
        assert_eq!(result.pushed, 2);
        assert_eq!(result.pulled, 0);
        assert!(result.conflicts.is_empty());
        assert_eq!(sync.get_remote("a"), Some(&"1".to_string()));
        assert_eq!(sync.get_remote("b"), Some(&"2".to_string()));
    }

    #[test]
    fn test_push_skips_matching() {
        let mut sync = TeamMemorySync::new();
        sync.set_local("a", "1");
        sync.set_remote("a", "1");

        let result = sync.sync(SyncAction::Push).unwrap();
        assert_eq!(result.pushed, 0);
    }

    #[test]
    fn test_pull_copies_remote_to_local() {
        let mut sync = TeamMemorySync::new();
        sync.set_remote("x", "10");
        sync.set_remote("y", "20");

        let result = sync.sync(SyncAction::Pull).unwrap();
        assert_eq!(result.pulled, 2);
        assert_eq!(result.pushed, 0);
        assert_eq!(sync.get_local("x"), Some(&"10".to_string()));
    }

    #[test]
    fn test_merge_no_conflict() {
        let mut sync = TeamMemorySync::new();
        sync.set_local("a", "1");
        sync.set_remote("b", "2");

        let result = sync.sync(SyncAction::Merge).unwrap();
        assert_eq!(result.pushed, 1);
        assert_eq!(result.pulled, 1);
        assert!(result.conflicts.is_empty());
        // Both sides now have both keys.
        assert_eq!(sync.get_local("b"), Some(&"2".to_string()));
        assert_eq!(sync.get_remote("a"), Some(&"1".to_string()));
    }

    #[test]
    fn test_merge_with_conflict() {
        let mut sync = TeamMemorySync::new();
        sync.set_local("key", "local_val");
        sync.set_remote("key", "remote_val");

        let result = sync.sync(SyncAction::Merge).unwrap();
        assert_eq!(result.conflicts.len(), 1);
        assert_eq!(result.conflicts[0].key, "key");
        assert_eq!(result.conflicts[0].local_value, "local_val");
        assert_eq!(result.conflicts[0].remote_value, "remote_val");
        assert_eq!(sync.unresolved_conflicts().len(), 1);
    }

    #[test]
    fn test_resolve_conflict_local_wins() {
        let mut sync = TeamMemorySync::new();
        sync.set_local("k", "local");
        sync.set_remote("k", "remote");
        sync.sync(SyncAction::Merge).unwrap();

        let conflict = sync.unresolved_conflicts()[0].clone();
        sync.resolve_conflict(&conflict, ConflictStrategy::LocalWins).unwrap();

        assert_eq!(sync.get_remote("k"), Some(&"local".to_string()));
        assert!(sync.unresolved_conflicts().is_empty());
    }

    #[test]
    fn test_resolve_conflict_remote_wins() {
        let mut sync = TeamMemorySync::new();
        sync.set_local("k", "local");
        sync.set_remote("k", "remote");
        sync.sync(SyncAction::Merge).unwrap();

        let conflict = sync.unresolved_conflicts()[0].clone();
        sync.resolve_conflict(&conflict, ConflictStrategy::RemoteWins).unwrap();

        assert_eq!(sync.get_local("k"), Some(&"remote".to_string()));
        assert!(sync.unresolved_conflicts().is_empty());
    }

    #[test]
    fn test_resolve_conflict_manual() {
        let mut sync = TeamMemorySync::new();
        sync.set_local("k", "local");
        sync.set_remote("k", "remote");
        sync.sync(SyncAction::Merge).unwrap();

        let conflict = sync.unresolved_conflicts()[0].clone();
        sync.resolve_conflict(&conflict, ConflictStrategy::Manual).unwrap();

        // Manual leaves both values and the conflict unresolved.
        assert_eq!(sync.get_local("k"), Some(&"local".to_string()));
        assert_eq!(sync.get_remote("k"), Some(&"remote".to_string()));
        assert_eq!(sync.unresolved_conflicts().len(), 1);
    }

    #[test]
    fn test_default_trait() {
        let sync = TeamMemorySync::default();
        assert!(sync.local.is_empty());
    }

    #[test]
    fn test_merge_same_values_no_conflict() {
        let mut sync = TeamMemorySync::new();
        sync.set_local("k", "same");
        sync.set_remote("k", "same");

        let result = sync.sync(SyncAction::Merge).unwrap();
        assert!(result.conflicts.is_empty());
        assert_eq!(result.pushed, 0);
        assert_eq!(result.pulled, 0);
    }
}
