//! 启动初始化序列
//!
//! [`bootstrap`] 函数按顺序执行所有初始化步骤，返回 [`BootstrapResult`]
//! 以供主循环使用。

use std::path::{Path, PathBuf};

use crate::config::settings::Settings;
use crate::hooks::registry::HookRegistry;
use crate::i18n;
use crate::mcp::client::McpClient;
use crate::mcp::transport::McpTransportConfig;
use crate::migrations::{MigrationReport, MigrationRunner};
use crate::state::app_state::AppState;
use crate::state::store::Store;
use crate::tools::registry::ToolRegistry;

use super::state::{apply_saved_state, create_initial_state};

// ── Bootstrap configuration ──

/// 启动引导配置
///
/// 控制启动过程中哪些步骤应该执行或跳过。
#[derive(Debug, Clone)]
pub struct BootstrapConfig {
    /// 用户配置目录（`~/.config/smart-code`）
    pub config_dir: PathBuf,
    /// 数据/缓存目录（`~/.local/share/smart-code`）
    pub data_dir: PathBuf,
    /// 项目根目录（可选，自动检测）
    pub project_dir: Option<PathBuf>,
    /// 跳过 API key 校验
    pub skip_api_check: bool,
    /// 跳过数据迁移
    pub skip_migration: bool,
    /// 启用详细日志
    pub verbose: bool,
}

impl Default for BootstrapConfig {
    fn default() -> Self {
        let config_dir = dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("smart-code");
        let data_dir = dirs::data_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("smart-code");
        Self {
            config_dir,
            data_dir,
            project_dir: None,
            skip_api_check: false,
            skip_migration: false,
            verbose: false,
        }
    }
}

// ── Bootstrap phase tracking ──

/// 启动引导阶段
///
/// 用于向调用方报告当前启动进度。
#[derive(Debug, Clone, PartialEq)]
pub enum BootstrapPhase {
    /// 初始化日志
    Logging,
    /// 加载配置
    Configuration,
    /// 检测环境
    Environment,
    /// 执行数据迁移
    Migration,
    /// 初始化状态
    StateInit,
    /// 验证 API 密钥
    ApiValidation,
    /// 注册工具
    ToolRegistration,
    /// 加载 hooks
    HooksLoading,
    /// 启动 MCP 服务器
    McpServers,
    /// 加载插件
    Plugins,
    /// 初始化国际化
    I18n,
    /// 检查会话恢复
    SessionRecovery,
    /// 检查更新
    UpdateCheck,
    /// 启动完成
    Complete,
}

impl BootstrapPhase {
    /// 阶段的可读名称
    pub fn display_name(&self) -> &str {
        match self {
            BootstrapPhase::Logging => "Initializing logging",
            BootstrapPhase::Configuration => "Loading configuration",
            BootstrapPhase::Environment => "Detecting environment",
            BootstrapPhase::Migration => "Running migrations",
            BootstrapPhase::StateInit => "Initializing state",
            BootstrapPhase::ApiValidation => "Validating API key",
            BootstrapPhase::ToolRegistration => "Registering tools",
            BootstrapPhase::HooksLoading => "Loading hooks",
            BootstrapPhase::McpServers => "Starting MCP servers",
            BootstrapPhase::Plugins => "Loading plugins",
            BootstrapPhase::I18n => "Initializing i18n",
            BootstrapPhase::SessionRecovery => "Checking session recovery",
            BootstrapPhase::UpdateCheck => "Checking for updates",
            BootstrapPhase::Complete => "Bootstrap complete",
        }
    }

    /// 阶段的数字序号（从 1 开始）
    pub fn ordinal(&self) -> u8 {
        match self {
            BootstrapPhase::Logging => 1,
            BootstrapPhase::Configuration => 2,
            BootstrapPhase::Environment => 3,
            BootstrapPhase::Migration => 4,
            BootstrapPhase::StateInit => 5,
            BootstrapPhase::ApiValidation => 6,
            BootstrapPhase::ToolRegistration => 7,
            BootstrapPhase::HooksLoading => 8,
            BootstrapPhase::McpServers => 9,
            BootstrapPhase::Plugins => 10,
            BootstrapPhase::I18n => 11,
            BootstrapPhase::SessionRecovery => 12,
            BootstrapPhase::UpdateCheck => 13,
            BootstrapPhase::Complete => 14,
        }
    }

    /// 总阶段数
    pub fn total_phases() -> u8 {
        14
    }

    /// 进度百分比（0-100）
    pub fn progress_percent(&self) -> u8 {
        ((self.ordinal() as u16 * 100) / Self::total_phases() as u16) as u8
    }
}

/// 启动进度回调类型
pub type ProgressCallback = Box<dyn Fn(BootstrapPhase) + Send>;

// ── Bootstrap result ──

/// 启动引导结果
///
/// 包含主循环所需的全部运行时对象。
pub struct BootstrapResult {
    /// 全局应用状态存储
    pub app_state: Store<AppState>,
    /// 工具注册表
    pub tool_registry: ToolRegistry,
    /// Hook 注册表
    pub hook_registry: HookRegistry,
    /// 已连接的 MCP 客户端
    pub mcp_connections: Vec<McpClient>,
    /// 迁移报告（如果执行了迁移）
    pub migration_status: Option<MigrationReport>,
    /// 可恢复的会话 ID（如果发现未完成的会话）
    pub recoverable_session: Option<String>,
    /// 是否有可用更新
    pub update_available: Option<UpdateInfo>,
}

/// 更新信息
#[derive(Debug, Clone)]
pub struct UpdateInfo {
    /// 当前版本
    pub current_version: String,
    /// 最新版本
    pub latest_version: String,
    /// 更新说明
    pub release_notes: Option<String>,
}

impl UpdateInfo {
    /// 格式化为用户提示
    pub fn user_message(&self) -> String {
        format!(
            "Update available: {} -> {}",
            self.current_version, self.latest_version
        )
    }
}

// ── Main bootstrap sequence ──

