//! Load plugin agents
//!
//! Loads custom agent definitions from a plugin's manifest.
//! Agents are defined as markdown files with YAML frontmatter.

use std::path::Path;
use anyhow::Result;

use super::loader::PluginManifest;

/// Load custom agent definitions from a plugin.
///
/// Reads agent entries from the manifest. Each agent can be defined inline
/// or reference a markdown file in the plugin directory.
pub fn load_plugin_agents(
    _plugin_path: &Path,
    manifest: &PluginManifest,
) -> Result<Vec<PluginAgentDef>> {
    let mut agents = Vec::new();

    // Currently, agents would be defined in an extended manifest format.
    // For now, we generate a default agent per plugin if the plugin has tools.
    if !manifest.tools.is_empty() {
        let tool_names: Vec<String> = manifest.tools.iter().map(|t| t.name.clone()).collect();
        agents.push(PluginAgentDef {
            name: format!("{}-agent", manifest.name),
            description: format!("Agent for {} plugin", manifest.name),
            model: None,
            prompt: format!(
                "You are an agent powered by the {} plugin. Use the available tools to assist the user.",
                manifest.name
            ),
            allowed_tools: Some(tool_names),
            plugin_name: manifest.name.clone(),
        });
    }

    Ok(agents)
}

/// Parse YAML-like frontmatter from a markdown string.
///
/// Extracts key-value pairs between `---` delimiters.
pub fn parse_frontmatter(content: &str) -> (std::collections::HashMap<String, String>, String) {
    let mut metadata = std::collections::HashMap::new();
    let mut body = content.to_string();

    if content.starts_with("---") {
        if let Some(end_idx) = content[3..].find("---") {
            let frontmatter = &content[3..3 + end_idx];
            body = content[3 + end_idx + 3..].trim().to_string();

            for line in frontmatter.lines() {
                let line = line.trim();
                if let Some(colon_idx) = line.find(':') {
                    let key = line[..colon_idx].trim().to_string();
                    let value = line[colon_idx + 1..].trim().to_string();
                    if !key.is_empty() {
                        metadata.insert(key, value);
                    }
                }
            }
        }
    }

    (metadata, body)
}

/// A custom agent definition loaded from a plugin.
#[derive(Debug, Clone)]
pub struct PluginAgentDef {
    /// Agent name (displayed to user).
    pub name: String,
    /// Short description of the agent's purpose.
    pub description: String,
    /// Optional model override (e.g., "smartcode-3-opus").
    pub model: Option<String>,
    /// System prompt for the agent.
    pub prompt: String,
    /// Optional list of tools the agent can use.
    pub allowed_tools: Option<Vec<String>>,
    /// Name of the plugin this agent belongs to.
    pub plugin_name: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use crate::plugins::loader::{PluginManifest, PluginToolDef};

    fn test_manifest(tools: Vec<PluginToolDef>) -> PluginManifest {
        PluginManifest {
            name: "my-plugin".into(),
            version: "1.0.0".into(),
            description: "test".into(),
            entry_point: "plugin.wasm".into(),
            permissions: vec![],
            author: "".into(),
            license: "".into(),
            min_host_version: None,
            tools,
            hooks: vec![],
            protocol: "wasm".into(),
            command: None,
            command_args: vec![],
        }
    }

    #[test]
    fn test_load_agents_no_tools() {
        let manifest = test_manifest(vec![]);
        let agents = load_plugin_agents(&PathBuf::from("/tmp"), &manifest).unwrap();
        assert!(agents.is_empty());
    }

    #[test]
    fn test_load_agents_with_tools() {
        let manifest = test_manifest(vec![PluginToolDef {
            name: "search".into(),
            description: "Search files".into(),
            input_schema: serde_json::Value::Null,
        }]);
        let agents = load_plugin_agents(&PathBuf::from("/tmp"), &manifest).unwrap();
        assert_eq!(agents.len(), 1);
        assert_eq!(agents[0].name, "my-plugin-agent");
        assert_eq!(agents[0].allowed_tools, Some(vec!["search".to_string()]));
        assert_eq!(agents[0].plugin_name, "my-plugin");
    }

    #[test]
    fn test_parse_frontmatter_with_metadata() {
        let content = "---\nname: test-agent\nmodel: smartcode-3\n---\nYou are a test agent.";
        let (meta, body) = parse_frontmatter(content);
        assert_eq!(meta.get("name"), Some(&"test-agent".to_string()));
        assert_eq!(meta.get("model"), Some(&"smartcode-3".to_string()));
        assert_eq!(body, "You are a test agent.");
    }

    #[test]
    fn test_parse_frontmatter_without_metadata() {
        let content = "Just a regular prompt.";
        let (meta, body) = parse_frontmatter(content);
        assert!(meta.is_empty());
        assert_eq!(body, "Just a regular prompt.");
    }

    #[test]
    fn test_parse_frontmatter_empty() {
        let (meta, body) = parse_frontmatter("");
        assert!(meta.is_empty());
        assert_eq!(body, "");
    }
}
