use super::transport::{McpConnection, McpTransportConfig};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// MCP 服务器上发现的工具描述
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpToolInfo {
    /// 工具名称
    pub name: String,
    /// 工具描述
    pub description: String,
    /// 输入参数的 JSON Schema
    pub input_schema: Value,
}

/// MCP 服务器能力信息
#[derive(Debug, Clone, Default)]
pub struct ServerCapabilities {
    /// 是否支持工具
    pub tools: bool,
    /// 是否支持资源
    pub resources: bool,
    /// 是否支持提示模板
    pub prompts: bool,
    /// 服务器名称
    pub server_name: String,
    /// 服务器版本
    pub server_version: String,
}

/// MCP (Model Context Protocol) 客户端
///
/// 管理与单个 MCP 服务器的连接生命周期：
/// 1. 建立传输连接
/// 2. 发送 initialize 请求，获取服务器能力
/// 3. 发现可用工具
/// 4. 代理工具调用请求
pub struct McpClient {
    /// 服务器标识名称
    pub server_name: String,
    /// 传输配置
    config: McpTransportConfig,
    /// 活跃连接
    connection: Option<McpConnection>,
    /// 服务器能力
    capabilities: ServerCapabilities,
    /// 已发现的工具列表
    tools: Vec<McpToolInfo>,
    /// 是否已初始化
    initialized: bool,
}

impl McpClient {
    pub fn new(server_name: impl Into<String>, config: McpTransportConfig) -> Self {
        Self {
            server_name: server_name.into(),
            config,
            connection: None,
            capabilities: ServerCapabilities::default(),
            tools: Vec::new(),
            initialized: false,
        }
    }

