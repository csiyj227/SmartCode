use clap::Parser;
use smart_code::agent::AgentEngine;
use smart_code::config::settings::Settings;
use smart_code::llm::config::{LlmConfig, ProviderType};
use smart_code::llm::types::*;
use smart_code::permissions::{PermissionContext, PermissionMode};
use smart_code::tools::ToolRegistry;
use std::sync::Arc;

#[derive(Parser, Debug)]
#[command(
    name = "smart-code",
    version,
    about = "SmartCode — AI 驱动的编程助手 CLI",
    long_about = "SmartCode 是一个基于大语言模型的 AI 编程助手，运行在终端中。\n\
                   它可以读取、编辑文件，执行命令，搜索代码，帮助你完成各种软件开发任务。\n\
                   支持多种 LLM 后端（SmartCode 兼容模型、OpenAI、Ollama、vLLM）。\n\n\
                   不带参数启动时进入交互式 TUI 模式；使用 --prompt 进入 headless 模式。",
    after_long_help = "示例:\n\
                        \n  # 交互式 TUI 模式\
                        \n  smart-code\
                        \n\
                        \n  # 非交互 headless 模式\
                        \n  smart-code --prompt \"解释这个项目的架构\"\
                        \n\
                        \n  # 指定模型和后端\
                        \n  smart-code --provider openai --model gpt-4o\
                        \n\
                        \n  # 恢复之前的会话\
                        \n  smart-code --resume list\
                        \n  smart-code --resume <session-id>\
                        \n\
                        \n  # 指定工作目录\
                        \n  smart-code -C /path/to/project\
                        \n\
                        \n环境变量:\
                        \n  ANTHROPIC_API_KEY    Anthropic API 密钥\
                        \n  OPENAI_API_KEY       OpenAI API 密钥\
                        \n  SMART_CODE_LOG       日志级别 (trace/debug/info/warn/error)"
)]
struct Cli {
    /// 要发送的提示词（非交互 headless 模式）
    #[arg(short, long, help = "以非交互模式发送单条提示词")]
    prompt: Option<String>,

    /// 使用的模型名称
    #[arg(short, long, help = "模型名称，如 smartcode-sonnet-4-20250514, gpt-4o")]
    model: Option<String>,

