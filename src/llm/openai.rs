use async_trait::async_trait;
use futures::StreamExt;

use tokio_stream::Stream;
use std::pin::Pin;

use super::types::*;
use super::r#trait::LlmProvider;
use super::retry::{RetryConfig, execute_with_retry};

/// OpenAI 兼容 API 提供者
///
/// 支持 OpenAI 官方 API、ollama、vllm 以及任何 OpenAI 兼容端点。
/// 内部自动处理 SmartCode 消息格式与 OpenAI 格式之间的转换。
pub struct OpenAiProvider {
    api_key: String,
    base_url: String,
    client: reqwest::Client,
    retry_config: RetryConfig,
}

impl OpenAiProvider {
    pub fn new(api_key: String) -> Self {
        Self {
            api_key,
            base_url: "https://api.openai.com/v1".to_string(),
            client: reqwest::Client::new(),
            retry_config: RetryConfig::default(),
        }
    }

    pub fn with_base_url(mut self, url: String) -> Self {
        self.base_url = url;
        self
    }

    /// 获取 Chat Completions API 端点 URL
    fn completions_url(&self) -> String {
        format!("{}/chat/completions", self.base_url)
    }

    fn format_auth_header(api_key: &str) -> String {
        let trimmed = api_key.trim();
        if trimmed.to_ascii_lowercase().starts_with("bearer ") {
            trimmed.to_string()
        } else {
            format!("Bearer {}", trimmed)
        }
    }


    /// 将 SmartCode 内部消息格式转换为 OpenAI 消息格式
    ///
    /// 转换规则：
    /// - User/Assistant 角色映射：直接对应
    /// - ContentBlock::Text → 文本内容
    /// - ContentBlock::ToolUse → tool_calls 数组
    /// - ContentBlock::ToolResult → role=tool 的独立消息
    /// - ContentBlock::Image → image_url 类型内容
    fn convert_messages(messages: &[Message], system: Option<&str>) -> Vec<OpenAiMessage> {
        let mut result = Vec::new();

        // 系统提示词作为第一条消息
        if let Some(sys) = system {
            result.push(OpenAiMessage {
                role: "system".to_string(),
                content: Some(sys.to_string()),
                tool_calls: None,
                tool_call_id: None,
            });
        }

        for msg in messages {
            let role = match msg.role {
                Role::User => "user",
                Role::Assistant => "assistant",
                Role::System => "system",
            };

            // 分离工具调用结果和其他内容
            let mut text_parts = Vec::new();
            let mut tool_calls = Vec::new();
            let mut tool_results = Vec::new();

            for block in &msg.content {
                match block {
                    ContentBlock::Text { text } => {
                        text_parts.push(text.clone());
                    }
                    ContentBlock::ToolUse { id, name, input } => {
                        tool_calls.push(OpenAiToolCall {
                            id: id.clone(),
                            call_type: "function".to_string(),
                            function: OpenAiFunction {
                                name: name.clone(),
                                arguments: input.to_string(),
                            },
                        });
                    }
                    ContentBlock::ToolResult {
                        tool_use_id,
                        content,
                        ..
                    } => {
                        tool_results.push((tool_use_id.clone(), content.clone()));
                    }
                    ContentBlock::Image { source } => {
                        // OpenAI 图片以 data URL 格式传递
                        text_parts.push(format!(
                            "![image]({};base64,{})",
                            source.media_type, source.data
                        ));
                    }
                }
            }

            // 生成 assistant 消息（可能包含 tool_calls）
            if !text_parts.is_empty() || !tool_calls.is_empty() {
                let tc = if tool_calls.is_empty() {
                    None
                } else {
                    Some(tool_calls)
                };

                // OpenAI 规范：assistant 消息若有 tool_calls，content 可以为 null 或空字符串，
                // 但某些兼容 API（如百炼）要求 content 字段必须存在。
                // 统一处理为：有文本时填文本，无文本时填空字符串（而非 None/null）。
                let content = if text_parts.is_empty() {
                    if tc.is_some() {
                        Some(String::new()) // 有 tool_calls 时确保 content 不为 null
                    } else {
                        None
                    }
                } else {
                    Some(text_parts.join("\n"))
                };

                result.push(OpenAiMessage {
                    role: role.to_string(),
                    content,
                    tool_calls: tc,
                    tool_call_id: None,
                });
            }

            // 工具结果作为独立的 role=tool 消息
            for (tool_call_id, content) in tool_results {
                result.push(OpenAiMessage {
                    role: "tool".to_string(),
                    content: Some(content),
                    tool_calls: None,
                    tool_call_id: Some(tool_call_id),
                });
            }
        }

        result
    }

