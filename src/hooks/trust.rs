use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::PathBuf;

/// Hook 信任条目
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrustEntry {
    /// 是否已批准
    pub approved: bool,
    /// 批准时间
    pub approved_at: String,
    /// Hook 内容的 hash（用于检测修改）
    pub hook_hash: String,
}

/// Hook 信任存储
///
/// 管理项目级 hook 的信任状态。
/// 用户级 hook（~/.config/smart-code/）自动信任，
/// 项目级 hook（.smart-code/hooks/）需要用户明确批准。
pub struct TrustStore {
    /// 信任数据存储路径
    store_path: PathBuf,
    /// 信任条目（key 为 hook 来源路径的 hash）
    entries: HashMap<String, TrustEntry>,
}

impl TrustStore {
    /// 创建信任存储，从默认路径加载
    pub fn new() -> Self {
        let store_path = dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("smart-code")
            .join("hook_trust.json");

        let mut store = Self {
            store_path,
            entries: HashMap::new(),
        };
        store.load();
        store
    }

    /// 从指定路径创建（用于测试）
    pub fn with_path(path: PathBuf) -> Self {
        let mut store = Self {
            store_path: path,
            entries: HashMap::new(),
        };
        store.load();
        store
    }

    /// 检查指定来源的 hook 是否受信任
    ///
    /// - `source`: hook 来源路径
    /// - `hook_content`: hook 当前内容（用于检测篡改）
    pub fn is_trusted(&self, source: &str, hook_content: &str) -> bool {
        // 用户级 hook 自动信任
        if Self::is_user_level(source) {
            return true;
        }

        let key = Self::hash_source(source);
        let current_hash = Self::hash_content(hook_content);

        match self.entries.get(&key) {
            Some(entry) => {
                // 已批准且内容未被修改
                entry.approved && entry.hook_hash == current_hash
            }
            None => false,
        }
    }

    /// 批准指定来源的 hook
    pub fn approve(&mut self, source: &str, hook_content: &str) {
        let key = Self::hash_source(source);
        let entry = TrustEntry {
            approved: true,
            approved_at: chrono::Utc::now().to_rfc3339(),
            hook_hash: Self::hash_content(hook_content),
        };
        self.entries.insert(key, entry);
        self.save();
    }

    /// 撤销指定来源 hook 的信任
    pub fn revoke(&mut self, source: &str) {
        let key = Self::hash_source(source);
        self.entries.remove(&key);
        self.save();
    }

    /// 判断是否为用户级 hook（自动信任）
    fn is_user_level(source: &str) -> bool {
        if let Some(config_dir) = dirs::config_dir() {
            let user_hook_dir = config_dir.join("smart-code");
            source.starts_with(&user_hook_dir.to_string_lossy().to_string())
        } else {
            false
        }
    }

    /// 计算来源路径的 hash（作为存储 key）
    fn hash_source(source: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update(source.as_bytes());
        format!("{:x}", hasher.finalize())
    }

    /// 计算 hook 内容的 hash（用于检测篡改）
    fn hash_content(content: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update(content.as_bytes());
        format!("{:x}", hasher.finalize())
    }

    /// 从磁盘加载信任数据
    fn load(&mut self) {
        if let Ok(data) = std::fs::read_to_string(&self.store_path) {
            if let Ok(entries) = serde_json::from_str(&data) {
                self.entries = entries;
            }
        }
    }

    /// 保存信任数据到磁盘
    fn save(&self) {
        if let Some(parent) = self.store_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(&self.entries) {
            let _ = std::fs::write(&self.store_path, json);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn test_store() -> (TrustStore, TempDir) {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("hook_trust.json");
        let store = TrustStore::with_path(path);
        (store, dir)
    }

    #[test]
    fn test_hash_source_deterministic() {
        let h1 = TrustStore::hash_source("my/hook/path");
        let h2 = TrustStore::hash_source("my/hook/path");
        assert_eq!(h1, h2);
        assert_eq!(h1.len(), 64); // SHA-256 hex
    }

    #[test]
    fn test_hash_content_deterministic() {
        let h1 = TrustStore::hash_content("echo hello");
        let h2 = TrustStore::hash_content("echo hello");
        assert_eq!(h1, h2);
    }

    #[test]
    fn test_hash_different_inputs() {
        let h1 = TrustStore::hash_source("path_a");
        let h2 = TrustStore::hash_source("path_b");
        assert_ne!(h1, h2);
    }

    #[test]
    fn test_untrusted_by_default() {
        let (store, _dir) = test_store();
        assert!(!store.is_trusted("/project/.smart-code/hooks/pre-commit", "echo test"));
    }

    #[test]
    fn test_approve_and_check() {
        let (mut store, _dir) = test_store();
        let source = "/project/.smart-code/hooks/lint";
        let content = "eslint .";

        store.approve(source, content);
        assert!(store.is_trusted(source, content));
    }

    #[test]
    fn test_content_change_revokes_trust() {
        let (mut store, _dir) = test_store();
        let source = "/project/.smart-code/hooks/check";
        store.approve(source, "original content");
        // Modified content should not be trusted
        assert!(!store.is_trusted(source, "modified content"));
    }

    #[test]
    fn test_revoke_trust() {
        let (mut store, _dir) = test_store();
        let source = "/project/.smart-code/hooks/deploy";
        store.approve(source, "deploy.sh");
        assert!(store.is_trusted(source, "deploy.sh"));

        store.revoke(source);
        assert!(!store.is_trusted(source, "deploy.sh"));
    }

    #[test]
    fn test_persistence_across_loads() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("trust.json");
        let source = "/project/.smart-code/hooks/test";
        let content = "cargo test";

        {
            let mut store = TrustStore::with_path(path.clone());
            store.approve(source, content);
        }
        // Reload from disk
        let store2 = TrustStore::with_path(path);
        assert!(store2.is_trusted(source, content));
    }

    #[test]
    fn test_trust_entry_serde() {
        let entry = TrustEntry {
            approved: true,
            approved_at: "2024-01-01T00:00:00Z".to_string(),
            hook_hash: "abc123".to_string(),
        };
        let json = serde_json::to_string(&entry).unwrap();
        let de: TrustEntry = serde_json::from_str(&json).unwrap();
        assert!(de.approved);
        assert_eq!(de.hook_hash, "abc123");
    }
}
