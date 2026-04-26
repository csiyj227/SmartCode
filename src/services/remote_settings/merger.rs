//! 配置合并器
//!
//! 将远程配置与本地配置合并，处理冲突。
//!
//! 对标 CC: `services/remoteManagedSettings/merger.ts`

use std::collections::HashMap;

use super::{RemoteSetting, SettingSource};

/// 合并策略
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeStrategy {
    /// 远程优先
    RemoteWins,
    /// 本地优先
    LocalWins,
    /// 版本号高者优先
    HigherVersionWins,
}

/// 合并结果
#[derive(Debug)]
pub struct MergeResult {
    /// 合并后的配置
    pub merged: Vec<RemoteSetting>,
    /// 冲突数量
    pub conflicts: usize,
    /// 新增配置数
    pub added: usize,
    /// 更新配置数
    pub updated: usize,
}

/// 配置合并器
pub struct SettingsMerger {
    strategy: MergeStrategy,
}

impl SettingsMerger {
    pub fn new(strategy: MergeStrategy) -> Self {
        Self { strategy }
    }

    /// 合并远程配置到本地
    pub fn merge(
        &self,
        local: &HashMap<String, RemoteSetting>,
        remote: &[RemoteSetting],
    ) -> MergeResult {
        let mut merged = Vec::new();
        let mut conflicts = 0;
        let mut added = 0;
        let mut updated = 0;

        for r in remote {
            if let Some(l) = local.get(&r.key) {
                if l.source == SettingSource::Override {
                    // 本地 Override 永远保留
                    merged.push(l.clone());
                    conflicts += 1;
                    continue;
                }

                let use_remote = match self.strategy {
                    MergeStrategy::RemoteWins => true,
                    MergeStrategy::LocalWins => false,
                    MergeStrategy::HigherVersionWins => r.version > l.version,
                };

                if use_remote {
                    merged.push(r.clone());
                    updated += 1;
                } else {
                    merged.push(l.clone());
                }
            } else {
                merged.push(r.clone());
                added += 1;
            }
        }

        // 保留仅在本地存在的配置
        for (key, setting) in local {
            if !remote.iter().any(|r| r.key == *key) {
                merged.push(setting.clone());
            }
        }

        MergeResult {
            merged,
            conflicts,
            added,
            updated,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn local_setting(key: &str, val: &str, version: u64) -> RemoteSetting {
        RemoteSetting {
            key: key.to_string(),
            value: json!(val),
            source: SettingSource::Local,
            version,
            updated_at: String::new(),
        }
    }

    fn remote_setting(key: &str, val: &str, version: u64) -> RemoteSetting {
        RemoteSetting {
            key: key.to_string(),
            value: json!(val),
            source: SettingSource::Remote,
            version,
            updated_at: String::new(),
        }
    }

    #[test]
    fn test_remote_wins() {
        let merger = SettingsMerger::new(MergeStrategy::RemoteWins);
        let mut local = HashMap::new();
        local.insert("k".to_string(), local_setting("k", "local", 1));

        let remote = vec![remote_setting("k", "remote", 1)];
        let result = merger.merge(&local, &remote);
        assert_eq!(result.updated, 1);
        assert_eq!(result.merged[0].value, json!("remote"));
    }

    #[test]
    fn test_local_wins() {
        let merger = SettingsMerger::new(MergeStrategy::LocalWins);
        let mut local = HashMap::new();
        local.insert("k".to_string(), local_setting("k", "local", 1));

        let remote = vec![remote_setting("k", "remote", 2)];
        let result = merger.merge(&local, &remote);
        assert_eq!(result.updated, 0);
        assert_eq!(result.merged[0].value, json!("local"));
    }

    #[test]
    fn test_higher_version_wins() {
        let merger = SettingsMerger::new(MergeStrategy::HigherVersionWins);
        let mut local = HashMap::new();
        local.insert("k".to_string(), local_setting("k", "old", 1));

        let remote = vec![remote_setting("k", "new", 2)];
        let result = merger.merge(&local, &remote);
        assert_eq!(result.updated, 1);
        assert_eq!(result.merged[0].value, json!("new"));
    }

    #[test]
    fn test_new_key_added() {
        let merger = SettingsMerger::new(MergeStrategy::RemoteWins);
        let local = HashMap::new();
        let remote = vec![remote_setting("new_key", "val", 1)];
        let result = merger.merge(&local, &remote);
        assert_eq!(result.added, 1);
    }
}
