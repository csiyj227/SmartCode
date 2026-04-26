//! MCP Skill Builders
//!
//! Generates `SkillDefinition` entries from MCP server tool metadata,
//! allowing each MCP tool to be surfaced as a first-class skill.

use super::definition::{SkillDefinition, SkillMode};

/// Metadata about a tool exposed by an MCP server.
#[derive(Debug, Clone)]
pub struct McpToolInfo {
    /// The tool's name as registered on the server.
    pub name: String,
    /// Human-readable description of what the tool does.
    pub description: String,
    /// Optional JSON schema describing the tool's input parameters.
    pub input_schema: Option<serde_json::Value>,
}

/// Generated skill wrapping a single MCP tool.
#[derive(Debug, Clone)]
pub struct McpToolSkill {
    pub server_name: String,
    pub tool_name: String,
    pub description: String,
}

/// Builder utilities for creating skills from MCP server tools.
pub struct McpSkillBuilder;

impl McpSkillBuilder {
    /// Build a `SkillDefinition` for every tool on a given MCP server.
    pub fn build_skills_from_server(
        server_name: &str,
        tools: &[McpToolInfo],
    ) -> Vec<SkillDefinition> {
        tools
            .iter()
            .map(|tool| Self::build_skill_for_tool(server_name, tool))
            .collect()
    }

    /// Build a single `SkillDefinition` for one MCP tool.
    ///
    /// The generated skill:
    /// - Uses `SkillMode::Inline` so the prompt is injected into the conversation.
    /// - Includes the MCP tool name and description in the prompt.
    /// - Restricts `allowed_tools` to the specific MCP tool name.
    pub fn build_skill_for_tool(
        server_name: &str,
        tool: &McpToolInfo,
    ) -> SkillDefinition {
        let qualified_name = format!("{}:{}", server_name, tool.name);
        let description = if tool.description.is_empty() {
            format!("MCP tool '{}' from server '{}'", tool.name, server_name)
        } else {
            tool.description.clone()
        };

        let prompt_template = build_prompt_template(server_name, tool);

        // The allowed_tools list includes the MCP tool by its qualified name
        // so the agent can invoke it.
        let allowed_tools = vec![
            qualified_name.clone(),
            // Also include the bare tool name for backwards-compat lookups.
            tool.name.clone(),
        ];

        SkillDefinition {
            name: qualified_name,
            description,
            mode: SkillMode::Inline,
            prompt_template,
            allowed_tools: Some(allowed_tools),
            source_path: None,
        }
    }

    /// Convert a list of MCP tools into `McpToolSkill` descriptors.
    pub fn to_tool_skills(
        server_name: &str,
        tools: &[McpToolInfo],
    ) -> Vec<McpToolSkill> {
        tools
            .iter()
            .map(|t| McpToolSkill {
                server_name: server_name.to_string(),
                tool_name: t.name.clone(),
                description: t.description.clone(),
            })
            .collect()
    }
}

