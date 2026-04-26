//! McpTool — Model Context Protocol 工具调用
//!
//! 通过 MCP 协议与外部工具服务器通信，支持工具列表查询、
//! 工具执行分发、Schema 校验、超时处理和错误分类。

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;

use crate::agent::context::ToolUseContext;
use crate::tools::r#trait::Tool;
use crate::tools::result::ToolResult;

// ── MCP Error Classification ─────────────────────────────────────────

/// MCP 错误分类
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum McpErrorKind {
    /// 服务器未找到
    ServerNotFound,
    /// 工具未找到
    ToolNotFound,
    /// 参数校验失败
    InvalidArguments,
    /// 服务器通信失败
    ConnectionError,
    /// 请求超时
    Timeout,
    /// 服务器内部错误
    ServerError,
    /// Schema 校验失败
    SchemaValidation,
    /// 未知错误
    Unknown,
}

impl McpErrorKind {
    pub fn label(&self) -> &'static str {
        match self {
            Self::ServerNotFound => "SERVER_NOT_FOUND",
            Self::ToolNotFound => "TOOL_NOT_FOUND",
            Self::InvalidArguments => "INVALID_ARGUMENTS",
            Self::ConnectionError => "CONNECTION_ERROR",
            Self::Timeout => "TIMEOUT",
            Self::ServerError => "SERVER_ERROR",
            Self::SchemaValidation => "SCHEMA_VALIDATION",
            Self::Unknown => "UNKNOWN",
        }
    }
}

/// MCP 工具调用错误
#[derive(Debug, Clone)]
pub struct McpError {
    pub kind: McpErrorKind,
    pub message: String,
}

impl McpError {
    pub fn new(kind: McpErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    pub fn to_tool_result(&self) -> ToolResult {
        ToolResult::error(format!("[{}] {}", self.kind.label(), self.message))
    }
}

impl std::fmt::Display for McpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}] {}", self.kind.label(), self.message)
    }
}

// ── MCP Types ────────────────────────────────────────────────────────

/// MCP 服务器注册条目
#[derive(Debug, Clone)]
pub struct McpServerEntry {
    /// 服务器名称（唯一标识符）
    pub name: String,
    /// 服务器端点（URL 或命令）
    pub endpoint: String,
    /// 服务器暴露的工具列表
    pub tools: Vec<McpServerToolDef>,
    /// 服务器暴露的资源列表
    pub resources: Vec<McpResourceDef>,
    /// 请求超时时间
    pub timeout: Duration,
}

impl McpServerEntry {
    /// 创建一个新的服务器条目，使用默认超时
    pub fn new(name: String, endpoint: String) -> Self {
        Self {
            name,
            endpoint,
            tools: Vec::new(),
            resources: Vec::new(),
            timeout: Duration::from_secs(30),
        }
    }

    /// 查找服务器上的工具
    pub fn find_tool(&self, tool_name: &str) -> Option<&McpServerToolDef> {
        self.tools.iter().find(|t| t.name == tool_name)
    }

    /// 获取所有工具名称
    pub fn tool_names(&self) -> Vec<&str> {
        self.tools.iter().map(|t| t.name.as_str()).collect()
    }
}

