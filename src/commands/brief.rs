//! `/brief` command -- toggle brief output mode

use async_trait::async_trait;
use super::types::*;

/// Toggle brief output mode for shorter responses.
pub struct BriefCommand;

impl BriefCommand {
    /// Return command metadata.
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "brief",
            aliases: &[],
            description: "Toggle brief output mode",
            usage: "/brief [on|off]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for BriefCommand {
    async fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let args = args.trim().to_lowercase();
        let enabled = match args.as_str() {
            "on" | "true" | "1" | "enable" => true,
            "off" | "false" | "0" | "disable" => false,
            "" => true, // toggle — default to enabling
            _ => return Err(format!("Unknown argument: {}. Use: /brief [on|off]", args)),
        };

        Ok(CommandResult::ModeSwitch {
            mode: "brief".to_string(),
            enabled,
        })
    }
}
