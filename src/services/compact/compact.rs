//! 消息压缩核心逻辑
//!
//! 通过摘要替换历史消息来减少上下文长度，同时保留最近的消息完整性。

use std::pin::Pin;

/// 压缩配置
#[derive(Debug, Clone)]
pub struct CompactConfig {
    /// 保留的最近消息数
    pub keep_recent: usize,
    /// 最大摘要长度（token 数）
    pub max_summary_tokens: usize,
    /// 自定义摘要指令
    pub custom_instructions: Option<String>,
}

impl Default for CompactConfig {
    fn default() -> Self {
        Self {
            keep_recent: 4,
            max_summary_tokens: 2000,
            custom_instructions: None,
        }
    }
}

/// 压缩结果
#[derive(Debug)]
pub struct CompactResult {
    /// 压缩后的消息列表
    pub messages: Vec<serde_json::Value>,
    /// 摘要文本
    pub summary: String,
    /// 移除的消息数
    pub removed_count: usize,
    /// 节省的预估 token 数
    pub tokens_saved: usize,
}

/// 构建摘要提示词
fn build_summary_prompt(
    messages_text: &str,
    config: &CompactConfig,
) -> String {
    let base = format!(
        "请将以下对话历史压缩为简洁的摘要。保留关键信息、决策和上下文。\
        摘要应不超过 {} 个 token。\n\n",
        config.max_summary_tokens
    );

    let custom = if let Some(ref instructions) = config.custom_instructions {
        format!("额外要求: {}\n\n", instructions)
    } else {
        String::new()
    };

    format!("{}{}对话历史:\n{}", base, custom, messages_text)
}

/// 将消息列表转换为纯文本（用于摘要输入）
fn messages_to_text(messages: &[serde_json::Value]) -> String {
    let mut text = String::new();
    for msg in messages {
        let role = msg
            .get("role")
            .and_then(|r| r.as_str())
            .unwrap_or("unknown");
        let content = extract_text_content(msg);
        if !content.is_empty() {
            text.push_str(&format!("[{}]: {}\n", role, content));
        }
    }
    text
}

/// 提取消息的文本内容
fn extract_text_content(msg: &serde_json::Value) -> String {
    match msg.get("content") {
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(serde_json::Value::Array(arr)) => {
            let mut parts = Vec::new();
            for block in arr {
                if let Some(text) = block.get("text").and_then(|t| t.as_str()) {
                    parts.push(text.to_string());
                }
                if block.get("type").and_then(|t| t.as_str()) == Some("tool_use") {
                    let name = block
                        .get("name")
                        .and_then(|n| n.as_str())
                        .unwrap_or("unknown");
                    parts.push(format!("[tool_use: {}]", name));
                }
            }
            parts.join(" ")
        }
        _ => String::new(),
    }
}

/// 估算文本的 token 数（粗略：4 字符 ~= 1 token）
fn rough_token_estimate(text: &str) -> usize {
    text.len() / 4 + 1
}

