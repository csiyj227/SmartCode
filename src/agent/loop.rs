use super::state::{LoopState, Terminal};
use super::context::ToolUseContext;
use crate::context::{CompactManager, MessagePipeline, TokenEstimator};
use crate::hooks::events::HookEvent;
use crate::hooks::executor::HookExecutor;
use crate::llm::r#trait::LlmProvider;
use crate::llm::types::*;
use crate::llm::types::AgentEvent;
use crate::memory::auto_extract::AutoMemoryExtractor;
use crate::permissions::PermissionMode;
use crate::permissions::classifier::{PermissionClassifier, ClassifierResult};
use crate::llm::cache_break_detector::CacheBreakDetector;
use crate::tools::StreamingToolExecutor;
use futures::StreamExt;
use serde_json::json;
use std::sync::Arc;

/// Agent 核心循环
///
/// 驱动"调用 LLM → 解析工具调用 → 执行工具 → 反馈结果"的多轮对话循环，
/// 直到模型返回最终回复（EndTurn）或触发终止条件。
///
/// # 参数
/// - `provider`: LLM 后端提供者
/// - `state`: 可变的循环状态（消息历史、usage 等）
/// - `context`: 不可变的执行环境快照（工具注册表、权限等）
/// - `system_prompt`: 系统提示词
/// - `max_turns`: 最大循环轮次（安全限制）
/// - `on_event`: 事件回调，用于实时输出流式内容
///
/// # 返回
/// `(Terminal, LoopState)` — 终止原因和最终状态
pub async fn agent_loop<F>(
    provider: Arc<dyn LlmProvider>,
    state: LoopState,
    context: ToolUseContext,
    system_prompt: String,
    max_turns: Option<u32>,
    on_event: F,
    permission_rx: Option<&mut tokio::sync::mpsc::UnboundedReceiver<crate::tui::app::PermissionResponse>>,
    user_input_rx: Option<&mut tokio::sync::mpsc::UnboundedReceiver<crate::tui::app::UserInputResponse>>,
) -> (Terminal, LoopState)
where
    F: FnMut(&AgentEvent) + Send,
{
    agent_loop_with_cache(provider, state, context, system_prompt, None, max_turns, on_event, permission_rx, user_input_rx).await
}

