use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::hooks::registry::HookRegistry;
use crate::llm::r#trait::LlmProvider;
use crate::llm::types::Message;
use crate::permissions::PermissionContext;
use crate::tools::registry::ToolRegistry;
use crate::utils::checkpoint::CheckpointManager;
use crate::utils::file_tracker::FileTracker;

/// 工具执行环境快照
///
/// 每一轮循环开始时由 AgentEngine 重建，
/// 传递给所有工具调用作为不可变上下文。
#[derive(Clone)]
pub struct ToolUseContext {
    /// LLM 提供者（子 Agent 需要用）
    pub provider: Arc<dyn LlmProvider>,
    /// 当前模型名
    pub model: String,
    /// 工具注册表
    pub tools: Arc<ToolRegistry>,
    /// 权限上下文
    pub permission_context: PermissionContext,
    /// 取消信号
    pub abort: tokio_util::sync::CancellationToken,
    /// 当前消息历史（只读快照）
    pub messages: Vec<Message>,
    /// 文件读取状态（路径 → 上次读取时间），跨轮次共享
    /// 用于 FileEditTool 检测文件是否在读取后被外部修改
    pub file_read_state: Arc<Mutex<HashMap<String, std::time::SystemTime>>>,
    /// Agent 标识（None 表示根 Agent）
    pub agent_id: Option<String>,
    /// Agent 类型标识
    pub agent_type: Option<String>,
    /// 最大预算（美元）
    pub max_budget_usd: Option<f64>,
    /// 当前工作目录
    pub cwd: String,
    /// Hook 注册表（可选）
    pub hooks: Option<Arc<HookRegistry>>,
    /// 文件变更追踪器（跨轮次共享）
    pub file_tracker: FileTracker,
    /// 文件 checkpoint 管理器（备份 + 回滚），跨轮次共享
    pub checkpoint_manager: Arc<Mutex<CheckpointManager>>,
}

impl ToolUseContext {
    /// 记录文件读取时间戳
    pub fn record_file_read(&self, path: &str) {
        if let Ok(mut state) = self.file_read_state.lock() {
            state.insert(path.to_string(), std::time::SystemTime::now());
        }
    }

    /// 检查文件是否在上次读取后被修改
    ///
    /// 返回 true 表示文件已被修改（或未读取过），false 表示未修改
    pub fn is_file_stale(&self, path: &str) -> bool {
        let last_read = {
            let state = self.file_read_state.lock().ok();
            state.and_then(|s| s.get(path).copied())
        };

        let Some(last_read) = last_read else {
            return true; // 未读取过视为 stale
        };

        // 检查文件的修改时间是否晚于上次读取
        if let Ok(metadata) = std::fs::metadata(path) {
            if let Ok(modified) = metadata.modified() {
                return modified > last_read;
            }
        }

        false // 无法获取文件信息时默认不阻止
    }

    /// 检查文件是否曾被读取过
    pub fn has_read_file(&self, path: &str) -> bool {
        self.file_read_state
            .lock()
            .ok()
            .map(|s| s.contains_key(path))
            .unwrap_or(false)
    }

