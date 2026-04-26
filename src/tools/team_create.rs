//! TeamCreate 工具
//!
//! 创建 teammate 实例，在 swarm 中启动新的 agent。
//!
//! 对标 CC: `tools/TeamCreateTool/`

use async_trait::async_trait;
use serde_json::{json, Value};

use super::r#trait::Tool;
use super::result::ToolResult;
use crate::agent::context::ToolUseContext;
use crate::permissions::PermissionDecision;

pub struct TeamCreateTool;

pub const TEAM_CREATE_TOOL_NAME: &str = "TeamCreate";

#[async_trait]
impl Tool for TeamCreateTool {
    fn name(&self) -> &str {
        TEAM_CREATE_TOOL_NAME
    }

    fn description(&self) -> &str {
        "Create a new team for coordinating multiple agents"
    }

    fn prompt(&self) -> String {
        r#"Create a new team for coordinating multiple agents. This establishes a team context that allows you to spawn teammate agents that work in parallel on subtasks.

Parameters:
- team_name (required): Name for the new team
- description (optional): Team description/purpose
- agent_type (optional): Type/role of the team lead

Once a team is created, use the Agent tool to spawn teammates within the team."#
            .to_string()
    }

    fn search_hint(&self) -> Option<&str> {
        Some("create a multi-agent swarm team")
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "required": ["team_name"],
            "properties": {
                "team_name": {
                    "type": "string",
                    "description": "Name for the new team to create."
                },
                "description": {
                    "type": "string",
                    "description": "Team description/purpose."
                },
                "agent_type": {
                    "type": "string",
                    "description": "Type/role of the team lead (e.g., 'researcher', 'test-runner')."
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
            anyhow::bail!("team_name is required for TeamCreate");
        }
        Ok(())
    }

    async fn check_permissions(
        &self,
        _input: &Value,
        _context: &ToolUseContext,
    ) -> PermissionDecision {
        // TeamCreate 需要用户确认
        PermissionDecision::Ask {
            reason: "Creating a new agent team".to_string(),
        }
    }

    fn is_read_only(&self, _input: &Value) -> bool {
        false
    }

    async fn call(
        &self,
        input: Value,
        context: &ToolUseContext,
    ) -> anyhow::Result<ToolResult> {
        let team_name = input
            .get("team_name")
            .and_then(|v| v.as_str())
            .unwrap_or("default-team");
        let description = input.get("description").and_then(|v| v.as_str());
        let _agent_type = input.get("agent_type").and_then(|v| v.as_str());

        // 使用 registry 创建团队
        let lead_agent_id = crate::swarm::types::make_agent_id(
            crate::swarm::types::TEAM_LEAD_NAME,
            team_name,
        );
        let team_file = crate::swarm::types::TeamFile::new(
            team_name,
            &lead_agent_id,
            description,
        );
        let team_file_path = crate::swarm::registry::get_team_file_path(team_name);

        crate::swarm::registry::write_team_file_async(team_name, &team_file)
            .await
            .map_err(|e| anyhow::anyhow!("Failed to create team: {}", e))?;

        let result = json!({
            "team_name": team_name,
            "team_file_path": team_file_path.to_string_lossy(),
            "lead_agent_id": lead_agent_id,
        });

        Ok(ToolResult::success(serde_json::to_string_pretty(&result)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tool_name() {
        let tool = TeamCreateTool;
        assert_eq!(tool.name(), "TeamCreate");
        assert!(!tool.is_read_only(&json!({})));
    }

    #[test]
    fn test_input_schema() {
        let tool = TeamCreateTool;
        let schema = tool.input_schema();
        assert!(schema.get("required").is_some());
    }
}
