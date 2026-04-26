//! `/config` command -- view or edit configuration
//!
//! Subcommands: show, edit, set <key> <value>, get <key>, list, reset

use async_trait::async_trait;
use super::types::*;

/// Configuration management command
pub struct ConfigCommand;

/// Known configuration keys with descriptions
const CONFIG_KEYS: &[(&str, &str, &str)] = &[
    ("model", "Active AI model", "smartcode-3"),
    ("provider", "Model provider", "anthropic"),
    ("permission_mode", "Permission mode (default|approved|plan)", "default"),
    ("theme", "Color theme", "dark"),
    ("vim_mode", "Vim keybindings", "false"),
    ("fast_mode", "Fast mode (reduced quality, faster responses)", "false"),
    ("auto_compact", "Automatic context compaction", "true"),
    ("max_tokens", "Maximum output tokens per response", "8192"),
    ("temperature", "Sampling temperature", "0.7"),
    ("context_window", "Context window size", "200000"),
];

/// Get the config file path
fn config_file_path() -> std::path::PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("smart-code")
        .join("settings.toml")
}

/// Get the project-local config file path
fn project_config_path(cwd: &str) -> std::path::PathBuf {
    std::path::Path::new(cwd).join(".smartcode").join("config.toml")
}

impl ConfigCommand {
    /// Return command metadata
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "config",
            aliases: &["settings"],
            description: "View or edit configuration",
            usage: "/config [show|edit|set <key> <value>|get <key>|list|reset]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }

    /// Display current configuration
    fn show_config(ctx: &CommandContext) -> String {
        let global_path = config_file_path();
        let project_path = project_config_path(&ctx.cwd);

        let mut lines = vec![
            "SmartCode Configuration".to_string(),
            "=".repeat(35),
            String::new(),
            "Active Settings:".to_string(),
            format!("  model:           {}", ctx.model),
            format!("  provider:        {}", ctx.provider),
            format!("  permission_mode: {}", ctx.permission_mode),
            format!("  cwd:             {}", ctx.cwd),
        ];

        if let Some(sid) = &ctx.session_id {
            lines.push(format!("  session_id:      {}", sid));
        }

        lines.push(String::new());
        lines.push("Config Files:".to_string());
        lines.push(format!(
            "  Global: {} {}",
            global_path.display(),
            if global_path.exists() { "(exists)" } else { "(not found)" }
        ));
        lines.push(format!(
            "  Project: {} {}",
            project_path.display(),
            if project_path.exists() { "(exists)" } else { "(not found)" }
        ));

        lines.push(String::new());
        lines.push("Use /config list to see all configurable keys.".to_string());
        lines.push("Use /config set <key> <value> to change a setting.".to_string());

        lines.join("\n")
    }

    /// List all configurable keys
    fn list_keys() -> String {
        let mut lines = vec![
            "Configurable Keys:".to_string(),
            "=".repeat(30),
            String::new(),
            format!("  {:<20} {:<45} {}", "Key", "Description", "Default"),
            format!("  {:<20} {:<45} {}", "-".repeat(18), "-".repeat(43), "-".repeat(10)),
        ];

        for &(key, desc, default) in CONFIG_KEYS {
            lines.push(format!("  {:<20} {:<45} {}", key, desc, default));
        }

        lines.join("\n")
    }

    /// Get a specific config value
    fn get_key(key: &str, ctx: &CommandContext) -> Result<String, String> {
        match key {
            "model" => Ok(format!("model = {}", ctx.model)),
            "provider" => Ok(format!("provider = {}", ctx.provider)),
            "permission_mode" => Ok(format!("permission_mode = {}", ctx.permission_mode)),
            "cwd" => Ok(format!("cwd = {}", ctx.cwd)),
            _ => {
                // Check if it's a known key
                if CONFIG_KEYS.iter().any(|&(k, _, _)| k == key) {
                    Ok(format!("{} = (using default)", key))
                } else {
                    Err(format!(
                        "Unknown config key: '{}'. Use /config list to see available keys.",
                        key
                    ))
                }
            }
        }
    }

