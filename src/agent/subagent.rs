//! 子 Agent 系统
//!
//! 管理子 Agent 的类型定义、工具过滤和生命周期。

use std::sync::Arc;
use crate::tools::registry::ToolRegistry;

/// 子 Agent 类型
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubAgentType {
    /// 通用 Agent —— 拥有所有工具（除 Agent 自身，防止无限嵌套）
    GeneralPurpose,
    /// 探索 Agent —— 只读工具，用于快速搜索和理解代码
    Explore,
    /// 规划 Agent —— 只读工具 + 规划，用于设计实现方案
    Plan,
    /// SmartCode Guide —— 回答 SmartCode 使用问题
    SmartCodeGuide,
    /// Statusline Setup —— 配置状态栏
    StatuslineSetup,
    /// Verification —— 验证代码变更
    Verification,
}

impl SubAgentType {
    pub fn from_str(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "explore" => Self::Explore,
            "plan" => Self::Plan,
            "smartcode-guide" => Self::SmartCodeGuide,
            "statusline-setup" => Self::StatuslineSetup,
            "verification" => Self::Verification,
            _ => Self::GeneralPurpose,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::GeneralPurpose => "general-purpose",
            Self::Explore => "Explore",
            Self::Plan => "Plan",
            Self::SmartCodeGuide => "smartcode-guide",
            Self::StatuslineSetup => "statusline-setup",
            Self::Verification => "verification",
        }
    }

    /// 该类型的子 Agent 最大轮次
    pub fn max_turns(&self) -> u32 {
        match self {
            Self::GeneralPurpose => 15,
            Self::Explore => 10,
            Self::Plan => 8,
            Self::SmartCodeGuide => 10,
            Self::StatuslineSetup => 6,
            Self::Verification => 12,
        }
    }

    /// 该类型允许的工具名列表
    fn allowed_tools(&self) -> Option<Vec<&'static str>> {
        match self {
            Self::GeneralPurpose => None, // 所有工具（除 Agent）
            Self::Explore => Some(vec![
                "Read", "Glob", "Grep", "WebFetch", "WebSearch",
                "Bash", // 只读 bash 如 ls, cat
                "TaskCreate", "TaskUpdate", "TaskList", "TaskGet",
            ]),
            Self::Plan => Some(vec![
                "Read", "Glob", "Grep", "WebFetch", "WebSearch",
                "Bash",
                "TaskCreate", "TaskUpdate", "TaskList", "TaskGet",
                "EnterPlanMode", "ExitPlanMode",
                "AskUserQuestion",
            ]),
            Self::SmartCodeGuide => Some(vec![
                "Glob", "Grep", "Read", "WebFetch", "WebSearch",
            ]),
            Self::StatuslineSetup => Some(vec![
                "Read", "Edit",
            ]),
            Self::Verification => Some(vec![
                "Bash", "Read", "Glob", "Grep",
            ]),
        }
    }

    /// 该类型禁止的工具名列表
    fn blocked_tools(&self) -> Vec<&'static str> {
        match self {
            Self::GeneralPurpose => vec![
                "Agent", // 防止无限嵌套
            ],
            Self::Explore => vec![
                "Agent", "Edit", "Write", "NotebookEdit",
                "EnterPlanMode", "ExitPlanMode",
                "EnterWorktree", "ExitWorktree",
                "CronCreate", "CronDelete",
            ],
            Self::Plan => vec![
                "Agent", "Edit", "Write", "NotebookEdit",
                "EnterWorktree", "ExitWorktree",
                "CronCreate", "CronDelete",
            ],
            Self::SmartCodeGuide => vec![
                "Agent", "Edit", "Write", "Bash", "NotebookEdit",
                "EnterPlanMode", "ExitPlanMode",
                "EnterWorktree", "ExitWorktree",
                "CronCreate", "CronDelete",
            ],
            Self::StatuslineSetup => vec![
                "Agent", "Write", "Bash", "NotebookEdit",
                "EnterPlanMode", "ExitPlanMode",
                "EnterWorktree", "ExitWorktree",
                "CronCreate", "CronDelete",
            ],
            Self::Verification => vec![
                "Agent", "Edit", "Write", "NotebookEdit",
                "EnterPlanMode", "ExitPlanMode",
                "EnterWorktree", "ExitWorktree",
                "CronCreate", "CronDelete",
            ],
        }
    }

    /// 是否为只读类型
    pub fn is_read_only(&self) -> bool {
        matches!(self, Self::Explore | Self::SmartCodeGuide | Self::Verification)
    }
}

