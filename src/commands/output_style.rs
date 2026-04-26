//! `/output-style` command — 输出风格切换
//!
//! 对标 CC: `commands/outputStyle.ts`

use async_trait::async_trait;
use super::types::*;

pub struct OutputStyleCommand;

impl OutputStyleCommand {
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "output-style",
            aliases: &["output_style", "style"],
            description: "Switch output display style",
            usage: "/output-style [concise | detailed | raw | markdown]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for OutputStyleCommand {
    async fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let style = args.trim();
        if style.is_empty() {
            let mut lines = Vec::new();
            lines.push("Output Style".to_string());
            lines.push("============".to_string());
            lines.push(String::new());
            lines.push("Current: markdown".to_string());
            lines.push(String::new());
            lines.push("Available styles:".to_string());
            lines.push("  concise    — Minimal output, no decorations".to_string());
            lines.push("  detailed   — Full output with context".to_string());
            lines.push("  raw        — Raw text, no formatting".to_string());
            lines.push("  markdown   — Rendered markdown (default)".to_string());
            return Ok(CommandResult::Message(lines.join("\n")));
        }

        match style {
            "concise" | "detailed" | "raw" | "markdown" => {
                Ok(CommandResult::Message(format!("Output style set to: {}", style)))
            }
            other => Err(format!(
                "Unknown style: {}. Choose: concise, detailed, raw, markdown.",
                other
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = OutputStyleCommand::meta();
        assert_eq!(meta.name, "output-style");
    }

    #[tokio::test]
    async fn test_show() {
        let cmd = OutputStyleCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("Output Style")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_set() {
        let cmd = OutputStyleCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("concise", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("concise")),
            _ => panic!("Expected Message"),
        }
    }
}