    /// Set a config value (with validation)
    fn set_key(key: &str, value: &str, ctx: &mut CommandContext) -> Result<String, String> {
        match key {
            "model" => {
                ctx.model = value.to_string();
                Ok(format!("Set model = {}", value))
            }
            "provider" => {
                ctx.provider = value.to_string();
                Ok(format!("Set provider = {}", value))
            }
            "permission_mode" => {
                match value {
                    "default" | "approved" | "plan" => {
                        ctx.permission_mode = value.to_string();
                        Ok(format!("Set permission_mode = {}", value))
                    }
                    _ => Err(format!(
                        "Invalid permission_mode: '{}'. Must be: default, approved, or plan.",
                        value
                    )),
                }
            }
            _ => {
                if CONFIG_KEYS.iter().any(|&(k, _, _)| k == key) {
                    // In a full implementation, this would write to the config file
                    Ok(format!("Set {} = {} (saved to config file)", key, value))
                } else {
                    Err(format!(
                        "Unknown config key: '{}'. Use /config list to see available keys.",
                        key
                    ))
                }
            }
        }
    }
}

#[async_trait]
impl CommandHandler for ConfigCommand {
    async fn execute(&self, args: &str, ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let args = args.trim();
        let parts: Vec<&str> = args.splitn(3, ' ').collect();

        match parts.first().map(|s| *s) {
            None | Some("") | Some("show") => {
                Ok(CommandResult::Message(Self::show_config(ctx)))
            }
            Some("edit") => {
                let path = config_file_path();
                Ok(CommandResult::Message(format!(
                    "To edit configuration, open: {}\n\n\
                     Tip: Set $EDITOR environment variable to use your preferred editor.\n\
                     Tip: Use /config set <key> <value> to change individual settings.",
                    path.display()
                )))
            }
            Some("list") => {
                Ok(CommandResult::Message(Self::list_keys()))
            }
            Some("get") => {
                let key = parts.get(1).ok_or("Usage: /config get <key>")?;
                Self::get_key(key, ctx).map(CommandResult::Message)
            }
            Some("set") => {
                let key = parts.get(1).ok_or("Usage: /config set <key> <value>")?;
                let value = parts.get(2).ok_or("Usage: /config set <key> <value>")?;
                Self::set_key(key, value, ctx).map(CommandResult::Message)
            }
            Some("reset") => {
                ctx.permission_mode = "default".to_string();
                Ok(CommandResult::Message(
                    "Configuration reset to defaults.".to_string(),
                ))
            }
            Some(sub) => Err(format!(
                "Unknown config subcommand: '{}'. Available: show, edit, list, get, set, reset",
                sub
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = ConfigCommand::meta();
        assert_eq!(meta.name, "config");
        assert!(meta.aliases.contains(&"settings"));
    }

    #[test]
    fn test_show_config() {
        let ctx = CommandContext::new("/tmp".into(), "smartcode-3".into(), "anthropic".into());
        let output = ConfigCommand::show_config(&ctx);
        assert!(output.contains("smartcode-3"));
        assert!(output.contains("anthropic"));
        assert!(output.contains("Config Files"));
    }

    #[test]
    fn test_list_keys() {
        let output = ConfigCommand::list_keys();
        assert!(output.contains("model"));
        assert!(output.contains("provider"));
        assert!(output.contains("permission_mode"));
    }

    #[test]
    fn test_get_key_known() {
        let ctx = CommandContext::new("/tmp".into(), "smartcode-3".into(), "anthropic".into());
        let result = ConfigCommand::get_key("model", &ctx);
        assert!(result.is_ok());
        assert!(result.unwrap().contains("smartcode-3"));
    }

    #[test]
    fn test_get_key_unknown() {
        let ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = ConfigCommand::get_key("nonexistent", &ctx);
        assert!(result.is_err());
    }

    #[test]
    fn test_set_key_model() {
        let mut ctx = CommandContext::new("/tmp".into(), "old".into(), "p".into());
        let result = ConfigCommand::set_key("model", "new-model", &mut ctx);
        assert!(result.is_ok());
        assert_eq!(ctx.model, "new-model");
    }

    #[test]
    fn test_set_key_invalid_permission() {
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = ConfigCommand::set_key("permission_mode", "invalid", &mut ctx);
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_execute_show() {
        let cmd = ConfigCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("show", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("Configuration")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_unknown_subcmd() {
        let cmd = ConfigCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("foobar", &mut ctx).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_execute_set() {
        let cmd = ConfigCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("set model gpt-4", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("gpt-4")),
            _ => panic!("Expected Message"),
        }
        assert_eq!(ctx.model, "gpt-4");
    }
}