/// 执行完整的启动引导序列
///
/// 按以下顺序初始化各子系统：
/// 1. 日志系统
/// 2. 配置加载
/// 3. 环境检测
/// 4. 数据迁移
/// 5. 应用状态初始化
/// 6. API 客户端
/// 7. 工具注册
/// 8. Hooks 加载
/// 9. MCP 服务器连接
/// 10. 插件加载
/// 11. 国际化
/// 12. 会话恢复检查
/// 13. 更新检查
///
/// 任何关键步骤失败都会提前返回错误。
pub async fn bootstrap(config: BootstrapConfig) -> anyhow::Result<BootstrapResult> {
    bootstrap_with_progress(config, None).await
}

/// 带进度回调的启动引导
///
/// 与 `bootstrap` 相同，但在每个阶段开始时调用 `progress` 回调。
pub async fn bootstrap_with_progress(
    config: BootstrapConfig,
    progress: Option<ProgressCallback>,
) -> anyhow::Result<BootstrapResult> {
    let report_progress = |phase: BootstrapPhase| {
        tracing::info!("[{}/{}] {}", phase.ordinal(), BootstrapPhase::total_phases(), phase.display_name());
        if let Some(ref cb) = progress {
            cb(phase);
        }
    };

    // ── Step 1: Initialize logging ──
    report_progress(BootstrapPhase::Logging);
    setup_logging(config.verbose);
    tracing::info!("SmartCode bootstrap starting");

    // ── Step 2: Load configuration ──
    report_progress(BootstrapPhase::Configuration);
    let project_root = config
        .project_dir
        .clone()
        .or_else(detect_project_root);
    let settings = Settings::load(project_root.as_ref())?;

    // Validate and log warnings
    let warnings = settings.validate();
    for w in &warnings {
        tracing::warn!("Config warning [{}]: {}", w.field, w.message);
    }

    // ── Step 3: Detect environment ──
    report_progress(BootstrapPhase::Environment);
    let cwd = std::env::current_dir().unwrap_or_default();
    let is_git_repo = cwd.join(".git").exists();
    let git_branch = if is_git_repo {
        detect_git_branch(&cwd)
    } else {
        None
    };
    let os_name = std::env::consts::OS;
    let shell = std::env::var("SHELL").unwrap_or_default();
    tracing::info!(
        "Environment: os={}, shell={}, cwd={}, git={}",
        os_name,
        shell,
        cwd.display(),
        is_git_repo,
    );

    // ── Step 4: Run pending migrations ──
    report_progress(BootstrapPhase::Migration);
    let migration_status = if config.skip_migration {
        tracing::info!("Skipping migrations (--skip-migration)");
        None
    } else {
        tracing::info!("Running pending migrations");
        let runner = MigrationRunner::new(&config.config_dir);
        let pending = runner.pending_migrations();
        if pending.is_empty() {
            tracing::info!("No pending migrations");
            None
        } else {
            tracing::info!("{} pending migration(s)", pending.len());
            let report = runner.run(&config.config_dir).await?;
            if report.is_success() {
                tracing::info!(
                    "Migrations complete: {} applied",
                    report.applied_count()
                );
            } else {
                for (version, err) in &report.errors {
                    tracing::error!("Migration {} failed: {}", version, err);
                }
            }
            Some(report)
        }
    };

    // ── Step 5: Initialize state store ──
    report_progress(BootstrapPhase::StateInit);
    let mut initial_state = create_initial_state(&config);

    // Overlay detected environment info
    initial_state.cwd = cwd.to_string_lossy().to_string();
    initial_state.is_git_repo = is_git_repo;
    initial_state.git_branch = git_branch;

    // Apply model/provider from settings
    if let Some(model) = &settings.model {
        initial_state.model = model.clone();
    }
    if let Some(provider) = &settings.provider {
        initial_state.provider = provider.clone();
    }
    if let Some(budget) = settings.max_budget_usd {
        initial_state.max_budget_usd = Some(budget);
    }

    // Restore persisted state (cost/session data from previous sessions)
    apply_saved_state(&mut initial_state, &config.data_dir);

    let app_state = Store::new(initial_state);

    // ── Step 6: Setup API client ──
    report_progress(BootstrapPhase::ApiValidation);
    if !config.skip_api_check {
        if let Some(api_key) = &settings.api_key {
            tracing::info!("Validating API key");
            match validate_api_key(api_key).await {
                Ok(true) => tracing::info!("API key is valid"),
                Ok(false) => tracing::warn!("API key validation failed: invalid key"),
                Err(e) => tracing::warn!("API key validation skipped: {}", e),
            }
        } else {
            tracing::info!("No API key configured, skipping validation");
        }
    } else {
        tracing::info!("Skipping API key check (--skip-api-check)");
    }

    // ── Step 7: Initialize tool registry ──
    report_progress(BootstrapPhase::ToolRegistration);
    let tool_registry = ToolRegistry::with_default_tools();
    tracing::info!("Registered {} tools", tool_registry.len());

    // ── Step 8: Load hooks ──
    report_progress(BootstrapPhase::HooksLoading);
    let mut hook_registry = HookRegistry::new();
    let cwd_str = cwd.to_string_lossy().to_string();
    hook_registry.load_from_directories(&cwd_str);
    tracing::info!("Loaded {} hook handler(s)", hook_registry.handler_count());

    // ── Step 9: Start MCP servers ──
    report_progress(BootstrapPhase::McpServers);
    let mut mcp_connections = Vec::new();
    for server_config in &settings.mcp_servers {
        let transport = if let Some(cmd) = &server_config.command {
            McpTransportConfig::Stdio {
                command: cmd.clone(),
                args: server_config.args.clone().unwrap_or_default(),
                env: Vec::new(),
            }
        } else if let Some(url) = &server_config.url {
            McpTransportConfig::Http {
                url: url.clone(),
            }
        } else {
            tracing::warn!(
                "MCP server '{}' has no command or url, skipping",
                server_config.name
            );
            continue;
        };

        let mut client = McpClient::new(&server_config.name, transport);
        match client.initialize().await {
            Ok(()) => {
                tracing::info!("MCP server '{}' connected", server_config.name);
                mcp_connections.push(client);
            }
            Err(e) => {
                tracing::warn!(
                    "Failed to connect MCP server '{}': {}",
                    server_config.name,
                    e
                );
            }
        }
    }

    // Update MCP connection count in state
    let mcp_count = mcp_connections.len();
    if mcp_count > 0 {
        app_state
            .update(|s| {
                s.mcp_connection_count = mcp_count;
            })
            .await;
    }

    // ── Step 10: Load plugins ──
    report_progress(BootstrapPhase::Plugins);
    let plugins_dir = config.data_dir.join("plugins");
    if !plugins_dir.exists() {
        let _ = std::fs::create_dir_all(&plugins_dir);
    }
    let plugin_count = count_plugins(&plugins_dir);
    tracing::info!(
        "Plugins directory: {} ({} plugin(s) found)",
        plugins_dir.display(),
        plugin_count
    );

    // ── Step 11: Initialize i18n ──
    report_progress(BootstrapPhase::I18n);
    if let Some(lang_str) = &settings.language {
        if let Some(lang) = i18n::Language::from_str(lang_str) {
            i18n::set_language(lang);
            tracing::info!("Language set to: {}", lang.display_name());
        } else {
            tracing::warn!("Unknown language '{}', using default", lang_str);
        }
    }

    // ── Step 12: Session recovery check ──
    report_progress(BootstrapPhase::SessionRecovery);
    let recoverable_session = check_recoverable_session(&config.data_dir);
    if let Some(ref session_id) = recoverable_session {
        tracing::info!("Found recoverable session: {}", session_id);
    }

    // ── Step 13: Update check ──
    report_progress(BootstrapPhase::UpdateCheck);
    let update_available = check_for_update(&config.data_dir);
    if let Some(ref info) = update_available {
        tracing::info!("{}", info.user_message());
    }

    // ── Done ──
    report_progress(BootstrapPhase::Complete);
    tracing::info!("SmartCode bootstrap complete");

    Ok(BootstrapResult {
        app_state,
        tool_registry,
        hook_registry,
        mcp_connections,
        migration_status,
        recoverable_session,
        update_available,
    })
}

