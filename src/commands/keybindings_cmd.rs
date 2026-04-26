//! `/keybindings` command -- manage keybinding configuration

use async_trait::async_trait;
use super::types::*;

/// Default keybindings template.
const DEFAULT_KEYBINDINGS: &str = r#"{
  "bindings": [
    { "key": "Ctrl+C", "action": "interrupt" },
    { "key": "Ctrl+D", "action": "exit" },
    { "key": "Ctrl+L", "action": "clear" },
    { "key": "Ctrl+R", "action": "search_history" },
    { "key": "Tab", "action": "autocomplete" },
    { "key": "Up", "action": "history_prev" },
    { "key": "Down", "action": "history_next" }
  ]
}
"#;

/// Manage keybinding configuration.
pub struct KeybindingsCommand;

impl KeybindingsCommand {
    /// Return command metadata.
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "keybindings",
            aliases: &["keys"],
            description: "View or edit keybinding configuration",
            usage: "/keybindings",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for KeybindingsCommand {
    async fn execute(&self, _args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let home = std::env::var("HOME").unwrap_or_else(|_| "~".to_string());
        let config_dir = format!("{}/.smartcode", home);
        let keybindings_path = format!("{}/keybindings.json", config_dir);

        let path = std::path::Path::new(&keybindings_path);
        if path.exists() {
            // Display current bindings
            let content = std::fs::read_to_string(path)
                .map_err(|e| format!("Failed to read keybindings: {}", e))?;
            Ok(CommandResult::Message(format!(
                "Current keybindings ({}):\n\n{}",
                keybindings_path, content
            )))
        } else {
            // Create default template
            let dir = std::path::Path::new(&config_dir);
            if !dir.exists() {
                std::fs::create_dir_all(dir)
                    .map_err(|e| format!("Failed to create config directory: {}", e))?;
            }
            std::fs::write(path, DEFAULT_KEYBINDINGS)
                .map_err(|e| format!("Failed to write keybindings: {}", e))?;
            Ok(CommandResult::Message(format!(
                "Created default keybindings at: {}\nEdit the file to customize your key mappings.",
                keybindings_path
            )))
        }
    }
}
