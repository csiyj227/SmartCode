pub mod builtin_agents;
pub mod agent_memory;

use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::Mutex as TokioMutex;

use crate::agent::context::ToolUseContext;
use crate::agent::state::LoopState;
use crate::agent::r#loop::agent_loop;
use crate::agent::subagent::{SubAgentType, filter_tools_for_subagent, build_subagent_system_prompt};
use crate::hooks::events::HookEvent;
use crate::hooks::executor::HookExecutor;
use crate::llm::types::*;
use crate::tools::r#trait::Tool;
use crate::tools::result::ToolResult;

/// 子 Agent 工具
///
/// 生成一个独立的子 Agent 来处理复杂任务。
/// 子 Agent 共享父 Agent 的 LLM provider，但拥有：
/// - 按类型过滤的工具注册表（Explore/Plan 只能用只读工具）
/// - 独立的消息历史和上下文
/// - 独立的 file_read_state
///
/// 支持后台运行和 worktree 隔离。
pub struct AgentTool {
    /// 后台运行的子 Agent 结果（task_id → result）
    background_results: Arc<TokioMutex<HashMap<String, BackgroundAgentResult>>>,
}

/// 后台子 Agent 的运行结果
#[derive(Debug, Clone)]
#[allow(dead_code)]
struct BackgroundAgentResult {
    /// 任务 ID
    task_id: String,
    /// 短描述
    description: String,
    /// 运行状态
    status: BackgroundStatus,
    /// 执行结果（完成后填充）
    result: Option<String>,
    /// 开始时间
    started_at: std::time::Instant,
}

#[derive(Debug, Clone, PartialEq)]
enum BackgroundStatus {
    Running,
    Completed,
    Failed(String),
}

impl AgentTool {
    pub fn new() -> Self {
        Self {
            background_results: Arc::new(TokioMutex::new(HashMap::new())),
        }
    }

