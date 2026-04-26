use std::sync::Arc;
use crate::llm::r#trait::LlmProvider;
use crate::llm::types::*;
use super::project::MemoryType;

/// 自动记忆提取器
///
/// 在每次助手回复后分析对话内容，
/// 使用轻量 LLM 调用识别值得记忆的信息。
pub struct AutoMemoryExtractor;

/// 提取出的记忆候选
#[derive(Debug, Clone)]
pub struct ExtractedMemory {
    /// 记忆内容
    pub content: String,
    /// 置信度（0.0 - 1.0）
    pub confidence: f32,
    /// 建议的记忆类型
    pub suggested_type: MemoryType,
    /// 建议的名称（文件名用）
    pub suggested_name: String,
}

impl AutoMemoryExtractor {
    /// 分析最近的对话轮次，提取潜在记忆
    ///
    /// 只分析最近 2 条消息（用户问题 + 助手回复），
    /// 使用低成本 LLM 调用识别四类记忆。
    pub async fn extract(
        provider: &Arc<dyn LlmProvider>,
        model: &str,
        messages: &[Message],
    ) -> Vec<ExtractedMemory> {
        // 至少需要 2 条消息
        if messages.len() < 2 {
            return Vec::new();
        }

        // 取最近 2 条消息
        let recent = &messages[messages.len().saturating_sub(2)..];
        let conversation_text = Self::format_recent_messages(recent);

        if conversation_text.trim().is_empty() {
            return Vec::new();
        }

        let prompt = format!(
            "分析以下对话片段，判断是否包含值得长期记忆的信息。\n\n\
             记忆类型：\n\
             - user: 关于用户角色、偏好、技能的信息\n\
             - feedback: 用户对工作方式的反馈或纠正\n\
             - project: 项目背景、决策、约束\n\
             - reference: 外部资源链接或位置\n\n\
             对话内容：\n{}\n\n\
             如果有值得记忆的信息，返回 JSON 数组：\n\
             [{{\"name\": \"简短名称\", \"content\": \"记忆内容\", \"type\": \"user|feedback|project|reference\", \"confidence\": 0.8}}]\n\
             如果没有值得记忆的信息，返回空数组 []。\n\
             只返回 JSON，不要解释。",
            conversation_text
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
            system: Some("你是一个记忆提取助手。只返回 JSON 数组，不要包含其他文本。".to_string()),
            max_tokens: 512,
            temperature: Some(0.0),
            tools: None,
            tool_choice: None,
            stream: false,
            metadata: None,
            system_cache_blocks: None,
        };

        match provider.complete(request).await {
            Ok(response) => Self::parse_response(&response),
            Err(e) => {
                tracing::debug!("记忆提取失败（跳过）: {}", e);
                Vec::new()
            }
        }
    }

    /// 格式化最近消息为文本
    fn format_recent_messages(messages: &[Message]) -> String {
        let mut text = String::new();
        for msg in messages {
            let role = match msg.role {
                Role::User => "用户",
                Role::Assistant => "助手",
                Role::System => "系统",
            };
            for block in &msg.content {
                if let ContentBlock::Text { text: t } = block {
                    text.push_str(&format!("[{}]: {}\n", role, t));
                }
            }
        }
        text
    }

