use std::collections::HashMap;
use std::sync::Arc;

use super::r#trait::Tool;
use super::bash::tool::BashTool;
use super::file_read::FileReadTool;
use super::file_edit::FileEditTool;
use super::file_write::FileWriteTool;
use super::glob::GlobTool;
use super::grep::GrepTool;
use super::agent::AgentTool;
use super::ask_user::AskUserQuestionTool;
use super::task::{TaskCreateTool, TaskUpdateTool, TaskListTool, TaskGetTool};
use super::web_search::WebSearchTool;
use super::web_fetch::WebFetchTool;
use super::notebook_edit::NotebookEditTool;
use super::plan_mode::{EnterPlanModeTool, ExitPlanModeTool};
use super::worktree::{EnterWorktreeTool, ExitWorktreeTool};
use super::cron::{CronCreateTool, CronDeleteTool, CronListTool};
use super::skill_tool::SkillTool;
use super::task_output::{TaskOutputTool, TaskStopTool};
use super::send_message::SendMessageTool;
use super::sleep_tool::SleepTool;
use super::mcp_tool::McpTool;
use super::todo_write::TodoWriteTool;
use super::memory_tool::MemoryTool;
use super::lsp_tool::LspTool;
use super::config_tool::ConfigTool;
use super::brief_tool::BriefTool;
use super::search_tool::ToolSearchTool;
use super::list_mcp_resources::ListMcpResourcesTool;
use super::read_mcp_resource::ReadMcpResourceTool;
use super::synthetic_output::SyntheticOutputTool;
use super::mcp_auth::McpAuthTool;
use super::team_create::TeamCreateTool;
use super::team_delete::TeamDeleteTool;
use super::computer_use::ComputerUseTool;
use crate::permissions::PermissionContext;

/// 工具注册中心
///
/// 管理所有可用工具的注册、查找和权限过滤。
pub struct ToolRegistry {
    tools: Vec<Arc<dyn Tool>>,
    by_name: HashMap<String, usize>,
}

impl ToolRegistry {
    pub fn new() -> Self {
        Self {
            tools: Vec::new(),
            by_name: HashMap::new(),
        }
    }

    /// 创建包含所有内置工具的注册表
    pub fn with_default_tools() -> Self {
        let mut registry = Self::new();
        // 注册所有内置工具（25 个）
        let tools: Vec<Arc<dyn Tool>> = vec![
            // 文件操作
            Arc::new(FileReadTool),
            Arc::new(FileEditTool),
            Arc::new(FileWriteTool),
            // 搜索
            Arc::new(GlobTool),
            Arc::new(GrepTool),
            // Shell
            Arc::new(BashTool::new()),
            // Agent 协作
            Arc::new(AgentTool::new()),
            // 用户交互
            Arc::new(AskUserQuestionTool),
            // 任务管理
            Arc::new(TaskCreateTool),
            Arc::new(TaskUpdateTool),
            Arc::new(TaskListTool),
            Arc::new(TaskGetTool),
            // Web
            Arc::new(WebSearchTool),
            Arc::new(WebFetchTool),
            // Notebook
            Arc::new(NotebookEditTool),
            // 计划模式
            Arc::new(EnterPlanModeTool),
            Arc::new(ExitPlanModeTool),
            // Worktree
            Arc::new(EnterWorktreeTool),
            Arc::new(ExitWorktreeTool),
            // 定时任务
            Arc::new(CronCreateTool),
            Arc::new(CronDeleteTool),
            Arc::new(CronListTool),
            // 技能
            Arc::new(SkillTool),
            // 后台任务管理
            Arc::new(TaskOutputTool),
            Arc::new(TaskStopTool),
            // Agent 消息
            Arc::new(SendMessageTool),
            // Sleep
            Arc::new(SleepTool),
            // MCP
            Arc::new(McpTool),
            // Todo
            Arc::new(TodoWriteTool),
            // Memory
            Arc::new(MemoryTool),
            // LSP
            Arc::new(LspTool),
            // Config
            Arc::new(ConfigTool),
            // Brief mode
            Arc::new(BriefTool),
            // Tool search
            Arc::new(ToolSearchTool),
            // MCP resources
            Arc::new(ListMcpResourcesTool),
            Arc::new(ReadMcpResourceTool),
            // Synthetic output (testing/debugging)
            Arc::new(SyntheticOutputTool),
            // MCP Auth
            Arc::new(McpAuthTool),
            // Team (Swarm)
            Arc::new(TeamCreateTool),
            Arc::new(TeamDeleteTool),
            // Computer Use
            Arc::new(ComputerUseTool),
        ];
        for tool in tools {
            if let Err(e) = registry.register(tool) {
                tracing::warn!("注册内置工具失败: {}", e);
            }
        }
        registry
    }