    /// LLM 后端提供者
    #[arg(long, default_value = "anthropic",
          help = "LLM 后端: anthropic, openai, ollama, vllm")]
    provider: String,

    /// 权限模式
    #[arg(long, default_value = "default",
          help = "权限模式: default(逐个确认), plan(只读自动), accept-edits(文件编辑自动), auto(AI判断), bypass(全部允许), dont-ask(全部拒绝)")]
    permission_mode: String,

    /// 最大预算（美元）
    #[arg(long, help = "最大花费预算（美元），超出后停止")]
    max_budget: Option<f64>,

    /// 无界面模式
    #[arg(long, help = "强制 headless 模式，不启动 TUI")]
    headless: bool,

    /// 恢复之前的会话
    #[arg(long, help = "恢复指定会话 ID，或 'list' 列出最近会话")]
    resume: Option<String>,

    /// 工作目录
    #[arg(short = 'C', long, help = "设置工作目录")]
    cwd: Option<String>,

    /// 自定义 API 端点 URL
    #[arg(long, help = "自定义 API 端点 (如 http://localhost:8080/v1)")]
    base_url: Option<String>,

    /// API Key（优先于环境变量）
    #[arg(long, help = "API 密钥（优先于 ANTHROPIC_API_KEY 等环境变量）")]
    api_key: Option<String>,

    /// 最大输出 token 数
    #[arg(long, default_value = "8192", help = "单次 LLM 响应的最大 token 数")]
    max_tokens: u32,

    /// 仅输出最终文本结果（过滤工具调用和中间输出，适合管道传输）
    #[arg(long, help = "仅输出最终文本结果到 stdout（过滤中间输出）")]
    print: bool,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();

    // 初始化日志系统
    let is_tui = cli.prompt.is_none() && !cli.headless;
    init_logging(is_tui);

    // 切换工作目录（先于配置加载，因为配置路径依赖 cwd）
    if let Some(ref dir) = cli.cwd {
        std::env::set_current_dir(dir)?;
    }

    // 加载多层配置
    let cwd = std::env::current_dir()?;
    let settings = Settings::load(Some(&cwd.to_path_buf()))?;

    tracing::info!("SmartCode v{} 启动", env!("CARGO_PKG_VERSION"));

    // 构建 LLM 配置（CLI 参数 > 配置文件 > 环境变量 > 默认值）
    let provider_str = if cli.provider != "anthropic" {
        cli.provider.clone()
    } else {
        settings.provider.clone().unwrap_or_else(|| "anthropic".to_string())
    };
    let provider_type = ProviderType::from_str_loose(&provider_str)?;

    let llm_config = LlmConfig {
        provider: provider_type,
        model: cli.model.clone().or(settings.model.clone()),
        api_key: cli.api_key.clone(),
        base_url: cli.base_url.clone(),
        max_tokens: cli.max_tokens,
        temperature: None,
    };

    // 解析权限模式（CLI 参数 > 配置文件 > 默认值）
    let perm_mode = if cli.permission_mode != "default" {
        PermissionMode::from_str(&cli.permission_mode).unwrap_or(PermissionMode::Default)
    } else {
        settings.permission_mode.unwrap_or(PermissionMode::Default)
    };

    // 合并预算设置
    let max_budget = cli.max_budget.or(settings.max_budget_usd);

    if let Some(prompt) = &cli.prompt {
        // 非交互 headless 模式
        run_headless(&llm_config, prompt, perm_mode, max_budget, cli.resume.clone(), &settings, cli.print).await?;
    } else {
        // 交互式 TUI 模式
        run_tui(&llm_config, perm_mode, max_budget, cli.resume.clone(), &settings).await?;
    }

    Ok(())
}

