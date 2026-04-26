//! Tool Result Disk Persistence
//!
//! 复刻 SmartCode 的 toolResultStorage：
//! - 超大工具输出（>阈值）持久化到磁盘而不是截断丢失
//! - 用 XML 标记引用持久化内容
//! - 压缩时可从磁盘恢复完整结果
//!
//! 策略：
//! 1. 工具输出 <= INLINE_THRESHOLD: 直接内联
//! 2. 工具输出 > INLINE_THRESHOLD: 写入 tool-results/ 目录，
//!    消息中保留摘要 + 文件引用标记

use std::path::{Path, PathBuf};

/// 内联阈值：超过此字节数的工具结果将持久化到磁盘
const INLINE_THRESHOLD: usize = 50_000;

/// 摘要保留长度：持久化后在消息中保留的预览字符数
const SUMMARY_PREVIEW_CHARS: usize = 2_000;

/// 工具结果持久化存储
pub struct ToolResultStorage {
    /// 存储目录
    storage_dir: PathBuf,
}

/// 持久化结果
pub enum StorageDecision {
    /// 内联保留（结果足够小）
    Inline(String),
    /// 持久化到磁盘（返回摘要 + 文件路径）
    Persisted {
        summary: String,
        file_path: PathBuf,
        original_size: usize,
    },
}

impl ToolResultStorage {
    /// 创建存储实例（自动创建目录）
    pub fn new(session_dir: &Path) -> std::io::Result<Self> {
        let storage_dir = session_dir.join("tool-results");
        std::fs::create_dir_all(&storage_dir)?;
        Ok(Self { storage_dir })
    }

    /// 决定工具结果是否需要持久化
    ///
    /// 超过 INLINE_THRESHOLD 的结果写入磁盘，
    /// 返回包含摘要和文件引用的 StorageDecision。
    pub fn process(&self, tool_use_id: &str, content: &str) -> StorageDecision {
        if content.len() <= INLINE_THRESHOLD {
            return StorageDecision::Inline(content.to_string());
        }

        // 生成文件名
        let safe_id = tool_use_id.replace(|c: char| !c.is_alphanumeric() && c != '-' && c != '_', "_");
        let file_name = format!("{}.txt", safe_id);
        let file_path = self.storage_dir.join(&file_name);

        // 写入磁盘
        match std::fs::write(&file_path, content) {
            Ok(()) => {
                // 生成摘要（保留头部 + 尾部）
                let preview = build_preview(content, SUMMARY_PREVIEW_CHARS);
                let summary = format!(
                    "{}\n\n<persisted-output path=\"{}\" original_size=\"{}\">\n  Full output persisted to disk. Use Read tool to access if needed.\n</persisted-output>",
                    preview,
                    file_path.display(),
                    content.len(),
                );

                tracing::debug!(
                    "工具结果持久化: {} ({} bytes → {})",
                    tool_use_id,
                    content.len(),
                    file_path.display(),
                );

                StorageDecision::Persisted {
                    summary,
                    file_path,
                    original_size: content.len(),
                }
            }
            Err(e) => {
                tracing::warn!("工具结果持久化失败: {} - {}", tool_use_id, e);
                // 降级为内联截断
                StorageDecision::Inline(content.to_string())
            }
        }
    }

    /// 从磁盘恢复持久化的工具结果
    pub fn recover(&self, file_path: &Path) -> Option<String> {
        std::fs::read_to_string(file_path).ok()
    }

    /// 清理所有持久化文件
    pub fn cleanup(&self) {
        if self.storage_dir.exists() {
            let _ = std::fs::remove_dir_all(&self.storage_dir);
        }
    }

    /// 获取存储目录路径
    pub fn storage_dir(&self) -> &Path {
        &self.storage_dir
    }
}

/// 构建工具结果预览（保留头部和尾部）
fn build_preview(content: &str, max_chars: usize) -> String {
    if content.len() <= max_chars {
        return content.to_string();
    }

    let head_size = (max_chars * 7) / 10; // 70% 给头部
    let tail_size = max_chars - head_size;

    // 在 char boundary 上截断
    let head_end = content
        .char_indices()
        .take_while(|(i, _)| *i < head_size)
        .last()
        .map(|(i, c)| i + c.len_utf8())
        .unwrap_or(head_size.min(content.len()));

    let tail_start = content
        .char_indices()
        .rev()
        .take_while(|(i, _)| content.len() - *i < tail_size)
        .last()
        .map(|(i, _)| i)
        .unwrap_or(content.len().saturating_sub(tail_size));

    if head_end >= tail_start {
        return content[..max_chars.min(content.len())].to_string();
    }

    let omitted = tail_start - head_end;
    format!(
        "{}\n\n... [{} chars omitted, {} total] ...\n\n{}",
        &content[..head_end],
        omitted,
        content.len(),
        &content[tail_start..],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_inline_small_result() {
        let dir = TempDir::new().unwrap();
        let storage = ToolResultStorage::new(dir.path()).unwrap();

        let content = "small result";
        match storage.process("tool-1", content) {
            StorageDecision::Inline(c) => assert_eq!(c, content),
            StorageDecision::Persisted { .. } => panic!("should be inline"),
        }
    }

    #[test]
    fn test_persist_large_result() {
        let dir = TempDir::new().unwrap();
        let storage = ToolResultStorage::new(dir.path()).unwrap();

        let content = "x".repeat(100_000);
        match storage.process("tool-2", &content) {
            StorageDecision::Persisted { summary, file_path, original_size } => {
                assert_eq!(original_size, 100_000);
                assert!(summary.contains("persisted-output"));
                assert!(file_path.exists());

                // 验证可以恢复
                let recovered = storage.recover(&file_path).unwrap();
                assert_eq!(recovered.len(), 100_000);
            }
            StorageDecision::Inline(_) => panic!("should be persisted"),
        }
    }

    #[test]
    fn test_build_preview() {
        let content = "a".repeat(10_000);
        let preview = build_preview(&content, 500);
        assert!(preview.len() < 10_000);
        assert!(preview.contains("omitted"));
    }

    #[test]
    fn test_build_preview_short() {
        let content = "short";
        let preview = build_preview(content, 500);
        assert_eq!(preview, "short");
    }

    #[test]
    fn test_cleanup() {
        let dir = TempDir::new().unwrap();
        let storage = ToolResultStorage::new(dir.path()).unwrap();

        let content = "x".repeat(100_000);
        storage.process("tool-3", &content);
        assert!(storage.storage_dir().exists());

        storage.cleanup();
        assert!(!storage.storage_dir().exists());
    }
}
