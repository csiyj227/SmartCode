//! MCP OAuth authentication tool
//!
//! Handles MCP server OAuth authentication flows including login,
//! logout, and status checking for configured MCP servers.

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::agent::context::ToolUseContext;
use crate::tools::r#trait::Tool;
use crate::tools::result::ToolResult;

/// MCP OAuth authentication tool.
///
/// Manages authentication state for MCP servers, supporting login,
/// logout, and status queries via OAuth flows.
pub struct McpAuthTool;

#[async_trait]
impl Tool for McpAuthTool {
    fn name(&self) -> &str { "McpAuth" }

    fn aliases(&self) -> Vec<&str> { vec!["McpAuthTool"] }

    fn description(&self) -> &str {
        "Manage MCP server OAuth authentication: login, logout, and check status."
    }

    fn prompt(&self) -> String {
        r#"Manage MCP server OAuth authentication.

Actions:
- "login": Initiate OAuth login flow for an MCP server. Requires: server_name.
- "logout": Revoke OAuth tokens for an MCP server. Requires: server_name.
- "status": Check the current authentication status. Requires: server_name.

The tool will return the current auth state after the operation."#.to_string()
    }

    fn search_hint(&self) -> Option<&str> {
        Some("mcp auth oauth login logout token authentication")
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "server_name": {
                    "type": "string",
                    "description": "Name of the MCP server to authenticate with"
                },
                "action": {
                    "type": "string",
                    "enum": ["login", "logout", "status"],
                    "description": "Authentication action to perform"
                }
            },
            "required": ["server_name", "action"]
        })
    }

    fn is_read_only(&self, input: &Value) -> bool {
        matches!(input["action"].as_str(), Some("status"))
    }

    fn is_concurrency_safe(&self, input: &Value) -> bool {
        self.is_read_only(input)
    }

    async fn validate_input(
        &self,
        input: &Value,
        _context: &ToolUseContext,
    ) -> anyhow::Result<()> {
        let server_name = input["server_name"].as_str()
            .ok_or_else(|| anyhow::anyhow!("Missing 'server_name'"))?;

        if server_name.is_empty() {
            anyhow::bail!("'server_name' must not be empty");
        }

        let action = input["action"].as_str()
            .ok_or_else(|| anyhow::anyhow!("Missing 'action'"))?;

        if !matches!(action, "login" | "logout" | "status") {
            anyhow::bail!(
                "Invalid action '{}'. Expected: login, logout, status",
                action
            );
        }

        Ok(())
    }

    async fn call(&self, input: Value, _context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let server_name = input["server_name"].as_str()
            .ok_or_else(|| anyhow::anyhow!("Missing 'server_name'"))?;
        let action = input["action"].as_str()
            .ok_or_else(|| anyhow::anyhow!("Missing 'action'"))?;

        match action {
            "login" => {
                // Stub: OAuth flow not yet integrated
                Ok(ToolResult::success(format!(
                    "OAuth login initiated for MCP server '{}'. \
                     (OAuth flow not yet connected — would open browser for authorization.)",
                    server_name
                )))
            }
            "logout" => {
                // Stub: token revocation not yet integrated
                Ok(ToolResult::success(format!(
                    "OAuth tokens revoked for MCP server '{}'. \
                     (Token storage not yet connected.)",
                    server_name
                )))
            }
            "status" => {
                // Stub: token store not yet integrated
                Ok(ToolResult::success(format!(
                    "MCP server '{}': not authenticated. \
                     (Token storage not yet connected.)",
                    server_name
                )))
            }
            _ => Ok(ToolResult::error(format!("Invalid action: {}", action))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tool_properties() {
        let tool = McpAuthTool;
        assert_eq!(tool.name(), "McpAuth");
        assert!(tool.aliases().contains(&"McpAuthTool"));
        assert!(!tool.description().is_empty());
    }

    #[test]
    fn test_input_schema() {
        let tool = McpAuthTool;
        let schema = tool.input_schema();
        let required = schema["required"].as_array().unwrap();
        assert!(required.contains(&json!("server_name")));
        assert!(required.contains(&json!("action")));

        let action_enum = schema["properties"]["action"]["enum"].as_array().unwrap();
        assert!(action_enum.contains(&json!("login")));
        assert!(action_enum.contains(&json!("logout")));
        assert!(action_enum.contains(&json!("status")));
    }

    #[test]
    fn test_is_read_only() {
        let tool = McpAuthTool;
        assert!(tool.is_read_only(&json!({"action": "status"})));
        assert!(!tool.is_read_only(&json!({"action": "login"})));
        assert!(!tool.is_read_only(&json!({"action": "logout"})));
    }

    #[test]
    fn test_is_concurrency_safe() {
        let tool = McpAuthTool;
        assert!(tool.is_concurrency_safe(&json!({"action": "status"})));
        assert!(!tool.is_concurrency_safe(&json!({"action": "login"})));
    }

    #[tokio::test]
    async fn test_login_action() {
        let tool = McpAuthTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(json!({
            "server_name": "github",
            "action": "login"
        }), &ctx).await.unwrap();
        assert!(!result.is_error);
        assert!(result.to_content_string().contains("github"));
        assert!(result.to_content_string().contains("login"));
    }

    #[tokio::test]
    async fn test_logout_action() {
        let tool = McpAuthTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(json!({
            "server_name": "github",
            "action": "logout"
        }), &ctx).await.unwrap();
        assert!(!result.is_error);
        assert!(result.to_content_string().contains("revoked"));
    }

    #[tokio::test]
    async fn test_status_action() {
        let tool = McpAuthTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(json!({
            "server_name": "github",
            "action": "status"
        }), &ctx).await.unwrap();
        assert!(!result.is_error);
        assert!(result.to_content_string().contains("github"));
        assert!(result.to_content_string().contains("not authenticated"));
    }

    #[tokio::test]
    async fn test_missing_server_name() {
        let tool = McpAuthTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(json!({
            "action": "status"
        }), &ctx).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_missing_action() {
        let tool = McpAuthTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(json!({
            "server_name": "github"
        }), &ctx).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_validate_empty_server_name() {
        let tool = McpAuthTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.validate_input(&json!({
            "server_name": "",
            "action": "status"
        }), &ctx).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_validate_invalid_action() {
        let tool = McpAuthTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.validate_input(&json!({
            "server_name": "github",
            "action": "refresh"
        }), &ctx).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_validate_valid_input() {
        let tool = McpAuthTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.validate_input(&json!({
            "server_name": "github",
            "action": "login"
        }), &ctx).await;
        assert!(result.is_ok());
    }
}
