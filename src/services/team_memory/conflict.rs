//! 冲突解决
//!
//! 对标 CC: `services/teamMemorySync/conflict.ts`

use super::TeamMemoryEntry;

/// 冲突解决策略
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictStrategy {
    /// 本地优先
    LocalWins,
    /// 远程优先
    RemoteWins,
    /// 版本高者优先
    HigherVersionWins,
    /// 最新修改优先
    LatestWins,
    /// 合并两者
    Merge,
}

/// 冲突详情
#[derive(Debug, Clone)]
pub struct ConflictInfo {
    pub id: String,
    pub local: TeamMemoryEntry,
    pub remote: TeamMemoryEntry,
}

/// 冲突解决器
pub struct ConflictResolver {
    strategy: ConflictStrategy,
}

impl ConflictResolver {
    pub fn new(strategy: ConflictStrategy) -> Self {
        Self { strategy }
    }

    /// 解决冲突
    pub fn resolve(&self, conflict: &ConflictInfo) -> TeamMemoryEntry {
        match self.strategy {
            ConflictStrategy::LocalWins => conflict.local.clone(),
            ConflictStrategy::RemoteWins => conflict.remote.clone(),
            ConflictStrategy::HigherVersionWins => {
                if conflict.local.version >= conflict.remote.version {
                    conflict.local.clone()
                } else {
                    conflict.remote.clone()
                }
            }
            ConflictStrategy::LatestWins => {
                if conflict.local.updated_at >= conflict.remote.updated_at {
                    conflict.local.clone()
                } else {
                    conflict.remote.clone()
                }
            }
            ConflictStrategy::Merge => {
                // Simple merge: concatenate content with separator
                let mut merged = conflict.local.clone();
                merged.content = format!(
                    "{}\n\n--- merged from remote ---\n\n{}",
                    conflict.local.content, conflict.remote.content
                );
                merged.version = conflict.local.version.max(conflict.remote.version) + 1;
                merged
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_entry(id: &str, content: &str, version: u64) -> TeamMemoryEntry {
        TeamMemoryEntry {
            id: id.to_string(),
            content: content.to_string(),
            author: "test".to_string(),
            created_at: String::new(),
            updated_at: String::new(),
            version,
            tags: vec![],
        }
    }

    #[test]
    fn test_local_wins() {
        let resolver = ConflictResolver::new(ConflictStrategy::LocalWins);
        let conflict = ConflictInfo {
            id: "m1".to_string(),
            local: make_entry("m1", "local", 1),
            remote: make_entry("m1", "remote", 2),
        };
        let result = resolver.resolve(&conflict);
        assert_eq!(result.content, "local");
    }

    #[test]
    fn test_higher_version() {
        let resolver = ConflictResolver::new(ConflictStrategy::HigherVersionWins);
        let conflict = ConflictInfo {
            id: "m1".to_string(),
            local: make_entry("m1", "local", 1),
            remote: make_entry("m1", "remote", 5),
        };
        let result = resolver.resolve(&conflict);
        assert_eq!(result.content, "remote");
    }

    #[test]
    fn test_merge() {
        let resolver = ConflictResolver::new(ConflictStrategy::Merge);
        let conflict = ConflictInfo {
            id: "m1".to_string(),
            local: make_entry("m1", "AAA", 1),
            remote: make_entry("m1", "BBB", 2),
        };
        let result = resolver.resolve(&conflict);
        assert!(result.content.contains("AAA"));
        assert!(result.content.contains("BBB"));
        assert_eq!(result.version, 3);
    }
}
