//! 流式工具执行器
//!
//! 支持超时和取消的工具执行器。

use std::time::Duration;
use tokio_util::sync::CancellationToken;
use tracing;

/// 流式工具执行器
///
/// 封装工具执行的超时和取消逻辑。
pub struct StreamingToolExecutor {
    /// 执行超时时间
    timeout: Duration,
}

impl StreamingToolExecutor {
    /// 创建指定超时的执行器
    pub fn new(timeout: Duration) -> Self {
        Self { timeout }
    }

    /// 创建默认超时的执行器（120 秒）
    pub fn with_default_timeout() -> Self {
        Self {
            timeout: Duration::from_secs(120),
        }
    }

    /// 获取超时配置
    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    /// 执行工具调用（带超时和取消支持）
    ///
    /// # 参数
    /// - `call`: 工具调用请求
    /// - `cancel`: 取消令牌，调用方可用于取消执行
    /// - `executor`: 实际执行工具调用的执行器
    ///
    /// # 返回
    /// 工具执行结果。如果超时或被取消，返回包含错误信息的结果。
    pub async fn execute_with_timeout(
        &self,
        call: &super::orchestration::ToolCall,
        cancel: CancellationToken,
        executor: &dyn super::orchestration::ToolExecutor,
    ) -> super::orchestration::ToolExecutionResult {
        let start = std::time::Instant::now();

        tokio::select! {
            // 正常执行
            result = executor.execute(call) => {
                tracing::debug!(
                    tool = %call.name,
                    id = %call.id,
                    duration_ms = start.elapsed().as_millis() as u64,
                    "工具执行完成"
                );
                result
            }
            // 超时
            _ = tokio::time::sleep(self.timeout) => {
                let elapsed = start.elapsed().as_millis() as u64;
                tracing::warn!(
                    tool = %call.name,
                    id = %call.id,
                    timeout_ms = self.timeout.as_millis() as u64,
                    "工具执行超时"
                );
                super::orchestration::ToolExecutionResult::error(
                    call.id.clone(),
                    call.name.clone(),
                    format!("工具执行超时 ({}ms)", self.timeout.as_millis()),
                    elapsed,
                )
            }
            // 取消
            _ = cancel.cancelled() => {
                let elapsed = start.elapsed().as_millis() as u64;
                tracing::info!(
                    tool = %call.name,
                    id = %call.id,
                    "工具执行被取消"
                );
                super::orchestration::ToolExecutionResult::error(
                    call.id.clone(),
                    call.name.clone(),
                    "工具执行被取消".to_string(),
                    elapsed,
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::orchestration::{ToolCall, ToolExecutionResult, ToolExecutor};

    struct SlowExecutor {
        delay: Duration,
    }

    #[async_trait::async_trait]
    impl ToolExecutor for SlowExecutor {
        async fn execute(&self, call: &ToolCall) -> ToolExecutionResult {
            tokio::time::sleep(self.delay).await;
            ToolExecutionResult::success(
                call.id.clone(),
                call.name.clone(),
                "done".into(),
                self.delay.as_millis() as u64,
            )
        }
    }

    struct InstantExecutor;

    #[async_trait::async_trait]
    impl ToolExecutor for InstantExecutor {
        async fn execute(&self, call: &ToolCall) -> ToolExecutionResult {
            ToolExecutionResult::success(call.id.clone(), call.name.clone(), "instant".into(), 0)
        }
    }

    #[test]
    fn test_default_timeout() {
        let executor = StreamingToolExecutor::with_default_timeout();
        assert_eq!(executor.timeout(), Duration::from_secs(120));
    }

    #[test]
    fn test_custom_timeout() {
        let executor = StreamingToolExecutor::new(Duration::from_secs(30));
        assert_eq!(executor.timeout(), Duration::from_secs(30));
    }

    #[tokio::test]
    async fn test_execute_success() {
        let streaming = StreamingToolExecutor::new(Duration::from_secs(5));
        let executor = InstantExecutor;
        let cancel = CancellationToken::new();
        let call = ToolCall {
            id: "1".into(),
            name: "test".into(),
            input: serde_json::json!({}),
        };
        let result = streaming.execute_with_timeout(&call, cancel, &executor).await;
        assert!(!result.is_error);
        assert_eq!(result.output, "instant");
    }

    #[tokio::test]
    async fn test_execute_timeout() {
        let streaming = StreamingToolExecutor::new(Duration::from_millis(50));
        let executor = SlowExecutor {
            delay: Duration::from_secs(10),
        };
        let cancel = CancellationToken::new();
        let call = ToolCall {
            id: "1".into(),
            name: "slow_tool".into(),
            input: serde_json::json!({}),
        };
        let result = streaming.execute_with_timeout(&call, cancel, &executor).await;
        assert!(result.is_error);
        assert!(result.output.contains("超时"));
    }

    #[tokio::test]
    async fn test_execute_cancelled() {
        let streaming = StreamingToolExecutor::new(Duration::from_secs(10));
        let executor = SlowExecutor {
            delay: Duration::from_secs(10),
        };
        let cancel = CancellationToken::new();
        let cancel_clone = cancel.clone();

        let call = ToolCall {
            id: "1".into(),
            name: "cancelled_tool".into(),
            input: serde_json::json!({}),
        };

        // 50ms 后取消
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            cancel_clone.cancel();
        });

        let result = streaming.execute_with_timeout(&call, cancel, &executor).await;
        assert!(result.is_error);
        assert!(result.output.contains("取消"));
    }
}
