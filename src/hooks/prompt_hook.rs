//! Prompt 类型 Hook
//!
//! 通过 LLM 提示执行的 hook。将 hook 条件和上下文
//! 构建为提示，由 LLM 判断是否允许操作。支持模板变量
//! 替换 ({{tool_name}}, {{args}}, {{result}}, etc.)。

use std::collections::HashMap;
use super::types::*;

/// Prompt Hook 配置
#[derive(Debug, Clone)]
pub struct PromptHookConfig {
    /// 提示模板 (supports {{variable}} substitutions)
    pub prompt: String,
    /// 使用的模型（为 None 时使用默认模型）
    pub model: Option<String>,
    /// 最大 token 数
    pub max_tokens: Option<u32>,
    /// System prompt override
    pub system_prompt: Option<String>,
}

impl PromptHookConfig {
    /// 创建新的 Prompt Hook 配置
    pub fn new(prompt: impl Into<String>) -> Self {
        Self {
            prompt: prompt.into(),
            model: None,
            max_tokens: None,
            system_prompt: None,
        }
    }

    /// 设置模型
    pub fn with_model(mut self, model: impl Into<String>) -> Self {
        self.model = Some(model.into());
        self
    }

    /// 设置最大 token 数
    pub fn with_max_tokens(mut self, max_tokens: u32) -> Self {
        self.max_tokens = Some(max_tokens);
        self
    }

    /// Set a custom system prompt
    pub fn with_system_prompt(mut self, system_prompt: impl Into<String>) -> Self {
        self.system_prompt = Some(system_prompt.into());
        self
    }
}

/// Template variable substitution engine for prompt hooks
pub struct PromptTemplate;

impl PromptTemplate {
    /// Render a template string by substituting {{variable}} placeholders
    ///
    /// Supported built-in variables extracted from HookInput:
    /// - {{tool_name}} - The tool being used
    /// - {{args}} - JSON-formatted tool input arguments
    /// - {{result}} - Tool output/result (for post hooks)
    /// - {{event}} - The hook event name
    /// - {{session_id}} - The session identifier
    /// - {{user_message}} - The user's message
    ///
    /// Additional custom variables can be provided via the `extra` map.
    pub fn render(template: &str, input: &HookInput, extra: &HashMap<String, String>) -> String {
        let mut result = template.to_string();

        // Built-in variables from HookInput
        result = result.replace(
            "{{tool_name}}",
            input.tool_name.as_deref().unwrap_or(""),
        );
        result = result.replace("{{event}}", &input.event);
        result = result.replace(
            "{{session_id}}",
            input.session_id.as_deref().unwrap_or(""),
        );
        result = result.replace(
            "{{user_message}}",
            input.user_message.as_deref().unwrap_or(""),
        );

        // Format tool input as JSON string
        let args_str = input
            .tool_input
            .as_ref()
            .and_then(|v| serde_json::to_string_pretty(v).ok())
            .unwrap_or_default();
        result = result.replace("{{args}}", &args_str);

        // Tool output/result
        result = result.replace(
            "{{result}}",
            input.tool_output.as_deref().unwrap_or(""),
        );

        // Custom extra variables
        for (key, value) in extra {
            let placeholder = format!("{{{{{}}}}}", key);
            result = result.replace(&placeholder, value);
        }

        result
    }

    /// Extract all {{variable}} placeholders from a template
    pub fn extract_variables(template: &str) -> Vec<String> {
        let mut variables = Vec::new();
        let mut remaining = template;

        while let Some(start) = remaining.find("{{") {
            let after_start = &remaining[start + 2..];
            if let Some(end) = after_start.find("}}") {
                let var_name = after_start[..end].trim().to_string();
                if !var_name.is_empty() && !variables.contains(&var_name) {
                    variables.push(var_name);
                }
                remaining = &after_start[end + 2..];
            } else {
                break;
            }
        }

        variables
    }

    /// Check if a template has any unresolved variables
    pub fn has_unresolved(rendered: &str) -> bool {
        let mut remaining = rendered;
        while let Some(start) = remaining.find("{{") {
            let after_start = &remaining[start + 2..];
            if after_start.contains("}}") {
                return true;
            }
            remaining = after_start;
        }
        false
    }
}

/// Prompt Hook 执行器
pub struct PromptHookExecutor;

impl PromptHookExecutor {
    /// 执行 prompt hook
    ///
    /// 构建包含 hook input 上下文的提示，调用 LLM 获取判断结果。
    /// 当前为桩实现，实际的 LLM 调用在集成时接入。
    pub async fn execute(
        config: &PromptHookConfig,
        input: &HookInput,
    ) -> anyhow::Result<HookOutput> {
        tracing::debug!("Executing Prompt Hook: {}", config.prompt);
        tracing::debug!("Hook event: {}, tool: {:?}", input.event, input.tool_name);

        // Render the template with variables
        let rendered = PromptTemplate::render(&config.prompt, input, &HashMap::new());

        // 构建完整提示
        let _full_prompt = Self::build_prompt_from_rendered(&rendered, config, input);

        // 桩实现：实际的 LLM 调用在集成时接入
        // 返回默认允许
        Ok(HookOutput {
            action: HookAction::Allow,
            message: None,
            modified_input: None,
        })
    }

