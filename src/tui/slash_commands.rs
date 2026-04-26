/// Slash 命令系统
///
/// 处理以 / 开头的内置命令和技能快捷方式。
/// 内置命令在本地执行，技能命令委托给 Skill 工具。
///
/// 支持的命令：
/// - /help — 显示帮助
/// - /clear — 清空对话
/// - /compact — 触发上下文压缩
/// - /cost — 查看费用
/// - /model — 切换模型
/// - /permissions — 查看/设置权限模式
/// - /resume — 恢复会话
/// - /tasks — 查看任务
/// - /config — 查看配置
/// - /theme — 切换主题
/// - /lang — 切换语言
/// - /diff — 查看代码差异
/// - /doctor — 诊断检查
/// - /export — 导出对话
/// - /fast — 切换快速模式
/// - /vim — 切换 Vim 模式
/// - /quit — 退出

use crate::i18n::{self, t, Language};

/// Slash 命令处理结果
pub enum SlashResult {
    /// 已处理，显示输出消息
    Handled(String),
    /// 需要发送给引擎作为 Skill 调用
    Skill { name: String, args: String },
    /// 特殊动作
    Action(SlashAction),
    /// 不是 slash 命令
    NotSlashCommand,
}

pub enum SlashAction {
    Quit,
    Clear,
    Compact,
    ToggleTheme,
    SwitchModel(String),
    ToggleFast,
    ToggleVim,
    ShowCost,
    Export(String),  // format: "json", "md", "txt"
    Doctor,
    Resume(String),  // session_id
    Init,
    Login,
    Logout,
    Status,
    /// 回退到指定消息索引
    Rewind(usize),
    /// 撤销文件修改（不截断对话）
    Undo,
    /// 切换到指定权限模式
    SetPermissionMode(String),
    /// 插件管理
    PluginList,
    PluginInstall(String),
    PluginUninstall(String),
    PluginEnable(String),
    PluginDisable(String),
}

/// 已知的内置命令列表（用于帮助文本和 Tab 补全）
pub const BUILTIN_COMMANDS: &[(&str, &str)] = &[
    ("help", "显示帮助 / Show help"),
    ("clear", "清空对话 / Clear chat"),
    ("compact", "压缩上下文 / Compact context"),
    ("cost", "查看费用 / Show cost"),
    ("model", "切换模型 / Switch model"),
    ("permissions", "权限模式 / Permission mode"),
    ("resume", "恢复会话 / Resume session"),
    ("tasks", "查看任务 / Show tasks"),
    ("config", "查看配置 / Show config"),
    ("theme", "切换主题 / Toggle theme"),
    ("lang", "切换语言 / Switch language"),
    ("diff", "代码差异 / Show diff"),
    ("doctor", "诊断检查 / Diagnostic check"),
    ("export", "导出对话 / Export chat"),
    ("fast", "快速模式 / Fast mode"),
    ("vim", "Vim 模式 / Vim mode"),
    ("init", "初始化项目 / Initialize project"),
    ("login", "登录 / Login"),
    ("logout", "登出 / Logout"),
    ("status", "状态 / Show status"),
    ("rewind", "回退对话 / Rewind conversation"),
    ("undo", "撤销文件修改 / Undo file changes"),
    ("context", "上下文管理 / Context management"),
    ("plan", "规划模式 / Plan mode"),
    ("buddy", "彩蛋伙伴 / Easter egg buddy"),
    ("memory", "记忆管理 / Memory management"),
    ("terminal-setup", "终端设置 / Terminal setup"),
    ("plugin", "插件管理 / Plugin management"),
    ("mcp", "MCP 服务器 / MCP servers"),
    ("bug", "反馈问题 / Report a bug"),
    ("quit", "退出 / Quit"),
];

