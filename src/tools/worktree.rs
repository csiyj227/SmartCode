use async_trait::async_trait;
use serde_json::{json, Value};
use std::sync::RwLock;

use crate::agent::context::ToolUseContext;
use crate::tools::r#trait::Tool;
use crate::tools::result::ToolResult;

/// 全局 Worktree 状态
static WORKTREE_STATE: RwLock<Option<WorktreeInfo>> = RwLock::new(None);

#[derive(Debug, Clone)]
struct WorktreeInfo {
    /// worktree 目录路径
    path: String,
    /// 分支名
    branch: String,
    /// 原始工作目录
    original_cwd: String,
}

// ─── EnterWorktree 工具 ────────────────────────────

/// 创建 Git Worktree 隔离环境
///
/// 在 .smartcode/worktrees/ 下创建独立的 git worktree，
/// 基于当前 HEAD 新建分支，切换工作目录到 worktree 中。
pub struct EnterWorktreeTool;

#[async_trait]
impl Tool for EnterWorktreeTool {
    fn name(&self) -> &str { "EnterWorktree" }

    fn description(&self) -> &str {
        "创建 Git Worktree 隔离环境。在独立的工作副本中进行修改，不影响主分支。"
    }

    fn prompt(&self) -> String {
        r#"Use this tool ONLY when the user explicitly asks to work in a worktree. This tool creates an isolated git worktree and switches the current session into it.

When to Use:
- The user explicitly says "worktree" (e.g., "start a worktree", "work in a worktree")

When NOT to Use:
- The user asks to create a branch or switch branches — use git commands instead
- The user asks to fix a bug or work on a feature — use normal git workflow unless they specifically mention worktrees

Requirements:
- Must be in a git repository
- Must not already be in a worktree"#.to_string()
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "name": {
                    "type": "string",
                    "description": "Worktree 名称（可选，默认随机生成）"
                }
            }
        })
    }

    async fn call(&self, input: Value, context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        // 检查是否已在 worktree 中
        if WORKTREE_STATE.read().unwrap().is_some() {
            return Ok(ToolResult::error("已经在 Worktree 中。请先使用 ExitWorktree 退出。"));
        }

        // 检查是否为 git 仓库
        let git_check = tokio::process::Command::new("git")
            .args(["rev-parse", "--git-dir"])
            .current_dir(&context.cwd)
            .output()
            .await?;

        if !git_check.status.success() {
            return Ok(ToolResult::error("当前目录不是 Git 仓库"));
        }

        // 生成名称和分支
        let name = input["name"].as_str()
            .map(String::from)
            .unwrap_or_else(|| format!("wt-{}", &uuid::Uuid::new_v4().to_string()[..8]));

        let branch_name = format!("smartcode/{}", name);
        let worktree_dir = format!("{}/.smartcode/worktrees/{}", context.cwd, name);

        // 创建目录
        tokio::fs::create_dir_all(&format!("{}/.smartcode/worktrees", context.cwd)).await?;

        // 创建 worktree
        let output = tokio::process::Command::new("git")
            .args(["worktree", "add", "-b", &branch_name, &worktree_dir])
            .current_dir(&context.cwd)
            .output()
            .await?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Ok(ToolResult::error(format!("创建 Worktree 失败: {}", stderr)));
        }

        // 保存状态
        let info = WorktreeInfo {
            path: worktree_dir.clone(),
            branch: branch_name.clone(),
            original_cwd: context.cwd.clone(),
        };
        *WORKTREE_STATE.write().unwrap() = Some(info);

        tracing::info!("创建 Worktree: {} (分支: {})", worktree_dir, branch_name);

        Ok(ToolResult::success(format!(
            "已创建 Worktree 隔离环境：\n  路径: {}\n  分支: {}\n\n工作目录已切换到 worktree。使用 ExitWorktree 退出。",
            worktree_dir, branch_name
        )))
    }
}

// ─── ExitWorktree 工具 ─────────────────────────────

/// 退出 Worktree — 返回原始工作目录
pub struct ExitWorktreeTool;

#[async_trait]
impl Tool for ExitWorktreeTool {
    fn name(&self) -> &str { "ExitWorktree" }

    fn description(&self) -> &str {
        "退出 Worktree 隔离环境，返回原始工作目录。可选择保留或删除 worktree。"
    }