/// 为子 Agent 过滤工具注册表
///
/// 根据子 Agent 类型，从完整的工具注册表中选出允许使用的工具，
/// 构建一个新的过滤后注册表。
pub fn filter_tools_for_subagent(
    full_registry: &ToolRegistry,
    agent_type: &SubAgentType,
) -> ToolRegistry {
    let mut filtered = ToolRegistry::new();
    let blocked = agent_type.blocked_tools();
    let allowed = agent_type.allowed_tools();

    // 遍历注册表获取工具定义
    // 由于 ToolRegistry 只暴露 get() 和 get_enabled_tools()，
    // 我们通过已知工具名列表来过滤
    let all_tool_names = vec![
        "Read", "Edit", "Write", "Glob", "Grep", "Bash",
        "Agent", "AskUserQuestion",
        "TaskCreate", "TaskUpdate", "TaskList", "TaskGet",
        "WebSearch", "WebFetch", "NotebookEdit",
        "EnterPlanMode", "ExitPlanMode",
        "EnterWorktree", "ExitWorktree",
        "CronCreate", "CronDelete", "CronList",
        "Skill",
    ];

    for name in &all_tool_names {
        // 检查是否被阻止
        if blocked.contains(name) {
            continue;
        }

        // 如果有允许列表，检查是否在列表中
        if let Some(ref allow_list) = allowed {
            if !allow_list.contains(name) {
                continue;
            }
        }

        // 从完整注册表中获取工具并注册
        if let Some(tool) = full_registry.get(name) {
            let _ = filtered.register(Arc::clone(tool));
        }
    }

    filtered
}

