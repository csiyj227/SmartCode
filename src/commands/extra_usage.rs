//! `/extra-usage` command — 额外用量查询
//!
//! 对标 CC: `commands/extraUsage.ts`

use async_trait::async_trait;
use super::types::*;

pub struct ExtraUsageCommand;

impl ExtraUsageCommand {
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "extra-usage",
            aliases: &["extra_usage"],
            description: "View extra API usage details",
            usage: "/extra-usage",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for ExtraUsageCommand {
    async fn execute(&self, _args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let mut lines = Vec::new();
        lines.push("Extra Usage Details".to_string());
        lines.push("===================".to_string());
        lines.push(String::new());
        lines.push("Current billing period: (not available)".to_string());
        lines.push(String::new());
        lines.push("Token usage:".to_string());
        lines.push("  Input tokens:  0".to_string());
        lines.push("  Output tokens: 0".to_string());
        lines.push("  Cache read:    0".to_string());
        lines.push("  Cache write:   0".to_string());
        lines.push(String::new());
        lines.push("Tool calls: 0".to_string());
        lines.push("Sessions:   0".to_string());

        Ok(CommandResult::Message(lines.join("\n")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = ExtraUsageCommand::meta();
        assert_eq!(meta.name, "extra-usage");
    }

    #[tokio::test]
    async fn test_execute() {
        let cmd = ExtraUsageCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("Extra Usage")),
            _ => panic!("Expected Message"),
        }
    }
}
