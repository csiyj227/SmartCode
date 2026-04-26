//! Process LLM response messages.
//!
//! Extracts tool calls from responses, handles text blocks,
//! tool_use blocks, and tool_result blocks, and manages
//! conversation turn structure.

use crate::llm::types::{ContentBlock, Message, Role};
use serde::{Deserialize, Serialize};

/// Represents a parsed tool invocation extracted from an LLM response.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedToolCall {
    /// Tool use ID (from the LLM).
    pub id: String,
    /// Tool name.
    pub name: String,
    /// Tool input parameters.
    pub input: serde_json::Value,
}

/// Result of parsing an assistant message.
#[derive(Debug, Clone)]
pub struct ParsedResponse {
    /// Text blocks extracted from the response.
    pub text_blocks: Vec<String>,
    /// Tool calls extracted from the response.
    pub tool_calls: Vec<ParsedToolCall>,
    /// Whether the response contained any content at all.
    pub has_content: bool,
}

impl ParsedResponse {
    /// Get the combined text output (all text blocks joined).
    pub fn combined_text(&self) -> String {
        self.text_blocks.join("")
    }

    /// Whether the response contains tool calls.
    pub fn has_tool_calls(&self) -> bool {
        !self.tool_calls.is_empty()
    }

    /// Whether the response contains only text (no tool calls).
    pub fn is_text_only(&self) -> bool {
        !self.text_blocks.is_empty() && self.tool_calls.is_empty()
    }

    /// Number of tool calls in the response.
    pub fn tool_call_count(&self) -> usize {
        self.tool_calls.len()
    }
}

/// Extract tool calls and text from an assistant message.
pub fn parse_assistant_message(message: &Message) -> ParsedResponse {
    let mut text_blocks = Vec::new();
    let mut tool_calls = Vec::new();

    for block in &message.content {
        match block {
            ContentBlock::Text { text } => {
                if !text.is_empty() {
                    text_blocks.push(text.clone());
                }
            }
            ContentBlock::ToolUse { id, name, input } => {
                tool_calls.push(ParsedToolCall {
                    id: id.clone(),
                    name: name.clone(),
                    input: input.clone(),
                });
            }
            _ => {}
        }
    }

    let has_content = !text_blocks.is_empty() || !tool_calls.is_empty();

    ParsedResponse {
        text_blocks,
        tool_calls,
        has_content,
    }
}

/// Extract tool results from a user message (tool_result blocks).
pub fn extract_tool_results(message: &Message) -> Vec<(String, String, bool)> {
    let mut results = Vec::new();
    for block in &message.content {
        if let ContentBlock::ToolResult {
            tool_use_id,
            content,
            is_error,
        } = block
        {
            results.push((tool_use_id.clone(), content.clone(), *is_error));
        }
    }
    results
}

/// Build a tool result message from execution results.
pub fn build_tool_result_message(
    results: Vec<(String, String, bool)>,
) -> Message {
    let content: Vec<ContentBlock> = results
        .into_iter()
        .map(|(tool_use_id, content, is_error)| ContentBlock::ToolResult {
            tool_use_id,
            content,
            is_error,
        })
        .collect();

    Message {
        role: Role::User,
        content,
        id: None,
        uuid: None,
        parent_uuid: None,
        is_meta: false,
    }
}

/// Describes the structure of a conversation turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TurnType {
    /// User sent a text message.
    UserText,
    /// User sent tool results.
    UserToolResults,
    /// Assistant responded with text only.
    AssistantText,
    /// Assistant responded with tool calls (possibly with text).
    AssistantToolUse,
    /// Empty or unrecognized turn.
    Empty,
}

/// Classify a message into a turn type.
pub fn classify_turn(message: &Message) -> TurnType {
    if message.content.is_empty() {
        return TurnType::Empty;
    }

    let has_text = message.content.iter().any(|b| matches!(b, ContentBlock::Text { text } if !text.is_empty()));
    let has_tool_use = message
        .content
        .iter()
        .any(|b| matches!(b, ContentBlock::ToolUse { .. }));
    let has_tool_result = message
        .content
        .iter()
        .any(|b| matches!(b, ContentBlock::ToolResult { .. }));

    match message.role {
        Role::User => {
            if has_tool_result {
                TurnType::UserToolResults
            } else if has_text {
                TurnType::UserText
            } else {
                TurnType::Empty
            }
        }
        Role::Assistant => {
            if has_tool_use {
                TurnType::AssistantToolUse
            } else if has_text {
                TurnType::AssistantText
            } else {
                TurnType::Empty
            }
        }
        Role::System => TurnType::Empty,
    }
}