    /// 建立连接并完成 MCP 初始化握手
    ///
    /// 执行 JSON-RPC `initialize` 请求，交换客户端/服务器能力，
    /// 然后发送 `initialized` 通知确认。
    pub async fn initialize(&mut self) -> anyhow::Result<()> {
        if self.initialized {
            return Ok(());
        }

        // 建立传输连接
        let mut conn = McpConnection::connect(&self.config).await?;

        // 发送 initialize 请求
        let init_params = json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {
                "roots": { "listChanged": true }
            },
            "clientInfo": {
                "name": "SmartCode",
                "version": env!("CARGO_PKG_VERSION")
            }
        });

        let result = conn.send_request("initialize", init_params).await?;

        // 解析服务器能力
        self.capabilities = ServerCapabilities {
            tools: result.get("capabilities")
                .and_then(|c| c.get("tools"))
                .is_some(),
            resources: result.get("capabilities")
                .and_then(|c| c.get("resources"))
                .is_some(),
            prompts: result.get("capabilities")
                .and_then(|c| c.get("prompts"))
                .is_some(),
            server_name: result.get("serverInfo")
                .and_then(|s| s.get("name"))
                .and_then(|n| n.as_str())
                .unwrap_or("unknown")
                .to_string(),
            server_version: result.get("serverInfo")
                .and_then(|s| s.get("version"))
                .and_then(|v| v.as_str())
                .unwrap_or("0.0.0")
                .to_string(),
        };

        // 发送 initialized 通知
        conn.send_notification("notifications/initialized", json!({})).await?;

        tracing::info!(
            "MCP 服务器 '{}' 已连接: {} v{} (tools={}, resources={}, prompts={})",
            self.server_name,
            self.capabilities.server_name,
            self.capabilities.server_version,
            self.capabilities.tools,
            self.capabilities.resources,
            self.capabilities.prompts,
        );

        self.connection = Some(conn);
        self.initialized = true;
        Ok(())
    }

    /// 发现服务器上的可用工具
    ///
    /// 调用 `tools/list` 方法获取工具列表及其 JSON Schema。
    pub async fn discover_tools(&mut self) -> anyhow::Result<&[McpToolInfo]> {
        if !self.initialized {
            self.initialize().await?;
        }

        if !self.capabilities.tools {
            tracing::debug!("MCP 服务器 '{}' 不支持工具", self.server_name);
            return Ok(&self.tools);
        }

        let conn = self.connection.as_mut()
            .ok_or_else(|| anyhow::anyhow!("MCP 未连接"))?;

        let result = conn.send_request("tools/list", json!({})).await?;

        // 解析工具列表
        let tools_array = result.get("tools")
            .and_then(|t| t.as_array())
            .cloned()
            .unwrap_or_default();

        self.tools.clear();
        for tool_val in tools_array {
            let name = tool_val.get("name")
                .and_then(|n| n.as_str())
                .unwrap_or("unknown")
                .to_string();
            let description = tool_val.get("description")
                .and_then(|d| d.as_str())
                .unwrap_or("")
                .to_string();
            let input_schema = tool_val.get("inputSchema")
                .cloned()
                .unwrap_or(json!({"type": "object"}));

            self.tools.push(McpToolInfo {
                name,
                description,
                input_schema,
            });
        }

        tracing::info!(
            "MCP '{}' 发现 {} 个工具: {:?}",
            self.server_name,
            self.tools.len(),
            self.tools.iter().map(|t| &t.name).collect::<Vec<_>>()
        );

        Ok(&self.tools)
    }

    /// 调用 MCP 服务器上的工具
    ///
    /// 发送 `tools/call` 请求，返回工具执行结果。
    pub async fn call_tool(
        &mut self,
        tool_name: &str,
        input: &Value,
    ) -> anyhow::Result<McpToolResult> {
        let conn = self.connection.as_mut()
            .ok_or_else(|| anyhow::anyhow!("MCP 未连接"))?;

        let params = json!({
            "name": tool_name,
            "arguments": input,
        });

        let result = conn.send_request("tools/call", params).await?;

        // 解析结果内容
        let content = result.get("content")
            .and_then(|c| c.as_array())
            .cloned()
            .unwrap_or_default();

        let is_error = result.get("isError")
            .and_then(|e| e.as_bool())
            .unwrap_or(false);

        // 拼接所有文本内容
        let text = content.iter()
            .filter_map(|block| {
                if block.get("type").and_then(|t| t.as_str()) == Some("text") {
                    block.get("text").and_then(|t| t.as_str()).map(String::from)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join("\n");

        Ok(McpToolResult {
            content: text,
            is_error,
            raw: result,
        })
    }

    /// 获取已发现的工具列表
    pub fn tools(&self) -> &[McpToolInfo] {
        &self.tools
    }

    /// 检查是否已连接
    pub fn is_connected(&self) -> bool {
        self.connection.as_ref().map_or(false, |c| c.is_connected())
    }

    /// 关闭连接
    pub async fn close(&mut self) {
        if let Some(ref mut conn) = self.connection {
            conn.close().await;
        }
        self.connection = None;
        self.initialized = false;
    }
}

/// MCP 工具调用结果
#[derive(Debug, Clone)]
pub struct McpToolResult {
    /// 文本内容
    pub content: String,
    /// 是否为错误
    pub is_error: bool,
    /// 原始 JSON 响应
    pub raw: Value,
}

/// MCP 资源描述
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpResourceInfo {
    /// 资源 URI
    pub uri: String,
    /// 资源名称
    pub name: String,
    /// 资源描述
    #[serde(default)]
    pub description: String,
    /// MIME 类型
    #[serde(rename = "mimeType", default)]
    pub mime_type: String,
}

/// MCP 资源内容
#[derive(Debug, Clone)]
pub struct McpResourceContent {
    /// 资源 URI
    pub uri: String,
    /// MIME 类型
    pub mime_type: String,
    /// 文本内容
    pub text: Option<String>,
    /// 二进制内容（base64）
    pub blob: Option<String>,
}

/// MCP 提示模板描述
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpPromptInfo {
    /// 提示名称
    pub name: String,
    /// 提示描述
    #[serde(default)]
    pub description: String,
    /// 参数列表
    #[serde(default)]
    pub arguments: Vec<McpPromptArgument>,
}

/// MCP 提示参数
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpPromptArgument {
    /// 参数名
    pub name: String,
    /// 参数描述
    #[serde(default)]
    pub description: String,
    /// 是否必需
    #[serde(default)]
    pub required: bool,
}

/// MCP 提示消息
#[derive(Debug, Clone)]
pub struct McpPromptMessage {
    pub role: String,
    pub content: String,
}

impl McpClient {
    // ── 资源操作 ──

    /// 列出服务器上的资源
    pub async fn list_resources(&mut self) -> anyhow::Result<Vec<McpResourceInfo>> {
        if !self.capabilities.resources {
            return Ok(Vec::new());
        }

        let conn = self.connection.as_mut()
            .ok_or_else(|| anyhow::anyhow!("MCP 未连接"))?;

        let result = conn.send_request("resources/list", json!({})).await?;

        let resources_arr = result.get("resources")
            .and_then(|r| r.as_array())
            .cloned()
            .unwrap_or_default();

        let resources: Vec<McpResourceInfo> = resources_arr
            .into_iter()
            .filter_map(|v| serde_json::from_value(v).ok())
            .collect();

        tracing::info!("MCP '{}' 发现 {} 个资源", self.server_name, resources.len());
        Ok(resources)
    }

    /// 读取资源内容
    pub async fn read_resource(&mut self, uri: &str) -> anyhow::Result<McpResourceContent> {
        let conn = self.connection.as_mut()
            .ok_or_else(|| anyhow::anyhow!("MCP 未连接"))?;

        let result = conn.send_request("resources/read", json!({ "uri": uri })).await?;

        let contents = result.get("contents")
            .and_then(|c| c.as_array())
            .and_then(|arr| arr.first())
            .ok_or_else(|| anyhow::anyhow!("资源无内容"))?;

        Ok(McpResourceContent {
            uri: contents.get("uri").and_then(|u| u.as_str()).unwrap_or(uri).to_string(),
            mime_type: contents.get("mimeType").and_then(|m| m.as_str()).unwrap_or("").to_string(),
            text: contents.get("text").and_then(|t| t.as_str()).map(String::from),
            blob: contents.get("blob").and_then(|b| b.as_str()).map(String::from),
        })
    }

    // ── 提示操作 ──

    /// 列出服务器上的提示模板
    pub async fn list_prompts(&mut self) -> anyhow::Result<Vec<McpPromptInfo>> {
        if !self.capabilities.prompts {
            return Ok(Vec::new());
        }

        let conn = self.connection.as_mut()
            .ok_or_else(|| anyhow::anyhow!("MCP 未连接"))?;

        let result = conn.send_request("prompts/list", json!({})).await?;

        let prompts_arr = result.get("prompts")
            .and_then(|p| p.as_array())
            .cloned()
            .unwrap_or_default();

        let prompts: Vec<McpPromptInfo> = prompts_arr
            .into_iter()
            .filter_map(|v| serde_json::from_value(v).ok())
            .collect();

        tracing::info!("MCP '{}' 发现 {} 个提示模板", self.server_name, prompts.len());
        Ok(prompts)
    }

    /// 获取提示模板的具体内容
    pub async fn get_prompt(
        &mut self,
        name: &str,
        arguments: &Value,
    ) -> anyhow::Result<Vec<McpPromptMessage>> {
        let conn = self.connection.as_mut()
            .ok_or_else(|| anyhow::anyhow!("MCP 未连接"))?;

        let result = conn.send_request("prompts/get", json!({
            "name": name,
            "arguments": arguments,
        })).await?;

        let messages = result.get("messages")
            .and_then(|m| m.as_array())
            .cloned()
            .unwrap_or_default();

        let mut result_msgs = Vec::new();
        for msg in messages {
            let role = msg.get("role").and_then(|r| r.as_str()).unwrap_or("user").to_string();
            let content = msg.get("content")
                .and_then(|c| c.get("text"))
                .and_then(|t| t.as_str())
                .unwrap_or("")
                .to_string();
            result_msgs.push(McpPromptMessage { role, content });
        }

        Ok(result_msgs)
    }

    /// 获取服务器能力信息
    pub fn capabilities(&self) -> &ServerCapabilities {
        &self.capabilities
    }
}

// ── Connection lifecycle ──

/// Connection lifecycle phase for the MCP client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionPhase {
    /// Not connected to any server.
    Disconnected,
    /// Transport connection established but initialize not yet sent.
    Connected,
    /// Initialize request sent, awaiting server response.
    Initializing,
    /// Server responded to initialize, initialized notification sent.
    Ready,
    /// Connection is shutting down.
    ShuttingDown,
}

/// Tracks the full lifecycle state of an MCP client connection.
#[derive(Debug)]
pub struct ConnectionLifecycle {
    phase: ConnectionPhase,
    connect_time: Option<std::time::Instant>,
    ready_time: Option<std::time::Instant>,
    request_count: u64,
    error_count: u64,
    last_error: Option<String>,
}

impl ConnectionLifecycle {
    pub fn new() -> Self {
        Self {
            phase: ConnectionPhase::Disconnected,
            connect_time: None,
            ready_time: None,
            request_count: 0,
            error_count: 0,
            last_error: None,
        }
    }

    pub fn phase(&self) -> ConnectionPhase {
        self.phase
    }

    pub fn transition_to(&mut self, phase: ConnectionPhase) {
        match phase {
            ConnectionPhase::Connected => {
                self.connect_time = Some(std::time::Instant::now());
            }
            ConnectionPhase::Ready => {
                self.ready_time = Some(std::time::Instant::now());
            }
            ConnectionPhase::Disconnected => {
                self.connect_time = None;
                self.ready_time = None;
            }
            _ => {}
        }
        self.phase = phase;
    }

    pub fn record_request(&mut self) {
        self.request_count += 1;
    }

    pub fn record_error(&mut self, err: &str) {
        self.error_count += 1;
        self.last_error = Some(err.to_string());
    }

    pub fn uptime(&self) -> Option<std::time::Duration> {
        self.connect_time.map(|t| t.elapsed())
    }

    pub fn time_since_ready(&self) -> Option<std::time::Duration> {
        self.ready_time.map(|t| t.elapsed())
    }

    pub fn request_count(&self) -> u64 {
        self.request_count
    }

    pub fn error_count(&self) -> u64 {
        self.error_count
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }
}

// ── JSON-RPC request/response helpers ──

/// Structured JSON-RPC request for type-safe construction.
#[derive(Debug, Clone, Serialize)]
pub struct JsonRpcRequest {
    pub jsonrpc: String,
    pub id: u64,
    pub method: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

impl JsonRpcRequest {
    pub fn new(id: u64, method: impl Into<String>, params: Option<Value>) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            method: method.into(),
            params,
        }
    }
}

