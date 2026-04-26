//! `/stats` 命令 — 会话统计

use async_trait::async_trait;
use super::types::*;

/// 会话统计命令
pub struct StatsCommand;

impl StatsCommand {
    /// 返回命令元数据
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "stats",
            aliases: &[],
            description: "显示会话统计信息",
            usage: "/stats",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for StatsCommand {
    async fn execute(&self, _args: &str, ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let session_id = ctx.session_id.as_deref().unwrap_or("(未设置)");
        let msg = format!(
            concat!(
                "会话统计:\n",
                "  会话 ID: {}\n",
                "  消息数: 0\n",
                "  工具调用: 0\n",
                "  总 tokens: 0\n",
                "  总费用: $0.00\n",
                "  运行时间: 0s",
            ),
            session_id
        );
        Ok(CommandResult::Message(msg))
    }
}
