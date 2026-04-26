//! 工具编排与执行
//!
//! 分析工具调用依赖关系，支持并行执行无依赖的工具调用。

use std::time::Instant;

/// 工具调用请求
#[derive(Debug, Clone)]
pub struct ToolCall {
    /// 调用 ID
    pub id: String,
    /// 工具名称
    pub name: String,
    /// 工具输入参数
    pub input: serde_json::Value,
}

/// 工具执行结果
#[derive(Debug, Clone)]
pub struct ToolExecutionResult {
    /// 调用 ID
    pub id: String,
    /// 工具名称
    pub name: String,
    /// 输出文本
    pub output: String,
    /// 是否为错误
    pub is_error: bool,
    /// 执行耗时（毫秒）
    pub duration_ms: u64,
}

impl ToolExecutionResult {
    /// 创建成功结果
    pub fn success(id: String, name: String, output: String, duration_ms: u64) -> Self {
        Self {
            id,
            name,
            output,
            is_error: false,
            duration_ms,
        }
    }

    /// 创建错误结果
    pub fn error(id: String, name: String, error: String, duration_ms: u64) -> Self {
        Self {
            id,
            name,
            output: error,
            is_error: true,
            duration_ms,
        }
    }
}

/// 工具执行计划
///
/// 包含所有工具调用及其并行执行分组。
#[derive(Debug)]
pub struct ToolExecutionPlan {
    /// 所有工具调用
    pub tool_calls: Vec<ToolCall>,
    /// 并行执行分组（每组中的工具可并行执行，组之间按顺序执行）
    /// 内层 Vec 中的 usize 是 tool_calls 中的索引
    pub parallel_groups: Vec<Vec<usize>>,
}

/// 工具执行器 trait
#[async_trait::async_trait]
pub trait ToolExecutor: Send + Sync {
    /// 执行单个工具调用
    async fn execute(&self, call: &ToolCall) -> ToolExecutionResult;
}

/// 工具编排器
///
/// 负责分析工具依赖关系并编排执行。
pub struct ToolOrchestrator;

impl ToolOrchestrator {
    /// 分析依赖关系，生成执行计划
    ///
    /// 当前策略：
    /// - 相同名称的工具串行执行（避免竞态）
    /// - 不同名称的工具并行执行
    /// - 文件写操作总是串行执行
    pub fn plan(tool_calls: Vec<ToolCall>) -> ToolExecutionPlan {
        if tool_calls.is_empty() {
            return ToolExecutionPlan {
                tool_calls,
                parallel_groups: Vec::new(),
            };
        }

        // 写操作工具名称集合
        let write_tools: std::collections::HashSet<&str> = [
            "write",
            "edit",
            "bash",
            "notebook_edit",
        ]
        .iter()
        .copied()
        .collect();

        let mut groups: Vec<Vec<usize>> = Vec::new();
        let mut current_group: Vec<usize> = Vec::new();
        let mut current_group_names: std::collections::HashSet<String> =
            std::collections::HashSet::new();
        let mut has_write_in_group = false;

        for (i, call) in tool_calls.iter().enumerate() {
            let is_write = write_tools.contains(call.name.as_str());
            let name_conflict = current_group_names.contains(&call.name);

            // 需要新开一组的条件：
            // 1. 当前组有写操作，且新工具也是写操作
            // 2. 当前组已有同名工具
            let need_new_group =
                (has_write_in_group && is_write) || name_conflict;

            if need_new_group && !current_group.is_empty() {
                groups.push(current_group);
                current_group = Vec::new();
                current_group_names.clear();
                has_write_in_group = false;
            }

            current_group.push(i);
            current_group_names.insert(call.name.clone());
            if is_write {
                has_write_in_group = true;
            }
        }

        if !current_group.is_empty() {
            groups.push(current_group);
        }

        ToolExecutionPlan {
            tool_calls,
            parallel_groups: groups,
        }
    }