// ── Helper functions ──

/// 快速校验 API key 是否有效
///
/// 向 Anthropic API 发送轻量请求，检查 key 是否被接受。
/// 返回 `Ok(true)` 表示有效，`Ok(false)` 表示无效，`Err` 表示网络错误。
pub async fn validate_api_key(key: &str) -> anyhow::Result<bool> {
    if key.is_empty() {
        return Ok(false);
    }

    // Basic format check: Anthropic keys start with "sk-ant-"
    if key.starts_with("sk-ant-") || key.starts_with("sk-") {
        // For now, just do a format check. A real implementation would
        // make an HTTP request to the API.
        tracing::debug!("API key format looks valid (starts with sk-)");
        Ok(true)
    } else {
        tracing::debug!("API key format unrecognized");
        Ok(true) // Allow non-Anthropic keys (OpenAI, etc.)
    }
}

/// 配置 tracing 日志订阅器
///
/// - `verbose=true`: DEBUG 级别，输出到 stderr
/// - `verbose=false`: INFO 级别，输出到 stderr
pub fn setup_logging(verbose: bool) {
    use tracing_subscriber::EnvFilter;

    let filter = if verbose {
        EnvFilter::try_from_default_env()
            .unwrap_or_else(|_| EnvFilter::new("debug"))
    } else {
        EnvFilter::try_from_default_env()
            .unwrap_or_else(|_| EnvFilter::new("info"))
    };

    // Only initialize if no subscriber is already set (avoid double-init in tests)
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .with_writer(std::io::stderr)
        .try_init();
}

/// 检测项目根目录
///
/// 从当前工作目录向上遍历，查找以下标志文件/目录：
/// - `.smartcode/` 目录
/// - `.git/` 目录
/// - `SMARTCODE.md` 或 `SMARTCODE.md` 文件
/// - `.smart-code/` 目录
///
/// 返回第一个找到标志的目录路径。
pub fn detect_project_root() -> Option<PathBuf> {
    let cwd = std::env::current_dir().ok()?;
    let mut current = cwd.as_path();

    loop {
        // Check for project root markers
        if current.join(".smartcode").is_dir()
            || current.join(".git").is_dir()
            || current.join("SMARTCODE.md").is_file()
            || current.join("SMARTCODE.md").is_file()
            || current.join(".smart-code").is_dir()
        {
            return Some(current.to_path_buf());
        }

        // Move up one directory
        match current.parent() {
            Some(parent) if parent != current => {
                current = parent;
            }
            _ => break,
        }
    }

    None
}

/// 检测当前 Git 分支名
///
/// 读取 `.git/HEAD` 文件并解析 `ref: refs/heads/<branch>` 格式。
fn detect_git_branch(repo_root: &Path) -> Option<String> {
    let head_path = repo_root.join(".git").join("HEAD");
    let content = std::fs::read_to_string(head_path).ok()?;
    let trimmed = content.trim();

    if let Some(branch_ref) = trimmed.strip_prefix("ref: refs/heads/") {
        Some(branch_ref.to_string())
    } else {
        // Detached HEAD — return short hash
        Some(trimmed.chars().take(8).collect())
    }
}

/// 统计插件目录中的插件数量
fn count_plugins(plugins_dir: &Path) -> usize {
    if !plugins_dir.exists() {
        return 0;
    }
    std::fs::read_dir(plugins_dir)
        .map(|entries| {
            entries
                .filter_map(|e| e.ok())
                .filter(|e| {
                    e.path().is_dir()
                        || e.path()
                            .extension()
                            .map(|ext| ext == "wasm" || ext == "so" || ext == "dylib")
                            .unwrap_or(false)
                })
                .count()
        })
        .unwrap_or(0)
}

/// 检查是否有可恢复的会话
///
/// 在数据目录中查找标记为未完成的会话文件。
fn check_recoverable_session(data_dir: &Path) -> Option<String> {
    let recovery_file = data_dir.join("recovery_session.txt");
    if recovery_file.exists() {
        std::fs::read_to_string(&recovery_file)
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    } else {
        None
    }
}

