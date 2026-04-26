//! 团队记忆同步
//!
//! 在团队成员之间同步共享记忆。
//!
//! 对标 CC: `services/teamMemorySync/`

pub mod sync;
pub mod conflict;
pub mod paths;
pub mod prompts;

use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// 团队记忆条目
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamMemoryEntry {
    pub id: String,
    pub content: String,
    pub author: String,
    pub created_at: String,
    pub updated_at: String,
    pub version: u64,
    pub tags: Vec<String>,
}

/// 团队记忆管理器
pub struct TeamMemorySyncManager {
    /// 本地记忆
    local: HashMap<String, TeamMemoryEntry>,
    /// 团队目录
    team_dir: PathBuf,
    /// 是否启用同步
    sync_enabled: bool,
    /// 当前用户
    user: String,
}

impl TeamMemorySyncManager {
    pub fn new(team_dir: impl Into<PathBuf>, user: impl Into<String>) -> Self {
        Self {
            local: HashMap::new(),
            team_dir: team_dir.into(),
            sync_enabled: false,
            user: user.into(),
        }
    }

    /// 添加记忆
    pub fn add(&mut self, id: String, content: String, tags: Vec<String>) {
        let entry = TeamMemoryEntry {
            id: id.clone(),
            content,
            author: self.user.clone(),
            created_at: String::new(),
            updated_at: String::new(),
            version: 1,
            tags,
        };
        self.local.insert(id, entry);
    }

    /// 获取记忆
    pub fn get(&self, id: &str) -> Option<&TeamMemoryEntry> {
        self.local.get(id)
    }

    /// 按标签搜索
    pub fn search_by_tag(&self, tag: &str) -> Vec<&TeamMemoryEntry> {
        self.local
            .values()
            .filter(|e| e.tags.iter().any(|t| t == tag))
            .collect()
    }

    /// 列出所有记忆
    pub fn list(&self) -> Vec<&TeamMemoryEntry> {
        self.local.values().collect()
    }

    /// 删除记忆
    pub fn remove(&mut self, id: &str) -> Option<TeamMemoryEntry> {
        self.local.remove(id)
    }

    pub fn is_sync_enabled(&self) -> bool {
        self.sync_enabled
    }

    pub fn enable_sync(&mut self) {
        self.sync_enabled = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_add_and_get() {
        let mut mgr = TeamMemorySyncManager::new("/tmp/team", "alice");
        mgr.add("m1".into(), "Remember X".into(), vec!["coding".into()]);
        let entry = mgr.get("m1").unwrap();
        assert_eq!(entry.content, "Remember X");
        assert_eq!(entry.author, "alice");
    }

    #[test]
    fn test_search_by_tag() {
        let mut mgr = TeamMemorySyncManager::new("/tmp/team", "alice");
        mgr.add("m1".into(), "A".into(), vec!["rust".into()]);
        mgr.add("m2".into(), "B".into(), vec!["python".into()]);
        mgr.add("m3".into(), "C".into(), vec!["rust".into()]);

        let results = mgr.search_by_tag("rust");
        assert_eq!(results.len(), 2);
    }

    #[test]
    fn test_remove() {
        let mut mgr = TeamMemorySyncManager::new("/tmp/team", "alice");
        mgr.add("m1".into(), "A".into(), vec![]);
        assert!(mgr.remove("m1").is_some());
        assert!(mgr.get("m1").is_none());
    }
}
