//! TeamDelete 工具
//!
//! 终止 teammate 并清理团队资源。
//!
//! 对标 CC: `tools/TeamDeleteTool/`

use async_trait::async_trait;
use serde_json::{json, Value};

use super::r#trait::Tool;
use super::result::ToolResult;
use crate::agent::context::ToolUseContext;
use crate::permissions::PermissionDecision;

pub struct TeamDeleteTool;

pub const TEAM_DELETE_TOOL_NAME: &str = "TeamDelete";

#[async_trait]
impl Tool for TeamDeleteTool {
    fn name(&self) -> &str {
        TEAM_DELETE_TOOL_NAME
    }

    fn description(&self) -> &str {
        "Delete a team and terminate all its teammates"
    }

    fn prompt(&self) -> String {
        r#"Delete a team and terminate all its teammate agents. This sends shutdown requests to all active teammates and cleans up team resources (config, mailbox, permissions).

Parameters:
- team_name (required): Name of the team to delete
- force (optional): Force delete without waiting for graceful shutdown (default: false)"#
            .to_string()
    }

    fn search_hint(&self) -> Option<&str> {
        Some("delete terminate team swarm agents")
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "required": ["team_name"],
            "properties": {
                "team_name": {
                    "type": "string",
                    "description": "Name of the team to delete."
                },
                "force": {
                    "type": "boolean",
                    "description": "Force delete without graceful shutdown.",
                    "default": false
                }
            },
            "additionalProperties": false
        })
    }

    async fn validate_input(
        &self,
        input: &Value,
        _context: &ToolUseContext,
    ) -> anyhow::Result<()> {
        let team_name = input
            .get("team_name")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if team_name.trim().is_empty() {
            anyhow::bail!("team_name is required for TeamDelete");
        }
        Ok(())
    }

    async fn check_permissions(
        &self,
        _input: &Value,
        _context: &ToolUseContext,
    ) -> PermissionDecision {
        PermissionDecision::Ask {
            reason: "Deleting a team and terminating agents".to_string(),
        }
    }

    fn is_read_only(&self, _input: &Value) -> bool {
        false
    }

    async fn call(
        &self,
        input: Value,
        _context: &ToolUseContext,
    ) -> anyhow::Result<ToolResult> {
        let team_name = input
            .get("team_name")
            .and_then(|v| v.as_str())
            .unwrap_or("default-team");
        let force = input
            .get("force")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        // 读取团队信息
        let team_file = crate::swarm::registry::read_team_file_async(team_name).await;

        let member_count = team_file
            .as_ref()
            .map(|tf| tf.members.len())
            .unwrap_or(0);

        if !force {
            // 发送关闭请求到所有 teammates（通过邮箱）
            if let Some(ref tf) = team_file {
                for member in &tf.members {
                    if member.name == crate::swarm::types::TEAM_LEAD_NAME {
                        continue;
                    }
                    let shutdown_msg = serde_json::json!({
                        "type": "shutdown_request",
                        "from": crate::swarm::types::TEAM_LEAD_NAME,
                        "reason": "Team is being deleted",
                        "request_id": format!("shutdown-{}", crate::swarm::types::now_millis()),
                    });

                    let msg = crate::swarm::types::TeammateMessage {
                        from: crate::swarm::types::TEAM_LEAD_NAME.to_string(),
                        text: shutdown_msg.to_string(),
                        timestamp: crate::swarm::types::now_millis(),
                        color: None,
                        summary: Some("shutdown request".to_string()),
                        read: false,
                    };

                    let _ = crate::swarm::registry::write_to_mailbox(
                        &member.name,
                        msg,
                        team_name,
                    )
                    .await;
                }
            }
        }

        // 清理团队目录
        crate::swarm::registry::cleanup_team_directories(team_name)
            .await
            .map_err(|e| anyhow::anyhow!("Failed to cleanup team: {}", e))?;

        let result = json!({
            "success": true,
            "message": format!("Team '{}' deleted ({} members)", team_name, member_count),
            "team_name": team_name,
        });

        Ok(ToolResult::success(serde_json::to_string_pretty(&result)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tool_name() {
        let tool = TeamDeleteTool;
        assert_eq!(tool.name(), "TeamDelete");
    }
}
