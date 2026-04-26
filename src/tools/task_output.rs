//! TaskOutput 和 TaskStop 工具
//!
//! - TaskOutput: 读取后台任务的输出
//! - TaskStop: 停止正在运行的后台任务

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::agent::context::ToolUseContext;
use crate::tools::r#trait::Tool;
use crate::tools::result::ToolResult;
use crate::tools::bash::background::BackgroundManager;

// ═══════════════════════════════════════════
// TaskOutput
// ═══════════════════════════════════════════

/// 读取后台任务输出
///
/// 支持阻塞等待完成或非阻塞查看当前状态。
pub struct TaskOutputTool;

#[async_trait]
impl Tool for TaskOutputTool {
    fn name(&self) -> &str { "TaskOutput" }

    fn description(&self) -> &str {
        "读取后台运行的任务输出。支持阻塞等待完成或非阻塞查看当前状态。"
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "task_id": {
                    "type": "string",
                    "description": "后台任务 ID"
                },
                "block": {
                    "type": "boolean",
                    "default": true,
                    "description": "是否阻塞等待任务完成（默认 true）"
                },
                "timeout": {
                    "type": "integer",
                    "default": 30000,
                    "description": "最大等待时间（毫秒），默认 30 秒，最大 600 秒",
                    "minimum": 0,
                    "maximum": 600000
                }
            },
            "required": ["task_id", "block", "timeout"]
        })
    }

    fn is_read_only(&self, _input: &Value) -> bool { true }
    fn is_concurrency_safe(&self, _input: &Value) -> bool { true }

    async fn call(&self, input: Value, _context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let task_id = input["task_id"].as_str()
            .ok_or_else(|| anyhow::anyhow!("缺少 'task_id'"))?;
        let block = input["block"].as_bool().unwrap_or(true);
        let timeout_ms = input["timeout"].as_u64().unwrap_or(30_000).min(600_000);

        let manager = BackgroundManager::global();

        // 检查任务是否存在
        let task = manager.status(task_id).await;
        if task.is_none() {
            return Ok(ToolResult::error(format!(
                "未找到任务 ID: {}。使用 Bash 工具的 run_in_background=true 启动后台任务。",
                task_id
            )));
        }

        let task = task.unwrap();

        if block {
            // 阻塞等待任务完成
            let deadline = tokio::time::Instant::now()
                + tokio::time::Duration::from_millis(timeout_ms);

            loop {
                let current = manager.status(task_id).await;
                match current {
                    Some(t) => {
                        use super::bash::background::TaskStatus;
                        match &t.status {
                            TaskStatus::Running => {
                                if tokio::time::Instant::now() >= deadline {
                                    return Ok(ToolResult::success(format!(
                                        "任务 {} 仍在运行（已等待 {} 秒）。\n命令: {}\n使用 block=false 查看当前输出。",
                                        task_id, timeout_ms / 1000, t.command
                                    )));
                                }
                                tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;
                            }
                            _ => {
                                // 任务已完成/失败/取消
                                return self.format_task_result(&manager, task_id, &t).await;
                            }
                        }
                    }
                    None => {
                        return Ok(ToolResult::error(format!("任务 {} 已被清理", task_id)));
                    }
                }
            }
        } else {
            // 非阻塞：返回当前状态和已有输出
            self.format_task_result(&manager, task_id, &task).await
        }
    }
}

impl TaskOutputTool {
    async fn format_task_result(
        &self,
        manager: &BackgroundManager,
        task_id: &str,
        task: &super::bash::background::BackgroundTask,
    ) -> anyhow::Result<ToolResult> {
        use super::bash::background::TaskStatus;

        let status_str = match &task.status {
            TaskStatus::Running => "running",
            TaskStatus::Completed { .. } => "completed",
            TaskStatus::TimedOut => "timed_out",
            TaskStatus::Cancelled => "cancelled",
            TaskStatus::Failed(_) => "failed",
        };

        let output = manager.read_output(task_id).await.unwrap_or_default();

        // 截断过长的输出
        let max_output = 50_000;
        let (display_output, truncated) = if output.len() > max_output {
            let head = &output[..max_output / 2];
            let tail = &output[output.len() - max_output / 2..];
            (
                format!(
                    "{}\n\n... [输出已截断，共 {} 字节，显示首尾各 {} 字节] ...\n\n{}",
                    head, output.len(), max_output / 2, tail
                ),
                true,
            )
        } else {
            (output.clone(), false)
        };

        let mut result = format!("任务 ID: {}\n状态: {}\n命令: {}\n", task_id, status_str, task.command);

        if let TaskStatus::Completed { exit_code, duration_ms } = &task.status {
            result.push_str(&format!("退出码: {}\n耗时: {:.1}s\n", exit_code, *duration_ms as f64 / 1000.0));
        }
        if let TaskStatus::Failed(err) = &task.status {
            result.push_str(&format!("错误: {}\n", err));
        }

        result.push_str(&format!("输出文件: {}\n", task.output_path));
        if truncated {
            result.push_str(&format!("输出大小: {} bytes (已截断)\n", output.len()));
        }

        result.push_str(&format!("\n--- 输出 ---\n{}", display_output));

        Ok(ToolResult::success(result))
    }
}

