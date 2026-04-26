//! `/rename` command -- rename the current session

use async_trait::async_trait;
use super::types::*;

/// Rename the current session.
pub struct RenameCommand;

impl RenameCommand {
    /// Return command metadata.
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "rename",
            aliases: &[],
            description: "Rename the current session",
            usage: "/rename [name]",
            command_type: CommandType::Prompt,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for RenameCommand {
    async fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let args = args.trim();
        if args.is_empty() {
            // No args: ask LLM to generate a name
            Ok(CommandResult::Prompt(
                "Generate a 2-4 word kebab-case session name summarizing this conversation. \
                 Reply with only the name, nothing else."
                    .to_string(),
            ))
        } else {
            // Validate kebab-case-ish name
            let name = args.to_lowercase().replace(' ', "-");
            Ok(CommandResult::Message(format!(
                "Session renamed to: {}",
                name
            )))
        }
    }
}
