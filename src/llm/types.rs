use serde::{Deserialize, Serialize};
use std::collections::HashMap;

// ─── Message Types ───

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub content: Vec<ContentBlock>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uuid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_uuid: Option<String>,
    /// Metadata flags
    #[serde(default, skip_serializing_if = "is_false")]
    pub is_meta: bool,
}

/// serde skip_serializing_if 辅助函数
fn is_false(v: &bool) -> bool {
    !v
}

/// Anthropic API 消息格式（仅包含 role + content，剥离内部字段）
#[derive(Debug, Clone, Serialize)]
pub struct AnthropicApiMessage {
    pub role: Role,
    pub content: Vec<ContentBlock>,
}

impl AnthropicApiMessage {
    /// 从内部 Message 转换为 Anthropic API 格式
    pub fn from_message(msg: &Message) -> Self {
        Self {
            role: msg.role,
            content: msg.content.clone(),
        }
    }

    /// 批量转换消息
    pub fn from_messages(messages: &[Message]) -> Vec<Self> {
        messages.iter().map(Self::from_message).collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
    System,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ContentBlock {
    #[serde(rename = "text")]
    Text { text: String },

    #[serde(rename = "tool_use")]
    ToolUse {
        id: String,
        name: String,
        input: serde_json::Value,
    },

    #[serde(rename = "tool_result")]
    ToolResult {
        tool_use_id: String,
        content: String,
        #[serde(default)]
        is_error: bool,
    },

    #[serde(rename = "image")]
    Image {
        source: ImageSource,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageSource {
    #[serde(rename = "type")]
    pub source_type: String,
    pub media_type: String,
    pub data: String,
}

// ─── Agent Events (wraps Stream + Tool lifecycle) ───

/// 高层事件枚举，包装 LLM 流事件和工具生命周期事件。
/// 用于 agent_loop 的回调，让 TUI 能展示工具调用的完整信息。
#[derive(Debug, Clone)]
pub enum AgentEvent {
    /// 包装原有的 LLM 流事件
    Stream(StreamEvent),
    /// 工具开始执行（含格式化的输入摘要）
    ToolExecuting {
        tool_use_id: String,
        tool_name: String,
        input: serde_json::Value,
    },
    /// 工具执行完成（含格式化的结果摘要）
    ToolCompleted {
        tool_use_id: String,
        tool_name: String,
        result_content: String,
        is_error: bool,
        duration_ms: u64,
    },
    /// 权限确认请求（需要用户交互）
    PermissionRequest {
        tool_use_id: String,
        tool_name: String,
        input: serde_json::Value,
        reason: String,
    },
    /// AskUserQuestion 用户输入请求（需要 TUI 渲染选项并等待用户选择）
    UserInputRequest {
        tool_use_id: String,
        questions: serde_json::Value,
    },
}

// ─── Stream Events ───

#[derive(Debug, Clone)]
pub enum StreamEvent {
    /// Model started generating
    Start {
        message_id: String,
        model: String,
    },
    /// Text delta
    TextDelta {
        text: String,
    },
    /// Tool use started
    ToolUseStart {
        id: String,
        name: String,
    },
    /// Tool use input delta (partial JSON)
    ToolUseDelta {
        partial_json: String,
    },
    /// Content block finished
    BlockStop {
        index: usize,
    },
    /// Message completed
    MessageStop {
        stop_reason: StopReason,
        usage: Usage,
    },
    /// Error during streaming
    Error {
        error: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    EndTurn,
    ToolUse,
    MaxTokens,
    StopSequence,
}

// ─── Usage & Cost ───

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    #[serde(default)]
    pub cache_creation_input_tokens: u64,
    #[serde(default)]
    pub cache_read_input_tokens: u64,
}

impl Usage {
    pub fn total_tokens(&self) -> u64 {
        self.input_tokens + self.output_tokens
    }
}

// ─── API Request ───

#[derive(Debug, Clone, Serialize)]
pub struct CompletionRequest {
    pub model: String,
    pub messages: Vec<Message>,
    pub system: Option<String>,
    pub max_tokens: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<ToolDefinition>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_choice: Option<serde_json::Value>,
    #[serde(default)]
    pub stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<HashMap<String, String>>,
    /// Anthropic cache_control: 系统提示词分为可缓存前缀和动态后缀
    /// 当此字段非空时，Anthropic provider 会使用数组格式发送 system，
    /// 并在可缓存段落上添加 cache_control: {"type": "ephemeral"}
    #[serde(skip)]
    pub system_cache_blocks: Option<SystemCacheBlocks>,
}

/// 系统提示词缓存分段
#[derive(Debug, Clone)]
pub struct SystemCacheBlocks {
    /// 可缓存的前缀（身份、行为、工具描述等稳定内容）
    pub cacheable_prefix: String,
    /// 动态后缀（环境信息、项目指令等每次变化的内容）
    pub dynamic_suffix: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub input_schema: serde_json::Value,
}

// ─── API Response ───

#[derive(Debug, Clone, Deserialize)]
pub struct CompletionResponse {
    pub id: String,
    pub model: String,
    pub content: Vec<ContentBlock>,
    pub stop_reason: Option<StopReason>,
    pub usage: Usage,
}

// ─── Anthropic SSE 反序列化辅助类型 ───

/// Anthropic SSE `message_start` 事件的顶层结构
#[derive(Debug, Clone, Deserialize)]
pub struct SseMessageStart {
    pub message: SseMessagePayload,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SseMessagePayload {
    pub id: String,
    pub model: String,
    #[serde(default)]
    pub usage: Usage,
}

/// Anthropic SSE `content_block_start` 事件
#[derive(Debug, Clone, Deserialize)]
pub struct SseContentBlockStart {
    pub index: usize,
    pub content_block: SseContentBlock,
}

/// content_block 可以是 text 或 tool_use
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type")]
pub enum SseContentBlock {
    #[serde(rename = "text")]
    Text { text: String },
    #[serde(rename = "tool_use")]
    ToolUse { id: String, name: String },
}

/// Anthropic SSE `content_block_delta` 事件
#[derive(Debug, Clone, Deserialize)]
pub struct SseContentBlockDelta {
    pub index: usize,
    pub delta: SseDelta,
}

/// delta 可以是 text_delta 或 input_json_delta
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type")]
pub enum SseDelta {
    #[serde(rename = "text_delta")]
    TextDelta { text: String },
    #[serde(rename = "input_json_delta")]
    InputJsonDelta { partial_json: String },
}

/// Anthropic SSE `content_block_stop` 事件
#[derive(Debug, Clone, Deserialize)]
pub struct SseContentBlockStop {
    pub index: usize,
}

/// Anthropic SSE `message_delta` 事件
#[derive(Debug, Clone, Deserialize)]
pub struct SseMessageDelta {
    pub delta: SseMessageDeltaPayload,
    #[serde(default)]
    pub usage: Usage,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SseMessageDeltaPayload {
    pub stop_reason: Option<StopReason>,
}

/// Anthropic SSE `error` 事件
#[derive(Debug, Clone, Deserialize)]
pub struct SseError {
    pub error: SseErrorDetail,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SseErrorDetail {
    #[serde(rename = "type")]
    pub error_type: String,
    pub message: String,
}

// ─── OpenAI 响应反序列化辅助类型 ───

/// OpenAI Chat Completions 非流式响应
#[derive(Debug, Clone, Deserialize)]
pub struct OpenAiResponse {
    pub id: String,
    pub model: String,
    pub choices: Vec<OpenAiChoice>,
    #[serde(default)]
    pub usage: Option<OpenAiUsage>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OpenAiChoice {
    pub index: usize,
    pub message: OpenAiMessage,
    pub finish_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenAiMessage {
    pub role: String,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<OpenAiToolCall>>,
    /// tool 角色消息专用
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenAiToolCall {
    pub id: String,
    #[serde(rename = "type")]
    pub call_type: String,
    pub function: OpenAiFunction,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenAiFunction {
    pub name: String,
    pub arguments: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OpenAiUsage {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    #[serde(default)]
    pub total_tokens: u64,
}

/// OpenAI 流式 chunk
#[derive(Debug, Clone, Deserialize)]
pub struct OpenAiStreamChunk {
    pub id: String,
    #[serde(default)]
    pub model: String,
    pub choices: Vec<OpenAiStreamChoice>,
    #[serde(default)]
    pub usage: Option<OpenAiUsage>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OpenAiStreamChoice {
    pub index: usize,
    pub delta: OpenAiStreamDelta,
    pub finish_reason: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OpenAiStreamDelta {
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub tool_calls: Option<Vec<OpenAiStreamToolCall>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OpenAiStreamToolCall {
    pub index: usize,
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub function: Option<OpenAiStreamFunction>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OpenAiStreamFunction {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub arguments: Option<String>,
}

/// OpenAI 工具定义格式
#[derive(Debug, Clone, Serialize)]
pub struct OpenAiToolDefinition {
    #[serde(rename = "type")]
    pub tool_type: String,
    pub function: OpenAiFunctionDefinition,
}

#[derive(Debug, Clone, Serialize)]
pub struct OpenAiFunctionDefinition {
    pub name: String,
    pub description: String,
    pub parameters: serde_json::Value,
}

// ─── OpenAI 请求结构 ───

/// OpenAI Chat Completions 请求体
#[derive(Debug, Clone, Serialize)]
pub struct OpenAiRequest {
    pub model: String,
    pub messages: Vec<OpenAiMessage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<OpenAiToolDefinition>>,
    #[serde(default)]
    pub stream: bool,
    /// 流式选项：include_usage 让 OpenAI 在最后一个 chunk 返回 usage
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream_options: Option<OpenAiStreamOptions>,
}

/// OpenAI 流式选项
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenAiStreamOptions {
    pub include_usage: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // ── Message serialization ──

    #[test]
    fn test_message_text_serialization() {
        let msg = Message {
            role: Role::User,
            content: vec![ContentBlock::Text { text: "hello".into() }],
            id: None,
            uuid: None,
            parent_uuid: None,
            is_meta: false,
        };
        let json = serde_json::to_value(&msg).unwrap();
        assert_eq!(json["role"], "user");
        assert_eq!(json["content"][0]["type"], "text");
        assert_eq!(json["content"][0]["text"], "hello");
        // is_meta=false should be omitted
        assert!(json.get("is_meta").is_none());
    }

    #[test]
    fn test_message_with_meta_flag() {
        let msg = Message {
            role: Role::Assistant,
            content: vec![ContentBlock::Text { text: "meta".into() }],
            id: None,
            uuid: None,
            parent_uuid: None,
            is_meta: true,
        };
        let json = serde_json::to_value(&msg).unwrap();
        assert_eq!(json["is_meta"], true);
    }

    #[test]
    fn test_content_block_tool_use_serialization() {
        let block = ContentBlock::ToolUse {
            id: "tool_123".into(),
            name: "Bash".into(),
            input: json!({"command": "ls"}),
        };
        let json = serde_json::to_value(&block).unwrap();
        assert_eq!(json["type"], "tool_use");
        assert_eq!(json["id"], "tool_123");
        assert_eq!(json["name"], "Bash");
        assert_eq!(json["input"]["command"], "ls");
    }

    #[test]
    fn test_content_block_tool_result_serialization() {
        let block = ContentBlock::ToolResult {
            tool_use_id: "tool_123".into(),
            content: "file1.rs\nfile2.rs".into(),
            is_error: false,
        };
        let json = serde_json::to_value(&block).unwrap();
        assert_eq!(json["type"], "tool_result");
        assert_eq!(json["tool_use_id"], "tool_123");
    }

    #[test]
    fn test_content_block_deserialization() {
        let json = json!({"type": "text", "text": "hello"});
        let block: ContentBlock = serde_json::from_value(json).unwrap();
        match block {
            ContentBlock::Text { text } => assert_eq!(text, "hello"),
            _ => panic!("Expected Text block"),
        }
    }

    // ── Role ──

    #[test]
    fn test_role_serialization() {
        assert_eq!(serde_json::to_string(&Role::User).unwrap(), "\"user\"");
        assert_eq!(serde_json::to_string(&Role::Assistant).unwrap(), "\"assistant\"");
        assert_eq!(serde_json::to_string(&Role::System).unwrap(), "\"system\"");
    }

    // ── StopReason ──

    #[test]
    fn test_stop_reason_serialization() {
        assert_eq!(serde_json::to_string(&StopReason::EndTurn).unwrap(), "\"end_turn\"");
        assert_eq!(serde_json::to_string(&StopReason::ToolUse).unwrap(), "\"tool_use\"");
        assert_eq!(serde_json::to_string(&StopReason::MaxTokens).unwrap(), "\"max_tokens\"");
    }

    #[test]
    fn test_stop_reason_deserialization() {
        let r: StopReason = serde_json::from_str("\"end_turn\"").unwrap();
        assert_eq!(r, StopReason::EndTurn);
        let r: StopReason = serde_json::from_str("\"tool_use\"").unwrap();
        assert_eq!(r, StopReason::ToolUse);
    }

    // ── Usage ──

    #[test]
    fn test_usage_total_tokens() {
        let usage = Usage {
            input_tokens: 100,
            output_tokens: 50,
            cache_creation_input_tokens: 0,
            cache_read_input_tokens: 0,
        };
        assert_eq!(usage.total_tokens(), 150);
    }

    #[test]
    fn test_usage_default() {
        let usage = Usage::default();
        assert_eq!(usage.input_tokens, 0);
        assert_eq!(usage.output_tokens, 0);
        assert_eq!(usage.total_tokens(), 0);
    }

    #[test]
    fn test_usage_deserialization_with_defaults() {
        let json = json!({"input_tokens": 500, "output_tokens": 200});
        let usage: Usage = serde_json::from_value(json).unwrap();
        assert_eq!(usage.input_tokens, 500);
        assert_eq!(usage.output_tokens, 200);
        assert_eq!(usage.cache_creation_input_tokens, 0);
        assert_eq!(usage.cache_read_input_tokens, 0);
    }

    // ── AnthropicApiMessage ──

    #[test]
    fn test_anthropic_api_message_from_message() {
        let msg = Message {
            role: Role::User,
            content: vec![ContentBlock::Text { text: "hi".into() }],
            id: Some("id1".into()),
            uuid: Some("uuid1".into()),
            parent_uuid: None,
            is_meta: true,
        };
        let api_msg = AnthropicApiMessage::from_message(&msg);
        assert_eq!(api_msg.role, Role::User);
        assert_eq!(api_msg.content.len(), 1);
        // Internal fields stripped
        let json = serde_json::to_value(&api_msg).unwrap();
        assert!(json.get("id").is_none());
        assert!(json.get("uuid").is_none());
        assert!(json.get("is_meta").is_none());
    }

    #[test]
    fn test_anthropic_api_message_batch() {
        let msgs = vec![
            Message { role: Role::User, content: vec![], id: None, uuid: None, parent_uuid: None, is_meta: false },
            Message { role: Role::Assistant, content: vec![], id: None, uuid: None, parent_uuid: None, is_meta: false },
        ];
        let api_msgs = AnthropicApiMessage::from_messages(&msgs);
        assert_eq!(api_msgs.len(), 2);
        assert_eq!(api_msgs[0].role, Role::User);
        assert_eq!(api_msgs[1].role, Role::Assistant);
    }

    // ── SSE types deserialization ──

    #[test]
    fn test_sse_message_start_deserialization() {
        let json = json!({
            "message": {
                "id": "msg_123",
                "model": "smartcode-sonnet-4-20250514",
                "usage": {"input_tokens": 100, "output_tokens": 0}
            }
        });
        let start: SseMessageStart = serde_json::from_value(json).unwrap();
        assert_eq!(start.message.id, "msg_123");
        assert_eq!(start.message.model, "smartcode-sonnet-4-20250514");
    }

    #[test]
    fn test_sse_content_block_start_text() {
        let json = json!({"index": 0, "content_block": {"type": "text", "text": ""}});
        let block: SseContentBlockStart = serde_json::from_value(json).unwrap();
        assert_eq!(block.index, 0);
        matches!(block.content_block, SseContentBlock::Text { .. });
    }

    #[test]
    fn test_sse_content_block_start_tool_use() {
        let json = json!({"index": 1, "content_block": {"type": "tool_use", "id": "tool_1", "name": "Bash"}});
        let block: SseContentBlockStart = serde_json::from_value(json).unwrap();
        assert_eq!(block.index, 1);
        match block.content_block {
            SseContentBlock::ToolUse { id, name } => {
                assert_eq!(id, "tool_1");
                assert_eq!(name, "Bash");
            }
            _ => panic!("Expected ToolUse"),
        }
    }

    #[test]
    fn test_sse_delta_text() {
        let json = json!({"index": 0, "delta": {"type": "text_delta", "text": "Hello"}});
        let delta: SseContentBlockDelta = serde_json::from_value(json).unwrap();
        match delta.delta {
            SseDelta::TextDelta { text } => assert_eq!(text, "Hello"),
            _ => panic!("Expected TextDelta"),
        }
    }

    #[test]
    fn test_sse_delta_input_json() {
        let json = json!({"index": 1, "delta": {"type": "input_json_delta", "partial_json": "{\"cmd\""}});
        let delta: SseContentBlockDelta = serde_json::from_value(json).unwrap();
        match delta.delta {
            SseDelta::InputJsonDelta { partial_json } => assert!(partial_json.contains("cmd")),
            _ => panic!("Expected InputJsonDelta"),
        }
    }

    #[test]
    fn test_sse_message_delta() {
        let json = json!({
            "delta": {"stop_reason": "end_turn"},
            "usage": {"input_tokens": 0, "output_tokens": 150}
        });
        let delta: SseMessageDelta = serde_json::from_value(json).unwrap();
        assert_eq!(delta.delta.stop_reason, Some(StopReason::EndTurn));
        assert_eq!(delta.usage.output_tokens, 150);
    }

    #[test]
    fn test_sse_error() {
        let json = json!({"error": {"type": "overloaded_error", "message": "Server busy"}});
        let err: SseError = serde_json::from_value(json).unwrap();
        assert_eq!(err.error.error_type, "overloaded_error");
        assert_eq!(err.error.message, "Server busy");
    }

    // ── OpenAI types ──

    #[test]
    fn test_openai_response_deserialization() {
        let json = json!({
            "id": "chatcmpl-123",
            "model": "gpt-4o",
            "choices": [{
                "index": 0,
                "message": {"role": "assistant", "content": "Hello!"},
                "finish_reason": "stop"
            }],
            "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15}
        });
        let resp: OpenAiResponse = serde_json::from_value(json).unwrap();
        assert_eq!(resp.id, "chatcmpl-123");
        assert_eq!(resp.choices.len(), 1);
        assert_eq!(resp.choices[0].message.content, Some("Hello!".into()));
        assert_eq!(resp.usage.unwrap().total_tokens, 15);
    }

    #[test]
    fn test_openai_stream_chunk_deserialization() {
        let json = json!({
            "id": "chatcmpl-123",
            "model": "gpt-4o",
            "choices": [{
                "index": 0,
                "delta": {"content": "Hi"},
                "finish_reason": null
            }]
        });
        let chunk: OpenAiStreamChunk = serde_json::from_value(json).unwrap();
        assert_eq!(chunk.choices[0].delta.content, Some("Hi".into()));
    }

    #[test]
    fn test_openai_tool_call_serialization() {
        let tool_call = OpenAiToolCall {
            id: "call_123".into(),
            call_type: "function".into(),
            function: OpenAiFunction {
                name: "get_weather".into(),
                arguments: "{\"city\":\"Tokyo\"}".into(),
            },
        };
        let json = serde_json::to_value(&tool_call).unwrap();
        assert_eq!(json["type"], "function");
        assert_eq!(json["function"]["name"], "get_weather");
    }
}
