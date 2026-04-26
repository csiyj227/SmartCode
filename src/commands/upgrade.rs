//! `/upgrade` command -- show plan upgrade options

use async_trait::async_trait;
use super::types::*;

/// Show plan upgrade options.
pub struct UpgradeCommand;

impl UpgradeCommand {
    /// Return command metadata.
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "upgrade",
            aliases: &[],
            description: "Show plan upgrade options",
            usage: "/upgrade",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for UpgradeCommand {
    async fn execute(&self, _args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let mut lines = Vec::new();
        lines.push("SmartCode Plan Options".to_string());
        lines.push("---------------------".to_string());
        lines.push(String::new());
        lines.push("Free Tier:".to_string());
        lines.push("  - Basic model access".to_string());
        lines.push("  - Limited requests per day".to_string());
        lines.push(String::new());
        lines.push("Pro Tier ($20/month):".to_string());
        lines.push("  - Full model access (Opus, Sonnet, Haiku)".to_string());
        lines.push("  - Higher rate limits".to_string());
        lines.push("  - Priority support".to_string());
        lines.push(String::new());
        lines.push("Enterprise:".to_string());
        lines.push("  - Custom deployment options".to_string());
        lines.push("  - SSO / SAML integration".to_string());
        lines.push("  - Dedicated support".to_string());
        lines.push(String::new());
        lines.push("Upgrade at: https://console.anthropic.com/settings/billing".to_string());

        Ok(CommandResult::Message(lines.join("\n")))
    }
}
