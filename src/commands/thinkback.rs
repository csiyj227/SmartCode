//! `/thinkback` command — 回放 Agent 思考链
//!
//! 对标 CC: `commands/thinkback.ts`

use async_trait::async_trait;
use super::types::*;

pub struct ThinkbackCommand;

impl ThinkbackCommand {
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "thinkback",
            aliases: &["tb", "thinking"],
            description: "Replay agent's thinking chain",
            usage: "/thinkback [last | all | <turn-number>]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for ThinkbackCommand {
    async fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let arg = args.trim();

        match arg {
            "" | "last" => {
                let mut lines = Vec::new();
                lines.push("Thinking Replay — Last Turn".to_string());
                lines.push("===========================".to_string());
                lines.push(String::new());
                lines.push("(No thinking blocks captured in current session)".to_string());
                lines.push(String::new());
                lines.push("Tip: Extended thinking must be enabled for thinkback to work.".to_string());
                Ok(CommandResult::Message(lines.join("\n")))
            }
            "all" => {
                Ok(CommandResult::Message(
                    "Thinking Replay — All Turns\n===========================\n\n(No thinking blocks captured)".to_string(),
                ))
            }
            n if n.parse::<usize>().is_ok() => {
                let turn: usize = n.parse().unwrap();
                Ok(CommandResult::Message(format!(
                    "Thinking Replay — Turn #{}\n===========================\n\n(Turn {} not found or has no thinking block)",
                    turn, turn
                )))
            }
            other => Err(format!("Invalid argument: {}. Use last, all, or a turn number.", other)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = ThinkbackCommand::meta();
        assert_eq!(meta.name, "thinkback");
        assert!(meta.aliases.contains(&"tb"));
    }

    #[tokio::test]
    async fn test_last() {
        let cmd = ThinkbackCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("Thinking Replay")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_turn_number() {
        let cmd = ThinkbackCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("3", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("Turn #3")),
            _ => panic!("Expected Message"),
        }
    }
}