/// Structured JSON-RPC response for type-safe parsing.
#[derive(Debug, Clone, Deserialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: String,
    pub id: Option<u64>,
    pub result: Option<Value>,
    pub error: Option<JsonRpcError>,
}

/// JSON-RPC error object.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct JsonRpcError {
    pub code: i32,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl JsonRpcResponse {
    /// Returns the result if success, or an error description.
    pub fn into_result(self) -> anyhow::Result<Value> {
        if let Some(err) = self.error {
            anyhow::bail!("JSON-RPC error [{}]: {}", err.code, err.message);
        }
        Ok(self.result.unwrap_or(Value::Null))
    }

    pub fn is_error(&self) -> bool {
        self.error.is_some()
    }
}

// ── Tool dispatch ──

/// Outcome of dispatching a tool call, including timing info.
#[derive(Debug, Clone)]
pub struct ToolCallOutcome {
    pub tool_name: String,
    pub server_name: String,
    pub result: McpToolResult,
    pub duration_ms: u64,
}

/// Pending request tracker for correlating requests with responses.
#[derive(Debug)]
pub struct PendingRequest {
    pub id: u64,
    pub method: String,
    pub sent_at: std::time::Instant,
}

impl PendingRequest {
    pub fn new(id: u64, method: impl Into<String>) -> Self {
        Self {
            id,
            method: method.into(),
            sent_at: std::time::Instant::now(),
        }
    }