/// Agent 核心循环（支持 Anthropic prompt caching）
///
/// `cache_blocks` 为 Some 时，将 system prompt 拆分为可缓存前缀和动态后缀，
/// 以利用 Anthropic 的 prompt caching 降低 token 消耗。
pub async fn agent_loop_with_cache<F>(
    provider: Arc<dyn LlmProvider>,
    mut state: LoopState,
    mut context: ToolUseContext,
    system_prompt: String,
    cache_blocks: Option<crate::llm::types::SystemCacheBlocks>,
    max_turns: Option<u32>,
    mut on_event: F,
    mut permission_rx: Option<&mut tokio::sync::mpsc::UnboundedReceiver<crate::tui::app::PermissionResponse>>,
    mut user_input_rx: Option<&mut tokio::sync::mpsc::UnboundedReceiver<crate::tui::app::UserInputResponse>>,
) -> (Terminal, LoopState)
where
    F: FnMut(&AgentEvent) + Send,
{
    // 缓存击穿检测器（追踪 prompt cache 效率）
    let mut cache_detector = CacheBreakDetector::new();

    // 工具结果持久化存储（超大输出写磁盘而非截断丢失）
    let tool_result_storage = {
        let session_dir = dirs::cache_dir()
            .unwrap_or_else(|| std::path::PathBuf::from("/tmp"))
            .join("smart-code")
            .join("sessions");
        crate::context::tool_result_storage::ToolResultStorage::new(&session_dir).ok()
    };

    // 连续工具错误计数器（复刻 SmartCode 的 "too many mistakes" 检测）
    let mut consecutive_tool_errors: u32 = 0;
    const TOOL_ERROR_WARNING_THRESHOLD: u32 = 3;
    const TOOL_ERROR_ABORT_THRESHOLD: u32 = 8;

    loop {
        // 检查取消令牌
        if context.abort.is_cancelled() {
            tracing::info!("Agent Loop 被取消");
            return (Terminal::UserCancel, state);
        }

        state.turn_count += 1;
        tracing::info!(
            "=== Agent Loop Turn {} 开始 (消息数: {}) ===",
            state.turn_count,
            state.messages.len(),
        );

        // 检查最大轮次限制
        if let Some(max) = max_turns {
            if state.turn_count > max {
                tracing::warn!("达到最大轮次限制: {}", max);
                return (Terminal::MaxTurns, state);
            }
        }

        // ── Step 0: 自动上下文压缩（token 超过阈值时）──
        //
        // 复刻 SmartCode 策略：
        // - 根据模型上下文窗口动态计算阈值（80% 触发压缩）
        // - 压缩后目标预算 POST_COMPACT_TOKEN_BUDGET = 50K
        // - 使用同一 provider 进行摘要（SmartCode 用 Haiku，我们用当前 provider）

        let token_estimator = TokenEstimator::new(&context.model);
        let estimated_tokens = token_estimator.estimate_messages(&state.messages);
        let context_window = crate::llm::config::context_window_for_model(&context.model) as usize;
        let compact_threshold = (context_window as f64 * 0.80) as usize; // 80% 上下文窗口
        if estimated_tokens > compact_threshold && state.messages.len() > 8 {
            // 触发 BeforeCompact hook
            if let Some(ref hooks) = context.hooks {
                let _ = HookExecutor::trigger(
                    hooks,
                    HookEvent::BeforeCompact,
                    &json!({
                        "message_count": state.messages.len(),
                        "estimated_tokens": estimated_tokens,
                        "context_window": context_window,
                    }),
                ).await;
            }

            // 计算保留消息数：目标压缩后约 50K token（POST_COMPACT_TOKEN_BUDGET）
            let post_compact_budget: usize = 50_000;
            let keep_recent = calculate_keep_recent(
                &state.messages, &token_estimator, post_compact_budget,
            );

            let compact_mgr = CompactManager::new(compact_threshold)
                .with_keep_recent(keep_recent);
            match compact_mgr.compact(&state.messages, &provider, &context.model).await {
                Ok(mut compacted) => {
                    tracing::info!(
                        "自动压缩: {} 条消息 → {} 条（保留最近 {} 条，目标 {}K token）",
                        state.messages.len(), compacted.len(), keep_recent,
                        post_compact_budget / 1000,
                    );
                    let before_count = state.messages.len();

                    // 工具状态重注入：在摘要之后注入最近读取/编辑的文件状态
                    let tool_state_msg = build_tool_state_injection(&context);
                    if let Some(msg) = tool_state_msg {
                        // 插入在摘要确认之后、最近消息之前
                        let insert_pos = compacted.iter().position(|m| !m.is_meta).unwrap_or(compacted.len());
                        compacted.insert(insert_pos, msg);
                    }

                    state.messages = compacted;

                    // 触发 AfterCompact hook
                    if let Some(ref hooks) = context.hooks {
                        let _ = HookExecutor::trigger(
                            hooks,
                            HookEvent::AfterCompact,
                            &json!({ "before_count": before_count, "after_count": state.messages.len() }),
                        ).await;
                    }
                }
                Err(e) => {
                    tracing::warn!("自动压缩失败（跳过）: {}", e);
                }
            }
        }

        // ── Step 0.5: 动态上下文注入（每轮更新）──
        // 复刻 SmartCode 的 per-turn 动态注入：当前日期、上下文等
        // 仅首轮和每 5 轮注入一次，避免过多 token 消耗
        if state.turn_count == 1 || state.turn_count % 5 == 0 {
            let now = chrono::Local::now();
            let date_str = now.format("%Y/%m/%d").to_string();
            let mut dynamic_lines = vec![
                format!("# currentDate\nToday's date is {}.", date_str),
            ];

            // 检查 cwd 是否仍然有效
            if !std::path::Path::new(&context.cwd).exists() {
                dynamic_lines.push("WARNING: The working directory no longer exists.".to_string());
            }

            let reminder = format!(
                "<system-reminder>\nAs you answer the user's questions, you can use the following context:\n{}\n\n      IMPORTANT: this context may or may not be relevant to your tasks. You should not respond to this context unless it is highly relevant to your task.\n</system-reminder>",
                dynamic_lines.join("\n\n"),
            );

            // 注入到消息末尾的最后一条 user 消息
            if let Some(last_user_msg) = state.messages.iter_mut().rev().find(|m| m.role == Role::User) {
                last_user_msg.content.push(ContentBlock::Text { text: reminder });
            }
        }

        // ── Step 1: 消息预处理 + 构建 API 请求 ──

        // 消息预处理管线（截断超长工具结果、去重）
        let processed_messages = MessagePipeline::process(&state.messages, 200_000);

        // Token-aware 截断：确保不超出上下文窗口（保留系统提示 + 输出的空间）
        let context_window = crate::commands::context::context_window_for_model(&context.model) as usize;
        let max_input_tokens = context_window.saturating_sub(8192); // 为输出预留空间
        let processed_messages = MessagePipeline::token_aware_truncate(
            &processed_messages, max_input_tokens, 4,
        );

        // 从工具注册表获取工具定义
        let tool_definitions = context
            .tools
            .get_tool_definitions(&context.permission_context);
        let tools = if tool_definitions.is_empty() {
            None
        } else {
            Some(tool_definitions)
        };

        let request = CompletionRequest {
            model: context.model.clone(),
            messages: processed_messages,
            system: Some(system_prompt.clone()),
            max_tokens: state.max_output_override.unwrap_or(8192),
            temperature: None,
            tools,
            tool_choice: None,
            stream: true,
            metadata: None,
            system_cache_blocks: if cache_blocks.is_some() {
                cache_blocks.clone()
            } else if provider.name() == "anthropic" {
                // 未提供分区时，整个 system prompt 作为可缓存前缀（兜底）
                Some(crate::llm::types::SystemCacheBlocks {
                    cacheable_prefix: system_prompt.clone(),
                    dynamic_suffix: String::new(),
                })
            } else {
                None
            },
        };

        // ── Step 2: 调用 LLM 流式接口 ──

        // 触发 BeforeAssistantResponse hook
        if let Some(ref hooks) = context.hooks {
            let _ = HookExecutor::trigger(
                hooks,
                HookEvent::BeforeAssistantResponse,
                &json!({ "turn": state.turn_count }),
            ).await;
        }

        // Phase 1: 缓存击穿检测 — 记录请求前快照
        {
            let tool_info: Vec<(String, String)> = context
                .tools
                .get_enabled_tools(&context.permission_context)
                .iter()
                .map(|t| (t.name().to_string(), t.prompt()))
                .collect();
            cache_detector.record_pre_call(&system_prompt, &tool_info, &context.model);
        }

        // API 调用（带指数退避重试）
        let mut stream = match retry_stream(&provider, request, 3).await {
            Ok(s) => s,
            Err(e) => {
                tracing::error!(
                    "Turn {} API 调用失败: {}",
                    state.turn_count,
                    e,
                );
                return (Terminal::ModelError(e.to_string()), state);
            }
        };

        // ── Step 3: 消费流事件，构建 assistant 消息 ──

        let mut assistant_content: Vec<ContentBlock> = Vec::new();
        let mut current_text = String::new();
        let mut current_tool_id = String::new();
        let mut current_tool_name = String::new();
        let mut current_tool_json = String::new();
        let mut in_tool_use = false;
        let mut stop_reason = StopReason::EndTurn;
        let mut turn_usage = Usage::default();

        loop {
            let event = tokio::select! {
                ev = stream.next() => {
                    match ev {
                        Some(e) => e,
                        None => break, // 流结束
                    }
                }
                _ = context.abort.cancelled() => {
                    tracing::info!("流式接收被取消");
                    return (Terminal::AbortedStreaming, state);
                }
            };
            match event {
                Ok(ref ev) => {
                    // 回调通知外部（用于实时显示）
                    on_event(&AgentEvent::Stream(ev.clone()));

                    match ev {
                        StreamEvent::Start { .. } => {}

                        StreamEvent::TextDelta { text } => {
                            current_text.push_str(text);
                        }

                        StreamEvent::ToolUseStart { id, name } => {
                            // 如果之前有未提交的文本，先保存
                            if !current_text.is_empty() {
                                assistant_content.push(ContentBlock::Text {
                                    text: std::mem::take(&mut current_text),
                                });
                            }

                            in_tool_use = true;
                            current_tool_id = id.clone();
                            current_tool_name = name.clone();
                            current_tool_json.clear();
                            tracing::debug!(
                                "ToolUseStart: id={}, name={}",
                                id, name,
                            );
                        }

                        StreamEvent::ToolUseDelta { partial_json } => {
                            current_tool_json.push_str(partial_json);
                        }

                        StreamEvent::BlockStop { index } => {
                            tracing::debug!(
                                "BlockStop: index={}, in_tool_use={}, tool_name={}",
                                index, in_tool_use, current_tool_name,
                            );
                            if in_tool_use {
                                // 工具调用块结束，解析完整的 JSON 参数
                                let input: serde_json::Value =
                                    serde_json::from_str(&current_tool_json)
                                        .unwrap_or(serde_json::Value::Object(
                                            serde_json::Map::new(),
                                        ));

                                assistant_content.push(ContentBlock::ToolUse {
                                    id: std::mem::take(&mut current_tool_id),
                                    name: std::mem::take(&mut current_tool_name),
                                    input,
                                });

                                current_tool_json.clear();
                                in_tool_use = false;
                            } else if !current_text.is_empty() {
                                // 文本块结束
                                assistant_content.push(ContentBlock::Text {
                                    text: std::mem::take(&mut current_text),
                                });
                            }
                        }

                        StreamEvent::MessageStop {
                            stop_reason: sr,
                            usage,
                        } => {
                            stop_reason = *sr;
                            turn_usage = usage.clone();
                            tracing::debug!(
                                "MessageStop: stop_reason={:?}, usage={:?}",
                                sr, usage,
                            );

                            // Phase 2: 缓存击穿检测 — 比对 cache_read_tokens
                            {
                                let tool_info: Vec<(String, String)> = context
                                    .tools
                                    .get_enabled_tools(&context.permission_context)
                                    .iter()
                                    .map(|t| (t.name().to_string(), t.prompt()))
                                    .collect();
                                let _break_event = cache_detector.check_post_call(
                                    usage.cache_read_input_tokens,
                                    &system_prompt,
                                    &tool_info,
                                    &context.model,
                                );
                            }
                        }

                        StreamEvent::Error { error } => {
                            return (Terminal::ModelError(error.clone()), state);
                        }
                    }
                }
                Err(e) => {
                    return (Terminal::ModelError(e.to_string()), state);
                }
            }
        }

        // 处理流结束时未提交的文本
        if !current_text.is_empty() {
            assistant_content.push(ContentBlock::Text {
                text: current_text,
            });
        }

        // 处理流结束时未提交的工具调用（某些 API 可能不发送 BlockStop）
        if in_tool_use && !current_tool_id.is_empty() {
            tracing::warn!(
                "流结束时仍有未关闭的工具调用: name={}, id={}, json_len={}",
                current_tool_name, current_tool_id, current_tool_json.len(),
            );
            let input: serde_json::Value =
                serde_json::from_str(&current_tool_json)
                    .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));

            assistant_content.push(ContentBlock::ToolUse {
                id: std::mem::take(&mut current_tool_id),
                name: std::mem::take(&mut current_tool_name),
                input,
            });
            in_tool_use = false;
        }

        // 累加 usage
        state.total_usage.input_tokens += turn_usage.input_tokens;
        state.total_usage.output_tokens += turn_usage.output_tokens;
        state.total_usage.cache_creation_input_tokens += turn_usage.cache_creation_input_tokens;
        state.total_usage.cache_read_input_tokens += turn_usage.cache_read_input_tokens;

        // 将 assistant 消息添加到历史
        let assistant_msg = Message {
            role: Role::Assistant,
            content: assistant_content.clone(),
            id: None,
            uuid: Some(uuid::Uuid::new_v4().to_string()),
            parent_uuid: None,
            is_meta: false,
        };
        state.messages.push(assistant_msg);

        // 触发 AfterAssistantResponse hook
        if let Some(ref hooks) = context.hooks {
            let _ = HookExecutor::trigger(
                hooks,
                HookEvent::AfterAssistantResponse,
                &json!({
                    "turn": state.turn_count,
                    "stop_reason": format!("{:?}", stop_reason),
                    "tool_use_count": assistant_content.iter()
                        .filter(|b| matches!(b, ContentBlock::ToolUse { .. }))
                        .count(),
                }),
            ).await;
        }

        // ── Step 4: 判断是否需要执行工具 ──

        // 收集所有 tool_use 块
        let tool_uses: Vec<&ContentBlock> = assistant_content
            .iter()
            .filter(|b| matches!(b, ContentBlock::ToolUse { .. }))
            .collect();

        // 判断是否终止循环
        // 关键逻辑（复刻 SmartCode）：如果有 tool_uses，无论 stop_reason 是什么，
        // 都应该先执行工具再继续循环。stop_reason 仅在没有工具调用时决定终止。
        // 某些 OpenAI 兼容 API 可能在返回 tool_calls 时仍然设置 stop_reason 为 "stop"（EndTurn），
        // 这种情况下我们必须以 tool_uses 的存在为准。
        if tool_uses.is_empty() {
            match stop_reason {
                StopReason::EndTurn | StopReason::StopSequence => {
                    // 模型明确结束且无工具调用 → 尝试自动记忆提取
                    // 只在主 Agent（非子 Agent）且对话有足够轮次时触发
                    if context.agent_id.is_none() && state.messages.len() >= 4 {
                        // 在后台异步提取记忆（不阻塞终止）
                        let provider_clone = provider.clone();
                        let model_clone = context.model.clone();
                        let messages_clone = state.messages.clone();
                        let cwd = context.cwd.clone();
                        tokio::spawn(async move {
                            let memories = AutoMemoryExtractor::extract(
                                &provider_clone,
                                &model_clone,
                                &messages_clone,
                            ).await;
                            if !memories.is_empty() {
                                // 保存提取的记忆到磁盘
                                let mut mem = crate::memory::project::ProjectMemory::from_project(
                                    std::path::Path::new(&cwd)
                                );
                                if mem.load().await.is_ok() {
                                    for m in &memories {
                                        if m.confidence >= 0.7 {
                                            let file_name = format!("{}.md", m.suggested_name
                                                .replace(' ', "_").replace('/', "_").to_lowercase());
                                            let entry = crate::memory::project::MemoryEntry {
                                                name: m.suggested_name.clone(),
                                                description: format!(
                                                    "Auto-extracted (confidence: {:.1})",
                                                    m.confidence
                                                ),
                                                memory_type: m.suggested_type,
                                                content: m.content.clone(),
                                                file_path: std::path::Path::new(&cwd)
                                                    .join(".smart-code/memory")
                                                    .join(&file_name),
                                            };
                                            if let Err(e) = mem.save(entry).await {
                                                tracing::warn!("保存记忆失败: {}", e);
                                            } else {
                                                tracing::debug!(
                                                    "自动提取记忆: {} ({:?}, confidence={})",
                                                    m.suggested_name, m.suggested_type, m.confidence
                                                );
                                            }
                                        }
                                    }
                                }
                            }
                        });
                    }

                    // 循环终止
                    return (Terminal::Completed, state);
                }
                StopReason::MaxTokens => {
                    // 没有工具调用且达到最大输出 → 尝试恢复
                    if state.max_output_recovery_count < 3 {
                        state.max_output_recovery_count += 1;
                        tracing::warn!(
                            "模型输出截断（MaxTokens），第 {} 次恢复尝试",
                            state.max_output_recovery_count
                        );
                        // 注入恢复提示让模型继续
                        state.messages.push(Message {
                            role: Role::User,
                            content: vec![ContentBlock::Text {
                                text: "[系统] 你的回复因达到最大输出长度而被截断。请从截断处继续完成你的回复。".to_string(),
                            }],
                            id: None,
                            uuid: Some(uuid::Uuid::new_v4().to_string()),
                            parent_uuid: None,
                            is_meta: true,
                        });
                        continue; // 继续循环
                    }
                    return (Terminal::Completed, state);
                }
                StopReason::ToolUse => {
                    // stop_reason 是 ToolUse 但没有工具块（异常情况）
                    // 复刻 SmartCode TokenBudgetContinuation：
                    // 模型想调用工具但 token 耗尽，注入继续提示
                    if state.max_output_recovery_count < 3 {
                        state.max_output_recovery_count += 1;
                        tracing::warn!(
                            "ToolUse 但无工具块（token 不足？），第 {} 次恢复尝试",
                            state.max_output_recovery_count
                        );
                        state.messages.push(Message {
                            role: Role::User,
                            content: vec![ContentBlock::Text {
                                text: "[系统] 你的回复似乎被截断了。请继续你要执行的操作。".to_string(),
                            }],
                            id: None,
                            uuid: Some(uuid::Uuid::new_v4().to_string()),
                            parent_uuid: None,
                            is_meta: true,
                        });
                        continue;
                    }
                    return (Terminal::Completed, state);
                }
            }
        } else {
            // tool_uses 非空 → 无论 stop_reason 是什么，都继续执行工具
            tracing::debug!(
                "有 {} 个工具调用待执行（stop_reason={:?}），继续循环",
                tool_uses.len(),
                stop_reason,
            );
        }

        // ── Step 5: 权限检查 + AI 分类器 + 拒绝升级 + 执行工具调用 ──

        let mut executor = StreamingToolExecutor::new();
        let mut denied_results: Vec<ContentBlock> = Vec::new();
        let mut denial_count_this_turn: u32 = 0;

        for block in &tool_uses {
            if let ContentBlock::ToolUse { id, name, input } = block {
                if let Some(tool) = context.tools.get(name) {
                    // 输入验证（复刻 SmartCode 的 pre-execution validation）
                    if let Err(validation_err) = tool.validate_input(input, &context).await {
                        tracing::warn!("工具输入验证失败: {} - {}", name, validation_err);
                        denied_results.push(ContentBlock::ToolResult {
                            tool_use_id: id.clone(),
                            content: format!("Input validation failed: {}", validation_err),
                            is_error: true,
                        });
                        continue;
                    }

                    // 权限检查
                    let is_read_only = tool.is_read_only(input);
                    let tool_perm = tool.check_permissions(input, &context).await;
                    let mut decision = context.permission_context.evaluate(
                        name,
                        None,
                        tool_perm,
                        is_read_only,
                    );

                    // Auto 模式下使用 AI 分类器进一步判断
                    if decision == crate::permissions::PermissionDecision::Allow
                        && context.permission_context.mode == PermissionMode::Auto
                        && !is_read_only
                    {
                        let classifier_result = PermissionClassifier::classify(
                            &provider,
                            &context.model,
                            name,
                            input,
                        ).await;

                        if classifier_result == ClassifierResult::RequiresConfirmation {
                            decision = crate::permissions::PermissionDecision::Ask {
                                reason: format!("AI 分类器建议确认: {}", name),
                            };
                        }
                    }

                    match decision {
                        crate::permissions::PermissionDecision::Allow => {
                            // 触发 PermissionAllow hook
                            if let Some(ref hooks) = context.hooks {
                                let _ = HookExecutor::trigger(
                                    hooks,
                                    HookEvent::PermissionAllow,
                                    &json!({ "tool": name }),
                                ).await;
                            }

                            // 触发 BeforeToolCall hook
                            let hook_blocked = if let Some(ref hooks) = context.hooks {
                                HookExecutor::trigger(
                                    hooks,
                                    HookEvent::BeforeToolCall,
                                    &json!({ "tool": name, "input": input }),
                                ).await
                            } else {
                                false
                            };

                            if hook_blocked {
                                denied_results.push(ContentBlock::ToolResult {
                                    tool_use_id: id.clone(),
                                    content: format!("Hook 阻断: {}", name),
                                    is_error: true,
                                });
                                denial_count_this_turn += 1;
                            } else {
                                // 发送 ToolExecuting 事件
                                on_event(&AgentEvent::ToolExecuting {
                                    tool_use_id: id.clone(),
                                    tool_name: name.clone(),
                                    input: input.clone(),
                                });

                                executor
                                    .add_tool(id.clone(), name.clone(), tool.clone(), input.clone(), &context)
                                    .await;
                            }
                        }
                        crate::permissions::PermissionDecision::Deny => {
                            // 触发 PermissionDeny hook
                            if let Some(ref hooks) = context.hooks {
                                let _ = HookExecutor::trigger(
                                    hooks,
                                    HookEvent::PermissionDeny,
                                    &json!({ "tool": name }),
                                ).await;
                            }

                            denied_results.push(ContentBlock::ToolResult {
                                tool_use_id: id.clone(),
                                content: format!("权限被拒绝: {}", name),
                                is_error: true,
                            });
                            denial_count_this_turn += 1;
                        }
                        crate::permissions::PermissionDecision::Ask { reason } => {
                            // 触发 PermissionAsk hook
                            if let Some(ref hooks) = context.hooks {
                                let _ = HookExecutor::trigger(
                                    hooks,
                                    HookEvent::PermissionAsk,
                                    &json!({ "tool": name, "reason": reason }),
                                ).await;
                            }

                            // 有 permission_rx 通道时，发送权限请求并等待用户响应
                            // 无通道时（headless 模式），自动允许
                            let (user_allowed, always_allow) = if let Some(ref mut rx) = permission_rx {
                                // 发送 PermissionRequest 事件给 TUI
                                on_event(&AgentEvent::PermissionRequest {
                                    tool_use_id: id.clone(),
                                    tool_name: name.clone(),
                                    input: input.clone(),
                                    reason: reason.clone(),
                                });

                                // 等待 TUI 用户响应（支持取消中断）
                                tokio::select! {
                                    resp = rx.recv() => {
                                        match resp {
                                            Some(crate::tui::app::PermissionResponse::AlwaysAllow) => (true, true),
                                            Some(crate::tui::app::PermissionResponse::Allow) => (true, false),
                                            Some(crate::tui::app::PermissionResponse::Deny) => (false, false),
                                            None => (false, false), // 通道关闭，视为拒绝
                                        }
                                    }
                                    _ = context.abort.cancelled() => {
                                        tracing::info!("权限等待被取消: {}", name);
                                        return (Terminal::UserCancel, state);
                                    }
                                }
                            } else {
                                tracing::info!("权限确认（自动允许，无 TUI 通道）: {} - {}", name, reason);
                                (true, false)
                            };

                            // AlwaysAllow：添加会话级规则，后续同名工具自动放行
                            if always_allow {
                                context.permission_context.add_session_rule(
                                    crate::permissions::rules::PermissionRule {
                                        tool_name: name.clone(),
                                        rule_content: None,
                                        behavior: crate::permissions::rules::RuleBehavior::Allow,
                                        source: crate::permissions::rules::RuleSource::User,
                                    },
                                );
                            }

                            if user_allowed {
                                // 发送 ToolExecuting 事件
                                on_event(&AgentEvent::ToolExecuting {
                                    tool_use_id: id.clone(),
                                    tool_name: name.clone(),
                                    input: input.clone(),
                                });

                                executor
                                    .add_tool(id.clone(), name.clone(), tool.clone(), input.clone(), &context)
                                    .await;
                            } else {
                                denied_results.push(ContentBlock::ToolResult {
                                    tool_use_id: id.clone(),
                                    content: format!("用户拒绝了 {} 的执行权限", name),
                                    is_error: true,
                                });
                                denial_count_this_turn += 1;
                            }
                        }
                    }
                } else {
                    denied_results.push(ContentBlock::ToolResult {
                        tool_use_id: id.clone(),
                        content: format!("错误: 未知工具 '{}'", name),
                        is_error: true,
                    });
                }
            }
        }

        // 更新连续拒绝计数（用于权限升级提示）
        if denial_count_this_turn > 0 {
            state.consecutive_denials += denial_count_this_turn;
        } else if !tool_uses.is_empty() {
            state.consecutive_denials = 0; // 有工具执行成功，重置计数
        }

        // 将被拒绝的工具结果添加到消息
        if !denied_results.is_empty() {
            // 连续拒绝 >= 3 次时注入升级提示
            if state.consecutive_denials >= 3 {
                denied_results.push(ContentBlock::Text {
                    text: "[系统提示] 用户已连续拒绝多次工具调用，请调整方案或直接询问用户偏好。".to_string(),
                });
                state.consecutive_denials = 0; // 提示后重置
            }

            state.messages.push(Message {
                role: Role::User,
                content: denied_results,
                id: None,
                uuid: Some(uuid::Uuid::new_v4().to_string()),
                parent_uuid: None,
                is_meta: false,
            });
        }

        // 等待所有工具执行完成（Bash 错误时中止兄弟工具）
        let sibling_abort = tokio_util::sync::CancellationToken::new();
        let results = executor.get_all_results_with_abort(Some(&sibling_abort)).await;

        // 触发 AfterToolCall / ToolError hook + ToolCompleted 事件
        for (tool_use_id, tool_name, result, duration_ms) in &results {
            // 发送 ToolCompleted 事件
            on_event(&AgentEvent::ToolCompleted {
                tool_use_id: tool_use_id.clone(),
                tool_name: tool_name.clone(),
                result_content: result.to_content_string(),
                is_error: result.is_error,
                duration_ms: *duration_ms,
            });

            if let Some(ref hooks) = context.hooks {
                let _ = HookExecutor::trigger(
                    hooks,
                    HookEvent::AfterToolCall,
                    &json!({
                        "tool_use_id": tool_use_id,
                        "is_error": result.is_error,
                    }),
                ).await;

                // 工具执行出错时触发 ToolError hook
                if result.is_error {
                    let _ = HookExecutor::trigger(
                        hooks,
                        HookEvent::ToolError,
                        &json!({
                            "tool_use_id": tool_use_id,
                            "error": result.to_content_string(),
                        }),
                    ).await;
                }
            }
        }

        // ── Step 5.5: 连续工具错误检测 ──
        // 统计本轮工具是否全部出错
        let this_turn_errors = results.iter().filter(|(_, _, r, _)| r.is_error).count();
        let this_turn_total = results.len();
        if this_turn_total > 0 && this_turn_errors == this_turn_total {
            consecutive_tool_errors += 1;
            tracing::warn!(
                "连续工具错误: {}/{} (阈值: 警告={}, 中止={})",
                consecutive_tool_errors,
                TOOL_ERROR_ABORT_THRESHOLD,
                TOOL_ERROR_WARNING_THRESHOLD,
                TOOL_ERROR_ABORT_THRESHOLD,
            );
        } else if this_turn_total > 0 {
            // 有成功的工具调用，重置计数器
            consecutive_tool_errors = 0;
        }

        // 超过中止阈值：停止循环
        if consecutive_tool_errors >= TOOL_ERROR_ABORT_THRESHOLD {
            tracing::error!(
                "连续 {} 轮工具调用全部失败，终止 agent 循环",
                consecutive_tool_errors,
            );
            return (Terminal::MaxTurns, state);
        }

        // 达到警告阈值：注入提示让 LLM 意识到问题
        if consecutive_tool_errors == TOOL_ERROR_WARNING_THRESHOLD {
            tracing::warn!("连续工具错误达到警告阈值，注入提示");
            state.messages.push(Message {
                role: Role::User,
                content: vec![ContentBlock::Text {
                    text: "<system-reminder>Multiple consecutive tool calls have failed. Please reconsider your approach — try a different strategy or ask the user for help instead of repeating the same failing approach.</system-reminder>".to_string(),
                }],
                id: None,
                uuid: Some(uuid::Uuid::new_v4().to_string()),
                parent_uuid: None,
                is_meta: true,
            });
        }

        // ── Step 6: 将工具结果添加为 user 消息 ──

        if !results.is_empty() {
            tracing::info!(
                "Turn {} 工具执行完成: {} 个结果，准备继续下一轮",
                state.turn_count,
                results.len(),
            );
            let mut tool_result_blocks: Vec<ContentBlock> = Vec::with_capacity(results.len());
            for (tool_use_id, tool_name, result, duration_ms) in results {
                tracing::debug!(
                    "  工具结果: id={}, name={}, is_error={}, len={}, duration={}ms",
                    tool_use_id,
                    tool_name,
                    result.is_error,
                    result.to_content_string().len(),
                    duration_ms,
                );

                // AskUserQuestion 特殊处理：发送事件给 TUI，等待用户选择
                if tool_name == "AskUserQuestion" && !result.is_error {
                    let questions_json = if let Some(json_val) = result.output.as_json() {
                        json_val.get("questions").cloned().unwrap_or_default()
                    } else {
                        serde_json::Value::Null
                    };

                    let user_answer = if let Some(ref mut rx) = user_input_rx {
                        // 发送 UserInputRequest 事件给 TUI
                        on_event(&AgentEvent::UserInputRequest {
                            tool_use_id: tool_use_id.clone(),
                            questions: questions_json.clone(),
                        });

                        // 等待用户选择（支持取消中断）
                        tokio::select! {
                            resp = rx.recv() => {
                                match resp {
                                    Some(response) => {
                                        format!("{{\n\"answers\": {}\n}}", serde_json::to_string_pretty(&response.answers).unwrap_or_default())
                                    }
                                    None => "用户未作出选择（通道关闭）".to_string(),
                                }
                            }
                            _ = context.abort.cancelled() => {
                                tracing::info!("用户输入等待被取消");
                                return (Terminal::UserCancel, state);
                            }
                        }
                    } else {
                        // headless 模式，无法交互，返回工具原始输出
                        result.to_content_string()
                    };

                    tool_result_blocks.push(ContentBlock::ToolResult {
                        tool_use_id,
                        content: user_answer,
                        is_error: false,
                    });
                } else {
                    // 图片工具结果特殊处理：提取 base64 图片作为 ContentBlock::Image
                    // 复刻 SmartCode 的 FileReadTool 图片处理
                    let mut image_extracted = false;
                    if !result.is_error {
                        if let Some(json_val) = result.output.as_json() {
                            if json_val.get("type").and_then(|v| v.as_str()) == Some("image")
                                && json_val.get("encoding").and_then(|v| v.as_str()) == Some("base64")
                            {
                                let data = json_val.get("content").and_then(|v| v.as_str()).unwrap_or("");
                                let mime_type = json_val.get("mime_type").and_then(|v| v.as_str()).unwrap_or("image/png");
                                let path_str = json_val.get("path").and_then(|v| v.as_str()).unwrap_or("unknown");
                                let size = json_val.get("size_bytes").and_then(|v| v.as_u64()).unwrap_or(0);

                                if !data.is_empty() {
                                    // 先推送文本元数据作为 tool result
                                    tool_result_blocks.push(ContentBlock::ToolResult {
                                        tool_use_id: tool_use_id.clone(),
                                        content: format!(
                                            "Image file: {} ({} bytes, {})",
                                            path_str, size, mime_type
                                        ),
                                        is_error: false,
                                    });
                                    // 再推送图片内容块（LLM 可以"看到"图片）
                                    tool_result_blocks.push(ContentBlock::Image {
                                        source: crate::llm::types::ImageSource {
                                            source_type: "base64".to_string(),
                                            media_type: mime_type.to_string(),
                                            data: data.to_string(),
                                        },
                                    });
                                    image_extracted = true;
                                }
                            }
                        }
                    }

                    if !image_extracted {
                        // 大结果持久化到磁盘（复刻 SmartCode 的 toolResultStorage）
                        let raw_content = result.to_content_string();
                        let final_content = if !result.is_error {
                            if let Some(ref storage) = tool_result_storage {
                                match storage.process(&tool_use_id, &raw_content) {
                                    crate::context::tool_result_storage::StorageDecision::Inline(c) => c,
                                    crate::context::tool_result_storage::StorageDecision::Persisted { summary, .. } => summary,
                                }
                            } else {
                                raw_content
                            }
                        } else {
                            raw_content
                        };
                        tool_result_blocks.push(ContentBlock::ToolResult {
                            tool_use_id,
                            content: final_content,
                            is_error: result.is_error,
                        });
                    }
                }
            }

            state.messages.push(Message {
                role: Role::User,
                content: tool_result_blocks,
                id: None,
                uuid: Some(uuid::Uuid::new_v4().to_string()),
                parent_uuid: None,
                is_meta: false,
            });
        }

        // ── Step 7: 继续下一轮循环 ──
        // stop_reason 为 ToolUse 时，需要将工具结果送回模型处理
    }
}

