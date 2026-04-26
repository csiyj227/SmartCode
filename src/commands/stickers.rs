//! `/stickers` command — 贴纸/emoji 反应
//!
//! 对标 CC: `commands/stickers.ts`

use async_trait::async_trait;
use super::types::*;

pub struct StickersCommand;

impl StickersCommand {
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "stickers",
            aliases: &["sticker", "emoji"],
            description: "Add sticker/emoji reactions to messages",
            usage: "/stickers [list | <emoji>]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for StickersCommand {
    async fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let arg = args.trim();
        if arg.is_empty() || arg == "list" {
            let mut lines = Vec::new();
            lines.push("Available Stickers".to_string());
            lines.push("==================".to_string());
            lines.push(String::new());
            lines.push("Reactions: thumbsup, thumbsdown, heart, celebrate, think, rocket".to_string());
            lines.push(String::new());
            lines.push("Usage: /stickers <name>  — react to the last message".to_string());
            return Ok(CommandResult::Message(lines.join("\n")));
        }

        let emoji = match arg {
            "thumbsup" | "+1" => "👍",
            "thumbsdown" | "-1" => "👎",
            "heart" | "love" => "❤️",
            "celebrate" | "party" => "🎉",
            "think" | "thinking" => "🤔",
            "rocket" | "ship" => "🚀",
            _ => return Err(format!("Unknown sticker: {}. Use /stickers list.", arg)),
        };

        Ok(CommandResult::Message(format!("Reacted with {}", emoji)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = StickersCommand::meta();
        assert_eq!(meta.name, "stickers");
    }

    #[tokio::test]
    async fn test_list() {
        let cmd = StickersCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("list", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("Available Stickers")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_react() {
        let cmd = StickersCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("rocket", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("Reacted")),
            _ => panic!("Expected Message"),
        }
    }
}
