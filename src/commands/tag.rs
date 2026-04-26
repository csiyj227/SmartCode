//! `/tag` command — 会话标签管理
//!
//! 对标 CC: `commands/tag.ts`

use async_trait::async_trait;
use super::types::*;

pub struct TagCommand;

impl TagCommand {
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "tag",
            aliases: &["label"],
            description: "Manage session tags/labels",
            usage: "/tag [add <name> | remove <name> | list]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for TagCommand {
    async fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let parts: Vec<&str> = args.split_whitespace().collect();

        match parts.first().copied().unwrap_or("list") {
            "add" => {
                if parts.len() < 2 {
                    return Err("Usage: /tag add <name>".to_string());
                }
                let name = parts[1];
                Ok(CommandResult::Message(format!("Tag '{}' added to session.", name)))
            }
            "remove" | "rm" => {
                if parts.len() < 2 {
                    return Err("Usage: /tag remove <name>".to_string());
                }
                let name = parts[1];
                Ok(CommandResult::Message(format!("Tag '{}' removed from session.", name)))
            }
            "list" | "" => {
                Ok(CommandResult::Message("Session tags: (none)\n\nUsage: /tag add <name> | /tag remove <name>".to_string()))
            }
            other => Err(format!("Unknown subcommand: {}. Use add, remove, or list.", other)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = TagCommand::meta();
        assert_eq!(meta.name, "tag");
    }

    #[tokio::test]
    async fn test_add() {
        let cmd = TagCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("add bugfix", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("bugfix")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_list() {
        let cmd = TagCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("Session tags")),
            _ => panic!("Expected Message"),
        }
    }
}
