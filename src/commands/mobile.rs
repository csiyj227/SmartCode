//! `/mobile` command — 移动端连接
//!
//! 对标 CC: `commands/mobile.ts`

use async_trait::async_trait;
use super::types::*;

pub struct MobileCommand;

impl MobileCommand {
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "mobile",
            aliases: &[],
            description: "Connect to mobile companion app",
            usage: "/mobile [pair | status | disconnect]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for MobileCommand {
    async fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        match args.trim() {
            "" | "status" => {
                let mut lines = Vec::new();
                lines.push("Mobile Companion".to_string());
                lines.push("================".to_string());
                lines.push(String::new());
                lines.push("Status: Not connected".to_string());
                lines.push(String::new());
                lines.push("Use /mobile pair to generate a QR code for pairing.".to_string());
                Ok(CommandResult::Message(lines.join("\n")))
            }
            "pair" => {
                let mut lines = Vec::new();
                lines.push("Mobile Pairing".to_string());
                lines.push("==============".to_string());
                lines.push(String::new());
                lines.push("Scan this QR code with the SmartCode mobile app:".to_string());
                lines.push(String::new());
                lines.push("  (QR code generation requires a display)".to_string());
                lines.push(String::new());
                lines.push("Or enter this code manually: XXXX-XXXX".to_string());
                Ok(CommandResult::Message(lines.join("\n")))
            }
            "disconnect" => Ok(CommandResult::Message(
                "Mobile device disconnected.".to_string(),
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
        let meta = MobileCommand::meta();
        assert_eq!(meta.name, "mobile");
    }

    #[tokio::test]
    async fn test_status() {
        let cmd = MobileCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("Mobile Companion")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_pair() {
        let cmd = MobileCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("pair", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("Pairing")),
            _ => panic!("Expected Message"),
        }
    }
}
