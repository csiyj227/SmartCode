use crate::hooks::events::HookEvent;
use crate::hooks::executor::HookExecutor;
use crate::hooks::registry::HookRegistry;
use crate::llm::r#trait::LlmProvider;
use crate::llm::types::*;
use crate::tools::registry::ToolRegistry;
use crate::permissions::PermissionContext;
// SystemPromptBuilder used indirectly via DefaultPromptFactory
use crate::session::SessionStorage;
use crate::utils::checkpoint::CheckpointManager;
use super::r#loop::agent_loop_with_cache;
use super::state::{LoopState, Terminal};
use super::context::ToolUseContext;
use serde_json::json;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use super::cost_tracker::AgentCostTracker;

/// 会话级编排器
///
/// 管理对话生命周期、消息历史、累计 usage 和权限追踪。
/// 每次 `submit_message()` 调用会构建新的 ToolUseContext 快照，
/// 并驱动内层 agent_loop 执行。
pub struct AgentEngine {
    /// LLM 提供者
    provider: Arc<dyn LlmProvider>,
    /// 工具注册表
    tools: Arc<ToolRegistry>,
    /// 权限上下文
    permission_context: PermissionContext,
    /// 消息历史（跨轮次持续）
    messages: Vec<Message>,
    /// 累计 token 使用量
    total_usage: Usage,
    /// 当前模型名
    model: String,
    /// 会话 ID
    pub session_id: String,
    /// 工作目录
    pub cwd: String,
    /// 最大预算（美元）
    pub max_budget_usd: Option<f64>,
    /// 取消令牌
    abort: tokio_util::sync::CancellationToken,
    /// 会话存储（可选）
    session_storage: Option<SessionStorage>,
    /// Hook 注册表（可选）
    hooks: Option<Arc<HookRegistry>>,
    /// 会话是否已启动（用于 SessionStart hook 只触发一次）
    session_started: bool,
    /// 文件读取状态跟踪（路径 → 最后读取时间戳），跨轮次共享
    file_read_state: Arc<Mutex<HashMap<String, std::time::SystemTime>>>,
    /// 文件变更追踪器，跨轮次共享
    file_tracker: crate::utils::file_tracker::FileTracker,
    /// 文件 checkpoint 管理器（备份 + 回滚），跨轮次共享
    checkpoint_manager: Arc<Mutex<CheckpointManager>>,
    /// 插件管理器（可选）
    plugin_manager: Option<Arc<tokio::sync::Mutex<crate::plugins::PluginManager>>>,
}

impl AgentEngine {
    pub fn new(
        provider: Arc<dyn LlmProvider>,
        tools: Arc<ToolRegistry>,
        permission_context: PermissionContext,
        model: String,
        cwd: String,
    ) -> Self {
        let session_id = uuid::Uuid::new_v4().to_string();

        // 尝试创建会话存储
        let session_storage = SessionStorage::with_default_dir(session_id.clone()).ok();

        // 创建 checkpoint manager（备份目录在 ~/.config/smart-code/file-history/{session_id}/）
        let checkpoint_manager = CheckpointManager::new(&session_id)
            .unwrap_or_else(|e| {
                tracing::warn!("CheckpointManager 初始化失败，使用临时目录: {}", e);
                CheckpointManager::new("fallback").expect("fallback checkpoint manager")
            });

        Self {
            provider,
            tools,
            permission_context,
            messages: Vec::new(),
            total_usage: Usage::default(),
            model,
            session_id,
            cwd,
            max_budget_usd: None,
            abort: tokio_util::sync::CancellationToken::new(),
            session_storage,
            hooks: None,
            session_started: false,
            file_read_state: Arc::new(Mutex::new(HashMap::new())),
            file_tracker: crate::utils::file_tracker::FileTracker::new(),
            checkpoint_manager: Arc::new(Mutex::new(checkpoint_manager)),
            plugin_manager: None,
        }
    }

    /// 从已有的会话 ID 恢复，加载消息历史
    ///
    /// 返回恢复的消息数量。恢复后可直接 submit_message 继续对话。
    pub async fn resume_session(
        &mut self,
        session_id: &str,
    ) -> anyhow::Result<usize> {
        let storage = SessionStorage::with_default_dir(session_id.to_string())?;
        let messages = crate::session::resume::SessionResumer::resume(&storage).await?;
        let count = messages.len();

        if count == 0 {
            anyhow::bail!("会话 '{}' 为空或不存在", session_id);
        }

        // 替换当前会话状态
        self.session_id = session_id.to_string();
        self.messages = messages;
        self.session_storage = Some(storage);
        self.session_started = true; // 已经有消息了，跳过 SessionStart

        tracing::info!("恢复会话 '{}': {} 条消息", session_id, count);
        Ok(count)
    }

    /// 提交用户消息并驱动 Agent 循环直到完成
    ///
    /// `on_event` 回调用于实时流式输出（文本、工具调用等）。
    /// 返回本轮所有新增的消息（包括 assistant 和 tool_result）。
    pub async fn submit_message<F>(
        &mut self,
        user_message: String,
        on_event: F,
    ) -> anyhow::Result<Vec<Message>>
    where
        F: FnMut(&AgentEvent) + Send,
    {
        self.submit_message_with_permission(user_message, on_event, None, None).await
    }