/// 解析并执行 slash 命令
pub fn handle_slash_command(input: &str) -> SlashResult {
    let trimmed = input.trim();
    if !trimmed.starts_with('/') {
        return SlashResult::NotSlashCommand;
    }

    let mut parts = trimmed[1..].splitn(2, char::is_whitespace);
    let cmd = parts.next().unwrap_or("");
    let args = parts.next().unwrap_or("").trim();

    tracing::debug!("slash command: cmd='{}', args='{}'", cmd, args);

    match cmd {
        "help" | "h" => SlashResult::Handled(help_text()),

        "clear" => SlashResult::Action(SlashAction::Clear),

        "quit" | "exit" | "q" => SlashResult::Action(SlashAction::Quit),

        "compact" => SlashResult::Action(SlashAction::Compact),

        "theme" => SlashResult::Action(SlashAction::ToggleTheme),

        "lang" | "language" => {
            if args.is_empty() {
                let current = i18n::current_language();
                SlashResult::Handled(format!(
                    "当前语言 / Current: {} ({})\n用法 / Usage: /lang zh|en",
                    current.display_name(),
                    current.code(),
                ))
            } else {
                match Language::from_str(args) {
                    Some(lang) => {
                        i18n::set_language(lang);
                        SlashResult::Handled(format!(
                            "{} {} ({})",
                            t(i18n::keys::CMD_LANGUAGE_SWITCHED),
                            lang.display_name(),
                            lang.code(),
                        ))
                    }
                    None => SlashResult::Handled(t(i18n::keys::CMD_LANGUAGE_UNKNOWN).to_string()),
                }
            }
        }

        "cost" => SlashResult::Action(SlashAction::ShowCost),

        "model" => {
            if args.is_empty() {
                SlashResult::Handled(
                    "用法 / Usage: /model <model-name>\n\
                     示例 / Example:\n\
                     \n  /model smartcode-sonnet-4-20250514\
                     \n  /model gpt-4o\
                     \n  /model smartcode-haiku-4-20250514".to_string()
                )
            } else {
                SlashResult::Action(SlashAction::SwitchModel(args.to_string()))
            }
        }

        "resume" => {
            if args.is_empty() {
                // 列出最近的会话
                let sessions = list_recent_sessions();
                if sessions.is_empty() {
                    SlashResult::Handled("没有找到历史会话。\nNo saved sessions found.".to_string())
                } else {
                    SlashResult::Handled(format!(
                        "最近会话 / Recent Sessions:\n\n{}\n\n用法: /resume <session-id>",
                        sessions
                    ))
                }
            } else {
                SlashResult::Action(SlashAction::Resume(args.to_string()))
            }
        }

        "permissions" => SlashResult::Handled(permissions_text()),

        "tasks" => SlashResult::Handled("使用 TaskList 工具查看任务列表。\nUse TaskList tool to view tasks.".to_string()),

        "fast" => SlashResult::Action(SlashAction::ToggleFast),

        "config" => SlashResult::Handled(config_text()),

        "diff" => {
            // 发送给引擎处理
            SlashResult::Skill {
                name: "diff".to_string(),
                args: args.to_string(),
            }
        }

        "doctor" => SlashResult::Action(SlashAction::Doctor),

        "export" => {
            let format = if args.is_empty() { "md" } else { args };
            match format {
                "json" | "md" | "txt" => {
                    SlashResult::Action(SlashAction::Export(format.to_string()))
                }
                _ => SlashResult::Handled(
                    "支持的格式 / Supported formats: json, md, txt".to_string()
                ),
            }
        }

        "vim" => SlashResult::Action(SlashAction::ToggleVim),

        "init" => SlashResult::Action(SlashAction::Init),

        "login" => SlashResult::Action(SlashAction::Login),

        "logout" => SlashResult::Action(SlashAction::Logout),

        "status" => SlashResult::Action(SlashAction::Status),

        "rewind" => {
            if args.is_empty() {
                // 不带参数：回退到最后一条用户消息
                SlashResult::Action(SlashAction::Rewind(0))
            } else if let Ok(n) = args.parse::<usize>() {
                SlashResult::Action(SlashAction::Rewind(n))
            } else {
                SlashResult::Handled("用法: /rewind [消息索引]\nUsage: /rewind [message_index]\n省略索引将回退到上一条用户消息。".to_string())
            }
        }

        "undo" => SlashResult::Action(SlashAction::Undo),

        "context" => SlashResult::Skill {
            name: "context".to_string(),
            args: args.to_string(),
        },

        "plan" => SlashResult::Action(SlashAction::SetPermissionMode("plan".to_string())),

        "buddy" => SlashResult::Handled(buddy_text()),

        "memory" => SlashResult::Handled(memory_text()),

        "terminal-setup" => SlashResult::Handled(terminal_setup_text()),

        "plugin" | "plugins" => {
            let mut sub_parts = args.splitn(2, char::is_whitespace);
            let subcmd = sub_parts.next().unwrap_or("");
            let sub_args = sub_parts.next().unwrap_or("").trim();
            match subcmd {
                "" | "list" | "ls" => SlashResult::Action(SlashAction::PluginList),
                "install" | "add" if !sub_args.is_empty() => {
                    SlashResult::Action(SlashAction::PluginInstall(sub_args.to_string()))
                }
                "uninstall" | "remove" | "rm" if !sub_args.is_empty() => {
                    SlashResult::Action(SlashAction::PluginUninstall(sub_args.to_string()))
                }
                "enable" if !sub_args.is_empty() => {
                    SlashResult::Action(SlashAction::PluginEnable(sub_args.to_string()))
                }
                "disable" if !sub_args.is_empty() => {
                    SlashResult::Action(SlashAction::PluginDisable(sub_args.to_string()))
                }
                _ => SlashResult::Handled(
                    "Usage: /plugin [list|install|remove|enable|disable] [name]\n\
                     \n  /plugin list              — 列出已安装插件\
                     \n  /plugin install <name>    — 安装插件\
                     \n  /plugin remove <name>     — 卸载插件\
                     \n  /plugin enable <name>     — 启用插件\
                     \n  /plugin disable <name>    — 禁用插件".to_string()
                ),
            }
        }

        "mcp" => SlashResult::Handled(mcp_text()),

        "bug" | "feedback" => SlashResult::Handled(
            "要报告问题或提供反馈，请访问:\n\
             To report a bug or provide feedback, visit:\n\n\
             https://github.com/smartcode-ai/smart-code/issues\n\n\
             请包含重现步骤和相关日志。\n\
             Please include reproduction steps and relevant logs.".to_string()
        ),

        // 所有其他 / 命令视为技能调用
        _ => SlashResult::Skill {
            name: cmd.to_string(),
            args: args.to_string(),
        },
    }
}

