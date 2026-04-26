//! English translations

/// Get English text by key. Returns None if not translated.
pub fn get(key: &str) -> Option<&'static str> {
    let text = match key {
        // General
        "app.name" => "SmartCode",
        "app.subtitle" => "AI-Powered Coding Assistant",
        "welcome" => "SmartCode — AI-Powered Coding Assistant",
        "shortcuts.hint" => "Ctrl+C quit | Enter send | ↑↓ scroll",

        // Input
        "input.title" => " Input (Enter send | ↑↓ history | Tab complete | Ctrl+R search) ",
        "input.waiting" => " Waiting for response... ",
        "input.search" => "Ctrl+R search",
        "input.search.match" => "match",
        "input.search.no_match" => "no match",
        "input.tab_complete" => "Tab complete",

        // Chat
        "chat.thinking" => "Thinking...",
        "chat.cancelled" => "── Cancelled ──",
        "chat.cleared" => "── Chat cleared ──",
        "chat.collapsed" => "collapsed",
        "chat.lines" => "lines",

        // Status bar
        "status.input_tokens" => "in",
        "status.output_tokens" => "out",
        "status.messages" => "msgs",
        "status.plan_mode" => "Plan Mode",

        // Permissions
        "perm.title" => " Permission Required ",
        "perm.allow" => "Allow",
        "perm.deny" => "Deny",
        "perm.always_allow" => "Always Allow (this session)",
        "perm.permanent_allow" => "Permanently Allow",
        "perm.hint" => "(↑↓ select | Enter confirm | Y allow | N deny | Esc cancel)",
        "perm.tool" => "Tool",
        "perm.file" => "File",
        "perm.command" => "Command",
        "perm.params" => "Params",

        // Slash commands
        "cmd.help.title" => "SmartCode — AI-Powered Coding Assistant",
        "cmd.language.switched" => "Language switched to",
        "cmd.language.unknown" => "Unknown language. Supported: zh (Chinese), en (English)",
        "cmd.model.usage" => "Usage: /model <model_name>\nExample: /model smartcode-sonnet-4-20250514",
        "cmd.resume.usage" => "Usage: /resume <session_id> or /resume list",
        "cmd.developing" => "Feature under development",

        // Command descriptions
        "cmd.clear.desc" => "Clear conversation history",
        "cmd.compact.desc" => "Compact conversation context",
        "cmd.cost.desc" => "Show session cost statistics",
        "cmd.model.desc" => "Switch or view current model",
        "cmd.config.desc" => "Open configuration settings",
        "cmd.doctor.desc" => "Check system environment and dependencies",
        "cmd.permissions.desc" => "Manage tool permissions",
        "cmd.resume.desc" => "Resume a previous session",
        "cmd.session.desc" => "Manage sessions (list/switch/delete)",
        "cmd.context.desc" => "View current context information",
        "cmd.diff.desc" => "View code changes in this session",
        "cmd.export.desc" => "Export conversation history",
        "cmd.theme.desc" => "Switch UI theme",
        "cmd.vim.desc" => "Toggle Vim editing mode",
        "cmd.fast.desc" => "Toggle fast mode (use faster model)",
        "cmd.memory.desc" => "Manage project memory files",
        "cmd.plan.desc" => "Toggle plan mode",
        "cmd.hooks.desc" => "Manage hook configurations",
        "cmd.mcp.desc" => "Manage MCP server connections",
        "cmd.files.desc" => "View files involved in session",
        "cmd.status.desc" => "Show system status information",
        "cmd.skills.desc" => "List available skills/plugins",
        "cmd.usage.desc" => "Show API usage statistics",
        "cmd.branch.desc" => "Create or switch Git branches",
        "cmd.rewind.desc" => "Rewind to a previous conversation state",
        "cmd.exit.desc" => "Exit SmartCode",
        "cmd.copy.desc" => "Copy latest reply to clipboard",
        "cmd.plugin.desc" => "Manage plugins",
        "cmd.agents.desc" => "Manage and view agents",
        "cmd.tasks.desc" => "View background task status",
        "cmd.effort.desc" => "Set reasoning effort level",
        "cmd.stats.desc" => "Show session statistics",

        // Screens
        "screen.welcome.title" => "Welcome to SmartCode",
        "screen.welcome.subtitle" => "AI-powered coding assistant for efficient development",
        "screen.doctor.title" => "Environment Check",
        "screen.doctor.checking" => "Checking...",
        "screen.doctor.pass" => "Pass",
        "screen.doctor.fail" => "Fail",
        "screen.settings.title" => "Settings",

        // Components
        "comp.spinner.default" => "Loading...",
        "comp.dialog.confirm" => "Confirm",
        "comp.dialog.cancel" => "Cancel",
        "comp.dialog.yes" => "Yes",
        "comp.dialog.no" => "No",
        "comp.notification.info" => "Info",
        "comp.notification.warn" => "Warning",
        "comp.notification.error" => "Error",

        // Keybinding hints
        "kb.submit" => "Enter to send",
        "kb.cancel" => "Ctrl+C to cancel",
        "kb.newline" => "Shift+Enter for new line",
        "kb.history_prev" => "↑ Previous history",
        "kb.history_next" => "↓ Next history",

        // Error
        "err.prefix" => "Error",

        // Welcome banner
        "banner.subtitle" => " — AI Coding Assistant",
        "banner.desc1" => "  Your terminal-native AI pair programmer.",
        "banner.desc2" => "  Read, edit, search, and run commands — all through natural language.",
        "banner.model" => "  Model   ",
        "banner.dir" => "  Dir     ",
        "banner.branch" => "  Branch  ",
        "banner.config" => "  Config  ",
        "banner.press" => "  Press ",
        "banner.shortcut_hint" => " for shortcuts  ",
        "banner.cmd_hint" => " for commands",

        // TUI messages
        "tui.calling" => "Calling",
        "tui.model_switched" => "Model switched to",
        "tui.chat_rewound" => "Conversation rewound, {} messages kept.",
        "tui.chat_empty" => "Conversation is empty, cannot export.",
        "tui.exported" => "Exported to: {}",
        "tui.export_failed" => "Export failed: {}",
        "tui.resumed" => "Resumed {} messages.",
        "tui.resume_failed" => "Failed to resume session: {}",
        "tui.fast_mode" => "Fast mode",
        "tui.custom_input" => "Custom input",

        _ => return None,
    };
    Some(text)
}
