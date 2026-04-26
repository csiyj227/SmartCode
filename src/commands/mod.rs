//! SmartCode 斜杠命令注册表
//!
//! 集中管理所有斜杠命令，支持注册、查找和执行。

pub mod types;
// 命令子模块
pub mod help;
pub mod clear;
pub mod compact;
pub mod cost;
pub mod model;
pub mod config;
pub mod doctor;
pub mod permissions;
pub mod resume;
pub mod session;
pub mod context;
pub mod diff;
pub mod export;
pub mod theme;
pub mod vim;
pub mod fast;
pub mod memory;
pub mod plan;
pub mod hooks;
pub mod mcp;
pub mod files;
pub mod status;
pub mod skills;
pub mod usage;
pub mod branch;
pub mod rewind;
pub mod exit;
pub mod copy;
pub mod plugin;
pub mod agents;
pub mod tasks;
pub mod effort;
pub mod stats;
pub mod login;
pub mod logout;
pub mod init;
pub mod commit;
pub mod commit_push_pr;
pub mod add_dir;
pub mod review;
pub mod security_review;
pub mod pr_comments;
pub mod rename;
pub mod version;
pub mod keybindings_cmd;
pub mod install;
pub mod upgrade;
pub mod brief;
pub mod terminal_setup;
pub mod sandbox_toggle;
pub mod privacy_settings;
pub mod color;
pub mod reload_plugins;
pub mod remote_setup;
pub mod remote_env;
pub mod bridge;
pub mod feedback;
pub mod voice;
pub mod stickers;
pub mod tag;
pub mod desktop;
pub mod ide;
pub mod release_notes;
pub mod output_style;
pub mod heapdump;
pub mod extra_usage;
pub mod rate_limit;
pub mod share;
pub mod thinkback;
pub mod mobile;

use std::collections::HashMap;
use types::*;

/// 命令注册表
///
/// 管理所有斜杠命令的注册、查找和执行。
pub struct CommandRegistry {
    /// 按主命令名称索引的命令条目
    commands: HashMap<String, CommandEntry>,
    /// 别名到主名称的映射
    aliases: HashMap<String, String>,
}

/// 注册表条目
pub struct CommandEntry {
    /// 命令元数据
    pub meta: CommandMeta,
    /// 命令处理器
    pub handler: Box<dyn CommandHandler>,
}

