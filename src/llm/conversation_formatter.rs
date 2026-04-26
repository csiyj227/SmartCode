//! Format conversations for different LLM providers.
//!
//! Converts internal `Message` format into Anthropic or OpenAI wire formats,
//! handling role mapping, content block differences, and system message
//! placement.

use super::config::ProviderType;
use super::types::{
    AnthropicApiMessage, ContentBlock, Message, OpenAiFunctionDefinition, OpenAiMessage,
    OpenAiToolDefinition, Role, ToolDefinition,
};

/// Formatted output ready for a specific provider's API.
#[derive(Debug, Clone)]
pub struct FormattedConversation {
    /// System prompt (extracted from messages if needed).
    pub system: Option<String>,
    /// Provider-specific JSON-serializable messages.
    pub messages_json: serde_json::Value,
}

/// Formats conversations for different provider APIs.
pub struct ConversationFormatter;

impl ConversationFormatter {
    /// Format messages for Anthropic's Messages API.
    ///
    /// - System messages are extracted and returned separately.
    /// - Remaining messages keep the internal content block format.
    pub fn format_anthropic(
        system: Option<&str>,
        messages: &[Message],
    ) -> FormattedConversation {
        // Extract any system-role messages from the conversation and merge with
        // the explicit system prompt.
        let mut system_parts: Vec<String> = Vec::new();
        if let Some(s) = system {
            if !s.is_empty() {
                system_parts.push(s.to_string());
            }
        }

        let mut api_messages: Vec<AnthropicApiMessage> = Vec::new();
        for msg in messages {
            if msg.role == Role::System {
                // Anthropic doesn't support system role in messages; merge into
                // system prompt.
                for block in &msg.content {
                    if let ContentBlock::Text { text } = block {
                        system_parts.push(text.clone());
                    }
                }
            } else {
                api_messages.push(AnthropicApiMessage::from_message(msg));
            }
        }

        let system_str = if system_parts.is_empty() {
            None
        } else {
            Some(system_parts.join("\n\n"))
        };

        let messages_json = serde_json::to_value(&api_messages)
            .unwrap_or_else(|_| serde_json::Value::Array(vec![]));

        FormattedConversation {
            system: system_str,
            messages_json,
        }
    }

    /// Format messages for OpenAI's Chat Completions API.
    ///
    /// - System messages become `{"role": "system", "content": "..."}`.
    /// - Tool use/result blocks are converted to OpenAI's function call format.
    /// - Images are not directly supported and are described as text.
    pub fn format_openai(
        system: Option<&str>,
        messages: &[Message],
    ) -> FormattedConversation {
        let mut openai_messages: Vec<OpenAiMessage> = Vec::new();

        // Add system message first if present
        if let Some(s) = system {
            if !s.is_empty() {
                openai_messages.push(OpenAiMessage {
                    role: "system".into(),
                    content: Some(s.to_string()),
                    tool_calls: None,
                    tool_call_id: None,
                });
            }
        }

        for msg in messages {
            match msg.role {
                Role::System => {
                    let text = Self::extract_text_content(&msg.content);
                    if !text.is_empty() {
                        openai_messages.push(OpenAiMessage {
                            role: "system".into(),
                            content: Some(text),
                            tool_calls: None,
                            tool_call_id: None,
                        });
                    }
                }
                Role::User => {
                    // Check if this is a tool result message
                    let tool_results: Vec<&ContentBlock> = msg
                        .content
                        .iter()
                        .filter(|b| matches!(b, ContentBlock::ToolResult { .. }))
                        .collect();

                    if !tool_results.is_empty() {
                        // Convert each tool result to an OpenAI tool message
                        for block in tool_results {
                            if let ContentBlock::ToolResult {
                                tool_use_id,
                                content,
                                ..
                            } = block
                            {
                                openai_messages.push(OpenAiMessage {
                                    role: "tool".into(),
                                    content: Some(content.clone()),
                                    tool_calls: None,
                                    tool_call_id: Some(tool_use_id.clone()),
                                });
                            }
                        }
                    } else {
                        let text = Self::extract_text_content(&msg.content);
                        openai_messages.push(OpenAiMessage {
                            role: "user".into(),
                            content: Some(text),
                            tool_calls: None,
                            tool_call_id: None,
                        });
                    }
                }
                Role::Assistant => {
                    let text = Self::extract_text_content(&msg.content);
                    let tool_calls = Self::extract_openai_tool_calls(&msg.content);

                    openai_messages.push(OpenAiMessage {
                        role: "assistant".into(),
                        content: if text.is_empty() { None } else { Some(text) },
                        tool_calls: if tool_calls.is_empty() {
                            None
                        } else {
                            Some(tool_calls)
                        },
                        tool_call_id: None,
                    });
                }
            }
        }

        let messages_json = serde_json::to_value(&openai_messages)
            .unwrap_or_else(|_| serde_json::Value::Array(vec![]));

        FormattedConversation {
            system: None, // System is embedded in messages for OpenAI
            messages_json,
        }
    }