/// 交互式 TUI 模式
async fn run_tui(
    config: &LlmConfig,
    perm_mode: PermissionMode,
    max_budget: Option<f64>,
    resume_id: Option<String>,
    settings: &Settings,
) -> anyhow::Result<()> {
    use smart_code::tui::{App, run_engine_task};
    use smart_code::tui::app::{UserCommand, UiEvent, PermissionResponse, UserInputResponse};
    use tokio::sync::mpsc;

    // 创建 LLM 提供者
    let provider = config.build_provider()?;
    let model = config.effective_model(provider.as_ref());

    // 创建工具注册表
    let mut tools = ToolRegistry::with_default_tools();

    // 初始化插件管理器
    let plugins_dir = dirs::config_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("smart-code")
        .join("plugins");
    let mut plugin_manager = smart_code::plugins::PluginManager::new(plugins_dir);
    if let Err(e) = plugin_manager.init().await {
        tracing::warn!("插件初始化失败: {}", e);
    }

    // 启动 MCP 插件并注册工具到 ToolRegistry
    match plugin_manager.start_mcp_plugins().await {
        Ok(started) if started > 0 => {
            tracing::info!("已启动 {} 个 MCP 插件", started);
        }
        Err(e) => {
            tracing::warn!("MCP 插件启动失败: {}", e);
        }
        _ => {}
    }
    for tool in plugin_manager.get_mcp_tools() {
        let _ = tools.register(tool);
    }

    let tools = Arc::new(tools);
    let plugin_manager = Arc::new(tokio::sync::Mutex::new(plugin_manager));

    // 创建权限上下文（应用配置文件中的规则）
    let mut permission_context = PermissionContext::new(perm_mode);
    for rule in &settings.permission_rules {
        permission_context.add_session_rule(rule.clone());
    }

    // 获取当前工作目录
    let cwd = std::env::current_dir()?
        .to_string_lossy()
        .to_string();

    // 构建 Hook 注册表（从配置加载）
    let hooks = build_hook_registry(settings);

    // 创建 AgentEngine
    let mut engine = AgentEngine::new(
        Arc::from(provider),
        tools,
        permission_context,
        model.clone(),
        cwd,
    );
    engine.max_budget_usd = max_budget;
    engine.set_plugin_manager(plugin_manager);
    if let Some(hooks) = hooks {
        engine.set_hooks(hooks);
    }

    // 恢复会话
    if let Some(session_id) = resume_id {
        resume_session(&mut engine, &session_id).await?;
    }

    // 创建双向通道
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel::<UserCommand>();
    let (ui_tx, ui_rx) = mpsc::unbounded_channel::<UiEvent>();

    // 克隆 ui_tx 给 TUI（用于 shell 命令回调）
    let ui_tx_for_app = ui_tx.clone();

    // 创建权限交互通道（TUI → Agent 引擎）
    let (permission_tx, permission_rx) = mpsc::unbounded_channel::<PermissionResponse>();

    // 创建 AskUserQuestion 用户输入通道（TUI → Agent 引擎）
    let (user_input_tx, user_input_rx) = mpsc::unbounded_channel::<UserInputResponse>();

    // 启动引擎后台任务（捕获 panic，避免静默崩溃）
    let ui_tx_panic = ui_tx_for_app.clone();
    tokio::spawn(async move {
        let result = tokio::task::spawn(async move {
            run_engine_task(engine, cmd_rx, ui_tx, permission_rx, user_input_rx).await;
        }).await;

        if let Err(e) = result {
            let msg = if e.is_panic() {
                format!("[引擎崩溃] 引擎任务 panic: {:?}", e)
            } else {
                format!("[引擎崩溃] 引擎任务被取消: {:?}", e)
            };
            tracing::error!("{}", msg);
            let _ = ui_tx_panic.send(UiEvent::Error(msg));
        }
    });

    // 启动 TUI
    let mut app = App::new(cmd_tx, ui_tx_for_app, ui_rx, model, permission_tx, user_input_tx);
    app.run().await?;

    Ok(())
}

/// 恢复历史会话
async fn resume_session(engine: &mut AgentEngine, session_id: &str) -> anyhow::Result<()> {
    use smart_code::session::{SessionStorage, SessionResumer};

    // 如果 session_id 为空，列出最近的会话
    if session_id.is_empty() || session_id == "list" {
        let session_dir = dirs::config_dir()
            .ok_or_else(|| anyhow::anyhow!("无法获取配置目录"))?
            .join("smart-code")
            .join("sessions");
        let sessions = SessionStorage::list_sessions(&session_dir).await?;

        if sessions.is_empty() {
            eprintln!("没有找到历史会话");
        } else {
            eprintln!("最近的会话:");
            for (i, id) in sessions.iter().take(10).enumerate() {
                eprintln!("  {}. {}", i + 1, id);
            }
            eprintln!("\n使用 --resume <session_id> 恢复指定会话");
        }
        return Ok(());
    }

    let storage = SessionStorage::with_default_dir(session_id.to_string())?;
    let messages = SessionResumer::resume(&storage).await?;

    if messages.is_empty() {
        eprintln!("会话 {} 没有历史消息", session_id);
    } else {
        eprintln!("已恢复 {} 条历史消息 (会话: {})", messages.len(), session_id);
        engine.load_messages(messages);
    }

    Ok(())
}