    /// 从消息列表中提取最后一条助手消息的文本内容
    pub fn extract_final_text(messages: &[Message]) -> String {
        for msg in messages.iter().rev() {
            if msg.role == Role::Assistant {
                let text: String = msg.content.iter()
                    .filter_map(|block| match block {
                        ContentBlock::Text { text } => Some(text.as_str()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join("");
                if !text.is_empty() {
                    return text;
                }
            }
        }
        String::new()
    }

    /// 运行子 Agent 核心逻辑（同步或后台共用）
    async fn run_subagent(
        prompt: &str,
        _description: &str,
        model: String,
        agent_type: SubAgentType,
        context: &ToolUseContext,
    ) -> anyhow::Result<(String, String)> {
        // 根据类型过滤工具注册表
        let filtered_tools = Arc::new(
            filter_tools_for_subagent(&context.tools, &agent_type)
        );

        // 构建系统提示词
        let system_prompt = build_subagent_system_prompt(&agent_type, &context.cwd);

        // 构建子 Agent 消息
        let messages = vec![Message {
            role: Role::User,
            content: vec![ContentBlock::Text { text: prompt.to_string() }],
            id: None,
            uuid: Some(uuid::Uuid::new_v4().to_string()),
            parent_uuid: None,
            is_meta: false,
        }];

        // 独立执行上下文
        let sub_context = ToolUseContext {
            provider: context.provider.clone(),
            model: model.clone(),
            tools: filtered_tools,
            permission_context: context.permission_context.clone(),
            abort: context.abort.clone(),
            messages: messages.clone(),
            file_read_state: Arc::new(std::sync::Mutex::new(HashMap::new())),
            agent_id: Some(uuid::Uuid::new_v4().to_string()),
            agent_type: Some(agent_type.name().to_string()),
            max_budget_usd: context.max_budget_usd,
            cwd: context.cwd.clone(),
            hooks: context.hooks.clone(),
            file_tracker: context.file_tracker.clone(),
            checkpoint_manager: context.checkpoint_manager.clone(),
        };

        let loop_state = LoopState::new(messages);
        let max_turns = Some(agent_type.max_turns());

        let agent_id = sub_context.agent_id.clone().unwrap_or_default();

        // 触发 SubagentSpawn hook
        if let Some(ref hooks) = context.hooks {
            let _ = HookExecutor::trigger(
                hooks,
                HookEvent::SubagentSpawn,
                &json!({
                    "agent_id": agent_id,
                    "agent_type": agent_type.name(),
                    "model": model,
                }),
            ).await;
        }

        let (terminal, final_state) = agent_loop(
            context.provider.clone(),
            loop_state,
            sub_context,
            system_prompt,
            max_turns,
            |_event| {},
            None,
            None, // sub-agent 不需要用户输入通道
        ).await;

        let result_text = Self::extract_final_text(&final_state.messages);
        let terminal_str = format!("{:?}", terminal);

        // 触发 SubagentComplete hook
        if let Some(ref hooks) = context.hooks {
            let _ = HookExecutor::trigger(
                hooks,
                HookEvent::SubagentComplete,
                &json!({
                    "agent_id": agent_id,
                    "agent_type": agent_type.name(),
                    "terminal": terminal_str,
                }),
            ).await;
        }

        Ok((result_text, terminal_str))
    }
}

impl Default for AgentTool {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Tool for AgentTool {
    fn name(&self) -> &str { "Agent" }

    fn description(&self) -> &str {
        "启动子 Agent 自主处理复杂任务，返回执行结果。支持后台运行。"
    }

    fn prompt(&self) -> String {
        r#"Launch a new agent to handle complex, multi-step tasks autonomously.

Available agent types:
- general-purpose: General-purpose agent for researching complex questions, searching for code, and executing multi-step tasks. (Tools: *)
- Explore: Fast agent specialized for exploring codebases. Use this when you need to quickly find files by patterns, search code for keywords, or answer questions about the codebase. (Tools: read-only tools only)
- Plan: Software architect agent for designing implementation plans. Returns step-by-step plans, identifies critical files, and considers architectural trade-offs. (Tools: read-only tools only)
- smartcode-guide: Answer questions about SmartCode features and usage. (Tools: Glob, Grep, Read, WebFetch, WebSearch; preferred model: haiku)
- statusline-setup: Configure the SmartCode status line. (Tools: Read, Edit)
- verification: Verify code changes by running tests and checks. (Tools: Bash, Read, Glob, Grep)

Usage notes:
- Always include a short description (3-5 words) summarizing what the agent will do
- Launch multiple agents concurrently whenever possible, to maximize performance
- When the agent is done, it will return a single message back to you. The result returned by the agent is not visible to the user. To show the user the result, you should send a text message back to the user with a concise summary of the result.
- You can optionally run agents in the background using the run_in_background parameter.
- Provide clear, detailed prompts so the agent can work autonomously and return exactly the information you need.
- Clearly tell the agent whether you expect it to write code or just to do research.

When NOT to use the Agent tool:
- If you want to read a specific file path, use the Read tool instead
- If you are searching for a specific class definition like "class Foo", use the Glob tool instead
- If you are searching for code within a specific file or set of 2-3 files, use the Read tool instead"#.to_string()
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "prompt": {
                    "type": "string",
                    "description": "子 Agent 的任务描述"
                },
                "description": {
                    "type": "string",
                    "description": "简短描述（3-5 词）"
                },
                "subagent_type": {
                    "type": "string",
                    "description": "Agent 类型",
                    "enum": ["general-purpose", "Explore", "Plan", "smartcode-guide", "statusline-setup", "verification"]
                },
                "model": {
                    "type": "string",
                    "description": "可选的模型覆盖",
                    "enum": ["sonnet", "opus", "haiku"]
                },
                "run_in_background": {
                    "type": "boolean",
                    "description": "后台运行（不阻塞父 Agent）"
                },
                "isolation": {
                    "type": "string",
                    "description": "隔离模式",
                    "enum": ["worktree"]
                }
            },
            "required": ["prompt", "description"]
        })
    }

    fn max_result_size_chars(&self) -> usize { 100_000 }

    fn is_read_only(&self, input: &Value) -> bool {
        input["subagent_type"].as_str()
            .map(|t| matches!(t, "Explore" | "smartcode-guide" | "verification"))
            .unwrap_or(false)
    }

    fn is_concurrency_safe(&self, _input: &Value) -> bool { true }

    async fn call(&self, input: Value, context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let prompt = input["prompt"].as_str()
            .ok_or_else(|| anyhow::anyhow!("缺少 'prompt' 字段"))?;
        let description = input["description"].as_str()
            .unwrap_or("子 Agent 任务");
        let run_in_background = input["run_in_background"].as_bool().unwrap_or(false);
        let isolation = input["isolation"].as_str();

        let model = input["model"].as_str()
            .unwrap_or(&context.model)
            .to_string();

        let subagent_type_str = input["subagent_type"].as_str()
            .unwrap_or("general-purpose");
        let agent_type = SubAgentType::from_str(subagent_type_str);

        tracing::info!(
            "启动子 Agent: {} (类型: {}, 模型: {}, 后台: {}, 隔离: {:?})",
            description, agent_type.name(), model, run_in_background, isolation
        );

        // 触发 SubagentSpawn hook
        if let Some(ref hooks) = context.hooks {
            let blocked = HookExecutor::trigger(
                hooks,
                HookEvent::SubagentSpawn,
                &json!({
                    "description": description,
                    "subagent_type": agent_type.name(),
                    "model": model,
                    "run_in_background": run_in_background,
                }),
            ).await;
            if blocked {
                return Ok(ToolResult::error("Hook 阻断: SubagentSpawn"));
            }
        }

        // worktree 隔离（如果请求）
        let effective_cwd = if isolation == Some("worktree") {
            match self.create_worktree(&context.cwd).await {
                Ok(worktree_path) => {
                    tracing::info!("子 Agent 使用 worktree: {}", worktree_path);
                    worktree_path
                }
                Err(e) => {
                    tracing::warn!("创建 worktree 失败，使用原始目录: {}", e);
                    context.cwd.clone()
                }
            }
        } else {
            context.cwd.clone()
        };

        // 构建可能使用不同 cwd 的上下文
        let mut effective_context = context.clone();
        effective_context.cwd = effective_cwd;

        if run_in_background {
            // 后台运行
            let task_id = uuid::Uuid::new_v4().to_string();
            let bg_result = BackgroundAgentResult {
                task_id: task_id.clone(),
                description: description.to_string(),
                status: BackgroundStatus::Running,
                started_at: std::time::Instant::now(),
                result: None,
            };

            {
                let mut results = self.background_results.lock().await;
                results.insert(task_id.clone(), bg_result);
            }

            let results = self.background_results.clone();
            let prompt_owned = prompt.to_string();
            let desc_owned = description.to_string();
            let task_id_clone = task_id.clone();

            tokio::spawn(async move {
                let outcome = Self::run_subagent(
                    &prompt_owned,
                    &desc_owned,
                    model,
                    agent_type,
                    &effective_context,
                ).await;

                let mut results = results.lock().await;
                if let Some(entry) = results.get_mut(&task_id_clone) {
                    match outcome {
                        Ok((text, _terminal)) => {
                            entry.status = BackgroundStatus::Completed;
                            entry.result = Some(text);
                        }
                        Err(e) => {
                            entry.status = BackgroundStatus::Failed(e.to_string());
                        }
                    }
                }
            });

            Ok(ToolResult::success(format!(
                "子 Agent 已在后台启动。\ntask_id: {}\n描述: {}",
                task_id, description
            )))
        } else {
            // 前台同步运行
            let (result_text, terminal) = Self::run_subagent(
                prompt,
                description,
                model,
                agent_type,
                &effective_context,
            ).await?;

            // 触发 SubagentComplete hook
            if let Some(ref hooks) = context.hooks {
                let _ = HookExecutor::trigger(
                    hooks,
                    HookEvent::SubagentComplete,
                    &json!({
                        "description": description,
                        "terminal": terminal,
                    }),
                ).await;
            }

            if result_text.is_empty() {
                Ok(ToolResult::error(format!(
                    "子 Agent 未产生输出（终止原因: {}）",
                    terminal
                )))
            } else {
                Ok(ToolResult::success(result_text))
            }
        }
    }
}

impl AgentTool {
    /// 创建 git worktree 用于隔离执行
    async fn create_worktree(&self, cwd: &str) -> anyhow::Result<String> {
        let branch_name = format!("smartcode-agent-{}", &uuid::Uuid::new_v4().to_string()[..8]);
        let worktree_dir = format!("{}/.smartcode/worktrees/{}", cwd, branch_name);

        // 创建目录
        tokio::fs::create_dir_all(&worktree_dir).await?;

        // git worktree add
        let output = tokio::process::Command::new("git")
            .args(["worktree", "add", &worktree_dir, "-b", &branch_name])
            .current_dir(cwd)
            .output()
            .await?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(anyhow::anyhow!("git worktree add 失败: {}", stderr));
        }