    /// 创建用于测试的 mock 上下文
    #[cfg(test)]
    pub fn mock() -> Self {
        use crate::llm::r#trait::LlmProvider;
        use crate::llm::types::*;
        use async_trait::async_trait;
        use tokio_stream::Stream;
        use std::pin::Pin;

        /// 测试用的空 LLM 提供者
        struct MockProvider;

        #[async_trait]
        impl LlmProvider for MockProvider {
            async fn complete(&self, _request: CompletionRequest) -> anyhow::Result<CompletionResponse> {
                anyhow::bail!("MockProvider: not implemented")
            }

            async fn stream(
                &self,
                _request: CompletionRequest,
            ) -> anyhow::Result<Pin<Box<dyn Stream<Item = anyhow::Result<StreamEvent>> + Send>>> {
                anyhow::bail!("MockProvider: not implemented")
            }

            fn name(&self) -> &str { "mock" }
            fn available_models(&self) -> Vec<String> { vec![] }
            fn default_model(&self) -> &str { "test-model" }
        }

        Self {
            provider: Arc::new(MockProvider),
            model: "test-model".to_string(),
            tools: Arc::new(ToolRegistry::new()),
            permission_context: PermissionContext {
                mode: crate::permissions::PermissionMode::Default,
                rules: Vec::new(),
                consecutive_denials: 0,
                total_denials: 0,
                disabled_tools: Vec::new(),
            },
            abort: tokio_util::sync::CancellationToken::new(),
            messages: Vec::new(),
            file_read_state: Arc::new(Mutex::new(HashMap::new())),
            agent_id: None,
            agent_type: None,
            max_budget_usd: None,
            cwd: std::env::temp_dir().to_string_lossy().to_string(),
            hooks: None,
            file_tracker: FileTracker::new(),
            checkpoint_manager: Arc::new(Mutex::new(
                CheckpointManager::new("mock-session").expect("mock checkpoint manager")
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mock_context_creation() {
        let ctx = ToolUseContext::mock();
        assert_eq!(ctx.model, "test-model");
        assert!(ctx.agent_id.is_none());
        assert!(ctx.agent_type.is_none());
        assert!(ctx.max_budget_usd.is_none());
        assert!(ctx.messages.is_empty());
        assert!(ctx.hooks.is_none());
    }

    #[test]
    fn test_record_and_check_file_read() {
        let ctx = ToolUseContext::mock();
        assert!(!ctx.has_read_file("/tmp/test.txt"));
        ctx.record_file_read("/tmp/test.txt");
        assert!(ctx.has_read_file("/tmp/test.txt"));
    }

    #[test]
    fn test_has_read_file_false_for_unread() {
        let ctx = ToolUseContext::mock();
        assert!(!ctx.has_read_file("/nonexistent/file.txt"));
    }

    #[test]
    fn test_is_file_stale_unread_returns_true() {
        let ctx = ToolUseContext::mock();
        // File never read → stale
        assert!(ctx.is_file_stale("/tmp/never_read.txt"));
    }

    #[test]
    fn test_is_file_stale_after_read() {
        let ctx = ToolUseContext::mock();
        // Create a temp file, read it, check not stale
        let tmp = tempfile::NamedTempFile::new().unwrap();
        let path = tmp.path().to_str().unwrap();
        ctx.record_file_read(path);
        // File shouldn't be stale immediately after recording read
        assert!(!ctx.is_file_stale(path));
    }

    #[test]
    fn test_is_file_stale_after_modification() {
        let ctx = ToolUseContext::mock();
        let tmp = tempfile::NamedTempFile::new().unwrap();
        let path = tmp.path().to_str().unwrap();

        // Record read
        ctx.record_file_read(path);
        // Wait a bit and modify
        std::thread::sleep(std::time::Duration::from_millis(50));
        std::fs::write(path, "modified content").unwrap();
        // Should be stale now
        assert!(ctx.is_file_stale(path));
    }

    #[test]
    fn test_is_file_stale_nonexistent_file() {
        let ctx = ToolUseContext::mock();
        ctx.record_file_read("/nonexistent/path/xyz.txt");
        // Nonexistent file → not stale (defaults to false)
        assert!(!ctx.is_file_stale("/nonexistent/path/xyz.txt"));
    }

    #[test]
    fn test_record_multiple_files() {
        let ctx = ToolUseContext::mock();
        ctx.record_file_read("/a.txt");
        ctx.record_file_read("/b.txt");
        ctx.record_file_read("/c.txt");
        assert!(ctx.has_read_file("/a.txt"));
        assert!(ctx.has_read_file("/b.txt"));
        assert!(ctx.has_read_file("/c.txt"));
        assert!(!ctx.has_read_file("/d.txt"));
    }

    #[test]
    fn test_record_file_overwrites_timestamp() {
        let ctx = ToolUseContext::mock();
        let tmp = tempfile::NamedTempFile::new().unwrap();
        let path = tmp.path().to_str().unwrap();

        ctx.record_file_read(path);
        std::thread::sleep(std::time::Duration::from_millis(50));
        std::fs::write(path, "modified").unwrap();
        assert!(ctx.is_file_stale(path));

        // Re-record → no longer stale
        ctx.record_file_read(path);
        assert!(!ctx.is_file_stale(path));
    }

    #[test]
    fn test_context_clone_shares_file_state() {
        let ctx1 = ToolUseContext::mock();
        let ctx2 = ctx1.clone();
        ctx1.record_file_read("/shared.txt");
        assert!(ctx2.has_read_file("/shared.txt"));
    }

    #[test]
    fn test_cwd_is_set() {
        let ctx = ToolUseContext::mock();
        assert!(!ctx.cwd.is_empty());
    }

    #[test]
    fn test_abort_token() {
        let ctx = ToolUseContext::mock();
        assert!(!ctx.abort.is_cancelled());
        ctx.abort.cancel();
        assert!(ctx.abort.is_cancelled());
    }
}