    /// Format based on provider type.
    pub fn format(
        provider: ProviderType,
        system: Option<&str>,
        messages: &[Message],
    ) -> FormattedConversation {
        match provider {
            ProviderType::Anthropic => Self::format_anthropic(system, messages),
            ProviderType::OpenAi => Self::format_openai(system, messages),
        }
    }

    /// Convert internal ToolDefinition to OpenAI format.
    pub fn tool_to_openai(tool: &ToolDefinition) -> OpenAiToolDefinition {
        OpenAiToolDefinition {
            tool_type: "function".into(),
            function: OpenAiFunctionDefinition {
                name: tool.name.clone(),
                description: tool.description.clone(),
                parameters: tool.input_schema.clone(),
            },
        }
    }

    /// Convert a batch of tool definitions to OpenAI format.
    pub fn tools_to_openai(tools: &[ToolDefinition]) -> Vec<OpenAiToolDefinition> {
        tools.iter().map(Self::tool_to_openai).collect()
    }

    /// Map internal Role to OpenAI role string.
    pub fn role_to_openai_str(role: Role) -> &'static str {
        match role {
            Role::User => "user",
            Role::Assistant => "assistant",
            Role::System => "system",
        }
    }

    // ─── Internal helpers ───

    fn extract_text_content(blocks: &[ContentBlock]) -> String {
        blocks
            .iter()
            .filter_map(|b| match b {
                ContentBlock::Text { text } => Some(text.as_str()),
                ContentBlock::Image { .. } => Some("[image]"),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("")
    }

    fn extract_openai_tool_calls(
        blocks: &[ContentBlock],
    ) -> Vec<super::types::OpenAiToolCall> {
        blocks
            .iter()
            .filter_map(|b| match b {
                ContentBlock::ToolUse { id, name, input } => {
                    Some(super::types::OpenAiToolCall {
                        id: id.clone(),
                        call_type: "function".into(),
                        function: super::types::OpenAiFunction {
                            name: name.clone(),
                            arguments: input.to_string(),
                        },
                    })
                }
                _ => None,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::types::*;
    use serde_json::json;

    fn text_msg(role: Role, text: &str) -> Message {
        Message {
            role,
            content: vec![ContentBlock::Text {
                text: text.to_string(),
            }],
            id: None,
            uuid: None,
            parent_uuid: None,
            is_meta: false,
        }
    }

    #[test]
    fn test_format_anthropic_basic() {
        let messages = vec![
            text_msg(Role::User, "Hello"),
            text_msg(Role::Assistant, "Hi there"),
        ];
        let formatted = ConversationFormatter::format_anthropic(Some("Be helpful"), &messages);
        assert_eq!(formatted.system.as_deref(), Some("Be helpful"));
        let arr = formatted.messages_json.as_array().unwrap();
        assert_eq!(arr.len(), 2);
        assert_eq!(arr[0]["role"], "user");
        assert_eq!(arr[1]["role"], "assistant");
    }

    #[test]
    fn test_format_anthropic_extracts_system_role() {
        let messages = vec![
            text_msg(Role::System, "Extra system instruction"),
            text_msg(Role::User, "Hello"),
        ];
        let formatted = ConversationFormatter::format_anthropic(Some("Base system"), &messages);
        // System messages should be merged
        let sys = formatted.system.unwrap();
        assert!(sys.contains("Base system"));
        assert!(sys.contains("Extra system instruction"));
        // Only user message should remain in messages
        let arr = formatted.messages_json.as_array().unwrap();
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0]["role"], "user");
    }

    #[test]
    fn test_format_openai_basic() {
        let messages = vec![
            text_msg(Role::User, "Hello"),
            text_msg(Role::Assistant, "Hi"),
        ];
        let formatted = ConversationFormatter::format_openai(Some("Be helpful"), &messages);
        // System is embedded in messages for OpenAI
        assert!(formatted.system.is_none());
        let arr = formatted.messages_json.as_array().unwrap();
        // system + user + assistant = 3
        assert_eq!(arr.len(), 3);
        assert_eq!(arr[0]["role"], "system");
        assert_eq!(arr[0]["content"], "Be helpful");
        assert_eq!(arr[1]["role"], "user");
        assert_eq!(arr[2]["role"], "assistant");
    }

    #[test]
    fn test_format_openai_tool_use() {
        let messages = vec![
            text_msg(Role::User, "Run ls"),
            Message {
                role: Role::Assistant,
                content: vec![
                    ContentBlock::Text {
                        text: "Running...".into(),
                    },
                    ContentBlock::ToolUse {
                        id: "call_1".into(),
                        name: "bash".into(),
                        input: json!({"command": "ls"}),
                    },
                ],
                id: None,
                uuid: None,
                parent_uuid: None,
                is_meta: false,
            },
            Message {
                role: Role::User,
                content: vec![ContentBlock::ToolResult {
                    tool_use_id: "call_1".into(),
                    content: "file1.rs\nfile2.rs".into(),
                    is_error: false,
                }],
                id: None,
                uuid: None,
                parent_uuid: None,
                is_meta: false,
            },
        ];
        let formatted = ConversationFormatter::format_openai(None, &messages);
        let arr = formatted.messages_json.as_array().unwrap();
        // user + assistant (with tool_calls) + tool result
        assert_eq!(arr.len(), 3);
        assert_eq!(arr[1]["role"], "assistant");
        assert!(arr[1]["tool_calls"].is_array());
        assert_eq!(arr[2]["role"], "tool");
        assert_eq!(arr[2]["tool_call_id"], "call_1");
    }

    #[test]
    fn test_format_dispatch() {
        let messages = vec![text_msg(Role::User, "Hello")];
        let anthropic =
            ConversationFormatter::format(ProviderType::Anthropic, Some("sys"), &messages);
        assert!(anthropic.system.is_some());

        let openai =
            ConversationFormatter::format(ProviderType::OpenAi, Some("sys"), &messages);
        assert!(openai.system.is_none()); // embedded in messages
    }

    #[test]
    fn test_tool_to_openai() {
        let tool = ToolDefinition {
            name: "bash".into(),
            description: "Run shell commands".into(),
            input_schema: json!({"type": "object", "properties": {"command": {"type": "string"}}}),
        };
        let openai_tool = ConversationFormatter::tool_to_openai(&tool);
        assert_eq!(openai_tool.tool_type, "function");
        assert_eq!(openai_tool.function.name, "bash");
    }

    #[test]
    fn test_tools_to_openai_batch() {
        let tools = vec![
            ToolDefinition {
                name: "a".into(),
                description: "tool a".into(),
                input_schema: json!({}),
            },
            ToolDefinition {
                name: "b".into(),
                description: "tool b".into(),
                input_schema: json!({}),
            },
        ];
        let openai_tools = ConversationFormatter::tools_to_openai(&tools);
        assert_eq!(openai_tools.len(), 2);
        assert_eq!(openai_tools[0].function.name, "a");
        assert_eq!(openai_tools[1].function.name, "b");
    }

    #[test]
    fn test_role_to_openai_str() {
        assert_eq!(ConversationFormatter::role_to_openai_str(Role::User), "user");
        assert_eq!(
            ConversationFormatter::role_to_openai_str(Role::Assistant),
            "assistant"
        );
        assert_eq!(
            ConversationFormatter::role_to_openai_str(Role::System),
            "system"
        );
    }

    #[test]
    fn test_format_anthropic_no_system() {
        let messages = vec![text_msg(Role::User, "Hello")];
        let formatted = ConversationFormatter::format_anthropic(None, &messages);
        assert!(formatted.system.is_none());
    }

    #[test]
    fn test_format_openai_empty_system() {
        let messages = vec![text_msg(Role::User, "Hello")];
        let formatted = ConversationFormatter::format_openai(Some(""), &messages);
        let arr = formatted.messages_json.as_array().unwrap();
        // Empty system should be omitted
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0]["role"], "user");
    }
}
