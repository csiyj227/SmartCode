use std::collections::HashMap;
use std::path::PathBuf;

// ─── Discovery Source ───

/// Where a server configuration was discovered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiscoverySource {
    /// From a project-level config file (e.g. `.smartcode/mcp.json`).
    ProjectConfig,
    /// From a user-level config file (e.g. `~/.config/smart-code/mcp.json`).
    UserConfig,
    /// From a global config location.
    GlobalConfig,
    /// From an environment variable.
    Environment,
}

// ─── Discovered Server ───

/// Metadata about an MCP server found during discovery.
#[derive(Debug, Clone)]
pub struct DiscoveredServer {
    /// Logical name for the server.
    pub name: String,
    /// Command to launch the server process.
    pub command: String,
    /// Arguments to pass to the command.
    pub args: Vec<String>,
    /// Environment variables to set for the process.
    pub env: HashMap<String, String>,
    /// Where this configuration was found.
    pub source: DiscoverySource,
    /// Optional human-readable description.
    pub description: Option<String>,
}

// ─── Server Discovery ───

/// Discovers MCP server configurations from project, user, and global paths.
pub struct McpServerDiscovery {
    /// Paths to search for configuration files.
    config_paths: Vec<PathBuf>,
    /// Servers found so far.
    discovered: Vec<DiscoveredServer>,
}

impl McpServerDiscovery {
    /// Create a new discovery instance with default search paths.
    pub fn new() -> Self {
        Self {
            config_paths: Vec::new(),
            discovered: Vec::new(),
        }
    }

    /// Scan the project directory for MCP configuration.
    ///
    /// Looks for `.smartcode/mcp.json` relative to the given project root.
    pub fn scan_project(&mut self, project_root: &std::path::Path) {
        let config_path = project_root.join(".smartcode").join("mcp.json");
        if config_path.exists() {
            self.config_paths.push(config_path.clone());
            if let Ok(contents) = std::fs::read_to_string(&config_path) {
                self.parse_config(&contents, DiscoverySource::ProjectConfig);
            }
        }
    }

    /// Scan user-level configuration directories.
    ///
    /// Looks in `~/.config/smart-code/mcp.json` (or platform equivalent).
    pub fn scan_user(&mut self) {
        if let Some(config_dir) = dirs::config_dir() {
            let config_path = config_dir.join("smart-code").join("mcp.json");
            if config_path.exists() {
                self.config_paths.push(config_path.clone());
                if let Ok(contents) = std::fs::read_to_string(&config_path) {
                    self.parse_config(&contents, DiscoverySource::UserConfig);
                }
            }
        }
    }

    /// Scan all known locations: project, user, and environment.
    pub fn scan_all(&mut self, project_root: &std::path::Path) {
        self.scan_project(project_root);
        self.scan_user();
        self.scan_environment();
    }