/// 非交互模式：使用 AgentEngine 驱动多轮工具调用
async fn run_headless(
    config: &LlmConfig,
    prompt: &str,
    perm_mode: PermissionMode,
    max_budget: Option<f64>,
    resume_id: Option<String>,
    settings: &Settings,
    print_only: bool,
) -> anyhow::Result<()> {
    // 创建 LLM 提供者
    let provider = config.build_provider()?;
    let model = config.effective_model(provider.as_ref());

    eprintln!(
        "SmartCode — 使用 {} 后端，模型: {}",
        provider.name(),
        model
    );
    eprintln!("─────────────────────────────────────");

    // 创建工具注册表
    let tools = Arc::new(ToolRegistry::with_default_tools());
    eprintln!("已注册 {} 个工具", tools.len());

    // 创建权限上下文
    // headless 模式下：如果用户没有显式指定权限模式（即 Default），
    // 则自动升级为 AcceptEdits（允许文件操作，Bash 需确认但 headless 无法确认会自动允许）。
    // 复刻 SmartCode 行为：--prompt 模式下工具应该能正常执行。
    let effective_perm_mode = match perm_mode {
        PermissionMode::Default => PermissionMode::AcceptEdits,
        other => other,
    };
    let mut permission_context = PermissionContext::new(effective_perm_mode);
    for rule in &settings.permission_rules {
        permission_context.add_session_rule(rule.clone());
    }

    // 获取当前工作目录
    let cwd = std::env::current_dir()?
        .to_string_lossy()
        .to_string();

    // 构建 Hook 注册表
    let hooks = build_hook_registry(settings);

    // 创建 AgentEngine
    let mut engine = AgentEngine::new(
        Arc::from(provider),
        tools,
        permission_context,
        model,
        cwd,
    );
    engine.max_budget_usd = max_budget;
    if let Some(hooks) = hooks {
        engine.set_hooks(hooks);
    }

    // 恢复会话
    if let Some(session_id) = resume_id {
        resume_session(&mut engine, &session_id).await?;
    }

    // print_only 模式下收集最终文本，否则流式输出
    let final_text = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let final_text_clone = final_text.clone();
    let print_mode = print_only;

    // 提交消息并处理流式输出
    let _messages = engine
        .submit_message(prompt.to_string(), move |event| {
            use smart_code::llm::types::AgentEvent;
            match event {
                AgentEvent::Stream(stream_ev) => {
                    match stream_ev {
                        StreamEvent::TextDelta { text } => {
                            if print_mode {
                                final_text_clone.lock().unwrap().push_str(&text);
                            } else {
                                print!("{}", text);
                                use std::io::Write;
                                std::io::stdout().flush().ok();
                            }
                        }
                        StreamEvent::ToolUseStart { name, .. } => {
                            if !print_mode {
                                eprintln!("\n=> 工具调用: {}", name);
                            }
                        }
                        StreamEvent::ToolUseDelta { .. } => {}
                        StreamEvent::BlockStop { .. } => {}
                        StreamEvent::MessageStop { stop_reason, usage } => {
                            tracing::debug!(
                                "轮次结束: {:?}, 输入: {}, 输出: {}",
                                stop_reason,
                                usage.input_tokens,
                                usage.output_tokens
                            );
                        }
                        StreamEvent::Error { error } => {
                            eprintln!("\n错误: {}", error);
                        }
                        StreamEvent::Start { .. } => {}
                    }
                }
                AgentEvent::ToolExecuting { tool_name, input, .. } => {
                    if !print_mode {
                        let summary = smart_code::tui::tool_display::format_tool_input(tool_name, input);
                        eprintln!("  ⏳ {}  {}", tool_name, summary);
                    }
                }
                AgentEvent::ToolCompleted { tool_name, is_error, duration_ms, result_content, .. } => {
                    if !print_mode {
                        let icon = if *is_error { "✗" } else { "✓" };
                        let summary = smart_code::tui::tool_display::format_tool_result(tool_name, result_content, *is_error);
                        eprintln!("  {} {}  ({}ms)  {}", icon, tool_name, duration_ms, summary);
                    }
                }
                AgentEvent::PermissionRequest { tool_name, reason, .. } => {
                    // CLI 非交互模式下自动允许（headless）
                    if !print_mode {
                        eprintln!("  ⚠ 权限请求: {} - {}", tool_name, reason);
                    }
                }
                AgentEvent::UserInputRequest { .. } => {
                    // headless 模式无法交互，忽略
                }
            }
        })
        .await?;

    // print 模式：输出收集的最终文本
    if print_only {
        let text = final_text.lock().unwrap();
        print!("{}", text);
    }

    // 输出使用统计和费用
    let usage = engine.total_usage();
    let model_name = engine.model();
    println!();
    eprintln!("─────────────────────────────────────");
    eprintln!(
        "Token 使用: 输入 {} / 输出 {} / 缓存读取 {} / 缓存创建 {} / 总计 {}",
        usage.input_tokens,
        usage.output_tokens,
        usage.cache_read_input_tokens,
        usage.cache_creation_input_tokens,
        usage.total_tokens()
    );

    // 计算费用
    if let Some(info) = smart_code::llm::get_model_info(model_name) {
        let cost = info.estimate_cost(
            usage.input_tokens,
            usage.output_tokens,
            usage.cache_read_input_tokens,
        );
        eprintln!("预估费用: ${:.4}", cost);
    } else {
        // 通用估算
        let cost = (usage.input_tokens as f64 * 3.0 / 1_000_000.0)
            + (usage.output_tokens as f64 * 15.0 / 1_000_000.0);
        eprintln!("预估费用: ${:.4} (通用估算)", cost);
    }

    Ok(())
}