    /// 解析 LLM 响应为 ExtractedMemory 列表
    fn parse_response(response: &CompletionResponse) -> Vec<ExtractedMemory> {
        let text: String = response.content.iter()
            .filter_map(|b| match b {
                ContentBlock::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect();

        let trimmed = text.trim();

        // 尝试解析 JSON 数组
        let items: Vec<serde_json::Value> = match serde_json::from_str(trimmed) {
            Ok(arr) => arr,
            Err(_) => {
                // 尝试从文本中提取 JSON（可能有前后缀）
                if let Some(start) = trimmed.find('[') {
                    if let Some(end) = trimmed.rfind(']') {
                        serde_json::from_str(&trimmed[start..=end]).unwrap_or_default()
                    } else {
                        Vec::new()
                    }
                } else {
                    Vec::new()
                }
            }
        };

        items.into_iter()
            .filter_map(|item| {
                let content = item.get("content")?.as_str()?.to_string();
                let type_str = item.get("type")?.as_str()?;
                let confidence = item.get("confidence")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.5) as f32;
                let name = item.get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("unnamed")
                    .to_string();

                // 过滤低置信度
                if confidence < 0.7 {
                    return None;
                }

                let suggested_type = MemoryType::from_str(type_str)
                    .unwrap_or(MemoryType::Project);

                Some(ExtractedMemory {
                    content,
                    confidence,
                    suggested_type,
                    suggested_name: name,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn make_message(role: Role, text: &str) -> Message {
        Message {
            role,
            content: vec![ContentBlock::Text { text: text.to_string() }],
            id: None,
            uuid: None,
            parent_uuid: None,
            is_meta: false,
        }
    }

    #[test]
    fn test_format_recent_messages() {
        let messages = vec![
            make_message(Role::User, "What is Rust?"),
            make_message(Role::Assistant, "A systems programming language."),
        ];
        let text = AutoMemoryExtractor::format_recent_messages(&messages);
        assert!(text.contains("[用户]: What is Rust?"));
        assert!(text.contains("[助手]: A systems programming language."));
    }

    #[test]
    fn test_format_empty_messages() {
        let text = AutoMemoryExtractor::format_recent_messages(&[]);
        assert!(text.is_empty());
    }

    #[test]
    fn test_format_system_message() {
        let messages = vec![make_message(Role::System, "You are helpful.")];
        let text = AutoMemoryExtractor::format_recent_messages(&messages);
        assert!(text.contains("[系统]"));
    }

    #[test]
    fn test_parse_response_valid() {
        let response = CompletionResponse {
            id: "msg_1".into(),
            model: "test".into(),
            content: vec![ContentBlock::Text {
                text: r#"[{"name": "user_role", "content": "Senior Rust developer", "type": "user", "confidence": 0.9}]"#.into(),
            }],
            stop_reason: None,
            usage: Usage::default(),
        };
        let memories = AutoMemoryExtractor::parse_response(&response);
        assert_eq!(memories.len(), 1);
        assert_eq!(memories[0].suggested_name, "user_role");
        assert_eq!(memories[0].content, "Senior Rust developer");
        assert_eq!(memories[0].suggested_type, MemoryType::User);
        assert!(memories[0].confidence > 0.8);
    }

    #[test]
    fn test_parse_response_empty_array() {
        let response = CompletionResponse {
            id: "msg_1".into(),
            model: "test".into(),
            content: vec![ContentBlock::Text { text: "[]".into() }],
            stop_reason: None,
            usage: Usage::default(),
        };
        let memories = AutoMemoryExtractor::parse_response(&response);
        assert!(memories.is_empty());
    }

    #[test]
    fn test_parse_response_low_confidence_filtered() {
        let response = CompletionResponse {
            id: "msg_1".into(),
            model: "test".into(),
            content: vec![ContentBlock::Text {
                text: r#"[{"name": "maybe", "content": "Uncertain info", "type": "project", "confidence": 0.3}]"#.into(),
            }],
            stop_reason: None,
            usage: Usage::default(),
        };
        let memories = AutoMemoryExtractor::parse_response(&response);
        assert!(memories.is_empty()); // confidence < 0.7 filtered
    }

    #[test]
    fn test_parse_response_with_surrounding_text() {
        let response = CompletionResponse {
            id: "msg_1".into(),
            model: "test".into(),
            content: vec![ContentBlock::Text {
                text: r#"Here is the result: [{"name": "test", "content": "value", "type": "feedback", "confidence": 0.85}] done."#.into(),
            }],
            stop_reason: None,
            usage: Usage::default(),
        };
        let memories = AutoMemoryExtractor::parse_response(&response);
        assert_eq!(memories.len(), 1);
        assert_eq!(memories[0].suggested_type, MemoryType::Feedback);
    }

    #[test]
    fn test_parse_response_invalid_json() {
        let response = CompletionResponse {
            id: "msg_1".into(),
            model: "test".into(),
            content: vec![ContentBlock::Text { text: "Not valid JSON at all".into() }],
            stop_reason: None,
            usage: Usage::default(),
        };
        let memories = AutoMemoryExtractor::parse_response(&response);
        assert!(memories.is_empty());
    }

    #[test]
    fn test_parse_response_missing_fields() {
        let response = CompletionResponse {
            id: "msg_1".into(),
            model: "test".into(),
            content: vec![ContentBlock::Text {
                text: r#"[{"name": "test"}]"#.into(), // missing content and type
            }],
            stop_reason: None,
            usage: Usage::default(),
        };
        let memories = AutoMemoryExtractor::parse_response(&response);
        assert!(memories.is_empty()); // filter_map returns None for missing fields
    }

    #[test]
    fn test_parse_response_multiple_items() {
        let response = CompletionResponse {
            id: "msg_1".into(),
            model: "test".into(),
            content: vec![ContentBlock::Text {
                text: r#"[
                    {"name": "a", "content": "aaa", "type": "user", "confidence": 0.9},
                    {"name": "b", "content": "bbb", "type": "reference", "confidence": 0.8}
                ]"#.into(),
            }],
            stop_reason: None,
            usage: Usage::default(),
        };
        let memories = AutoMemoryExtractor::parse_response(&response);
        assert_eq!(memories.len(), 2);
    }
}
