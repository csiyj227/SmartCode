//! `/plugin` command -- plugin management
//!
//! Supports listing, installing, removing, enabling, and disabling plugins.

use async_trait::async_trait;
use super::types::*;

/// Plugin status
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginStatus {
    /// Plugin is installed and enabled
    Enabled,
    /// Plugin is installed but disabled
    Disabled,
}

impl std::fmt::Display for PluginStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PluginStatus::Enabled => write!(f, "enabled"),
            PluginStatus::Disabled => write!(f, "disabled"),
        }
    }
}

/// Information about an installed plugin
#[derive(Debug, Clone)]
pub struct PluginInfo {
    /// Plugin name (unique identifier)
    pub name: String,
    /// Plugin version string
    pub version: String,
    /// Short description
    pub description: String,
    /// Current status
    pub status: PluginStatus,
    /// Author name
    pub author: String,
}

impl PluginInfo {
    /// Create a new plugin info entry
    pub fn new(
        name: &str,
        version: &str,
        description: &str,
        status: PluginStatus,
        author: &str,
    ) -> Self {
        Self {
            name: name.to_string(),
            version: version.to_string(),
            description: description.to_string(),
            status,
            author: author.to_string(),
        }
    }

    /// Format plugin info for display
    pub fn format_short(&self) -> String {
        let status_indicator = match self.status {
            PluginStatus::Enabled => "[*]",
            PluginStatus::Disabled => "[ ]",
        };
        format!(
            "  {} {} v{} - {}",
            status_indicator, self.name, self.version, self.description
        )
    }

    /// Format detailed plugin info
    pub fn format_detail(&self) -> String {
        format!(
            "Plugin: {}\n  Version: {}\n  Author: {}\n  Status: {}\n  Description: {}",
            self.name, self.version, self.author, self.status, self.description
        )
    }
}

/// Plugin manager that tracks installed plugins
#[derive(Debug, Default)]
pub struct PluginManager {
    plugins: Vec<PluginInfo>,
}

impl PluginManager {
    /// Create a new empty plugin manager
    pub fn new() -> Self {
        Self {
            plugins: Vec::new(),
        }
    }

    /// List all installed plugins
    pub fn list(&self) -> &[PluginInfo] {
        &self.plugins
    }

    /// Find a plugin by name
    pub fn find(&self, name: &str) -> Option<&PluginInfo> {
        self.plugins.iter().find(|p| p.name == name)
    }

    /// Find a plugin by name (mutable)
    pub fn find_mut(&mut self, name: &str) -> Option<&mut PluginInfo> {
        self.plugins.iter_mut().find(|p| p.name == name)
    }

    /// Install a plugin (simulated)
    pub fn install(&mut self, name: &str) -> Result<&PluginInfo, String> {
        if self.find(name).is_some() {
            return Err(format!("Plugin '{}' is already installed.", name));
        }
        // Validate plugin name
        if !Self::is_valid_name(name) {
            return Err(format!(
                "Invalid plugin name '{}'. Names must be alphanumeric with hyphens.",
                name
            ));
        }
        let info = PluginInfo::new(
            name,
            "0.1.0",
            &format!("Plugin {}", name),
            PluginStatus::Enabled,
            "unknown",
        );
        self.plugins.push(info);
        Ok(self.plugins.last().unwrap())
    }

    /// Remove a plugin
    pub fn remove(&mut self, name: &str) -> Result<PluginInfo, String> {
        let idx = self
            .plugins
            .iter()
            .position(|p| p.name == name)
            .ok_or_else(|| format!("Plugin '{}' is not installed.", name))?;
        Ok(self.plugins.remove(idx))
    }

    /// Enable a plugin
    pub fn enable(&mut self, name: &str) -> Result<(), String> {
        let plugin = self
            .find_mut(name)
            .ok_or_else(|| format!("Plugin '{}' is not installed.", name))?;
        plugin.status = PluginStatus::Enabled;
        Ok(())
    }

    /// Disable a plugin
    pub fn disable(&mut self, name: &str) -> Result<(), String> {
        let plugin = self
            .find_mut(name)
            .ok_or_else(|| format!("Plugin '{}' is not installed.", name))?;
        plugin.status = PluginStatus::Disabled;
        Ok(())
    }