    pub fn elapsed_ms(&self) -> u64 {
        self.sent_at.elapsed().as_millis() as u64
    }
}

// ── Resource subscription ──

/// Tracks a subscription to an MCP resource URI.
#[derive(Debug, Clone)]
pub struct ResourceSubscription {
    pub uri: String,
    pub server_name: String,
    pub subscribed_at: u64,
    pub last_updated: Option<u64>,
    pub update_count: u32,
}

impl ResourceSubscription {
    pub fn new(uri: impl Into<String>, server_name: impl Into<String>, now: u64) -> Self {
        Self {
            uri: uri.into(),
            server_name: server_name.into(),
            subscribed_at: now,
            last_updated: None,
            update_count: 0,
        }
    }

    pub fn record_update(&mut self, timestamp: u64) {
        self.last_updated = Some(timestamp);
        self.update_count += 1;
    }
}

/// Manages resource subscriptions for an MCP client.
#[derive(Debug)]
pub struct SubscriptionManager {
    subscriptions: Vec<ResourceSubscription>,
}

impl SubscriptionManager {
    pub fn new() -> Self {
        Self {
            subscriptions: Vec::new(),
        }
    }

    pub fn subscribe(&mut self, uri: impl Into<String>, server: impl Into<String>, now: u64) {
        let uri = uri.into();
        if !self.is_subscribed(&uri) {
            self.subscriptions.push(ResourceSubscription::new(uri, server, now));
        }
    }

    pub fn unsubscribe(&mut self, uri: &str) -> bool {
        let before = self.subscriptions.len();
        self.subscriptions.retain(|s| s.uri != uri);
        self.subscriptions.len() < before
    }

