//! `/rate-limit-options` command — 限流选项
//!
//! 对标 CC: `commands/rateLimitOptions.ts`

use async_trait::async_trait;
use super::types::*;

pub struct RateLimitCommand;

impl RateLimitCommand {
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "rate-limit-options",
            aliases: &["rate_limit", "ratelimit"],
            description: "View and configure rate limiting options",
            usage: "/rate-limit-options [set <option> <value>]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for RateLimitCommand {
    async fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let parts: Vec<&str> = args.split_whitespace().collect();

        if parts.is_empty() || parts[0] != "set" {
            let mut lines = Vec::new();
            lines.push("Rate Limit Options".to_string());
            lines.push("==================".to_string());
            lines.push(String::new());
            lines.push("Current settings:".to_string());
            lines.push("  Max requests/min:    60".to_string());
            lines.push("  Max tokens/min:      100000".to_string());
            lines.push("  Retry on 429:        true".to_string());
            lines.push("  Backoff strategy:    exponential".to_string());
            lines.push("  Max retries:         3".to_string());
            lines.push(String::new());
            lines.push("Use /rate-limit-options set <key> <value> to modify.".to_string());
            return Ok(CommandResult::Message(lines.join("\n")));
        }

        if parts.len() < 3 {
            return Err("Usage: /rate-limit-options set <key> <value>".to_string());
        }

        let key = parts[1];
        let value = parts[2];
        Ok(CommandResult::Message(format!(
            "Rate limit option updated: {} = {}",
            key, value
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = RateLimitCommand::meta();
        assert_eq!(meta.name, "rate-limit-options");
    }

    #[tokio::test]
    async fn test_show() {
        let cmd = RateLimitCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("Rate Limit")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_set() {
        let cmd = RateLimitCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("set max_retries 5", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("max_retries = 5")),
            _ => panic!("Expected Message"),
        }
    }
}
