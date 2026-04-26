//! SendMessage 工具
//!
//! 向已有的子 Agent 发送消息，继续之前的对话。
//! 子 Agent 恢复其完整上下文。

use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::Mutex;

use crate::agent::context::ToolUseContext;
use crate::tools::r#trait::Tool;
use crate::tools::result::ToolResult;

/// 子 Agent 会话记录
#[derive(Debug, Clone)]
#[allow(dead_code)]
struct AgentSession {
    /// Agent 名称/ID
    id: String,
    /// Agent 类型
    agent_type: String,
    /// 消息历史
    messages: Vec<crate::llm::types::Message>,
    /// 创建时间
    created_at: std::time::Instant,
}

/// 全局 Agent 会话注册表
static AGENT_SESSIONS: std::sync::OnceLock<Arc<Mutex<HashMap<String, AgentSession>>>> =
    std::sync::OnceLock::new();

fn global_sessions() -> &'static Arc<Mutex<HashMap<String, AgentSession>>> {
    AGENT_SESSIONS.get_or_init(|| Arc::new(Mutex::new(HashMap::new())))
}

/// 注册一个子 Agent 会话（由 AgentTool 在子 Agent 完成后调用）
pub async fn register_agent_session(
    id: String,
    agent_type: String,
    messages: Vec<crate::llm::types::Message>,
) {
    let sessions = global_sessions();
    let mut sessions = sessions.lock().await;
    sessions.insert(id.clone(), AgentSession {
        id,
        agent_type,
        messages,
        created_at: std::time::Instant::now(),
    });
}

/// 向已有的子 Agent 发送消息以继续对话
pub struct SendMessageTool;

#[async_trait]
impl Tool for SendMessageTool {
    fn name(&self) -> &str { "SendMessage" }

    fn description(&self) -> &str {
        "向已有的子 Agent 发送消息，继续之前的对话。子 Agent 保留完整上下文。"
    }

    fn prompt(&self) -> String {
        r#"Send a message to a previously spawned agent to continue its work.

To continue a previously spawned agent, use SendMessage with the agent's ID or name as the `to` field. The agent resumes with its full context preserved. Each Agent invocation starts fresh — provide a complete task description.

When NOT to use SendMessage:
- To start a new agent, use the Agent tool instead
- If the previous agent has completed and you don't need follow-up"#.to_string()
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "to": {
                    "type": "string",
                    "description": "目标子 Agent 的 ID 或名称"
                },
                "message": {
                    "type": "string",
                    "description": "要发送给子 Agent 的消息"
                }
            },
            "required": ["to", "message"]
        })
    }

    fn is_concurrency_safe(&self, _input: &Value) -> bool { true }

    async fn call(&self, input: Value, context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let to = input["to"].as_str()
            .ok_or_else(|| anyhow::anyhow!("缺少 'to' 字段"))?;
        let message = input["message"].as_str()
            .ok_or_else(|| anyhow::anyhow!("缺少 'message' 字段"))?;

        let sessions = global_sessions();
        let sessions_guard = sessions.lock().await;

        // 查找目标 Agent
        let session = sessions_guard.get(to);
        if session.is_none() {
            // 尝试模糊匹配
            let candidates: Vec<&str> = sessions_guard.keys().map(|s| s.as_str()).collect();
            return Ok(ToolResult::error(format!(
                "未找到 Agent '{}'。可用的 Agent: {:?}\n提示: 使用 Agent 工具的返回 ID 作为 'to' 参数。",
                to, candidates
            )));
        }

        let session = session.unwrap().clone();
        drop(sessions_guard); // 释放锁

        // 重建子 Agent 上下文并发送新消息
        let mut resumed_messages = session.messages.clone();
        resumed_messages.push(crate::llm::types::Message {
            role: crate::llm::types::Role::User,
            content: vec![crate::llm::types::ContentBlock::Text {
                text: message.to_string(),
            }],
            id: None,
            uuid: Some(uuid::Uuid::new_v4().to_string()),
            parent_uuid: None,
            is_meta: false,
        });

        // 使用子 Agent 系统运行
        use crate::agent::subagent::{SubAgentType, filter_tools_for_subagent, build_subagent_system_prompt};
        use crate::agent::state::LoopState;
        use crate::agent::r#loop::agent_loop;

        let agent_type = SubAgentType::from_str(&session.agent_type);
        let filtered_tools = Arc::new(
            filter_tools_for_subagent(&context.tools, &agent_type)
        );
        let system_prompt = build_subagent_system_prompt(&agent_type, &context.cwd);

        let sub_context = ToolUseContext {
            provider: context.provider.clone(),
            model: context.model.clone(),
            tools: filtered_tools,
            permission_context: context.permission_context.clone(),
            abort: context.abort.clone(),
            messages: resumed_messages.clone(),
            file_read_state: Arc::new(std::sync::Mutex::new(HashMap::new())),
            agent_id: Some(session.id.clone()),
            agent_type: Some(session.agent_type.clone()),
            max_budget_usd: context.max_budget_usd,
            cwd: context.cwd.clone(),
            hooks: context.hooks.clone(),
            file_tracker: context.file_tracker.clone(),
            checkpoint_manager: context.checkpoint_manager.clone(),
        };

        let loop_state = LoopState::new(resumed_messages);
        let max_turns = Some(agent_type.max_turns());

        let (_terminal, final_state) = agent_loop(
            context.provider.clone(),
            loop_state,
            sub_context,
            system_prompt,
            max_turns,
            |_event| {},
            None,
            None, // sub-agent 不需要用户输入通道
        ).await;

        // 提取最终文本
        let result_text = crate::tools::agent::AgentTool::extract_final_text(&final_state.messages);

        // 更新会话记录
        {
            let mut sessions = sessions.lock().await;
            if let Some(s) = sessions.get_mut(to) {
                s.messages = final_state.messages;
            }
        }

        if result_text.is_empty() {
            Ok(ToolResult::error("子 Agent 未产生输出"))
        } else {
            Ok(ToolResult::success(result_text))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tool_properties() {
        let tool = SendMessageTool;
        assert_eq!(tool.name(), "SendMessage");
        assert!(tool.is_concurrency_safe(&json!({})));
    }

    #[test]
    fn test_input_schema() {
        let tool = SendMessageTool;
        let schema = tool.input_schema();
        let required = schema["required"].as_array().unwrap();
        assert!(required.contains(&json!("to")));
        assert!(required.contains(&json!("message")));
    }

    #[test]
    fn test_prompt_content() {
        let tool = SendMessageTool;
        let prompt = tool.prompt();
        assert!(prompt.contains("SendMessage"));
        assert!(prompt.contains("Agent"));
    }
}
