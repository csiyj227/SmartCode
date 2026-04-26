//! 公共 SDK 类型
//!
//! 用于将 SmartCode 嵌入为库时的公共类型定义。
//! 提供查询请求、响应及工具/用量记录的序列化结构。

use serde::{Deserialize, Serialize};

/// SDK 查询请求
///
/// 用于通过库接口提交查询。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueryRequest {
    /// 用户提示
    pub prompt: String,
    /// 模型名称
    pub model: Option<String>,
    /// 最大 token 数
    pub max_tokens: Option<u32>,
    /// 系统提示
    pub system_prompt: Option<String>,
    /// 允许使用的工具列表
    pub tools: Option<Vec<String>>,
}

impl QueryRequest {
    /// 创建简单查询请求
    pub fn new(prompt: impl Into<String>) -> Self {
        Self {
            prompt: prompt.into(),
            model: None,
            max_tokens: None,
            system_prompt: None,
            tools: None,
        }
    }

    /// 设置模型
    pub fn with_model(mut self, model: impl Into<String>) -> Self {
        self.model = Some(model.into());
        self
    }

    /// 设置最大 token 数
    pub fn with_max_tokens(mut self, max_tokens: u32) -> Self {
        self.max_tokens = Some(max_tokens);
        self
    }

    /// 设置系统提示
    pub fn with_system_prompt(mut self, prompt: impl Into<String>) -> Self {
        self.system_prompt = Some(prompt.into());
        self
    }

    /// 设置工具列表
    pub fn with_tools(mut self, tools: Vec<String>) -> Self {
        self.tools = Some(tools);
        self
    }
}

/// SDK 查询响应
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueryResponse {
    /// LLM 输出文本
    pub text: String,
    /// 工具使用记录
    pub tool_uses: Vec<ToolUseRecord>,
    /// Token 用量
    pub usage: UsageRecord,
    /// 总费用（USD）
    pub cost_usd: f64,
}

impl QueryResponse {
    /// 创建空响应
    pub fn empty() -> Self {
        Self {
            text: String::new(),
            tool_uses: Vec::new(),
            usage: UsageRecord::default(),
            cost_usd: 0.0,
        }
    }

    /// 是否使用了工具
    pub fn has_tool_uses(&self) -> bool {
        !self.tool_uses.is_empty()
    }

    /// 是否有任何工具执行出错
    pub fn has_tool_errors(&self) -> bool {
        self.tool_uses.iter().any(|t| t.is_error)
    }
}

/// 工具使用记录
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolUseRecord {
    /// 工具名称
    pub name: String,
    /// 工具输入
    pub input: serde_json::Value,
    /// 工具输出
    pub output: String,
    /// 是否出错
    pub is_error: bool,
}

/// Token 用量记录
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct UsageRecord {
    /// 输入 token 数
    pub input_tokens: u64,
    /// 输出 token 数
    pub output_tokens: u64,
}

impl UsageRecord {
    /// 总 token 数
    pub fn total(&self) -> u64 {
        self.input_tokens + self.output_tokens
    }
}

// ── SmartCodeClient builder & types ──

/// 客户端配置
///
/// 配置 SmartCodeClient 的模型、提供商、工具等。
#[derive(Debug, Clone)]
pub struct ClientConfig {
    /// 模型名称
    pub model: String,
    /// 提供商名称
    pub provider: String,
    /// API 密钥
    pub api_key: Option<String>,
    /// API 基础 URL
    pub base_url: Option<String>,
    /// 最大 token 数
    pub max_tokens: Option<u32>,
    /// 最大预算（USD）
    pub max_budget_usd: Option<f64>,
    /// 允许使用的工具列表
    pub allowed_tools: Vec<String>,
    /// 工作目录
    pub cwd: Option<String>,
    /// 系统提示
    pub system_prompt: Option<String>,
    /// 请求超时（秒）
    pub timeout_secs: u64,
}

