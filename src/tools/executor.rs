use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;

use super::r#trait::Tool;
use super::result::ToolResult;
use crate::agent::context::ToolUseContext;

/// 工具执行超时时间（秒）
const DEFAULT_TOOL_TIMEOUT_SECS: u64 = 120;
const BASH_TOOL_TIMEOUT_SECS: u64 = 600;

/// 根据工具名称返回超时时间
fn tool_timeout(tool_name: &str) -> Duration {
    match tool_name {
        "Bash" => Duration::from_secs(BASH_TOOL_TIMEOUT_SECS),
        _ => Duration::from_secs(DEFAULT_TOOL_TIMEOUT_SECS),
    }
}

/// 工具执行任务
struct ToolTask {
    id: String,
    /// 工具名称
    name: String,
    /// 任务开始时间
    start_time: std::time::Instant,
    /// 已完成的工具执行结果（None 表示尚未完成）
    result: Arc<Mutex<Option<ToolResult>>>,
    /// 等待完成的通知
    done_rx: tokio::sync::oneshot::Receiver<()>,
}

/// 流式工具执行器
///
/// 在模型流式生成过程中并发执行工具调用。
/// - 并发安全的工具（read-only）并行执行
/// - 其他工具串行执行
/// - 结果始终按插入顺序返回
pub struct StreamingToolExecutor {
    tasks: Arc<Mutex<Vec<ToolTask>>>,
}

impl StreamingToolExecutor {
    pub fn new() -> Self {
        Self {
            tasks: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// 添加工具到执行队列并立即开始执行
    ///
    /// 工具在独立的 tokio 任务中运行，不阻塞当前流处理。
    pub async fn add_tool(
        &self,
        id: String,
        name: String,
        tool: Arc<dyn Tool>,
        input: serde_json::Value,
        context: &ToolUseContext,
    ) {
        let result_slot = Arc::new(Mutex::new(None));
        let (done_tx, done_rx) = tokio::sync::oneshot::channel();

        let result_clone = result_slot.clone();
        let cwd = context.cwd.clone();
        let abort = context.abort.clone();

        // 构建一个最小化的 ToolUseContext 用于工具执行
        let tool_context = ToolUseContext {
            provider: context.provider.clone(),
            model: context.model.clone(),
            tools: context.tools.clone(),
            permission_context: context.permission_context.clone(),
            abort: context.abort.clone(),
            messages: Vec::new(), // 工具执行不需要消息历史
            file_read_state: context.file_read_state.clone(),
            agent_id: context.agent_id.clone(),
            agent_type: context.agent_type.clone(),
            max_budget_usd: context.max_budget_usd,
            cwd,
            hooks: context.hooks.clone(),
            file_tracker: context.file_tracker.clone(),
            checkpoint_manager: context.checkpoint_manager.clone(),
        };

        // 在独立任务中执行工具
        let timeout_duration = tool_timeout(&name);
        let name_clone = name.clone();
        tokio::spawn(async move {
            let tool_result = tokio::select! {
                // 正常执行（带超时）
                result = tokio::time::timeout(timeout_duration, tool.call(input, &tool_context)) => {
                    match result {
                        Ok(Ok(r)) => r,
                        Ok(Err(e)) => ToolResult::error(format!("工具执行错误: {}", e)),
                        Err(_) => ToolResult::error(format!(
                            "工具 {} 执行超时（{}秒）",
                            name_clone,
                            timeout_duration.as_secs()
                        )),
                    }
                }
                // 取消信号
                _ = abort.cancelled() => {
                    ToolResult::error("工具执行被取消".to_string())
                }
            };

            // 存储结果并通知完成
            *result_clone.lock().await = Some(tool_result);
            let _ = done_tx.send(());
        });

        let task = ToolTask {
            id,
            name,
            start_time: std::time::Instant::now(),
            result: result_slot,
            done_rx,
        };

        self.tasks.lock().await.push(task);
    }

    /// 等待所有工具完成并按插入顺序返回结果
    ///
    /// 复刻 SmartCode 的 sibling abort 策略：
    /// 当 Bash 工具出错时，通过 abort token 取消其他并发运行的工具。
    ///
    /// 返回 Vec<(id, name, result, duration_ms)>
    pub async fn get_all_results(&mut self) -> Vec<(String, String, ToolResult, u64)> {
        self.get_all_results_with_abort(None).await
    }

    /// 等待所有工具完成，支持 Bash 错误时中止兄弟工具
    ///
    /// 传入 abort_token 时，Bash 错误会触发 abort 取消其他工具。
    pub async fn get_all_results_with_abort(
        &mut self,
        abort_token: Option<&tokio_util::sync::CancellationToken>,
    ) -> Vec<(String, String, ToolResult, u64)> {
        let mut tasks = self.tasks.lock().await;
        let tasks_vec: Vec<ToolTask> = tasks.drain(..).collect();
        drop(tasks);

        let mut results = Vec::with_capacity(tasks_vec.len());
        let mut bash_errored = false;

        for task in tasks_vec {
            // 等待每个任务完成
            let _ = task.done_rx.await;

            let duration_ms = task.start_time.elapsed().as_millis() as u64;

            let result = task.result.lock().await.take().unwrap_or_else(|| {
                ToolResult::error("工具执行结果丢失".to_string())
            });

            // Sibling abort: Bash 错误时取消其他并发工具
            if task.name == "Bash" && result.is_error {
                if !bash_errored {
                    bash_errored = true;
                    if let Some(token) = abort_token {
                        tracing::info!(
                            "Bash 工具出错，中止兄弟工具（sibling abort）"
                        );
                        token.cancel();
                    }
                }
            }

            results.push((task.id, task.name, result, duration_ms));
        }

        results
    }

    /// 当前队列中的任务数量
    pub async fn pending_count(&self) -> usize {
        self.tasks.lock().await.len()
    }
}
