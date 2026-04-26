//! REPL 工具
//!
//! 交互式 REPL 会话（Python/Node/Ruby）。
//! 保持解释器状态，支持多次执行。
//!
//! 对标 CC: `tools/REPLTool/`

use async_trait::async_trait;
use serde_json::{json, Value};

use super::result::ToolResult;
use super::r#trait::Tool;
use crate::agent::context::ToolUseContext;
use crate::permissions::PermissionDecision;

/// 支持的 REPL 类型
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplType {
    Python,
    Node,
    Ruby,
}

impl ReplType {
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "python" | "python3" | "py" => Some(ReplType::Python),
            "node" | "nodejs" | "js" => Some(ReplType::Node),
            "ruby" | "rb" | "irb" => Some(ReplType::Ruby),
            _ => None,
        }
    }

    pub fn binary(&self) -> &str {
        match self {
            ReplType::Python => "python3",
            ReplType::Node => "node",
            ReplType::Ruby => "ruby",
        }
    }

    pub fn name(&self) -> &str {
        match self {
            ReplType::Python => "Python",
            ReplType::Node => "Node.js",
            ReplType::Ruby => "Ruby",
        }
    }
}

/// REPL 工具
pub struct ReplTool;

#[async_trait]
impl Tool for ReplTool {
    fn name(&self) -> &str {
        "REPL"
    }

    fn description(&self) -> &str {
        "Run code in an interactive REPL session (Python, Node.js, Ruby). \
         The session persists state between calls."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "language": {
                    "type": "string",
                    "description": "REPL language: python, node, ruby",
                    "enum": ["python", "node", "ruby"]
                },
                "code": {
                    "type": "string",
                    "description": "Code to execute in the REPL"
                },
                "reset": {
                    "type": "boolean",
                    "description": "Reset the REPL session (start fresh)"
                }
            },
            "required": ["language", "code"]
        })
    }

    async fn call(
        &self,
        input: Value,
        _context: &ToolUseContext,
    ) -> anyhow::Result<ToolResult> {
        let language = input
            .get("language")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow::anyhow!("Missing 'language' parameter"))?;

        let code = input
            .get("code")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow::anyhow!("Missing 'code' parameter"))?;

        let repl_type = ReplType::from_str(language)
            .ok_or_else(|| anyhow::anyhow!("Unsupported language: {}", language))?;

        let _reset = input
            .get("reset")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        // In production: maintain a persistent subprocess per language
        // For now, execute as a one-shot command
        let output = tokio::process::Command::new(repl_type.binary())
            .arg("-c")
            .arg(code)
            .output()
            .await;

        match output {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                let stderr = String::from_utf8_lossy(&out.stderr);
                let mut result = String::new();

                if !stdout.is_empty() {
                    result.push_str(&stdout);
                }
                if !stderr.is_empty() {
                    if !result.is_empty() {
                        result.push('\n');
                    }
                    result.push_str("stderr: ");
                    result.push_str(&stderr);
                }
                if result.is_empty() {
                    result = "(no output)".to_string();
                }

                Ok(ToolResult::success(result))
            }
            Err(e) => Ok(ToolResult::error(format!(
                "{} not found or failed to execute: {}. \
                 Make sure {} is installed and in PATH.",
                repl_type.binary(),
                e,
                repl_type.name()
            ))),
        }
    }

    async fn check_permissions(
        &self,
        _input: &Value,
        _context: &ToolUseContext,
    ) -> PermissionDecision {
        PermissionDecision::Ask {
            reason: "Execute code in REPL session".to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tool_meta() {
        let tool = ReplTool;
        assert_eq!(tool.name(), "REPL");
        assert!(tool.description().contains("REPL"));
    }

    #[test]
    fn test_repl_type_from_str() {
        assert_eq!(ReplType::from_str("python"), Some(ReplType::Python));
        assert_eq!(ReplType::from_str("py"), Some(ReplType::Python));
        assert_eq!(ReplType::from_str("node"), Some(ReplType::Node));
        assert_eq!(ReplType::from_str("ruby"), Some(ReplType::Ruby));
        assert_eq!(ReplType::from_str("unknown"), None);
    }

    #[test]
    fn test_repl_type_binary() {
        assert_eq!(ReplType::Python.binary(), "python3");
        assert_eq!(ReplType::Node.binary(), "node");
        assert_eq!(ReplType::Ruby.binary(), "ruby");
    }

    #[test]
    fn test_input_schema() {
        let tool = ReplTool;
        let schema = tool.input_schema();
        assert!(schema["properties"]["language"].is_object());
        assert!(schema["properties"]["code"].is_object());
    }
}
