//! 双向同步逻辑
//!
//! 对标 CC: `services/teamMemorySync/sync.ts`

use std::collections::HashMap;

use super::TeamMemoryEntry;

/// 同步方向
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncDirection {
    Push,
    Pull,
    Bidirectional,
}

/// 同步结果
#[derive(Debug)]
pub struct SyncResult {
    pub pushed: usize,
    pub pulled: usize,
    pub conflicts: usize,
    pub errors: Vec<String>,
}

/// 同步引擎
pub struct SyncEngine {
    direction: SyncDirection,
}

impl SyncEngine {
    pub fn new(direction: SyncDirection) -> Self {
        Self { direction }
    }

    /// 计算需要同步的差异
    pub fn diff(
        &self,
        local: &HashMap<String, TeamMemoryEntry>,
        remote: &HashMap<String, TeamMemoryEntry>,
    ) -> SyncPlan {
        let mut to_push = Vec::new();
        let mut to_pull = Vec::new();
        let mut conflicts = Vec::new();

        // 本地有、远程没有 → push
        for (id, entry) in local {
            if !remote.contains_key(id) {
                if self.direction != SyncDirection::Pull {
                    to_push.push(entry.clone());
                }
            } else {
                let remote_entry = &remote[id];
                if entry.version != remote_entry.version {
                    conflicts.push(id.clone());
                }
            }
        }

        // 远程有、本地没有 → pull
        for (id, entry) in remote {
            if !local.contains_key(id) {
                if self.direction != SyncDirection::Push {
                    to_pull.push(entry.clone());
                }
            }
        }

        SyncPlan {
            to_push,
            to_pull,
            conflicts,
        }
    }
}

/// 同步计划
#[derive(Debug)]
pub struct SyncPlan {
    pub to_push: Vec<TeamMemoryEntry>,
    pub to_pull: Vec<TeamMemoryEntry>,
    pub conflicts: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, version: u64) -> TeamMemoryEntry {
        TeamMemoryEntry {
            id: id.to_string(),
            content: format!("content-{}", id),
            author: "alice".to_string(),
            created_at: String::new(),
            updated_at: String::new(),
            version,
            tags: vec![],
        }
    }

    #[test]
    fn test_push_new() {
        let engine = SyncEngine::new(SyncDirection::Push);
        let mut local = HashMap::new();
        local.insert("m1".to_string(), entry("m1", 1));
        let remote = HashMap::new();

        let plan = engine.diff(&local, &remote);
        assert_eq!(plan.to_push.len(), 1);
        assert_eq!(plan.to_pull.len(), 0);
    }

    #[test]
    fn test_pull_new() {
        let engine = SyncEngine::new(SyncDirection::Pull);
        let local = HashMap::new();
        let mut remote = HashMap::new();
        remote.insert("m1".to_string(), entry("m1", 1));

        let plan = engine.diff(&local, &remote);
        assert_eq!(plan.to_push.len(), 0);
        assert_eq!(plan.to_pull.len(), 1);
    }

    #[test]
    fn test_conflict_detection() {
        let engine = SyncEngine::new(SyncDirection::Bidirectional);
        let mut local = HashMap::new();
        local.insert("m1".to_string(), entry("m1", 1));
        let mut remote = HashMap::new();
        remote.insert("m1".to_string(), entry("m1", 2));

        let plan = engine.diff(&local, &remote);
        assert_eq!(plan.conflicts.len(), 1);
    }
}
