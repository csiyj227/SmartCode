//! 费用数据持久化
//!
//! 提供费用追踪数据的文件存储和加载功能。

use std::path::{Path, PathBuf};

use super::tracker::CostTracker;

/// 保存费用数据到文件
///
/// 将费用追踪器序列化为 JSON 格式并写入指定路径。
/// 如果父目录不存在，会自动创建。
///
/// # 参数
/// - `tracker`: 要保存的费用追踪器
/// - `path`: 文件路径
///
/// # 错误
/// 如果写入文件失败或序列化失败，返回错误。
pub async fn save_cost(tracker: &CostTracker, path: &Path) -> anyhow::Result<()> {
    // 确保父目录存在
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }

    let json = serde_json::to_string_pretty(tracker)?;
    tokio::fs::write(path, json).await?;

    Ok(())
}

/// 从文件加载费用数据
///
/// 从指定路径读取 JSON 文件并反序列化为费用追踪器。
/// 如果文件不存在，返回错误。
///
/// # 参数
/// - `path`: 文件路径
///
/// # 错误
/// 如果读取文件失败或反序列化失败，返回错误。
pub async fn load_cost(path: &Path) -> anyhow::Result<CostTracker> {
    let data = tokio::fs::read_to_string(path).await?;
    let tracker: CostTracker = serde_json::from_str(&data)?;
    Ok(tracker)
}

/// 获取费用文件路径
///
/// 返回指定会话的费用数据文件路径。
/// 路径格式: `~/.local/share/smart-code/sessions/{session_id}/cost.json`
///
/// # 参数
/// - `session_id`: 会话 ID
pub fn cost_file_path(session_id: &str) -> PathBuf {
    let base = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from(".local/share"));

    base.join("smart-code")
        .join("sessions")
        .join(session_id)
        .join("cost.json")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cost::tracker::Usage;

    #[tokio::test]
    async fn test_save_and_load_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cost.json");

        let mut tracker = CostTracker::with_budget(10.0);
        let usage = Usage {
            input_tokens: 1000,
            output_tokens: 500,
            cache_read_tokens: 100,
            cache_creation_tokens: 50,
        };
        tracker.add_usage("smartcode-sonnet-4-6", &usage);

        save_cost(&tracker, &path).await.unwrap();
        let loaded = load_cost(&path).await.unwrap();

        assert!((loaded.total_cost() - tracker.total_cost()).abs() < 0.0001);
        assert_eq!(loaded.total_requests(), tracker.total_requests());
        assert_eq!(loaded.budget(), tracker.budget());
    }

    #[tokio::test]
    async fn test_save_creates_parent_dirs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("dir").join("cost.json");

        let tracker = CostTracker::new();
        save_cost(&tracker, &path).await.unwrap();

        assert!(path.exists());
    }

    #[tokio::test]
    async fn test_load_nonexistent_file() {
        let path = Path::new("/tmp/nonexistent_cost_test_12345.json");
        let result = load_cost(path).await;
        assert!(result.is_err());
    }

    #[test]
    fn test_cost_file_path() {
        let path = cost_file_path("test-session-123");
        let path_str = path.to_string_lossy();
        assert!(path_str.contains("smart-code"));
        assert!(path_str.contains("sessions"));
        assert!(path_str.contains("test-session-123"));
        assert!(path_str.ends_with("cost.json"));
    }
}