    fn prompt(&self) -> String {
        r#"Exit a worktree session created by EnterWorktree and return the session to the original working directory.

When to Use:
- The user explicitly asks to "exit the worktree", "leave the worktree", "go back"
- Do NOT call this proactively — only when the user asks

Parameters:
- action (required): "keep" leaves the worktree on disk; "remove" deletes the worktree and branch
- discard_changes (optional): set true to force-remove a worktree with uncommitted changes"#.to_string()
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "enum": ["keep", "remove"],
                    "description": "keep=保留 worktree，remove=删除 worktree 和分支"
                },
                "discard_changes": {
                    "type": "boolean",
                    "description": "为 true 时强制删除有未提交变更的 worktree"
                }
            },
            "required": ["action"]
        })
    }

    async fn call(&self, input: Value, _context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let info = WORKTREE_STATE.read().unwrap().clone();
        let info = match info {
            Some(i) => i,
            None => return Ok(ToolResult::error("当前不在 Worktree 中")),
        };

        let action = input["action"].as_str().unwrap_or("keep");

        match action {
            "remove" => {
                let discard = input["discard_changes"].as_bool().unwrap_or(false);

                // 检查未提交变更
                if !discard {
                    let status = tokio::process::Command::new("git")
                        .args(["status", "--porcelain"])
                        .current_dir(&info.path)
                        .output()
                        .await?;
                    let changes = String::from_utf8_lossy(&status.stdout);
                    if !changes.trim().is_empty() {
                        return Ok(ToolResult::error(format!(
                            "Worktree 有未提交的变更：\n{}\n\n设置 discard_changes: true 强制删除，或先提交变更。",
                            changes
                        )));
                    }
                }

                // 删除 worktree
                let output = tokio::process::Command::new("git")
                    .args(["worktree", "remove", &info.path, "--force"])
                    .current_dir(&info.original_cwd)
                    .output()
                    .await?;

                if !output.status.success() {
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    return Ok(ToolResult::error(format!("删除 Worktree 失败: {}", stderr)));
                }

                // 删除分支
                let _ = tokio::process::Command::new("git")
                    .args(["branch", "-D", &info.branch])
                    .current_dir(&info.original_cwd)
                    .output()
                    .await;

                *WORKTREE_STATE.write().unwrap() = None;
                Ok(ToolResult::success(format!(
                    "已删除 Worktree 和分支 {}。工作目录恢复到: {}",
                    info.branch, info.original_cwd
                )))
            }
            "keep" => {
                *WORKTREE_STATE.write().unwrap() = None;
                Ok(ToolResult::success(format!(
                    "已退出 Worktree（保留）。\n  路径: {}\n  分支: {}\n工作目录恢复到: {}",
                    info.path, info.branch, info.original_cwd
                )))
            }
            _ => Ok(ToolResult::error(format!("无效的 action: {}", action))),
        }
    }
}

/// 检查是否在 worktree 中
pub fn is_in_worktree() -> bool {
    WORKTREE_STATE.read().unwrap().is_some()
}

/// 获取当前 worktree 路径（如果在 worktree 中）
pub fn current_worktree_path() -> Option<String> {
    WORKTREE_STATE.read().unwrap().as_ref().map(|i| i.path.clone())
}

/// 获取原始工作目录（如果在 worktree 中）
pub fn original_cwd() -> Option<String> {
    WORKTREE_STATE.read().unwrap().as_ref().map(|i| i.original_cwd.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cleanup_worktree_state() {
        *WORKTREE_STATE.write().unwrap() = None;
    }

    // ── EnterWorktreeTool metadata ──

    #[test]
    fn test_enter_worktree_name() {
        let tool = EnterWorktreeTool;
        assert_eq!(tool.name(), "EnterWorktree");
    }

    #[test]
    fn test_enter_worktree_description_nonempty() {
        let tool = EnterWorktreeTool;
        assert!(!tool.description().is_empty());
    }

    #[test]
    fn test_enter_worktree_prompt_mentions_worktree() {
        let tool = EnterWorktreeTool;
        assert!(tool.prompt().contains("worktree"));
    }

    #[test]
    fn test_enter_worktree_schema() {
        let tool = EnterWorktreeTool;
        let schema = tool.input_schema();
        assert_eq!(schema["type"], "object");
        assert!(schema["properties"]["name"].is_object());
    }

    // ── ExitWorktreeTool metadata ──

    #[test]
    fn test_exit_worktree_name() {
        let tool = ExitWorktreeTool;
        assert_eq!(tool.name(), "ExitWorktree");
    }

    #[test]
    fn test_exit_worktree_prompt_mentions_worktree() {
        let tool = ExitWorktreeTool;
        assert!(tool.prompt().contains("worktree"));
    }

    #[test]
    fn test_exit_worktree_schema() {
        let tool = ExitWorktreeTool;
        let schema = tool.input_schema();
        assert_eq!(schema["type"], "object");
        assert!(schema["properties"]["action"]["enum"].is_array());
        let required = schema["required"].as_array().unwrap();
        assert!(required.contains(&json!("action")));
    }

    // ── State helpers ──

    #[test]
    fn test_is_in_worktree_initially_false() {
        cleanup_worktree_state();
        assert!(!is_in_worktree());
    }

    #[test]
    fn test_current_worktree_path_none() {
        cleanup_worktree_state();
        assert!(current_worktree_path().is_none());
    }

    #[test]
    fn test_original_cwd_none() {
        cleanup_worktree_state();
        assert!(original_cwd().is_none());
    }

    #[test]
    fn test_worktree_state_set_and_get() {
        cleanup_worktree_state();
        *WORKTREE_STATE.write().unwrap() = Some(WorktreeInfo {
            path: "/tmp/wt-test".to_string(),
            branch: "smartcode/test-branch".to_string(),
            original_cwd: "/home/user/project".to_string(),
        });
        assert!(is_in_worktree());
        assert_eq!(current_worktree_path(), Some("/tmp/wt-test".to_string()));
        assert_eq!(original_cwd(), Some("/home/user/project".to_string()));
        cleanup_worktree_state();
    }

    #[test]
    fn test_worktree_state_thread_safety() {
        cleanup_worktree_state();
        let handles: Vec<_> = (0..5).map(|i| {
            std::thread::spawn(move || {
                let _ = is_in_worktree();
                let _ = current_worktree_path();
                let _ = original_cwd();
                if i == 0 {
                    *WORKTREE_STATE.write().unwrap() = Some(WorktreeInfo {
                        path: format!("/tmp/wt-{}", i),
                        branch: format!("branch-{}", i),
                        original_cwd: "/tmp".to_string(),
                    });
                }
            })
        }).collect();
        for h in handles {
            h.join().unwrap();
        }
        cleanup_worktree_state();
    }
}
