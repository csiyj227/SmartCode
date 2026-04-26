use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Configuration for a single MCP server.
#[derive(Debug, Clone)]
pub struct McpServerConfig {
    /// Server identifier.
    pub name: String,
    /// Command to launch the server process.
    pub command: String,
    /// Arguments passed to the command.
    pub args: Vec<String>,
    /// Environment variables set for the server process.
    pub env: HashMap<String, String>,
    /// Working directory for the server process. `None` inherits the parent.
    pub cwd: Option<PathBuf>,
    /// Whether the server should be started automatically on session init.
    pub auto_start: bool,
    /// Maximum connection retry attempts before giving up.
    pub max_retries: u32,
}

impl McpServerConfig {
    pub fn new(name: impl Into<String>, command: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            command: command.into(),
            args: Vec::new(),
            env: HashMap::new(),
            cwd: None,
            auto_start: true,
            max_retries: 3,
        }
    }

    pub fn with_args(mut self, args: Vec<String>) -> Self {
        self.args = args;
        self
    }

    pub fn with_env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.insert(key.into(), value.into());
        self
    }

    pub fn with_cwd(mut self, cwd: impl Into<PathBuf>) -> Self {
        self.cwd = Some(cwd.into());
        self
    }

    pub fn with_auto_start(mut self, auto_start: bool) -> Self {
        self.auto_start = auto_start;
        self
    }

    pub fn with_max_retries(mut self, max_retries: u32) -> Self {
        self.max_retries = max_retries;
        self
    }
}

/// Configuration scope — project-level takes precedence over global.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigScope {
    Global,
    Project,
}

impl std::fmt::Display for ConfigScope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Global => write!(f, "global"),
            Self::Project => write!(f, "project"),
        }
    }
}

/// Manages loading, saving, and merging of MCP server configurations.
#[derive(Debug)]
pub struct McpConfigManager {
    /// Global config directory (e.g. ~/.smartcode/).
    global_dir: PathBuf,
    /// Project config directory (e.g. .smartcode/ in project root).
    project_dir: Option<PathBuf>,
    /// Loaded configs keyed by server name.
    configs: HashMap<String, McpServerConfig>,
    /// Tracks where each config was loaded from.
    origins: HashMap<String, ConfigScope>,
}

impl McpConfigManager {
    /// Create a new config manager.
    pub fn new(global_dir: impl Into<PathBuf>, project_dir: Option<PathBuf>) -> Self {
        Self {
            global_dir: global_dir.into(),
            project_dir,
            configs: HashMap::new(),
            origins: HashMap::new(),
        }
    }

    /// Load a single server config by name.
    ///
    /// Project-level config takes precedence over global config when both exist.
    pub fn load_config(&mut self, server_name: &str) -> Option<&McpServerConfig> {
        // Check project first.
        if let Some(ref proj) = self.project_dir {
            let path = proj.join(format!("{}.json", server_name));
            if path.exists() {
                if let Some(cfg) = Self::read_config_file(&path, server_name) {
                    self.configs.insert(server_name.to_string(), cfg);
                    self.origins
                        .insert(server_name.to_string(), ConfigScope::Project);
                    return self.configs.get(server_name);
                }
            }
        }

        // Fall back to global.
        let path = self.global_dir.join(format!("{}.json", server_name));
        if path.exists() {
            if let Some(cfg) = Self::read_config_file(&path, server_name) {
                self.configs.insert(server_name.to_string(), cfg);
                self.origins
                    .insert(server_name.to_string(), ConfigScope::Global);
                return self.configs.get(server_name);
            }
        }

        None
    }

    /// Persist a config to disk in the given scope.
    pub fn save_config(
        &self,
        config: &McpServerConfig,
        scope: ConfigScope,
    ) -> Result<PathBuf, String> {
        let dir = match scope {
            ConfigScope::Global => &self.global_dir,
            ConfigScope::Project => self
                .project_dir
                .as_ref()
                .ok_or_else(|| "No project directory configured".to_string())?,
        };
        let path = dir.join(format!("{}.json", config.name));
        // In a real implementation this would serialize to JSON and write.
        // We return the path for the caller to confirm.
        Ok(path)
    }

    /// Merge multiple configs, with later entries overriding earlier ones by server name.
    pub fn merge_configs(&mut self, configs: Vec<McpServerConfig>, scope: ConfigScope) {
        for cfg in configs {
            let name = cfg.name.clone();
            // Project scope always overrides global; same scope overwrites.
            let dominated = match (self.origins.get(&name), scope) {
                (Some(ConfigScope::Project), ConfigScope::Global) => true,
                _ => false,
            };
            if !dominated {
                self.configs.insert(name.clone(), cfg);
                self.origins.insert(name, scope);
            }
        }
    }

    /// Return all currently loaded configs.
    pub fn all_configs(&self) -> Vec<&McpServerConfig> {
        self.configs.values().collect()
    }

    /// Return configs that have `auto_start` enabled.
    pub fn auto_start_configs(&self) -> Vec<&McpServerConfig> {
        self.configs.values().filter(|c| c.auto_start).collect()
    }

    /// Return the scope from which a server config was loaded.
    pub fn config_scope(&self, server_name: &str) -> Option<ConfigScope> {
        self.origins.get(server_name).copied()
    }