impl CommandRegistry {
    /// 创建新的命令注册表，注册所有内置命令
    pub fn new() -> Self {
        let mut registry = Self {
            commands: HashMap::new(),
            aliases: HashMap::new(),
        };

        // 注册所有内置命令
        registry.register(help::HelpCommand::meta(), Box::new(help::HelpCommand));
        registry.register(clear::ClearCommand::meta(), Box::new(clear::ClearCommand));
        registry.register(compact::CompactCommand::meta(), Box::new(compact::CompactCommand));
        registry.register(cost::CostCommand::meta(), Box::new(cost::CostCommand));
        registry.register(model::ModelCommand::meta(), Box::new(model::ModelCommand));
        registry.register(config::ConfigCommand::meta(), Box::new(config::ConfigCommand));
        registry.register(doctor::DoctorCommand::meta(), Box::new(doctor::DoctorCommand));
        registry.register(
            permissions::PermissionsCommand::meta(),
            Box::new(permissions::PermissionsCommand),
        );
        registry.register(resume::ResumeCommand::meta(), Box::new(resume::ResumeCommand));
        registry.register(session::SessionCommand::meta(), Box::new(session::SessionCommand));
        registry.register(context::ContextCommand::meta(), Box::new(context::ContextCommand));
        registry.register(diff::DiffCommand::meta(), Box::new(diff::DiffCommand));
        registry.register(export::ExportCommand::meta(), Box::new(export::ExportCommand));
        registry.register(theme::ThemeCommand::meta(), Box::new(theme::ThemeCommand));
        registry.register(vim::VimCommand::meta(), Box::new(vim::VimCommand));
        registry.register(fast::FastCommand::meta(), Box::new(fast::FastCommand));
        registry.register(memory::MemoryCommand::meta(), Box::new(memory::MemoryCommand));
        registry.register(plan::PlanCommand::meta(), Box::new(plan::PlanCommand));
        registry.register(hooks::HooksCommand::meta(), Box::new(hooks::HooksCommand));
        registry.register(mcp::McpCommand::meta(), Box::new(mcp::McpCommand));
        registry.register(files::FilesCommand::meta(), Box::new(files::FilesCommand));
        registry.register(status::StatusCommand::meta(), Box::new(status::StatusCommand));
        registry.register(skills::SkillsCommand::meta(), Box::new(skills::SkillsCommand));
        registry.register(usage::UsageCommand::meta(), Box::new(usage::UsageCommand));
        registry.register(branch::BranchCommand::meta(), Box::new(branch::BranchCommand));
        registry.register(rewind::RewindCommand::meta(), Box::new(rewind::RewindCommand));
        registry.register(exit::ExitCommand::meta(), Box::new(exit::ExitCommand));
        registry.register(copy::CopyCommand::meta(), Box::new(copy::CopyCommand));
        registry.register(plugin::PluginCommand::meta(), Box::new(plugin::PluginCommand));
        registry.register(agents::AgentsCommand::meta(), Box::new(agents::AgentsCommand));
        registry.register(tasks::TasksCommand::meta(), Box::new(tasks::TasksCommand));
        registry.register(effort::EffortCommand::meta(), Box::new(effort::EffortCommand));
        registry.register(stats::StatsCommand::meta(), Box::new(stats::StatsCommand));
        registry.register(login::LoginCommand::meta(), Box::new(login::LoginCommand));
        registry.register(logout::LogoutCommand::meta(), Box::new(logout::LogoutCommand));
        registry.register(init::InitCommand::meta(), Box::new(init::InitCommand));
        registry.register(commit::CommitCommand::meta(), Box::new(commit::CommitCommand));
        registry.register(
            commit_push_pr::CommitPushPrCommand::meta(),
            Box::new(commit_push_pr::CommitPushPrCommand),
        );
        registry.register(add_dir::AddDirCommand::meta(), Box::new(add_dir::AddDirCommand));
        registry.register(review::ReviewCommand::meta(), Box::new(review::ReviewCommand));
        registry.register(
            security_review::SecurityReviewCommand::meta(),
            Box::new(security_review::SecurityReviewCommand),
        );
        registry.register(
            pr_comments::PrCommentsCommand::meta(),
            Box::new(pr_comments::PrCommentsCommand),
        );
        registry.register(rename::RenameCommand::meta(), Box::new(rename::RenameCommand));
        registry.register(version::VersionCommand::meta(), Box::new(version::VersionCommand));
        registry.register(
            keybindings_cmd::KeybindingsCommand::meta(),
            Box::new(keybindings_cmd::KeybindingsCommand),
        );
        registry.register(install::InstallCommand::meta(), Box::new(install::InstallCommand));
        registry.register(upgrade::UpgradeCommand::meta(), Box::new(upgrade::UpgradeCommand));
        registry.register(brief::BriefCommand::meta(), Box::new(brief::BriefCommand));
        registry.register(
            terminal_setup::TerminalSetupCommand::meta(),
            Box::new(terminal_setup::TerminalSetupCommand),
        );
        registry.register(
            sandbox_toggle::SandboxToggleCommand::meta(),
            Box::new(sandbox_toggle::SandboxToggleCommand),
        );
        registry.register(
            privacy_settings::PrivacySettingsCommand::meta(),
            Box::new(privacy_settings::PrivacySettingsCommand),
        );
        registry.register(color::ColorCommand::meta(), Box::new(color::ColorCommand));
        registry.register(
            remote_setup::RemoteSetupCommand::meta(),
            Box::new(remote_setup::RemoteSetupCommand),
        );
        registry.register(
            remote_env::RemoteEnvCommand::meta(),
            Box::new(remote_env::RemoteEnvCommand),
        );
        registry.register(bridge::BridgeCommand::meta(), Box::new(bridge::BridgeCommand));
        registry.register(feedback::FeedbackCommand::meta(), Box::new(feedback::FeedbackCommand));
        registry.register(voice::VoiceCommand::meta(), Box::new(voice::VoiceCommand));
        registry.register(stickers::StickersCommand::meta(), Box::new(stickers::StickersCommand));
        registry.register(tag::TagCommand::meta(), Box::new(tag::TagCommand));
        registry.register(desktop::DesktopCommand::meta(), Box::new(desktop::DesktopCommand));
        registry.register(ide::IdeCommand::meta(), Box::new(ide::IdeCommand));
        registry.register(
            release_notes::ReleaseNotesCommand::meta(),
            Box::new(release_notes::ReleaseNotesCommand),
        );
        registry.register(
            output_style::OutputStyleCommand::meta(),
            Box::new(output_style::OutputStyleCommand),
        );
        registry.register(heapdump::HeapdumpCommand::meta(), Box::new(heapdump::HeapdumpCommand));
        registry.register(
            extra_usage::ExtraUsageCommand::meta(),
            Box::new(extra_usage::ExtraUsageCommand),
        );
        registry.register(
            rate_limit::RateLimitCommand::meta(),
            Box::new(rate_limit::RateLimitCommand),
        );
        registry.register(share::ShareCommand::meta(), Box::new(share::ShareCommand));
        registry.register(thinkback::ThinkbackCommand::meta(), Box::new(thinkback::ThinkbackCommand));
        registry.register(mobile::MobileCommand::meta(), Box::new(mobile::MobileCommand));

        registry
    }