/// 从配置构建 Hook 注册表
fn build_hook_registry(settings: &Settings) -> Option<Arc<smart_code::hooks::registry::HookRegistry>> {
    use smart_code::hooks::registry::{HookRegistry, HookHandler, HandlerType};
    use smart_code::hooks::events::HookEvent;

    if settings.hooks.is_empty() {
        return None;
    }

    let mut registry = HookRegistry::new();

    for hook_config in &settings.hooks {
        // 解析事件类型
        let event = match HookEvent::from_str(&hook_config.event) {
            Some(e) => e,
            None => {
                tracing::warn!("未知的 hook 事件: {}", hook_config.event);
                continue;
            }
        };

        let handler = HookHandler {
            event,
            handler_type: HandlerType::Shell,
            target: hook_config.command.clone(),
            timeout_ms: hook_config.timeout_ms.unwrap_or(10_000),
        };

        registry.register(handler);
    }

    tracing::info!("已加载 {} 个 hook", settings.hooks.len());
    Some(Arc::new(registry))
}

/// 初始化日志系统
///
/// - TUI 模式：仅写入文件（避免干扰屏幕）
/// - headless 模式：stderr(WARN) + 文件(DEBUG) 双写
fn init_logging(is_tui: bool) {
    use tracing_subscriber::{fmt, layer::SubscriberExt, util::SubscriberInitExt, EnvFilter, Layer};

    // 日志目录
    let log_dir = dirs::config_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("smart-code")
        .join("logs");
    let _ = std::fs::create_dir_all(&log_dir);

    // 文件输出（按天滚动）
    let file_appender = tracing_appender::rolling::daily(&log_dir, "smart-code.log");
    let (file_writer, _guard) = tracing_appender::non_blocking(file_appender);

    // 保持 _guard 存活（防止日志丢失）——leaking 是安全的，进程退出时释放
    std::mem::forget(_guard);

    let file_layer = fmt::layer()
        .with_writer(file_writer)
        .with_ansi(false)
        .with_target(true)
        .with_filter(EnvFilter::new("debug"));

    if is_tui {
        // TUI 模式：仅文件日志
        tracing_subscriber::registry()
            .with(file_layer)
            .init();
    } else {
        // headless 模式：stderr(WARN) + 文件(DEBUG)
        let stderr_layer = fmt::layer()
            .with_writer(std::io::stderr)
            .with_target(false)
            .with_filter(EnvFilter::new("warn"));

        tracing_subscriber::registry()
            .with(file_layer)
            .with(stderr_layer)
            .init();
    }
}