    pub fn is_subscribed(&self, uri: &str) -> bool {
        self.subscriptions.iter().any(|s| s.uri == uri)
    }

    pub fn on_resource_updated(&mut self, uri: &str, timestamp: u64) {
        for sub in &mut self.subscriptions {
            if sub.uri == uri {
                sub.record_update(timestamp);
            }
        }
    }

    pub fn subscriptions(&self) -> &[ResourceSubscription] {
        &self.subscriptions
    }

    pub fn subscription_count(&self) -> usize {
        self.subscriptions.len()
    }

    pub fn clear(&mut self) {
        self.subscriptions.clear();
    }
}

// ── Sampling support stubs ──

/// Stub for handling incoming sampling/createMessage requests from the server.
#[derive(Debug)]
pub struct SamplingHandler {
    enabled: bool,
    request_log: Vec<SamplingRequestRecord>,
    max_log_size: usize,
}

/// Record of a sampling request received from a server.
#[derive(Debug, Clone)]
pub struct SamplingRequestRecord {
    pub server_name: String,
    pub message_count: usize,
    pub max_tokens: u32,
    pub received_at: u64,
    pub approved: bool,
}

impl SamplingHandler {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            request_log: Vec::new(),
            max_log_size: 100,
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Check whether a sampling request should be allowed.
    /// Returns false if sampling is disabled or exceeds limits.
    pub fn should_allow(&self, max_tokens: u32, token_limit: u32) -> bool {
        if !self.enabled {
            return false;
        }
        max_tokens <= token_limit
    }

    /// Record that a sampling request was received and processed.
    pub fn record_request(
        &mut self,
        server_name: impl Into<String>,
        message_count: usize,
        max_tokens: u32,
        timestamp: u64,
        approved: bool,
    ) {
        if self.request_log.len() >= self.max_log_size {
            self.request_log.remove(0);
        }
        self.request_log.push(SamplingRequestRecord {
            server_name: server_name.into(),
            message_count,
            max_tokens,
            received_at: timestamp,
            approved,
        });
    }

    pub fn request_log(&self) -> &[SamplingRequestRecord] {
        &self.request_log
    }

    pub fn approved_count(&self) -> usize {
        self.request_log.iter().filter(|r| r.approved).count()
    }

    pub fn denied_count(&self) -> usize {
        self.request_log.iter().filter(|r| !r.approved).count()
    }
}

// ── Auto-reconnect with exponential backoff ──

/// Configuration and state for auto-reconnect within McpClient.
#[derive(Debug, Clone)]
pub struct AutoReconnectConfig {
    pub enabled: bool,
    pub max_attempts: u32,
    pub base_delay_ms: u64,
    pub max_delay_ms: u64,
    pub backoff_factor: f64,
}

impl Default for AutoReconnectConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_attempts: 5,
            base_delay_ms: 500,
            max_delay_ms: 30_000,
            backoff_factor: 2.0,
        }
    }
}

impl AutoReconnectConfig {
    /// Calculate delay for a given attempt number (0-based).
    pub fn delay_for_attempt(&self, attempt: u32) -> std::time::Duration {
        let base = self.base_delay_ms as f64;
        let delay_ms = base * self.backoff_factor.powi(attempt as i32);
        let capped = delay_ms.min(self.max_delay_ms as f64) as u64;
        // Add 10% jitter
        let jitter = capped / 10;
        std::time::Duration::from_millis(capped + jitter)
    }

    /// Whether another attempt should be made for the given attempt number.
    pub fn should_retry(&self, attempt: u32) -> bool {
        self.enabled && attempt < self.max_attempts
    }
}

/// Extended McpClient methods for lifecycle, subscriptions, sampling, reconnect.
impl McpClient {
    /// Execute a tool call with timing and lifecycle tracking.
    pub async fn call_tool_tracked(
        &mut self,
        tool_name: &str,
        input: &Value,
    ) -> anyhow::Result<ToolCallOutcome> {
        let start = std::time::Instant::now();
        let result = self.call_tool(tool_name, input).await?;
        let duration_ms = start.elapsed().as_millis() as u64;

        Ok(ToolCallOutcome {
            tool_name: tool_name.to_string(),
            server_name: self.server_name.clone(),
            result,
            duration_ms,
        })
    }

