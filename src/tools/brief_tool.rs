//! BriefTool — toggle brief/concise output mode
//!
//! When enabled, the agent produces shorter, more concise responses.

use async_trait::async_trait;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::agent::context::ToolUseContext;
use crate::tools::r#trait::Tool;
use crate::tools::result::ToolResult;

/// Global flag for brief mode.
static BRIEF_MODE: AtomicBool = AtomicBool::new(false);

/// Check whether brief mode is currently enabled.
pub fn is_brief_mode() -> bool {
    BRIEF_MODE.load(Ordering::Relaxed)
}

/// Set the brief mode flag programmatically.
pub fn set_brief_mode(enabled: bool) {
    BRIEF_MODE.store(enabled, Ordering::Relaxed);
}

/// Toggle brief/concise output mode.
///
/// When brief mode is enabled, the agent should produce shorter,
/// more focused responses without unnecessary detail.
pub struct BriefTool;

#[async_trait]
impl Tool for BriefTool {
    fn name(&self) -> &str { "Brief" }

    fn aliases(&self) -> Vec<&str> { vec!["BriefTool"] }

    fn description(&self) -> &str {
        "Toggle brief mode for shorter, more concise responses."
    }

    fn prompt(&self) -> String {
        r#"Toggle brief/concise output mode.

When brief mode is enabled, produce shorter and more focused responses.
Omit unnecessary explanations, caveats, and verbose formatting.

Parameters:
- enable (required): true to enable brief mode, false to disable it"#.to_string()
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "enable": {
                    "type": "boolean",
                    "description": "Whether to enable brief mode"
                }
            },
            "required": ["enable"]
        })
    }

    fn is_read_only(&self, _input: &Value) -> bool { false }
    fn is_concurrency_safe(&self, _input: &Value) -> bool { true }

    async fn call(&self, input: Value, _context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let enable = input["enable"].as_bool()
            .ok_or_else(|| anyhow::anyhow!("Missing or invalid 'enable' (expected boolean)"))?;

        set_brief_mode(enable);

        let msg = if enable {
            "Brief mode enabled. Responses will be concise."
        } else {
            "Brief mode disabled. Responses will be detailed."
        };

        Ok(ToolResult::success(msg))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tool_properties() {
        let tool = BriefTool;
        assert_eq!(tool.name(), "Brief");
        assert!(tool.aliases().contains(&"BriefTool"));
        assert!(tool.is_concurrency_safe(&json!({})));
    }

    #[test]
    fn test_input_schema() {
        let tool = BriefTool;
        let schema = tool.input_schema();
        let required = schema["required"].as_array().unwrap();
        assert!(required.contains(&json!("enable")));
        assert_eq!(schema["properties"]["enable"]["type"], "boolean");
    }

    #[tokio::test]
    async fn test_enable_brief_mode() {
        let tool = BriefTool;
        let ctx = crate::agent::context::ToolUseContext::mock();

        let result = tool.call(json!({"enable": true}), &ctx).await.unwrap();
        assert!(!result.is_error);
        assert!(result.to_content_string().contains("enabled"));
    }

    #[tokio::test]
    async fn test_disable_brief_mode() {
        let tool = BriefTool;
        let ctx = crate::agent::context::ToolUseContext::mock();

        let result = tool.call(json!({"enable": false}), &ctx).await.unwrap();
        assert!(!result.is_error);
        assert!(result.to_content_string().contains("disabled"));
    }

    #[tokio::test]
    async fn test_missing_enable_param() {
        let tool = BriefTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(json!({}), &ctx).await;
        assert!(result.is_err());
    }
}
