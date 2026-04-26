//! 插件黑名单
//!
//! 管理被禁止安装或运行的插件列表。
//! 黑名单可以来自官方注册表（安全问题）或用户本地配置。
//!
//! 对标 CC: `utils/plugins/blocklist.ts`

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// 黑名单条目
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlocklistEntry {
    /// 插件标识（支持通配符如 "malicious-*"）
    pub pattern: String,
    /// 屏蔽原因
    pub reason: String,
    /// 屏蔽级别
    pub level: BlockLevel,
    /// 添加时间（Unix 时间戳）
    pub added_at: u64,
    /// 影响的版本范围（None = 所有版本）
    pub affected_versions: Option<String>,
    /// 来源
    pub source: BlockSource,
}

/// 屏蔽级别
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlockLevel {
    /// 警告但允许安装
    Warn,
    /// 禁止安装
    Block,
    /// 强制卸载已安装的
    ForceRemove,
}

/// 屏蔽来源
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlockSource {
    /// 官方安全公告
    Official,
    /// 用户本地配置
    User,
    /// 组织策略
    Organization,
}

/// 黑名单检查结果
#[derive(Debug, Clone)]
pub struct BlockCheckResult {
    /// 是否被屏蔽
    pub blocked: bool,
    /// 匹配的屏蔽条目
    pub matching_entries: Vec<BlocklistEntry>,
    /// 最高屏蔽级别
    pub max_level: Option<BlockLevel>,
}

/// 插件黑名单管理器
pub struct Blocklist {
    /// 所有黑名单条目
    entries: Vec<BlocklistEntry>,
    /// 快速查找集合（精确匹配的插件名）
    exact_blocks: HashSet<String>,
    /// 持久化路径
    storage_path: PathBuf,
}

impl Blocklist {
    pub fn new(storage_path: impl Into<PathBuf>) -> Self {
        let storage_path = storage_path.into();
        let entries = Self::load_from_file(&storage_path).unwrap_or_default();
        let exact_blocks = entries
            .iter()
            .filter(|e| !e.pattern.contains('*'))
            .map(|e| e.pattern.clone())
            .collect();

        Self {
            entries,
            exact_blocks,
            storage_path,
        }
    }

    /// 从文件加载
    fn load_from_file(path: &Path) -> Option<Vec<BlocklistEntry>> {
        let data = std::fs::read_to_string(path).ok()?;
        serde_json::from_str(&data).ok()
    }

    /// 检查插件是否被屏蔽
    pub fn check(&self, plugin_name: &str, version: Option<&str>) -> BlockCheckResult {
        let mut matching = Vec::new();

        for entry in &self.entries {
            if self.pattern_matches(&entry.pattern, plugin_name) {
                // 检查版本范围
                if let Some(ref affected) = entry.affected_versions {
                    if let Some(ver) = version {
                        if !self.version_matches(affected, ver) {
                            continue;
                        }
                    }
                }
                matching.push(entry.clone());
            }
        }

        let max_level = matching.iter().map(|e| e.level).max_by_key(|l| match l {
            BlockLevel::Warn => 0,
            BlockLevel::Block => 1,
            BlockLevel::ForceRemove => 2,
        });

        let blocked = max_level
            .map(|l| matches!(l, BlockLevel::Block | BlockLevel::ForceRemove))
            .unwrap_or(false);

        BlockCheckResult {
            blocked,
            matching_entries: matching,
            max_level,
        }
    }

    /// 添加条目
    pub async fn add(&mut self, entry: BlocklistEntry) {
        // 避免重复
        if !self.entries.iter().any(|e| e.pattern == entry.pattern) {
            if !entry.pattern.contains('*') {
                self.exact_blocks.insert(entry.pattern.clone());
            }
            self.entries.push(entry);
            self.save().await;
        }
    }

    /// 移除条目
    pub async fn remove(&mut self, pattern: &str) {
        self.entries.retain(|e| e.pattern != pattern);
        self.exact_blocks.remove(pattern);
        self.save().await;
    }

    /// 获取所有条目
    pub fn entries(&self) -> &[BlocklistEntry] {
        &self.entries
    }

    /// 从官方来源更新黑名单
    pub async fn update_from_remote(&mut self, entries: Vec<BlocklistEntry>) {
        // 移除旧的官方条目
        self.entries.retain(|e| e.source != BlockSource::Official);
        // 添加新的
        for entry in entries {
            if !entry.pattern.contains('*') {
                self.exact_blocks.insert(entry.pattern.clone());
            }
            self.entries.push(entry);
        }
        self.save().await;
    }