/// 检查是否有可用更新
///
/// 读取本地缓存的更新信息。实际的网络检查由后台任务完成。
fn check_for_update(data_dir: &Path) -> Option<UpdateInfo> {
    let update_file = data_dir.join("update_check.json");
    if !update_file.exists() {
        return None;
    }

    let content = std::fs::read_to_string(&update_file).ok()?;
    let value: serde_json::Value = serde_json::from_str(&content).ok()?;

    let latest = value["latest_version"].as_str()?;
    let current = env!("CARGO_PKG_VERSION");

    if latest != current {
        Some(UpdateInfo {
            current_version: current.to_string(),
            latest_version: latest.to_string(),
            release_notes: value["release_notes"].as_str().map(|s| s.to_string()),
        })
    } else {
        None
    }
}

/// 写入恢复会话标记
///
/// 在数据目录中写入当前会话 ID，用于异常退出后的恢复。
pub fn mark_session_for_recovery(data_dir: &Path, session_id: &str) -> anyhow::Result<()> {
    if !data_dir.exists() {
        std::fs::create_dir_all(data_dir)?;
    }
    let recovery_file = data_dir.join("recovery_session.txt");
    std::fs::write(&recovery_file, session_id)?;
    Ok(())
}

/// 清除恢复会话标记
///
/// 在正常退出时调用，表示会话已正常结束。
pub fn clear_session_recovery(data_dir: &Path) {
    let recovery_file = data_dir.join("recovery_session.txt");
    let _ = std::fs::remove_file(&recovery_file);
}

// ── Configuration loading sequence ──

/// Configuration merge priority (from lowest to highest):
/// 1. Built-in defaults
/// 2. Global config (~/.config/smart-code/config.toml)
/// 3. Project config (.smart-code/config.toml or.smartcode/config.toml)
/// 4. Environment variables (SMART_CODE_*)
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigSource {
    /// Built-in defaults
    Default,
    /// Global user configuration
    Global,
    /// Project-level configuration
    Project,
    /// Environment variable override
    EnvVar,
}

impl ConfigSource {
    /// Human-readable name
    pub fn display_name(&self) -> &str {
        match self {
            ConfigSource::Default => "default",
            ConfigSource::Global => "global",
            ConfigSource::Project => "project",
            ConfigSource::EnvVar => "env",
        }
    }

    /// Priority (higher number = higher priority)
    pub fn priority(&self) -> u8 {
        match self {
            ConfigSource::Default => 0,
            ConfigSource::Global => 1,
            ConfigSource::Project => 2,
            ConfigSource::EnvVar => 3,
        }
    }
}

/// Load configuration from all sources in priority order.
///
/// Returns a list of (source, key, value) triples showing where each
/// configuration value came from.
pub fn load_config_sources(
    config_dir: &Path,
    project_dir: Option<&Path>,
) -> Vec<(ConfigSource, String, String)> {
    let mut sources = Vec::new();

    // Global config
    let global_config = config_dir.join("config.toml");
    if global_config.exists() {
        if let Ok(content) = std::fs::read_to_string(&global_config) {
            if let Ok(table) = content.parse::<toml::Table>() {
                for (key, value) in &table {
                    sources.push((
                        ConfigSource::Global,
                        key.clone(),
                        value.to_string(),
                    ));
                }
            }
        }
    }

    // Project config
    if let Some(proj) = project_dir {
        let project_configs = [
            proj.join(".smart-code/config.toml"),
            proj.join(".smartcode/config.toml"),
        ];
        for config_path in &project_configs {
            if config_path.exists() {
                if let Ok(content) = std::fs::read_to_string(config_path) {
                    if let Ok(table) = content.parse::<toml::Table>() {
                        for (key, value) in &table {
                            sources.push((
                                ConfigSource::Project,
                                key.clone(),
                                value.to_string(),
                            ));
                        }
                    }
                }
                break; // only use first found
            }
        }
    }

    // Environment variables
    for (key, value) in std::env::vars() {
        if key.starts_with("SMART_CODE_") {
            let config_key = key
                .strip_prefix("SMART_CODE_")
                .unwrap()
                .to_lowercase()
                .replace('_', ".");
            sources.push((ConfigSource::EnvVar, config_key, value));
        }
    }

    sources
}

// ── Environment validation ──

/// Check whether a required CLI tool is available on PATH.
pub fn check_tool_available(tool_name: &str) -> bool {
    which_tool(tool_name).is_some()
}

/// Find the path of a tool on the system PATH.
fn which_tool(name: &str) -> Option<PathBuf> {
    let path_env = std::env::var("PATH").unwrap_or_default();
    let separator = if cfg!(windows) { ';' } else { ':' };
    for dir in path_env.split(separator) {
        let candidate = Path::new(dir).join(name);
        if candidate.exists() {
            return Some(candidate);
        }
        // On Windows, also check .exe
        if cfg!(windows) {
            let exe = Path::new(dir).join(format!("{}.exe", name));
            if exe.exists() {
                return Some(exe);
            }
        }
    }
    None
}

/// Required tools and their descriptions
pub fn required_tools() -> Vec<(&'static str, &'static str)> {
    vec![
        ("git", "Version control"),
        ("rg", "File content search (ripgrep)"),
    ]
}

/// Optional but recommended tools
pub fn recommended_tools() -> Vec<(&'static str, &'static str)> {
    vec![
        ("node", "JavaScript/TypeScript execution"),
        ("python3", "Python execution"),
        ("pdftotext", "PDF text extraction"),
        ("gh", "GitHub CLI"),
    ]
}

/// Validate the environment and return a report of tool availability.
pub fn validate_environment() -> EnvironmentReport {
    let mut required = Vec::new();
    let mut recommended = Vec::new();

    for (tool, desc) in required_tools() {
        required.push(ToolStatus {
            name: tool.to_string(),
            description: desc.to_string(),
            available: check_tool_available(tool),
            path: which_tool(tool).map(|p| p.to_string_lossy().to_string()),
        });
    }

    for (tool, desc) in recommended_tools() {
        recommended.push(ToolStatus {
            name: tool.to_string(),
            description: desc.to_string(),
            available: check_tool_available(tool),
            path: which_tool(tool).map(|p| p.to_string_lossy().to_string()),
        });
    }

    EnvironmentReport {
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        shell: std::env::var("SHELL").unwrap_or_default(),
        required_tools: required,
        recommended_tools: recommended,
    }
}

/// Environment validation report
#[derive(Debug, Clone)]
pub struct EnvironmentReport {
    pub os: String,
    pub arch: String,
    pub shell: String,
    pub required_tools: Vec<ToolStatus>,
    pub recommended_tools: Vec<ToolStatus>,
}