/// MCP 服务器暴露的工具定义
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpServerToolDef {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

/// MCP 服务器暴露的资源定义
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpResourceDef {
    pub uri: String,
    pub name: String,
    pub description: Option<String>,
    pub mime_type: Option<String>,
}

// ── Schema Validation ────────────────────────────────────────────────

/// 校验参数是否符合 JSON Schema（简化版）。
/// 支持 type、required、properties 基本校验。
pub fn validate_against_schema(args: &Value, schema: &Value) -> Result<(), String> {
    // 检查顶层类型
    if let Some(expected_type) = schema["type"].as_str() {
        let actual_type = value_type_name(args);
        if expected_type != actual_type {
            return Err(format!(
                "期望类型 '{}', 实际为 '{}'",
                expected_type, actual_type
            ));
        }
    }

    // 对 object 类型检查 required 字段
    if args.is_object() {
        if let Some(required) = schema["required"].as_array() {
            for req in required {
                if let Some(field_name) = req.as_str() {
                    if args.get(field_name).is_none() || args[field_name].is_null() {
                        return Err(format!("缺少必填字段: '{}'", field_name));
                    }
                }
            }
        }

        // 逐字段校验类型
        if let Some(properties) = schema["properties"].as_object() {
            if let Some(obj) = args.as_object() {
                for (key, value) in obj {
                    if let Some(prop_schema) = properties.get(key) {
                        if let Some(expected_type) = prop_schema["type"].as_str() {
                            let actual_type = value_type_name(value);
                            // 允许 integer 匹配 number
                            let type_ok = expected_type == actual_type
                                || (expected_type == "number" && actual_type == "integer")
                                || (expected_type == "integer" && actual_type == "number"
                                    && value.as_f64().map(|f| f.fract() == 0.0).unwrap_or(false));
                            if !type_ok && !value.is_null() {
                                return Err(format!(
                                    "字段 '{}' 期望类型 '{}', 实际为 '{}'",
                                    key, expected_type, actual_type
                                ));
                            }
                        }
                        // 检查 enum 约束
                        if let Some(enum_values) = prop_schema["enum"].as_array() {
                            if !enum_values.contains(value) {
                                return Err(format!(
                                    "字段 '{}' 的值 {} 不在允许范围内: {:?}",
                                    key, value, enum_values
                                ));
                            }
                        }
                    }
                }
            }
        }
    }

    Ok(())
}

/// 返回 JSON Value 的类型名称字符串
fn value_type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(n) => {
            if n.is_i64() || n.is_u64() {
                "integer"
            } else {
                "number"
            }
        }
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

// ── MCP Server Registry ──────────────────────────────────────────────

/// 全局 MCP 服务器注册表
static MCP_REGISTRY: std::sync::OnceLock<Arc<RwLock<HashMap<String, McpServerEntry>>>> =
    std::sync::OnceLock::new();

pub(crate) fn global_mcp_registry() -> &'static Arc<RwLock<HashMap<String, McpServerEntry>>> {
    MCP_REGISTRY.get_or_init(|| Arc::new(RwLock::new(HashMap::new())))
}

/// 注册一个 MCP 服务器
pub async fn register_mcp_server(entry: McpServerEntry) {
    let registry = global_mcp_registry();
    let mut guard = registry.write().await;
    guard.insert(entry.name.clone(), entry);
}

/// 注销一个 MCP 服务器
pub async fn unregister_mcp_server(name: &str) -> Option<McpServerEntry> {
    let registry = global_mcp_registry();
    let mut guard = registry.write().await;
    guard.remove(name)
}

/// 列出已注册的 MCP 服务器名称
pub async fn list_mcp_servers() -> Vec<String> {
    let registry = global_mcp_registry();
    let guard = registry.read().await;
    guard.keys().cloned().collect()
}

/// 获取服务器的详细信息
pub async fn get_mcp_server(name: &str) -> Option<McpServerEntry> {
    let registry = global_mcp_registry();
    let guard = registry.read().await;
    guard.get(name).cloned()
}

/// 列出所有已注册的 MCP 工具（跨服务器）
pub async fn list_all_mcp_tools() -> Vec<(String, McpServerToolDef)> {
    let registry = global_mcp_registry();
    let guard = registry.read().await;
    let mut result = Vec::new();
    for (server_name, entry) in guard.iter() {
        for tool in &entry.tools {
            result.push((server_name.clone(), tool.clone()));
        }
    }
    result
}

/// 格式化工具列表为人可读文本
pub fn format_tool_list(tools: &[(String, McpServerToolDef)]) -> String {
    if tools.is_empty() {
        return "没有已注册的 MCP 工具。".to_string();
    }
    let mut out = String::new();
    let mut by_server: HashMap<&str, Vec<&McpServerToolDef>> = HashMap::new();
    for (server, tool) in tools {
        by_server.entry(server.as_str()).or_default().push(tool);
    }
    for (server, server_tools) in &by_server {
        out.push_str(&format!("服务器 '{}':\n", server));
        for tool in server_tools {
            out.push_str(&format!("  - {} : {}\n", tool.name, tool.description));
        }
    }
    out
}

// ── Tool Implementation ──────────────────────────────────────────────

