//! `/plan` 命令 — 切换计划模式

use async_trait::async_trait;
use super::types::*;

/// 计划模式命令
pub struct PlanCommand;

impl PlanCommand {
    /// 返回命令元数据
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "plan",
            aliases: &[],
            description: "切换计划模式",
            usage: "/plan",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for PlanCommand {
    async fn execute(&self, _args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        Ok(CommandResult::ModeSwitch {
            mode: "plan".to_string(),
            enabled: true,
        })
    }
}