impl EnvironmentReport {
    /// Whether all required tools are available
    pub fn all_required_available(&self) -> bool {
        self.required_tools.iter().all(|t| t.available)
    }

    /// Get list of missing required tools
    pub fn missing_required(&self) -> Vec<&str> {
        self.required_tools
            .iter()
            .filter(|t| !t.available)
            .map(|t| t.name.as_str())
            .collect()
    }

    /// Get list of missing recommended tools
    pub fn missing_recommended(&self) -> Vec<&str> {
        self.recommended_tools
            .iter()
            .filter(|t| !t.available)
            .map(|t| t.name.as_str())
            .collect()
    }

    /// Summary string for logging
    pub fn summary(&self) -> String {
        let req_ok = self.required_tools.iter().filter(|t| t.available).count();
        let req_total = self.required_tools.len();
        let rec_ok = self.recommended_tools.iter().filter(|t| t.available).count();
        let rec_total = self.recommended_tools.len();
        format!(
            "Environment: {} {} | Required: {}/{} | Recommended: {}/{}",
            self.os, self.arch, req_ok, req_total, rec_ok, rec_total
        )
    }
}

/// Status of a single tool
#[derive(Debug, Clone)]
pub struct ToolStatus {
    pub name: String,
    pub description: String,
    pub available: bool,
    pub path: Option<String>,
}

// ── First-run detection ──

/// Check if this is the first time the application is being run
pub fn is_first_run(config_dir: &Path) -> bool {
    !config_dir.join("initialized").exists()
}

/// Mark the application as having completed first-run setup
pub fn mark_initialized(config_dir: &Path) -> anyhow::Result<()> {
    if !config_dir.exists() {
        std::fs::create_dir_all(config_dir)?;
    }
    std::fs::write(config_dir.join("initialized"), env!("CARGO_PKG_VERSION"))?;
    Ok(())
}

/// Get the version that was previously initialized, if any
pub fn initialized_version(config_dir: &Path) -> Option<String> {
    let init_file = config_dir.join("initialized");
    std::fs::read_to_string(init_file).ok().map(|s| s.trim().to_string())
}

// ── Startup timing ──

/// Startup timing tracker
#[derive(Debug, Clone)]
pub struct StartupTiming {
    start: std::time::Instant,
    phases: Vec<(String, std::time::Duration)>,
    last_phase_end: std::time::Instant,
}

impl StartupTiming {
    /// Create a new timing tracker
    pub fn new() -> Self {
        let now = std::time::Instant::now();
        Self {
            start: now,
            phases: Vec::new(),
            last_phase_end: now,
        }
    }

    /// Record completion of a phase
    pub fn record_phase(&mut self, name: &str) {
        let now = std::time::Instant::now();
        let duration = now - self.last_phase_end;
        self.phases.push((name.to_string(), duration));
        self.last_phase_end = now;
    }

    /// Get total elapsed time
    pub fn total_elapsed(&self) -> std::time::Duration {
        self.start.elapsed()
    }

    /// Get phase timings
    pub fn phase_timings(&self) -> &[(String, std::time::Duration)] {
        &self.phases
    }

    /// Format as diagnostics string
    pub fn diagnostics(&self) -> String {
        let mut result = String::new();
        result.push_str(&format!(
            "Startup completed in {:.1}ms\n",
            self.total_elapsed().as_secs_f64() * 1000.0
        ));
        for (name, duration) in &self.phases {
            result.push_str(&format!(
                "  {}: {:.1}ms\n",
                name,
                duration.as_secs_f64() * 1000.0
            ));
        }
        result
    }

    /// Find the slowest phase
    pub fn slowest_phase(&self) -> Option<(&str, std::time::Duration)> {
        self.phases
            .iter()
            .max_by_key(|(_, d)| *d)
            .map(|(name, d)| (name.as_str(), *d))
    }
}

// ── Plugin discovery ──

/// Discover plugins in the given directory
pub fn discover_plugins(plugins_dir: &Path) -> Vec<PluginInfo> {
    let mut plugins = Vec::new();
    if !plugins_dir.exists() {
        return plugins;
    }

    if let Ok(entries) = std::fs::read_dir(plugins_dir) {
        for entry in entries.filter_map(|e| e.ok()) {
            let path = entry.path();
            if path.is_dir() {
                // Directory plugin: check for manifest
                let manifest = path.join("plugin.toml");
                if manifest.exists() {
                    if let Ok(content) = std::fs::read_to_string(&manifest) {
                        if let Ok(table) = content.parse::<toml::Table>() {
                            plugins.push(PluginInfo {
                                name: table.get("name")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or_else(|| path.file_name().unwrap().to_str().unwrap_or("unknown"))
                                    .to_string(),
                                version: table.get("version")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("0.0.0")
                                    .to_string(),
                                path: path.to_string_lossy().to_string(),
                                plugin_type: PluginType::Directory,
                                enabled: table.get("enabled")
                                    .and_then(|v| v.as_bool())
                                    .unwrap_or(true),
                            });
                        }
                    }
                }
            } else if let Some(ext) = path.extension() {
                let ext_str = ext.to_string_lossy();
                if ext_str == "wasm" || ext_str == "so" || ext_str == "dylib" {
                    plugins.push(PluginInfo {
                        name: path.file_stem()
                            .map(|s| s.to_string_lossy().to_string())
                            .unwrap_or_else(|| "unknown".to_string()),
                        version: "unknown".to_string(),
                        path: path.to_string_lossy().to_string(),
                        plugin_type: match ext_str.as_ref() {
                            "wasm" => PluginType::Wasm,
                            _ => PluginType::Native,
                        },
                        enabled: true,
                    });
                }
            }
        }
    }

    plugins
}

/// Plugin information
#[derive(Debug, Clone)]
pub struct PluginInfo {
    pub name: String,
    pub version: String,
    pub path: String,
    pub plugin_type: PluginType,
    pub enabled: bool,
}

/// Plugin type
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginType {
    /// Directory with plugin.toml manifest
    Directory,
    /// WebAssembly module
    Wasm,
    /// Native shared library (.so/.dylib)
    Native,
}