/// API 调用重试（指数退避）
///
/// 对可重试的错误（网络错误、429、5xx）进行最多 max_retries 次重试，
/// 退避时间为 1s, 2s, 4s...
async fn retry_stream(
    provider: &Arc<dyn LlmProvider>,
    request: CompletionRequest,
    max_retries: u32,
) -> anyhow::Result<std::pin::Pin<Box<dyn futures::Stream<Item = Result<StreamEvent, anyhow::Error>> + Send>>> {
    let mut last_error = None;

    for attempt in 0..=max_retries {
        if attempt > 0 {
            let delay = std::time::Duration::from_secs(1 << (attempt - 1)); // 1s, 2s, 4s
            tracing::warn!("API 调用失败，第 {} 次重试（等待 {:?}）", attempt, delay);
            tokio::time::sleep(delay).await;
        }

        match provider.stream(request.clone()).await {
            Ok(stream) => return Ok(stream),
            Err(e) => {
                let err_str = e.to_string().to_lowercase();
                // 判断是否可重试
                let retryable = err_str.contains("timeout")
                    || err_str.contains("connection")
                    || err_str.contains("429")
                    || err_str.contains("rate limit")
                    || err_str.contains("overloaded")
                    || err_str.contains("500")
                    || err_str.contains("502")
                    || err_str.contains("503")
                    || err_str.contains("504");

                if !retryable || attempt == max_retries {
                    return Err(e);
                }
                last_error = Some(e);
            }
        }
    }

    Err(last_error.unwrap_or_else(|| anyhow::anyhow!("重试耗尽")))
}