    /// 提交用户消息并驱动 Agent 循环直到完成（支持权限 + 用户输入交互通道）
    pub async fn submit_message_with_permission<F>(
        &mut self,
        user_message: String,
        on_event: F,
        permission_rx: Option<&mut tokio::sync::mpsc::UnboundedReceiver<crate::tui::app::PermissionResponse>>,
        user_input_rx: Option<&mut tokio::sync::mpsc::UnboundedReceiver<crate::tui::app::UserInputResponse>>,
    ) -> anyhow::Result<Vec<Message>>
    where
        F: FnMut(&AgentEvent) + Send,
    {
        // 重置取消令牌（确保上次 cancel 后仍能处理新消息）
        self.reset_abort();

        let msg_count_before = self.messages.len();

        // 触发 SessionStart hook（仅首次）
        if !self.session_started {
            self.session_started = true;
            if let Some(ref hooks) = self.hooks {
                let _ = HookExecutor::trigger(
                    hooks,
                    HookEvent::SessionStart,
                    &json!({ "session_id": self.session_id }),
                ).await;
            }
        }

        // 触发 PromptSubmit hook
        if let Some(ref hooks) = self.hooks {
            let _ = HookExecutor::trigger(
                hooks,
                HookEvent::PromptSubmit,
                &json!({ "message": user_message }),
            ).await;
        }

        // 触发 BeforeUserMessage hook
        if let Some(ref hooks) = self.hooks {
            let _ = HookExecutor::trigger(
                hooks,
                HookEvent::BeforeUserMessage,
                &json!({ "message": user_message }),
            ).await;
        }

        // 处理技能命令路由（/skill:name args）
        let effective_message = if user_message.starts_with("/skill:") {
            let rest = &user_message[7..]; // 去掉 "/skill:"
            let mut parts = rest.splitn(2, char::is_whitespace);
            let skill_name = parts.next().unwrap_or("");
            let skill_args = parts.next().unwrap_or("").trim();

            format!(
                "请使用 Skill 工具执行技能 \"{}\"{}",
                skill_name,
                if skill_args.is_empty() {
                    String::new()
                } else {
                    format!("，参数: {}", skill_args)
                }
            )
        } else if user_message == "/compact" {
            "请压缩当前对话上下文，保留关键信息并移除冗余内容。".to_string()
        } else {
            user_message.clone()
        };

        // 添加用户消息
        self.messages.push(Message {
            role: Role::User,
            content: vec![ContentBlock::Text { text: effective_message }],
            id: None,
            uuid: Some(uuid::Uuid::new_v4().to_string()),
            parent_uuid: self.messages.get(msg_count_before.wrapping_sub(1))
                .and_then(|m| m.uuid.clone()),
            is_meta: false,
        });

        // 构建 ToolUseContext 快照
        let context = ToolUseContext {
            provider: self.provider.clone(),
            model: self.model.clone(),
            tools: self.tools.clone(),
            permission_context: self.permission_context.clone(),
            abort: self.abort.clone(),
            messages: self.messages.clone(),
            file_read_state: self.file_read_state.clone(),
            agent_id: None,
            agent_type: None,
            max_budget_usd: self.max_budget_usd,
            cwd: self.cwd.clone(),
            hooks: self.hooks.clone(),
            file_tracker: self.file_tracker.clone(),
            checkpoint_manager: self.checkpoint_manager.clone(),
        };

        // 构建系统提示词（含缓存分区信息）
        let built_prompt = self.build_system_prompt();

        // 构建 Anthropic 缓存分区（仅 Anthropic provider 有效）
        let cache_blocks = if !built_prompt.cacheable_prefix.is_empty() {
            Some(crate::llm::types::SystemCacheBlocks {
                cacheable_prefix: built_prompt.cacheable_prefix.clone(),
                dynamic_suffix: built_prompt.dynamic_suffix.clone(),
            })
        } else {
            None
        };

        // 构建初始循环状态
        let loop_state = LoopState::new(self.messages.clone());

        // 驱动 agent_loop（带缓存分区 + 权限 + 用户输入交互通道）
        let (terminal, final_state) = agent_loop_with_cache(
            self.provider.clone(),
            loop_state,
            context,
            built_prompt.full_text,
            cache_blocks,
            Some(20), // 最大 20 轮工具调用
            on_event,
            permission_rx,
            user_input_rx,
        )
        .await;

        // 更新引擎状态
        self.messages = final_state.messages.clone();
        self.total_usage.input_tokens += final_state.total_usage.input_tokens;
        self.total_usage.output_tokens += final_state.total_usage.output_tokens;
        self.total_usage.cache_creation_input_tokens += final_state.total_usage.cache_creation_input_tokens;
        self.total_usage.cache_read_input_tokens += final_state.total_usage.cache_read_input_tokens;

        // Turn 结束后创建 checkpoint（捕获本轮编辑后的文件状态）
        // rewind 时通过查找上一个 checkpoint 来恢复到编辑前状态
        if let Ok(mut cm) = self.checkpoint_manager.lock() {
            if let Err(e) = cm.create_checkpoint(msg_count_before) {
                tracing::warn!("创建 checkpoint 失败: {}", e);
            }
        }

        // 触发 AfterUserMessage hook
        if let Some(ref hooks) = self.hooks {
            let _ = HookExecutor::trigger(
                hooks,
                HookEvent::AfterUserMessage,
                &json!({ "new_message_count": self.messages.len() - msg_count_before }),
            ).await;
        }

        // 提取本轮新增的消息
        let new_messages = self.messages[msg_count_before..].to_vec();

        // 持久化新消息到 JSONL 会话文件
        if let Some(ref storage) = self.session_storage {
            if let Err(e) = storage.append_messages(&new_messages).await {
                tracing::warn!("会话持久化失败: {}", e);
            }
        }

        // 自动记忆提取（后台异步，不阻塞响应）
        self.try_auto_extract_memory().await;

        match &terminal {
            Terminal::ModelError(err) => {
                tracing::error!("Agent 循环因模型错误终止: {}", err);
                // 将错误信息作为系统消息添加到输出中
                let error_msg = Message {
                    role: Role::Assistant,
                    content: vec![ContentBlock::Text {
                        text: format!("[错误] 模型调用失败: {}", err),
                    }],
                    id: None,
                    uuid: Some(uuid::Uuid::new_v4().to_string()),
                    parent_uuid: None,
                    is_meta: true,
                };
                self.messages.push(error_msg);
                let new_messages = self.messages[msg_count_before..].to_vec();
                return Ok(new_messages);
            }
            Terminal::MaxTurns => {
                tracing::warn!("Agent 循环达到最大轮次限制");
            }
            _ => {
                tracing::debug!("Agent 循环正常终止: {:?}", terminal);
            }
        }

        Ok(new_messages)
    }

    /// 构建系统提示词
    ///
    /// 委托给 DefaultPromptFactory，组装完整的系统提示词：
    /// 身份 + 行为准则 + 执行安全 + Git 工作流 + 工具描述 +
    /// 输出风格 + 环境信息 + 项目指令 + 记忆指令 + 记忆内容 + 权限
    fn build_system_prompt(&self) -> crate::context::system_prompt::BuiltPrompt {
        use crate::config::smartcode_md::SmartCodeMdParser;
        use crate::context::system_prompt::DefaultPromptFactory;

        // 从工具注册表提取工具信息（名称 + prompt()）
        let enabled_tools = self.tools.get_enabled_tools(&self.permission_context);
        let tool_info = DefaultPromptFactory::extract_tool_info(&enabled_tools);

        // 权限模式字符串
        let permission_mode = match self.permission_context.mode {
            crate::permissions::PermissionMode::Default => "default",
            crate::permissions::PermissionMode::Plan => "plan",
            crate::permissions::PermissionMode::AcceptEdits => "accept-edits",
            crate::permissions::PermissionMode::Auto => "auto",
            crate::permissions::PermissionMode::Bypass => "bypass",
            crate::permissions::PermissionMode::DontAsk => "dont-ask",
        };

        // 加载项目指令
        let cwd_path = std::path::Path::new(&self.cwd);
        let smartcode_md_files = SmartCodeMdParser::discover(cwd_path);
        let project_instructions = if smartcode_md_files.is_empty() {
            None
        } else {
            Some(
                smartcode_md_files
                    .iter()
                    .map(|f| format!("## 来自 {}\n\n{}", f.path, f.content))
                    .collect::<Vec<_>>()
                    .join("\n\n"),
            )
        };

        // 加载记忆索引
        let memory_content = self.load_memory_index();

        // 检测语言（从 i18n 系统获取当前语言）
        let language = crate::i18n::current_language_code();

        // 检测环境信息
        let shell = std::env::var("SHELL").ok()
            .and_then(|s| s.rsplit('/').next().map(|n| n.to_string()));
        let is_git_repo = std::path::Path::new(&self.cwd).join(".git").exists();
        let git_branch = if is_git_repo {
            std::process::Command::new("git")
                .args(["rev-parse", "--abbrev-ref", "HEAD"])
                .current_dir(&self.cwd)
                .output()
                .ok()
                .and_then(|o| if o.status.success() {
                    String::from_utf8(o.stdout).ok().map(|s| s.trim().to_string())
                } else { None })
        } else { None };
        let os_version = Self::detect_os_version();

        // 使用 DefaultPromptFactory 构建完整提示词
        let builder = DefaultPromptFactory::build_with_env(
            &tool_info,
            &self.cwd,
            std::env::consts::OS,
            &self.model,
            permission_mode,
            project_instructions.as_deref(),
            memory_content.as_deref(),
            language,
            shell.as_deref(),
            Some(is_git_repo),
            os_version.as_deref(),
            git_branch.as_deref(),
        );

        builder.build_detailed()
    }

