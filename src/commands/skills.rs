//! `/skills` 命令 — 列出可用技能

use async_trait::async_trait;
use super::types::*;

/// 技能列表命令
pub struct SkillsCommand;

impl SkillsCommand {
    /// 返回命令元数据
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "skills",
            aliases: &[],
            description: "列出可用技能",
            usage: "/skills",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for SkillsCommand {
    async fn execute(&self, _args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let msg = concat!(
            "内置技能:\n",
            "  - code_review   — 代码审查\n",
            "  - refactor      — 代码重构\n",
            "  - test_gen      — 测试生成\n",
            "  - doc_gen       — 文档生成\n",
            "  - debug         — 调试辅助\n",
            "  - explain       — 代码解释\n",
            "\n使用 /skills <name> 查看详情。",
        );
        Ok(CommandResult::Message(msg.to_string()))
    }
}
