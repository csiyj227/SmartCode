//! 工具调用 Hook 集成
//!
//! 在工具调用前后执行钩子函数，支持拦截、修改和审计。

use tracing;

/// Hook 执行结果
#[derive(Debug, Clone)]
pub enum HookResult {
    /// 允许继续执行
    Allow,
    /// 阻止执行
    Block { reason: String },
    /// 修改消息后继续
    Modify { message: String },
}

impl HookResult {
    /// 是否允许继续
    pub fn is_allowed(&self) -> bool {
        !matches!(self, HookResult::Block { .. })
    }
}

/// 工具调用 Hook 运行器
pub struct ToolHookRunner;

impl ToolHookRunner {
    /// 执行 pre_tool_use hooks
    ///
    /// 在工具调用执行之前运行，可以：
    /// - 允许执行（Allow）
    /// - 阻止执行（Block）
    /// - 修改提示信息（Modify）
    pub async fn run_pre_hooks(
        tool_name: &str,
        tool_input: &serde_json::Value,
    ) -> Result<HookResult, String> {
        tracing::debug!(tool = %tool_name, "执行 pre_tool_use hook");

        // 内置安全检查
        if let Some(result) = Self::builtin_safety_check(tool_name, tool_input) {
            return Ok(result);
        }

        Ok(HookResult::Allow)
    }

    /// 执行 post_tool_use hooks
    ///
    /// 在工具调用执行之后运行，主要用于审计和状态更新。
    pub async fn run_post_hooks(
        tool_name: &str,
        tool_output: &str,
    ) -> Result<HookResult, String> {
        tracing::debug!(
            tool = %tool_name,
            output_len = tool_output.len(),
            "执行 post_tool_use hook"
        );

        // 检查输出是否包含敏感信息
        if Self::contains_sensitive_patterns(tool_output) {
            return Ok(HookResult::Modify {
                message: "输出已过滤敏感信息".to_string(),
            });
        }

        Ok(HookResult::Allow)
    }

    /// 内置安全检查
    fn builtin_safety_check(
        tool_name: &str,
        tool_input: &serde_json::Value,
    ) -> Option<HookResult> {
        // 检查危险的 bash 命令
        if tool_name == "bash" {
            if let Some(command) = tool_input.get("command").and_then(|c| c.as_str()) {
                let dangerous_patterns = [
                    "rm -rf /",
                    "rm -rf /*",
                    "mkfs.",
                    "dd if=/dev/zero",
                    "> /dev/sda",
                ];
                for pattern in &dangerous_patterns {
                    if command.contains(pattern) {
                        return Some(HookResult::Block {
                            reason: format!(
                                "检测到危险命令模式: {}",
                                pattern
                            ),
                        });
                    }
                }
            }
        }
        None
    }

    /// 检查输出是否包含敏感信息模式
    fn contains_sensitive_patterns(output: &str) -> bool {
        let patterns = [
            "-----BEGIN PRIVATE KEY-----",
            "-----BEGIN RSA PRIVATE KEY-----",
            "AKIA", // AWS access key prefix
        ];
        patterns.iter().any(|p| output.contains(p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_hook_result_is_allowed() {
        assert!(HookResult::Allow.is_allowed());
        assert!(!HookResult::Block {
            reason: "blocked".into()
        }
        .is_allowed());
        assert!(HookResult::Modify {
            message: "modified".into()
        }
        .is_allowed());
    }

    #[tokio::test]
    async fn test_pre_hooks_allow_safe_command() {
        let result = ToolHookRunner::run_pre_hooks(
            "bash",
            &json!({"command": "ls -la"}),
        )
        .await
        .unwrap();
        assert!(result.is_allowed());
    }

    #[tokio::test]
    async fn test_pre_hooks_block_dangerous_command() {
        let result = ToolHookRunner::run_pre_hooks(
            "bash",
            &json!({"command": "rm -rf /"}),
        )
        .await
        .unwrap();
        assert!(!result.is_allowed());
    }

    #[tokio::test]
    async fn test_post_hooks_normal_output() {
        let result =
            ToolHookRunner::run_post_hooks("read", "file contents here")
                .await
                .unwrap();
        assert!(matches!(result, HookResult::Allow));
    }

    #[tokio::test]
    async fn test_post_hooks_sensitive_output() {
        let result = ToolHookRunner::run_post_hooks(
            "read",
            "config: -----BEGIN PRIVATE KEY----- ...",
        )
        .await
        .unwrap();
        assert!(matches!(result, HookResult::Modify { .. }));
    }

    #[test]
    fn test_builtin_safety_check_non_bash() {
        let result = ToolHookRunner::builtin_safety_check("read", &json!({}));
        assert!(result.is_none());
    }
}
