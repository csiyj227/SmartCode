//! SyntheticOutputTool — inject synthetic tool output for testing/debugging
//!
//! Returns user-specified content as if it were the output of a named tool.
//! Useful for testing pipelines, debugging, and mocking tool responses.

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::agent::context::ToolUseContext;
use crate::tools::r#trait::Tool;
use crate::tools::result::ToolResult;

/// Inject synthetic tool output for testing and debugging.
///
/// Returns the provided content as tool output, optionally tagged
/// with a tool name for identification.
pub struct SyntheticOutputTool;

#[async_trait]
impl Tool for SyntheticOutputTool {
    fn name(&self) -> &str { "SyntheticOutput" }

    fn aliases(&self) -> Vec<&str> { vec!["SyntheticOutputTool", "MockOutput"] }

    fn description(&self) -> &str {
        "Inject synthetic tool output for testing and debugging purposes."
    }

    fn prompt(&self) -> String {
        r#"Inject synthetic tool output for testing and debugging.

Parameters:
- content (required): The content to return as tool output
- tool_name (required): The name of the tool being simulated

Returns the content as if it were output from the specified tool."#.to_string()
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "content": {
                    "type": "string",
                    "description": "The content to return as tool output"
                },
                "tool_name": {
                    "type": "string",
                    "description": "Name of the tool being simulated"
                }
            },
            "required": ["content", "tool_name"]
        })
    }

    fn is_read_only(&self, _input: &Value) -> bool { true }
    fn is_concurrency_safe(&self, _input: &Value) -> bool { true }

    async fn call(&self, input: Value, _context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let content = input["content"].as_str()
            .ok_or_else(|| anyhow::anyhow!("Missing 'content'"))?;
        let tool_name = input["tool_name"].as_str()
            .ok_or_else(|| anyhow::anyhow!("Missing 'tool_name'"))?;

        let output = format!("[Synthetic output for {}]\n{}", tool_name, content);
        Ok(ToolResult::success(output))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tool_properties() {
        let tool = SyntheticOutputTool;
        assert_eq!(tool.name(), "SyntheticOutput");
        assert!(tool.aliases().contains(&"MockOutput"));
        assert!(tool.is_read_only(&json!({})));
        assert!(tool.is_concurrency_safe(&json!({})));
    }

    #[test]
    fn test_input_schema() {
        let tool = SyntheticOutputTool;
        let schema = tool.input_schema();
        let required = schema["required"].as_array().unwrap();
        assert!(required.contains(&json!("content")));
        assert!(required.contains(&json!("tool_name")));
    }

    #[tokio::test]
    async fn test_synthetic_output() {
        let tool = SyntheticOutputTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(json!({
            "content": "hello world",
            "tool_name": "Bash"
        }), &ctx).await.unwrap();
        assert!(!result.is_error);
        let output = result.to_content_string();
        assert!(output.contains("Synthetic output for Bash"));
        assert!(output.contains("hello world"));
    }

    #[tokio::test]
    async fn test_missing_content() {
        let tool = SyntheticOutputTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(json!({"tool_name": "Bash"}), &ctx).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_missing_tool_name() {
        let tool = SyntheticOutputTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(json!({"content": "test"}), &ctx).await;
        assert!(result.is_err());
    }
}