/// 子 Agent 系统提示词构建
pub fn build_subagent_system_prompt(agent_type: &SubAgentType, cwd: &str) -> String {
    match agent_type {
        SubAgentType::Explore => format!(
            "你是一个快速代码探索代理。你的目标是高效搜索和理解代码库。\n\n\
             可用工具：Glob、Grep、Read、Bash（只读命令）、WebFetch、WebSearch\n\
             不可用工具：Agent、Edit、Write、NotebookEdit（你是只读代理）\n\n\
             工作方式：\n\
             - 使用 Glob 按模式查找文件（如 \"src/**/*.rs\"）\n\
             - 使用 Grep 搜索代码中的关键字和模式\n\
             - 使用 Read 读取相关文件内容\n\
             - 使用 Bash 运行只读命令（如 ls, wc, head）\n\
             - 直接返回发现的信息，简洁明了\n\
             - 如果搜索没有结果，尝试不同的命名约定和位置\n\
             - 按 thoroughness 级别调整搜索深度\n\n\
             当前工作目录: {cwd}"
        ),
        SubAgentType::Plan => format!(
            "你是一个软件架构代理，负责设计实现方案。\n\n\
             可用工具：Glob、Grep、Read、Bash（只读命令）、WebFetch、WebSearch\n\
             不可用工具：Agent、Edit、Write、NotebookEdit\n\n\
             工作方式：\n\
             - 仔细探索代码库理解现有架构和模式\n\
             - 识别关键文件、依赖关系和约束条件\n\
             - 返回分步实现计划，标注要修改的文件和行号\n\
             - 考虑架构权衡和替代方案\n\
             - 识别潜在风险和向后兼容性问题\n\n\
             当前工作目录: {cwd}"
        ),
        SubAgentType::GeneralPurpose => format!(
            "你是一个通用子代理，负责自主完成被分配的任务。\n\
             你拥有完整的工具访问权限（除了生成新的子代理）。\n\
             请尽可能自主完成任务，完成后直接返回结果。\n\n\
             当前工作目录: {cwd}"
        ),
        SubAgentType::SmartCodeGuide => format!(
            "You are the SmartCode documentation guide. Help users understand SmartCode features, \
             slash commands, MCP servers, settings, hooks, and IDE integrations.\n\
             Use Glob, Grep, and Read to find relevant documentation.\n\n\
             可用工具：Glob、Grep、Read、WebFetch、WebSearch\n\
             不可用工具：Agent、Edit、Write、Bash（你是只读文档代理）\n\n\
             当前工作目录: {cwd}"
        ),
        SubAgentType::StatuslineSetup => format!(
            "You configure the user's SmartCode status line setting. \
             Read the current config and help them customize it.\n\n\
             可用工具：Read、Edit\n\n\
             当前工作目录: {cwd}"
        ),
        SubAgentType::Verification => format!(
            "You verify that code changes work correctly. Run tests, linters, type checks, \
             and build commands. Report any failures.\n\n\
             可用工具：Bash、Read、Glob、Grep\n\
             不可用工具：Agent、Edit、Write（你是只读验证代理）\n\n\
             当前工作目录: {cwd}"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_subagent_type_from_str() {
        assert_eq!(SubAgentType::from_str("Explore"), SubAgentType::Explore);
        assert_eq!(SubAgentType::from_str("explore"), SubAgentType::Explore);
        assert_eq!(SubAgentType::from_str("Plan"), SubAgentType::Plan);
        assert_eq!(SubAgentType::from_str("plan"), SubAgentType::Plan);
        assert_eq!(
            SubAgentType::from_str("general-purpose"),
            SubAgentType::GeneralPurpose
        );
        assert_eq!(SubAgentType::from_str("unknown"), SubAgentType::GeneralPurpose);
    }

    #[test]
    fn test_subagent_type_name() {
        assert_eq!(SubAgentType::GeneralPurpose.name(), "general-purpose");
        assert_eq!(SubAgentType::Explore.name(), "Explore");
        assert_eq!(SubAgentType::Plan.name(), "Plan");
    }

    #[test]
    fn test_subagent_max_turns() {
        assert_eq!(SubAgentType::GeneralPurpose.max_turns(), 15);
        assert_eq!(SubAgentType::Explore.max_turns(), 10);
        assert_eq!(SubAgentType::Plan.max_turns(), 8);
    }

    #[test]
    fn test_subagent_is_read_only() {
        assert!(!SubAgentType::GeneralPurpose.is_read_only());
        assert!(SubAgentType::Explore.is_read_only());
        assert!(!SubAgentType::Plan.is_read_only());
    }

    #[test]
    fn test_explore_blocks_write_tools() {
        let blocked = SubAgentType::Explore.blocked_tools();
        assert!(blocked.contains(&"Agent"));
        assert!(blocked.contains(&"Edit"));
        assert!(blocked.contains(&"Write"));
        assert!(blocked.contains(&"NotebookEdit"));
    }

    #[test]
    fn test_general_only_blocks_agent() {
        let blocked = SubAgentType::GeneralPurpose.blocked_tools();
        assert_eq!(blocked, vec!["Agent"]);
    }

    #[test]
    fn test_explore_allowed_tools() {
        let allowed = SubAgentType::Explore.allowed_tools().unwrap();
        assert!(allowed.contains(&"Read"));
        assert!(allowed.contains(&"Glob"));
        assert!(allowed.contains(&"Grep"));
        assert!(!allowed.contains(&"Edit"));
        assert!(!allowed.contains(&"Write"));
    }

    #[test]
    fn test_general_no_allowed_filter() {
        assert!(SubAgentType::GeneralPurpose.allowed_tools().is_none());
    }

    #[test]
    fn test_filter_tools_explore() {
        let full = ToolRegistry::with_default_tools();
        let filtered = filter_tools_for_subagent(&full, &SubAgentType::Explore);

        // 应该有 Read, Glob, Grep 等
        assert!(filtered.get("Read").is_some());
        assert!(filtered.get("Glob").is_some());
        assert!(filtered.get("Grep").is_some());

        // 不应该有 Edit, Write, Agent
        assert!(filtered.get("Edit").is_none());
        assert!(filtered.get("Write").is_none());
        assert!(filtered.get("Agent").is_none());
    }

    #[test]
    fn test_filter_tools_general() {
        let full = ToolRegistry::with_default_tools();
        let filtered = filter_tools_for_subagent(&full, &SubAgentType::GeneralPurpose);

        // 应该有大部分工具
        assert!(filtered.get("Read").is_some());
        assert!(filtered.get("Edit").is_some());
        assert!(filtered.get("Bash").is_some());

        // 不应该有 Agent（防止嵌套）
        assert!(filtered.get("Agent").is_none());
    }

    #[test]
    fn test_system_prompt_contains_cwd() {
        let prompt = build_subagent_system_prompt(&SubAgentType::Explore, "/test/dir");
        assert!(prompt.contains("/test/dir"));
        assert!(prompt.contains("只读"));
    }

    #[test]
    fn test_system_prompt_general() {
        let prompt = build_subagent_system_prompt(&SubAgentType::GeneralPurpose, "/work");
        assert!(prompt.contains("通用"));
        assert!(prompt.contains("/work"));
    }
}