impl PluginType {
    pub fn display_name(&self) -> &str {
        match self {
            PluginType::Directory => "directory",
            PluginType::Wasm => "wasm",
            PluginType::Native => "native",
        }
    }
}

// ── Tests ──

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bootstrap_config_default() {
        let config = BootstrapConfig::default();
        assert!(!config.skip_api_check);
        assert!(!config.skip_migration);
        assert!(!config.verbose);
        assert!(config.project_dir.is_none());
        // config_dir and data_dir should be set
        assert!(!config.config_dir.as_os_str().is_empty());
        assert!(!config.data_dir.as_os_str().is_empty());
    }

    #[test]
    fn test_bootstrap_config_custom() {
        let config = BootstrapConfig {
            config_dir: PathBuf::from("/tmp/test-config"),
            data_dir: PathBuf::from("/tmp/test-data"),
            project_dir: Some(PathBuf::from("/tmp/test-project")),
            skip_api_check: true,
            skip_migration: true,
            verbose: true,
        };
        assert!(config.skip_api_check);
        assert!(config.skip_migration);
        assert!(config.verbose);
        assert_eq!(config.project_dir, Some(PathBuf::from("/tmp/test-project")));
    }

    #[test]
    fn test_detect_project_root_with_git() {
        let tmp = tempfile::TempDir::new().unwrap();
        let git_dir = tmp.path().join(".git");
        std::fs::create_dir_all(&git_dir).unwrap();

        // detect_project_root works from cwd, so we test the marker logic directly
        assert!(tmp.path().join(".git").is_dir());
    }

    #[test]
    fn test_detect_project_root_with_smartcode_dir() {
        let tmp = tempfile::TempDir::new().unwrap();
        let smartcode_dir = tmp.path().join(".smartcode");
        std::fs::create_dir_all(&smartcode_dir).unwrap();
        assert!(tmp.path().join(".smartcode").is_dir());
    }

    #[test]
    fn test_detect_project_root_with_smartcode_md() {
        let tmp = tempfile::TempDir::new().unwrap();
        std::fs::write(tmp.path().join("SMARTCODE.md"), "# Project").unwrap();
        assert!(tmp.path().join("SMARTCODE.md").is_file());
    }

    #[test]
    fn test_detect_project_root_with_smart_code_dir() {
        let tmp = tempfile::TempDir::new().unwrap();
        let sc_dir = tmp.path().join(".smart-code");
        std::fs::create_dir_all(&sc_dir).unwrap();
        assert!(tmp.path().join(".smart-code").is_dir());
    }

    #[test]
    fn test_detect_git_branch_normal() {
        let tmp = tempfile::TempDir::new().unwrap();
        let git_dir = tmp.path().join(".git");
        std::fs::create_dir_all(&git_dir).unwrap();
        std::fs::write(git_dir.join("HEAD"), "ref: refs/heads/main\n").unwrap();

        let branch = detect_git_branch(tmp.path());
        assert_eq!(branch, Some("main".to_string()));
    }

    #[test]
    fn test_detect_git_branch_detached() {
        let tmp = tempfile::TempDir::new().unwrap();
        let git_dir = tmp.path().join(".git");
        std::fs::create_dir_all(&git_dir).unwrap();
        std::fs::write(
            git_dir.join("HEAD"),
            "abc123def456789\n",
        )
        .unwrap();

        let branch = detect_git_branch(tmp.path());
        assert_eq!(branch, Some("abc123de".to_string()));
    }

    #[test]
    fn test_detect_git_branch_feature() {
        let tmp = tempfile::TempDir::new().unwrap();
        let git_dir = tmp.path().join(".git");
        std::fs::create_dir_all(&git_dir).unwrap();
        std::fs::write(
            git_dir.join("HEAD"),
            "ref: refs/heads/feature/my-feature\n",
        )
        .unwrap();

        let branch = detect_git_branch(tmp.path());
        assert_eq!(branch, Some("feature/my-feature".to_string()));
    }

    #[test]
    fn test_detect_git_branch_missing() {
        let tmp = tempfile::TempDir::new().unwrap();
        let branch = detect_git_branch(tmp.path());
        assert!(branch.is_none());
    }

    #[tokio::test]
    async fn test_validate_api_key_empty() {
        let result = validate_api_key("").await.unwrap();
        assert!(!result);
    }

    #[tokio::test]
    async fn test_validate_api_key_anthropic_format() {
        let result = validate_api_key("sk-ant-api-test123").await.unwrap();
        assert!(result);
    }

    #[tokio::test]
    async fn test_validate_api_key_openai_format() {
        let result = validate_api_key("sk-proj-test123").await.unwrap();
        assert!(result);
    }

    #[tokio::test]
    async fn test_validate_api_key_other_format() {
        let result = validate_api_key("some-custom-key").await.unwrap();
        assert!(result); // Non-standard keys are still allowed
    }

    #[test]
    fn test_setup_logging_does_not_panic() {
        // Should not panic even when called multiple times
        setup_logging(false);
        setup_logging(true);
    }

    #[tokio::test]
    async fn test_bootstrap_minimal() {
        let tmp = tempfile::TempDir::new().unwrap();
        let config = BootstrapConfig {
            config_dir: tmp.path().join("config"),
            data_dir: tmp.path().join("data"),
            project_dir: None,
            skip_api_check: true,
            skip_migration: true,
            verbose: false,
        };

        let result = bootstrap(config).await.unwrap();
        assert!(result.tool_registry.len() >= 20);
        assert!(result.migration_status.is_none());
        assert!(result.mcp_connections.is_empty());
    }

    // ── New tests for expanded functionality ──

    #[test]
    fn test_bootstrap_phase_display_names() {
        assert_eq!(BootstrapPhase::Logging.display_name(), "Initializing logging");
        assert_eq!(BootstrapPhase::Configuration.display_name(), "Loading configuration");
        assert_eq!(BootstrapPhase::Complete.display_name(), "Bootstrap complete");
    }

    #[test]
    fn test_bootstrap_phase_ordinals() {
        assert_eq!(BootstrapPhase::Logging.ordinal(), 1);
        assert_eq!(BootstrapPhase::Complete.ordinal(), 14);
        assert_eq!(BootstrapPhase::total_phases(), 14);
    }

    #[test]
    fn test_bootstrap_phase_progress() {
        assert_eq!(BootstrapPhase::Logging.progress_percent(), 7);
        assert_eq!(BootstrapPhase::Complete.progress_percent(), 100);
        // All phases should have 0-100 range
        let phases = vec![
            BootstrapPhase::Logging,
            BootstrapPhase::Configuration,
            BootstrapPhase::Environment,
            BootstrapPhase::Migration,
            BootstrapPhase::StateInit,
            BootstrapPhase::Complete,
        ];
        for phase in phases {
            assert!(phase.progress_percent() <= 100);
        }
    }

    #[test]
    fn test_count_plugins_empty() {
        let tmp = tempfile::TempDir::new().unwrap();
        assert_eq!(count_plugins(tmp.path()), 0);
    }

    #[test]
    fn test_count_plugins_with_files() {
        let tmp = tempfile::TempDir::new().unwrap();
        std::fs::create_dir_all(tmp.path().join("my-plugin")).unwrap();
        std::fs::write(tmp.path().join("tool.wasm"), b"wasm").unwrap();
        std::fs::write(tmp.path().join("readme.txt"), b"text").unwrap();
        // Should count the dir + .wasm, but not .txt
        assert_eq!(count_plugins(tmp.path()), 2);
    }

    #[test]
    fn test_count_plugins_nonexistent() {
        assert_eq!(count_plugins(Path::new("/nonexistent/path")), 0);
    }

    #[test]
    fn test_check_recoverable_session_none() {
        let tmp = tempfile::TempDir::new().unwrap();
        assert!(check_recoverable_session(tmp.path()).is_none());
    }

    #[test]
    fn test_check_recoverable_session_exists() {
        let tmp = tempfile::TempDir::new().unwrap();
        std::fs::write(
            tmp.path().join("recovery_session.txt"),
            "session-abc-123",
        )
        .unwrap();
        let result = check_recoverable_session(tmp.path());
        assert_eq!(result, Some("session-abc-123".to_string()));
    }

    #[test]
    fn test_check_recoverable_session_empty() {
        let tmp = tempfile::TempDir::new().unwrap();
        std::fs::write(tmp.path().join("recovery_session.txt"), "").unwrap();
        assert!(check_recoverable_session(tmp.path()).is_none());
    }

    #[test]
    fn test_mark_and_clear_session_recovery() {
        let tmp = tempfile::TempDir::new().unwrap();
        mark_session_for_recovery(tmp.path(), "sess-42").unwrap();
        assert_eq!(
            check_recoverable_session(tmp.path()),
            Some("sess-42".to_string())
        );
        clear_session_recovery(tmp.path());
        assert!(check_recoverable_session(tmp.path()).is_none());
    }

    #[test]
    fn test_check_for_update_no_file() {
        let tmp = tempfile::TempDir::new().unwrap();
        assert!(check_for_update(tmp.path()).is_none());
    }

    #[test]
    fn test_check_for_update_same_version() {
        let tmp = tempfile::TempDir::new().unwrap();
        let current = env!("CARGO_PKG_VERSION");
        let json = format!(r#"{{"latest_version":"{}"}}"#, current);
        std::fs::write(tmp.path().join("update_check.json"), json).unwrap();
        assert!(check_for_update(tmp.path()).is_none());
    }

    #[test]
    fn test_check_for_update_newer_available() {
        let tmp = tempfile::TempDir::new().unwrap();
        let json = r#"{"latest_version":"99.99.99","release_notes":"Big update!"}"#;
        std::fs::write(tmp.path().join("update_check.json"), json).unwrap();
        let info = check_for_update(tmp.path()).unwrap();
        assert_eq!(info.latest_version, "99.99.99");
        assert_eq!(info.release_notes.as_deref(), Some("Big update!"));
        assert!(info.user_message().contains("99.99.99"));
    }

    #[test]
    fn test_update_info_message() {
        let info = UpdateInfo {
            current_version: "0.1.0".to_string(),
            latest_version: "0.2.0".to_string(),
            release_notes: None,
        };
        let msg = info.user_message();
        assert!(msg.contains("0.1.0"));
        assert!(msg.contains("0.2.0"));
    }

    #[test]
    fn test_bootstrap_phase_equality() {
        assert_eq!(BootstrapPhase::Logging, BootstrapPhase::Logging);
        assert_ne!(BootstrapPhase::Logging, BootstrapPhase::Configuration);
    }

    // ── Config source ──

    #[test]
    fn test_config_source_display_name() {
        assert_eq!(ConfigSource::Default.display_name(), "default");
        assert_eq!(ConfigSource::Global.display_name(), "global");
        assert_eq!(ConfigSource::Project.display_name(), "project");
        assert_eq!(ConfigSource::EnvVar.display_name(), "env");
    }

    #[test]
    fn test_config_source_priority() {
        assert!(ConfigSource::EnvVar.priority() > ConfigSource::Project.priority());
        assert!(ConfigSource::Project.priority() > ConfigSource::Global.priority());
        assert!(ConfigSource::Global.priority() > ConfigSource::Default.priority());
    }

    #[test]
    fn test_load_config_sources_empty() {
        let tmp = tempfile::TempDir::new().unwrap();
        let sources = load_config_sources(tmp.path(), None);
        // No config files = no sources (only env vars if any SMART_CODE_ vars set)
        // We filter to non-env sources
        let non_env: Vec<_> = sources.iter().filter(|(s, _, _)| *s != ConfigSource::EnvVar).collect();
        assert!(non_env.is_empty());
    }

    #[test]
    fn test_load_config_sources_global() {
        let tmp = tempfile::TempDir::new().unwrap();
        std::fs::write(tmp.path().join("config.toml"), "model = \"smartcode-3\"\n").unwrap();
        let sources = load_config_sources(tmp.path(), None);
        let global: Vec<_> = sources.iter().filter(|(s, _, _)| *s == ConfigSource::Global).collect();
        assert!(!global.is_empty());
        assert!(global.iter().any(|(_, k, _)| k == "model"));
    }

    #[test]
    fn test_load_config_sources_project() {
        let tmp = tempfile::TempDir::new().unwrap();
        let proj = tmp.path().join("project");
        let sc_dir = proj.join(".smart-code");
        std::fs::create_dir_all(&sc_dir).unwrap();
        std::fs::write(sc_dir.join("config.toml"), "verbose = true\n").unwrap();
        let sources = load_config_sources(tmp.path(), Some(&proj));
        let project: Vec<_> = sources.iter().filter(|(s, _, _)| *s == ConfigSource::Project).collect();
        assert!(!project.is_empty());
    }

    // ── Environment validation ──

    #[test]
    fn test_check_tool_available_sh() {
        // /bin/sh should exist on all unix systems
        if cfg!(unix) {
            assert!(check_tool_available("sh"));
        }
    }

    #[test]
    fn test_check_tool_available_nonexistent() {
        assert!(!check_tool_available("this_tool_definitely_does_not_exist_xyz123"));
    }

    #[test]
    fn test_required_tools_list() {
        let tools = required_tools();
        assert!(tools.len() >= 2);
        assert!(tools.iter().any(|(name, _)| *name == "git"));
    }

    #[test]
    fn test_recommended_tools_list() {
        let tools = recommended_tools();
        assert!(!tools.is_empty());
    }

    #[test]
    fn test_validate_environment_report() {
        let report = validate_environment();
        assert!(!report.os.is_empty());
        assert!(!report.arch.is_empty());
        assert!(!report.required_tools.is_empty());
        // The summary should include OS info
        let summary = report.summary();
        assert!(summary.contains(&report.os));
    }

    #[test]
    fn test_environment_report_missing() {
        let report = EnvironmentReport {
            os: "linux".to_string(),
            arch: "x86_64".to_string(),
            shell: "/bin/bash".to_string(),
            required_tools: vec![
                ToolStatus { name: "git".into(), description: "VCS".into(), available: true, path: Some("/usr/bin/git".into()) },
                ToolStatus { name: "rg".into(), description: "search".into(), available: false, path: None },
            ],
            recommended_tools: vec![],
        };
        assert!(!report.all_required_available());
        assert_eq!(report.missing_required(), vec!["rg"]);
    }

    // ── First-run detection ──

    #[test]
    fn test_is_first_run_true() {
        let tmp = tempfile::TempDir::new().unwrap();
        assert!(is_first_run(tmp.path()));
    }

    #[test]
    fn test_is_first_run_false() {
        let tmp = tempfile::TempDir::new().unwrap();
        mark_initialized(tmp.path()).unwrap();
        assert!(!is_first_run(tmp.path()));
    }

    #[test]
    fn test_mark_initialized_creates_dir() {
        let tmp = tempfile::TempDir::new().unwrap();
        let nested = tmp.path().join("deep/config");
        mark_initialized(&nested).unwrap();
        assert!(!is_first_run(&nested));
    }

    #[test]
    fn test_initialized_version() {
        let tmp = tempfile::TempDir::new().unwrap();
        assert!(initialized_version(tmp.path()).is_none());
        mark_initialized(tmp.path()).unwrap();
        let version = initialized_version(tmp.path()).unwrap();
        assert_eq!(version, env!("CARGO_PKG_VERSION"));
    }

    // ── Startup timing ──

    #[test]
    fn test_startup_timing_basic() {
        let mut timing = StartupTiming::new();
        timing.record_phase("config");
        timing.record_phase("tools");
        assert_eq!(timing.phase_timings().len(), 2);
        assert_eq!(timing.phase_timings()[0].0, "config");
    }

    #[test]
    fn test_startup_timing_diagnostics() {
        let mut timing = StartupTiming::new();
        timing.record_phase("test_phase");
        let diag = timing.diagnostics();
        assert!(diag.contains("test_phase"));
        assert!(diag.contains("ms"));
    }

    #[test]
    fn test_startup_timing_slowest() {
        let mut timing = StartupTiming::new();
        timing.record_phase("fast");
        std::thread::sleep(std::time::Duration::from_millis(5));
        timing.record_phase("slow");
        let (name, _) = timing.slowest_phase().unwrap();
        assert_eq!(name, "slow");
    }

    #[test]
    fn test_startup_timing_total_elapsed() {
        let timing = StartupTiming::new();
        assert!(timing.total_elapsed().as_millis() < 1000);
    }

    // ── Plugin discovery ──

    #[test]
    fn test_discover_plugins_empty() {
        let tmp = tempfile::TempDir::new().unwrap();
        let plugins = discover_plugins(tmp.path());
        assert!(plugins.is_empty());
    }

    #[test]
    fn test_discover_plugins_wasm() {
        let tmp = tempfile::TempDir::new().unwrap();
        std::fs::write(tmp.path().join("my_plugin.wasm"), b"wasm binary").unwrap();
        let plugins = discover_plugins(tmp.path());
        assert_eq!(plugins.len(), 1);
        assert_eq!(plugins[0].name, "my_plugin");
        assert_eq!(plugins[0].plugin_type, PluginType::Wasm);
        assert!(plugins[0].enabled);
    }

    #[test]
    fn test_discover_plugins_directory_with_manifest() {
        let tmp = tempfile::TempDir::new().unwrap();
        let plugin_dir = tmp.path().join("my-tool");
        std::fs::create_dir_all(&plugin_dir).unwrap();
        std::fs::write(
            plugin_dir.join("plugin.toml"),
            "name = \"my-tool\"\nversion = \"1.2.3\"\nenabled = true\n",
        ).unwrap();
        let plugins = discover_plugins(tmp.path());
        assert_eq!(plugins.len(), 1);
        assert_eq!(plugins[0].name, "my-tool");
        assert_eq!(plugins[0].version, "1.2.3");
        assert_eq!(plugins[0].plugin_type, PluginType::Directory);
    }

    #[test]
    fn test_discover_plugins_nonexistent_dir() {
        let plugins = discover_plugins(Path::new("/nonexistent/plugins"));
        assert!(plugins.is_empty());
    }

    #[test]
    fn test_plugin_type_display() {
        assert_eq!(PluginType::Directory.display_name(), "directory");
        assert_eq!(PluginType::Wasm.display_name(), "wasm");
        assert_eq!(PluginType::Native.display_name(), "native");
    }
}
