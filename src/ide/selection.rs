//! IDE 选中文本管理
//!
//! 接收和管理 IDE 发来的文本选中信息，
//! 支持将选中内容注入到用户输入中。
//!
//! 对标 CC: `hooks/useIdeSelection.ts`

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;

/// 选中文本信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IdeSelection {
    /// 文件路径
    pub file_path: String,
    /// 起始行（1-based）
    pub start_line: u32,
    /// 结束行（1-based）
    pub end_line: u32,
    /// 选中的文本内容
    pub text: String,
    /// 编程语言
    pub language: Option<String>,
    /// 选中时间戳
    pub timestamp: u64,
}

impl IdeSelection {
    /// 格式化为 @file:line 引用
    pub fn format_reference(&self) -> String {
        if self.start_line == self.end_line {
            format!("@{}:{}", self.file_path, self.start_line)
        } else {
            format!(
                "@{}:{}-{}",
                self.file_path, self.start_line, self.end_line
            )
        }
    }

    /// 格式化为带代码块的引用
    pub fn format_with_code(&self) -> String {
        let lang = self.language.as_deref().unwrap_or("");
        format!(
            "{}\n```{}\n{}\n```",
            self.format_reference(),
            lang,
            self.text
        )
    }

    /// 行数
    pub fn line_count(&self) -> u32 {
        self.end_line.saturating_sub(self.start_line) + 1
    }

    /// 是否过期（超过 5 分钟）
    pub fn is_stale(&self) -> bool {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        now - self.timestamp / 1000 > 300
    }
}

/// 选中文本管理器
pub struct SelectionManager {
    /// 当前选中（最新的）
    current: Arc<RwLock<Option<IdeSelection>>>,
    /// 历史选中记录
    history: Arc<RwLock<Vec<IdeSelection>>>,
    /// 最大历史记录数
    max_history: usize,
}

impl SelectionManager {
    pub fn new() -> Self {
        Self {
            current: Arc::new(RwLock::new(None)),
            history: Arc::new(RwLock::new(Vec::new())),
            max_history: 20,
        }
    }

    /// 更新当前选中
    pub async fn update(&self, selection: IdeSelection) {
        // 保存到历史
        {
            let mut hist = self.history.write().await;
            hist.push(selection.clone());
            if hist.len() > self.max_history {
                hist.remove(0);
            }
        }
        // 更新当前
        {
            let mut current = self.current.write().await;
            *current = Some(selection);
        }
    }

    /// 获取当前选中
    pub async fn current(&self) -> Option<IdeSelection> {
        self.current.read().await.clone()
    }

    /// 获取并消费当前选中（获取后清除）
    pub async fn take(&self) -> Option<IdeSelection> {
        let mut current = self.current.write().await;
        current.take()
    }

    /// 清除当前选中
    pub async fn clear(&self) {
        let mut current = self.current.write().await;
        *current = None;
    }

    /// 获取选中历史
    pub async fn history(&self) -> Vec<IdeSelection> {
        self.history.read().await.clone()
    }

    /// 获取指定文件的最新选中
    pub async fn latest_for_file(&self, file_path: &str) -> Option<IdeSelection> {
        let hist = self.history.read().await;
        hist.iter()
            .rev()
            .find(|s| s.file_path == file_path)
            .cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_selection(file: &str, start: u32, end: u32) -> IdeSelection {
        IdeSelection {
            file_path: file.to_string(),
            start_line: start,
            end_line: end,
            text: "selected text".to_string(),
            language: Some("rust".to_string()),
            timestamp: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis() as u64,
        }
    }

    #[test]
    fn test_format_reference() {
        let sel = make_selection("src/main.rs", 10, 10);
        assert_eq!(sel.format_reference(), "@src/main.rs:10");

        let sel2 = make_selection("src/main.rs", 10, 20);
        assert_eq!(sel2.format_reference(), "@src/main.rs:10-20");
    }

    #[test]
    fn test_format_with_code() {
        let sel = make_selection("src/main.rs", 10, 20);
        let formatted = sel.format_with_code();
        assert!(formatted.contains("```rust"));
        assert!(formatted.contains("selected text"));
    }

    #[test]
    fn test_line_count() {
        assert_eq!(make_selection("f", 10, 10).line_count(), 1);
        assert_eq!(make_selection("f", 10, 20).line_count(), 11);
    }

    #[tokio::test]
    async fn test_selection_manager() {
        let mgr = SelectionManager::new();
        assert!(mgr.current().await.is_none());

        mgr.update(make_selection("a.rs", 1, 5)).await;
        assert!(mgr.current().await.is_some());

        let taken = mgr.take().await;
        assert!(taken.is_some());
        assert!(mgr.current().await.is_none());
    }

    #[tokio::test]
    async fn test_selection_history() {
        let mgr = SelectionManager::new();
        mgr.update(make_selection("a.rs", 1, 5)).await;
        mgr.update(make_selection("b.rs", 10, 20)).await;

        let hist = mgr.history().await;
        assert_eq!(hist.len(), 2);

        let latest = mgr.latest_for_file("a.rs").await;
        assert!(latest.is_some());
        assert_eq!(latest.unwrap().start_line, 1);
    }
}
