use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// 文件快照记录
#[derive(Debug, Clone)]
pub struct FileSnapshot {
    /// 文件内容
    pub content: String,
    /// 内容 hash（用于过期检测）
    pub content_hash: u64,
    /// 记录时间
    pub timestamp: Instant,
    /// 操作类型
    pub operation: FileOperation,
}

/// 文件操作类型
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileOperation {
    /// 读取
    Read,
    /// 写入（新建）
    Write,
    /// 编辑（修改）
    Edit,
}

/// 文件历史跟踪器
///
/// 跟踪每次 read/write/edit 的内容快照，支持：
/// - 撤销能力：恢复文件到先前状态
/// - 过期检测：检查文件是否被外部修改
/// - 变更摘要生成
pub struct FileHistory {
    snapshots: HashMap<PathBuf, Vec<FileSnapshot>>,
    /// 每个文件最多保存的快照数
    max_snapshots_per_file: usize,
}

impl FileHistory {
    pub fn new() -> Self {
        Self {
            snapshots: HashMap::new(),
            max_snapshots_per_file: 20,
        }
    }

    /// 计算内容 hash（快速比较用，非加密用途）
    pub fn content_hash(content: &str) -> u64 {
        // FNV-1a hash
        let mut hash: u64 = 0xcbf29ce484222325;
        for byte in content.as_bytes() {
            hash ^= *byte as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
        hash
    }

    /// 保存快照
    pub fn save_snapshot(&mut self, path: PathBuf, content: String, operation: FileOperation) {
        let hash = Self::content_hash(&content);
        let snapshot = FileSnapshot {
            content,
            content_hash: hash,
            timestamp: Instant::now(),
            operation,
        };

        let snapshots = self.snapshots.entry(path).or_default();
        snapshots.push(snapshot);

        // 限制快照数量
        if snapshots.len() > self.max_snapshots_per_file {
            snapshots.remove(0);
        }
    }

    /// 获取最新快照
    pub fn get_latest(&self, path: &Path) -> Option<&FileSnapshot> {
        self.snapshots.get(path).and_then(|v| v.last())
    }

    /// 弹出最新快照（用于撤销）
    pub fn pop_snapshot(&mut self, path: &Path) -> Option<FileSnapshot> {
        self.snapshots.get_mut(path).and_then(|v| v.pop())
    }

    /// 获取文件的最新内容 hash
    pub fn latest_hash(&self, path: &Path) -> Option<u64> {
        self.get_latest(path).map(|s| s.content_hash)
    }

    /// 检查文件是否被外部修改（过期检测）
    ///
    /// 比较当前文件内容的 hash 与最后一次记录的 hash。
    /// 返回 true 表示文件已被外部修改。
    pub fn is_stale(&self, path: &Path, current_content: &str) -> bool {
        if let Some(last_hash) = self.latest_hash(path) {
            let current_hash = Self::content_hash(current_content);
            last_hash != current_hash
        } else {
            false // 没有记录则不视为过期
        }
    }

    /// 获取文件的所有快照
    pub fn get_history(&self, path: &Path) -> Option<&[FileSnapshot]> {
        self.snapshots.get(path).map(|v| v.as_slice())
    }

    /// 获取文件的快照数量
    pub fn snapshot_count(&self, path: &Path) -> usize {
        self.snapshots.get(path).map_or(0, |v| v.len())
    }

    /// 生成变更摘要（用于 commit message）
    pub fn change_summary(&self) -> Vec<ChangeSummary> {
        let mut summaries = Vec::new();

        for (path, snapshots) in &self.snapshots {
            let writes = snapshots
                .iter()
                .filter(|s| matches!(s.operation, FileOperation::Write))
                .count();
            let edits = snapshots
                .iter()
                .filter(|s| matches!(s.operation, FileOperation::Edit))
                .count();

            if writes > 0 || edits > 0 {
                summaries.push(ChangeSummary {
                    path: path.clone(),
                    writes,
                    edits,
                    is_new: snapshots
                        .first()
                        .map_or(false, |s| matches!(s.operation, FileOperation::Write)),
                });
            }
        }

        summaries.sort_by(|a, b| a.path.cmp(&b.path));
        summaries
    }

    /// 跟踪的文件数量
    pub fn tracked_files(&self) -> usize {
        self.snapshots.len()
    }

    /// 清除指定文件的所有快照
    pub fn clear_file(&mut self, path: &Path) {
        self.snapshots.remove(path);
    }

    /// 清除所有快照
    pub fn clear_all(&mut self) {
        self.snapshots.clear();
    }
}

impl Default for FileHistory {
    fn default() -> Self {
        Self::new()
    }
}

/// 文件变更摘要
#[derive(Debug, Clone)]
pub struct ChangeSummary {
    pub path: PathBuf,
    pub writes: usize,
    pub edits: usize,
    pub is_new: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_save_and_get_latest() {
        let mut history = FileHistory::new();
        let path = PathBuf::from("/tmp/test.rs");

        history.save_snapshot(path.clone(), "v1".to_string(), FileOperation::Write);
        history.save_snapshot(path.clone(), "v2".to_string(), FileOperation::Edit);

        let latest = history.get_latest(&path).unwrap();
        assert_eq!(latest.content, "v2");
        assert_eq!(latest.operation, FileOperation::Edit);
    }

