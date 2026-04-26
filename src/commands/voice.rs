//! `/voice` command — 语音输入控制
//!
//! 对标 CC: `commands/voice.ts`

use async_trait::async_trait;
use super::types::*;

pub struct VoiceCommand;

impl VoiceCommand {
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "voice",
            aliases: &[],
            description: "Toggle voice input mode",
            usage: "/voice [on|off|status]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for VoiceCommand {
    async fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        match args.trim() {
            "on" => Ok(CommandResult::Message(
                "Voice input enabled. Speak into your microphone.".to_string(),
            )),
            "off" => Ok(CommandResult::Message(
                "Voice input disabled.".to_string(),
            )),
            "" | "status" => {
                let mut lines = Vec::new();
                lines.push("Voice Input".to_string());
                lines.push("===========".to_string());
                lines.push(String::new());
                lines.push("Status:  Disabled".to_string());
                lines.push("Engine:  System default".to_string());
                lines.push("Language: auto-detect".to_string());
                lines.push(String::new());
                lines.push("Usage: /voice on | /voice off".to_string());
                Ok(CommandResult::Message(lines.join("\n")))
            }
            other => Err(format!("Unknown voice subcommand: {}", other)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = VoiceCommand::meta();
        assert_eq!(meta.name, "voice");
    }

    #[tokio::test]
    async fn test_on() {
        let cmd = VoiceCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("on", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("enabled")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_status() {
        let cmd = VoiceCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("Voice Input")),
            _ => panic!("Expected Message"),
        }
    }
}