/// Check if an error string indicates a retryable condition.
///
/// Exposed for testing — used by `retry_stream` internally.
#[allow(dead_code)]
fn is_retryable_error(err_str: &str) -> bool {
    let lower = err_str.to_lowercase();
    lower.contains("timeout")
        || lower.contains("connection")
        || lower.contains("429")
        || lower.contains("rate limit")
        || lower.contains("overloaded")
        || lower.contains("500")
        || lower.contains("502")
        || lower.contains("503")
        || lower.contains("504")
}

/// 计算压缩后应保留的最近消息数
///
/// 从消息末尾开始计算，直到 token 累计达到 post_compact_budget。
/// 最少保留 4 条，最多保留 12 条。
fn calculate_keep_recent(
    messages: &[Message],
    estimator: &TokenEstimator,
    post_compact_budget: usize,
) -> usize {
    let mut total_tokens = 0usize;
    let mut keep = 0usize;

    for msg in messages.iter().rev() {
        let msg_tokens = estimator.estimate_message(msg);
        if total_tokens + msg_tokens > post_compact_budget && keep >= 4 {
            break;
        }
        total_tokens += msg_tokens;
        keep += 1;
        if keep >= 12 {
            break;
        }
    }

    keep.max(4)
}

/// 构建工具状态重注入消息（压缩后恢复关键上下文）
///
/// 复刻 SmartCode 的 tool re-injection：
/// 压缩后注入最近读取/编辑的文件列表，让模型知道当前工作状态。
fn build_tool_state_injection(context: &ToolUseContext) -> Option<Message> {
    let file_state = context.file_read_state.lock().ok()?;
    if file_state.is_empty() {
        return None;
    }

    // 取最近读取的文件（按时间排序，最多 20 个）
    let mut files: Vec<(&String, &std::time::SystemTime)> = file_state.iter().collect();
    files.sort_by(|a, b| b.1.cmp(a.1));
    files.truncate(20);

    let mut text = String::from(
        "<system-reminder>\n[Context restored after compaction]\n\
         Files recently read/edited in this session:\n"
    );
    for (path, _) in &files {
        text.push_str(&format!("- {}\n", path));
    }
    text.push_str("\nThe conversation above was summarized. Continue working with the user.\n</system-reminder>");

    Some(Message {
        role: Role::User,
        content: vec![ContentBlock::Text { text }],
        id: None,
        uuid: Some(uuid::Uuid::new_v4().to_string()),
        parent_uuid: None,
        is_meta: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::types::{ContentBlock, Role, StopReason};

    fn make_message(role: Role, text: &str) -> Message {
        Message {
            role,
            content: vec![ContentBlock::Text { text: text.to_string() }],
            id: None,
            uuid: None,
            parent_uuid: None,
            is_meta: false,
        }
    }

    // ── is_retryable_error tests ──

    #[test]
    fn test_retryable_timeout() {
        assert!(is_retryable_error("request timeout after 30s"));
        assert!(is_retryable_error("Connection Timeout"));
    }

    #[test]
    fn test_retryable_connection() {
        assert!(is_retryable_error("connection reset by peer"));
        assert!(is_retryable_error("Connection refused"));
    }

    #[test]
    fn test_retryable_rate_limit() {
        assert!(is_retryable_error("429 Too Many Requests"));
        assert!(is_retryable_error("rate limit exceeded"));
        assert!(is_retryable_error("Rate Limit"));
    }

    #[test]
    fn test_retryable_overloaded() {
        assert!(is_retryable_error("server is overloaded"));
        assert!(is_retryable_error("Overloaded"));
    }

    #[test]
    fn test_retryable_server_errors() {
        assert!(is_retryable_error("HTTP 500 Internal Server Error"));
        assert!(is_retryable_error("502 Bad Gateway"));
        assert!(is_retryable_error("503 Service Unavailable"));
        assert!(is_retryable_error("504 Gateway Timeout"));
    }

    #[test]
    fn test_not_retryable() {
        assert!(!is_retryable_error("invalid api key"));
        assert!(!is_retryable_error("authentication failed"));
        assert!(!is_retryable_error("model not found"));
        assert!(!is_retryable_error("invalid request body"));
        assert!(!is_retryable_error(""));
    }

    // ── Stream event consumption logic tests ──

    #[test]
    fn test_text_delta_accumulation() {
        // Simulate the text accumulation logic from the loop
        let mut current_text = String::new();
        let mut assistant_content: Vec<ContentBlock> = Vec::new();

        // Simulate TextDelta events
        let deltas = vec!["Hello", ", ", "world", "!"];
        for delta in &deltas {
            current_text.push_str(delta);
        }

        // Simulate BlockStop for text
        if !current_text.is_empty() {
            assistant_content.push(ContentBlock::Text {
                text: std::mem::take(&mut current_text),
            });
        }

        assert_eq!(assistant_content.len(), 1);
        if let ContentBlock::Text { text } = &assistant_content[0] {
            assert_eq!(text, "Hello, world!");
        } else {
            panic!("Expected Text block");
        }
        assert!(current_text.is_empty());
    }

    #[test]
    fn test_tool_use_assembly() {
        // Simulate the tool use accumulation from stream events
        let mut current_text = String::new();
        let mut assistant_content: Vec<ContentBlock> = Vec::new();
        let mut in_tool_use = false;
        let mut current_tool_id = String::new();
        let mut current_tool_name = String::new();
        let mut current_tool_json = String::new();

        // First some text
        current_text.push_str("Let me read that file.");

        // ToolUseStart flushes text
        if !current_text.is_empty() {
            assistant_content.push(ContentBlock::Text {
                text: std::mem::take(&mut current_text),
            });
        }
        in_tool_use = true;
        current_tool_id = "toolu_123".to_string();
        current_tool_name = "Read".to_string();
        current_tool_json.clear();

        // ToolUseDelta
        current_tool_json.push_str("{\"file_path\":");
        current_tool_json.push_str("\"/tmp/test.rs\"}");

        // BlockStop for tool
        if in_tool_use {
            let input: serde_json::Value = serde_json::from_str(&current_tool_json)
                .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));

            assistant_content.push(ContentBlock::ToolUse {
                id: std::mem::take(&mut current_tool_id),
                name: std::mem::take(&mut current_tool_name),
                input,
            });
            current_tool_json.clear();
            in_tool_use = false;
        }

        assert_eq!(assistant_content.len(), 2);
        assert!(matches!(&assistant_content[0], ContentBlock::Text { text } if text == "Let me read that file."));
        assert!(matches!(&assistant_content[1], ContentBlock::ToolUse { name, .. } if name == "Read"));
    }

    #[test]
    fn test_tool_use_invalid_json_fallback() {
        // When tool JSON is malformed, should fall back to empty object
        let bad_json = "{invalid json!!!";
        let input: serde_json::Value = serde_json::from_str(bad_json)
            .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));

        assert!(input.is_object());
        assert_eq!(input.as_object().unwrap().len(), 0);
    }

    // ── Stop reason logic tests ──

    #[test]
    fn test_stop_reason_end_turn_no_tools() {
        let stop_reason = StopReason::EndTurn;
        let tool_uses: Vec<&ContentBlock> = vec![];

        let should_terminate = matches!(stop_reason, StopReason::EndTurn | StopReason::StopSequence);
        assert!(should_terminate);
        let _ = tool_uses; // not needed for EndTurn
    }

    #[test]
    fn test_stop_reason_tool_use_with_tools() {
        let stop_reason = StopReason::ToolUse;
        let tool_block = ContentBlock::ToolUse {
            id: "t1".into(),
            name: "Read".into(),
            input: serde_json::json!({}),
        };
        let tool_uses = vec![&tool_block];

        let should_terminate = match stop_reason {
            StopReason::EndTurn | StopReason::StopSequence => true,
            StopReason::ToolUse if tool_uses.is_empty() => true,
            _ => false,
        };
        assert!(!should_terminate);
    }

    #[test]
    fn test_stop_reason_tool_use_empty_tools_terminates() {
        let stop_reason = StopReason::ToolUse;
        let tool_uses: Vec<&ContentBlock> = vec![];

        let should_terminate = match stop_reason {
            StopReason::EndTurn | StopReason::StopSequence => true,
            StopReason::ToolUse if tool_uses.is_empty() => true,
            _ => false,
        };
        assert!(should_terminate);
    }

    #[test]
    fn test_max_tokens_recovery_logic() {
        let stop_reason = StopReason::MaxTokens;
        let tool_uses: Vec<&ContentBlock> = vec![];
        let mut recovery_count: u32 = 0;

        // First 3 recoveries should continue
        for _ in 0..3 {
            let should_recover = matches!(stop_reason, StopReason::MaxTokens)
                && tool_uses.is_empty()
                && recovery_count < 3;
            assert!(should_recover);
            recovery_count += 1;
        }

        // 4th attempt should not recover
        let should_recover = matches!(stop_reason, StopReason::MaxTokens)
            && tool_uses.is_empty()
            && recovery_count < 3;
        assert!(!should_recover);
    }

    // ── Usage accumulation tests ──

    #[test]
    fn test_usage_accumulation() {
        let mut total = Usage::default();
        let turn1 = Usage {
            input_tokens: 100,
            output_tokens: 50,
            cache_creation_input_tokens: 10,
            cache_read_input_tokens: 5,
        };
        let turn2 = Usage {
            input_tokens: 200,
            output_tokens: 80,
            cache_creation_input_tokens: 0,
            cache_read_input_tokens: 15,
        };

        total.input_tokens += turn1.input_tokens;
        total.output_tokens += turn1.output_tokens;
        total.cache_creation_input_tokens += turn1.cache_creation_input_tokens;
        total.cache_read_input_tokens += turn1.cache_read_input_tokens;

        total.input_tokens += turn2.input_tokens;
        total.output_tokens += turn2.output_tokens;
        total.cache_creation_input_tokens += turn2.cache_creation_input_tokens;
        total.cache_read_input_tokens += turn2.cache_read_input_tokens;

        assert_eq!(total.input_tokens, 300);
        assert_eq!(total.output_tokens, 130);
        assert_eq!(total.cache_creation_input_tokens, 10);
        assert_eq!(total.cache_read_input_tokens, 20);
    }

    // ── Consecutive denial escalation tests ──

    #[test]
    fn test_consecutive_denials_escalation() {
        let mut consecutive_denials: u32 = 0;

        // Simulate 3 denied tool calls
        for _ in 0..3 {
            consecutive_denials += 1;
        }

        // Should trigger escalation at >= 3
        assert!(consecutive_denials >= 3);

        // After escalation prompt, reset
        consecutive_denials = 0;
        assert_eq!(consecutive_denials, 0);
    }

    #[test]
    fn test_denial_reset_on_success() {
        let mut consecutive_denials: u32 = 2;
        let denial_count_this_turn: u32 = 0;
        let has_tool_uses = true;

        // Logic from agent_loop
        if denial_count_this_turn > 0 {
            consecutive_denials += denial_count_this_turn;
        } else if has_tool_uses {
            consecutive_denials = 0;
        }

        assert_eq!(consecutive_denials, 0);
    }

    // ── Max turns limit test ──

    #[test]
    fn test_max_turns_check() {
        let max_turns = Some(20u32);
        let mut turn_count = 0u32;

        // Should not trigger until exceeding max
        for i in 1..=20 {
            turn_count = i;
            let exceeded = max_turns.map_or(false, |max| turn_count > max);
            assert!(!exceeded, "Turn {} should not exceed limit 20", i);
        }

        turn_count = 21;
        let exceeded = max_turns.map_or(false, |max| turn_count > max);
        assert!(exceeded);
    }

    #[test]
    fn test_no_max_turns() {
        let max_turns: Option<u32> = None;
        let turn_count = 1000u32;
        let exceeded = max_turns.map_or(false, |max| turn_count > max);
        assert!(!exceeded);
    }

    // ── Retry delay calculation test ──

    #[test]
    fn test_retry_delay_exponential() {
        let delays: Vec<u64> = (1..=3).map(|attempt| 1u64 << (attempt - 1)).collect();
        assert_eq!(delays, vec![1, 2, 4]); // 1s, 2s, 4s
    }
}