/// 执行消息压缩
///
/// # 参数
/// - `messages`: 待压缩的消息列表
/// - `config`: 压缩配置
/// - `summarize_fn`: 异步摘要函数（输入文本，返回摘要）
///
/// # 返回
/// 压缩结果，包含新的消息列表和摘要
pub async fn compact_messages(
    messages: &[serde_json::Value],
    config: &CompactConfig,
    summarize_fn: &dyn Fn(
        &str,
    ) -> Pin<
        Box<dyn std::future::Future<Output = anyhow::Result<String>> + Send + '_>,
    >,
) -> anyhow::Result<CompactResult> {
    let total = messages.len();

    // 如果消息数不超过 keep_recent，无需压缩
    if total <= config.keep_recent {
        return Ok(CompactResult {
            messages: messages.to_vec(),
            summary: String::new(),
            removed_count: 0,
            tokens_saved: 0,
        });
    }

    let split_point = total - config.keep_recent;
    let to_compact = &messages[..split_point];
    let to_keep = &messages[split_point..];

    // 计算被压缩消息的 token 数
    let compact_text = messages_to_text(to_compact);
    let original_tokens = rough_token_estimate(&compact_text);

    // 生成摘要
    let prompt = build_summary_prompt(&compact_text, config);
    let summary = summarize_fn(&prompt).await?;
    let summary_tokens = rough_token_estimate(&summary);

    // 构建压缩后的消息列表
    let mut result_messages = Vec::with_capacity(1 + to_keep.len());

    // 插入摘要作为系统/用户消息
    let summary_message = serde_json::json!({
        "role": "user",
        "content": format!("[对话历史摘要]\n{}", summary)
    });
    result_messages.push(summary_message);

    // 确保第一条保留消息不是 assistant 消息开头（API 要求 user 先发）
    // 如果需要，添加一个过渡消息
    if let Some(first_kept) = to_keep.first() {
        if first_kept.get("role").and_then(|r| r.as_str()) == Some("assistant") {
            result_messages.push(serde_json::json!({
                "role": "user",
                "content": "请继续。"
            }));
        }
    }

    result_messages.extend(to_keep.iter().cloned());

    let tokens_saved = if original_tokens > summary_tokens {
        original_tokens - summary_tokens
    } else {
        0
    };

    Ok(CompactResult {
        messages: result_messages,
        summary,
        removed_count: split_point,
        tokens_saved,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn mock_summarize(
        input: &str,
    ) -> Pin<Box<dyn std::future::Future<Output = anyhow::Result<String>> + Send + '_>> {
        let summary = format!("摘要: {} 字符的对话", input.len());
        Box::pin(async move { Ok(summary) })
    }

    #[test]
    fn test_default_config() {
        let config = CompactConfig::default();
        assert_eq!(config.keep_recent, 4);
        assert_eq!(config.max_summary_tokens, 2000);
        assert!(config.custom_instructions.is_none());
    }

    #[test]
    fn test_messages_to_text() {
        let messages = vec![
            json!({"role": "user", "content": "Hello"}),
            json!({"role": "assistant", "content": "Hi there"}),
        ];
        let text = messages_to_text(&messages);
        assert!(text.contains("[user]: Hello"));
        assert!(text.contains("[assistant]: Hi there"));
    }

    #[test]
    fn test_extract_text_content_string() {
        let msg = json!({"role": "user", "content": "test message"});
        assert_eq!(extract_text_content(&msg), "test message");
    }

    #[test]
    fn test_extract_text_content_array() {
        let msg = json!({
            "role": "assistant",
            "content": [
                {"type": "text", "text": "Hello"},
                {"type": "tool_use", "name": "bash", "id": "1", "input": {}}
            ]
        });
        let text = extract_text_content(&msg);
        assert!(text.contains("Hello"));
        assert!(text.contains("[tool_use: bash]"));
    }

    #[tokio::test]
    async fn test_compact_no_compression_needed() {
        let messages = vec![
            json!({"role": "user", "content": "Hello"}),
            json!({"role": "assistant", "content": "Hi"}),
        ];
        let config = CompactConfig::default(); // keep_recent = 4
        let result = compact_messages(&messages, &config, &mock_summarize)
            .await
            .unwrap();
        assert_eq!(result.removed_count, 0);
        assert_eq!(result.messages.len(), 2);
    }

    #[tokio::test]
    async fn test_compact_with_compression() {
        let messages: Vec<serde_json::Value> = (0..10)
            .map(|i| {
                if i % 2 == 0 {
                    json!({"role": "user", "content": format!("User message {}", i)})
                } else {
                    json!({"role": "assistant", "content": format!("Assistant response {}", i)})
                }
            })
            .collect();

        let config = CompactConfig {
            keep_recent: 4,
            max_summary_tokens: 500,
            custom_instructions: None,
        };
        let result = compact_messages(&messages, &config, &mock_summarize)
            .await
            .unwrap();
        assert_eq!(result.removed_count, 6);
        assert!(!result.summary.is_empty());
        // 压缩后的消息应包含摘要 + 保留的消息
        assert!(result.messages.len() >= 5); // 1 summary + 4 kept (+ possible transition)
    }

    #[test]
    fn test_build_summary_prompt() {
        let config = CompactConfig {
            keep_recent: 4,
            max_summary_tokens: 1000,
            custom_instructions: Some("保留代码片段".into()),
        };
        let prompt = build_summary_prompt("对话内容...", &config);
        assert!(prompt.contains("1000"));
        assert!(prompt.contains("保留代码片段"));
        assert!(prompt.contains("对话内容..."));
    }
}