    /// 将 SmartCode 工具定义转换为 OpenAI 函数调用格式
    fn convert_tools(tools: &[ToolDefinition]) -> Vec<OpenAiToolDefinition> {
        tools
            .iter()
            .map(|t| OpenAiToolDefinition {
                tool_type: "function".to_string(),
                function: OpenAiFunctionDefinition {
                    name: t.name.clone(),
                    description: t.description.clone(),
                    parameters: t.input_schema.clone(),
                },
            })
            .collect()
    }

    /// 将 OpenAI 响应转换回 SmartCode 内部格式
    fn convert_response(oai_resp: OpenAiResponse) -> anyhow::Result<CompletionResponse> {
        let choice = oai_resp
            .choices
            .into_iter()
            .next()
            .ok_or_else(|| anyhow::anyhow!("OpenAI 响应中没有 choices"))?;

        let mut content = Vec::new();

        // 文本内容
        if let Some(text) = choice.message.content {
            if !text.is_empty() {
                content.push(ContentBlock::Text { text });
            }
        }

        // 工具调用
        if let Some(tool_calls) = choice.message.tool_calls {
            for tc in tool_calls {
                let input: serde_json::Value =
                    serde_json::from_str(&tc.function.arguments).unwrap_or_default();
                content.push(ContentBlock::ToolUse {
                    id: tc.id,
                    name: tc.function.name,
                    input,
                });
            }
        }

        // 映射 stop_reason
        let stop_reason = match choice.finish_reason.as_deref() {
            Some("stop") => Some(StopReason::EndTurn),
            Some("tool_calls") => Some(StopReason::ToolUse),
            Some("length") => Some(StopReason::MaxTokens),
            _ => Some(StopReason::EndTurn),
        };

        // 转换 usage
        let usage = oai_resp.usage.map(|u| Usage {
            input_tokens: u.prompt_tokens,
            output_tokens: u.completion_tokens,
            cache_creation_input_tokens: 0,
            cache_read_input_tokens: 0,
        }).unwrap_or_default();

        Ok(CompletionResponse {
            id: oai_resp.id,
            model: oai_resp.model,
            content,
            stop_reason,
            usage,
        })
    }

    /// 构建 OpenAI 请求体
    fn build_request_body(&self, request: &CompletionRequest) -> OpenAiRequest {
        let messages = Self::convert_messages(&request.messages, request.system.as_deref());
        let tools = request.tools.as_ref().map(|t| Self::convert_tools(t));

        // 流式模式下启用 include_usage，让 OpenAI 在最后一个 chunk 返回 token 用量
        let stream_options = if request.stream {
            Some(OpenAiStreamOptions { include_usage: true })
        } else {
            None
        };

        OpenAiRequest {
            model: request.model.clone(),
            messages,
            max_tokens: Some(request.max_tokens),
            temperature: request.temperature,
            tools,
            stream: request.stream,
            stream_options,
        }
    }
}