impl Default for ClientConfig {
    fn default() -> Self {
        Self {
            model: "smartcode-sonnet-4-20250514".to_string(),
            provider: "anthropic".to_string(),
            api_key: None,
            base_url: None,
            max_tokens: None,
            max_budget_usd: None,
            allowed_tools: Vec::new(),
            cwd: None,
            system_prompt: None,
            timeout_secs: 300,
        }
    }
}

/// SmartCode 客户端
///
/// 用于以库形式嵌入 SmartCode 时的主入口。
/// 通过 builder 模式配置后，使用 `query()` 发送请求。
pub struct SmartCodeClient {
    /// 客户端配置
    config: ClientConfig,
    /// 是否已初始化
    initialized: bool,
}

impl SmartCodeClient {
    /// 创建新的客户端 builder
    pub fn builder() -> SmartCodeClientBuilder {
        SmartCodeClientBuilder {
            config: ClientConfig::default(),
        }
    }

    /// 获取当前配置（只读）
    pub fn config(&self) -> &ClientConfig {
        &self.config
    }

    /// 是否已初始化
    pub fn is_initialized(&self) -> bool {
        self.initialized
    }

    /// 初始化客户端
    ///
    /// 验证配置、建立连接。必须在 `query()` 之前调用。
    pub async fn initialize(&mut self) -> anyhow::Result<()> {
        tracing::info!("Initializing SmartCodeClient");
        tracing::debug!(
            "Model: {}, Provider: {}",
            self.config.model,
            self.config.provider
        );
        self.initialized = true;
        Ok(())
    }

    /// 发送查询
    ///
    /// 将 QueryRequest 发送到配置的模型，返回 QueryResponse。
    /// 客户端必须先调用 `initialize()`。
    pub async fn query(&self, request: QueryRequest) -> anyhow::Result<QueryResponse> {
        if !self.initialized {
            anyhow::bail!("Client not initialized. Call initialize() first.");
        }
        tracing::debug!("Sending query: {}", request.prompt);
        // 桩实现
        Ok(QueryResponse::empty())
    }

    /// 发送查询并通过回调接收流式事件
    pub async fn query_streaming<F>(
        &self,
        _request: QueryRequest,
        mut on_event: F,
    ) -> anyhow::Result<QueryResponse>
    where
        F: FnMut(StreamEvent),
    {
        if !self.initialized {
            anyhow::bail!("Client not initialized. Call initialize() first.");
        }

        // 发送开始事件
        on_event(StreamEvent::Started {
            model: self.config.model.clone(),
        });

        // 桩实现：发送完成事件
        on_event(StreamEvent::Done {
            usage: UsageRecord::default(),
            cost_usd: 0.0,
        });

        Ok(QueryResponse::empty())
    }
}

/// SmartCodeClient 构建器
pub struct SmartCodeClientBuilder {
    config: ClientConfig,
}

impl SmartCodeClientBuilder {
    /// 设置模型
    pub fn model(mut self, model: impl Into<String>) -> Self {
        self.config.model = model.into();
        self
    }

    /// 设置提供商
    pub fn provider(mut self, provider: impl Into<String>) -> Self {
        self.config.provider = provider.into();
        self
    }

    /// 设置 API 密钥
    pub fn api_key(mut self, key: impl Into<String>) -> Self {
        self.config.api_key = Some(key.into());
        self
    }

    /// 设置 API 基础 URL
    pub fn base_url(mut self, url: impl Into<String>) -> Self {
        self.config.base_url = Some(url.into());
        self
    }

    /// 设置最大 token 数
    pub fn max_tokens(mut self, n: u32) -> Self {
        self.config.max_tokens = Some(n);
        self
    }

    /// 设置最大预算
    pub fn max_budget_usd(mut self, budget: f64) -> Self {
        self.config.max_budget_usd = Some(budget);
        self
    }

    /// 设置允许的工具列表
    pub fn allowed_tools(mut self, tools: Vec<String>) -> Self {
        self.config.allowed_tools = tools;
        self
    }

    /// 设置工作目录
    pub fn cwd(mut self, cwd: impl Into<String>) -> Self {
        self.config.cwd = Some(cwd.into());
        self
    }

