//! `/theme` 命令 — 切换主题

use async_trait::async_trait;
use super::types::*;

/// 主题切换命令
pub struct ThemeCommand;

impl ThemeCommand {
    /// 返回命令元数据
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "theme",
            aliases: &[],
            description: "切换主题",
            usage: "/theme <dark|light>",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for ThemeCommand {
    async fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let args = args.trim();
        match args {
            "dark" | "light" => Ok(CommandResult::Message(format!(
                "主题已切换为: {}",
                args
            ))),
            "" => Ok(CommandResult::Message(
                "当前可用主题: dark, light\n使用 /theme <name> 切换。".to_string(),
            )),
            _ => Err(format!("未知主题: {}。可用: dark, light", args)),
        }
    }
}