/// Validate conversation structure: messages should alternate user/assistant,
/// starting with user. Returns the index of the first violation, if any.
pub fn validate_conversation_structure(messages: &[Message]) -> Option<usize> {
    if messages.is_empty() {
        return None;
    }

    // First message should be from user
    if messages[0].role != Role::User {
        return Some(0);
    }

    for i in 1..messages.len() {
        let expected_role = if messages[i - 1].role == Role::User {
            Role::Assistant
        } else {
            Role::User
        };
        if messages[i].role != expected_role {
            return Some(i);
        }
    }

    None
}

/// Count the number of tool use turns in a conversation.
pub fn count_tool_use_turns(messages: &[Message]) -> usize {
    messages
        .iter()
        .filter(|m| classify_turn(m) == TurnType::AssistantToolUse)
        .count()
}

/// Extract all unique tool names used in a conversation.
pub fn extract_used_tool_names(messages: &[Message]) -> Vec<String> {
    let mut names: Vec<String> = messages
        .iter()
        .flat_map(|m| {
            m.content.iter().filter_map(|b| {
                if let ContentBlock::ToolUse { name, .. } = b {
                    Some(name.clone())
                } else {
                    None
                }
            })
        })
        .collect();
    names.sort();
    names.dedup();
    names
}

/// Get the last assistant text from a conversation.
pub fn last_assistant_text(messages: &[Message]) -> Option<String> {
    messages
        .iter()
        .rev()
        .find(|m| m.role == Role::Assistant)
        .map(|m| {
            m.content
                .iter()
                .filter_map(|b| {
                    if let ContentBlock::Text { text } = b {
                        Some(text.as_str())
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
                .join("")
        })
}

#[cfg(test)]
mod tests {
    use super::*;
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

    fn tool_use_msg(id: &str, name: &str) -> Message {
        Message {
            role: Role::Assistant,
            content: vec![
                ContentBlock::Text {
                    text: "Let me check.".to_string(),
                },
                ContentBlock::ToolUse {
                    id: id.to_string(),
                    name: name.to_string(),
                    input: json!({"path": "/tmp/test"}),
                },
            ],
            id: None,
            uuid: None,
            parent_uuid: None,
            is_meta: false,
        }
    }

    fn tool_result_msg(tool_use_id: &str, content: &str, is_error: bool) -> Message {
        Message {
            role: Role::User,
            content: vec![ContentBlock::ToolResult {
                tool_use_id: tool_use_id.to_string(),
                content: content.to_string(),
                is_error,
            }],
            id: None,
            uuid: None,
            parent_uuid: None,
            is_meta: false,
        }
    }

    #[test]
    fn test_parse_assistant_text_only() {
        let msg = text_msg(Role::Assistant, "Hello, how can I help?");
        let parsed = parse_assistant_message(&msg);
        assert!(parsed.has_content);
        assert!(parsed.is_text_only());
        assert!(!parsed.has_tool_calls());
        assert_eq!(parsed.combined_text(), "Hello, how can I help?");
    }

    #[test]
    fn test_parse_assistant_with_tool_use() {
        let msg = tool_use_msg("t1", "Read");
        let parsed = parse_assistant_message(&msg);
        assert!(parsed.has_content);
        assert!(parsed.has_tool_calls());
        assert!(!parsed.is_text_only());
        assert_eq!(parsed.tool_call_count(), 1);
        assert_eq!(parsed.tool_calls[0].name, "Read");
        assert_eq!(parsed.tool_calls[0].id, "t1");
    }

    #[test]
    fn test_parse_assistant_empty() {
        let msg = Message {
            role: Role::Assistant,
            content: vec![],
            id: None,
            uuid: None,
            parent_uuid: None,
            is_meta: false,
        };
        let parsed = parse_assistant_message(&msg);
        assert!(!parsed.has_content);
        assert!(parsed.text_blocks.is_empty());
        assert!(parsed.tool_calls.is_empty());
    }

    #[test]
    fn test_parse_multiple_tool_calls() {
        let msg = Message {
            role: Role::Assistant,
            content: vec![
                ContentBlock::ToolUse {
                    id: "t1".into(),
                    name: "Read".into(),
                    input: json!({}),
                },
                ContentBlock::ToolUse {
                    id: "t2".into(),
                    name: "Grep".into(),
                    input: json!({}),
                },
            ],
            id: None,
            uuid: None,
            parent_uuid: None,
            is_meta: false,
        };
        let parsed = parse_assistant_message(&msg);
        assert_eq!(parsed.tool_call_count(), 2);
        assert_eq!(parsed.tool_calls[0].name, "Read");
        assert_eq!(parsed.tool_calls[1].name, "Grep");
    }

    #[test]
    fn test_extract_tool_results() {
        let msg = tool_result_msg("t1", "file content", false);
        let results = extract_tool_results(&msg);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].0, "t1");
        assert_eq!(results[0].1, "file content");
        assert!(!results[0].2);
    }

    #[test]
    fn test_extract_tool_results_empty() {
        let msg = text_msg(Role::User, "hello");
        let results = extract_tool_results(&msg);
        assert!(results.is_empty());
    }

    #[test]
    fn test_build_tool_result_message() {
        let results = vec![
            ("t1".into(), "output1".into(), false),
            ("t2".into(), "error".into(), true),
        ];
        let msg = build_tool_result_message(results);
        assert_eq!(msg.role, Role::User);
        assert_eq!(msg.content.len(), 2);
        assert!(!msg.is_meta);
    }

    #[test]
    fn test_classify_turn_user_text() {
        let msg = text_msg(Role::User, "hello");
        assert_eq!(classify_turn(&msg), TurnType::UserText);
    }

    #[test]
    fn test_classify_turn_user_tool_results() {
        let msg = tool_result_msg("t1", "output", false);
        assert_eq!(classify_turn(&msg), TurnType::UserToolResults);
    }

    #[test]
    fn test_classify_turn_assistant_text() {
        let msg = text_msg(Role::Assistant, "Sure!");
        assert_eq!(classify_turn(&msg), TurnType::AssistantText);
    }

    #[test]
    fn test_classify_turn_assistant_tool_use() {
        let msg = tool_use_msg("t1", "Bash");
        assert_eq!(classify_turn(&msg), TurnType::AssistantToolUse);
    }

    #[test]
    fn test_classify_turn_empty() {
        let msg = Message {
            role: Role::User,
            content: vec![],
            id: None,
            uuid: None,
            parent_uuid: None,
            is_meta: false,
        };
        assert_eq!(classify_turn(&msg), TurnType::Empty);
    }

    #[test]
    fn test_validate_conversation_structure_valid() {
        let messages = vec![
            text_msg(Role::User, "hi"),
            text_msg(Role::Assistant, "hello"),
            text_msg(Role::User, "how?"),
            text_msg(Role::Assistant, "like this"),
        ];
        assert!(validate_conversation_structure(&messages).is_none());
    }

    #[test]
    fn test_validate_conversation_structure_invalid_start() {
        let messages = vec![text_msg(Role::Assistant, "hello")];
        assert_eq!(validate_conversation_structure(&messages), Some(0));
    }

    #[test]
    fn test_validate_conversation_structure_double_user() {
        let messages = vec![
            text_msg(Role::User, "hi"),
            text_msg(Role::User, "again"),
        ];
        assert_eq!(validate_conversation_structure(&messages), Some(1));
    }

    #[test]
    fn test_validate_empty() {
        assert!(validate_conversation_structure(&[]).is_none());
    }

    #[test]
    fn test_count_tool_use_turns() {
        let messages = vec![
            text_msg(Role::User, "read file"),
            tool_use_msg("t1", "Read"),
            tool_result_msg("t1", "content", false),
            text_msg(Role::Assistant, "Done"),
        ];
        assert_eq!(count_tool_use_turns(&messages), 1);
    }

    #[test]
    fn test_extract_used_tool_names() {
        let messages = vec![
            text_msg(Role::User, "help"),
            tool_use_msg("t1", "Read"),
            tool_result_msg("t1", "ok", false),
            tool_use_msg("t2", "Bash"),
            tool_result_msg("t2", "ok", false),
            tool_use_msg("t3", "Read"),
        ];
        let names = extract_used_tool_names(&messages);
        assert_eq!(names, vec!["Bash", "Read"]);
    }

    #[test]
    fn test_last_assistant_text() {
        let messages = vec![
            text_msg(Role::User, "hi"),
            text_msg(Role::Assistant, "first"),
            text_msg(Role::User, "more"),
            text_msg(Role::Assistant, "last response"),
        ];
        assert_eq!(
            last_assistant_text(&messages).unwrap(),
            "last response"
        );
    }

    #[test]
    fn test_last_assistant_text_none() {
        let messages = vec![text_msg(Role::User, "hi")];
        assert!(last_assistant_text(&messages).is_none());
    }

    #[test]
    fn test_parsed_tool_call_serde() {
        let call = ParsedToolCall {
            id: "t1".into(),
            name: "Read".into(),
            input: json!({"path": "/tmp"}),
        };
        let json = serde_json::to_string(&call).unwrap();
        let parsed: ParsedToolCall = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.id, "t1");
        assert_eq!(parsed.name, "Read");
    }
}