    /// Directly insert a config (useful for tests and programmatic setup).
    pub fn insert(&mut self, config: McpServerConfig, scope: ConfigScope) {
        let name = config.name.clone();
        self.configs.insert(name.clone(), config);
        self.origins.insert(name, scope);
    }

    // -- private helpers --

    fn read_config_file(_path: &Path, _server_name: &str) -> Option<McpServerConfig> {
        // Stub: in production this would read + deserialize JSON.
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_config(name: &str) -> McpServerConfig {
        McpServerConfig::new(name, "npx")
            .with_args(vec!["-y".into(), format!("@mcp/{}", name)])
            .with_max_retries(5)
    }

    #[test]
    fn test_server_config_defaults() {
        let cfg = McpServerConfig::new("fs", "node");
        assert_eq!(cfg.name, "fs");
        assert_eq!(cfg.command, "node");
        assert!(cfg.args.is_empty());
        assert!(cfg.env.is_empty());
        assert!(cfg.cwd.is_none());
        assert!(cfg.auto_start);
        assert_eq!(cfg.max_retries, 3);
    }

    #[test]
    fn test_server_config_builder() {
        let cfg = McpServerConfig::new("db", "python")
            .with_args(vec!["serve.py".into()])
            .with_env("DB_HOST", "localhost")
            .with_cwd("/opt/mcp")
            .with_auto_start(false)
            .with_max_retries(10);

        assert_eq!(cfg.command, "python");
        assert_eq!(cfg.args, vec!["serve.py"]);
        assert_eq!(cfg.env.get("DB_HOST").unwrap(), "localhost");
        assert_eq!(cfg.cwd.unwrap(), PathBuf::from("/opt/mcp"));
        assert!(!cfg.auto_start);
        assert_eq!(cfg.max_retries, 10);
    }

    #[test]
    fn test_merge_project_overrides_global() {
        let mut mgr = McpConfigManager::new("/global", Some(PathBuf::from("/project")));

        let global = McpServerConfig::new("fs", "node").with_max_retries(1);
        mgr.insert(global, ConfigScope::Global);

        let project = McpServerConfig::new("fs", "bun").with_max_retries(7);
        mgr.merge_configs(vec![project], ConfigScope::Project);

        let cfg = mgr.configs.get("fs").unwrap();
        assert_eq!(cfg.command, "bun");
        assert_eq!(cfg.max_retries, 7);
    }

    #[test]
    fn test_merge_global_does_not_override_project() {
        let mut mgr = McpConfigManager::new("/global", Some(PathBuf::from("/project")));

        let project = McpServerConfig::new("fs", "bun");
        mgr.insert(project, ConfigScope::Project);

        let global = McpServerConfig::new("fs", "node");
        mgr.merge_configs(vec![global], ConfigScope::Global);

        let cfg = mgr.configs.get("fs").unwrap();
        // Project config should survive.
        assert_eq!(cfg.command, "bun");
    }

    #[test]
    fn test_auto_start_filter() {
        let mut mgr = McpConfigManager::new("/g", None);
        mgr.insert(sample_config("a"), ConfigScope::Global);
        mgr.insert(
            McpServerConfig::new("b", "echo").with_auto_start(false),
            ConfigScope::Global,
        );

        let auto = mgr.auto_start_configs();
        assert_eq!(auto.len(), 1);
        assert_eq!(auto[0].name, "a");
    }

    #[test]
    fn test_config_scope_tracking() {
        let mut mgr = McpConfigManager::new("/g", Some(PathBuf::from("/p")));
        mgr.insert(sample_config("x"), ConfigScope::Global);
        mgr.insert(sample_config("y"), ConfigScope::Project);

        assert_eq!(mgr.config_scope("x"), Some(ConfigScope::Global));
        assert_eq!(mgr.config_scope("y"), Some(ConfigScope::Project));
        assert_eq!(mgr.config_scope("z"), None);
    }

    #[test]
    fn test_all_configs() {
        let mut mgr = McpConfigManager::new("/g", None);
        mgr.insert(sample_config("a"), ConfigScope::Global);
        mgr.insert(sample_config("b"), ConfigScope::Global);
        assert_eq!(mgr.all_configs().len(), 2);
    }

    #[test]
    fn test_save_config_no_project_dir() {
        let mgr = McpConfigManager::new("/g", None);
        let cfg = sample_config("x");
        let result = mgr.save_config(&cfg, ConfigScope::Project);
        assert!(result.is_err());
    }

    #[test]
    fn test_save_config_returns_path() {
        let mgr = McpConfigManager::new("/g", Some(PathBuf::from("/p")));
        let cfg = sample_config("fs");
        let path = mgr.save_config(&cfg, ConfigScope::Project).unwrap();
        assert_eq!(path, PathBuf::from("/p/fs.json"));

        let path = mgr.save_config(&cfg, ConfigScope::Global).unwrap();
        assert_eq!(path, PathBuf::from("/g/fs.json"));
    }

    #[test]
    fn test_config_scope_display() {
        assert_eq!(ConfigScope::Global.to_string(), "global");
        assert_eq!(ConfigScope::Project.to_string(), "project");
    }
}