    /// Check environment variables for MCP server configuration.
    ///
    /// Recognises `MCP_SERVER_<NAME>` variables containing JSON config.
    fn scan_environment(&mut self) {
        for (key, value) in std::env::vars() {
            if let Some(name) = key.strip_prefix("MCP_SERVER_") {
                let name = name.to_lowercase();
                if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&value) {
                    if let Some(server) = Self::parse_server_entry(&name, &parsed, DiscoverySource::Environment) {
                        self.discovered.push(server);
                    }
                }
            }
        }
    }

    /// Merge configurations from multiple sources.
    ///
    /// Later sources override earlier ones for the same server name.
    /// Priority: ProjectConfig > UserConfig > GlobalConfig > Environment.
    pub fn merge_configs(&mut self) {
        let mut seen: HashMap<String, usize> = HashMap::new();
        let mut merged: Vec<DiscoveredServer> = Vec::new();

        // Priority ordering: Environment < GlobalConfig < UserConfig < ProjectConfig
        let priority = |source: &DiscoverySource| -> u8 {
            match source {
                DiscoverySource::Environment => 0,
                DiscoverySource::GlobalConfig => 1,
                DiscoverySource::UserConfig => 2,
                DiscoverySource::ProjectConfig => 3,
            }
        };

        for server in self.discovered.drain(..) {
            if let Some(&idx) = seen.get(&server.name) {
                // Replace if higher priority
                if priority(&server.source) > priority(&merged[idx].source) {
                    merged[idx] = server;
                }
            } else {
                seen.insert(server.name.clone(), merged.len());
                merged.push(server);
            }
        }

        self.discovered = merged;
    }

    /// Return the list of discovered servers.
    pub fn list_discovered(&self) -> &[DiscoveredServer] {
        &self.discovered
    }

    /// Find a discovered server by name.
    pub fn find_by_name(&self, name: &str) -> Option<&DiscoveredServer> {
        self.discovered.iter().find(|s| s.name == name)
    }

    /// Parse a JSON config string containing server definitions.
    fn parse_config(&mut self, contents: &str, source: DiscoverySource) {
        let parsed: serde_json::Value = match serde_json::from_str(contents) {
            Ok(v) => v,
            Err(_) => return,
        };

        let servers = match parsed.get("mcpServers").or_else(|| parsed.get("servers")) {
            Some(s) => s,
            None => return,
        };

        if let Some(obj) = servers.as_object() {
            for (name, config) in obj {
                if let Some(server) = Self::parse_server_entry(name, config, source.clone()) {
                    self.discovered.push(server);
                }
            }
        }
    }

    /// Parse a single server entry from JSON.
    fn parse_server_entry(
        name: &str,
        config: &serde_json::Value,
        source: DiscoverySource,
    ) -> Option<DiscoveredServer> {
        let command = config.get("command")?.as_str()?.to_string();
        let args = config
            .get("args")
            .and_then(|a| a.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();

        let env = config
            .get("env")
            .and_then(|e| e.as_object())
            .map(|obj| {
                obj.iter()
                    .filter_map(|(k, v)| v.as_str().map(|val| (k.clone(), val.to_string())))
                    .collect()
            })
            .unwrap_or_default();

        let description = config
            .get("description")
            .and_then(|d| d.as_str())
            .map(String::from);

        Some(DiscoveredServer {
            name: name.to_string(),
            command,
            args,
            env,
            source,
            description,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_discovery_is_empty() {
        let discovery = McpServerDiscovery::new();
        assert!(discovery.list_discovered().is_empty());
    }

    #[test]
    fn test_parse_config_valid() {
        let mut discovery = McpServerDiscovery::new();
        let config = r#"{
            "mcpServers": {
                "file-server": {
                    "command": "node",
                    "args": ["server.js"],
                    "env": {"PORT": "3000"},
                    "description": "File server"
                }
            }
        }"#;
        discovery.parse_config(config, DiscoverySource::ProjectConfig);
        assert_eq!(discovery.list_discovered().len(), 1);

        let server = &discovery.list_discovered()[0];
        assert_eq!(server.name, "file-server");
        assert_eq!(server.command, "node");
        assert_eq!(server.args, vec!["server.js"]);
        assert_eq!(server.env.get("PORT").unwrap(), "3000");
        assert_eq!(server.source, DiscoverySource::ProjectConfig);
        assert_eq!(server.description.as_deref(), Some("File server"));
    }

    #[test]
    fn test_parse_config_invalid_json() {
        let mut discovery = McpServerDiscovery::new();
        discovery.parse_config("not json", DiscoverySource::UserConfig);
        assert!(discovery.list_discovered().is_empty());
    }

    #[test]
    fn test_find_by_name() {
        let mut discovery = McpServerDiscovery::new();
        let config = r#"{
            "mcpServers": {
                "alpha": {"command": "alpha-cmd"},
                "beta": {"command": "beta-cmd"}
            }
        }"#;
        discovery.parse_config(config, DiscoverySource::UserConfig);
        assert!(discovery.find_by_name("alpha").is_some());
        assert!(discovery.find_by_name("beta").is_some());
        assert!(discovery.find_by_name("gamma").is_none());
    }

    #[test]
    fn test_merge_configs_priority() {
        let mut discovery = McpServerDiscovery::new();

        // Add a user-level config
        let user_cfg = r#"{"mcpServers": {"srv": {"command": "user-cmd"}}}"#;
        discovery.parse_config(user_cfg, DiscoverySource::UserConfig);

        // Add a project-level config with same name
        let project_cfg = r#"{"mcpServers": {"srv": {"command": "project-cmd"}}}"#;
        discovery.parse_config(project_cfg, DiscoverySource::ProjectConfig);

        discovery.merge_configs();

        assert_eq!(discovery.list_discovered().len(), 1);
        // Project config should win
        assert_eq!(discovery.list_discovered()[0].command, "project-cmd");
    }

    #[test]
    fn test_parse_server_entry_missing_command() {
        let config = serde_json::json!({"args": ["--port", "8080"]});
        let result = McpServerDiscovery::parse_server_entry("srv", &config, DiscoverySource::GlobalConfig);
        assert!(result.is_none());
    }

    #[test]
    fn test_scan_project_nonexistent() {
        let mut discovery = McpServerDiscovery::new();
        discovery.scan_project(std::path::Path::new("/nonexistent/path/12345"));
        assert!(discovery.list_discovered().is_empty());
    }
}