    /// 执行工具调用计划
    ///
    /// 按组顺序执行，同组内的工具并行执行。
    pub async fn execute(
        plan: &ToolExecutionPlan,
        executor: &dyn ToolExecutor,
    ) -> Vec<ToolExecutionResult> {
        let mut all_results = Vec::with_capacity(plan.tool_calls.len());

        for group in &plan.parallel_groups {
            if group.len() == 1 {
                // 单个工具，直接执行
                let call = &plan.tool_calls[group[0]];
                let start = Instant::now();
                let result = executor.execute(call).await;
                tracing::debug!(
                    tool = %call.name,
                    duration_ms = start.elapsed().as_millis() as u64,
                    is_error = result.is_error,
                    "工具执行完成"
                );
                all_results.push(result);
            } else {
                // 多个工具，并行执行
                let futures: Vec<_> = group
                    .iter()
                    .map(|&idx| {
                        let call = &plan.tool_calls[idx];
                        async move {
                            let start = Instant::now();
                            let result = executor.execute(call).await;
                            tracing::debug!(
                                tool = %call.name,
                                duration_ms = start.elapsed().as_millis() as u64,
                                is_error = result.is_error,
                                "工具执行完成（并行）"
                            );
                            result
                        }
                    })
                    .collect();

                let results = futures::future::join_all(futures).await;
                all_results.extend(results);
            }
        }

        all_results
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockExecutor;

    #[async_trait::async_trait]
    impl ToolExecutor for MockExecutor {
        async fn execute(&self, call: &ToolCall) -> ToolExecutionResult {
            ToolExecutionResult::success(
                call.id.clone(),
                call.name.clone(),
                format!("output for {}", call.name),
                10,
            )
        }
    }

    #[test]
    fn test_plan_empty() {
        let plan = ToolOrchestrator::plan(Vec::new());
        assert!(plan.tool_calls.is_empty());
        assert!(plan.parallel_groups.is_empty());
    }

    #[test]
    fn test_plan_single_tool() {
        let calls = vec![ToolCall {
            id: "1".into(),
            name: "read".into(),
            input: serde_json::json!({}),
        }];
        let plan = ToolOrchestrator::plan(calls);
        assert_eq!(plan.parallel_groups.len(), 1);
        assert_eq!(plan.parallel_groups[0], vec![0]);
    }

    #[test]
    fn test_plan_parallel_different_reads() {
        let calls = vec![
            ToolCall {
                id: "1".into(),
                name: "read".into(),
                input: serde_json::json!({"path": "a.rs"}),
            },
            ToolCall {
                id: "2".into(),
                name: "glob".into(),
                input: serde_json::json!({"pattern": "*.rs"}),
            },
        ];
        let plan = ToolOrchestrator::plan(calls);
        // 不同名称的只读工具应并行
        assert_eq!(plan.parallel_groups.len(), 1);
        assert_eq!(plan.parallel_groups[0].len(), 2);
    }

    #[test]
    fn test_plan_serial_writes() {
        let calls = vec![
            ToolCall {
                id: "1".into(),
                name: "bash".into(),
                input: serde_json::json!({}),
            },
            ToolCall {
                id: "2".into(),
                name: "write".into(),
                input: serde_json::json!({}),
            },
        ];
        let plan = ToolOrchestrator::plan(calls);
        // 写操作应串行
        assert_eq!(plan.parallel_groups.len(), 2);
    }

    #[test]
    fn test_execution_result_success() {
        let r = ToolExecutionResult::success("1".into(), "test".into(), "ok".into(), 100);
        assert!(!r.is_error);
        assert_eq!(r.output, "ok");
    }

    #[test]
    fn test_execution_result_error() {
        let r = ToolExecutionResult::error("1".into(), "test".into(), "fail".into(), 50);
        assert!(r.is_error);
        assert_eq!(r.output, "fail");
    }

    #[tokio::test]
    async fn test_execute_plan() {
        let calls = vec![
            ToolCall {
                id: "1".into(),
                name: "read".into(),
                input: serde_json::json!({}),
            },
            ToolCall {
                id: "2".into(),
                name: "glob".into(),
                input: serde_json::json!({}),
            },
        ];
        let plan = ToolOrchestrator::plan(calls);
        let executor = MockExecutor;
        let results = ToolOrchestrator::execute(&plan, &executor).await;
        assert_eq!(results.len(), 2);
        assert!(results.iter().all(|r| !r.is_error));
    }
}