    /// Subscribe to resource changes on this server.
    pub async fn subscribe_resource(&mut self, uri: &str) -> anyhow::Result<()> {
        let conn = self.connection.as_mut()
            .ok_or_else(|| anyhow::anyhow!("MCP not connected"))?;

        conn.send_request("resources/subscribe", json!({ "uri": uri })).await?;
        tracing::info!("Subscribed to resource '{}' on '{}'", uri, self.server_name);
        Ok(())
    }

    /// Unsubscribe from resource changes on this server.
    pub async fn unsubscribe_resource(&mut self, uri: &str) -> anyhow::Result<()> {
        let conn = self.connection.as_mut()
            .ok_or_else(|| anyhow::anyhow!("MCP not connected"))?;

        conn.send_request("resources/unsubscribe", json!({ "uri": uri })).await?;
        tracing::info!("Unsubscribed from resource '{}' on '{}'", uri, self.server_name);
        Ok(())
    }

    /// Set the server's log level.
    pub async fn set_log_level(&mut self, level: &str) -> anyhow::Result<()> {
        let conn = self.connection.as_mut()
            .ok_or_else(|| anyhow::anyhow!("MCP not connected"))?;

        conn.send_request("logging/setLevel", json!({ "level": level })).await?;
        Ok(())
    }

    /// Attempt reconnection with exponential backoff.
    pub async fn reconnect_with_backoff(
        &mut self,
        reconnect_config: &AutoReconnectConfig,
    ) -> anyhow::Result<()> {
        for attempt in 0..reconnect_config.max_attempts {
            if !reconnect_config.should_retry(attempt) {
                break;
            }

            let delay = reconnect_config.delay_for_attempt(attempt);
            tracing::info!(
                "MCP '{}' reconnect attempt {}/{} after {:?}",
                self.server_name,
                attempt + 1,
                reconnect_config.max_attempts,
                delay,
            );
            tokio::time::sleep(delay).await;

            // Close existing connection, then re-initialize
            self.close().await;
            match self.initialize().await {
                Ok(()) => {
                    tracing::info!("MCP '{}' reconnected successfully", self.server_name);
                    // Re-discover tools after reconnection
                    let _ = self.discover_tools().await;
                    return Ok(());
                }
                Err(e) => {
                    tracing::warn!(
                        "MCP '{}' reconnect attempt {} failed: {}",
                        self.server_name, attempt + 1, e,
                    );
                }
            }
        }

        anyhow::bail!(
            "MCP '{}' failed to reconnect after {} attempts",
            self.server_name,
            reconnect_config.max_attempts,
        )
    }

    /// Execute a tool call with auto-reconnect on connection errors.
    pub async fn call_tool_with_reconnect(
        &mut self,
        tool_name: &str,
        input: &Value,
        reconnect_config: &AutoReconnectConfig,
    ) -> anyhow::Result<McpToolResult> {
        match self.call_tool(tool_name, input).await {
            Ok(result) => Ok(result),
            Err(e) => {
                tracing::warn!(
                    "MCP '{}' tool call '{}' failed: {}, attempting reconnect",
                    self.server_name, tool_name, e,
                );
                self.reconnect_with_backoff(reconnect_config).await?;
                // Retry the call once after reconnection
                self.call_tool(tool_name, input).await
            }
        }
    }

