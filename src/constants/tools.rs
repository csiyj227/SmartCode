//! 工具名常量与限制
//!
//! 定义所有内置工具的名称标识符及各项数值限制。

// ============================================================
// 工具名常量
// ============================================================

/// Bash 命令执行工具
pub const TOOL_BASH: &str = "Bash";
/// 文件读取工具
pub const TOOL_FILE_READ: &str = "Read";
/// 文件写入工具
pub const TOOL_FILE_WRITE: &str = "Write";
/// 文件编辑工具（差异替换）
pub const TOOL_FILE_EDIT: &str = "Edit";
/// 文件名 Glob 匹配搜索
pub const TOOL_GLOB: &str = "Glob";
/// 文件内容正则搜索
pub const TOOL_GREP: &str = "Grep";
/// 子代理工具
pub const TOOL_AGENT: &str = "Agent";
/// Web 搜索
pub const TOOL_WEB_SEARCH: &str = "WebSearch";
/// Web 页面抓取
pub const TOOL_WEB_FETCH: &str = "WebFetch";
/// Jupyter Notebook 编辑
pub const TOOL_NOTEBOOK_EDIT: &str = "NotebookEdit";
/// 向用户提问
pub const TOOL_ASK_USER: &str = "AskUserQuestion";
/// 任务创建
pub const TOOL_TASK_CREATE: &str = "TaskCreate";
/// 任务更新
pub const TOOL_TASK_UPDATE: &str = "TaskUpdate";
/// 任务列表
pub const TOOL_TASK_LIST: &str = "TaskList";
/// 任务详情
pub const TOOL_TASK_GET: &str = "TaskGet";
/// MCP 工具调用
pub const TOOL_MCP: &str = "McpTool";
/// 进入计划模式
pub const TOOL_ENTER_PLAN: &str = "EnterPlanMode";
/// 退出计划模式
pub const TOOL_EXIT_PLAN: &str = "ExitPlanMode";
/// 技能调用
pub const TOOL_SKILL: &str = "Skill";
/// 定时任务创建
pub const TOOL_CRON_CREATE: &str = "CronCreate";
/// 定时任务删除
pub const TOOL_CRON_DELETE: &str = "CronDelete";
/// 定时任务列表
pub const TOOL_CRON_LIST: &str = "CronList";

// ============================================================
// 工具限制常量
// ============================================================

/// 最大文件大小（10 MB）
pub const MAX_FILE_SIZE_BYTES: usize = 10 * 1024 * 1024;
/// 搜索结果最大条数
pub const MAX_SEARCH_RESULTS: usize = 250;
/// 输出最大行数
pub const MAX_OUTPUT_LINES: usize = 2000;
/// 工具结果最大字符数
pub const MAX_TOOL_RESULT_CHARS: usize = 50_000;
/// Bash 默认超时时间（毫秒）
pub const DEFAULT_BASH_TIMEOUT_MS: u64 = 120_000;
/// Bash 最大超时时间（毫秒）
pub const MAX_BASH_TIMEOUT_MS: u64 = 600_000;
/// 默认 head 行数限制
pub const DEFAULT_HEAD_LIMIT: usize = 250;
/// PDF 最大页数
pub const MAX_PDF_PAGES: usize = 20;
/// 图片最大文件大小（20 MB）
pub const MAX_IMAGE_SIZE_BYTES: usize = 20 * 1024 * 1024;

// ============================================================
// 只读工具集合（Plan 模式下允许使用）
// ============================================================

/// Plan 模式下允许使用的只读工具列表
pub const READ_ONLY_TOOLS: &[&str] = &[
    TOOL_FILE_READ,
    TOOL_GLOB,
    TOOL_GREP,
    TOOL_WEB_SEARCH,
    TOOL_WEB_FETCH,
    TOOL_TASK_LIST,
    TOOL_TASK_GET,
    TOOL_AGENT,
    TOOL_ASK_USER,
    TOOL_CRON_LIST,
];

/// 所有内置工具名称列表
pub const ALL_BUILTIN_TOOLS: &[&str] = &[
    TOOL_BASH,
    TOOL_FILE_READ,
    TOOL_FILE_WRITE,
    TOOL_FILE_EDIT,
    TOOL_GLOB,
    TOOL_GREP,
    TOOL_AGENT,
    TOOL_WEB_SEARCH,
    TOOL_WEB_FETCH,
    TOOL_NOTEBOOK_EDIT,
    TOOL_ASK_USER,
    TOOL_TASK_CREATE,
    TOOL_TASK_UPDATE,
    TOOL_TASK_LIST,
    TOOL_TASK_GET,
    TOOL_MCP,
    TOOL_ENTER_PLAN,
    TOOL_EXIT_PLAN,
    TOOL_SKILL,
    TOOL_CRON_CREATE,
    TOOL_CRON_DELETE,
    TOOL_CRON_LIST,
];

/// 判断工具名是否为只读工具
pub fn is_read_only_tool(name: &str) -> bool {
    READ_ONLY_TOOLS.contains(&name)
}

/// 判断工具名是否为内置工具
pub fn is_builtin_tool(name: &str) -> bool {
    ALL_BUILTIN_TOOLS.contains(&name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_read_only_tools_contains_read() {
        assert!(READ_ONLY_TOOLS.contains(&TOOL_FILE_READ));
    }

    #[test]
    fn test_read_only_does_not_contain_write() {
        assert!(!READ_ONLY_TOOLS.contains(&TOOL_FILE_WRITE));
        assert!(!READ_ONLY_TOOLS.contains(&TOOL_BASH));
    }

    #[test]
    fn test_is_read_only_tool() {
        assert!(is_read_only_tool("Read"));
        assert!(is_read_only_tool("Glob"));
        assert!(!is_read_only_tool("Bash"));
        assert!(!is_read_only_tool("Write"));
    }

    #[test]
    fn test_is_builtin_tool() {
        assert!(is_builtin_tool("Bash"));
        assert!(is_builtin_tool("Read"));
        assert!(!is_builtin_tool("SomeCustomTool"));
    }

    #[test]
    fn test_limits_values() {
        assert_eq!(MAX_FILE_SIZE_BYTES, 10 * 1024 * 1024);
        assert_eq!(DEFAULT_BASH_TIMEOUT_MS, 120_000);
        assert_eq!(MAX_BASH_TIMEOUT_MS, 600_000);
        assert_eq!(MAX_PDF_PAGES, 20);
    }
}