    /// Register a tool. Returns error if a tool with the same name already exists.
    pub fn register(&mut self, tool: Arc<dyn Tool>) -> anyhow::Result<()> {
        let name = tool.name().to_string();
        if self.by_name.contains_key(&name) {
            anyhow::bail!("Tool '{}' already registered", name);
        }
        let idx = self.tools.len();
        self.by_name.insert(name, idx);

        // Register aliases
        for alias in tool.aliases() {
            self.by_name.insert(alias.to_string(), idx);
        }

        self.tools.push(tool);
        Ok(())
    }

    /// Get a tool by name or alias.
    pub fn get(&self, name: &str) -> Option<&Arc<dyn Tool>> {
        self.by_name.get(name).map(|&idx| &self.tools[idx])
    }

    /// 获取所有可用工具，按权限上下文过滤
    pub fn get_enabled_tools(&self, context: &PermissionContext) -> Vec<Arc<dyn Tool>> {
        self.tools
            .iter()
            .filter(|t| {
                if !t.is_enabled() {
                    return false;
                }
                // 应用权限 deny 规则
                let tool_name = t.name();
                if context.disabled_tools.contains(&tool_name.to_string()) {
                    return false;
                }
                // 计划模式下只允许只读工具 + 交互工具
                if crate::tools::plan_mode::is_in_plan_mode() {
                    let allowed_in_plan = [
                        "Read", "Glob", "Grep", "WebFetch", "WebSearch",
                        "Agent", "AskUserQuestion", "ExitPlanMode",
                        "TaskList", "TaskGet", "TaskCreate", "TaskUpdate",
                    ];
                    if !allowed_in_plan.contains(&tool_name) {
                        return false;
                    }
                }
                true
            })
            .cloned()
            .collect()
    }

    /// Get tool definitions for the API request.
    pub fn get_tool_definitions(
        &self,
        context: &PermissionContext,
    ) -> Vec<crate::llm::ToolDefinition> {
        self.get_enabled_tools(context)
            .iter()
            .map(|tool| crate::llm::ToolDefinition {
                name: tool.name().to_string(),
                description: tool.prompt(),
                input_schema: tool.input_schema(),
            })
            .collect()
    }

    /// Total number of registered tools.
    pub fn len(&self) -> usize {
        self.tools.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_empty_registry() {
        let reg = ToolRegistry::new();
        assert!(reg.is_empty());
        assert_eq!(reg.len(), 0);
        assert!(reg.get("Bash").is_none());
    }

    #[test]
    fn test_default_tools_registered() {
        let reg = ToolRegistry::with_default_tools();
        assert!(!reg.is_empty());
        // Check some known built-in tools
        assert!(reg.get("Bash").is_some());
        assert!(reg.get("Read").is_some());
        assert!(reg.get("Edit").is_some());
        assert!(reg.get("Write").is_some());
        assert!(reg.get("Glob").is_some());
        assert!(reg.get("Grep").is_some());
        assert!(reg.get("Agent").is_some());
    }

    #[test]
    fn test_get_by_alias() {
        let reg = ToolRegistry::with_default_tools();
        // FileReadTool has alias "Read"
        let by_name = reg.get("Read");
        assert!(by_name.is_some());
    }

    #[test]
    fn test_duplicate_registration_fails() {
        let mut reg = ToolRegistry::new();
        let tool: Arc<dyn Tool> = Arc::new(GlobTool);
        reg.register(tool).unwrap();

        let dup: Arc<dyn Tool> = Arc::new(GlobTool);
        assert!(reg.register(dup).is_err());
    }

    #[test]
    fn test_tool_count() {
        let reg = ToolRegistry::with_default_tools();
        // We know there are 23 tools registered
        assert!(reg.len() >= 20, "Expected at least 20 tools, got {}", reg.len());
    }
}
