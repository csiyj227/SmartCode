//! 中文翻译

/// 根据键获取中文文本
///
/// 如果键未找到，返回 "???" 表示缺失翻译。
pub fn get(key: &str) -> &'static str {
    match key {
        // 通用
        "app.name" => "SmartCode",
        "app.subtitle" => "AI 驱动的编程助手",
        "welcome" => "SmartCode — AI 驱动的编程助手",
        "shortcuts.hint" => "Ctrl+C 退出 | Enter 发送 | ↑↓ 滚动",

        // 输入框
        "input.title" => " 输入 (Enter 发送 | ↑↓ 历史 | Tab 补全 | Ctrl+R 搜索) ",
        "input.waiting" => " 等待响应中... ",
        "input.search" => "Ctrl+R 搜索",
        "input.search.match" => "匹配",
        "input.search.no_match" => "无匹配",
        "input.tab_complete" => "Tab 补全",

        // 聊天
        "chat.thinking" => "思考中...",
        "chat.cancelled" => "── 已取消 ──",
        "chat.cleared" => "── 对话已清空 ──",
        "chat.collapsed" => "已折叠",
        "chat.lines" => "行",

        // 状态栏
        "status.input_tokens" => "输入",
        "status.output_tokens" => "输出",
        "status.messages" => "条",
        "status.plan_mode" => "计划模式",

        // 权限
        "perm.title" => " 权限确认 ",
        "perm.allow" => "允许",
        "perm.deny" => "拒绝",
        "perm.always_allow" => "始终允许（本次会话）",
        "perm.permanent_allow" => "永久允许",
        "perm.hint" => "(↑↓ 选择 | Enter 确认 | Y 允许 | N 拒绝 | Esc 取消)",
        "perm.tool" => "工具",
        "perm.file" => "文件",
        "perm.command" => "命令",
        "perm.params" => "参数",

        // 斜杠命令
        "cmd.help.title" => "SmartCode — AI 驱动的编程助手",
        "cmd.language.switched" => "语言已切换为",
        "cmd.language.unknown" => "未知语言。支持: zh (中文), en (English)",
        "cmd.model.usage" => "用法: /model <模型名称>\n例如: /model smartcode-sonnet-4-20250514",
        "cmd.resume.usage" => "用法: /resume <session_id> 或 /resume list",
        "cmd.developing" => "功能开发中",

        // 命令描述
        "cmd.clear.desc" => "清空对话历史",
        "cmd.compact.desc" => "压缩对话上下文",
        "cmd.cost.desc" => "显示本次会话费用统计",
        "cmd.model.desc" => "切换或查看当前模型",
        "cmd.config.desc" => "打开配置设置",
        "cmd.doctor.desc" => "检查系统环境和依赖",
        "cmd.permissions.desc" => "管理工具权限",
        "cmd.resume.desc" => "恢复之前的会话",
        "cmd.session.desc" => "管理会话（列表/切换/删除）",
        "cmd.context.desc" => "查看当前上下文信息",
        "cmd.diff.desc" => "查看本次会话的代码变更",
        "cmd.export.desc" => "导出对话记录",
        "cmd.theme.desc" => "切换界面主题",
        "cmd.vim.desc" => "切换 Vim 编辑模式",
        "cmd.fast.desc" => "切换快速模式（使用更快的模型）",
        "cmd.memory.desc" => "管理项目记忆文件",
        "cmd.plan.desc" => "切换计划模式",
        "cmd.hooks.desc" => "管理钩子配置",
        "cmd.mcp.desc" => "管理 MCP 服务器连接",
        "cmd.files.desc" => "查看会话中涉及的文件",
        "cmd.status.desc" => "显示系统状态信息",
        "cmd.skills.desc" => "列出可用的技能/插件",
        "cmd.usage.desc" => "显示 API 用量统计",
        "cmd.branch.desc" => "创建或切换 Git 分支",
        "cmd.rewind.desc" => "回退到之前的对话状态",
        "cmd.exit.desc" => "退出 SmartCode",
        "cmd.copy.desc" => "复制最近的回复到剪贴板",
        "cmd.plugin.desc" => "管理插件",
        "cmd.agents.desc" => "管理和查看代理",
        "cmd.tasks.desc" => "查看后台任务状态",
        "cmd.effort.desc" => "设置推理努力程度",
        "cmd.stats.desc" => "显示会话统计信息",

        // 屏幕/页面
        "screen.welcome.title" => "欢迎使用 SmartCode",
        "screen.welcome.subtitle" => "AI 驱动的编程助手，让编码更高效",
        "screen.doctor.title" => "环境检查",
        "screen.doctor.checking" => "正在检查...",
        "screen.doctor.pass" => "通过",
        "screen.doctor.fail" => "未通过",
        "screen.settings.title" => "设置",

        // 组件
        "comp.spinner.default" => "加载中...",
        "comp.dialog.confirm" => "确认",
        "comp.dialog.cancel" => "取消",
        "comp.dialog.yes" => "是",
        "comp.dialog.no" => "否",
        "comp.notification.info" => "提示",
        "comp.notification.warn" => "警告",
        "comp.notification.error" => "错误",

        // 快捷键提示
        "kb.submit" => "Enter 发送",
        "kb.cancel" => "Ctrl+C 取消",
        "kb.newline" => "Shift+Enter 换行",
        "kb.history_prev" => "↑ 上一条历史",
        "kb.history_next" => "↓ 下一条历史",

        // 错误
        "err.prefix" => "错误",

        // 欢迎横幅
        "banner.subtitle" => " — AI 编程助手",
        "banner.desc1" => "  终端原生的 AI 结对编程工具。",
        "banner.desc2" => "  阅读、编辑、搜索、执行命令 —— 用自然语言完成一切。",
        "banner.model" => "  模型   ",
        "banner.dir" => "  目录   ",
        "banner.branch" => "  分支   ",
        "banner.config" => "  配置   ",
        "banner.press" => "  按 ",
        "banner.shortcut_hint" => " 查看快捷键  ",
        "banner.cmd_hint" => " 查看命令",

        // TUI 消息
        "tui.calling" => "调用",
        "tui.model_switched" => "模型已切换为",
        "tui.chat_rewound" => "对话已回退，保留 {} 条消息。",
        "tui.chat_empty" => "对话为空，无法导出。",
        "tui.exported" => "已导出到: {}",
        "tui.export_failed" => "导出失败: {}",
        "tui.resumed" => "已恢复 {} 条消息。",
        "tui.resume_failed" => "恢复会话失败: {}",
        "tui.fast_mode" => "快速模式",
        "tui.custom_input" => "自定义输入",

        _ => "???",
    }
}