/// Build the prompt template that will be injected when the skill is invoked.
fn build_prompt_template(server_name: &str, tool: &McpToolInfo) -> String {
    let mut prompt = format!(
        "Use the MCP tool '{}' from server '{}'.\n\n",
        tool.name, server_name
    );

    if !tool.description.is_empty() {
        prompt.push_str(&format!("Tool description: {}\n\n", tool.description));
    }

    if let Some(ref schema) = tool.input_schema {
        prompt.push_str(&format!(
            "Input schema:\n```json\n{}\n```\n\n",
            serde_json::to_string_pretty(schema).unwrap_or_else(|_| "{}".to_string())
        ));
    }

    prompt.push_str("{{args}}");
    prompt
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample_tools() -> Vec<McpToolInfo> {
        vec![
            McpToolInfo {
                name: "search".to_string(),
                description: "Search the database".to_string(),
                input_schema: Some(json!({
                    "type": "object",
                    "properties": {
                        "query": { "type": "string" }
                    }
                })),
            },
            McpToolInfo {
                name: "create".to_string(),
                description: "Create a new record".to_string(),
                input_schema: None,
            },
        ]
    }

    #[test]
    fn test_build_skills_from_server() {
        let skills = McpSkillBuilder::build_skills_from_server("my-db", &sample_tools());
        assert_eq!(skills.len(), 2);
        assert_eq!(skills[0].name, "my-db:search");
        assert_eq!(skills[1].name, "my-db:create");
    }

    #[test]
    fn test_build_skill_for_tool_name() {
        let tool = &sample_tools()[0];
        let skill = McpSkillBuilder::build_skill_for_tool("srv", tool);
        assert_eq!(skill.name, "srv:search");
    }

    #[test]
    fn test_build_skill_mode_is_inline() {
        let tool = &sample_tools()[0];
        let skill = McpSkillBuilder::build_skill_for_tool("srv", tool);
        assert_eq!(skill.mode, SkillMode::Inline);
    }

    #[test]
    fn test_build_skill_description_from_tool() {
        let tool = &sample_tools()[0];
        let skill = McpSkillBuilder::build_skill_for_tool("srv", tool);
        assert_eq!(skill.description, "Search the database");
    }

    #[test]
    fn test_build_skill_empty_description_fallback() {
        let tool = McpToolInfo {
            name: "ping".to_string(),
            description: "".to_string(),
            input_schema: None,
        };
        let skill = McpSkillBuilder::build_skill_for_tool("srv", &tool);
        assert!(skill.description.contains("MCP tool 'ping'"));
        assert!(skill.description.contains("srv"));
    }

    #[test]
    fn test_build_skill_allowed_tools() {
        let tool = &sample_tools()[0];
        let skill = McpSkillBuilder::build_skill_for_tool("srv", tool);
        let tools = skill.allowed_tools.unwrap();
        assert!(tools.contains(&"srv:search".to_string()));
        assert!(tools.contains(&"search".to_string()));
    }

    #[test]
    fn test_build_skill_source_path_none() {
        let tool = &sample_tools()[0];
        let skill = McpSkillBuilder::build_skill_for_tool("srv", tool);
        assert!(skill.source_path.is_none());
    }

    #[test]
    fn test_prompt_template_contains_tool_name() {
        let tool = &sample_tools()[0];
        let skill = McpSkillBuilder::build_skill_for_tool("srv", tool);
        assert!(skill.prompt_template.contains("search"));
        assert!(skill.prompt_template.contains("srv"));
    }

    #[test]
    fn test_prompt_template_contains_schema() {
        let tool = &sample_tools()[0];
        let skill = McpSkillBuilder::build_skill_for_tool("srv", tool);
        assert!(skill.prompt_template.contains("Input schema:"));
        assert!(skill.prompt_template.contains("query"));
    }

    #[test]
    fn test_prompt_template_no_schema() {
        let tool = &sample_tools()[1]; // "create" has no schema
        let skill = McpSkillBuilder::build_skill_for_tool("srv", tool);
        assert!(!skill.prompt_template.contains("Input schema:"));
    }

    #[test]
    fn test_prompt_template_has_args_placeholder() {
        let tool = &sample_tools()[0];
        let skill = McpSkillBuilder::build_skill_for_tool("srv", tool);
        assert!(skill.prompt_template.contains("{{args}}"));
    }

    #[test]
    fn test_to_tool_skills() {
        let skills = McpSkillBuilder::to_tool_skills("my-db", &sample_tools());
        assert_eq!(skills.len(), 2);
        assert_eq!(skills[0].server_name, "my-db");
        assert_eq!(skills[0].tool_name, "search");
        assert_eq!(skills[1].tool_name, "create");
    }

    #[test]
    fn test_build_skills_empty_list() {
        let skills = McpSkillBuilder::build_skills_from_server("srv", &[]);
        assert!(skills.is_empty());
    }
}