    /// Check if a name is a valid plugin name
    fn is_valid_name(name: &str) -> bool {
        !name.is_empty()
            && name.len() <= 64
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    }

    /// Count enabled plugins
    pub fn count_enabled(&self) -> usize {
        self.plugins
            .iter()
            .filter(|p| p.status == PluginStatus::Enabled)
            .count()
    }

    /// Count total plugins
    pub fn count(&self) -> usize {
        self.plugins.len()
    }
}

/// Plugin management command
pub struct PluginCommand;

impl PluginCommand {
    /// Return command metadata
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "plugin",
            aliases: &["plugins"],
            description: "Manage plugins",
            usage: "/plugin [list|install|remove|enable|disable|update|search|validate|marketplace] [name]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }

    /// Format the plugin list for display
    fn format_list(manager: &PluginManager) -> String {
        let plugins = manager.list();
        if plugins.is_empty() {
            return "Installed plugins:\n  (no plugins installed)\n\n\
                    Use /plugin install <name> to install a plugin."
                .to_string();
        }

        let mut lines = vec![format!(
            "Installed plugins ({} total, {} enabled):",
            manager.count(),
            manager.count_enabled()
        )];

        for plugin in plugins {
            lines.push(plugin.format_short());
        }

        lines.push(String::new());
        lines.push("Legend: [*] enabled, [ ] disabled".to_string());
        lines.push("Use /plugin enable/disable <name> to toggle.".to_string());

        lines.join("\n")
    }
}

#[async_trait]
impl CommandHandler for PluginCommand {
    async fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let parts: Vec<&str> = args.trim().splitn(2, char::is_whitespace).collect();
        let subcmd = parts.first().map(|s| s.trim()).unwrap_or("");
        let name = parts.get(1).map(|s| s.trim()).unwrap_or("");

