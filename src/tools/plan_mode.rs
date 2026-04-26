use async_trait::async_trait;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::agent::context::ToolUseContext;
use crate::tools::r#trait::Tool;
use crate::tools::result::ToolResult;

/// 全局计划模式状态
static IN_PLAN_MODE: AtomicBool = AtomicBool::new(false);

pub fn is_in_plan_mode() -> bool {
    IN_PLAN_MODE.load(Ordering::Relaxed)
}

pub fn set_plan_mode(active: bool) {
    IN_PLAN_MODE.store(active, Ordering::Relaxed);
}

/// 获取当前计划文件路径
pub fn current_plan_path(cwd: &str) -> String {
    format!("{}/.smartcode/plans/current_plan.md", cwd)
}

// ─── EnterPlanMode 工具 ────────────────────────────

/// 进入计划模式 — 切换为"仅探索 + 规划"状态
///
/// 在计划模式中：
/// - 允许：Glob、Grep、Read、WebFetch、WebSearch、Agent
/// - 禁止：Edit、Write、NotebookEdit（防止意外修改）
/// - 生成计划文件到 .smartcode/plans/
pub struct EnterPlanModeTool;

#[async_trait]
impl Tool for EnterPlanModeTool {
    fn name(&self) -> &str { "EnterPlanMode" }

    fn description(&self) -> &str {
        "进入计划模式，切换为探索和规划状态。在此模式下只能读取和搜索，不能修改文件。"
    }

    fn prompt(&self) -> String {
        r#"Use this tool proactively when you're about to start a non-trivial implementation task. Getting user sign-off on your approach before writing code prevents wasted effort and ensures alignment.

When to use: New feature implementation, multiple valid approaches, code modifications affecting existing behavior, architectural decisions, multi-file changes, unclear requirements.

When NOT to use: Single-line fixes, trivial tasks, tasks with very specific detailed instructions, pure research/exploration tasks.

In plan mode, you'll:
1. Thoroughly explore the codebase using Glob, Grep, and Read tools
2. Understand existing patterns and architecture
3. Design an implementation approach
4. Present your plan to the user for approval
5. Exit plan mode with ExitPlanMode when ready to implement"#.to_string()
    }

    fn input_schema(&self) -> Value {
        json!({ "type": "object", "properties": {} })
    }

    fn is_read_only(&self, _input: &Value) -> bool { true }

    async fn call(&self, _input: Value, context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        if is_in_plan_mode() {
            return Ok(ToolResult::error("已经处于计划模式中"));
        }

        set_plan_mode(true);

        // 创建计划目录
        let plans_dir = format!("{}/.smartcode/plans", context.cwd);
        let _ = tokio::fs::create_dir_all(&plans_dir).await;

        let plan_path = current_plan_path(&context.cwd);

        tracing::info!("进入计划模式，计划文件: {}", plan_path);
        Ok(ToolResult::success(format!(
            "已进入计划模式。现在可以探索代码库并设计实现方案。\n\
             请将计划写入: {}\n\
             使用 ExitPlanMode 提交计划供用户审批。\n\
             当前模式下禁止 Edit/Write/NotebookEdit 操作。",
            plan_path
        )))
    }
}

// ─── ExitPlanMode 工具 ─────────────────────────────

/// 退出计划模式 — 提交计划供用户审批
pub struct ExitPlanModeTool;

#[async_trait]
impl Tool for ExitPlanModeTool {
    fn name(&self) -> &str { "ExitPlanMode" }

    fn description(&self) -> &str {
        "退出计划模式，提交计划供用户审批。审批通过后切回正常模式开始实施。"
    }