    /// Execute with custom variables
    pub async fn execute_with_vars(
        config: &PromptHookConfig,
        input: &HookInput,
        extra_vars: &HashMap<String, String>,
    ) -> anyhow::Result<HookOutput> {
        let rendered = PromptTemplate::render(&config.prompt, input, extra_vars);
        let _full_prompt = Self::build_prompt_from_rendered(&rendered, config, input);

        // Stub: return allow
        Ok(HookOutput {
            action: HookAction::Allow,
            message: None,
            modified_input: None,
        })
    }

    /// 构建完整提示
    ///
    /// 将 hook 配置中的提示模板与输入上下文合并。
    #[allow(dead_code)]
    fn build_prompt(config: &PromptHookConfig, input: &HookInput) -> String {
        let rendered = PromptTemplate::render(&config.prompt, input, &HashMap::new());
        Self::build_prompt_from_rendered(&rendered, config, input)
    }

    /// Build a prompt from an already-rendered template string
    fn build_prompt_from_rendered(
        rendered: &str,
        config: &PromptHookConfig,
        input: &HookInput,
    ) -> String {
        let mut prompt = rendered.to_string();

        prompt.push_str("\n\n--- Context ---\n");
        prompt.push_str(&format!("Event: {}\n", input.event));

        if let Some(ref tool_name) = input.tool_name {
            prompt.push_str(&format!("Tool: {}\n", tool_name));
        }

        if let Some(ref tool_input) = input.tool_input {
            if let Ok(json) = serde_json::to_string_pretty(tool_input) {
                prompt.push_str(&format!("Input:\n{}\n", json));
            }
        }

        if let Some(ref output) = input.tool_output {
            prompt.push_str(&format!("Output: {}\n", output));
        }

        if let Some(ref message) = input.user_message {
            prompt.push_str(&format!("User message: {}\n", message));
        }

        prompt.push_str("\n--- End Context ---\n");

        // Use custom system prompt instructions if provided
        if let Some(ref sys) = config.system_prompt {
            prompt.push_str(&format!("\n{}\n", sys));
        } else {
            prompt.push_str("\nRespond with a JSON object: {\"ok\": true} or {\"ok\": false, \"reason\": \"...\"}\n");
        }

        prompt
    }

    /// 解析 LLM 响应为 HookAction
    pub fn parse_action(response: &str) -> HookAction {
        let normalized = response.trim().to_uppercase();

        if normalized.contains("BLOCK") {
            HookAction::Block
        } else if normalized.contains("SKIP") {
            HookAction::Skip
        } else {
            HookAction::Allow
        }
    }

