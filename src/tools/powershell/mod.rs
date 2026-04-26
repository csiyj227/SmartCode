//! PowerShell 工具 (Windows)
//!
//! 在 Windows 环境中执行 PowerShell 命令。
//!
//! 对标 CC: `tools/PowerShellTool/`

pub mod security;
pub mod permissions;
pub mod git_safety;
pub mod path_validation;

use async_trait::async_trait;
use serde_json::{json, Value};

use super::result::ToolResult;
use super::r#trait::Tool;
use crate::agent::context::ToolUseContext;
use crate::permissions::PermissionDecision;

/// PowerShell 工具
pub struct PowerShellTool;

#[async_trait]
impl Tool for PowerShellTool {
    fn name(&self) -> &str {
        "PowerShell"
    }

    fn description(&self) -> &str {
        "Execute PowerShell commands on Windows. Provides access to Windows-specific \
         functionality like registry, COM objects, and .NET APIs."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "command": {
                    "type": "string",
                    "description": "The PowerShell command to execute"
                },
                "timeout": {
                    "type": "integer",
                    "description": "Timeout in milliseconds (default: 120000)"
                },
                "working_directory": {
                    "type": "string",
                    "description": "Working directory for the command"
                },
                "no_profile": {
                    "type": "boolean",
                    "description": "Run without loading profile scripts"
                }
            },
            "required": ["command"]
        })
    }

    async fn call(
        &self,
        input: Value,
        _context: &ToolUseContext,
    ) -> anyhow::Result<ToolResult> {
        let command = input
            .get("command")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow::anyhow!("Missing 'command' parameter"))?;

        let _timeout = input
            .get("timeout")
            .and_then(|v| v.as_u64())
            .unwrap_or(120_000);

        let _no_profile = input
            .get("no_profile")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);

        // Check platform
        if cfg!(not(target_os = "windows")) {
            return Ok(ToolResult::success(
                "PowerShell tool is only available on Windows. Use Bash tool on Unix systems.",
            ));
        }

        // Security check
        if let Some(violation) = security::check_command(command) {
            return Ok(ToolResult::error(format!(
                "Security violation: {}",
                violation
            )));
        }

        // In production: spawn pwsh.exe with the command
        Ok(ToolResult::success(format!(
            "PowerShell execution not yet implemented.\nCommand: {}",
            command
        )))
    }

    async fn check_permissions(
        &self,
        input: &Value,
        _context: &ToolUseContext,
    ) -> PermissionDecision {
        let command = input
            .get("command")
            .and_then(|v| v.as_str())
            .unwrap_or("");

        if security::is_safe_readonly(command) {
            PermissionDecision::Allow
        } else {
            PermissionDecision::Ask {
                reason: format!("Execute PowerShell command: {}", command),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tool_meta() {
        let tool = PowerShellTool;
        assert_eq!(tool.name(), "PowerShell");
        assert!(tool.description().contains("PowerShell"));
    }

    #[test]
    fn test_input_schema() {
        let tool = PowerShellTool;
        let schema = tool.input_schema();
        assert!(schema["properties"]["command"].is_object());
    }
}