    /// 检测 OS 版本
    fn detect_os_version() -> Option<String> {
        #[cfg(target_os = "macos")]
        {
            std::process::Command::new("uname")
                .arg("-rs")
                .output()
                .ok()
                .and_then(|o| {
                    if o.status.success() {
                        Some(String::from_utf8_lossy(&o.stdout).trim().to_string())
                    } else {
                        None
                    }
                })
        }
        #[cfg(target_os = "linux")]
        {
            std::process::Command::new("uname")
                .arg("-rs")
                .output()
                .ok()
                .and_then(|o| {
                    if o.status.success() {
                        Some(String::from_utf8_lossy(&o.stdout).trim().to_string())
                    } else {
                        None
                    }
                })
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        {
            None
        }
    }

    /// 加载记忆索引文件
    fn load_memory_index(&self) -> Option<String> {
        // 项目级记忆目录
        let memory_dir = std::path::Path::new(&self.cwd)
            .join(".smartcode")
            .join("memory");
        let index_path = memory_dir.join("MEMORY.md");

        if index_path.exists() {
            if let Ok(content) = std::fs::read_to_string(&index_path) {
                if !content.trim().is_empty() {
                    // 截断到 200 行避免上下文过长
                    let truncated: String = content
                        .lines()
                        .take(200)
                        .collect::<Vec<_>>()
                        .join("\n");
                    return Some(truncated);
                }
            }
        }

        // 也检查用户级记忆
        if let Some(home) = dirs::home_dir() {
            let user_memory = home
                .join(".config")
                .join("smartcode")
                .join("memory")
                .join("MEMORY.md");
            if user_memory.exists() {
                if let Ok(content) = std::fs::read_to_string(&user_memory) {
                    if !content.trim().is_empty() {
                        let truncated: String = content
                            .lines()
                            .take(200)
                            .collect::<Vec<_>>()
                            .join("\n");
                        return Some(truncated);
                    }
                }
            }
        }

        None
    }

    /// 获取当前模型名
    pub fn model(&self) -> &str {
        &self.model
    }

    /// 切换当前模型
    pub fn set_model(&mut self, model: String) {
        tracing::info!("模型切换: {} → {}", self.model, model);
        self.model = model;
    }

    /// 获取可用模型列表
    pub fn available_models(&self) -> Vec<String> {
        self.provider.available_models()
    }

    /// 导出当前会话消息
    pub fn export_messages(&self) -> &[Message] {
        &self.messages
    }

    pub fn message_count(&self) -> usize {
        self.messages.len()
    }

    pub fn total_usage(&self) -> &Usage {
        &self.total_usage
    }

    /// 加载历史消息（用于恢复会话）
    pub fn load_messages(&mut self, messages: Vec<Message>) {
        self.messages = messages;
    }

    /// 回退对话到指定消息索引（不含该索引的消息）
    ///
    /// 复刻 SmartCode 的 rewindConversationTo + fileHistoryRewind：
    /// - 查找并恢复 checkpoint 对应的文件状态
    /// - 截断消息列表到 target_index 处
    /// - 返回恢复的文本 + 恢复的文件列表
    pub fn rewind_to(&mut self, target_index: usize) -> RewindResult {
        if target_index >= self.messages.len() {
            return RewindResult::default();
        }

        // 提取目标消息的文本内容（如果是用户消息）
        let restored_text = if self.messages[target_index].role == Role::User {
            self.messages[target_index].content.iter().find_map(|block| {
                if let ContentBlock::Text { text } = block {
                    Some(text.clone())
                } else {
                    None
                }
            })
        } else {
            None
        };

        // 查找并恢复 checkpoint 文件状态（复刻 fileHistoryRewind + applySnapshot）
        // checkpoint 在 turn 结束后创建，记录本轮编辑后的文件状态
        // 因此 rewind 需要查找 target_index 之前的 checkpoint（上一轮的快照）
        // 如果没有更早的 checkpoint（首次编辑），则回退到 track_file 的初始备份
        let restored_files = if let Ok(mut cm) = self.checkpoint_manager.lock() {
            if let Some(cp) = cm.find_checkpoint_before(target_index) {
                let cp_clone = cp.clone();
                let results = cm.restore_to(&cp_clone).unwrap_or_default();
                cm.truncate_after(cp_clone.sequence);
                results.into_iter()
                    .map(|(path, action)| (path.to_string_lossy().to_string(), action.to_string()))
                    .collect()
            } else {
                // 没有更早的 checkpoint — 恢复到 track_file 的初始状态
                let results = cm.restore_to_initial().unwrap_or_default();
                cm.truncate_after(0); // 清除所有 checkpoint
                results.into_iter()
                    .map(|(path, action)| (path.to_string_lossy().to_string(), action.to_string()))
                    .collect()
            }
        } else {
            vec![]
        };

        // 截断到 target_index（不包含目标消息本身）
        self.messages.truncate(target_index);

        tracing::info!(
            "对话回退到索引 {}, 剩余 {} 条消息, 恢复 {} 个文件",
            target_index,
            self.messages.len(),
            restored_files.len(),
        );

        RewindResult {
            restored_text,
            remaining_messages: self.messages.len(),
            restored_files,
        }
    }

    /// 循环切换权限模式 (复刻 SmartCode Shift+Tab)
    /// Default → AcceptEdits → Plan → Default
    pub fn cycle_permission_mode(&mut self) -> String {
        let new_mode = self.permission_context.mode.next_cycle();
        self.permission_context.mode = new_mode;
        new_mode.display_name().to_string()
    }

    /// 撤销文件修改（不截断对话历史）
    /// 复刻 SmartCode 的 /undo — 仅恢复文件到上一个 checkpoint 状态
    pub fn undo_last_changes(&mut self) -> Vec<(String, String)> {
        if let Ok(cm) = self.checkpoint_manager.lock() {
            let msg_count = self.messages.len();
            if let Some(cp) = cm.find_checkpoint_before(msg_count) {
                let cp_clone = cp.clone();
                let results = cm.restore_to(&cp_clone).unwrap_or_default();
                return results.into_iter()
                    .map(|(path, action)| (path.to_string_lossy().to_string(), action.to_string()))
                    .collect();
            }
            // 无 checkpoint 时恢复到初始状态
            let results = cm.restore_to_initial().unwrap_or_default();
            return results.into_iter()
                .map(|(path, action)| (path.to_string_lossy().to_string(), action.to_string()))
                .collect();
        }
        vec![]
    }

    /// 获取所有用户消息及其索引（用于 /rewind UI）
    pub fn user_message_indices(&self) -> Vec<(usize, String)> {
        self.messages.iter().enumerate()
            .filter(|(_, m)| m.role == Role::User)
            .map(|(i, m)| {
                let preview = m.content.iter().find_map(|block| {
                    if let ContentBlock::Text { text } = block {
                        let truncated = if text.len() > 100 {
                            format!("{}...", &text[..100])
                        } else {
                            text.clone()
                        };
                        Some(truncated)
                    } else {
                        None
                    }
                }).unwrap_or_else(|| "[非文本消息]".to_string());
                (i, preview)
            })
            .collect()
    }

    /// 设置 Hook 注册表
    pub fn set_hooks(&mut self, hooks: Arc<HookRegistry>) {
        self.hooks = Some(hooks);
    }

    /// 设置插件管理器
    pub fn set_plugin_manager(&mut self, pm: Arc<tokio::sync::Mutex<crate::plugins::PluginManager>>) {
        self.plugin_manager = Some(pm);
    }

    /// 列出已安装的插件: (name, version, is_active)
    pub async fn plugin_list(&self) -> Vec<(String, String, bool)> {
        if let Some(ref pm) = self.plugin_manager {
            let pm = pm.lock().await;
            pm.list_installed().iter().map(|m| {
                (m.name.clone(), m.version.clone(), true)
            }).collect()
        } else {
            vec![]
        }
    }

    /// 安装插件
    pub async fn plugin_install(&self, name: &str) -> Result<String, String> {
        if let Some(ref pm) = self.plugin_manager {
            let mut pm = pm.lock().await;
            match pm.install(name).await {
                Ok(_) => Ok(format!("Plugin '{}' installed successfully.", name)),
                Err(e) => Err(format!("Failed to install '{}': {}", name, e)),
            }
        } else {
            Err("Plugin system not initialized.".to_string())
        }
    }

    /// 卸载插件
    pub async fn plugin_uninstall(&self, name: &str) -> Result<String, String> {
        if let Some(ref pm) = self.plugin_manager {
            let mut pm = pm.lock().await;
            match pm.uninstall(name).await {
                Ok(_) => Ok(format!("Plugin '{}' removed.", name)),
                Err(e) => Err(format!("Failed to remove '{}': {}", name, e)),
            }
        } else {
            Err("Plugin system not initialized.".to_string())
        }
    }

    /// 启用插件
    pub async fn plugin_enable(&self, name: &str) -> Result<String, String> {
        if let Some(ref pm) = self.plugin_manager {
            let mut pm = pm.lock().await;
            match pm.enable(name) {
                Ok(_) => Ok(format!("Plugin '{}' enabled.", name)),
                Err(e) => Err(format!("Failed to enable '{}': {}", name, e)),
            }
        } else {
            Err("Plugin system not initialized.".to_string())
        }
    }

    /// 禁用插件
    pub async fn plugin_disable(&self, name: &str) -> Result<String, String> {
        if let Some(ref pm) = self.plugin_manager {
            let mut pm = pm.lock().await;
            match pm.disable(name) {
                Ok(_) => Ok(format!("Plugin '{}' disabled.", name)),
                Err(e) => Err(format!("Failed to disable '{}': {}", name, e)),
            }
        } else {
            Err("Plugin system not initialized.".to_string())
        }
    }

    /// 获取 hook registry 引用（用于外部触发 hooks）
    pub fn hooks(&self) -> Option<Arc<HookRegistry>> {
        self.hooks.clone()
    }

    /// 获取当前 session ID
    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// 自动记忆提取
    ///
    /// 在每轮对话后分析最近消息，提取值得长期记忆的信息。
    /// 只在满足条件时触发：
    /// - 至少有 4 条消息（2 轮对话）
    /// - 每 3 轮触发一次（避免过于频繁的 LLM 调用）
    async fn try_auto_extract_memory(&self) {
        use crate::memory::project::{ProjectMemory, MemoryEntry};

        // 条件检查：至少 4 条消息，每 3 轮触发一次
        if self.messages.len() < 4 {
            return;
        }

        // 简单节流：根据消息数量决定是否触发
        // 每增加 6 条消息（约 3 轮对话）触发一次
        if self.messages.len() % 6 != 0 {
            return;
        }

        let provider = self.provider.clone();
        let model = self.model.clone();
        let messages = self.messages.clone();
        let cwd = self.cwd.clone();

        // 在后台任务中执行，不阻塞主流程
        tokio::spawn(async move {
            let extracted = crate::memory::auto_extract::AutoMemoryExtractor::extract(
                &provider, &model, &messages,
            ).await;

            if extracted.is_empty() {
                return;
            }

            let project_root = std::path::Path::new(&cwd);
            let mut memory = ProjectMemory::from_project(project_root);
            if let Err(e) = memory.load().await {
                tracing::debug!("加载记忆失败（跳过自动提取）: {}", e);
                return;
            }

            for item in extracted {
                // 检查是否已有同名记忆
                if memory.find_by_name(&item.suggested_name).is_some() {
                    tracing::debug!("记忆已存在，跳过: {}", item.suggested_name);
                    continue;
                }

                // 生成安全的文件名
                let safe_name = item.suggested_name
                    .chars()
                    .map(|c| if c.is_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
                    .collect::<String>();

                let file_path = memory.memory_dir
                    .join(format!("{}_{}.md", item.suggested_type.as_str(), safe_name));

                let entry = MemoryEntry {
                    name: item.suggested_name,
                    description: item.content.chars().take(100).collect::<String>(),
                    memory_type: item.suggested_type,
                    content: item.content,
                    file_path,
                };

                if let Err(e) = memory.save(entry).await {
                    tracing::debug!("自动保存记忆失败: {}", e);
                }
            }

            tracing::info!("自动记忆提取完成");
        });
    }

    /// 取消当前正在执行的操作
    pub fn cancel(&self) {
        self.abort.cancel();
    }

    /// 获取当前 abort token 的 clone（用于在 submit 期间从外部取消）
    pub fn abort_token(&self) -> tokio_util::sync::CancellationToken {
        self.abort.clone()
    }

    /// 重置取消令牌（使引擎可以处理新消息）
    pub fn reset_abort(&mut self) {
        if self.abort.is_cancelled() {
            self.abort = tokio_util::sync::CancellationToken::new();
        }
    }

    /// 获取集成的 CostTracker，用于预算监控
    pub fn cost_tracker(&self) -> AgentCostTracker {
        AgentCostTracker::new(
            self.session_id.clone(),
            self.max_budget_usd,
            &self.model,
        )
    }

    /// 检查是否已超预算
    pub fn is_over_budget(&self) -> bool {
        if let Some(budget_usd) = self.max_budget_usd {
            let tracker = AgentCostTracker::new(
                self.session_id.clone(),
                Some(budget_usd),
                &self.model,
            );
            let mut tracker = tracker;
            tracker.record_usage(
                self.total_usage.input_tokens,
                self.total_usage.output_tokens,
                self.total_usage.cache_read_input_tokens,
            );
            tracker.is_over_budget()
        } else {
            false
        }
    }

    /// 估算当前已花费金额（美元）
    pub fn estimated_cost_usd(&self) -> f64 {
        use crate::llm::config::get_model_info;
        if let Some(info) = get_model_info(&self.model) {
            info.estimate_cost(
                self.total_usage.input_tokens,
                self.total_usage.output_tokens,
                self.total_usage.cache_read_input_tokens,
            )
        } else {
            // Fallback: use default rates
            let rates = super::budget::ModelCostRates::for_model(&self.model);
            rates.calculate_cost(
                self.total_usage.input_tokens,
                self.total_usage.output_tokens,
                self.total_usage.cache_read_input_tokens,
            )
        }
    }

    /// 执行工具调用并检查权限
    ///
    /// 在执行前检查权限上下文和预算状态，
    /// 如果权限被拒绝或超出预算，返回错误而非执行。
    pub fn check_tool_permission(&self, tool_name: &str) -> ToolPermissionResult {
        // 检查工具是否被禁用
        if self.permission_context.disabled_tools.contains(&tool_name.to_string()) {
            return ToolPermissionResult::Denied {
                reason: format!("Tool '{}' is disabled in current permission context", tool_name),
            };
        }

        // 检查预算
        if self.is_over_budget() {
            return ToolPermissionResult::Denied {
                reason: "Budget exceeded, no further tool execution allowed".to_string(),
            };
        }

        // 检查权限模式
        match self.permission_context.mode {
            crate::permissions::PermissionMode::Bypass => ToolPermissionResult::Allowed,
            crate::permissions::PermissionMode::Auto => ToolPermissionResult::Allowed,
            crate::permissions::PermissionMode::DontAsk => ToolPermissionResult::Allowed,
            crate::permissions::PermissionMode::Plan => {
                // Plan 模式只允许只读工具
                if is_read_only_tool(tool_name) {
                    ToolPermissionResult::Allowed
                } else {
                    ToolPermissionResult::NeedsApproval {
                        tool: tool_name.to_string(),
                    }
                }
            }
            crate::permissions::PermissionMode::AcceptEdits => {
                // AcceptEdits 模式允许文件编辑类，拒绝危险命令
                if is_dangerous_tool(tool_name) {
                    ToolPermissionResult::NeedsApproval {
                        tool: tool_name.to_string(),
                    }
                } else {
                    ToolPermissionResult::Allowed
                }
            }
            crate::permissions::PermissionMode::Default => {
                // Default 模式：需要审批
                if is_read_only_tool(tool_name) {
                    ToolPermissionResult::Allowed
                } else {
                    ToolPermissionResult::NeedsApproval {
                        tool: tool_name.to_string(),
                    }
                }
            }
        }
    }

    /// 获取对话记忆摘要（用于上下文窗口管理）
    pub fn memory_summary(&self) -> ConversationMemorySummary {
        let total_messages = self.messages.len();
        let user_count = self.messages.iter().filter(|m| m.role == Role::User).count();
        let assistant_count = self.messages.iter().filter(|m| m.role == Role::Assistant).count();
        let tool_result_count = self.messages.iter().filter(|m| {
            m.content.iter().any(|b| matches!(b, ContentBlock::ToolResult { .. }))
        }).count();

        // 估算总 token 数
        let estimated_tokens = self.messages.iter().map(|m| {
            m.content.iter().map(|b| match b {
                ContentBlock::Text { text } => text.len() / 4 + 4,
                ContentBlock::ToolUse { input, name, .. } => {
                    name.len() / 4 + input.to_string().len() / 4 + 8
                }
                ContentBlock::ToolResult { content, .. } => content.len() / 4 + 4,
                ContentBlock::Image { .. } => 1000,
            }).sum::<usize>()
        }).sum::<usize>();

        ConversationMemorySummary {
            total_messages,
            user_messages: user_count,
            assistant_messages: assistant_count,
            tool_result_messages: tool_result_count,
            estimated_tokens,
            turns: user_count.min(assistant_count),
        }
    }

    /// 检查是否应触发自动压缩
    ///
    /// 当对话 token 数接近模型上下文窗口的 80% 时触发。
    pub fn should_auto_compact(&self) -> bool {
        let summary = self.memory_summary();
        let context_window = crate::llm::config::context_window_for_model(&self.model) as usize;
        // 预留 20% 给系统提示词和输出
        let compact_threshold = (context_window as f64 * 0.6) as usize;
        summary.estimated_tokens > compact_threshold
    }

    /// 生成对话压缩提示
    ///
    /// 当 should_auto_compact() 为 true 时，
    /// 返回压缩指令消息，可注入到下一轮对话。
    pub fn auto_compact_instruction(&self) -> Option<String> {
        if !self.should_auto_compact() {
            return None;
        }
        let summary = self.memory_summary();
        Some(format!(
            "对话上下文已达 {} tokens（约 {} 条消息，{} 轮对话）。\
             请压缩对话上下文：保留关键决策、重要代码变更和待办事项，\
             移除冗余的工具输出和中间步骤。",
            summary.estimated_tokens,
            summary.total_messages,
            summary.turns,
        ))
    }

    /// 设置最大预算
    pub fn set_budget(&mut self, budget_usd: f64) {
        self.max_budget_usd = Some(budget_usd);
    }

    /// 清除预算限制
    pub fn clear_budget(&mut self) {
        self.max_budget_usd = None;
    }

    /// 获取当前对话的轮次数（一轮 = 一次用户消息 + 一次助手响应）
    pub fn turn_count(&self) -> usize {
        let user_count = self.messages.iter().filter(|m| m.role == Role::User).count();
        let assistant_count = self.messages.iter().filter(|m| m.role == Role::Assistant).count();
        user_count.min(assistant_count)
    }

    /// 流式响应回调包装器
    ///
    /// 在原有回调基础上增加预算检查和自动压缩检测。
    /// 返回一个增强后的回调函数，可用于 submit_message。
    pub fn wrap_stream_callback<F>(&self, mut on_event: F) -> impl FnMut(&AgentEvent) + Send
    where
        F: FnMut(&AgentEvent) + Send,
    {
        let budget_usd = self.max_budget_usd;
        let model = self.model.clone();
        let session_id = self.session_id.clone();
        let mut cumulative_output = 0u64;

        move |event: &AgentEvent| {
            // 跟踪流式输出 token 估算
            if let AgentEvent::Stream(StreamEvent::TextDelta { text }) = event {
                cumulative_output += (text.len() as u64) / 4 + 1;
            }

            // 预算检查（流式过程中的估算检查）
            if let Some(budget) = budget_usd {
                if cumulative_output > 0 {
                    let rates = super::budget::ModelCostRates::for_model(&model);
                    let est_cost = rates.calculate_cost(0, cumulative_output, 0);
                    if est_cost > budget {
                        tracing::warn!(
                            "Session '{}' streaming output estimated cost ${:.4} exceeds budget ${:.2}",
                            session_id, est_cost, budget
                        );
                    }
                }
            }

            // 委托给原始回调
            on_event(event);
        }
    }
}

/// 工具权限检查结果
#[derive(Debug, Clone, PartialEq)]
pub enum ToolPermissionResult {
    /// 允许执行
    Allowed,
    /// 需要用户审批
    NeedsApproval { tool: String },
    /// 拒绝执行
    Denied { reason: String },
}

/// 对话记忆摘要
#[derive(Debug, Clone)]
pub struct ConversationMemorySummary {
    /// 总消息数
    pub total_messages: usize,
    /// 用户消息数
    pub user_messages: usize,
    /// 助手消息数
    pub assistant_messages: usize,
    /// 工具结果消息数
    pub tool_result_messages: usize,
    /// 估算的总 token 数
    pub estimated_tokens: usize,
    /// 对话轮次数
    pub turns: usize,
}

/// 回退操作的结果
#[derive(Debug, Clone, Default)]
pub struct RewindResult {
    /// 恢复的用户消息文本（填入输入框）
    pub restored_text: Option<String>,
    /// 截断后剩余的消息数
    pub remaining_messages: usize,
    /// 恢复的文件列表：(路径, 动作描述)
    pub restored_files: Vec<(String, String)>,
}

/// 判断是否为只读工具
fn is_read_only_tool(name: &str) -> bool {
    matches!(
        name.to_lowercase().as_str(),
        "read" | "glob" | "grep" | "ls" | "websearch" | "notebookread"
    )
}

/// 判断是否为危险工具（需要特别审批）
fn is_dangerous_tool(name: &str) -> bool {
    matches!(
        name.to_lowercase().as_str(),
        "bash" | "write" | "multicommand"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::anthropic::AnthropicProvider;
    use crate::llm::types::{ContentBlock, Role};
    use crate::permissions::PermissionMode;

    /// Helper: create a minimal AgentEngine with dummy provider
    fn make_engine() -> AgentEngine {
        let provider: Arc<dyn LlmProvider> = Arc::new(
            AnthropicProvider::new("test-key".into())
        );
        let tools = Arc::new(ToolRegistry::new());
        let perm = PermissionContext::new(PermissionMode::Default);
        AgentEngine::new(provider, tools, perm, "test-model".into(), "/tmp".into())
    }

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

    #[test]
    fn test_engine_new_defaults() {
        let engine = make_engine();
        assert_eq!(engine.model(), "test-model");
        assert_eq!(engine.message_count(), 0);
        assert_eq!(engine.total_usage().input_tokens, 0);
        assert_eq!(engine.total_usage().output_tokens, 0);
        assert!(engine.max_budget_usd.is_none());
        assert_eq!(engine.cwd, "/tmp");
        assert!(!engine.session_id.is_empty());
    }

    #[test]
    fn test_model_getter() {
        let engine = make_engine();
        assert_eq!(engine.model(), "test-model");
    }

    #[test]
    fn test_load_messages() {
        let mut engine = make_engine();
        assert_eq!(engine.message_count(), 0);

        let msgs = vec![
            make_message(Role::User, "hello"),
            make_message(Role::Assistant, "hi"),
        ];
        engine.load_messages(msgs);
        assert_eq!(engine.message_count(), 2);
    }

    #[test]
    fn test_load_messages_replaces() {
        let mut engine = make_engine();
        engine.load_messages(vec![make_message(Role::User, "first")]);
        assert_eq!(engine.message_count(), 1);

        engine.load_messages(vec![
            make_message(Role::User, "a"),
            make_message(Role::Assistant, "b"),
            make_message(Role::User, "c"),
        ]);
        assert_eq!(engine.message_count(), 3);
    }

    #[test]
    fn test_cancel() {
        let engine = make_engine();
        assert!(!engine.abort.is_cancelled());
        engine.cancel();
        assert!(engine.abort.is_cancelled());
    }

    #[test]
    fn test_set_hooks() {
        let mut engine = make_engine();
        assert!(engine.hooks.is_none());

        let hooks = Arc::new(HookRegistry::new());
        engine.set_hooks(hooks);
        assert!(engine.hooks.is_some());
    }

    #[test]
    fn test_build_system_prompt_contains_sections() {
        let engine = make_engine();
        let built = engine.build_system_prompt();

        // Should contain identity
        assert!(built.full_text.contains("SmartCode"));
        // Should contain behavior section with tool guidelines
        assert!(built.full_text.contains("使用工具"));
        // Should contain permission mode
        assert!(built.full_text.contains("default"));
        // Should contain output style
        assert!(built.full_text.contains("输出风格"));
        // Cacheable prefix should have static sections
        assert!(!built.cacheable_prefix.is_empty());
        // Dynamic suffix should have environment/memory
        assert!(!built.dynamic_suffix.is_empty());
    }

    #[test]
    fn test_build_system_prompt_permission_modes() {
        let provider: Arc<dyn LlmProvider> = Arc::new(
            AnthropicProvider::new("test-key".into())
        );
        let tools = Arc::new(ToolRegistry::new());

        // Test each permission mode description
        let modes = vec![
            (PermissionMode::Default, "default"),
            (PermissionMode::Plan, "plan"),
            (PermissionMode::AcceptEdits, "accept-edits"),
            (PermissionMode::Auto, "auto"),
            (PermissionMode::Bypass, "bypass"),
            (PermissionMode::DontAsk, "dont-ask"),
        ];

        for (mode, expected_text) in modes {
            let perm = PermissionContext::new(mode);
            let engine = AgentEngine::new(
                provider.clone(), tools.clone(), perm,
                "m".into(), "/tmp".into(),
            );
            let built = engine.build_system_prompt();
            assert!(
                built.full_text.contains(expected_text),
                "Permission mode {:?} should produce text containing '{}'",
                mode, expected_text,
            );
        }
    }

    #[test]
    fn test_load_memory_index_nonexistent() {
        let engine = make_engine();
        // /tmp/.smartcode/memory/MEMORY.md doesn't exist
        let result = engine.load_memory_index();
        // May or may not be None depending on user home dir
        // Just verify it doesn't panic
        let _ = result;
    }

    #[test]
    fn test_load_memory_index_with_file() {
        let tmpdir = tempfile::TempDir::new().unwrap();
        let memory_dir = tmpdir.path().join(".smartcode").join("memory");
        std::fs::create_dir_all(&memory_dir).unwrap();
        std::fs::write(
            memory_dir.join("MEMORY.md"),
            "- [Test memory](test.md) — test hook\n",
        ).unwrap();

        let provider: Arc<dyn LlmProvider> = Arc::new(
            AnthropicProvider::new("key".into())
        );
        let engine = AgentEngine::new(
            provider,
            Arc::new(ToolRegistry::new()),
            PermissionContext::new(PermissionMode::Default),
            "m".into(),
            tmpdir.path().to_str().unwrap().into(),
        );

        let result = engine.load_memory_index();
        assert!(result.is_some());
        assert!(result.unwrap().contains("Test memory"));
    }

    #[test]
    fn test_load_memory_truncates_at_200_lines() {
        let tmpdir = tempfile::TempDir::new().unwrap();
        let memory_dir = tmpdir.path().join(".smartcode").join("memory");
        std::fs::create_dir_all(&memory_dir).unwrap();

        // Write 250 lines
        let content: String = (0..250)
            .map(|i| format!("- line {}", i))
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(memory_dir.join("MEMORY.md"), &content).unwrap();

        let provider: Arc<dyn LlmProvider> = Arc::new(
            AnthropicProvider::new("key".into())
        );
        let engine = AgentEngine::new(
            provider,
            Arc::new(ToolRegistry::new()),
            PermissionContext::new(PermissionMode::Default),
            "m".into(),
            tmpdir.path().to_str().unwrap().into(),
        );

        let result = engine.load_memory_index().unwrap();
        let line_count = result.lines().count();
        assert_eq!(line_count, 200, "Should truncate to 200 lines, got {}", line_count);
        assert!(result.contains("line 199"));
        assert!(!result.contains("line 200"));
    }

    #[test]
    fn test_load_memory_empty_file_returns_none() {
        let tmpdir = tempfile::TempDir::new().unwrap();
        let memory_dir = tmpdir.path().join(".smartcode").join("memory");
        std::fs::create_dir_all(&memory_dir).unwrap();
        std::fs::write(memory_dir.join("MEMORY.md"), "   \n  \n").unwrap();

        let provider: Arc<dyn LlmProvider> = Arc::new(
            AnthropicProvider::new("key".into())
        );
        let engine = AgentEngine::new(
            provider,
            Arc::new(ToolRegistry::new()),
            PermissionContext::new(PermissionMode::Default),
            "m".into(),
            tmpdir.path().to_str().unwrap().into(),
        );

        assert!(engine.load_memory_index().is_none());
    }

    #[test]
    fn test_session_id_unique() {
        let e1 = make_engine();
        let e2 = make_engine();
        assert_ne!(e1.session_id, e2.session_id);
    }

    #[test]
    fn test_skill_command_routing() {
        // Test the /skill: and /compact parsing logic directly
        // by reproducing the routing code from submit_message
        let user_message = "/skill:commit -m 'fix bug'";
        let effective = if user_message.starts_with("/skill:") {
            let rest = &user_message[7..];
            let mut parts = rest.splitn(2, char::is_whitespace);
            let skill_name = parts.next().unwrap_or("");
            let skill_args = parts.next().unwrap_or("").trim();
            format!(
                "请使用 Skill 工具执行技能 \"{}\"{}",
                skill_name,
                if skill_args.is_empty() { String::new() }
                else { format!("，参数: {}", skill_args) }
            )
        } else {
            user_message.to_string()
        };
        assert!(effective.contains("commit"));
        assert!(effective.contains("-m 'fix bug'"));
    }

    #[test]
    fn test_skill_command_no_args() {
        let user_message = "/skill:doctor";
        let effective = if user_message.starts_with("/skill:") {
            let rest = &user_message[7..];
            let mut parts = rest.splitn(2, char::is_whitespace);
            let skill_name = parts.next().unwrap_or("");
            let skill_args = parts.next().unwrap_or("").trim();
            format!(
                "请使用 Skill 工具执行技能 \"{}\"{}",
                skill_name,
                if skill_args.is_empty() { String::new() }
                else { format!("，参数: {}", skill_args) }
            )
        } else {
            user_message.to_string()
        };
        assert!(effective.contains("doctor"));
        assert!(!effective.contains("参数"));
    }

    #[test]
    fn test_compact_command_routing() {
        let user_message = "/compact";
        let effective = if user_message == "/compact" {
            "请压缩当前对话上下文，保留关键信息并移除冗余内容。".to_string()
        } else {
            user_message.to_string()
        };
        assert!(effective.contains("压缩"));
    }

    #[test]
    fn test_regular_message_passthrough() {
        let user_message = "帮我修一个 bug";
        let effective = if user_message.starts_with("/skill:") {
            unreachable!()
        } else if user_message == "/compact" {
            unreachable!()
        } else {
            user_message.to_string()
        };
        assert_eq!(effective, "帮我修一个 bug");
    }

    // ── New tests: CostTracker integration ──

    #[test]
    fn test_cost_tracker_creation() {
        let mut engine = make_engine();
        engine.max_budget_usd = Some(5.0);
        let tracker = engine.cost_tracker();
        assert_eq!(tracker.agent_id(), engine.session_id);
        assert_eq!(tracker.budget_limit(), Some(5.0));
        assert!(!tracker.is_over_budget());
    }

    #[test]
    fn test_is_over_budget_no_budget() {
        let engine = make_engine();
        assert!(!engine.is_over_budget());
    }

    #[test]
    fn test_is_over_budget_within_budget() {
        let mut engine = make_engine();
        engine.max_budget_usd = Some(100.0);
        engine.total_usage.input_tokens = 100;
        engine.total_usage.output_tokens = 50;
        assert!(!engine.is_over_budget());
    }

    #[test]
    fn test_is_over_budget_exceeded() {
        let mut engine = make_engine();
        engine.max_budget_usd = Some(0.0001);
        engine.total_usage.input_tokens = 1_000_000;
        engine.total_usage.output_tokens = 1_000_000;
        assert!(engine.is_over_budget());
    }

    #[test]
    fn test_estimated_cost_usd_zero() {
        let engine = make_engine();
        assert_eq!(engine.estimated_cost_usd(), 0.0);
    }

    #[test]
    fn test_estimated_cost_usd_with_usage() {
        let mut engine = make_engine();
        engine.total_usage.input_tokens = 1_000_000;
        engine.total_usage.output_tokens = 500_000;
        let cost = engine.estimated_cost_usd();
        assert!(cost > 0.0);
    }

    // ── New tests: Tool permission checking ──

    #[test]
    fn test_check_tool_permission_read_only_allowed() {
        let engine = make_engine();
        assert_eq!(
            engine.check_tool_permission("Read"),
            super::ToolPermissionResult::Allowed,
        );
        assert_eq!(
            engine.check_tool_permission("Glob"),
            super::ToolPermissionResult::Allowed,
        );
        assert_eq!(
            engine.check_tool_permission("Grep"),
            super::ToolPermissionResult::Allowed,
        );
    }

    #[test]
    fn test_check_tool_permission_write_needs_approval() {
        let engine = make_engine();
        // Default mode: write tools need approval
        let result = engine.check_tool_permission("Bash");
        assert!(matches!(result, super::ToolPermissionResult::NeedsApproval { .. }));
    }

    #[test]
    fn test_check_tool_permission_bypass_mode() {
        let provider: Arc<dyn LlmProvider> = Arc::new(
            AnthropicProvider::new("key".into())
        );
        let perm = PermissionContext::new(PermissionMode::Bypass);
        let engine = AgentEngine::new(
            provider,
            Arc::new(ToolRegistry::new()),
            perm,
            "m".into(),
            "/tmp".into(),
        );
        assert_eq!(
            engine.check_tool_permission("Bash"),
            super::ToolPermissionResult::Allowed,
        );
    }

    #[test]
    fn test_check_tool_permission_disabled_tool() {
        let provider: Arc<dyn LlmProvider> = Arc::new(
            AnthropicProvider::new("key".into())
        );
        let mut perm = PermissionContext::new(PermissionMode::Bypass);
        perm.disabled_tools.push("Bash".to_string());
        let engine = AgentEngine::new(
            provider,
            Arc::new(ToolRegistry::new()),
            perm,
            "m".into(),
            "/tmp".into(),
        );
        let result = engine.check_tool_permission("Bash");
        assert!(matches!(result, super::ToolPermissionResult::Denied { .. }));
    }

    #[test]
    fn test_check_tool_permission_budget_exceeded() {
        let provider: Arc<dyn LlmProvider> = Arc::new(
            AnthropicProvider::new("key".into())
        );
        let perm = PermissionContext::new(PermissionMode::Bypass);
        let mut engine = AgentEngine::new(
            provider,
            Arc::new(ToolRegistry::new()),
            perm,
            "m".into(),
            "/tmp".into(),
        );
        engine.max_budget_usd = Some(0.0001);
        engine.total_usage.input_tokens = 10_000_000;
        engine.total_usage.output_tokens = 10_000_000;
        let result = engine.check_tool_permission("Read");
        assert!(matches!(result, super::ToolPermissionResult::Denied { .. }));
    }

    // ── New tests: Conversation memory management ──

    #[test]
    fn test_memory_summary_empty() {
        let engine = make_engine();
        let summary = engine.memory_summary();
        assert_eq!(summary.total_messages, 0);
        assert_eq!(summary.user_messages, 0);
        assert_eq!(summary.assistant_messages, 0);
        assert_eq!(summary.turns, 0);
        assert_eq!(summary.estimated_tokens, 0);
    }

    #[test]
    fn test_memory_summary_with_messages() {
        let mut engine = make_engine();
        engine.load_messages(vec![
            make_message(Role::User, "hello"),
            make_message(Role::Assistant, "hi there"),
            make_message(Role::User, "how are you?"),
            make_message(Role::Assistant, "I'm good!"),
        ]);
        let summary = engine.memory_summary();
        assert_eq!(summary.total_messages, 4);
        assert_eq!(summary.user_messages, 2);
        assert_eq!(summary.assistant_messages, 2);
        assert_eq!(summary.turns, 2);
        assert!(summary.estimated_tokens > 0);
    }

    #[test]
    fn test_should_auto_compact_false_for_small_conversation() {
        let engine = make_engine();
        assert!(!engine.should_auto_compact());
    }

    #[test]
    fn test_auto_compact_instruction_none_for_small() {
        let engine = make_engine();
        assert!(engine.auto_compact_instruction().is_none());
    }

    #[test]
    fn test_turn_count() {
        let mut engine = make_engine();
        assert_eq!(engine.turn_count(), 0);

        engine.load_messages(vec![
            make_message(Role::User, "q1"),
            make_message(Role::Assistant, "a1"),
            make_message(Role::User, "q2"),
            make_message(Role::Assistant, "a2"),
            make_message(Role::User, "q3"),
        ]);
        // 3 user messages, 2 assistant messages -> min = 2 turns
        assert_eq!(engine.turn_count(), 2);
    }

    // ── New tests: Budget management ──

    #[test]
    fn test_set_and_clear_budget() {
        let mut engine = make_engine();
        assert!(engine.max_budget_usd.is_none());

        engine.set_budget(10.0);
        assert_eq!(engine.max_budget_usd, Some(10.0));

        engine.clear_budget();
        assert!(engine.max_budget_usd.is_none());
    }

    // ── New tests: Helper functions ──

    #[test]
    fn test_is_read_only_tool() {
        assert!(super::is_read_only_tool("Read"));
        assert!(super::is_read_only_tool("Glob"));
        assert!(super::is_read_only_tool("Grep"));
        assert!(super::is_read_only_tool("WebSearch"));
        assert!(!super::is_read_only_tool("Bash"));
        assert!(!super::is_read_only_tool("Write"));
        assert!(!super::is_read_only_tool("Edit"));
    }

    #[test]
    fn test_is_dangerous_tool() {
        assert!(super::is_dangerous_tool("Bash"));
        assert!(super::is_dangerous_tool("Write"));
        assert!(!super::is_dangerous_tool("Read"));
        assert!(!super::is_dangerous_tool("Glob"));
        assert!(!super::is_dangerous_tool("Edit"));
    }

    #[test]
    fn test_tool_permission_result_variants() {
        let allowed = super::ToolPermissionResult::Allowed;
        let needs = super::ToolPermissionResult::NeedsApproval { tool: "Bash".into() };
        let denied = super::ToolPermissionResult::Denied { reason: "over budget".into() };

        assert_eq!(allowed, super::ToolPermissionResult::Allowed);
        assert_ne!(allowed, needs);
        assert_ne!(needs, denied);
    }
}
