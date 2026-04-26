//! ConfigTool — read/write configuration values
//!
//! Provides get, set, list, and reset operations on configuration
//! at global, project, or session scope.

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::agent::context::ToolUseContext;
use crate::tools::r#trait::Tool;
use crate::tools::result::ToolResult;

/// Configuration management tool.
///
/// Delegates to the configuration system to read and write settings
/// at different scopes (global, project, session).
pub struct ConfigTool;

#[async_trait]
impl Tool for ConfigTool {
    fn name(&self) -> &str { "Config" }

    fn aliases(&self) -> Vec<&str> { vec!["ConfigTool"] }

    fn description(&self) -> &str {
        "Read and write configuration values at global, project, or session scope."
    }

    fn prompt(&self) -> String {
        r#"Read and write configuration settings.

Actions:
- "get": Read a configuration value. Requires: key.
- "set": Write a configuration value. Requires: key, value.
- "list": List all configuration keys and values.
- "reset": Reset a key to its default value. Requires: key.

Optional: scope ("global", "project", or "session"). Defaults to "session".
- global: Applies to all projects (~/.smartcode/config)
- project: Applies to the current project (.smartcode/config)
- session: In-memory for the current session only"#.to_string()
    }

    fn search_hint(&self) -> Option<&str> {
        Some("config configuration settings preferences options")
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "enum": ["get", "set", "list", "reset"],
                    "description": "Configuration action to perform"
                },
                "key": {
                    "type": "string",
                    "description": "Configuration key (required for get/set/reset)"
                },
                "value": {
                    "type": "string",
                    "description": "Value to set (required for set)"
                },
                "scope": {
                    "type": "string",
                    "enum": ["global", "project", "session"],
                    "description": "Configuration scope (default: session)"
                }
            },
            "required": ["action"]
        })
    }

    fn is_read_only(&self, input: &Value) -> bool {
        matches!(input["action"].as_str(), Some("get") | Some("list"))
    }

    fn is_concurrency_safe(&self, input: &Value) -> bool {
        self.is_read_only(input)
    }

    async fn validate_input(
        &self,
        input: &Value,
        _context: &ToolUseContext,
    ) -> anyhow::Result<()> {
        let action = input["action"].as_str()
            .ok_or_else(|| anyhow::anyhow!("Missing 'action'"))?;

        match action {
            "get" | "reset" => {
                if input["key"].as_str().unwrap_or("").is_empty() {
                    anyhow::bail!("'{}' action requires 'key'", action);
                }
            }
            "set" => {
                if input["key"].as_str().unwrap_or("").is_empty() {
                    anyhow::bail!("'set' action requires 'key'");
                }
                if input["value"].as_str().is_none() {
                    anyhow::bail!("'set' action requires 'value'");
                }
            }
            "list" => {}
            _ => {
                anyhow::bail!("Invalid action '{}'. Expected: get, set, list, reset", action);
            }
        }

        if let Some(scope) = input["scope"].as_str() {
            if !matches!(scope, "global" | "project" | "session") {
                anyhow::bail!("Invalid scope '{}'. Expected: global, project, session", scope);
            }
        }

        Ok(())
    }

    async fn call(&self, input: Value, _context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let action = input["action"].as_str()
            .ok_or_else(|| anyhow::anyhow!("Missing 'action'"))?;
        let scope = input["scope"].as_str().unwrap_or("session");

        match action {
            "get" => {
                let key = input["key"].as_str().unwrap();
                // Stub: config system not yet integrated
                Ok(ToolResult::success(format!(
                    "Config key '{}' not found in {} scope. (Config system not yet connected.)",
                    key, scope
                )))
            }
            "set" => {
                let key = input["key"].as_str().unwrap();
                let value = input["value"].as_str().unwrap();
                // Stub: config system not yet integrated
                Ok(ToolResult::success(format!(
                    "Would set config '{}'='{}' in {} scope. (Config system not yet connected.)",
                    key, value, scope
                )))
            }
            "list" => {
                // Stub: config system not yet integrated
                Ok(ToolResult::success(format!(
                    "No configuration entries in {} scope. (Config system not yet connected.)",
                    scope
                )))
            }
            "reset" => {
                let key = input["key"].as_str().unwrap();
                // Stub: config system not yet integrated
                Ok(ToolResult::success(format!(
                    "Would reset config '{}' to default in {} scope. (Config system not yet connected.)",
                    key, scope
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
        let tool = ConfigTool;
        assert_eq!(tool.name(), "Config");
        assert!(tool.aliases().contains(&"ConfigTool"));
    }

    #[test]
    fn test_input_schema() {
        let tool = ConfigTool;
        let schema = tool.input_schema();
        let required = schema["required"].as_array().unwrap();
        assert!(required.contains(&json!("action")));

        let action_enum = schema["properties"]["action"]["enum"].as_array().unwrap();
        assert!(action_enum.contains(&json!("get")));
        assert!(action_enum.contains(&json!("set")));
        assert!(action_enum.contains(&json!("list")));
        assert!(action_enum.contains(&json!("reset")));
    }

    #[test]
    fn test_is_read_only() {
        let tool = ConfigTool;
        assert!(tool.is_read_only(&json!({"action": "get"})));
        assert!(tool.is_read_only(&json!({"action": "list"})));
        assert!(!tool.is_read_only(&json!({"action": "set"})));
        assert!(!tool.is_read_only(&json!({"action": "reset"})));
    }

    #[tokio::test]
    async fn test_get_action() {
        let tool = ConfigTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(json!({
            "action": "get",
            "key": "theme"
        }), &ctx).await.unwrap();
        assert!(!result.is_error);
        assert!(result.to_content_string().contains("theme"));
    }

    #[tokio::test]
    async fn test_set_action() {
        let tool = ConfigTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(json!({
            "action": "set",
            "key": "theme",
            "value": "dark"
        }), &ctx).await.unwrap();
        assert!(!result.is_error);
        assert!(result.to_content_string().contains("theme"));
        assert!(result.to_content_string().contains("dark"));
    }

    #[tokio::test]
    async fn test_list_action() {
        let tool = ConfigTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(json!({
            "action": "list",
            "scope": "global"
        }), &ctx).await.unwrap();
        assert!(!result.is_error);
        assert!(result.to_content_string().contains("global"));
    }

    #[tokio::test]
    async fn test_reset_action() {
        let tool = ConfigTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(json!({
            "action": "reset",
            "key": "theme"
        }), &ctx).await.unwrap();
        assert!(!result.is_error);
        assert!(result.to_content_string().contains("reset"));
    }

    #[tokio::test]
    async fn test_missing_action() {
        let tool = ConfigTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(json!({}), &ctx).await;
        assert!(result.is_err());
    }
}