    /// 设置系统提示
    pub fn system_prompt(mut self, prompt: impl Into<String>) -> Self {
        self.config.system_prompt = Some(prompt.into());
        self
    }

    /// 设置请求超时
    pub fn timeout_secs(mut self, secs: u64) -> Self {
        self.config.timeout_secs = secs;
        self
    }

    /// 构建客户端
    pub fn build(self) -> SmartCodeClient {
        SmartCodeClient {
            config: self.config,
            initialized: false,
        }
    }
}

/// 工具调用事件
///
/// 在流式查询中，通知调用方工具调用的进度。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCallEvent {
    /// 工具名称
    pub tool_name: String,
    /// 工具调用 ID
    pub call_id: String,
    /// 工具调用阶段
    pub phase: ToolCallPhase,
    /// 工具输入（开始阶段）
    pub input: Option<serde_json::Value>,
    /// 工具输出（结束阶段）
    pub output: Option<String>,
    /// 是否出错
    pub is_error: bool,
}

/// 工具调用阶段
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum ToolCallPhase {
    /// 开始调用
    #[serde(rename = "start")]
    Start,
    /// 调用完成
    #[serde(rename = "end")]
    End,
}

/// 流式事件
///
/// 在流式查询过程中发出的事件。
#[derive(Debug, Clone)]
pub enum StreamEvent {
    /// 查询开始
    Started {
        /// 使用的模型
        model: String,
    },
    /// 文本增量
    TextDelta {
        /// 增量文本
        delta: String,
    },
    /// 工具调用事件
    ToolCall(ToolCallEvent),
    /// 查询完成
    Done {
        /// Token 用量
        usage: UsageRecord,
        /// 费用
        cost_usd: f64,
    },
    /// 错误
    Error {
        /// 错误信息
        message: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试查询请求序列化
    #[test]
    fn test_query_request_serialize() {
        let req = QueryRequest::new("hello")
            .with_model("smartcode-3")
            .with_max_tokens(1024);

        let json = serde_json::to_string(&req).unwrap();
        assert!(json.contains(r#""prompt":"hello""#));
        assert!(json.contains(r#""model":"smartcode-3""#));
    }

    /// 测试查询请求反序列化
    #[test]
    fn test_query_request_deserialize() {
        let json = r#"{"prompt":"test","model":null,"max_tokens":null,"system_prompt":null,"tools":null}"#;
        let req: QueryRequest = serde_json::from_str(json).unwrap();
        assert_eq!(req.prompt, "test");
    }

    /// 测试空响应
    #[test]
    fn test_empty_response() {
        let resp = QueryResponse::empty();
        assert!(resp.text.is_empty());
        assert!(!resp.has_tool_uses());
        assert!(!resp.has_tool_errors());
        assert_eq!(resp.cost_usd, 0.0);
    }

    /// 测试用量记录
    #[test]
    fn test_usage_record_total() {
        let usage = UsageRecord {
            input_tokens: 100,
            output_tokens: 200,
        };
        assert_eq!(usage.total(), 300);
    }

    /// 测试工具错误检测
    #[test]
    fn test_has_tool_errors() {
        let resp = QueryResponse {
            text: "result".to_string(),
            tool_uses: vec![ToolUseRecord {
                name: "bash".to_string(),
                input: serde_json::json!({"command": "ls"}),
                output: "error".to_string(),
                is_error: true,
            }],
            usage: UsageRecord::default(),
            cost_usd: 0.01,
        };
        assert!(resp.has_tool_uses());
        assert!(resp.has_tool_errors());
    }

    /// 测试 ClientConfig 默认值
    #[test]
    fn test_client_config_default() {
        let config = ClientConfig::default();
        assert_eq!(config.model, "smartcode-sonnet-4-20250514");
        assert_eq!(config.provider, "anthropic");
        assert!(config.api_key.is_none());
        assert!(config.allowed_tools.is_empty());
        assert_eq!(config.timeout_secs, 300);
    }

    /// 测试 SmartCodeClient builder
    #[test]
    fn test_client_builder() {
        let client = SmartCodeClient::builder()
            .model("gpt-4o")
            .provider("openai")
            .api_key("sk-test")
            .max_tokens(2048)
            .max_budget_usd(10.0)
            .allowed_tools(vec!["bash".to_string(), "read".to_string()])
            .cwd("/projects/test")
            .system_prompt("You are helpful.")
            .timeout_secs(60)
            .build();

        assert_eq!(client.config().model, "gpt-4o");
        assert_eq!(client.config().provider, "openai");
        assert_eq!(client.config().api_key.as_deref(), Some("sk-test"));
        assert_eq!(client.config().max_tokens, Some(2048));
        assert_eq!(client.config().max_budget_usd, Some(10.0));
        assert_eq!(client.config().allowed_tools.len(), 2);
        assert_eq!(client.config().cwd.as_deref(), Some("/projects/test"));
        assert_eq!(
            client.config().system_prompt.as_deref(),
            Some("You are helpful.")
        );
        assert_eq!(client.config().timeout_secs, 60);
        assert!(!client.is_initialized());
    }

    /// 测试客户端初始化
    #[tokio::test]
    async fn test_client_initialize() {
        let mut client = SmartCodeClient::builder()
            .model("smartcode-3")
            .build();

        assert!(!client.is_initialized());
        client.initialize().await.unwrap();
        assert!(client.is_initialized());
    }

    /// 测试未初始化时查询失败
    #[tokio::test]
    async fn test_client_query_without_init() {
        let client = SmartCodeClient::builder().build();
        let req = QueryRequest::new("hello");
        let result = client.query(req).await;
        assert!(result.is_err());
    }

    /// 测试初始化后查询成功
    #[tokio::test]
    async fn test_client_query_after_init() {
        let mut client = SmartCodeClient::builder().build();
        client.initialize().await.unwrap();
        let req = QueryRequest::new("hello");
        let result = client.query(req).await;
        assert!(result.is_ok());
    }

    /// 测试流式查询
    #[tokio::test]
    async fn test_client_query_streaming() {
        let mut client = SmartCodeClient::builder().build();
        client.initialize().await.unwrap();

        let mut events = Vec::new();
        let req = QueryRequest::new("hello");
        let result = client
            .query_streaming(req, |event| {
                events.push(format!("{:?}", event));
            })
            .await;
        assert!(result.is_ok());
        assert!(events.len() >= 2); // Started + Done
    }

    /// 测试 ToolCallEvent 序列化
    #[test]
    fn test_tool_call_event_serde() {
        let event = ToolCallEvent {
            tool_name: "bash".to_string(),
            call_id: "tc-1".to_string(),
            phase: ToolCallPhase::Start,
            input: Some(serde_json::json!({"command": "ls"})),
            output: None,
            is_error: false,
        };

        let json = serde_json::to_string(&event).unwrap();
        assert!(json.contains("bash"));
        assert!(json.contains("start"));

        let parsed: ToolCallEvent = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.tool_name, "bash");
        assert_eq!(parsed.phase, ToolCallPhase::Start);
    }

    /// 测试 ToolCallPhase 枚举
    #[test]
    fn test_tool_call_phase() {
        let start_json = serde_json::to_string(&ToolCallPhase::Start).unwrap();
        assert_eq!(start_json, r#""start""#);

        let end_json = serde_json::to_string(&ToolCallPhase::End).unwrap();
        assert_eq!(end_json, r#""end""#);
    }

    /// 测试 StreamEvent 各变体
    #[test]
    fn test_stream_event_variants() {
        let started = StreamEvent::Started {
            model: "smartcode-3".to_string(),
        };
        assert!(matches!(started, StreamEvent::Started { .. }));

        let delta = StreamEvent::TextDelta {
            delta: "hello".to_string(),
        };
        assert!(matches!(delta, StreamEvent::TextDelta { .. }));

        let done = StreamEvent::Done {
            usage: UsageRecord::default(),
            cost_usd: 0.0,
        };
        assert!(matches!(done, StreamEvent::Done { .. }));

        let error = StreamEvent::Error {
            message: "oops".to_string(),
        };
        assert!(matches!(error, StreamEvent::Error { .. }));
    }
}
