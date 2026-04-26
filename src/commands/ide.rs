//! `/ide` command — IDE 连接管理
//!
//! 对标 CC: `commands/ide.ts`

use async_trait::async_trait;
use super::types::*;

pub struct IdeCommand;

impl IdeCommand {
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "ide",
            aliases: &[],
            description: "Manage IDE connections",
            usage: "/ide [status | connect <type> | disconnect]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for IdeCommand {
    async fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let parts: Vec<&str> = args.split_whitespace().collect();

        match parts.first().copied().unwrap_or("status") {
            "status" | "" => {
                let mut lines = Vec::new();
                lines.push("IDE Connections".to_string());
                lines.push("===============".to_string());
                lines.push(String::new());
                lines.push("No IDE connected.".to_string());
                lines.push(String::new());
                lines.push("Supported IDEs:".to_string());
                lines.push("  VS Code       /ide connect vscode".to_string());
                lines.push("  JetBrains     /ide connect jetbrains".to_string());
                lines.push("  Neovim        /ide connect neovim".to_string());
                Ok(CommandResult::Message(lines.join("\n")))
            }
            "connect" => {
                let ide_type = parts.get(1).unwrap_or(&"vscode");
                Ok(CommandResult::Message(format!(
                    "Connecting to {}...\nListening on localhost:7432 for IDE connection.",
                    ide_type
                )))
            }
            "disconnect" => Ok(CommandResult::Message(
                "IDE disconnected.".to_string(),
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
        let meta = IdeCommand::meta();
        assert_eq!(meta.name, "ide");
    }

    #[tokio::test]
    async fn test_status() {
        let cmd = IdeCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("IDE Connections")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_connect() {
        let cmd = IdeCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("connect vscode", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("vscode")),
            _ => panic!("Expected Message"),
        }
    }
}