    fn prompt(&self) -> String {
        r#"Use this tool when you are in plan mode and have finished writing your plan to the plan file and are ready for user approval.

- You should have already written your plan to the plan file
- This tool signals that you're done planning and ready for the user to review and approve
- Only use this tool when the task requires planning the implementation steps of a task that requires writing code
- Do NOT use AskUserQuestion to ask "Is this plan okay?" - that's exactly what THIS tool does
- IMPORTANT: Do not reference "the plan" in your questions because the user cannot see the plan until you call ExitPlanMode"#.to_string()
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "allowedPrompts": {
                    "type": "array",
                    "description": "实施计划所需的预授权操作类别",
                    "items": {
                        "type": "object",
                        "properties": {
                            "tool": { "type": "string" },
                            "prompt": { "type": "string" }
                        },
                        "required": ["tool", "prompt"]
                    }
                }
            }
        })
    }

    fn is_read_only(&self, _input: &Value) -> bool { true }

    async fn call(&self, input: Value, _context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        if !is_in_plan_mode() {
            return Ok(ToolResult::error("当前不在计划模式中"));
        }

        set_plan_mode(false);

        let allowed_prompts = input["allowedPrompts"].as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|p| {
                        let tool = p["tool"].as_str()?;
                        let prompt = p["prompt"].as_str()?;
                        Some(format!("  - {}: {}", tool, prompt))
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default();

        let mut result = "已退出计划模式，等待用户审批。".to_string();
        if !allowed_prompts.is_empty() {
            result.push_str(&format!("\n\n请求预授权的操作：\n{}", allowed_prompts));
        }

        tracing::info!("退出计划模式");
        Ok(ToolResult::success(result))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_plan_mode_default_off() {
        set_plan_mode(false); // Reset
        assert!(!is_in_plan_mode());
    }

    #[test]
    fn test_plan_mode_toggle() {
        set_plan_mode(true);
        assert!(is_in_plan_mode());
        set_plan_mode(false);
        assert!(!is_in_plan_mode());
    }

    #[test]
    fn test_current_plan_path() {
        let path = current_plan_path("/home/user/project");
        assert_eq!(path, "/home/user/project/.smartcode/plans/current_plan.md");
    }

    #[test]
    fn test_enter_plan_mode_tool_metadata() {
        let tool = EnterPlanModeTool;
        assert_eq!(tool.name(), "EnterPlanMode");
        assert!(tool.is_read_only(&json!({})));
        assert!(!tool.description().is_empty());
        assert!(tool.prompt().contains("plan mode"));
    }

    #[test]
    fn test_exit_plan_mode_tool_metadata() {
        let tool = ExitPlanModeTool;
        assert_eq!(tool.name(), "ExitPlanMode");
        assert!(tool.is_read_only(&json!({})));
    }

    #[test]
    fn test_enter_plan_mode_schema() {
        let tool = EnterPlanModeTool;
        let schema = tool.input_schema();
        assert_eq!(schema["type"], "object");
    }

    #[test]
    fn test_exit_plan_mode_schema() {
        let tool = ExitPlanModeTool;
        let schema = tool.input_schema();
        assert_eq!(schema["type"], "object");
        assert!(schema["properties"]["allowedPrompts"].is_object());
    }

    #[test]
    fn test_exit_plan_mode_allowed_prompts_schema_items() {
        let tool = ExitPlanModeTool;
        let schema = tool.input_schema();
        let items = &schema["properties"]["allowedPrompts"]["items"];
        assert_eq!(items["type"], "object");
        let required = items["required"].as_array().unwrap();
        assert!(required.contains(&json!("tool")));
        assert!(required.contains(&json!("prompt")));
    }

    #[test]
    fn test_plan_mode_path_formats() {
        assert!(current_plan_path("/tmp").ends_with("current_plan.md"));
        assert!(current_plan_path("/home/user").contains(".smartcode/plans/"));
        // Path should be absolute
        let path = current_plan_path("/root");
        assert!(path.starts_with('/'));
    }

    #[test]
    fn test_plan_mode_state_thread_safe() {
        // Ensure toggle from multiple threads doesn't panic
        let handles: Vec<_> = (0..10).map(|i| {
            std::thread::spawn(move || {
                set_plan_mode(i % 2 == 0);
                let _ = is_in_plan_mode();
            })
        }).collect();
        for h in handles {
            h.join().unwrap();
        }
        set_plan_mode(false); // cleanup
    }
}