fn help_text() -> String {
    let lang = i18n::current_language();
    match lang {
        Language::Chinese => help_text_zh(),
        Language::English => help_text_en(),
    }
}

fn help_text_zh() -> String {
    r#"SmartCode — AI 驱动的编程助手

内置命令:
  /help          — 显示此帮助
  /clear         — 清空对话历史
  /compact       — 手动触发上下文压缩
  /cost          — 查看当前会话费用
  /model <name>  — 切换模型
  /permissions   — 查看权限模式
  /resume [id]   — 恢复历史会话
  /tasks         — 查看后台任务
  /config        — 查看配置信息
  /theme         — 切换亮/暗主题
  /lang <zh|en>  — 切换界面语言
  /diff          — 查看代码差异
  /doctor        — 环境诊断检查
  /export [fmt]  — 导出对话记录
  /fast          — 切换快速模式
  /vim           — 切换 Vim 模式
  /init          — 初始化项目配置
  /login         — 登录认证
  /logout        — 登出
  /status        — 查看当前状态
  /undo          — 撤销文件修改（不截断对话）
  /context       — 上下文管理
  /plan          — 切换到规划模式
  /buddy         — 彩蛋伙伴
  /plugin        — 插件管理
  /memory        — 记忆管理
  /terminal-setup — 终端设置帮助
  /mcp           — MCP 服务器配置
  /bug           — 反馈问题
  /quit          — 退出

技能命令（通过 Skill 工具执行）:
  /commit        — 智能 Git commit
  /review-pr     — PR 代码审查
  /simplify      — 代码简化审查
  /loop <task>   — 循环执行任务直到完成

快捷键:
  Enter          — 发送消息
  Shift+Enter    — 多行输入
  Ctrl+C         — 取消当前操作 / 退出
  Ctrl+A / Home  — 光标行首
  Ctrl+E / End   — 光标行尾
  Ctrl+W         — 删除前一个单词
  Ctrl+U         — 清除光标前内容
  Ctrl+K         — 清除光标后内容
  Ctrl+R         — 历史搜索
  Tab            — 命令/路径补全
  Shift+Tab      — 循环权限模式
  Ctrl+O         — 切换详细输出
  Ctrl+G         — 外部编辑器编辑
  Alt+T          — 切换主题
  Alt+O          — 搜索对话
  ↑↓             — 浏览输入历史
  Shift+↑↓       — 滚动对话
  PageUp/Down    — 快速滚动"#.to_string()
}