    /// 注册一条命令
    ///
    /// 同时注册主名称和所有别名。
    pub fn register(&mut self, meta: CommandMeta, handler: Box<dyn CommandHandler>) {
        let name = meta.name.to_string();
        // 注册别名映射
        for alias in meta.aliases {
            self.aliases.insert(alias.to_string(), name.clone());
        }
        self.commands.insert(
            name,
            CommandEntry { meta, handler },
        );
    }

    /// 按名称或别名查找命令
    pub fn find(&self, name: &str) -> Option<&CommandEntry> {
        // 先查主名称
        if let Some(entry) = self.commands.get(name) {
            return Some(entry);
        }
        // 再查别名
        if let Some(primary) = self.aliases.get(name) {
            return self.commands.get(primary);
        }
        None
    }

    /// 列出所有命令元数据（按名称排序）
    pub fn list(&self) -> Vec<&CommandMeta> {
        let mut metas: Vec<&CommandMeta> = self.commands.values().map(|e| &e.meta).collect();
        metas.sort_by_key(|m| m.name);
        metas
    }

    /// 列出所有已启用的命令元数据（按名称排序）
    pub fn list_enabled(&self) -> Vec<&CommandMeta> {
        let mut metas: Vec<&CommandMeta> = self
            .commands
            .values()
            .filter(|e| e.handler.is_enabled())
            .map(|e| &e.meta)
            .collect();
        metas.sort_by_key(|m| m.name);
        metas
    }

    /// 执行指定命令
    ///
    /// 按名称或别名查找命令并执行。
    pub async fn execute(
        &self,
        name: &str,
        args: &str,
        ctx: &mut CommandContext,
    ) -> Result<CommandResult, String> {
        let entry = self
            .find(name)
            .ok_or_else(|| format!("未知命令: {}。输入 /help 查看可用命令。", name))?;

        if !entry.handler.is_enabled() {
            return Err(format!("命令 '{}' 当前不可用。", name));
        }

        entry.handler.execute(args, ctx).await
    }

    /// 返回已注册命令总数
    pub fn count(&self) -> usize {
        self.commands.len()
    }
}

