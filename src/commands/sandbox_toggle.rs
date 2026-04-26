//! `/sandbox` command -- toggle command sandboxing

use async_trait::async_trait;
use super::types::*;

/// Toggle command sandboxing on/off.
pub struct SandboxToggleCommand;

impl SandboxToggleCommand {
    /// Return command metadata.
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "sandbox",
            aliases: &[],
            description: "Toggle command sandboxing",
            usage: "/sandbox [on|off]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for SandboxToggleCommand {
    async fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let args = args.trim().to_lowercase();
        let enabled = match args.as_str() {
            "on" | "true" | "1" | "enable" => true,
            "off" | "false" | "0" | "disable" => false,
            "" => true, // default to enabling
            _ => return Err(format!("Unknown argument: {}. Use: /sandbox [on|off]", args)),
        };

        let state = if enabled { "enabled" } else { "disabled" };
        let description = if enabled {
            "Bash commands will run in a restricted sandbox environment."
        } else {
            "Bash commands will run without sandbox restrictions."
        };

        Ok(CommandResult::Message(format!(
            "Sandbox mode: {}\n{}",
            state, description
        )))
    }
}