fn help_text_en() -> String {
    r#"SmartCode — AI-Powered Coding Assistant

Built-in Commands:
  /help          — Show this help
  /clear         — Clear chat history
  /compact       — Trigger context compression
  /cost          — View session costs
  /model <name>  — Switch model
  /permissions   — View permission mode
  /resume [id]   — Resume a session
  /tasks         — View background tasks
  /config        — View configuration
  /theme         — Toggle light/dark theme
  /lang <zh|en>  — Switch UI language
  /diff          — Show code diff
  /doctor        — Environment diagnostics
  /export [fmt]  — Export conversation
  /fast          — Toggle fast mode
  /vim           — Toggle Vim mode
  /init          — Initialize project config
  /login         — Authenticate
  /logout        — Log out
  /status        — Show current status
  /undo          — Undo file changes (keep conversation)
  /context       — Context management
  /plan          — Switch to plan mode
  /buddy         — Easter egg buddy
  /plugin        — Plugin management
  /memory        — Memory management
  /terminal-setup — Terminal setup help
  /mcp           — MCP server config
  /bug           — Report a bug
  /quit          — Exit

Skill Commands (executed via Skill tool):
  /commit        — Smart Git commit
  /review-pr     — PR code review
  /simplify      — Code simplification review
  /loop <task>   — Loop task until completion

Keyboard Shortcuts:
  Enter          — Send message
  Shift+Enter    — Multiline input
  Ctrl+C         — Cancel / Quit
  Ctrl+A / Home  — Start of line
  Ctrl+E / End   — End of line
  Ctrl+W         — Delete word backward
  Ctrl+U         — Clear before cursor
  Ctrl+K         — Clear after cursor
  Ctrl+R         — History search
  Tab            — Command/path completion
  Shift+Tab      — Cycle permission mode
  Ctrl+O         — Toggle verbose output
  Ctrl+G         — Open external editor
  Alt+T          — Toggle theme
  Alt+O          — Search chat
  ↑↓             — Browse input history
  Shift+↑↓       — Scroll chat
  PageUp/Down    — Fast scroll"#.to_string()
}

fn permissions_text() -> String {
    "权限模式 / Permission Modes:\n\
     \n  default   — 默认（危险操作需确认）/ Default (confirm dangerous ops)\
     \n  plan      — 只读（规划模式）/ Read-only (plan mode)\
     \n  accept-edits — 自动允许文件编辑 / Auto-allow file edits\
     \n  auto      — AI 自动判断 / AI auto-decide\
     \n  bypass    — 跳过所有检查 / Skip all checks\
     \n  dont-ask  — 不提问（拒绝所有）/ Don't ask (deny all)".to_string()
}

fn config_text() -> String {
    "配置文件位置 / Config Locations:\n\
     \n  用户级 / User:    ~/.config/smartcode/settings.json\
     \n  项目级 / Project: .smartcode/settings.json\
     \n  本地级 / Local:   .smartcode/settings.local.json\
     \n\n环境变量 / Environment:\
     \n  SMARTCODE_MODEL           — 默认模型\
     \n  SMARTCODE_PROVIDER        — 默认提供者\
     \n  SMARTCODE_PERMISSION_MODE — 权限模式".to_string()
}

fn buddy_text() -> String {
    r#"
    ╱|、
  (˚ˎ 。7
   |、˜〵
   じしˍ,)ノ

  Hi! I'm your coding buddy! 🐱
  I'll be here cheering you on!
  Let's write some great code together!
"#.to_string()
}

fn memory_text() -> String {
    let memory_dir = dirs::config_dir()
        .map(|d| d.join("smartcode").join("memory"))
        .unwrap_or_default();
    let count = std::fs::read_dir(&memory_dir)
        .map(|entries| entries.filter_map(|e| e.ok()).count())
        .unwrap_or(0);
    format!(
        "Memory Management:\n\
         \n  Memory dir: {}\
         \n  Entries: {}\
         \n\n  Say \"remember that ...\" to save a memory.\
         \n  Say \"forget ...\" to remove a memory.",
        memory_dir.display(), count
    )
}