// ═══════════════════════════════════════════
// TaskStop
// ═══════════════════════════════════════════

/// 停止正在运行的后台任务
pub struct TaskStopTool;

#[async_trait]
impl Tool for TaskStopTool {
    fn name(&self) -> &str { "TaskStop" }

    fn description(&self) -> &str {
        "停止正在运行的后台任务。"
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "task_id": {
                    "type": "string",
                    "description": "要停止的后台任务 ID"
                }
            },
            "required": ["task_id"]
        })
    }

    fn is_destructive(&self, _input: &Value) -> bool { true }

    async fn call(&self, input: Value, _context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let task_id = input["task_id"].as_str()
            .ok_or_else(|| anyhow::anyhow!("缺少 'task_id'"))?;

        let manager = BackgroundManager::global();

        // 检查任务是否存在
        let task = manager.status(task_id).await;
        match task {
            None => {
                Ok(ToolResult::error(format!("未找到任务 ID: {}", task_id)))
            }
            Some(t) => {
                use super::bash::background::TaskStatus;
                match &t.status {
                    TaskStatus::Running => {
                        match manager.cancel(task_id).await {
                            Ok(()) => {
                                Ok(ToolResult::success(format!(
                                    "已停止任务 {}（命令: {}）",
                                    task_id, t.command
                                )))
                            }
                            Err(e) => {
                                Ok(ToolResult::error(format!(
                                    "停止任务失败: {}", e
                                )))
                            }
                        }
                    }
                    _ => {
                        Ok(ToolResult::success(format!(
                            "任务 {} 已经不在运行状态（当前: {:?}）",
                            task_id, t.status
                        )))
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_task_output_properties() {
        let tool = TaskOutputTool;
        assert_eq!(tool.name(), "TaskOutput");
        assert!(tool.is_read_only(&json!({})));
        assert!(tool.is_concurrency_safe(&json!({})));
    }

    #[test]
    fn test_task_output_schema() {
        let tool = TaskOutputTool;
        let schema = tool.input_schema();
        let required = schema["required"].as_array().unwrap();
        assert!(required.contains(&json!("task_id")));
        assert!(required.contains(&json!("block")));
        assert!(required.contains(&json!("timeout")));
    }

    #[test]
    fn test_task_stop_properties() {
        let tool = TaskStopTool;
        assert_eq!(tool.name(), "TaskStop");
        assert!(tool.is_destructive(&json!({})));
        assert!(!tool.is_read_only(&json!({})));
    }

    #[test]
    fn test_task_stop_schema() {
        let tool = TaskStopTool;
        let schema = tool.input_schema();
        let required = schema["required"].as_array().unwrap();
        assert!(required.contains(&json!("task_id")));
    }

    #[test]
    fn test_task_output_schema_has_timeout_constraints() {
        let tool = TaskOutputTool;
        let schema = tool.input_schema();
        let timeout_prop = &schema["properties"]["timeout"];
        assert_eq!(timeout_prop["type"], "integer");
        assert_eq!(timeout_prop["minimum"], 0);
        assert_eq!(timeout_prop["maximum"], 600000);
        assert_eq!(timeout_prop["default"], 30000);
    }

    #[test]
    fn test_task_output_schema_has_block_default() {
        let tool = TaskOutputTool;
        let schema = tool.input_schema();
        let block_prop = &schema["properties"]["block"];
        assert_eq!(block_prop["type"], "boolean");
        assert_eq!(block_prop["default"], true);
    }

    #[test]
    fn test_task_stop_not_concurrency_safe() {
        let tool = TaskStopTool;
        assert!(!tool.is_concurrency_safe(&json!({})));
    }

    #[test]
    fn test_task_output_description_not_empty() {
        let tool = TaskOutputTool;
        assert!(!tool.description().is_empty());
        let stop = TaskStopTool;
        assert!(!stop.description().is_empty());
    }

    #[test]
    fn test_task_stop_schema_only_requires_task_id() {
        let tool = TaskStopTool;
        let schema = tool.input_schema();
        let required = schema["required"].as_array().unwrap();
        assert_eq!(required.len(), 1);
        assert_eq!(required[0], "task_id");
    }
}
