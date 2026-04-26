use std::sync::Arc;
use async_trait::async_trait;
use serde_json::Value;
use tokio::sync::Mutex;

use super::client::McpClient;
use crate::tools::r#trait::{Tool, InterruptBehavior};
use crate::tools::result::ToolResult;
use crate::agent::context::ToolUseContext;
use crate::permissions::PermissionDecision;
use crate::llm::types::ToolDefinition;

/// MCP 工具适配器
///
/// 将 MCP 服务器上发现的远程工具适配为本地 Tool trait，
/// 使其能像内置工具一样被 Agent 使用。
pub struct McpToolAdapter {
    /// 工具名称（带 MCP 前缀，如 `mcp__server__toolname`）
    tool_name: String,
    /// 原始工具名称（MCP 服务器上的名称）
    remote_name: String,
    /// 工具描述
    tool_description: String,
    /// 输入参数 JSON Schema
    schema: Value,
    /// MCP 客户端（共享，因为多个工具可能来自同一服务器）
    client: Arc<Mutex<McpClient>>,
    /// 服务器名称
    server_name: String,
}

impl McpToolAdapter {
    /// 从 MCP 客户端发现的工具创建适配器列表
    pub fn from_client(
        client: Arc<Mutex<McpClient>>,
        server_name: &str,
    ) -> Vec<Self> {
        let client_guard = client.try_lock();
        let tools = match client_guard {
            Ok(c) => c.tools().to_vec(),
            Err(_) => return Vec::new(),
        };

        tools.into_iter().map(|tool_info| {
            // 使用 mcp__<server>__<tool> 格式避免命名冲突
            let prefixed_name = format!("mcp__{}__{}",
                sanitize_name(server_name),
                sanitize_name(&tool_info.name)
            );

            McpToolAdapter {
                tool_name: prefixed_name,
                remote_name: tool_info.name,
                tool_description: tool_info.description,
                schema: tool_info.input_schema,
                client: client.clone(),
                server_name: server_name.to_string(),
            }
        }).collect()
    }

    /// 将 MCP 工具转换为 ToolDefinition（用于 LLM API）
    pub fn to_tool_definitions(adapters: &[Self]) -> Vec<ToolDefinition> {
        adapters.iter().map(|a| ToolDefinition {
            name: a.tool_name.clone(),
            description: a.tool_description.clone(),
            input_schema: a.schema.clone(),
        }).collect()
    }
}

#[async_trait]
impl Tool for McpToolAdapter {
    fn name(&self) -> &str {
        &self.tool_name
    }

    fn description(&self) -> &str {
        &self.tool_description
    }

    fn prompt(&self) -> String {
        format!(
            "[MCP: {}] {}",
            self.server_name,
            self.tool_description
        )
    }

    fn input_schema(&self) -> Value {
        self.schema.clone()
    }

    async fn call(
        &self,
        input: Value,
        _context: &ToolUseContext,
    ) -> anyhow::Result<ToolResult> {
        tracing::info!(
            "调用 MCP 工具: {} (服务器: {}, 远程名: {})",
            self.tool_name, self.server_name, self.remote_name
        );

        let mut client = self.client.lock().await;
        match client.call_tool(&self.remote_name, &input).await {
            Ok(result) => {
                if result.is_error {
                    Ok(ToolResult::error(result.content))
                } else {
                    Ok(ToolResult::success(result.content))
                }
            }
            Err(e) => {
                Ok(ToolResult::error(format!(
                    "MCP 工具调用失败 ({}): {}",
                    self.remote_name, e
                )))
            }
        }
    }

    async fn check_permissions(
        &self,
        _input: &Value,
        _context: &ToolUseContext,
    ) -> PermissionDecision {
        // MCP 工具默认需要确认（外部服务，非只读）
        PermissionDecision::Ask {
            reason: format!("MCP 工具 '{}' 来自外部服务器 '{}'", self.remote_name, self.server_name),
        }
    }

    fn is_read_only(&self, _input: &Value) -> bool {
        // MCP 工具默认视为非只读（保守策略）
        false
    }

    fn is_concurrency_safe(&self, _input: &Value) -> bool {
        true // MCP 调用是独立的网络请求
    }

    fn interrupt_behavior(&self) -> InterruptBehavior {
        InterruptBehavior::Cancel
    }
}

/// 清理名称，只保留字母数字和下划线
fn sanitize_name(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_alphanumeric() || c == '_' { c } else { '_' })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sanitize_name_passthrough() {
        assert_eq!(sanitize_name("hello_world"), "hello_world");
        assert_eq!(sanitize_name("Tool123"), "Tool123");
    }

    #[test]
    fn test_sanitize_name_special_chars() {
        assert_eq!(sanitize_name("my-tool"), "my_tool");
        assert_eq!(sanitize_name("server.local"), "server_local");
        assert_eq!(sanitize_name("ns/tool"), "ns_tool");
    }

    #[test]
    fn test_sanitize_name_empty() {
        assert_eq!(sanitize_name(""), "");
    }

    #[test]
    fn test_mcp_tool_adapter_prompt_format() {
        // Test the prompt method format through a manually constructed adapter
        let adapter = McpToolAdapter {
            tool_name: "mcp__server__read_file".into(),
            remote_name: "read_file".into(),
            tool_description: "Read a file".into(),
            schema: serde_json::json!({"type": "object"}),
            client: Arc::new(Mutex::new(McpClient::new(
                "test",
                crate::mcp::transport::McpTransportConfig::Stdio {
                    command: "echo".into(),
                    args: vec![],
                    env: vec![],
                },
            ))),
            server_name: "my-server".into(),
        };
        assert_eq!(adapter.name(), "mcp__server__read_file");
        assert_eq!(adapter.description(), "Read a file");
        assert!(adapter.prompt().contains("[MCP: my-server]"));
        assert!(!adapter.is_read_only(&serde_json::json!({})));
        assert!(adapter.is_concurrency_safe(&serde_json::json!({})));
    }

    #[test]
    fn test_to_tool_definitions_empty() {
        let defs = McpToolAdapter::to_tool_definitions(&[]);
        assert!(defs.is_empty());
    }
}