    /// Get a diagnostic summary of this client's state.
    pub fn diagnostic_summary(&self) -> Value {
        json!({
            "server_name": self.server_name,
            "initialized": self.initialized,
            "connected": self.is_connected(),
            "tool_count": self.tools.len(),
            "capabilities": {
                "tools": self.capabilities.tools,
                "resources": self.capabilities.resources,
                "prompts": self.capabilities.prompts,
                "server_name": self.capabilities.server_name,
                "server_version": self.capabilities.server_version,
            },
            "tools": self.tools.iter().map(|t| &t.name).collect::<Vec<_>>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_server_capabilities_default() {
        let caps = ServerCapabilities::default();
        assert!(!caps.tools);
        assert!(!caps.resources);
        assert!(!caps.prompts);
        assert!(caps.server_name.is_empty());
        assert!(caps.server_version.is_empty());
    }

    #[test]
    fn test_mcp_tool_info_serialization() {
        let tool = McpToolInfo {
            name: "read_file".into(),
            description: "Reads a file".into(),
            input_schema: json!({"type": "object", "properties": {"path": {"type": "string"}}}),
        };
        let json = serde_json::to_value(&tool).unwrap();
        assert_eq!(json["name"], "read_file");
        assert_eq!(json["description"], "Reads a file");
    }

    #[test]
    fn test_mcp_tool_info_deserialization() {
        let json = json!({
            "name": "search",
            "description": "Search files",
            "input_schema": {"type": "object"}
        });
        let tool: McpToolInfo = serde_json::from_value(json).unwrap();
        assert_eq!(tool.name, "search");
    }

    #[test]
    fn test_mcp_resource_info_deserialization() {
        let json = json!({
            "uri": "file:///tmp/data.txt",
            "name": "data.txt",
            "description": "Some data",
            "mimeType": "text/plain"
        });
        let resource: McpResourceInfo = serde_json::from_value(json).unwrap();
        assert_eq!(resource.uri, "file:///tmp/data.txt");
        assert_eq!(resource.mime_type, "text/plain");
    }

    #[test]
    fn test_mcp_prompt_info_deserialization() {
        let json = json!({
            "name": "code_review",
            "description": "Review code changes",
            "arguments": [
                {"name": "diff", "description": "The diff to review", "required": true},
                {"name": "language", "description": "Programming language"}
            ]
        });
        let prompt: McpPromptInfo = serde_json::from_value(json).unwrap();
        assert_eq!(prompt.name, "code_review");
        assert_eq!(prompt.arguments.len(), 2);
        assert!(prompt.arguments[0].required);
        assert!(!prompt.arguments[1].required);
    }

    #[test]
    fn test_mcp_client_initial_state() {
        let client = McpClient::new("test-server", McpTransportConfig::Stdio {
            command: "echo".into(),
            args: vec![],
            env: vec![],
        });
        assert_eq!(client.server_name, "test-server");
        assert!(!client.is_connected());
        assert!(!client.initialized);
        assert!(client.tools().is_empty());
        assert!(!client.capabilities().tools);
    }

    #[test]
    fn test_mcp_tool_result() {
        let result = McpToolResult {
            content: "file contents here".into(),
            is_error: false,
            raw: json!({"content": [{"type": "text", "text": "file contents here"}]}),
        };
        assert!(!result.is_error);
        assert!(result.content.contains("file contents"));
    }

    // ── New tests for expanded functionality ──

    #[test]
    fn test_connection_lifecycle_phases() {
        let mut lc = ConnectionLifecycle::new();
        assert_eq!(lc.phase(), ConnectionPhase::Disconnected);
        assert_eq!(lc.request_count(), 0);
        assert_eq!(lc.error_count(), 0);
        assert!(lc.uptime().is_none());

        lc.transition_to(ConnectionPhase::Connected);
        assert_eq!(lc.phase(), ConnectionPhase::Connected);
        assert!(lc.uptime().is_some());
        assert!(lc.time_since_ready().is_none());

        lc.transition_to(ConnectionPhase::Initializing);
        assert_eq!(lc.phase(), ConnectionPhase::Initializing);

        lc.transition_to(ConnectionPhase::Ready);
        assert_eq!(lc.phase(), ConnectionPhase::Ready);
        assert!(lc.time_since_ready().is_some());

        lc.record_request();
        lc.record_request();
        assert_eq!(lc.request_count(), 2);

        lc.record_error("timeout");
        assert_eq!(lc.error_count(), 1);
        assert_eq!(lc.last_error(), Some("timeout"));

        lc.transition_to(ConnectionPhase::Disconnected);
        assert!(lc.uptime().is_none());
    }

    #[test]
    fn test_json_rpc_request_construction() {
        let req = JsonRpcRequest::new(42, "tools/list", Some(json!({})));
        assert_eq!(req.jsonrpc, "2.0");
        assert_eq!(req.id, 42);
        assert_eq!(req.method, "tools/list");
        assert!(req.params.is_some());

        let serialized = serde_json::to_value(&req).unwrap();
        assert_eq!(serialized["id"], 42);
        assert_eq!(serialized["method"], "tools/list");
    }

    #[test]
    fn test_json_rpc_response_success() {
        let json_val = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": {"tools": []}
        });
        let resp: JsonRpcResponse = serde_json::from_value(json_val).unwrap();
        assert!(!resp.is_error());
        let result = resp.into_result().unwrap();
        assert!(result.get("tools").is_some());
    }

    #[test]
    fn test_json_rpc_response_error() {
        let json_val = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "error": {"code": -32601, "message": "Method not found"}
        });
        let resp: JsonRpcResponse = serde_json::from_value(json_val).unwrap();
        assert!(resp.is_error());
        let err = resp.into_result();
        assert!(err.is_err());
        assert!(err.unwrap_err().to_string().contains("-32601"));
    }

    #[test]
    fn test_pending_request_tracking() {
        let pending = PendingRequest::new(7, "tools/call");
        assert_eq!(pending.id, 7);
        assert_eq!(pending.method, "tools/call");
        // elapsed_ms should be very small right after creation
        assert!(pending.elapsed_ms() < 1000);
    }

    #[test]
    fn test_subscription_manager() {
        let mut mgr = SubscriptionManager::new();
        assert_eq!(mgr.subscription_count(), 0);
        assert!(!mgr.is_subscribed("file:///tmp/a.txt"));

        mgr.subscribe("file:///tmp/a.txt", "server1", 1000);
        assert_eq!(mgr.subscription_count(), 1);
        assert!(mgr.is_subscribed("file:///tmp/a.txt"));

        // Duplicate subscribe is a no-op
        mgr.subscribe("file:///tmp/a.txt", "server1", 2000);
        assert_eq!(mgr.subscription_count(), 1);

        mgr.subscribe("file:///tmp/b.txt", "server1", 2000);
        assert_eq!(mgr.subscription_count(), 2);

        mgr.on_resource_updated("file:///tmp/a.txt", 3000);
        let sub = &mgr.subscriptions()[0];
        assert_eq!(sub.update_count, 1);
        assert_eq!(sub.last_updated, Some(3000));

        assert!(mgr.unsubscribe("file:///tmp/a.txt"));
        assert_eq!(mgr.subscription_count(), 1);
        assert!(!mgr.is_subscribed("file:///tmp/a.txt"));

        mgr.clear();
        assert_eq!(mgr.subscription_count(), 0);
    }

    #[test]
    fn test_sampling_handler() {
        let mut handler = SamplingHandler::new(true);
        assert!(handler.is_enabled());
        assert!(handler.should_allow(100, 500));
        assert!(!handler.should_allow(600, 500));

        handler.record_request("server1", 3, 100, 1000, true);
        handler.record_request("server1", 2, 200, 2000, false);
        assert_eq!(handler.request_log().len(), 2);
        assert_eq!(handler.approved_count(), 1);
        assert_eq!(handler.denied_count(), 1);

        handler.set_enabled(false);
        assert!(!handler.is_enabled());
        assert!(!handler.should_allow(10, 500));
    }

    #[test]
    fn test_auto_reconnect_config() {
        let config = AutoReconnectConfig::default();
        assert!(config.enabled);
        assert_eq!(config.max_attempts, 5);

        // Delay increases with each attempt
        let d0 = config.delay_for_attempt(0);
        let d1 = config.delay_for_attempt(1);
        let d2 = config.delay_for_attempt(2);
        assert!(d1 > d0);
        assert!(d2 > d1);

        // Capped at max
        let d_large = config.delay_for_attempt(20);
        assert!(d_large.as_millis() <= (config.max_delay_ms as u128 * 11 / 10 + 1));

        assert!(config.should_retry(0));
        assert!(config.should_retry(4));
        assert!(!config.should_retry(5));
    }

    #[test]
    fn test_tool_call_outcome_structure() {
        let outcome = ToolCallOutcome {
            tool_name: "read_file".to_string(),
            server_name: "test-server".to_string(),
            result: McpToolResult {
                content: "hello".to_string(),
                is_error: false,
                raw: json!({}),
            },
            duration_ms: 42,
        };
        assert_eq!(outcome.tool_name, "read_file");
        assert_eq!(outcome.duration_ms, 42);
        assert!(!outcome.result.is_error);
    }

    #[test]
    fn test_diagnostic_summary() {
        let client = McpClient::new("diag-server", McpTransportConfig::Stdio {
            command: "echo".into(),
            args: vec![],
            env: vec![],
        });
        let summary = client.diagnostic_summary();
        assert_eq!(summary["server_name"], "diag-server");
        assert_eq!(summary["initialized"], false);
        assert_eq!(summary["connected"], false);
        assert_eq!(summary["tool_count"], 0);
    }

    #[test]
    fn test_resource_subscription_record_update() {
        let mut sub = ResourceSubscription::new("file:///x", "srv", 100);
        assert_eq!(sub.update_count, 0);
        assert!(sub.last_updated.is_none());

        sub.record_update(200);
        assert_eq!(sub.update_count, 1);
        assert_eq!(sub.last_updated, Some(200));

        sub.record_update(300);
        assert_eq!(sub.update_count, 2);
        assert_eq!(sub.last_updated, Some(300));
    }
}
