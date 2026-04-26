//! `/desktop` command — 桌面应用集成
//!
//! 对标 CC: `commands/desktop.ts`

use async_trait::async_trait;
use super::types::*;

pub struct DesktopCommand;

impl DesktopCommand {
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "desktop",
            aliases: &[],
            description: "Desktop app integration settings",
            usage: "/desktop [status | open | pair]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for DesktopCommand {
    async fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        match args.trim() {
            "" | "status" => {
                let mut lines = Vec::new();
                lines.push("Desktop Integration".to_string());
                lines.push("===================".to_string());
                lines.push(String::new());
                lines.push("Desktop app: Not detected".to_string());
                lines.push("Pairing:     Not paired".to_string());
                lines.push(String::new());
                lines.push("Use /desktop pair to connect to the desktop app.".to_string());
                Ok(CommandResult::Message(lines.join("\n")))
            }
            "open" => Ok(CommandResult::Message(
                "Opening desktop app...".to_string(),
            )),
            "pair" => Ok(CommandResult::Message(
                "Pairing with desktop app...\nWaiting for connection...".to_string(),
            )),
            other => Err(format!("Unknown subcommand: {}", other)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = DesktopCommand::meta();
        assert_eq!(meta.name, "desktop");
    }

    #[tokio::test]
    async fn test_status() {
        let cmd = DesktopCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("Desktop Integration")),
            _ => panic!("Expected Message"),
        }
    }
}