#[async_trait]
impl LlmProvider for OpenAiProvider {
    /// 非流式调用
    async fn complete(&self, request: CompletionRequest) -> anyhow::Result<CompletionResponse> {
        let url = self.completions_url();
        let body = self.build_request_body(&request);
        let api_key = self.api_key.clone();
        let client = self.client.clone();

        let response = execute_with_retry(&self.retry_config, || {
            let url = url.clone();
            let body_json = serde_json::to_value(&body).unwrap();
            let api_key = api_key.clone();
            let client = client.clone();

            async move {
                let resp = client
                    .post(&url)
                    .header("Authorization", Self::format_auth_header(&api_key))
                    .header("Content-Type", "application/json")
                    .json(&body_json)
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
                "OpenAI API 错误 ({}): {}",
                status.as_u16(),
                error_text
            );
        }

        let oai_resp: OpenAiResponse = response.json().await?;
        Self::convert_response(oai_resp)
    }

    /// 流式调用：解析 OpenAI SSE 格式
    ///
    /// OpenAI SSE 格式：
    /// - 每行 ` {json}` 包含一个 chunk
    /// - `data: [DONE]` 表示流结束
    /// - 需要跨 chunk 累积 tool_calls 的 arguments
    async fn stream(
        &self,
        mut request: CompletionRequest,
    ) -> anyhow::Result<Pin<Box<dyn Stream<Item = anyhow::Result<StreamEvent>> + Send>>> {
        request.stream = true;
        let url = self.completions_url();
        let body = self.build_request_body(&request);

        let response = self
            .client
            .post(&url)
            .header("Authorization", Self::format_auth_header(&self.api_key))
            .header("Content-Type", "application/json")
            .json(&body)
            .send()
            .await?;

        let status = response.status();
        if !status.is_success() {
            let error_text = response.text().await.unwrap_or_default();
            anyhow::bail!(
                "OpenAI API 流式请求错误 ({}): {}",
                status.as_u16(),
                error_text
            );
        }

        // 使用 bytes stream 逐行解析 SSE
        let byte_stream = response.bytes_stream();

        // 基于请求内容估算输入 token 数（~4 chars/token），作为 API 不返回 usage 时的保底
        let request_chars: u64 = request.messages.iter()
            .map(|m| {
                let content_len: u64 = m.content.iter().map(|c| {
                    match c {
                        crate::llm::types::ContentBlock::Text { text } => text.chars().count() as u64,
                        crate::llm::types::ContentBlock::ToolUse { name, input, .. } => {
                            name.chars().count() as u64 + input.to_string().chars().count() as u64
                        }
                        crate::llm::types::ContentBlock::ToolResult { content, .. } => {
                            content.chars().count() as u64
                        }
                        _ => 0,
                    }
                }).sum();
                content_len
            })
            .sum();
        let system_chars: u64 = request.system.as_ref().map(|s| s.chars().count() as u64).unwrap_or(0);
        let estimated_input_tokens = (request_chars + system_chars).max(1).div_ceil(4);

        // 状态：跟踪当前流的消息 ID、model，以及正在构建的 tool_calls
        let stream = OpenAiSseStream::new(byte_stream, estimated_input_tokens);

        Ok(Box::pin(stream))
    }

    fn name(&self) -> &str {
        "openai"
    }

    fn available_models(&self) -> Vec<String> {
        vec![
            "gpt-4o".to_string(),
            "gpt-4o-mini".to_string(),
            "o1".to_string(),
        ]
    }

    fn default_model(&self) -> &str {
        "gpt-4o"
    }
}

// ─── OpenAI SSE 流解析器 ───

use pin_project_lite::pin_project;
use std::task::{Context, Poll};
use std::collections::VecDeque;
use bytes::Bytes;

// OpenAI SSE 流解析器
// 将原始字节流解析为 StreamEvent 序列。
// 处理跨 chunk 的行拼接和 tool_calls 累积。
pin_project! {
    struct OpenAiSseStream<S> {
        #[pin]
        inner: S,
        buffer: String,                  // 行缓冲区，处理跨 chunk 的不完整行
        started: bool,                   // 是否已发送 Start 事件
        message_id: String,              // 当前消息 ID
        model: String,                   // 当前模型
        pending_events: VecDeque<anyhow::Result<StreamEvent>>,  // 待发送的事件队列（VecDeque 避免 O(n) pop_front）
        active_tool_calls: std::collections::HashMap<usize, (String, String)>,  // tool_call 累积
        final_usage: Option<Usage>,      // 累积的 usage
        done: bool,                      // 是否已完成
        estimated_input_tokens: u64,     // 基于请求内容估算的输入 token 数
    }
}

impl<S> OpenAiSseStream<S> {
    fn new(inner: S, estimated_input_tokens: u64) -> Self {
        Self {
            inner,
            buffer: String::new(),
            started: false,
            message_id: String::new(),
            model: String::new(),
            pending_events: VecDeque::new(),
            active_tool_calls: std::collections::HashMap::new(),
            final_usage: None,
            done: false,
            estimated_input_tokens,
        }
    }
}

impl<S> Stream for OpenAiSseStream<S>
where
    S: Stream<Item = Result<Bytes, reqwest::Error>> + Unpin,
{
    type Item = anyhow::Result<StreamEvent>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let mut this = self.project();

        // 优先返回缓存的事件
        if !this.pending_events.is_empty() {
            return Poll::Ready(Some(this.pending_events.pop_front().unwrap()));
        }

        if *this.done {
            return Poll::Ready(None);
        }

        // 从内层流读取数据
        match this.inner.poll_next_unpin(cx) {
            Poll::Ready(Some(Ok(bytes))) => {
                let text = String::from_utf8_lossy(&bytes);
                this.buffer.push_str(&text);

                // 逐行解析
                while let Some(newline_pos) = this.buffer.find('\n') {
                    let line = this.buffer[..newline_pos].trim().to_string();
                    *this.buffer = this.buffer[newline_pos + 1..].to_string();

                    if line.is_empty() || line.starts_with(':') {
                        continue;
                    }

                    if let Some(data) = line.strip_prefix("data: ") {
                        if data == "[DONE]" {
                            // 流结束 — 仅在尚未通过 finish_reason 发送过
                            // MessageStop 时才补发（避免覆盖 ToolUse 等 stop_reason）
                            if !*this.done {
                                // 如果仍有未关闭的 tool_calls，先关闭并修正 stop_reason
                                let has_tools = !this.active_tool_calls.is_empty();
                                if has_tools {
                                    let indices: Vec<usize> =
                                        this.active_tool_calls.keys().cloned().collect();
                                    for idx in indices {
                                        this.pending_events.push_back(Ok(StreamEvent::BlockStop {
                                            index: idx,
                                        }));
                                    }
                                    this.active_tool_calls.clear();
                                }

                                let stop_reason = if has_tools {
                                    StopReason::ToolUse
                                } else {
                                    StopReason::EndTurn
                                };
                                let usage = this.final_usage.take().unwrap_or_default();
                                this.pending_events.push_back(Ok(StreamEvent::MessageStop {
                                    stop_reason,
                                    usage,
                                }));
                            }
                            *this.done = true;
                            break;
                        }

                        // 解析 JSON chunk
                        if let Ok(chunk) = serde_json::from_str::<OpenAiStreamChunk>(data) {
                            // 首次收到 chunk，发送 Start 事件
                            if !*this.started {
                                *this.started = true;
                                *this.message_id = chunk.id.clone();
                                *this.model = chunk.model.clone();
                                this.pending_events.push_back(Ok(StreamEvent::Start {
                                    message_id: chunk.id.clone(),
                                    model: chunk.model.clone(),
                                }));
                            }

                            // 记录 usage（OpenAI 可能在最后一个 chunk 返回）
                            if let Some(usage) = chunk.usage {
                                *this.final_usage = Some(Usage {
                                    input_tokens: usage.prompt_tokens,
                                    output_tokens: usage.completion_tokens,
                                    cache_creation_input_tokens: 0,
                                    cache_read_input_tokens: 0,
                                });
                            } else if !chunk.choices.is_empty() {
                                // 某些 OpenAI 兼容端点（如部分 qwen 兼容流接口）不会返回 usage。
                                // 逐 chunk 累积文本字符数，按 ~4 chars/token 估算 output_tokens。
                                let chunk_chars: u64 = chunk.choices.iter()
                                    .filter_map(|choice| choice.delta.content.as_ref())
                                    .map(|text| text.chars().count() as u64)
                                    .sum();
                                if chunk_chars > 0 {
                                    let existing = this.final_usage.get_or_insert(Usage {
                                        input_tokens: *this.estimated_input_tokens,
                                        output_tokens: 0,
                                        cache_creation_input_tokens: 0,
                                        cache_read_input_tokens: 0,
                                    });
                                    existing.output_tokens += chunk_chars.div_ceil(4);
                                }
                            }

                            // 处理每个 choice
                            for choice in &chunk.choices {
                                // 文本增量
                                if let Some(text) = &choice.delta.content {
                                    if !text.is_empty() {
                                        this.pending_events.push_back(Ok(StreamEvent::TextDelta {
                                            text: text.clone(),
                                        }));
                                    }
                                }

                                // 工具调用增量
                                if let Some(tool_calls) = &choice.delta.tool_calls {
                                    for tc in tool_calls {
                                        if let Some(func) = &tc.function {
                                            // 新工具调用开始
                                            if let Some(name) = &func.name {
                                                // 确保 id 不为空——某些 API 可能不返回 id，
                                                // 我们生成一个以保证 tool_call_id 匹配
                                                let id = tc.id.clone()
                                                    .filter(|s| !s.is_empty())
                                                    .unwrap_or_else(|| format!("call_{}", tc.index));
                                                this.active_tool_calls
                                                    .insert(tc.index, (id.clone(), name.clone()));
                                                this.pending_events.push_back(Ok(
                                                    StreamEvent::ToolUseStart {
                                                        id,
                                                        name: name.clone(),
                                                    },
                                                ));
                                            }

                                            // 参数增量
                                            if let Some(args) = &func.arguments {
                                                if !args.is_empty() {
                                                    this.pending_events.push_back(Ok(
                                                        StreamEvent::ToolUseDelta {
                                                            partial_json: args.clone(),
                                                        },
                                                    ));
                                                }
                                            }
                                        }
                                    }
                                }

                                // finish_reason 不为空时，处理停止
                                if let Some(reason) = &choice.finish_reason {
                                    let mut stop_reason = match reason.as_str() {
                                        "stop" => StopReason::EndTurn,
                                        "tool_calls" => StopReason::ToolUse,
                                        "length" => StopReason::MaxTokens,
                                        _ => StopReason::EndTurn,
                                    };

                                    // 关键修正：某些 OpenAI 兼容 API（如百炼）在有 tool_calls 时
                                    // 仍然返回 finish_reason="stop"。
                                    // 如果存在活跃的 tool_calls，强制修正为 ToolUse。
                                    if !this.active_tool_calls.is_empty()
                                        && stop_reason == StopReason::EndTurn
                                    {
                                        tracing::debug!(
                                            "修正 stop_reason: EndTurn → ToolUse（存在 {} 个活跃 tool_calls）",
                                            this.active_tool_calls.len(),
                                        );
                                        stop_reason = StopReason::ToolUse;
                                    }

                                    // 关闭所有活跃的 tool_call blocks
                                    let indices: Vec<usize> =
                                        this.active_tool_calls.keys().cloned().collect();
                                    for idx in indices {
                                        this.pending_events.push_back(Ok(StreamEvent::BlockStop {
                                            index: idx,
                                        }));
                                    }
                                    this.active_tool_calls.clear();

                                    // 如果是最后一个带 finish_reason 的 chunk
                                    let usage = this.final_usage.take().unwrap_or_default();
                                    this.pending_events.push_back(Ok(StreamEvent::MessageStop {
                                        stop_reason,
                                        usage,
                                    }));
                                    *this.done = true;
                                }
                            }
                        }
                    }
                }

                // 返回第一个待处理的事件
                if !this.pending_events.is_empty() {
                    Poll::Ready(Some(this.pending_events.pop_front().unwrap()))
                } else {
                    // 需要更多数据
                    cx.waker().wake_by_ref();
                    Poll::Pending
                }
            }
            Poll::Ready(Some(Err(e))) => {
                Poll::Ready(Some(Err(anyhow::anyhow!("流读取错误: {}", e))))
            }
            Poll::Ready(None) => {
                // 流结束但没收到 [DONE]
                if !*this.done {
                    *this.done = true;
                    // 关闭未完成的 tool_calls
                    let has_tools = !this.active_tool_calls.is_empty();
                    if has_tools {
                        let indices: Vec<usize> =
                            this.active_tool_calls.keys().cloned().collect();
                        for idx in indices {
                            this.pending_events.push_back(Ok(StreamEvent::BlockStop {
                                index: idx,
                            }));
                        }
                        this.active_tool_calls.clear();
                    }

                    let stop_reason = if has_tools {
                        StopReason::ToolUse
                    } else {
                        StopReason::EndTurn
                    };
                    let usage = this.final_usage.take().unwrap_or_default();
                    this.pending_events.push_back(Ok(StreamEvent::MessageStop {
                        stop_reason,
                        usage,
                    }));
                    // Return first pending event
                    Poll::Ready(Some(this.pending_events.pop_front().unwrap()))
                } else {
                    Poll::Ready(None)
                }
            }
            Poll::Pending => Poll::Pending,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // ── Provider construction ──

    #[test]
    fn test_new_provider() {
        let p = OpenAiProvider::new("sk-test".into());
        assert_eq!(p.api_key, "sk-test");
        assert_eq!(p.base_url, "https://api.openai.com/v1");
    }

    #[test]
    fn test_with_base_url() {
        let p = OpenAiProvider::new("key".into())
            .with_base_url("http://localhost:11434/v1".into());
        assert_eq!(p.base_url, "http://localhost:11434/v1");
    }

    #[test]
    fn test_completions_url() {
        let p = OpenAiProvider::new("key".into());
        assert_eq!(p.completions_url(), "https://api.openai.com/v1/chat/completions");
    }

    #[test]
    fn test_provider_name() {
        let p = OpenAiProvider::new("key".into());
        assert_eq!(p.name(), "openai");
    }

    #[test]
    fn test_available_models() {
        let p = OpenAiProvider::new("key".into());
        let models = p.available_models();
        assert!(models.iter().any(|m| m.contains("gpt")));
    }

    #[test]
    fn test_default_model() {
        let p = OpenAiProvider::new("key".into());
        assert_eq!(p.default_model(), "gpt-4o");
    }

    // ── convert_messages tests ──

    fn make_user_msg(text: &str) -> Message {
        Message {
            role: Role::User,
            content: vec![ContentBlock::Text { text: text.to_string() }],
            id: None, uuid: None, parent_uuid: None, is_meta: false,
        }
    }

    fn make_assistant_msg(text: &str) -> Message {
        Message {
            role: Role::Assistant,
            content: vec![ContentBlock::Text { text: text.to_string() }],
            id: None, uuid: None, parent_uuid: None, is_meta: false,
        }
    }

    #[test]
    fn test_convert_messages_with_system() {
        let msgs = vec![make_user_msg("Hello")];
        let result = OpenAiProvider::convert_messages(&msgs, Some("Be helpful"));
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].role, "system");
        assert_eq!(result[0].content.as_ref().unwrap(), "Be helpful");
        assert_eq!(result[1].role, "user");
    }

