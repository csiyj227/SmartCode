use async_trait::async_trait;
use futures::StreamExt;
use reqwest_eventsource::{Event, EventSource};
use tokio_stream::Stream;
use std::pin::Pin;

use super::types::*;
use super::r#trait::LlmProvider;
use super::retry::{RetryConfig, execute_with_retry};

/// SmartCode Compatible API 提供者
///
/// 通过 Anthropic Messages API 与 SmartCode 模型通信，
/// 支持非流式和 SSE 流式两种调用方式。
pub struct AnthropicProvider {
    api_key: String,
    base_url: String,
    client: reqwest::Client,
    retry_config: RetryConfig,
}

impl AnthropicProvider {
    pub fn new(api_key: String) -> Self {
        Self {
            api_key,
            base_url: "https://api.anthropic.com".to_string(),
            client: reqwest::Client::new(),
            retry_config: RetryConfig::default(),
        }
    }

    pub fn with_base_url(mut self, url: String) -> Self {
        self.base_url = url;
        self
    }

    /// 构建发送给 Anthropic API 的请求体
    ///
    /// 使用 AnthropicApiMessage 剥离内部字段（uuid/parent_uuid/is_meta），
    /// 确保发送给 Anthropic API 的消息只包含 role 和 content。
    fn build_request_body(&self, request: &CompletionRequest) -> serde_json::Value {
        // 转换为 Anthropic API 格式，剥离内部字段
        let api_messages = AnthropicApiMessage::from_messages(&request.messages);

        let mut body = serde_json::json!({
            "model": request.model,
            "max_tokens": request.max_tokens,
            "messages": api_messages,
        });

        // 系统提示词：支持 cache_control 分段
        if let Some(cache_blocks) = &request.system_cache_blocks {
            // Anthropic prompt caching: 将系统提示词拆分为可缓存前缀 + 动态后缀
            // 可缓存前缀添加 cache_control: {"type": "ephemeral"}
            let mut system_parts = vec![];
            if !cache_blocks.cacheable_prefix.is_empty() {
                system_parts.push(serde_json::json!({
                    "type": "text",
                    "text": cache_blocks.cacheable_prefix,
                    "cache_control": {"type": "ephemeral"}
                }));
            }
            if !cache_blocks.dynamic_suffix.is_empty() {
                system_parts.push(serde_json::json!({
                    "type": "text",
                    "text": cache_blocks.dynamic_suffix,
                }));
            }
            if !system_parts.is_empty() {
                body["system"] = serde_json::json!(system_parts);
            }
        } else if let Some(system) = &request.system {
            body["system"] = serde_json::json!(system);
        }

        if let Some(temp) = request.temperature {
            body["temperature"] = serde_json::json!(temp);
        }

        if let Some(tools) = &request.tools {
            body["tools"] = serde_json::json!(tools);
        }

        if let Some(tool_choice) = &request.tool_choice {
            body["tool_choice"] = tool_choice.clone();
        }

        if let Some(metadata) = &request.metadata {
            body["metadata"] = serde_json::json!(metadata);
        }

        if request.stream {
            body["stream"] = serde_json::json!(true);
        }

        body
    }

    /// 获取 API 端点 URL
    fn messages_url(&self) -> String {
        format!("{}/v1/messages", self.base_url)
    }
}

#[async_trait]
impl LlmProvider for AnthropicProvider {
    /// 非流式调用：发送请求并等待完整响应
    async fn complete(&self, request: CompletionRequest) -> anyhow::Result<CompletionResponse> {
        let url = self.messages_url();
        let body = self.build_request_body(&request);
        let api_key = self.api_key.clone();
        let client = self.client.clone();

        let response = execute_with_retry(&self.retry_config, || {
            let url = url.clone();
            let body = body.clone();
            let api_key = api_key.clone();
            let client = client.clone();

            async move {
                let resp = client
                    .post(&url)
                    .header("x-api-key", &api_key)
                    .header("anthropic-version", "2023-06-01")
                    .header("anthropic-beta", "prompt-caching-2024-07-31")
                    .header("content-type", "application/json")
                    .json(&body)
                    .send()
                    .await?;
                Ok(resp)
            }
        })
        .await?;

        let status = response.status();
        if !status.is_success() {
            let error_text = response.text().await.unwrap_or_default();
            anyhow::bail!(
                "Anthropic API 错误 ({}): {}",
                status.as_u16(),
                error_text
            );
        }

        let completion: CompletionResponse = response.json().await?;
        Ok(completion)
    }

