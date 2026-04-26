//! Agent 类型 Hook
//!
//! 通过子 Agent 执行的 hook。启动一个独立的 Agent
//! 来评估 hook 条件，可以使用工具进行复杂判断。

use super::types::*;

/// Agent Hook 配置
#[derive(Debug, Clone)]
pub struct AgentHookConfig {
    /// Agent 的系统提示
    pub prompt: String,
    /// 使用的模型
    pub model: Option<String>,
    /// 允许 Agent 使用的工具列表
    pub tools: Option<Vec<String>>,
}

impl AgentHookConfig {
    /// 创建新的 Agent Hook 配置
    pub fn new(prompt: impl Into<String>) -> Self {
        Self {
            prompt: prompt.into(),
            model: None,
            tools: None,
        }
    }

    /// 设置模型
    pub fn with_model(mut self, model: impl Into<String>) -> Self {
        self.model = Some(model.into());
        self
    }

    /// 设置允许的工具列表
    pub fn with_tools(mut self, tools: Vec<String>) -> Self {
        self.tools = Some(tools);
        self
    }

    /// 添加单个工具
    pub fn add_tool(mut self, tool: impl Into<String>) -> Self {
        self.tools
            .get_or_insert_with(Vec::new)
            .push(tool.into());
        self
    }

    /// 获取工具列表（如果配置了）
    pub fn tool_list(&self) -> &[String] {
        self.tools.as_deref().unwrap_or(&[])
    }
}

/// Agent Hook 执行器
pub struct AgentHookExecutor;

impl AgentHookExecutor {
    /// 执行 agent hook
    ///
    /// 启动子 Agent 来评估 hook 条件。
    /// 当前为桩实现，实际需要 AgentEngine 在集成时接入。
    pub async fn execute(
        config: &AgentHookConfig,
        input: &HookInput,
    ) -> anyhow::Result<HookOutput> {
        tracing::debug!("执行 Agent Hook: {}", config.prompt);
        tracing::debug!(
            "Hook 事件: {}, 工具: {:?}, Agent 可用工具: {:?}",
            input.event,
            input.tool_name,
            config.tools
        );

        // 桩实现：实际的 Agent 调用在集成时接入
        // Agent hook 需要完整的 AgentEngine 支持
        Ok(HookOutput {
            action: HookAction::Allow,
            message: None,
            modified_input: None,
        })
    }

    /// 构建 Agent 的系统提示
    ///
    /// 将 hook 配置和输入上下文组合为 Agent 的系统提示。
    pub fn build_system_prompt(config: &AgentHookConfig, input: &HookInput) -> String {
        let mut prompt = String::new();

        prompt.push_str(&config.prompt);
        prompt.push_str("\n\n");
        prompt.push_str("You are a hook evaluator. Based on the following context, ");
        prompt.push_str("decide whether to ALLOW, BLOCK, or SKIP the operation.\n\n");

        prompt.push_str(&format!("Event: {}\n", input.event));

        if let Some(ref tool_name) = input.tool_name {
            prompt.push_str(&format!("Tool: {}\n", tool_name));
        }

        if let Some(ref tool_input) = input.tool_input {
            if let Ok(json) = serde_json::to_string_pretty(tool_input) {
                prompt.push_str(&format!("Tool Input:\n{}\n", json));
            }
        }

        if let Some(ref message) = input.user_message {
            prompt.push_str(&format!("User Message: {}\n", message));
        }

        prompt
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试 Agent Hook 配置创建
    #[test]
    fn test_agent_hook_config() {
        let config = AgentHookConfig::new("evaluate safety")
            .with_model("smartcode-3")
            .with_tools(vec!["bash".to_string(), "read".to_string()]);

        assert_eq!(config.prompt, "evaluate safety");
        assert_eq!(config.model.as_deref(), Some("smartcode-3"));
        assert_eq!(config.tool_list().len(), 2);
    }

    /// 测试添加单个工具
    #[test]
    fn test_add_tool() {
        let config = AgentHookConfig::new("test")
            .add_tool("bash")
            .add_tool("read");

        assert_eq!(config.tool_list(), &["bash", "read"]);
    }

    /// 测试空工具列表
    #[test]
    fn test_empty_tool_list() {
        let config = AgentHookConfig::new("test");
        assert!(config.tool_list().is_empty());
    }

    /// 测试构建系统提示
    #[test]
    fn test_build_system_prompt() {
        let config = AgentHookConfig::new("Check for dangerous commands");
        let input = HookInput::for_tool("pre_tool_use", "bash")
            .with_tool_input(serde_json::json!({"command": "ls -la"}));

        let prompt = AgentHookExecutor::build_system_prompt(&config, &input);
        assert!(prompt.contains("Check for dangerous commands"));
        assert!(prompt.contains("pre_tool_use"));
        assert!(prompt.contains("bash"));
        assert!(prompt.contains("ls -la"));
    }

    /// 测试执行 agent hook（桩实现）
    #[tokio::test]
    async fn test_execute_agent_hook() {
        let config = AgentHookConfig::new("test hook");
        let input = HookInput::for_tool("pre_tool_use", "bash");

        let output = AgentHookExecutor::execute(&config, &input).await.unwrap();
        assert_eq!(output.action, HookAction::Allow);
    }
}