    /// 获取需要强制移除的插件
    pub fn force_remove_plugins(&self) -> Vec<&str> {
        self.entries
            .iter()
            .filter(|e| e.level == BlockLevel::ForceRemove && !e.pattern.contains('*'))
            .map(|e| e.pattern.as_str())
            .collect()
    }

    /// 简单通配符匹配
    fn pattern_matches(&self, pattern: &str, name: &str) -> bool {
        if !pattern.contains('*') {
            return pattern == name;
        }
        // 简单的前缀/后缀通配符
        if let Some(prefix) = pattern.strip_suffix('*') {
            return name.starts_with(prefix);
        }
        if let Some(suffix) = pattern.strip_prefix('*') {
            return name.ends_with(suffix);
        }
        // 中间通配符
        if let Some((prefix, suffix)) = pattern.split_once('*') {
            return name.starts_with(prefix) && name.ends_with(suffix);
        }
        false
    }

    /// 简单版本匹配（支持 ">=" 和 "<" 前缀，精确匹配）
    fn version_matches(&self, constraint: &str, version: &str) -> bool {
        if constraint == "*" {
            return true;
        }
        if let Some(min) = constraint.strip_prefix(">=") {
            return version >= min.trim();
        }
        if let Some(max) = constraint.strip_prefix('<') {
            return version < max.trim();
        }
        constraint == version
    }

    /// 保存到磁盘
    async fn save(&self) {
        if let Ok(json) = serde_json::to_string_pretty(&self.entries) {
            if let Some(parent) = self.storage_path.parent() {
                let _ = tokio::fs::create_dir_all(parent).await;
            }
            let _ = tokio::fs::write(&self.storage_path, json).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_entry(pattern: &str, level: BlockLevel) -> BlocklistEntry {
        BlocklistEntry {
            pattern: pattern.to_string(),
            reason: "test".to_string(),
            level,
            added_at: 0,
            affected_versions: None,
            source: BlockSource::User,
        }
    }

    #[test]
    fn test_check_not_blocked() {
        let bl = Blocklist {
            entries: vec![make_entry("bad-plugin", BlockLevel::Block)],
            exact_blocks: HashSet::from(["bad-plugin".to_string()]),
            storage_path: PathBuf::from("/tmp/test-blocklist.json"),
        };

        let result = bl.check("good-plugin", None);
        assert!(!result.blocked);
        assert!(result.matching_entries.is_empty());
    }

    #[test]
    fn test_check_blocked() {
        let bl = Blocklist {
            entries: vec![make_entry("bad-plugin", BlockLevel::Block)],
            exact_blocks: HashSet::from(["bad-plugin".to_string()]),
            storage_path: PathBuf::from("/tmp/test-blocklist.json"),
        };

        let result = bl.check("bad-plugin", None);
        assert!(result.blocked);
        assert_eq!(result.matching_entries.len(), 1);
    }

    #[test]
    fn test_wildcard_pattern() {
        let bl = Blocklist {
            entries: vec![make_entry("malicious-*", BlockLevel::Block)],
            exact_blocks: HashSet::new(),
            storage_path: PathBuf::from("/tmp/test-blocklist.json"),
        };

        assert!(bl.check("malicious-plugin", None).blocked);
        assert!(bl.check("malicious-other", None).blocked);
        assert!(!bl.check("safe-plugin", None).blocked);
    }

    #[test]
    fn test_warn_level_not_blocked() {
        let bl = Blocklist {
            entries: vec![make_entry("warned-plugin", BlockLevel::Warn)],
            exact_blocks: HashSet::from(["warned-plugin".to_string()]),
            storage_path: PathBuf::from("/tmp/test-blocklist.json"),
        };

        let result = bl.check("warned-plugin", None);
        assert!(!result.blocked); // Warn doesn't block
        assert_eq!(result.matching_entries.len(), 1);
        assert_eq!(result.max_level, Some(BlockLevel::Warn));
    }

    #[test]
    fn test_version_matches() {
        let bl = Blocklist {
            entries: vec![],
            exact_blocks: HashSet::new(),
            storage_path: PathBuf::from("/tmp/test"),
        };

        assert!(bl.version_matches("*", "1.0.0"));
        assert!(bl.version_matches("1.0.0", "1.0.0"));
        assert!(!bl.version_matches("1.0.0", "2.0.0"));
        assert!(bl.version_matches(">=1.0.0", "1.0.0"));
        assert!(bl.version_matches(">=1.0.0", "2.0.0"));
        assert!(!bl.version_matches("<1.0.0", "1.0.0"));
    }
}