    /// 流式调用：返回 SSE 事件流
    ///
    /// 使用 reqwest-eventsource 解析 Anthropic SSE 协议，
    /// 将原始事件映射为统一的 StreamEvent 枚举。
    async fn stream(
        &self,
        mut request: CompletionRequest,
    ) -> anyhow::Result<Pin<Box<dyn Stream<Item = anyhow::Result<StreamEvent>> + Send>>> {
        request.stream = true;
        let url = self.messages_url();
        let body = self.build_request_body(&request);

        // 构建 SSE 请求
        let req = self
            .client
            .post(&url)
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", "2023-06-01")
            .header("anthropic-beta", "prompt-caching-2024-07-31")
            .header("content-type", "application/json")
            .json(&body);

        let es = EventSource::new(req)?;

        // 将 EventSource 转换为 StreamEvent 流
        let stream = es.filter_map(|event| async move {
            match event {
                Ok(Event::Message(msg)) => {
                    parse_anthropic_sse(&msg.event, &msg.data)
                }
                Ok(Event::Open) => None,
                Err(reqwest_eventsource::Error::StreamEnded) => None,
                Err(e) => Some(Err(anyhow::anyhow!("SSE 流错误: {}", e))),
            }
        });

        Ok(Box::pin(stream))
    }

    fn name(&self) -> &str {
        "anthropic"
    }

    fn available_models(&self) -> Vec<String> {
        vec![
            "smartcode-sonnet-4-20250514".to_string(),
            "smartcode-opus-4-20250514".to_string(),
            "smartcode-haiku-4-20250514".to_string(),
        ]
    }

    fn default_model(&self) -> &str {
        "smartcode-sonnet-4-20250514"
    }
}

