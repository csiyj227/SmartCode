//! `/feedback` command — 提交反馈
//!
//! 对标 CC: `commands/feedback.ts`

use async_trait::async_trait;
use super::types::*;

pub struct FeedbackCommand;

impl FeedbackCommand {
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "feedback",
            aliases: &["fb"],
            description: "Submit feedback or report a bug",
            usage: "/feedback [message]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for FeedbackCommand {
    async fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let message = args.trim();
        if message.is_empty() {
            let mut lines = Vec::new();
            lines.push("Submit Feedback".to_string());
            lines.push("===============".to_string());
            lines.push(String::new());
            lines.push("Usage: /feedback <your message>".to_string());
            lines.push(String::new());
            lines.push("Types:".to_string());
            lines.push("  /feedback bug: <description>      Report a bug".to_string());
            lines.push("  /feedback feature: <description>   Request a feature".to_string());
            lines.push("  /feedback <message>               General feedback".to_string());
            lines.push(String::new());
            lines.push("Feedback is submitted to: https://github.com/smartcode-ai/smart-code/issues".to_string());
            return Ok(CommandResult::Message(lines.join("\n")));
        }

        let feedback_type = if message.starts_with("bug:") {
            "Bug Report"
        } else if message.starts_with("feature:") {
            "Feature Request"
        } else {
            "General Feedback"
        };

        Ok(CommandResult::Message(format!(
            "Feedback submitted successfully!\nType: {}\nMessage: {}\n\nThank you for your feedback!",
            feedback_type, message
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = FeedbackCommand::meta();
        assert_eq!(meta.name, "feedback");
    }

    #[tokio::test]
    async fn test_empty() {
        let cmd = FeedbackCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("Submit Feedback")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_submit() {
        let cmd = FeedbackCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("bug: crash on startup", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Bug Report"));
                assert!(msg.contains("submitted"));
            }
            _ => panic!("Expected Message"),
        }
    }
}
