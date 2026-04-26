//! `/install` command -- check installation status and updates

use async_trait::async_trait;
use super::types::*;

/// Check installation status and available updates.
pub struct InstallCommand;

impl InstallCommand {
    /// Return command metadata.
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "install",
            aliases: &[],
            description: "Check installation status and updates",
            usage: "/install",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for InstallCommand {
    async fn execute(&self, _args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let version = env!("CARGO_PKG_VERSION");
        let os = std::env::consts::OS;
        let arch = std::env::consts::ARCH;

        let mut lines = Vec::new();
        lines.push(format!("SmartCode Installation Status"));
        lines.push(format!("-----------------------------"));
        lines.push(format!("Current version: v{}", version));
        lines.push(format!("Platform: {} ({})", os, arch));
        lines.push(String::new());
        lines.push("To update SmartCode:".to_string());
        lines.push("  cargo install smart-code --force".to_string());
        lines.push(String::new());
        lines.push("Or download the latest release from:".to_string());
        lines.push("  https://github.com/anthropics/smart-code/releases".to_string());

        Ok(CommandResult::Message(lines.join("\n")))
    }
}