    /// Parse a JSON response from the LLM (SmartCode format)
    ///
    /// Expects: {"ok": true} or {"ok": false, "reason": "..."}
    pub fn parse_json_response(response: &str) -> (HookAction, Option<String>) {
        let trimmed = response.trim();
        if let Ok(json) = serde_json::from_str::<serde_json::Value>(trimmed) {
            let ok = json.get("ok").and_then(|v| v.as_bool()).unwrap_or(true);
            if ok {
                (HookAction::Allow, None)
            } else {
                let reason = json
                    .get("reason")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                (HookAction::Block, reason)
            }
        } else {
            // Fallback to text-based parsing
            (Self::parse_action(response), None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试 Prompt Hook 配置创建
    #[test]
    fn test_prompt_hook_config() {
        let config = PromptHookConfig::new("check safety")
            .with_model("smartcode-3")
            .with_max_tokens(256);

        assert_eq!(config.prompt, "check safety");
        assert_eq!(config.model.as_deref(), Some("smartcode-3"));
        assert_eq!(config.max_tokens, Some(256));
    }

    /// 测试构建提示
    #[test]
    fn test_build_prompt() {
        let config = PromptHookConfig::new("Is this safe?");
        let input = HookInput::for_tool("pre_tool_use", "bash")
            .with_tool_input(serde_json::json!({"command": "rm -rf /"}));

        let prompt = PromptHookExecutor::build_prompt(&config, &input);
        assert!(prompt.contains("Is this safe?"));
        assert!(prompt.contains("pre_tool_use"));
        assert!(prompt.contains("bash"));
        assert!(prompt.contains("rm -rf /"));
    }

    /// 测试解析 LLM 响应
    #[test]
    fn test_parse_action() {
        assert_eq!(PromptHookExecutor::parse_action("ALLOW"), HookAction::Allow);
        assert_eq!(PromptHookExecutor::parse_action("BLOCK - dangerous"), HookAction::Block);
        assert_eq!(PromptHookExecutor::parse_action("skip this"), HookAction::Skip);
        assert_eq!(PromptHookExecutor::parse_action("yes"), HookAction::Allow);
    }

    /// 测试执行 prompt hook（桩实现）
    #[tokio::test]
    async fn test_execute_prompt_hook() {
        let config = PromptHookConfig::new("test");
        let input = HookInput::for_tool("pre_tool_use", "bash");

        let output = PromptHookExecutor::execute(&config, &input).await.unwrap();
        assert_eq!(output.action, HookAction::Allow);
    }

    // ── Template rendering tests ──

    #[test]
    fn test_template_render_tool_name() {
        let input = HookInput::for_tool("pre_tool_use", "bash");
        let rendered = PromptTemplate::render("Check tool: {{tool_name}}", &input, &HashMap::new());
        assert_eq!(rendered, "Check tool: bash");
    }

    #[test]
    fn test_template_render_args() {
        let input = HookInput::for_tool("pre_tool_use", "bash")
            .with_tool_input(serde_json::json!({"command": "ls"}));
        let rendered = PromptTemplate::render("Args: {{args}}", &input, &HashMap::new());
        assert!(rendered.contains("\"command\""));
        assert!(rendered.contains("\"ls\""));
    }

    #[test]
    fn test_template_render_result() {
        let input = HookInput::for_tool("post_tool_use", "bash")
            .with_tool_output("file1.txt\nfile2.txt");
        let rendered = PromptTemplate::render("Result: {{result}}", &input, &HashMap::new());
        assert!(rendered.contains("file1.txt\nfile2.txt"));
    }

    #[test]
    fn test_template_render_event() {
        let input = HookInput::for_tool("pre_tool_use", "bash");
        let rendered = PromptTemplate::render("Event: {{event}}", &input, &HashMap::new());
        assert_eq!(rendered, "Event: pre_tool_use");
    }

    #[test]
    fn test_template_render_extra_vars() {
        let input = HookInput::for_tool("pre_tool_use", "bash");
        let mut extra = HashMap::new();
        extra.insert("project".to_string(), "my-app".to_string());
        let rendered = PromptTemplate::render("Project: {{project}}", &input, &extra);
        assert_eq!(rendered, "Project: my-app");
    }

    #[test]
    fn test_template_render_missing_var_stays() {
        let input = HookInput::for_tool("pre_tool_use", "bash");
        let rendered = PromptTemplate::render("Unknown: {{unknown}}", &input, &HashMap::new());
        assert_eq!(rendered, "Unknown: {{unknown}}");
    }

    #[test]
    fn test_template_extract_variables() {
        let vars = PromptTemplate::extract_variables("Hello {{name}}, tool={{tool_name}}, args={{args}}");
        assert_eq!(vars, vec!["name", "tool_name", "args"]);
    }

    #[test]
    fn test_template_extract_no_variables() {
        let vars = PromptTemplate::extract_variables("No variables here");
        assert!(vars.is_empty());
    }

    #[test]
    fn test_template_has_unresolved() {
        assert!(PromptTemplate::has_unresolved("Still has {{unknown}}"));
        assert!(!PromptTemplate::has_unresolved("All resolved"));
        assert!(!PromptTemplate::has_unresolved("Partial {{ no closing"));
    }

    // ── JSON response parsing ──

    #[test]
    fn test_parse_json_response_ok() {
        let (action, reason) = PromptHookExecutor::parse_json_response("{\"ok\": true}");
        assert_eq!(action, HookAction::Allow);
        assert!(reason.is_none());
    }

    #[test]
    fn test_parse_json_response_blocked() {
        let (action, reason) =
            PromptHookExecutor::parse_json_response("{\"ok\": false, \"reason\": \"too dangerous\"}");
        assert_eq!(action, HookAction::Block);
        assert_eq!(reason.as_deref(), Some("too dangerous"));
    }

    #[test]
    fn test_parse_json_response_fallback() {
        let (action, _) = PromptHookExecutor::parse_json_response("not json, just ALLOW");
        assert_eq!(action, HookAction::Allow);
    }

    // ── Config with system prompt ──

    #[test]
    fn test_config_with_system_prompt() {
        let config = PromptHookConfig::new("check")
            .with_system_prompt("You are a safety checker.");
        assert_eq!(config.system_prompt.as_deref(), Some("You are a safety checker."));
    }

    #[test]
    fn test_build_prompt_with_system_prompt() {
        let config = PromptHookConfig::new("check")
            .with_system_prompt("Custom instructions here.");
        let input = HookInput::for_tool("pre_tool_use", "bash");
        let prompt = PromptHookExecutor::build_prompt(&config, &input);
        assert!(prompt.contains("Custom instructions here."));
        assert!(!prompt.contains("Respond with a JSON object"));
    }

    // ── Execute with vars ──

    #[tokio::test]
    async fn test_execute_with_vars() {
        let config = PromptHookConfig::new("Check {{custom_var}}");
        let input = HookInput::for_tool("pre_tool_use", "bash");
        let mut vars = HashMap::new();
        vars.insert("custom_var".to_string(), "safety".to_string());
        let output = PromptHookExecutor::execute_with_vars(&config, &input, &vars)
            .await
            .unwrap();
        assert_eq!(output.action, HookAction::Allow);
    }
}
