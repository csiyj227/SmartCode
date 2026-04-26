use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::constants::files::SMARTCODE_MD;

/// Configuration for an MCP (Model Context Protocol) server.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct McpServerConfig {
    /// Display name of the MCP server.
    pub name: String,
    /// Command to launch the server.
    pub command: String,
    /// Arguments passed to the command.
    #[serde(default)]
    pub args: Vec<String>,
    /// Environment variables for the server process.
    #[serde(default)]
    pub env: HashMap<String, String>,
}

/// Per-project configuration, typically stored at `.smartcode/config.toml`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ProjectConfig {
    /// Override model for this project.
    pub model: Option<String>,
    /// Tools explicitly allowed in this project.
    pub allowed_tools: Option<Vec<String>>,
    /// Tools explicitly denied in this project.
    pub denied_tools: Option<Vec<String>>,
    /// Custom memory directory path (relative to project root).
    pub memory_dir: Option<String>,
    /// Whether hooks are enabled for this project.
    #[serde(default = "default_true")]
    pub hooks_enabled: bool,
    /// MCP servers configured for this project.
    #[serde(default)]
    pub mcp_servers: Vec<McpServerConfig>,
    /// Custom instructions embedded in project config.
    pub custom_instructions: Option<String>,
}

fn default_true() -> bool {
    true
}

impl Default for ProjectConfig {
    fn default() -> Self {
        Self {
            model: None,
            allowed_tools: None,
            denied_tools: None,
            memory_dir: None,
            hooks_enabled: true,
            mcp_servers: Vec::new(),
            custom_instructions: None,
        }
    }
}

impl ProjectConfig {
    /// Returns the path to the project config file.
    pub fn config_path(project_dir: &Path) -> PathBuf {
        project_dir.join(".smartcode").join("config.toml")
    }

    /// Load project configuration from the given project directory.
    /// Reads `.smartcode/config.toml` if it exists, otherwise returns defaults.
    pub fn load(project_dir: &Path) -> anyhow::Result<Self> {
        let config_path = Self::config_path(project_dir);
        if !config_path.exists() {
            return Ok(Self::default());
        }
        let content = std::fs::read_to_string(&config_path)?;
        let config: ProjectConfig = toml::from_str(&content)?;
        Ok(config)
    }

    /// Check whether a project instruction file exists in the project directory.
    pub fn has_smartcode_md(project_dir: &Path) -> bool {
        project_dir.join(SMARTCODE_MD).exists()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config() {
        let config = ProjectConfig::default();
        assert!(config.model.is_none());
        assert!(config.allowed_tools.is_none());
        assert!(config.denied_tools.is_none());
        assert!(config.memory_dir.is_none());
        assert!(config.hooks_enabled);
        assert!(config.mcp_servers.is_empty());
        assert!(config.custom_instructions.is_none());
    }

    #[test]
    fn test_config_path() {
        let path = ProjectConfig::config_path(Path::new("/my/project"));
        assert_eq!(path, PathBuf::from("/my/project/.smartcode/config.toml"));
    }

    #[test]
    fn test_has_smartcode_md_false() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!ProjectConfig::has_smartcode_md(dir.path()));
    }

    #[test]
    fn test_has_smartcode_md_true() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(SMARTCODE_MD), "# Instructions").unwrap();
        assert!(ProjectConfig::has_smartcode_md(dir.path()));
    }

    #[test]
    fn test_serialize_deserialize() {
        let config = ProjectConfig {
            model: Some("smartcode-3".to_string()),
            allowed_tools: Some(vec!["bash".to_string(), "read".to_string()]),
            mcp_servers: vec![McpServerConfig {
                name: "test-server".to_string(),
                command: "node".to_string(),
                args: vec!["server.js".to_string()],
                env: HashMap::from([("PORT".to_string(), "3000".to_string())]),
            }],
            ..ProjectConfig::default()
        };
        let toml_str = toml::to_string_pretty(&config).unwrap();
        let parsed: ProjectConfig = toml::from_str(&toml_str).unwrap();
        assert_eq!(parsed.model, Some("smartcode-3".to_string()));
        assert_eq!(parsed.allowed_tools.as_ref().unwrap().len(), 2);
        assert_eq!(parsed.mcp_servers.len(), 1);
        assert_eq!(parsed.mcp_servers[0].name, "test-server");
    }

    #[test]
    fn test_load_default_when_missing() {
        let dir = tempfile::tempdir().unwrap();
        let config = ProjectConfig::load(dir.path()).unwrap();
        assert!(config.model.is_none());
        assert!(config.hooks_enabled);
    }

    #[test]
    fn test_load_from_file() {
        let dir = tempfile::tempdir().unwrap();
        let smartcode_dir = dir.path().join(".smartcode");
        std::fs::create_dir_all(&smartcode_dir).unwrap();
        std::fs::write(
            smartcode_dir.join("config.toml"),
            r#"
model = "gpt-4"
hooks_enabled = false
"#,
        )
        .unwrap();

        let config = ProjectConfig::load(dir.path()).unwrap();
        assert_eq!(config.model, Some("gpt-4".to_string()));
        assert!(!config.hooks_enabled);
    }

    #[test]
    fn test_deserialize_minimal_toml() {
        let toml_str = "";
        let config: ProjectConfig = toml::from_str(toml_str).unwrap();
        assert!(config.model.is_none());
        assert!(config.hooks_enabled);
        assert!(config.mcp_servers.is_empty());
    }
}
