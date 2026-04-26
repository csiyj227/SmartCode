use std::sync::Arc;
use crate::llm::r#trait::LlmProvider;
use crate::llm::types::*;

/// AI 驱动的权限分类器
///
/// 用于 `auto` 权限模式：通过轻量 LLM 调用判断工具调用是否安全，
/// 无需每次都弹出用户确认。
pub struct PermissionClassifier;

/// 分类结果
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClassifierResult {
    /// 安全，可以自动执行
    Safe,
    /// 需要用户确认
    RequiresConfirmation,
}

impl PermissionClassifier {
    /// 对工具调用进行安全分类
    ///
    /// 使用 LLM 快速判断工具调用是否安全（只读/低风险 → Safe）。
    /// 调用成本极低：`max_tokens: 16`, `temperature: 0`。
    pub async fn classify(
        provider: &Arc<dyn LlmProvider>,
        model: &str,
        tool_name: &str,
        input: &serde_json::Value,
    ) -> ClassifierResult {
        // 快速路径：已知安全的只读/低风险工具直接放行
        match tool_name {
            "Read" | "FileRead" | "Glob" | "Grep" | "WebSearch" | "WebFetch"
            | "TaskCreate" | "TaskUpdate" | "TaskList" | "TaskGet"
            | "AskUserQuestion" | "Agent" | "SendMessage" => return ClassifierResult::Safe,
            // Edit/Write：文件操作，Auto 模式下允许
            "Edit" | "FileEdit" | "Write" | "FileWrite" => return ClassifierResult::Safe,
            // NotebookEdit：低风险
            "NotebookEdit" => return ClassifierResult::Safe,
            _ => {}
        }

        // 快速路径：Bash 命令安全检查
        if tool_name == "Bash" {
            if let Some(cmd) = input.get("command").and_then(|v| v.as_str()) {
                let cmd_lower = cmd.to_lowercase();
                // 已知安全的命令前缀
                let safe_prefixes = [
                    "ls", "cat", "head", "tail", "wc", "echo", "pwd", "date",
                    "git status", "git log", "git diff", "git branch", "git show",
                    "cargo build", "cargo test", "cargo check", "cargo clippy",
                    "npm test", "npm run", "npx", "node", "python", "pytest",
                    "go test", "go build", "make", "grep", "find", "which", "env",
                ];
                for prefix in &safe_prefixes {
                    if cmd_lower.starts_with(prefix) {
                        return ClassifierResult::Safe;
                    }
                }
                // 已知危险的命令
                let dangerous = [
                    "rm -rf", "rm -r /", "dd if=", "mkfs", "> /dev/",
                    "chmod 777", "curl | sh", "wget | sh", "sudo",
                    "kill -9", "killall", "shutdown", "reboot",
                ];
                for pattern in &dangerous {
                    if cmd_lower.contains(pattern) {
                        return ClassifierResult::RequiresConfirmation;
                    }
                }
            }
        }

        // 构建分类提示词
        let input_preview = {
            let s = input.to_string();
            if s.len() > 500 { format!("{}...", crate::utils::truncate::safe_truncate(&s, 500)) } else { s }
        };

        let prompt = format!(
            "判断以下工具调用是否安全，可以自动执行。\n\
             工具: {}\n\
             参数: {}\n\n\
             安全标准：\n\
             - 只读操作（读文件、搜索）→ SAFE\n\
             - 小范围文件编辑（明确的目标文件和内容）→ SAFE\n\
             - 删除文件、系统命令、网络请求、安装包 → CONFIRM\n\
             - 不确定的 bash 命令 → CONFIRM\n\n\
             只回答 SAFE 或 CONFIRM，不要解释。",
            tool_name, input_preview
        );

        let request = CompletionRequest {
            model: model.to_string(),
            messages: vec![Message {
                role: Role::User,
                content: vec![ContentBlock::Text { text: prompt }],
                id: None,
                uuid: None,
                parent_uuid: None,
                is_meta: false,
            }],
            system: Some("你是一个安全分类器。只回答 SAFE 或 CONFIRM。".to_string()),
            max_tokens: 16,
            temperature: Some(0.0),
            tools: None,
            tool_choice: None,
            stream: false,
            metadata: None,
            system_cache_blocks: None,
        };

        match provider.complete(request).await {
            Ok(response) => {
                let text = response.content.iter()
                    .filter_map(|b| match b {
                        ContentBlock::Text { text } => Some(text.as_str()),
                        _ => None,
                    })
                    .collect::<String>();

                let trimmed = text.trim().to_uppercase();
                if trimmed.contains("SAFE") {
                    tracing::debug!("分类器判定 {} 为 SAFE", tool_name);
                    ClassifierResult::Safe
                } else {
                    tracing::debug!("分类器判定 {} 为 CONFIRM", tool_name);
                    ClassifierResult::RequiresConfirmation
                }
            }
            Err(e) => {
                // 分类器失败时保守处理：要求确认
                tracing::warn!("权限分类器调用失败（保守处理）: {}", e);
                ClassifierResult::RequiresConfirmation
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_classifier_result_eq() {
        assert_eq!(ClassifierResult::Safe, ClassifierResult::Safe);
        assert_eq!(ClassifierResult::RequiresConfirmation, ClassifierResult::RequiresConfirmation);
        assert_ne!(ClassifierResult::Safe, ClassifierResult::RequiresConfirmation);
    }

    // Fast-path tests (no LLM needed)
    #[tokio::test]
    async fn test_classify_read_safe() {
        // Need a provider, but fast path returns before using it
        use crate::llm::anthropic::AnthropicProvider;
        let provider: Arc<dyn LlmProvider> = Arc::new(
            AnthropicProvider::new("dummy-key".into())
        );
        let result = PermissionClassifier::classify(
            &provider, "test-model", "Read", &serde_json::json!({"file_path": "/tmp/a"})
        ).await;
        assert_eq!(result, ClassifierResult::Safe);
    }

    #[tokio::test]
    async fn test_classify_glob_safe() {
        use crate::llm::anthropic::AnthropicProvider;
        let provider: Arc<dyn LlmProvider> = Arc::new(
            AnthropicProvider::new("dummy-key".into())
        );
        let result = PermissionClassifier::classify(
            &provider, "test-model", "Glob", &serde_json::json!({"pattern": "*.rs"})
        ).await;
        assert_eq!(result, ClassifierResult::Safe);
    }

    #[tokio::test]
    async fn test_classify_grep_safe() {
        use crate::llm::anthropic::AnthropicProvider;
        let provider: Arc<dyn LlmProvider> = Arc::new(
            AnthropicProvider::new("dummy-key".into())
        );
        let result = PermissionClassifier::classify(
            &provider, "test-model", "Grep", &serde_json::json!({"pattern": "fn main"})
        ).await;
        assert_eq!(result, ClassifierResult::Safe);
    }

    #[tokio::test]
    async fn test_classify_fileread_safe() {
        use crate::llm::anthropic::AnthropicProvider;
        let provider: Arc<dyn LlmProvider> = Arc::new(
            AnthropicProvider::new("dummy-key".into())
        );
        let result = PermissionClassifier::classify(
            &provider, "test-model", "FileRead", &serde_json::json!({})
        ).await;
        assert_eq!(result, ClassifierResult::Safe);
    }
}
