//! Load plugin commands
//!
//! Loads slash commands from a plugin's manifest and creates command handlers
//! that expand prompt templates.

use std::path::Path;
use async_trait::async_trait;
use anyhow::Result;

use super::loader::PluginManifest;
use crate::commands::types::{CommandHandler, CommandResult, CommandContext};

/// Load slash commands from a plugin's manifest.
///
/// Each command defined in the manifest's `hooks` field with a "command:" prefix
/// is loaded as a PluginCommandHandler. In the future, this should read from
/// a dedicated `commands` field in the manifest.
pub fn load_plugin_commands(
    _plugin_path: &Path,
    manifest: &PluginManifest,
) -> Result<Vec<PluginCommandDef>> {
    let mut commands = Vec::new();

    // Currently, plugin commands are defined implicitly through hooks.
    // A full manifest would have a `commands` array:
    // [[commands]]
    // name = "lint"
    // description = "Run linter on files"
    // prompt_template = "Please lint the following: {{args}}"
    //
    // For now, we create a default command for the plugin itself.
    if !manifest.name.is_empty() {
        commands.push(PluginCommandDef {
            name: manifest.name.clone(),
            description: manifest.description.clone(),
            prompt_template: format!(
                "Use the {} plugin to process the following: {{{{args}}}}",
                manifest.name
            ),
            plugin_name: manifest.name.clone(),
        });
    }

    Ok(commands)
}

/// Definition of a command loaded from a plugin.
#[derive(Debug, Clone)]
pub struct PluginCommandDef {
    /// Command name (used as /command).
    pub name: String,
    /// Human-readable description.
    pub description: String,
    /// Prompt template with `{{args}}` placeholder.
    pub prompt_template: String,
    /// Name of the plugin this command belongs to.
    pub plugin_name: String,
}

/// A command handler loaded from a plugin.
pub struct PluginCommandHandler {
    /// Command name.
    pub name: String,
    /// Description.
    pub description: String,
    /// Prompt template with `{{args}}` placeholder.
    pub prompt_template: String,
    /// The plugin that owns this command.
    pub plugin_name: String,
}

impl PluginCommandHandler {
    /// Create from a definition.
    pub fn from_def(def: &PluginCommandDef) -> Self {
        Self {
            name: def.name.clone(),
            description: def.description.clone(),
            prompt_template: def.prompt_template.clone(),
            plugin_name: def.plugin_name.clone(),
        }
    }
}

#[async_trait]
impl CommandHandler for PluginCommandHandler {
    async fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let prompt = self.prompt_template.replace("{{args}}", args);
        Ok(CommandResult::Prompt(prompt))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use crate::plugins::loader::PluginManifest;

    fn test_manifest() -> PluginManifest {
        PluginManifest {
            name: "test-linter".into(),
            version: "1.0.0".into(),
            description: "A test linter plugin".into(),
            entry_point: "plugin.wasm".into(),
            permissions: vec![],
            author: "Test".into(),
            license: "MIT".into(),
            min_host_version: None,
            tools: vec![],
            hooks: vec![],
            protocol: "wasm".into(),
            command: None,
            command_args: vec![],
        }
    }

    #[test]
    fn test_load_plugin_commands() {
        let manifest = test_manifest();
        let path = PathBuf::from("/tmp/test-plugin");
        let commands = load_plugin_commands(&path, &manifest).unwrap();
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0].name, "test-linter");
        assert!(commands[0].prompt_template.contains("{{args}}"));
    }

    #[test]
    fn test_plugin_command_handler_from_def() {
        let def = PluginCommandDef {
            name: "lint".into(),
            description: "Run linter".into(),
            prompt_template: "Lint this: {{args}}".into(),
            plugin_name: "my-linter".into(),
        };
        let handler = PluginCommandHandler::from_def(&def);
        assert_eq!(handler.name, "lint");
        assert_eq!(handler.plugin_name, "my-linter");
    }

    #[tokio::test]
    async fn test_plugin_command_execute() {
        let handler = PluginCommandHandler {
            name: "lint".into(),
            description: "Run linter".into(),
            prompt_template: "Please lint: {{args}}".into(),
            plugin_name: "linter".into(),
        };
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = handler.execute("src/main.rs", &mut ctx).await.unwrap();
        match result {
            CommandResult::Prompt(prompt) => {
                assert_eq!(prompt, "Please lint: src/main.rs");
            }
            _ => panic!("Expected Prompt result"),
        }
    }
}