    #[test]
    fn test_convert_messages_no_system() {
        let msgs = vec![make_user_msg("Hi")];
        let result = OpenAiProvider::convert_messages(&msgs, None);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].role, "user");
    }

    #[test]
    fn test_convert_messages_tool_use() {
        let msg = Message {
            role: Role::Assistant,
            content: vec![
                ContentBlock::Text { text: "Let me read that.".into() },
                ContentBlock::ToolUse {
                    id: "call_123".into(),
                    name: "read_file".into(),
                    input: json!({"path": "/tmp/a.rs"}),
                },
            ],
            id: None, uuid: None, parent_uuid: None, is_meta: false,
        };
        let result = OpenAiProvider::convert_messages(&[msg], None);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].role, "assistant");
        assert!(result[0].content.is_some());
        let tc = result[0].tool_calls.as_ref().unwrap();
        assert_eq!(tc.len(), 1);
        assert_eq!(tc[0].function.name, "read_file");
        assert_eq!(tc[0].id, "call_123");
    }

    #[test]
    fn test_convert_messages_tool_result() {
        let msg = Message {
            role: Role::User,
            content: vec![ContentBlock::ToolResult {
                tool_use_id: "call_123".into(),
                content: "file contents here".into(),
                is_error: false,
            }],
            id: None, uuid: None, parent_uuid: None, is_meta: false,
        };
        let result = OpenAiProvider::convert_messages(&[msg], None);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].role, "tool");
        assert_eq!(result[0].tool_call_id.as_ref().unwrap(), "call_123");
        assert_eq!(result[0].content.as_ref().unwrap(), "file contents here");
    }

    #[test]
    fn test_convert_messages_image() {
        let msg = Message {
            role: Role::User,
            content: vec![ContentBlock::Image {
                source: ImageSource {
                    source_type: "base64".into(),
                    media_type: "image/png".into(),
                    data: "iVBOR...".into(),
                },
            }],
            id: None, uuid: None, parent_uuid: None, is_meta: false,
        };
        let result = OpenAiProvider::convert_messages(&[msg], None);
        assert_eq!(result.len(), 1);
        let content = result[0].content.as_ref().unwrap();
        assert!(content.contains("image/png"));
        assert!(content.contains("iVBOR"));
    }

    #[test]
    fn test_convert_messages_multi_text() {
        let msg = Message {
            role: Role::User,
            content: vec![
                ContentBlock::Text { text: "First part".into() },
                ContentBlock::Text { text: "Second part".into() },
            ],
            id: None, uuid: None, parent_uuid: None, is_meta: false,
        };
        let result = OpenAiProvider::convert_messages(&[msg], None);
        let content = result[0].content.as_ref().unwrap();
        assert!(content.contains("First part"));
        assert!(content.contains("Second part"));
    }

    // ── convert_tools tests ──

    #[test]
    fn test_convert_tools() {
        let tools = vec![
            ToolDefinition {
                name: "read".into(),
                description: "Read a file".into(),
                input_schema: json!({"type": "object"}),
            },
            ToolDefinition {
                name: "write".into(),
                description: "Write a file".into(),
                input_schema: json!({"type": "object"}),
            },
        ];
        let result = OpenAiProvider::convert_tools(&tools);
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].tool_type, "function");
        assert_eq!(result[0].function.name, "read");
        assert_eq!(result[1].function.name, "write");
    }

    #[test]
    fn test_convert_tools_empty() {
        let result = OpenAiProvider::convert_tools(&[]);
        assert!(result.is_empty());
    }

    // ── convert_response tests ──

    #[test]
    fn test_convert_response_text_only() {
        let oai = OpenAiResponse {
            id: "chatcmpl-abc".into(),
            model: "gpt-4o".into(),
            choices: vec![OpenAiChoice {
                index: 0,
                message: OpenAiMessage {
                    role: "assistant".into(),
                    content: Some("Hello!".into()),
                    tool_calls: None,
                    tool_call_id: None,
                },
                finish_reason: Some("stop".into()),
            }],
            usage: Some(OpenAiUsage {
                prompt_tokens: 10,
                completion_tokens: 5,
                total_tokens: 15,
            }),
        };
        let result = OpenAiProvider::convert_response(oai).unwrap();
        assert_eq!(result.id, "chatcmpl-abc");
        assert_eq!(result.model, "gpt-4o");
        assert_eq!(result.content.len(), 1);
        assert!(matches!(&result.content[0], ContentBlock::Text { text } if text == "Hello!"));
        assert_eq!(result.stop_reason, Some(StopReason::EndTurn));
        assert_eq!(result.usage.input_tokens, 10);
        assert_eq!(result.usage.output_tokens, 5);
    }

    #[test]
    fn test_convert_response_tool_calls() {
        let oai = OpenAiResponse {
            id: "chatcmpl-xyz".into(),
            model: "gpt-4o".into(),
            choices: vec![OpenAiChoice {
                index: 0,
                message: OpenAiMessage {
                    role: "assistant".into(),
                    content: None,
                    tool_calls: Some(vec![OpenAiToolCall {
                        id: "call_1".into(),
                        call_type: "function".into(),
                        function: OpenAiFunction {
                            name: "read_file".into(),
                            arguments: r#"{"path":"/tmp/a"}"#.into(),
                        },
                    }]),
                    tool_call_id: None,
                },
                finish_reason: Some("tool_calls".into()),
            }],
            usage: None,
        };
        let result = OpenAiProvider::convert_response(oai).unwrap();
        assert_eq!(result.content.len(), 1);
        assert!(matches!(&result.content[0], ContentBlock::ToolUse { name, .. } if name == "read_file"));
        assert_eq!(result.stop_reason, Some(StopReason::ToolUse));
    }

    #[test]
    fn test_convert_response_max_tokens() {
        let oai = OpenAiResponse {
            id: "id".into(),
            model: "m".into(),
            choices: vec![OpenAiChoice {
                index: 0,
                message: OpenAiMessage {
                    role: "assistant".into(),
                    content: Some("truncated...".into()),
                    tool_calls: None,
                    tool_call_id: None,
                },
                finish_reason: Some("length".into()),
            }],
            usage: None,
        };
        let result = OpenAiProvider::convert_response(oai).unwrap();
        assert_eq!(result.stop_reason, Some(StopReason::MaxTokens));
    }

    #[test]
    fn test_convert_response_no_choices() {
        let oai = OpenAiResponse {
            id: "id".into(),
            model: "m".into(),
            choices: vec![],
            usage: None,
        };
        let result = OpenAiProvider::convert_response(oai);
        assert!(result.is_err());
    }

    #[test]
    fn test_convert_response_empty_text_skipped() {
        let oai = OpenAiResponse {
            id: "id".into(),
            model: "m".into(),
            choices: vec![OpenAiChoice {
                index: 0,
                message: OpenAiMessage {
                    role: "assistant".into(),
                    content: Some("".into()),
                    tool_calls: None,
                    tool_call_id: None,
                },
                finish_reason: Some("stop".into()),
            }],
            usage: None,
        };
        let result = OpenAiProvider::convert_response(oai).unwrap();
        assert!(result.content.is_empty());
    }

    // ── build_request_body tests ──

    #[test]
    fn test_build_request_body_stream_options() {
        let p = OpenAiProvider::new("key".into());
        let req = CompletionRequest {
            model: "gpt-4o".into(),
            messages: vec![make_user_msg("hi")],
            system: None,
            max_tokens: 1024,
            temperature: None,
            tools: None,
            tool_choice: None,
            stream: true,
            metadata: None,
            system_cache_blocks: None,
        };
        let body = p.build_request_body(&req);
        assert!(body.stream);
        assert!(body.stream_options.is_some());
        assert!(body.stream_options.unwrap().include_usage);
    }

    #[test]
    fn test_build_request_body_no_stream_options() {
        let p = OpenAiProvider::new("key".into());
        let req = CompletionRequest {
            model: "gpt-4o".into(),
            messages: vec![make_user_msg("hi")],
            system: None,
            max_tokens: 1024,
            temperature: None,
            tools: None,
            tool_choice: None,
            stream: false,
            metadata: None,
            system_cache_blocks: None,
        };
        let body = p.build_request_body(&req);
        assert!(!body.stream);
        assert!(body.stream_options.is_none());
    }
}