impl Default for CommandRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 所有内置命令均已注册
    #[test]
    fn test_registry_new() {
        let registry = CommandRegistry::new();
        // 69 个内置命令
        assert_eq!(registry.count(), 69, "应有 69 个内置命令");
    }

    /// 按主名称查找命令
    #[test]
    fn test_find_by_name() {
        let registry = CommandRegistry::new();
        let entry = registry.find("help");
        assert!(entry.is_some(), "应能找到 help 命令");
        assert_eq!(entry.unwrap().meta.name, "help");
    }

    /// 按别名查找命令
    #[test]
    fn test_find_by_alias() {
        let registry = CommandRegistry::new();
        // help 有别名 "h" 和 "?"
        let entry = registry.find("h");
        assert!(entry.is_some(), "应能通过别名 'h' 找到 help 命令");
        assert_eq!(entry.unwrap().meta.name, "help");

        let entry2 = registry.find("?");
        assert!(entry2.is_some(), "应能通过别名 '?' 找到 help 命令");
        assert_eq!(entry2.unwrap().meta.name, "help");

        // exit 有别名 "quit" 和 "q"
        let entry3 = registry.find("quit");
        assert!(entry3.is_some(), "应能通过别名 'quit' 找到 exit 命令");
        assert_eq!(entry3.unwrap().meta.name, "exit");
    }

    /// 查找不存在的命令返回 None
    #[test]
    fn test_find_nonexistent() {
        let registry = CommandRegistry::new();
        assert!(registry.find("nonexistent").is_none());
        assert!(registry.find("").is_none());
        assert!(registry.find("foobar").is_none());
    }

    /// 列表按名称排序
    #[test]
    fn test_list_sorted() {
        let registry = CommandRegistry::new();
        let list = registry.list();
        assert!(!list.is_empty());
        for i in 1..list.len() {
            assert!(
                list[i - 1].name <= list[i].name,
                "列表应按名称排序: {} 应在 {} 之前",
                list[i - 1].name,
                list[i].name
            );
        }
    }

    /// 执行 help 命令
    #[tokio::test]
    async fn test_execute_help() {
        let registry = CommandRegistry::new();
        let mut ctx = CommandContext::new(
            "/tmp".to_string(),
            "smartcode-3".to_string(),
            "anthropic".to_string(),
        );
        let result = registry.execute("help", "", &mut ctx).await;
        assert!(result.is_ok());
        match result.unwrap() {
            CommandResult::Message(msg) => {
                assert!(msg.contains("SmartCode"), "帮助信息应包含 SmartCode");
                assert!(msg.contains("/help"), "帮助信息应包含 /help");
            }
            _ => panic!("help 命令应返回 Message"),
        }
    }

    /// 执行 exit 命令
    #[tokio::test]
    async fn test_execute_exit() {
        let registry = CommandRegistry::new();
        let mut ctx = CommandContext::new(
            "/tmp".to_string(),
            "smartcode-3".to_string(),
            "anthropic".to_string(),
        );
        let result = registry.execute("exit", "", &mut ctx).await;
        assert!(result.is_ok());
        match result.unwrap() {
            CommandResult::Exit => {} // 正确
            _ => panic!("exit 命令应返回 Exit"),
        }
    }

    /// 执行不存在的命令返回错误
    #[tokio::test]
    async fn test_execute_unknown() {
        let registry = CommandRegistry::new();
        let mut ctx = CommandContext::new(
            "/tmp".to_string(),
            "smartcode-3".to_string(),
            "anthropic".to_string(),
        );
        let result = registry.execute("unknown_cmd", "", &mut ctx).await;
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(err.contains("未知命令"), "错误信息应包含 '未知命令'");
    }

    /// 测试 model 命令切换
    #[tokio::test]
    async fn test_execute_model_switch() {
        let registry = CommandRegistry::new();
        let mut ctx = CommandContext::new(
            "/tmp".to_string(),
            "smartcode-3".to_string(),
            "anthropic".to_string(),
        );
        let result = registry.execute("model", "gpt-4", &mut ctx).await;
        assert!(result.is_ok());
        match result.unwrap() {
            CommandResult::ModelSwitch { model } => {
                assert_eq!(model, "gpt-4");
            }
            _ => panic!("model 命令带参数应返回 ModelSwitch"),
        }
    }

    /// 测试 clear 命令
    #[tokio::test]
    async fn test_execute_clear() {
        let registry = CommandRegistry::new();
        let mut ctx = CommandContext::new(
            "/tmp".to_string(),
            "smartcode-3".to_string(),
            "anthropic".to_string(),
        );
        let result = registry.execute("clear", "", &mut ctx).await;
        assert!(result.is_ok());
        match result.unwrap() {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Cleared") || msg.contains("cleared") || msg.contains("清除"), "应包含清除确认");
            }
            _ => panic!("clear 命令应返回 Message"),
        }
    }

    /// 测试 list_enabled 与 list 一致（所有内置命令默认启用）
    #[test]
    fn test_list_enabled() {
        let registry = CommandRegistry::new();
        let all = registry.list();
        let enabled = registry.list_enabled();
        assert_eq!(all.len(), enabled.len(), "所有内置命令应默认启用");
    }

    /// 通过别名执行命令
    #[tokio::test]
    async fn test_execute_via_alias() {
        let registry = CommandRegistry::new();
        let mut ctx = CommandContext::new(
            "/tmp".to_string(),
            "smartcode-3".to_string(),
            "anthropic".to_string(),
        );
        // 通过别名 "q" 执行 exit
        let result = registry.execute("q", "", &mut ctx).await;
        assert!(result.is_ok());
        match result.unwrap() {
            CommandResult::Exit => {}
            _ => panic!("通过别名 'q' 应执行 exit 命令"),
        }
    }
}