/// 解析 Anthropic SSE 事件，映射到统一的 StreamEvent
///
/// Anthropic SSE 事件类型：
/// - message_start: 消息开始，包含 message_id 和 model
/// - content_block_start: 内容块开始（text 或 tool_use）
/// - content_block_delta: 内容增量（text_delta 或 input_json_delta）
/// - content_block_stop: 内容块结束
/// - message_delta: 消息级别更新（stop_reason、usage）
/// - message_stop: 消息完成（无需解析）
/// - error: 错误
/// - ping: 心跳（忽略）
fn parse_anthropic_sse(event_type: &str, data: &str) -> Option<anyhow::Result<StreamEvent>> {
    match event_type {
        "message_start" => {
            match serde_json::from_str::<SseMessageStart>(data) {
                Ok(msg) => Some(Ok(StreamEvent::Start {
                    message_id: msg.message.id,
                    model: msg.message.model,
                })),
                Err(e) => Some(Err(anyhow::anyhow!("解析 message_start 失败: {}", e))),
            }
        }

        "content_block_start" => {
            match serde_json::from_str::<SseContentBlockStart>(data) {
                Ok(block) => {
                    match block.content_block {
                        SseContentBlock::Text { .. } => {
                            // text 块的开始不需要特别处理，等待 delta
                            None
                        }
                        SseContentBlock::ToolUse { id, name } => {
                            Some(Ok(StreamEvent::ToolUseStart { id, name }))
                        }
                    }
                }
                Err(e) => Some(Err(anyhow::anyhow!("解析 content_block_start 失败: {}", e))),
            }
        }

        "content_block_delta" => {
            match serde_json::from_str::<SseContentBlockDelta>(data) {
                Ok(delta) => {
                    match delta.delta {
                        SseDelta::TextDelta { text } => {
                            Some(Ok(StreamEvent::TextDelta { text }))
                        }
                        SseDelta::InputJsonDelta { partial_json } => {
                            Some(Ok(StreamEvent::ToolUseDelta { partial_json }))
                        }
                    }
                }
                Err(e) => Some(Err(anyhow::anyhow!("解析 content_block_delta 失败: {}", e))),
            }
        }

        "content_block_stop" => {
            match serde_json::from_str::<SseContentBlockStop>(data) {
                Ok(stop) => Some(Ok(StreamEvent::BlockStop { index: stop.index })),
                Err(e) => Some(Err(anyhow::anyhow!("解析 content_block_stop 失败: {}", e))),
            }
        }

        "message_delta" => {
            match serde_json::from_str::<SseMessageDelta>(data) {
                Ok(delta) => {
                    let stop_reason = delta.delta.stop_reason.unwrap_or(StopReason::EndTurn);
                    Some(Ok(StreamEvent::MessageStop {
                        stop_reason,
                        usage: delta.usage,
                    }))
                }
                Err(e) => Some(Err(anyhow::anyhow!("解析 message_delta 失败: {}", e))),
            }
        }

        "message_stop" => {
            // 消息完全结束，前面 message_delta 已经处理了 stop_reason
            None
        }

        "error" => {
            match serde_json::from_str::<SseError>(data) {
                Ok(err) => Some(Ok(StreamEvent::Error {
                    error: format!("{}: {}", err.error.error_type, err.error.message),
                })),
                Err(_) => Some(Ok(StreamEvent::Error {
                    error: data.to_string(),
                })),
            }
        }

        "ping" => None,

        _ => {
            tracing::debug!("未知 SSE 事件类型: {}", event_type);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // ── Provider construction tests ──

    #[test]
    fn test_new_provider() {
        let p = AnthropicProvider::new("sk-test".into());
        assert_eq!(p.api_key, "sk-test");
        assert_eq!(p.base_url, "https://api.anthropic.com");
    }

    #[test]
    fn test_with_base_url() {
        let p = AnthropicProvider::new("key".into())
            .with_base_url("http://localhost:8080".into());
        assert_eq!(p.base_url, "http://localhost:8080");
    }

    #[test]
    fn test_messages_url() {
        let p = AnthropicProvider::new("key".into());
        assert_eq!(p.messages_url(), "https://api.anthropic.com/v1/messages");

        let p2 = p.with_base_url("http://proxy:3000".into());
        assert_eq!(p2.messages_url(), "http://proxy:3000/v1/messages");
    }

    #[test]
    fn test_provider_name() {
        let p = AnthropicProvider::new("key".into());
        assert_eq!(p.name(), "anthropic");
    }

    #[test]
    fn test_available_models() {
        let p = AnthropicProvider::new("key".into());
        let models = p.available_models();
        assert!(!models.is_empty());
        assert!(models.iter().any(|m| m.contains("smartcode")));
    }

    #[test]
    fn test_default_model() {
        let p = AnthropicProvider::new("key".into());
        assert!(p.default_model().contains("smartcode"));
    }

    // ── build_request_body tests ──

    fn make_request(stream: bool) -> CompletionRequest {
        CompletionRequest {
            model: "smartcode-sonnet-4-20250514".to_string(),
            messages: vec![Message {
                role: Role::User,
                content: vec![ContentBlock::Text { text: "Hello".to_string() }],
                id: None,
                uuid: Some("test-uuid".into()),
                parent_uuid: None,
                is_meta: false,
            }],
            system: Some("You are helpful.".into()),
            max_tokens: 1024,
            temperature: Some(0.7),
            tools: None,
            tool_choice: None,
            stream,
            metadata: None,
            system_cache_blocks: None,
        }
    }

    #[test]
    fn test_build_request_body_basic() {
        let p = AnthropicProvider::new("key".into());
        let req = make_request(false);
        let body = p.build_request_body(&req);

        assert_eq!(body["model"], "smartcode-sonnet-4-20250514");
        assert_eq!(body["max_tokens"], 1024);
        assert_eq!(body["system"], "You are helpful.");
        assert!(body["temperature"].as_f64().unwrap() > 0.69);
        assert!(body.get("stream").is_none() || body["stream"] == json!(false));
    }

    #[test]
    fn test_build_request_body_stream() {
        let p = AnthropicProvider::new("key".into());
        let req = make_request(true);
        let body = p.build_request_body(&req);
        assert_eq!(body["stream"], true);
    }

    #[test]
    fn test_build_request_body_strips_internal_fields() {
        let p = AnthropicProvider::new("key".into());
        let req = make_request(false);
        let body = p.build_request_body(&req);

        // Messages should not contain uuid/parent_uuid/is_meta
        let messages = body["messages"].as_array().unwrap();
        for msg in messages {
            assert!(msg.get("uuid").is_none(), "uuid should be stripped");
            assert!(msg.get("parent_uuid").is_none(), "parent_uuid should be stripped");
            assert!(msg.get("is_meta").is_none(), "is_meta should be stripped");
        }
    }

    #[test]
    fn test_build_request_body_no_system() {
        let p = AnthropicProvider::new("key".into());
        let mut req = make_request(false);
        req.system = None;
        let body = p.build_request_body(&req);
        assert!(body.get("system").is_none());
    }

    #[test]
    fn test_build_request_body_no_temperature() {
        let p = AnthropicProvider::new("key".into());
        let mut req = make_request(false);
        req.temperature = None;
        let body = p.build_request_body(&req);
        assert!(body.get("temperature").is_none());
    }

    #[test]
    fn test_build_request_body_with_tools() {
        let p = AnthropicProvider::new("key".into());
        let mut req = make_request(false);
        req.tools = Some(vec![ToolDefinition {
            name: "read_file".into(),
            description: "Read a file".into(),
            input_schema: json!({"type": "object", "properties": {"path": {"type": "string"}}}),
        }]);
        let body = p.build_request_body(&req);
        let tools = body["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 1);
    }

    #[test]
    fn test_build_request_body_with_metadata() {
        let p = AnthropicProvider::new("key".into());
        let mut req = make_request(false);
        let mut meta = std::collections::HashMap::new();
        meta.insert("user_id".into(), "u123".into());
        req.metadata = Some(meta);
        let body = p.build_request_body(&req);
        assert_eq!(body["metadata"]["user_id"], "u123");
    }

    // ── parse_anthropic_sse tests ──

    #[test]
    fn test_parse_message_start() {
        let data = r#"{"type":"message_start","message":{"id":"msg_123","type":"message","role":"assistant","content":[],"model":"smartcode-sonnet-4-20250514","stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":10,"output_tokens":0}}}"#;
        let result = parse_anthropic_sse("message_start", data);
        assert!(result.is_some());
        let event = result.unwrap().unwrap();
        match event {
            StreamEvent::Start { message_id, model } => {
                assert_eq!(message_id, "msg_123");
                assert!(model.contains("smartcode"));
            }
            _ => panic!("Expected Start event"),
        }
    }

    #[test]
    fn test_parse_content_block_start_text() {
        let data = r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#;
        let result = parse_anthropic_sse("content_block_start", data);
        // Text blocks return None (wait for deltas)
        assert!(result.is_none());
    }

    #[test]
    fn test_parse_content_block_start_tool_use() {
        let data = r#"{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_abc","name":"Read"}}"#;
        let result = parse_anthropic_sse("content_block_start", data);
        assert!(result.is_some());
        let event = result.unwrap().unwrap();
        match event {
            StreamEvent::ToolUseStart { id, name } => {
                assert_eq!(id, "toolu_abc");
                assert_eq!(name, "Read");
            }
            _ => panic!("Expected ToolUseStart"),
        }
    }

    #[test]
    fn test_parse_text_delta() {
        let data = r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hello"}}"#;
        let result = parse_anthropic_sse("content_block_delta", data);
        assert!(result.is_some());
        let event = result.unwrap().unwrap();
        match event {
            StreamEvent::TextDelta { text } => assert_eq!(text, "Hello"),
            _ => panic!("Expected TextDelta"),
        }
    }

    #[test]
    fn test_parse_input_json_delta() {
        let data = r#"{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"file\":"}}"#;
        let result = parse_anthropic_sse("content_block_delta", data);
        assert!(result.is_some());
        let event = result.unwrap().unwrap();
        match event {
            StreamEvent::ToolUseDelta { partial_json } => {
                assert!(partial_json.contains("file"));
            }
            _ => panic!("Expected ToolUseDelta"),
        }
    }

    #[test]
    fn test_parse_content_block_stop() {
        let data = r#"{"type":"content_block_stop","index":0}"#;
        let result = parse_anthropic_sse("content_block_stop", data);
        assert!(result.is_some());
        let event = result.unwrap().unwrap();
        match event {
            StreamEvent::BlockStop { index } => assert_eq!(index, 0),
            _ => panic!("Expected BlockStop"),
        }
    }

    #[test]
    fn test_parse_message_delta() {
        let data = r#"{"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null},"usage":{"input_tokens":100,"output_tokens":50,"cache_creation_input_tokens":0,"cache_read_input_tokens":0}}"#;
        let result = parse_anthropic_sse("message_delta", data);
        assert!(result.is_some());
        let event = result.unwrap().unwrap();
        match event {
            StreamEvent::MessageStop { stop_reason, usage } => {
                assert!(matches!(stop_reason, StopReason::EndTurn));
                assert_eq!(usage.output_tokens, 50);
            }
            _ => panic!("Expected MessageStop"),
        }
    }

    #[test]
    fn test_parse_message_delta_tool_use() {
        let data = r#"{"type":"message_delta","delta":{"stop_reason":"tool_use","stop_sequence":null},"usage":{"input_tokens":100,"output_tokens":30,"cache_creation_input_tokens":0,"cache_read_input_tokens":0}}"#;
        let result = parse_anthropic_sse("message_delta", data);
        let event = result.unwrap().unwrap();
        match event {
            StreamEvent::MessageStop { stop_reason, .. } => {
                assert!(matches!(stop_reason, StopReason::ToolUse));
            }
            _ => panic!("Expected MessageStop with ToolUse"),
        }
    }

    #[test]
    fn test_parse_message_stop() {
        let result = parse_anthropic_sse("message_stop", "{}");
        assert!(result.is_none());
    }

    #[test]
    fn test_parse_error() {
        let data = r#"{"type":"error","error":{"type":"overloaded_error","message":"Server is overloaded"}}"#;
        let result = parse_anthropic_sse("error", data);
        assert!(result.is_some());
        let event = result.unwrap().unwrap();
        match event {
            StreamEvent::Error { error } => {
                assert!(error.contains("overloaded"));
            }
            _ => panic!("Expected Error"),
        }
    }

    #[test]
    fn test_parse_error_malformed() {
        let result = parse_anthropic_sse("error", "not json at all");
        assert!(result.is_some());
        let event = result.unwrap().unwrap();
        match event {
            StreamEvent::Error { error } => {
                assert_eq!(error, "not json at all");
            }
            _ => panic!("Expected Error fallback"),
        }
    }

    #[test]
    fn test_parse_ping() {
        let result = parse_anthropic_sse("ping", "{}");
        assert!(result.is_none());
    }

    #[test]
    fn test_parse_unknown_event() {
        let result = parse_anthropic_sse("custom_event", "{}");
        assert!(result.is_none());
    }

    #[test]
    fn test_parse_malformed_message_start() {
        let result = parse_anthropic_sse("message_start", "not json");
        assert!(result.is_some());
        assert!(result.unwrap().is_err());
    }

    #[test]
    fn test_parse_malformed_content_block_delta() {
        let result = parse_anthropic_sse("content_block_delta", "{}");
        assert!(result.is_some());
        assert!(result.unwrap().is_err());
    }

    #[test]
    fn test_build_request_body_cache_control() {
        use super::super::types::SystemCacheBlocks;
        let p = AnthropicProvider::new("key".into());
        let mut req = make_request(false);
        req.system = None; // cache_blocks 优先于 system
        req.system_cache_blocks = Some(SystemCacheBlocks {
            cacheable_prefix: "You are a helpful assistant.".into(),
            dynamic_suffix: "Current date: 2025-01-01".into(),
        });
        let body = p.build_request_body(&req);

        let system = body["system"].as_array().unwrap();
        assert_eq!(system.len(), 2);
        // 第一段有 cache_control
        assert_eq!(system[0]["type"], "text");
        assert_eq!(system[0]["text"], "You are a helpful assistant.");
        assert_eq!(system[0]["cache_control"]["type"], "ephemeral");
        // 第二段没有 cache_control
        assert_eq!(system[1]["type"], "text");
        assert_eq!(system[1]["text"], "Current date: 2025-01-01");
        assert!(system[1].get("cache_control").is_none());
    }

    #[test]
    fn test_build_request_body_cache_control_empty_dynamic() {
        use super::super::types::SystemCacheBlocks;
        let p = AnthropicProvider::new("key".into());
        let mut req = make_request(false);
        req.system = None;
        req.system_cache_blocks = Some(SystemCacheBlocks {
            cacheable_prefix: "Static content".into(),
            dynamic_suffix: String::new(),
        });
        let body = p.build_request_body(&req);

        let system = body["system"].as_array().unwrap();
        assert_eq!(system.len(), 1);
        assert_eq!(system[0]["cache_control"]["type"], "ephemeral");
    }
}
