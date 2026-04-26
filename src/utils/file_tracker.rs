use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// 文件变更记录
#[derive(Debug, Clone)]
pub struct FileChange {
    /// 文件路径
    pub path: PathBuf,
    /// 变更前的内容（新建文件为 None）
    pub before: Option<String>,
    /// 变更后的内容
    pub after: String,
    /// 变更类型
    pub change_type: ChangeType,
    /// 变更时间戳
    pub timestamp: std::time::SystemTime,
}

/// 变更类型
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeType {
    /// 新建文件
    Created,
    /// 修改文件
    Modified,
    /// 覆写文件
    Overwritten,
}

/// 文件变更追踪器
///
/// 记录会话中所有文件操作的快照，支持：
/// - 变更历史查询
/// - 文件恢复（undo）
/// - 变更摘要生成（用于 commit message）
/// - Diff 计算
#[derive(Clone)]
pub struct FileTracker {
    /// 变更历史（按时间顺序）
    changes: Arc<Mutex<Vec<FileChange>>>,
    /// 每个文件的原始内容（首次变更前的快照）
    originals: Arc<Mutex<HashMap<PathBuf, String>>>,
}

impl FileTracker {
    pub fn new() -> Self {
        Self {
            changes: Arc::new(Mutex::new(Vec::new())),
            originals: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// 记录文件变更
    ///
    /// `before`: 变更前的内容（新建为 None）
    /// `after`: 变更后的内容
    pub fn record_change(&self, path: &Path, before: Option<&str>, after: &str, change_type: ChangeType) {
        // 保存原始内容（只保存首次出现的版本）
        if let Some(before_content) = before {
            let mut originals = self.originals.lock().unwrap();
            originals.entry(path.to_path_buf())
                .or_insert_with(|| before_content.to_string());
        }

        let change = FileChange {
            path: path.to_path_buf(),
            before: before.map(String::from),
            after: after.to_string(),
            change_type,
            timestamp: std::time::SystemTime::now(),
        };

        self.changes.lock().unwrap().push(change);
    }

    /// 获取指定文件的所有变更历史
    pub fn file_history(&self, path: &Path) -> Vec<FileChange> {
        self.changes.lock().unwrap()
            .iter()
            .filter(|c| c.path == path)
            .cloned()
            .collect()
    }

    /// 获取指定文件的原始内容（首次变更前）
    pub fn original_content(&self, path: &Path) -> Option<String> {
        self.originals.lock().unwrap().get(path).cloned()
    }

    /// 恢复文件到变更前状态
    ///
    /// 恢复到最近一次变更的 `before` 状态。
    /// 返回恢复后的内容，或 None 如果无变更记录。
    pub fn undo_last_change(&self, path: &Path) -> Option<String> {
        let mut changes = self.changes.lock().unwrap();

        // 找到该文件的最后一个变更
        if let Some(pos) = changes.iter().rposition(|c| c.path == path) {
            let change = changes.remove(pos);
            change.before
        } else {
            None
        }
    }

    /// 恢复文件到原始状态（所有变更前）
    pub fn restore_original(&self, path: &Path) -> Option<String> {
        self.originals.lock().unwrap().get(path).cloned()
    }

    /// 获取所有变更过的文件路径
    pub fn changed_files(&self) -> Vec<PathBuf> {
        let changes = self.changes.lock().unwrap();
        let mut paths: Vec<PathBuf> = changes.iter()
            .map(|c| c.path.clone())
            .collect();
        paths.sort();
        paths.dedup();
        paths
    }

    /// 生成变更摘要（用于 commit message）
    ///
    /// 返回格式：
    /// - Created: path/to/file.rs
    /// - Modified: path/to/other.rs (3 changes)
    pub fn change_summary(&self) -> String {
        let changes = self.changes.lock().unwrap();

        // 按文件分组统计
        let mut file_stats: HashMap<&Path, (ChangeType, usize)> = HashMap::new();
        for change in changes.iter() {
            let entry = file_stats.entry(&change.path)
                .or_insert((change.change_type.clone(), 0));
            entry.1 += 1;
        }

        let mut lines: Vec<String> = Vec::new();
        let mut sorted: Vec<_> = file_stats.iter().collect();
        sorted.sort_by_key(|(path, _)| path.to_string_lossy().to_string());

        for (path, (change_type, count)) in sorted {
            let type_str = match change_type {
                ChangeType::Created => "Created",
                ChangeType::Modified => "Modified",
                ChangeType::Overwritten => "Overwritten",
            };
            if *count > 1 {
                lines.push(format!("- {}: {} ({} changes)", type_str, path.display(), count));
            } else {
                lines.push(format!("- {}: {}", type_str, path.display()));
            }
        }

        lines.join("\n")
    }

    /// 计算文件的 unified diff（当前内容 vs 原始内容）
    pub fn compute_diff(&self, path: &Path) -> Option<String> {
        let original = self.originals.lock().unwrap().get(path)?.clone();

        // 获取最新的 after 内容
        let changes = self.changes.lock().unwrap();
        let latest = changes.iter()
            .filter(|c| c.path == path)
            .last()?
            .after.clone();

        if original == latest {
            return None; // 无变化
        }

        Some(simple_unified_diff(&original, &latest, &path.to_string_lossy()))
    }

    /// 总变更数
    pub fn change_count(&self) -> usize {
        self.changes.lock().unwrap().len()
    }

    /// 清空所有记录
    pub fn clear(&self) {
        self.changes.lock().unwrap().clear();
        self.originals.lock().unwrap().clear();
    }
}

/// 生成简单的 unified diff
fn simple_unified_diff(old: &str, new: &str, filename: &str) -> String {
    let old_lines: Vec<&str> = old.lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();

    let mut result = String::new();
    result.push_str(&format!("--- a/{}\n", filename));
    result.push_str(&format!("+++ b/{}\n", filename));

    // 简单逐行对比（非最优但足够用）
    let max_len = old_lines.len().max(new_lines.len());
    let mut hunk_start = None;
    let mut hunk_lines: Vec<String> = Vec::new();

    for i in 0..max_len {
        let old_line = old_lines.get(i).copied();
        let new_line = new_lines.get(i).copied();

        match (old_line, new_line) {
            (Some(o), Some(n)) if o == n => {
                // 相同行 — 如果在 hunk 中，添加上下文
                if hunk_start.is_some() {
                    hunk_lines.push(format!(" {}", o));
                }
            }
            (Some(o), Some(n)) => {
                if hunk_start.is_none() {
                    hunk_start = Some(i);
                }
                hunk_lines.push(format!("-{}", o));
                hunk_lines.push(format!("+{}", n));
            }
            (Some(o), None) => {
                if hunk_start.is_none() {
                    hunk_start = Some(i);
                }
                hunk_lines.push(format!("-{}", o));
            }
            (None, Some(n)) => {
                if hunk_start.is_none() {
                    hunk_start = Some(i);
                }
                hunk_lines.push(format!("+{}", n));
            }
            (None, None) => {}
        }
    }

    if let Some(start) = hunk_start {
        result.push_str(&format!(
            "@@ -{},{} +{},{} @@\n",
            start + 1, old_lines.len(), start + 1, new_lines.len()
        ));
        for line in &hunk_lines {
            result.push_str(line);
            result.push('\n');
        }
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_record_and_query() {
        let tracker = FileTracker::new();
        let path = Path::new("/tmp/test.rs");

        tracker.record_change(path, Some("old"), "new", ChangeType::Modified);

        let history = tracker.file_history(path);
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].before.as_deref(), Some("old"));
        assert_eq!(history[0].after, "new");
    }

    #[test]
    fn test_original_preserved() {
        let tracker = FileTracker::new();
        let path = Path::new("/tmp/test.rs");

        tracker.record_change(path, Some("v1"), "v2", ChangeType::Modified);
        tracker.record_change(path, Some("v2"), "v3", ChangeType::Modified);

        // 原始内容应该是第一次记录的 before
        assert_eq!(tracker.original_content(path).as_deref(), Some("v1"));
    }

    #[test]
    fn test_undo() {
        let tracker = FileTracker::new();
        let path = Path::new("/tmp/test.rs");

        tracker.record_change(path, Some("v1"), "v2", ChangeType::Modified);
        tracker.record_change(path, Some("v2"), "v3", ChangeType::Modified);

        // undo 应该返回最后一次变更的 before
        let restored = tracker.undo_last_change(path);
        assert_eq!(restored.as_deref(), Some("v2"));

        // 再次 undo
        let restored = tracker.undo_last_change(path);
        assert_eq!(restored.as_deref(), Some("v1"));

        // 无更多变更
        assert!(tracker.undo_last_change(path).is_none());
    }

    #[test]
    fn test_created_file_undo() {
        let tracker = FileTracker::new();
        let path = Path::new("/tmp/new.rs");

        tracker.record_change(path, None, "content", ChangeType::Created);

        // undo 新建文件应返回 None（表示应删除文件）
        let restored = tracker.undo_last_change(path);
        assert!(restored.is_none());
    }

    #[test]
    fn test_changed_files() {
        let tracker = FileTracker::new();
        tracker.record_change(Path::new("/a.rs"), None, "a", ChangeType::Created);
        tracker.record_change(Path::new("/b.rs"), Some("x"), "y", ChangeType::Modified);
        tracker.record_change(Path::new("/a.rs"), Some("a"), "a2", ChangeType::Modified);

        let files = tracker.changed_files();
        assert_eq!(files.len(), 2);
    }

    #[test]
    fn test_change_summary() {
        let tracker = FileTracker::new();
        tracker.record_change(Path::new("/src/main.rs"), None, "fn main()", ChangeType::Created);
        tracker.record_change(Path::new("/src/lib.rs"), Some("old"), "new", ChangeType::Modified);

        let summary = tracker.change_summary();
        assert!(summary.contains("Created"));
        assert!(summary.contains("Modified"));
        assert!(summary.contains("main.rs"));
        assert!(summary.contains("lib.rs"));
    }

    #[test]
    fn test_compute_diff() {
        let tracker = FileTracker::new();
        let path = Path::new("/test.rs");
        tracker.record_change(path, Some("line1\nline2\nline3"), "line1\nchanged\nline3", ChangeType::Modified);

        let diff = tracker.compute_diff(path).unwrap();
        assert!(diff.contains("--- a/"));
        assert!(diff.contains("+++ b/"));
        assert!(diff.contains("-line2"));
        assert!(diff.contains("+changed"));
    }

    #[test]
    fn test_compute_diff_no_change() {
        let tracker = FileTracker::new();
        let path = Path::new("/test.rs");
        tracker.record_change(path, Some("same"), "same", ChangeType::Modified);

        assert!(tracker.compute_diff(path).is_none());
    }

    #[test]
    fn test_clear() {
        let tracker = FileTracker::new();
        tracker.record_change(Path::new("/a"), None, "x", ChangeType::Created);
        assert_eq!(tracker.change_count(), 1);

        tracker.clear();
        assert_eq!(tracker.change_count(), 0);
        assert!(tracker.changed_files().is_empty());
    }

    #[test]
    fn test_simple_diff_added_lines() {
        let diff = simple_unified_diff("a\nb", "a\nb\nc", "test.rs");
        assert!(diff.contains("+c"));
    }

    #[test]
    fn test_simple_diff_removed_lines() {
        let diff = simple_unified_diff("a\nb\nc", "a\nb", "test.rs");
        assert!(diff.contains("-c"));
    }
}