    #[test]
    fn test_pop_snapshot() {
        let mut history = FileHistory::new();
        let path = PathBuf::from("/tmp/test.rs");

        history.save_snapshot(path.clone(), "v1".to_string(), FileOperation::Write);
        history.save_snapshot(path.clone(), "v2".to_string(), FileOperation::Edit);

        let popped = history.pop_snapshot(&path).unwrap();
        assert_eq!(popped.content, "v2");

        let latest = history.get_latest(&path).unwrap();
        assert_eq!(latest.content, "v1");
    }

    #[test]
    fn test_content_hash() {
        let h1 = FileHistory::content_hash("hello");
        let h2 = FileHistory::content_hash("hello");
        let h3 = FileHistory::content_hash("world");

        assert_eq!(h1, h2);
        assert_ne!(h1, h3);
    }

    #[test]
    fn test_is_stale() {
        let mut history = FileHistory::new();
        let path = PathBuf::from("/tmp/test.rs");

        history.save_snapshot(path.clone(), "original".to_string(), FileOperation::Read);

        assert!(!history.is_stale(&path, "original"));
        assert!(history.is_stale(&path, "modified"));
    }

    #[test]
    fn test_is_stale_no_history() {
        let history = FileHistory::new();
        let path = PathBuf::from("/tmp/unknown.rs");

        // 无记录时不视为过期
        assert!(!history.is_stale(&path, "anything"));
    }

    #[test]
    fn test_snapshot_count() {
        let mut history = FileHistory::new();
        let path = PathBuf::from("/tmp/test.rs");

        assert_eq!(history.snapshot_count(&path), 0);

        history.save_snapshot(path.clone(), "v1".to_string(), FileOperation::Write);
        assert_eq!(history.snapshot_count(&path), 1);

        history.save_snapshot(path.clone(), "v2".to_string(), FileOperation::Edit);
        assert_eq!(history.snapshot_count(&path), 2);
    }

    #[test]
    fn test_max_snapshots() {
        let mut history = FileHistory::new();
        history.max_snapshots_per_file = 3;
        let path = PathBuf::from("/tmp/test.rs");

        for i in 0..5 {
            history.save_snapshot(
                path.clone(),
                format!("v{}", i),
                FileOperation::Edit,
            );
        }

        assert_eq!(history.snapshot_count(&path), 3);
        // 最旧的应该被删除
        let latest = history.get_latest(&path).unwrap();
        assert_eq!(latest.content, "v4");
    }

    #[test]
    fn test_change_summary() {
        let mut history = FileHistory::new();

        history.save_snapshot(
            PathBuf::from("/tmp/new.rs"),
            "content".to_string(),
            FileOperation::Write,
        );
        history.save_snapshot(
            PathBuf::from("/tmp/new.rs"),
            "content2".to_string(),
            FileOperation::Edit,
        );
        history.save_snapshot(
            PathBuf::from("/tmp/existing.rs"),
            "old".to_string(),
            FileOperation::Edit,
        );

        let summaries = history.change_summary();
        assert_eq!(summaries.len(), 2);

        let new_file = summaries.iter().find(|s| s.path.ends_with("new.rs")).unwrap();
        assert!(new_file.is_new);
        assert_eq!(new_file.writes, 1);
        assert_eq!(new_file.edits, 1);

        let existing = summaries.iter().find(|s| s.path.ends_with("existing.rs")).unwrap();
        assert!(!existing.is_new);
        assert_eq!(existing.edits, 1);
    }

    #[test]
    fn test_clear_file() {
        let mut history = FileHistory::new();
        let path = PathBuf::from("/tmp/test.rs");

        history.save_snapshot(path.clone(), "v1".to_string(), FileOperation::Write);
        assert_eq!(history.tracked_files(), 1);

        history.clear_file(&path);
        assert_eq!(history.tracked_files(), 0);
        assert!(history.get_latest(&path).is_none());
    }

    #[test]
    fn test_clear_all() {
        let mut history = FileHistory::new();

        history.save_snapshot(PathBuf::from("/a"), "a".to_string(), FileOperation::Write);
        history.save_snapshot(PathBuf::from("/b"), "b".to_string(), FileOperation::Write);
        assert_eq!(history.tracked_files(), 2);

        history.clear_all();
        assert_eq!(history.tracked_files(), 0);
    }

    #[test]
    fn test_get_history() {
        let mut history = FileHistory::new();
        let path = PathBuf::from("/tmp/test.rs");

        history.save_snapshot(path.clone(), "v1".to_string(), FileOperation::Write);
        history.save_snapshot(path.clone(), "v2".to_string(), FileOperation::Edit);

        let all = history.get_history(&path).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].content, "v1");
        assert_eq!(all[1].content, "v2");
    }

    #[test]
    fn test_default() {
        let history = FileHistory::default();
        assert_eq!(history.tracked_files(), 0);
        assert_eq!(history.max_snapshots_per_file, 20);
    }
}
