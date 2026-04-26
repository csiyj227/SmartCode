//! 会话记忆管理器
//!
//! 负责记忆条目的 CRUD 操作、持久化和搜索。

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tracing;

/// 记忆条目
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryEntry {
    /// 唯一标识
    pub id: String,
    /// 记忆名称
    pub name: String,
    /// 记忆内容
    pub content: String,
    /// 记忆类型
    pub memory_type: MemoryType,
    /// 创建时间 (ISO 8601)
    pub created_at: String,
    /// 相关度评分 (0.0-1.0)
    pub relevance_score: f64,
}

/// 记忆类型
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum MemoryType {
    /// 用户定义的记忆
    User,
    /// 反馈记忆
    Feedback,
    /// 项目级记忆
    Project,
    /// 参考资料
    Reference,
}

impl std::fmt::Display for MemoryType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MemoryType::User => write!(f, "user"),
            MemoryType::Feedback => write!(f, "feedback"),
            MemoryType::Project => write!(f, "project"),
            MemoryType::Reference => write!(f, "reference"),
        }
    }
}

/// 记忆存储文件名
const MEMORY_FILE: &str = "memories.json";

/// 会话记忆管理器
pub struct SessionMemoryManager {
    /// 记忆存储目录
    memory_dir: PathBuf,
    /// 内存中的记忆条目
    entries: Vec<MemoryEntry>,
}

impl SessionMemoryManager {
    /// 创建新的记忆管理器
    pub fn new(memory_dir: PathBuf) -> Self {
        Self {
            memory_dir,
            entries: Vec::new(),
        }
    }

    /// 从磁盘加载记忆
    pub async fn load(&mut self) -> anyhow::Result<()> {
        let path = self.memory_dir.join(MEMORY_FILE);
        if !path.exists() {
            tracing::debug!(path = %path.display(), "记忆文件不存在，跳过加载");
            return Ok(());
        }

        let content = tokio::fs::read_to_string(&path).await?;
        self.entries = serde_json::from_str(&content)?;
        tracing::info!(count = self.entries.len(), "已加载记忆条目");
        Ok(())
    }

    /// 保存记忆条目
    pub async fn save_entry(&mut self, entry: MemoryEntry) -> anyhow::Result<()> {
        // 检查是否存在同 ID 的条目，若存在则更新
        if let Some(existing) = self.entries.iter_mut().find(|e| e.id == entry.id) {
            *existing = entry;
        } else {
            self.entries.push(entry);
        }

        self.persist().await
    }