        Ok(worktree_dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tool_properties() {
        let tool = AgentTool::new();
        assert_eq!(tool.name(), "Agent");
        assert!(tool.is_concurrency_safe(&json!({})));
    }

    #[test]
    fn test_is_read_only_explore() {
        let tool = AgentTool::new();
        assert!(tool.is_read_only(&json!({"subagent_type": "Explore"})));
        assert!(!tool.is_read_only(&json!({"subagent_type": "general-purpose"})));
        assert!(!tool.is_read_only(&json!({"subagent_type": "Plan"})));
        assert!(!tool.is_read_only(&json!({})));
    }

    #[test]
    fn test_input_schema() {
        let tool = AgentTool::new();
        let schema = tool.input_schema();
        let required = schema["required"].as_array().unwrap();
        assert!(required.contains(&json!("prompt")));
        assert!(required.contains(&json!("description")));

        let props = schema["properties"].as_object().unwrap();
        assert!(props.contains_key("prompt"));
        assert!(props.contains_key("description"));
        assert!(props.contains_key("subagent_type"));
        assert!(props.contains_key("model"));
        assert!(props.contains_key("run_in_background"));
        assert!(props.contains_key("isolation"));
    }

    #[test]
    fn test_input_schema_subagent_types() {
        let tool = AgentTool::new();
        let schema = tool.input_schema();
        let types = schema["properties"]["subagent_type"]["enum"].as_array().unwrap();
        assert!(types.contains(&json!("general-purpose")));
        assert!(types.contains(&json!("Explore")));
        assert!(types.contains(&json!("Plan")));
        assert!(types.contains(&json!("smartcode-guide")));
        assert!(types.contains(&json!("statusline-setup")));
        assert!(types.contains(&json!("verification")));
    }

    #[test]
    fn test_extract_final_text_assistant() {
        let messages = vec![
            Message {
                role: Role::User,
                content: vec![ContentBlock::Text { text: "hello".into() }],
                id: None, uuid: None, parent_uuid: None, is_meta: false,
            },
            Message {
                role: Role::Assistant,
                content: vec![ContentBlock::Text { text: "response here".into() }],
                id: None, uuid: None, parent_uuid: None, is_meta: false,
            },
        ];
        assert_eq!(AgentTool::extract_final_text(&messages), "response here");
    }

    #[test]
    fn test_extract_final_text_multiple() {
        let messages = vec![
            Message {
                role: Role::Assistant,
                content: vec![ContentBlock::Text { text: "first".into() }],
                id: None, uuid: None, parent_uuid: None, is_meta: false,
            },
            Message {
                role: Role::User,
                content: vec![ContentBlock::Text { text: "query".into() }],
                id: None, uuid: None, parent_uuid: None, is_meta: false,
            },
            Message {
                role: Role::Assistant,
                content: vec![ContentBlock::Text { text: "second".into() }],
                id: None, uuid: None, parent_uuid: None, is_meta: false,
            },
        ];
        // Should return the last assistant message
        assert_eq!(AgentTool::extract_final_text(&messages), "second");
    }

    #[test]
    fn test_extract_final_text_empty() {
        let messages: Vec<Message> = vec![];
        assert_eq!(AgentTool::extract_final_text(&messages), "");
    }

    #[test]
    fn test_background_status() {
        assert_eq!(BackgroundStatus::Running, BackgroundStatus::Running);
        assert_eq!(BackgroundStatus::Completed, BackgroundStatus::Completed);
        assert_ne!(BackgroundStatus::Running, BackgroundStatus::Completed);
    }

    #[test]
    fn test_max_result_size() {
        let tool = AgentTool::new();
        assert_eq!(tool.max_result_size_chars(), 100_000);
    }
}
