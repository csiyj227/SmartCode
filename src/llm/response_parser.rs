//! Parse LLM responses: extract text, tool calls, stop reasons.
//! Handles both Anthropic and OpenAI response formats gracefully.

use super::types::{
    CompletionResponse, ContentBlock, OpenAiChoice, OpenAiResponse, OpenAiToolCall, StopReason,
    Usage,
};

/// Parsed tool call extracted from a response.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedToolCall {
    pub id: String,
    pub name: String,
    pub input: serde_json::Value,
}

/// A provider-agnostic parsed response.
#[derive(Debug, Clone)]
pub struct ParsedResponse {
    pub id: String,
    pub model: String,
    pub text: String,
    pub tool_calls: Vec<ParsedToolCall>,
    pub stop_reason: Option<StopReason>,
    pub usage: Usage,
}

/// Parser for LLM responses from different providers.
pub struct ResponseParser;

impl ResponseParser {
    // ─── Anthropic (CompletionResponse) helpers ───

    /// Extract all text from an Anthropic-style CompletionResponse.
    pub fn extract_text(response: &CompletionResponse) -> String {
        response
            .content
            .iter()
            .filter_map(|block| match block {
                ContentBlock::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("")
    }

    /// Extract all tool calls from an Anthropic-style CompletionResponse.
    pub fn extract_tool_calls(response: &CompletionResponse) -> Vec<ParsedToolCall> {
        response
            .content
            .iter()
            .filter_map(|block| match block {
                ContentBlock::ToolUse { id, name, input } => Some(ParsedToolCall {
                    id: id.clone(),
                    name: name.clone(),
                    input: input.clone(),
                }),
                _ => None,
            })
            .collect()
    }

    /// Check whether the response contains any tool use blocks.
    pub fn is_tool_use_response(response: &CompletionResponse) -> bool {
        response.content.iter().any(|block| {
            matches!(block, ContentBlock::ToolUse { .. })
        })
    }

    /// Get the stop reason from an Anthropic-style response.
    pub fn stop_reason(response: &CompletionResponse) -> Option<StopReason> {
        response.stop_reason
    }

    /// Parse an Anthropic CompletionResponse into a unified ParsedResponse.
    pub fn parse_anthropic(response: &CompletionResponse) -> ParsedResponse {
        ParsedResponse {
            id: response.id.clone(),
            model: response.model.clone(),
            text: Self::extract_text(response),
            tool_calls: Self::extract_tool_calls(response),
            stop_reason: response.stop_reason,
            usage: response.usage.clone(),
        }
    }

    // ─── OpenAI response helpers ───

    /// Extract text from an OpenAI response (first choice).
    pub fn extract_text_openai(response: &OpenAiResponse) -> String {
        response
            .choices
            .first()
            .and_then(|c| c.message.content.clone())
            .unwrap_or_default()
    }

    /// Extract tool calls from an OpenAI response (first choice).
    pub fn extract_tool_calls_openai(response: &OpenAiResponse) -> Vec<ParsedToolCall> {
        response
            .choices
            .first()
            .and_then(|c| c.message.tool_calls.as_ref())
            .map(|calls| {
                calls
                    .iter()
                    .filter_map(|tc| Self::parse_openai_tool_call(tc))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Parse a single OpenAI tool call, handling malformed JSON gracefully.
    fn parse_openai_tool_call(tc: &OpenAiToolCall) -> Option<ParsedToolCall> {
        let input = serde_json::from_str(&tc.function.arguments).unwrap_or_else(|_| {
            // If the arguments are not valid JSON, wrap them as a raw string.
            serde_json::Value::String(tc.function.arguments.clone())
        });
        Some(ParsedToolCall {
            id: tc.id.clone(),
            name: tc.function.name.clone(),
            input,
        })
    }

    /// Check if an OpenAI response contains tool calls.
    pub fn is_tool_use_openai(response: &OpenAiResponse) -> bool {
        response
            .choices
            .first()
            .and_then(|c| c.message.tool_calls.as_ref())
            .map(|calls| !calls.is_empty())
            .unwrap_or(false)
    }

    /// Map OpenAI finish_reason to our StopReason.
    pub fn stop_reason_openai(choice: &OpenAiChoice) -> Option<StopReason> {
        choice.finish_reason.as_deref().map(|r| match r {
            "stop" => StopReason::EndTurn,
            "tool_calls" => StopReason::ToolUse,
            "length" => StopReason::MaxTokens,
            "content_filter" => StopReason::StopSequence,
            _ => StopReason::EndTurn,
        })
    }

    /// Parse an OpenAI response into a unified ParsedResponse.
    pub fn parse_openai(response: &OpenAiResponse) -> ParsedResponse {
        let stop_reason = response
            .choices
            .first()
            .and_then(|c| Self::stop_reason_openai(c));

        let usage = response
            .usage
            .as_ref()
            .map(|u| Usage {
                input_tokens: u.prompt_tokens,
                output_tokens: u.completion_tokens,
                cache_creation_input_tokens: 0,
                cache_read_input_tokens: 0,
            })
            .unwrap_or_default();

        ParsedResponse {
            id: response.id.clone(),
            model: response.model.clone(),
            text: Self::extract_text_openai(response),
            tool_calls: Self::extract_tool_calls_openai(response),
            stop_reason,
            usage,
        }
    }

    // ─── Content block helpers ───

    /// Extract text from a slice of ContentBlocks (useful for streaming
    /// accumulation).
    pub fn text_from_blocks(blocks: &[ContentBlock]) -> String {
        blocks
            .iter()
            .filter_map(|b| match b {
                ContentBlock::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("")
    }

    /// Count the number of tool use blocks.
    pub fn tool_use_count(blocks: &[ContentBlock]) -> usize {
        blocks
            .iter()
            .filter(|b| matches!(b, ContentBlock::ToolUse { .. }))
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn make_anthropic_response(
        content: Vec<ContentBlock>,
        stop_reason: Option<StopReason>,
    ) -> CompletionResponse {
        CompletionResponse {
            id: "msg_test".into(),
            model: "smartcode-sonnet-4-20250514".into(),
            content,
            stop_reason,
            usage: Usage {
                input_tokens: 100,
                output_tokens: 50,
                ..Default::default()
            },
        }
    }

    #[test]
    fn test_extract_text_single_block() {
        let resp = make_anthropic_response(
            vec![ContentBlock::Text {
                text: "Hello world".into(),
            }],
            Some(StopReason::EndTurn),
        );
        assert_eq!(ResponseParser::extract_text(&resp), "Hello world");
    }

    #[test]
    fn test_extract_text_multiple_blocks() {
        let resp = make_anthropic_response(
            vec![
                ContentBlock::Text {
                    text: "Part 1".into(),
                },
                ContentBlock::ToolUse {
                    id: "t1".into(),
                    name: "bash".into(),
                    input: json!({}),
                },
                ContentBlock::Text {
                    text: "Part 2".into(),
                },
            ],
            Some(StopReason::ToolUse),
        );
        assert_eq!(ResponseParser::extract_text(&resp), "Part 1Part 2");
    }

    #[test]
    fn test_extract_tool_calls() {
        let resp = make_anthropic_response(
            vec![
                ContentBlock::Text {
                    text: "Let me run that.".into(),
                },
                ContentBlock::ToolUse {
                    id: "tool_1".into(),
                    name: "bash".into(),
                    input: json!({"command": "ls"}),
                },
                ContentBlock::ToolUse {
                    id: "tool_2".into(),
                    name: "read".into(),
                    input: json!({"path": "/tmp/x"}),
                },
            ],
            Some(StopReason::ToolUse),
        );
        let calls = ResponseParser::extract_tool_calls(&resp);
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].name, "bash");
        assert_eq!(calls[1].name, "read");
        assert_eq!(calls[0].input["command"], "ls");
    }

    #[test]
    fn test_is_tool_use_response() {
        let with_tool = make_anthropic_response(
            vec![ContentBlock::ToolUse {
                id: "t".into(),
                name: "x".into(),
                input: json!({}),
            }],
            Some(StopReason::ToolUse),
        );
        assert!(ResponseParser::is_tool_use_response(&with_tool));

        let text_only = make_anthropic_response(
            vec![ContentBlock::Text {
                text: "hi".into(),
            }],
            Some(StopReason::EndTurn),
        );
        assert!(!ResponseParser::is_tool_use_response(&text_only));
    }

    #[test]
    fn test_stop_reason() {
        let resp = make_anthropic_response(vec![], Some(StopReason::MaxTokens));
        assert_eq!(ResponseParser::stop_reason(&resp), Some(StopReason::MaxTokens));
    }

    #[test]
    fn test_parse_anthropic_unified() {
        let resp = make_anthropic_response(
            vec![
                ContentBlock::Text {
                    text: "Here you go.".into(),
                },
                ContentBlock::ToolUse {
                    id: "t1".into(),
                    name: "bash".into(),
                    input: json!({"command": "pwd"}),
                },
            ],
            Some(StopReason::ToolUse),
        );
        let parsed = ResponseParser::parse_anthropic(&resp);
        assert_eq!(parsed.text, "Here you go.");
        assert_eq!(parsed.tool_calls.len(), 1);
        assert_eq!(parsed.stop_reason, Some(StopReason::ToolUse));
        assert_eq!(parsed.usage.input_tokens, 100);
    }

    #[test]
    fn test_extract_text_openai() {
        let resp = OpenAiResponse {
            id: "chatcmpl-1".into(),
            model: "gpt-4o".into(),
            choices: vec![OpenAiChoice {
                index: 0,
                message: super::super::types::OpenAiMessage {
                    role: "assistant".into(),
                    content: Some("Hello from OpenAI".into()),
                    tool_calls: None,
                    tool_call_id: None,
                },
                finish_reason: Some("stop".into()),
            }],
            usage: None,
        };
        assert_eq!(
            ResponseParser::extract_text_openai(&resp),
            "Hello from OpenAI"
        );
    }

    #[test]
    fn test_extract_tool_calls_openai() {
        let resp = OpenAiResponse {
            id: "chatcmpl-2".into(),
            model: "gpt-4o".into(),
            choices: vec![OpenAiChoice {
                index: 0,
                message: super::super::types::OpenAiMessage {
                    role: "assistant".into(),
                    content: None,
                    tool_calls: Some(vec![super::super::types::OpenAiToolCall {
                        id: "call_1".into(),
                        call_type: "function".into(),
                        function: super::super::types::OpenAiFunction {
                            name: "get_weather".into(),
                            arguments: r#"{"city":"Tokyo"}"#.into(),
                        },
                    }]),
                    tool_call_id: None,
                },
                finish_reason: Some("tool_calls".into()),
            }],
            usage: None,
        };
        let calls = ResponseParser::extract_tool_calls_openai(&resp);
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].name, "get_weather");
        assert_eq!(calls[0].input["city"], "Tokyo");
    }

    #[test]
    fn test_openai_malformed_tool_arguments() {
        let resp = OpenAiResponse {
            id: "chatcmpl-3".into(),
            model: "gpt-4o".into(),
            choices: vec![OpenAiChoice {
                index: 0,
                message: super::super::types::OpenAiMessage {
                    role: "assistant".into(),
                    content: None,
                    tool_calls: Some(vec![super::super::types::OpenAiToolCall {
                        id: "call_2".into(),
                        call_type: "function".into(),
                        function: super::super::types::OpenAiFunction {
                            name: "broken".into(),
                            arguments: "not valid json {{{".into(),
                        },
                    }]),
                    tool_call_id: None,
                },
                finish_reason: Some("tool_calls".into()),
            }],
            usage: None,
        };
        let calls = ResponseParser::extract_tool_calls_openai(&resp);
        assert_eq!(calls.len(), 1);
        // Malformed JSON should be wrapped as a string value
        assert!(calls[0].input.is_string());
    }

    #[test]
    fn test_stop_reason_openai_mapping() {
        let choice = |reason: &str| OpenAiChoice {
            index: 0,
            message: super::super::types::OpenAiMessage {
                role: "assistant".into(),
                content: None,
                tool_calls: None,
                tool_call_id: None,
            },
            finish_reason: Some(reason.into()),
        };

        assert_eq!(
            ResponseParser::stop_reason_openai(&choice("stop")),
            Some(StopReason::EndTurn)
        );
        assert_eq!(
            ResponseParser::stop_reason_openai(&choice("tool_calls")),
            Some(StopReason::ToolUse)
        );
        assert_eq!(
            ResponseParser::stop_reason_openai(&choice("length")),
            Some(StopReason::MaxTokens)
        );
    }

    #[test]
    fn test_text_from_blocks() {
        let blocks = vec![
            ContentBlock::Text {
                text: "A".into(),
            },
            ContentBlock::ToolUse {
                id: "t".into(),
                name: "x".into(),
                input: json!({}),
            },
            ContentBlock::Text {
                text: "B".into(),
            },
        ];
        assert_eq!(ResponseParser::text_from_blocks(&blocks), "AB");
    }

    #[test]
    fn test_tool_use_count() {
        let blocks = vec![
            ContentBlock::Text {
                text: "hi".into(),
            },
            ContentBlock::ToolUse {
                id: "1".into(),
                name: "a".into(),
                input: json!({}),
            },
            ContentBlock::ToolUse {
                id: "2".into(),
                name: "b".into(),
                input: json!({}),
            },
        ];
        assert_eq!(ResponseParser::tool_use_count(&blocks), 2);
    }
}