fn terminal_setup_text() -> String {
    "Terminal Setup:\n\
     \n  SmartCode works best with a terminal that supports:\
     \n  ✓ 256 colors / True color (RGB)\
     \n  ✓ Unicode / Emoji rendering\
     \n  ✓ Mouse events (optional)\
     \n\n  Recommended terminals:\
     \n    • macOS: iTerm2, Warp, Kitty, Alacritty\
     \n    • Linux: Kitty, Alacritty, WezTerm\
     \n    • Windows: Windows Terminal\
     \n\n  If colors look wrong, try:\
     \n    export TERM=xterm-256color".to_string()
}

fn mcp_text() -> String {
    let config_path = dirs::config_dir()
        .map(|d| d.join("smartcode").join("mcp.json"))
        .unwrap_or_default();
    let project_path = std::path::Path::new(".smartcode/mcp.json");
    let has_global = config_path.exists();
    let has_project = project_path.exists();
    format!(
        "MCP Server Configuration:\n\
         \n  {} Global config: {}\
         \n  {} Project config: .smartcode/mcp.json\
         \n\n  To add an MCP server, create or edit the config file:\
         \n  {{\
         \n    \"mcpServers\": {{\
         \n      \"server-name\": {{\
         \n        \"command\": \"npx\",\
         \n        \"args\": [\"-y\", \"@modelcontextprotocol/server-name\"]\
         \n      }}\
         \n    }}\
         \n  }}",
        if has_global { "✓" } else { "—" }, config_path.display(),
        if has_project { "✓" } else { "—" },
    )
}

fn list_recent_sessions() -> String {
    use crate::session::SessionStorage;
    match SessionStorage::list_sessions_default() {
        Ok(sessions) => {
            if sessions.is_empty() {
                return String::new();
            }
            sessions
                .iter()
                .take(10)
                .map(|s| format!("  {}", s))
                .collect::<Vec<_>>()
                .join("\n")
        }
        Err(_) => String::new(),
    }
}

/// 供 App 直接调用的 doctor 文本（公开版本）
pub fn doctor_text_public() -> String {
    doctor_text()
}