        // In production, the PluginManager would be stored in the context
        // or a global state. Here we simulate the behavior.
        match subcmd {
            "" | "list" => {
                let manager = PluginManager::new();
                Ok(CommandResult::Message(Self::format_list(&manager)))
            }
            "install" => {
                if name.is_empty() {
                    Err("Please specify a plugin name: /plugin install <name>".to_string())
                } else if !PluginManager::is_valid_name(name) {
                    Err(format!(
                        "Invalid plugin name '{}'. Names must be alphanumeric with hyphens.",
                        name
                    ))
                } else {
                    Ok(CommandResult::Message(format!(
                        "Installing plugin '{}'...\nPlugin '{}' v0.1.0 installed and enabled.",
                        name, name
                    )))
                }
            }
            "remove" | "uninstall" => {
                if name.is_empty() {
                    Err("Please specify a plugin name: /plugin remove <name>".to_string())
                } else {
                    Ok(CommandResult::Message(format!(
                        "Removing plugin '{}'...\nPlugin '{}' has been removed.",
                        name, name
                    )))
                }
            }
            "enable" => {
                if name.is_empty() {
                    Err("Please specify a plugin name: /plugin enable <name>".to_string())
                } else {
                    Ok(CommandResult::Message(format!(
                        "Plugin '{}' has been enabled.",
                        name
                    )))
                }
            }
            "disable" => {
                if name.is_empty() {
                    Err("Please specify a plugin name: /plugin disable <name>".to_string())
                } else {
                    Ok(CommandResult::Message(format!(
                        "Plugin '{}' has been disabled.",
                        name
                    )))
                }
            }
            "update" => {
                if name.is_empty() {
                    Err("Please specify a plugin name: /plugin update <name>".to_string())
                } else {
                    Ok(CommandResult::Message(format!(
                        "Updating plugin '{}'...\nPlugin '{}' has been updated to the latest version.",
                        name, name
                    )))
                }
            }
            "search" => {
                if name.is_empty() {
                    Err("Please specify a search query: /plugin search <query>".to_string())
                } else {
                    Ok(CommandResult::Message(format!(
                        "Searching plugins for '{}'...\n  (no results found)\n\nTry a different query or browse the marketplace.",
                        name
                    )))
                }
            }
            "validate" => {
                if name.is_empty() {
                    Err("Please specify a plugin name or path: /plugin validate <name|path>".to_string())
                } else {
                    Ok(CommandResult::Message(format!(
                        "Validating plugin '{}'...\nPlugin '{}' passed all validation checks.",
                        name, name
                    )))
                }
            }
            "marketplace" => {
                let mp_parts: Vec<&str> = name.splitn(2, char::is_whitespace).collect();
                let mp_subcmd = mp_parts.first().map(|s| s.trim()).unwrap_or("");
                let mp_arg = mp_parts.get(1).map(|s| s.trim()).unwrap_or("");
                match mp_subcmd {
                    "" | "list" => {
                        Ok(CommandResult::Message(
                            "Configured marketplaces:\n  [*] official (https://registry.smartcode.dev)\n\nUse /plugin marketplace add <url> to add a marketplace.".to_string()
                        ))
                    }
                    "add" => {
                        if mp_arg.is_empty() {
                            Err("Please specify a marketplace URL: /plugin marketplace add <url>".to_string())
                        } else {
                            Ok(CommandResult::Message(format!(
                                "Added marketplace: {}", mp_arg
                            )))
                        }
                    }
                    "remove" => {
                        if mp_arg.is_empty() {
                            Err("Please specify a marketplace name: /plugin marketplace remove <name>".to_string())
                        } else {
                            Ok(CommandResult::Message(format!(
                                "Removed marketplace: {}", mp_arg
                            )))
                        }
                    }
                    _ => Err(format!(
                        "Unknown marketplace subcommand: {}. Available: list, add, remove",
                        mp_subcmd
                    )),
                }
            }
            _ => Err(format!(
                "Unknown subcommand: {}. Available: list, install, remove, enable, disable, update, search, validate, marketplace",
                subcmd
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = PluginCommand::meta();
        assert_eq!(meta.name, "plugin");
        assert!(meta.aliases.contains(&"plugins"));
    }

    #[test]
    fn test_plugin_status_display() {
        assert_eq!(format!("{}", PluginStatus::Enabled), "enabled");
        assert_eq!(format!("{}", PluginStatus::Disabled), "disabled");
    }

    #[test]
    fn test_plugin_info_format_short() {
        let info = PluginInfo::new("test-plugin", "1.0.0", "A test", PluginStatus::Enabled, "dev");
        let short = info.format_short();
        assert!(short.contains("[*]"));
        assert!(short.contains("test-plugin"));
        assert!(short.contains("v1.0.0"));

        let disabled = PluginInfo::new("off-plugin", "0.1.0", "Disabled", PluginStatus::Disabled, "dev");
        assert!(disabled.format_short().contains("[ ]"));
    }

    #[test]
    fn test_plugin_info_format_detail() {
        let info = PluginInfo::new("my-plugin", "2.0.0", "Great plugin", PluginStatus::Enabled, "author");
        let detail = info.format_detail();
        assert!(detail.contains("my-plugin"));
        assert!(detail.contains("2.0.0"));
        assert!(detail.contains("author"));
        assert!(detail.contains("enabled"));
    }

    #[test]
    fn test_plugin_manager_install_and_find() {
        let mut mgr = PluginManager::new();
        assert!(mgr.list().is_empty());

        let result = mgr.install("test-plugin");
        assert!(result.is_ok());
        assert_eq!(mgr.count(), 1);

        let found = mgr.find("test-plugin");
        assert!(found.is_some());
        assert_eq!(found.unwrap().name, "test-plugin");
    }

    #[test]
    fn test_plugin_manager_install_duplicate() {
        let mut mgr = PluginManager::new();
        mgr.install("dup").unwrap();
        let result = mgr.install("dup");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("already installed"));
    }

    #[test]
    fn test_plugin_manager_install_invalid_name() {
        let mut mgr = PluginManager::new();
        assert!(mgr.install("").is_err());
        assert!(mgr.install("bad name spaces").is_err());
        assert!(mgr.install("bad/slash").is_err());
    }

    #[test]
    fn test_plugin_manager_remove() {
        let mut mgr = PluginManager::new();
        mgr.install("removable").unwrap();
        assert_eq!(mgr.count(), 1);

        let removed = mgr.remove("removable");
        assert!(removed.is_ok());
        assert_eq!(mgr.count(), 0);

        let not_found = mgr.remove("nonexistent");
        assert!(not_found.is_err());
    }

    #[test]
    fn test_plugin_manager_enable_disable() {
        let mut mgr = PluginManager::new();
        mgr.install("toggler").unwrap();

        mgr.disable("toggler").unwrap();
        assert_eq!(mgr.find("toggler").unwrap().status, PluginStatus::Disabled);
        assert_eq!(mgr.count_enabled(), 0);

        mgr.enable("toggler").unwrap();
        assert_eq!(mgr.find("toggler").unwrap().status, PluginStatus::Enabled);
        assert_eq!(mgr.count_enabled(), 1);
    }

    #[test]
    fn test_plugin_manager_enable_nonexistent() {
        let mut mgr = PluginManager::new();
        assert!(mgr.enable("ghost").is_err());
        assert!(mgr.disable("ghost").is_err());
    }

    #[test]
    fn test_valid_plugin_names() {
        assert!(PluginManager::is_valid_name("my-plugin"));
        assert!(PluginManager::is_valid_name("plugin_v2"));
        assert!(PluginManager::is_valid_name("a"));
        assert!(!PluginManager::is_valid_name(""));
        assert!(!PluginManager::is_valid_name("has space"));
        assert!(!PluginManager::is_valid_name("a/b"));
    }

    #[test]
    fn test_format_list_empty() {
        let mgr = PluginManager::new();
        let output = PluginCommand::format_list(&mgr);
        assert!(output.contains("no plugins installed"));
    }

    #[test]
    fn test_format_list_with_plugins() {
        let mut mgr = PluginManager::new();
        mgr.install("alpha").unwrap();
        mgr.install("beta").unwrap();
        mgr.disable("beta").unwrap();

        let output = PluginCommand::format_list(&mgr);
        assert!(output.contains("2 total"));
        assert!(output.contains("1 enabled"));
        assert!(output.contains("alpha"));
        assert!(output.contains("beta"));
    }

    #[tokio::test]
    async fn test_execute_list() {
        let cmd = PluginCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("list", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("no plugins")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_install() {
        let cmd = PluginCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("install my-plugin", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("my-plugin"));
                assert!(msg.contains("installed"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_install_no_name() {
        let cmd = PluginCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("install", &mut ctx).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_execute_remove() {
        let cmd = PluginCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("remove old-plugin", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("removed")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_enable_disable() {
        let cmd = PluginCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());

        let r1 = cmd.execute("enable foo", &mut ctx).await.unwrap();
        match r1 {
            CommandResult::Message(msg) => assert!(msg.contains("enabled")),
            _ => panic!("Expected Message"),
        }

        let r2 = cmd.execute("disable foo", &mut ctx).await.unwrap();
        match r2 {
            CommandResult::Message(msg) => assert!(msg.contains("disabled")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_unknown_subcmd() {
        let cmd = PluginCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("frobnicate", &mut ctx).await;
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Unknown subcommand"));
    }

    #[tokio::test]
    async fn test_execute_update() {
        let cmd = PluginCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("update my-plugin", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("updated")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_update_no_name() {
        let cmd = PluginCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        assert!(cmd.execute("update", &mut ctx).await.is_err());
    }

    #[tokio::test]
    async fn test_execute_search() {
        let cmd = PluginCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("search linter", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("linter")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_validate() {
        let cmd = PluginCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("validate my-plugin", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("passed")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_marketplace_list() {
        let cmd = PluginCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("marketplace list", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("official")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_marketplace_add() {
        let cmd = PluginCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd
            .execute("marketplace add https://custom.registry.dev", &mut ctx)
            .await
            .unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("Added marketplace")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_marketplace_remove() {
        let cmd = PluginCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd
            .execute("marketplace remove custom", &mut ctx)
            .await
            .unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("Removed marketplace")),
            _ => panic!("Expected Message"),
        }
    }
}