    /// 移除记忆条目
    pub async fn remove_entry(&mut self, id: &str) -> anyhow::Result<bool> {
        let original_len = self.entries.len();
        self.entries.retain(|e| e.id != id);

        if self.entries.len() < original_len {
            self.persist().await?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// 搜索记忆（简单关键词匹配）
    pub fn search(&self, query: &str) -> Vec<&MemoryEntry> {
        let query_lower = query.to_lowercase();
        let keywords: Vec<&str> = query_lower.split_whitespace().collect();

        self.entries
            .iter()
            .filter(|entry| {
                let name_lower = entry.name.to_lowercase();
                let content_lower = entry.content.to_lowercase();
                keywords
                    .iter()
                    .any(|kw| name_lower.contains(kw) || content_lower.contains(kw))
            })
            .collect()
    }

    /// 获取与上下文最相关的记忆
    ///
    /// 使用简单的关键词重叠度评分。
    pub fn get_relevant(&self, context: &str, max: usize) -> Vec<&MemoryEntry> {
        let context_lower = context.to_lowercase();
        let context_words: std::collections::HashSet<&str> =
            context_lower.split_whitespace().collect();

        let mut scored: Vec<(&MemoryEntry, f64)> = self
            .entries
            .iter()
            .map(|entry| {
                let entry_words: std::collections::HashSet<String> = entry
                    .content
                    .to_lowercase()
                    .split_whitespace()
                    .map(|s| s.to_string())
                    .collect();
                let overlap = context_words
                    .iter()
                    .filter(|w| entry_words.contains(**w))
                    .count();
                let score = if entry_words.is_empty() {
                    0.0
                } else {
                    overlap as f64 / entry_words.len() as f64
                };
                (entry, score + entry.relevance_score * 0.3)
            })
            .collect();

        scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        scored.into_iter().take(max).map(|(e, _)| e).collect()
    }

    /// 获取所有记忆条目
    pub fn entries(&self) -> &[MemoryEntry] {
        &self.entries
    }

    /// 记忆条目数
    pub fn entry_count(&self) -> usize {
        self.entries.len()
    }

    /// 持久化到磁盘
    async fn persist(&self) -> anyhow::Result<()> {
        tokio::fs::create_dir_all(&self.memory_dir).await?;
        let path = self.memory_dir.join(MEMORY_FILE);
        let content = serde_json::to_string_pretty(&self.entries)?;
        tokio::fs::write(&path, content).await?;
        tracing::debug!(path = %path.display(), count = self.entries.len(), "记忆已保存");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_entry(id: &str, name: &str, content: &str) -> MemoryEntry {
        MemoryEntry {
            id: id.to_string(),
            name: name.to_string(),
            content: content.to_string(),
            memory_type: MemoryType::User,
            created_at: "2025-01-01T00:00:00Z".to_string(),
            relevance_score: 0.5,
        }
    }

    #[test]
    fn test_new_manager() {
        let manager = SessionMemoryManager::new(PathBuf::from("/tmp/test_memories"));
        assert_eq!(manager.entry_count(), 0);
        assert!(manager.entries().is_empty());
    }

    #[test]
    fn test_search() {
        let mut manager = SessionMemoryManager::new(PathBuf::from("/tmp"));
        manager.entries = vec![
            make_entry("1", "Rust preferences", "use async-trait for async traits"),
            make_entry("2", "Editor setup", "use vim with rust-analyzer"),
            make_entry("3", "Git workflow", "always rebase before merge"),
        ];

        let results = manager.search("rust");
        assert_eq!(results.len(), 2);

        let results = manager.search("git rebase");
        assert_eq!(results.len(), 1);

        let results = manager.search("nonexistent");
        assert!(results.is_empty());
    }

    #[test]
    fn test_get_relevant() {
        let mut manager = SessionMemoryManager::new(PathBuf::from("/tmp"));
        manager.entries = vec![
            make_entry("1", "Rust", "use async trait for async programming"),
            make_entry("2", "Python", "use virtualenv for python projects"),
            make_entry("3", "Rust async", "tokio is the best async runtime for rust"),
        ];

        let relevant = manager.get_relevant("async rust programming", 2);
        assert_eq!(relevant.len(), 2);
    }

    #[tokio::test]
    async fn test_save_and_remove() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SessionMemoryManager::new(dir.path().to_path_buf());

        let entry = make_entry("test1", "Test", "test content");
        manager.save_entry(entry).await.unwrap();
        assert_eq!(manager.entry_count(), 1);

        // 更新同 ID 条目
        let updated = make_entry("test1", "Updated", "new content");
        manager.save_entry(updated).await.unwrap();
        assert_eq!(manager.entry_count(), 1);
        assert_eq!(manager.entries()[0].name, "Updated");

        // 移除
        let removed = manager.remove_entry("test1").await.unwrap();
        assert!(removed);
        assert_eq!(manager.entry_count(), 0);

        // 移除不存在的条目
        let removed = manager.remove_entry("nonexistent").await.unwrap();
        assert!(!removed);
    }

    #[tokio::test]
    async fn test_load_persist_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_path_buf();

        // 写入
        {
            let mut manager = SessionMemoryManager::new(path.clone());
            manager
                .save_entry(make_entry("1", "Test", "content"))
                .await
                .unwrap();
        }

        // 读取
        {
            let mut manager = SessionMemoryManager::new(path);
            manager.load().await.unwrap();
            assert_eq!(manager.entry_count(), 1);
            assert_eq!(manager.entries()[0].id, "1");
        }
    }

    #[test]
    fn test_memory_type_display() {
        assert_eq!(MemoryType::User.to_string(), "user");
        assert_eq!(MemoryType::Feedback.to_string(), "feedback");
        assert_eq!(MemoryType::Project.to_string(), "project");
        assert_eq!(MemoryType::Reference.to_string(), "reference");
    }
}
