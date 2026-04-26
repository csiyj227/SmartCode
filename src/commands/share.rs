//! `/share` command — 分享会话
//!
//! 对标 CC: `commands/share.ts`

use async_trait::async_trait;
use super::types::*;

pub struct ShareCommand;

impl ShareCommand {
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "share",
            aliases: &[],
            description: "Share current session",
            usage: "/share [public | team | link]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for ShareCommand {
    async fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        match args.trim() {
            "" | "link" => Ok(CommandResult::Message(
                "Generating share link...\n\nShare link: (sharing not available in offline mode)".to_string(),
            )),
            "public" => Ok(CommandResult::Message(
                "Creating public share...\n\nWarning: Public shares are visible to anyone with the link.".to_string(),
            )),
            "team" => Ok(CommandResult::Message(
                "Sharing with team...\n\nTeam sharing requires a team account.".to_string(),
            )),
            other => Err(format!("Unknown share type: {}. Use link, public, or team.", other)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = ShareCommand::meta();
        assert_eq!(meta.name, "share");
    }

    #[tokio::test]
    async fn test_link() {
        let cmd = ShareCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("share link")),
            _ => panic!("Expected Message"),
        }
    }
}