fn doctor_text() -> String {
    let mut checks = Vec::new();

    // ── API Keys ──
    checks.push("API Keys:".to_string());
    let anthropic_key = std::env::var("ANTHROPIC_API_KEY").ok();
    let openai_key = std::env::var("OPENAI_API_KEY").ok();
    checks.push(format!("  {} ANTHROPIC_API_KEY{}",
        if anthropic_key.is_some() { "✓" } else { "✗" },
        anthropic_key.as_ref().map(|k| format!(" ({}...)", &k[..k.len().min(8)])).unwrap_or_default()
    ));
    checks.push(format!("  {} OPENAI_API_KEY{}",
        if openai_key.is_some() { "✓" } else { "✗" },
        openai_key.as_ref().map(|k| format!(" ({}...)", &k[..k.len().min(8)])).unwrap_or_default()
    ));

    // ── Tools ──
    checks.push(String::new());
    checks.push("Development Tools:".to_string());

    let tool_checks: Vec<(&str, &str, &[&str])> = vec![
        ("Git", "git", &["--version"]),
        ("GitHub CLI (gh)", "gh", &["--version"]),
        ("Cargo", "cargo", &["--version"]),
        ("Node.js", "node", &["--version"]),
        ("Python", "python3", &["--version"]),
        ("npm", "npm", &["--version"]),
    ];

    for (name, cmd, args) in &tool_checks {
        let output = std::process::Command::new(cmd)
            .args(*args)
            .output();
        let (ok, version) = match output {
            Ok(o) if o.status.success() => {
                let ver = String::from_utf8_lossy(&o.stdout).trim().to_string();
                let short_ver = ver.lines().next().unwrap_or("").to_string();
                (true, Some(short_ver))
            }
            _ => (false, None),
        };
        checks.push(format!("  {} {}{}",
            if ok { "✓" } else { "✗" }, name,
            version.map(|v| format!(" — {}", v)).unwrap_or_default()
        ));
    }

    // ── Project ──
    checks.push(String::new());
    checks.push("Project:".to_string());

    // 检查是否在 git 仓库内
    let in_git_repo = std::process::Command::new("git")
        .args(["rev-parse", "--is-inside-work-tree"])
        .output()
        .map_or(false, |o| o.status.success());
    checks.push(format!("  {} Git repository", if in_git_repo { "✓" } else { "✗" }));

    // SMARTCODE.md / SMARTCODE.md
    let has_smartcode_md = std::path::Path::new("SMARTCODE.md").exists()
        || std::path::Path::new("SMARTCODE.md").exists();
    checks.push(format!("  {} SMARTCODE.md / SMARTCODE.md", if has_smartcode_md { "✓" } else { "—" }));

    // .smartcode 项目目录
    let project_dir = std::path::Path::new(".smartcode").exists();
    checks.push(format!("  {} .smartcode/ directory", if project_dir { "✓" } else { "—" }));

    // 检查配置目录
    let config_dir = dirs::config_dir()
        .map(|d| d.join("smartcode"))
        .map_or(false, |d| d.exists());
    checks.push(format!("  {} User config dir", if config_dir { "✓" } else { "—" }));

    // ── System ──
    checks.push(String::new());
    checks.push("System:".to_string());
    checks.push(format!("  ✓ OS: {} {}", std::env::consts::OS, std::env::consts::ARCH));
    checks.push(format!("  ✓ CWD: {}", std::env::current_dir().unwrap_or_default().display()));

    format!("─── 环境诊断 / Environment Diagnostics ───\n\n{}", checks.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_help_command() {
        assert!(matches!(handle_slash_command("/help"), SlashResult::Handled(_)));
        assert!(matches!(handle_slash_command("/h"), SlashResult::Handled(_)));
    }

    #[test]
    fn test_quit_command() {
        assert!(matches!(handle_slash_command("/quit"), SlashResult::Action(SlashAction::Quit)));
        assert!(matches!(handle_slash_command("/exit"), SlashResult::Action(SlashAction::Quit)));
        assert!(matches!(handle_slash_command("/q"), SlashResult::Action(SlashAction::Quit)));
    }

    #[test]
    fn test_clear_command() {
        assert!(matches!(handle_slash_command("/clear"), SlashResult::Action(SlashAction::Clear)));
    }

    #[test]
    fn test_compact_command() {
        assert!(matches!(handle_slash_command("/compact"), SlashResult::Action(SlashAction::Compact)));
    }

    #[test]
    fn test_theme_command() {
        assert!(matches!(handle_slash_command("/theme"), SlashResult::Action(SlashAction::ToggleTheme)));
    }

    #[test]
    fn test_not_slash_command() {
        assert!(matches!(handle_slash_command("hello"), SlashResult::NotSlashCommand));
    }

    #[test]
    fn test_empty_input() {
        assert!(matches!(handle_slash_command(""), SlashResult::NotSlashCommand));
    }

    #[test]
    fn test_leading_whitespace() {
        assert!(matches!(handle_slash_command("  /help"), SlashResult::Handled(_)));
    }

    #[test]
    fn test_lang_command_no_args() {
        let result = handle_slash_command("/lang");
        assert!(matches!(result, SlashResult::Handled(_)));
    }

    #[test]
    fn test_lang_command_switch() {
        let result = handle_slash_command("/lang en");
        assert!(matches!(result, SlashResult::Handled(_)));
        if let SlashResult::Handled(msg) = result {
            assert!(msg.contains("English"));
        }
        // 恢复
        i18n::set_language(Language::Chinese);
    }

    #[test]
    fn test_lang_command_unknown() {
        let result = handle_slash_command("/lang fr");
        assert!(matches!(result, SlashResult::Handled(_)));
    }

    #[test]
    fn test_cost_command() {
        assert!(matches!(handle_slash_command("/cost"), SlashResult::Action(SlashAction::ShowCost)));
    }

    #[test]
    fn test_config_command() {
        assert!(matches!(handle_slash_command("/config"), SlashResult::Handled(_)));
    }

    #[test]
    fn test_model_without_args() {
        assert!(matches!(handle_slash_command("/model"), SlashResult::Handled(_)));
    }

    #[test]
    fn test_model_with_args() {
        let result = handle_slash_command("/model gpt-4");
        assert!(matches!(result, SlashResult::Action(SlashAction::SwitchModel(_))));
        if let SlashResult::Action(SlashAction::SwitchModel(m)) = result {
            assert_eq!(m, "gpt-4");
        }
    }

    #[test]
    fn test_permissions_command() {
        assert!(matches!(handle_slash_command("/permissions"), SlashResult::Handled(_)));
    }

    #[test]
    fn test_tasks_command() {
        assert!(matches!(handle_slash_command("/tasks"), SlashResult::Handled(_)));
    }

    #[test]
    fn test_resume_without_args() {
        assert!(matches!(handle_slash_command("/resume"), SlashResult::Handled(_)));
    }

    #[test]
    fn test_diff_command() {
        assert!(matches!(handle_slash_command("/diff"), SlashResult::Skill { .. }));
    }

    #[test]
    fn test_doctor_command() {
        assert!(matches!(handle_slash_command("/doctor"), SlashResult::Action(SlashAction::Doctor)));
    }

    #[test]
    fn test_export_no_args() {
        // Default format is md
        assert!(matches!(handle_slash_command("/export"), SlashResult::Action(SlashAction::Export(_))));
    }

    #[test]
    fn test_export_with_format() {
        assert!(matches!(handle_slash_command("/export md"), SlashResult::Action(SlashAction::Export(_))));
        assert!(matches!(handle_slash_command("/export txt"), SlashResult::Action(SlashAction::Export(_))));
    }

    #[test]
    fn test_export_invalid_format() {
        assert!(matches!(handle_slash_command("/export pdf"), SlashResult::Handled(_)));
    }

    #[test]
    fn test_fast_command() {
        assert!(matches!(handle_slash_command("/fast"), SlashResult::Action(SlashAction::ToggleFast)));
    }

    #[test]
    fn test_resume_no_args_lists_sessions() {
        let result = handle_slash_command("/resume");
        // Should return Handled with session list (or empty message)
        assert!(matches!(result, SlashResult::Handled(_)));
    }

    #[test]
    fn test_resume_with_id() {
        let result = handle_slash_command("/resume abc123");
        assert!(matches!(result, SlashResult::Action(SlashAction::Resume(_))));
        if let SlashResult::Action(SlashAction::Resume(id)) = result {
            assert_eq!(id, "abc123");
        }
    }

    #[test]
    fn test_unknown_command_becomes_skill() {
        let result = handle_slash_command("/commit -m test");
        assert!(matches!(result, SlashResult::Skill { .. }));
        if let SlashResult::Skill { name, args } = result {
            assert_eq!(name, "commit");
            assert_eq!(args, "-m test");
        }
    }

    #[test]
    fn test_skill_with_args() {
        let result = handle_slash_command("/review-pr 123");
        assert!(matches!(result, SlashResult::Skill { .. }));
        if let SlashResult::Skill { name, args } = result {
            assert_eq!(name, "review-pr");
            assert_eq!(args, "123");
        }
    }

    #[test]
    fn test_help_text_changes_with_language() {
        i18n::set_language(Language::Chinese);
        let zh = help_text();
        assert!(zh.contains("内置命令"));

        i18n::set_language(Language::English);
        let en = help_text();
        assert!(en.contains("Built-in Commands"));

        // 恢复
        i18n::set_language(Language::Chinese);
    }

    #[test]
    fn test_builtin_commands_list() {
        assert!(!BUILTIN_COMMANDS.is_empty());
        // 每个命令都有描述
        for (cmd, desc) in BUILTIN_COMMANDS {
            assert!(!cmd.is_empty());
            assert!(!desc.is_empty());
        }
    }

    #[test]
    fn test_rewind_no_args() {
        let result = handle_slash_command("/rewind");
        assert!(matches!(result, SlashResult::Action(SlashAction::Rewind(0))));
    }

    #[test]
    fn test_rewind_with_index() {
        let result = handle_slash_command("/rewind 5");
        assert!(matches!(result, SlashResult::Action(SlashAction::Rewind(5))));
    }

    #[test]
    fn test_rewind_invalid_args() {
        let result = handle_slash_command("/rewind abc");
        assert!(matches!(result, SlashResult::Handled(_)));
    }
}