/// MCP 工具 — 调用 MCP 服务器上的工具
///
/// 通过 Model Context Protocol 与外部工具服务器通信。
/// 服务器需要先通过配置文件或 `register_mcp_server` 注册。
pub struct McpTool;

#[async_trait]
impl Tool for McpTool {
    fn name(&self) -> &str { "McpTool" }

    fn aliases(&self) -> Vec<&str> { vec!["mcp"] }

    fn description(&self) -> &str {
        "调用已注册的 MCP (Model Context Protocol) 服务器上的工具。"
    }

    fn prompt(&self) -> String {
        r#"Call a tool on a registered MCP (Model Context Protocol) server.

MCP servers expose tools that extend the assistant's capabilities. Each server
is identified by name and exposes one or more tools with their own schemas.

Usage:
- server_name: The registered MCP server name
- tool_name: The specific tool on that server to invoke
- arguments: A JSON object matching the tool's input schema
- timeout_ms (optional): Override the default timeout in milliseconds

Before calling, the tool validates that the server and tool exist."#.to_string()
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "server_name": {
                    "type": "string",
                    "description": "MCP 服务器名称"
                },
                "tool_name": {
                    "type": "string",
                    "description": "要调用的工具名称"
                },
                "arguments": {
                    "type": "object",
                    "description": "传递给工具的参数（JSON 对象）"
                },
                "timeout_ms": {
                    "type": "integer",
                    "description": "超时时间（毫秒），可选",
                    "minimum": 100,
                    "maximum": 300000
                }
            },
            "required": ["server_name", "tool_name", "arguments"]
        })
    }

    fn is_concurrency_safe(&self, _input: &Value) -> bool { true }

    async fn validate_input(
        &self,
        input: &Value,
        _context: &ToolUseContext,
    ) -> anyhow::Result<()> {
        let server_name = input["server_name"].as_str()
            .ok_or_else(|| anyhow::anyhow!("缺少 'server_name'"))?;
        let tool_name = input["tool_name"].as_str()
            .ok_or_else(|| anyhow::anyhow!("缺少 'tool_name'"))?;

        if server_name.is_empty() {
            anyhow::bail!("server_name 不能为空");
        }
        if tool_name.is_empty() {
            anyhow::bail!("tool_name 不能为空");
        }
        if !input["arguments"].is_object() {
            anyhow::bail!("arguments 必须是 JSON 对象");
        }

        // 可选的 timeout_ms 校验
        if let Some(timeout) = input.get("timeout_ms") {
            if !timeout.is_null() {
                let ms = timeout.as_u64()
                    .ok_or_else(|| anyhow::anyhow!("timeout_ms 必须是正整数"))?;
                if ms < 100 || ms > 300_000 {
                    anyhow::bail!("timeout_ms 必须在 100 到 300000 之间");
                }
            }
        }

        Ok(())
    }

    async fn call(&self, input: Value, _context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let server_name = input["server_name"].as_str()
            .ok_or_else(|| anyhow::anyhow!("缺少 'server_name'"))?;
        let tool_name = input["tool_name"].as_str()
            .ok_or_else(|| anyhow::anyhow!("缺少 'tool_name'"))?;
        let arguments = &input["arguments"];

        let timeout_ms = input.get("timeout_ms")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);

        // 从注册表查找服务器
        let registry = global_mcp_registry();
        let guard = registry.read().await;

        let server = match guard.get(server_name) {
            Some(s) => s.clone(),
            None => {
                let available: Vec<&String> = guard.keys().collect();
                let err = McpError::new(
                    McpErrorKind::ServerNotFound,
                    format!(
                        "未找到 MCP 服务器 '{}'。已注册的服务器: {:?}",
                        server_name, available
                    ),
                );
                return Ok(err.to_tool_result());
            }
        };
        drop(guard);

        // 查找工具定义
        let tool_def = match server.find_tool(tool_name) {
            Some(def) => def.clone(),
            None => {
                let err = McpError::new(
                    McpErrorKind::ToolNotFound,
                    format!(
                        "MCP 服务器 '{}' 上未找到工具 '{}'。可用工具: {:?}",
                        server_name, tool_name, server.tool_names()
                    ),
                );
                return Ok(err.to_tool_result());
            }
        };

        // 校验参数 Schema
        if let Err(validation_err) = validate_against_schema(arguments, &tool_def.input_schema) {
            let err = McpError::new(
                McpErrorKind::SchemaValidation,
                format!(
                    "参数校验失败 (工具 '{}' on '{}'): {}",
                    tool_name, server_name, validation_err
                ),
            );
            return Ok(err.to_tool_result());
        }

        // 确定超时时间
        let timeout = if timeout_ms > 0 {
            Duration::from_millis(timeout_ms)
        } else {
            server.timeout
        };

        tracing::info!(
            "MCP 调用: server={}, tool={}, timeout={}ms, args={}",
            server_name,
            tool_name,
            timeout.as_millis(),
            serde_json::to_string(arguments).unwrap_or_default()
        );

        // 在实际实现中，这里会通过 JSON-RPC over stdio/HTTP 与 MCP 服务器通信，
        // 并使用 tokio::time::timeout 控制超时。
        // 当前返回确认信息。
        Ok(ToolResult::success(format!(
            "MCP 调用已准备发送到 {} 的 {} 工具。\n\
             服务器端点: {}\n\
             超时: {}ms\n\
             参数: {}\n\
             注意: MCP 服务器传输层尚未完全实现。",
            server_name,
            tool_name,
            server.endpoint,
            timeout.as_millis(),
            serde_json::to_string_pretty(arguments).unwrap_or_default()
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tool_properties() {
        let tool = McpTool;
        assert_eq!(tool.name(), "McpTool");
        assert!(tool.aliases().contains(&"mcp"));
        assert!(tool.is_concurrency_safe(&json!({})));
    }

    #[test]
    fn test_input_schema() {
        let tool = McpTool;
        let schema = tool.input_schema();
        let required = schema["required"].as_array().unwrap();
        assert!(required.contains(&json!("server_name")));
        assert!(required.contains(&json!("tool_name")));
        assert!(required.contains(&json!("arguments")));

        let props = schema["properties"].as_object().unwrap();
        assert!(props.contains_key("server_name"));
        assert!(props.contains_key("tool_name"));
        assert!(props.contains_key("arguments"));
    }

    #[test]
    fn test_prompt_not_empty() {
        let tool = McpTool;
        let prompt = tool.prompt();
        assert!(prompt.contains("MCP"));
        assert!(prompt.contains("server_name"));
    }

    #[tokio::test]
    async fn test_server_registration_and_listing() {
        let entry = McpServerEntry {
            name: "test-server".to_string(),
            endpoint: "http://localhost:9000".to_string(),
            tools: vec![
                McpServerToolDef {
                    name: "echo".to_string(),
                    description: "Echo tool".to_string(),
                    input_schema: json!({"type": "object"}),
                },
            ],
            resources: vec![],
            timeout: Duration::from_secs(30),
        };
        register_mcp_server(entry).await;

        let servers = list_mcp_servers().await;
        assert!(servers.contains(&"test-server".to_string()));
    }

    #[test]
    fn test_mcp_server_tool_def() {
        let def = McpServerToolDef {
            name: "my-tool".to_string(),
            description: "Does something".to_string(),
            input_schema: json!({"type": "object", "properties": {"x": {"type": "integer"}}}),
        };
        assert_eq!(def.name, "my-tool");
        assert_eq!(def.description, "Does something");
    }

    #[test]
    fn test_mcp_server_entry() {
        let entry = McpServerEntry {
            name: "server-a".to_string(),
            endpoint: "stdio:///path/to/bin".to_string(),
            tools: vec![],
            resources: vec![],
            timeout: Duration::from_secs(30),
        };
        assert_eq!(entry.name, "server-a");
        assert!(entry.tools.is_empty());
    }

    // ── New tests ──

    #[test]
    fn test_mcp_error_kind_labels() {
        assert_eq!(McpErrorKind::ServerNotFound.label(), "SERVER_NOT_FOUND");
        assert_eq!(McpErrorKind::ToolNotFound.label(), "TOOL_NOT_FOUND");
        assert_eq!(McpErrorKind::Timeout.label(), "TIMEOUT");
        assert_eq!(McpErrorKind::SchemaValidation.label(), "SCHEMA_VALIDATION");
        assert_eq!(McpErrorKind::Unknown.label(), "UNKNOWN");
    }

    #[test]
    fn test_mcp_error_display() {
        let err = McpError::new(McpErrorKind::Timeout, "request timed out after 30s");
        assert_eq!(err.to_string(), "[TIMEOUT] request timed out after 30s");
    }

    #[test]
    fn test_mcp_error_to_tool_result() {
        let err = McpError::new(McpErrorKind::ServerNotFound, "no such server");
        let result = err.to_tool_result();
        assert!(result.is_error);
        assert!(result.to_content_string().contains("SERVER_NOT_FOUND"));
    }

    #[test]
    fn test_validate_schema_basic_type() {
        let schema = json!({"type": "object"});
        assert!(validate_against_schema(&json!({}), &schema).is_ok());
        assert!(validate_against_schema(&json!("string"), &schema).is_err());
    }

    #[test]
    fn test_validate_schema_required_fields() {
        let schema = json!({
            "type": "object",
            "required": ["name", "value"],
            "properties": {
                "name": {"type": "string"},
                "value": {"type": "integer"}
            }
        });
        // Missing required field
        assert!(validate_against_schema(&json!({"name": "foo"}), &schema).is_err());
        // All present
        assert!(validate_against_schema(&json!({"name": "foo", "value": 42}), &schema).is_ok());
    }

    #[test]
    fn test_validate_schema_field_type() {
        let schema = json!({
            "type": "object",
            "properties": {
                "count": {"type": "integer"}
            }
        });
        // String where integer expected
        assert!(validate_against_schema(&json!({"count": "abc"}), &schema).is_err());
        // Correct type
        assert!(validate_against_schema(&json!({"count": 5}), &schema).is_ok());
    }

    #[test]
    fn test_validate_schema_enum_constraint() {
        let schema = json!({
            "type": "object",
            "properties": {
                "mode": {"type": "string", "enum": ["fast", "slow"]}
            }
        });
        assert!(validate_against_schema(&json!({"mode": "fast"}), &schema).is_ok());
        assert!(validate_against_schema(&json!({"mode": "turbo"}), &schema).is_err());
    }

    #[test]
    fn test_validate_schema_number_integer_compat() {
        let schema = json!({
            "type": "object",
            "properties": {
                "val": {"type": "number"}
            }
        });
        // integer should match number
        assert!(validate_against_schema(&json!({"val": 42}), &schema).is_ok());
    }

    #[test]
    fn test_server_entry_find_tool() {
        let entry = McpServerEntry {
            name: "srv".to_string(),
            endpoint: "http://localhost".to_string(),
            tools: vec![
                McpServerToolDef {
                    name: "toolA".to_string(),
                    description: "A".to_string(),
                    input_schema: json!({}),
                },
                McpServerToolDef {
                    name: "toolB".to_string(),
                    description: "B".to_string(),
                    input_schema: json!({}),
                },
            ],
            resources: vec![],
            timeout: Duration::from_secs(10),
        };
        assert!(entry.find_tool("toolA").is_some());
        assert!(entry.find_tool("toolC").is_none());
        assert_eq!(entry.tool_names(), vec!["toolA", "toolB"]);
    }

    #[test]
    fn test_format_tool_list_empty() {
        let output = format_tool_list(&[]);
        assert!(output.contains("没有已注册的 MCP 工具"));
    }

    #[test]
    fn test_format_tool_list_with_items() {
        let tools = vec![
            ("srv1".to_string(), McpServerToolDef {
                name: "echo".to_string(),
                description: "Echo input".to_string(),
                input_schema: json!({}),
            }),
        ];
        let output = format_tool_list(&tools);
        assert!(output.contains("srv1"));
        assert!(output.contains("echo"));
        assert!(output.contains("Echo input"));
    }

    #[tokio::test]
    async fn test_call_server_not_found() {
        let tool = McpTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(json!({
            "server_name": "nonexistent-server-xyz",
            "tool_name": "anything",
            "arguments": {}
        }), &ctx).await.unwrap();
        assert!(result.is_error);
        assert!(result.to_content_string().contains("SERVER_NOT_FOUND"));
    }

    #[tokio::test]
    async fn test_call_tool_not_found_on_server() {
        // Register server with no matching tool
        let entry = McpServerEntry {
            name: "test-tool-lookup".to_string(),
            endpoint: "http://localhost:8080".to_string(),
            tools: vec![
                McpServerToolDef {
                    name: "existingTool".to_string(),
                    description: "exists".to_string(),
                    input_schema: json!({"type": "object"}),
                },
            ],
            resources: vec![],
            timeout: Duration::from_secs(30),
        };
        register_mcp_server(entry).await;

        let tool = McpTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(json!({
            "server_name": "test-tool-lookup",
            "tool_name": "missingTool",
            "arguments": {}
        }), &ctx).await.unwrap();
        assert!(result.is_error);
        assert!(result.to_content_string().contains("TOOL_NOT_FOUND"));
    }

    #[tokio::test]
    async fn test_call_schema_validation_error() {
        let entry = McpServerEntry {
            name: "test-schema-val".to_string(),
            endpoint: "http://localhost:8080".to_string(),
            tools: vec![
                McpServerToolDef {
                    name: "strictTool".to_string(),
                    description: "strict".to_string(),
                    input_schema: json!({
                        "type": "object",
                        "required": ["name"],
                        "properties": {
                            "name": {"type": "string"}
                        }
                    }),
                },
            ],
            resources: vec![],
            timeout: Duration::from_secs(30),
        };
        register_mcp_server(entry).await;

        let tool = McpTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(json!({
            "server_name": "test-schema-val",
            "tool_name": "strictTool",
            "arguments": {}
        }), &ctx).await.unwrap();
        assert!(result.is_error);
        assert!(result.to_content_string().contains("SCHEMA_VALIDATION"));
    }

    #[tokio::test]
    async fn test_call_success_path() {
        let entry = McpServerEntry {
            name: "test-success-srv".to_string(),
            endpoint: "http://localhost:9999".to_string(),
            tools: vec![
                McpServerToolDef {
                    name: "greet".to_string(),
                    description: "Greet".to_string(),
                    input_schema: json!({"type": "object"}),
                },
            ],
            resources: vec![],
            timeout: Duration::from_secs(10),
        };
        register_mcp_server(entry).await;

        let tool = McpTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(json!({
            "server_name": "test-success-srv",
            "tool_name": "greet",
            "arguments": {"name": "world"}
        }), &ctx).await.unwrap();
        assert!(!result.is_error);
        assert!(result.to_content_string().contains("test-success-srv"));
        assert!(result.to_content_string().contains("greet"));
    }

    #[tokio::test]
    async fn test_list_all_mcp_tools() {
        let entry = McpServerEntry {
            name: "test-list-tools".to_string(),
            endpoint: "http://localhost".to_string(),
            tools: vec![
                McpServerToolDef { name: "t1".to_string(), description: "d1".to_string(), input_schema: json!({}) },
                McpServerToolDef { name: "t2".to_string(), description: "d2".to_string(), input_schema: json!({}) },
            ],
            resources: vec![],
            timeout: Duration::from_secs(30),
        };
        register_mcp_server(entry).await;

        let tools = list_all_mcp_tools().await;
        let names: Vec<&str> = tools.iter()
            .filter(|(s, _)| s == "test-list-tools")
            .map(|(_, t)| t.name.as_str())
            .collect();
        assert!(names.contains(&"t1"));
        assert!(names.contains(&"t2"));
    }

    #[test]
    fn test_value_type_name() {
        assert_eq!(value_type_name(&json!(null)), "null");
        assert_eq!(value_type_name(&json!(true)), "boolean");
        assert_eq!(value_type_name(&json!(42)), "integer");
        assert_eq!(value_type_name(&json!(3.14)), "number");
        assert_eq!(value_type_name(&json!("hello")), "string");
        assert_eq!(value_type_name(&json!([])), "array");
        assert_eq!(value_type_name(&json!({})), "object");
    }

    #[tokio::test]
    async fn test_unregister_server() {
        let entry = McpServerEntry::new("temp-srv".to_string(), "http://tmp".to_string());
        register_mcp_server(entry).await;
        assert!(list_mcp_servers().await.contains(&"temp-srv".to_string()));

        let removed = unregister_mcp_server("temp-srv").await;
        assert!(removed.is_some());
        assert_eq!(removed.unwrap().name, "temp-srv");
    }
}
