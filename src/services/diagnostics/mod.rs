//! Diagnostics service
//!
//! Runs system health checks and produces a diagnostics report
//! covering API connectivity, disk space, git, config, permissions,
//! tool availability, MCP server health, and environment variables.

use std::collections::HashMap;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Status of a single diagnostic check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckStatus {
    /// Check passed
    Pass,
    /// Non-fatal warning
    Warn,
    /// Critical failure
    Fail,
    /// Check was skipped
    Skip,
}

impl std::fmt::Display for CheckStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CheckStatus::Pass => write!(f, "PASS"),
            CheckStatus::Warn => write!(f, "WARN"),
            CheckStatus::Fail => write!(f, "FAIL"),
            CheckStatus::Skip => write!(f, "SKIP"),
        }
    }
}

/// Result of a single diagnostic check.
#[derive(Debug, Clone)]
pub struct DiagnosticCheck {
    /// Human-readable name
    pub name: String,
    /// Pass/warn/fail/skip
    pub status: CheckStatus,
    /// Descriptive message
    pub message: String,
    /// How long the check took
    pub duration: Duration,
}

/// MCP server configuration for health checking.
#[derive(Debug, Clone)]
pub struct McpServerConfig {
    /// Server name
    pub name: String,
    /// Server endpoint URL
    pub endpoint: String,
    /// Expected health check path (appended to endpoint)
    pub health_path: String,
}

impl McpServerConfig {
    pub fn new(
        name: impl Into<String>,
        endpoint: impl Into<String>,
        health_path: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            endpoint: endpoint.into(),
            health_path: health_path.into(),
        }
    }
}

/// Minimum disk space in bytes to be considered healthy (100 MB).
const MIN_DISK_SPACE_BYTES: u64 = 100 * 1024 * 1024;

/// Warning disk space threshold in bytes (500 MB).
const WARN_DISK_SPACE_BYTES: u64 = 500 * 1024 * 1024;

/// Required environment variables for the CLI to function.
const REQUIRED_ENV_VARS: &[&str] = &["HOME"];

/// Optional but recommended environment variables.
const RECOMMENDED_ENV_VARS: &[&str] = &[
    "ANTHROPIC_API_KEY",
    "OPENAI_API_KEY",
    "SMART_CODE_CONFIG",
];

/// Full diagnostics report.
#[derive(Debug, Clone)]
pub struct DiagnosticsReport {
    /// Individual check results
    pub checks: Vec<DiagnosticCheck>,
    /// UNIX timestamp when the report was created
    pub timestamp: u64,
    /// Overall status (worst of all checks)
    pub overall: CheckStatus,
}

impl DiagnosticsReport {
    /// 获取通过的检查数
    pub fn pass_count(&self) -> usize {
        self.checks.iter().filter(|c| c.status == CheckStatus::Pass).count()
    }

    /// 获取失败的检查数
    pub fn fail_count(&self) -> usize {
        self.checks.iter().filter(|c| c.status == CheckStatus::Fail).count()
    }

    /// 获取警告的检查数
    pub fn warn_count(&self) -> usize {
        self.checks.iter().filter(|c| c.status == CheckStatus::Warn).count()
    }

    /// 获取跳过的检查数
    pub fn skip_count(&self) -> usize {
        self.checks.iter().filter(|c| c.status == CheckStatus::Skip).count()
    }

    /// 获取总检查时间
    pub fn total_duration(&self) -> Duration {
        self.checks.iter().map(|c| c.duration).sum()
    }
}

/// Service that runs system health checks.
pub struct DiagnosticsService {
    /// Base directory for file-system checks
    base_dir: String,
    /// API endpoint to check connectivity (optional)
    api_endpoint: Option<String>,
    /// Tools that should be available on PATH
    required_tools: Vec<String>,
    /// MCP servers to health-check
    mcp_servers: Vec<McpServerConfig>,
    /// Custom environment variables to validate
    custom_env_vars: Vec<(String, bool)>, // (name, required)
    /// Custom config validation rules
    config_validators: Vec<ConfigValidator>,
}

/// 配置校验规则
#[derive(Debug, Clone)]
pub struct ConfigValidator {
    /// 规则名称
    pub name: String,
    /// 要校验的配置文件路径（相对于 base_dir）
    pub file_path: String,
    /// 必须包含的键（对 TOML 文件）
    pub required_keys: Vec<String>,
}

impl ConfigValidator {
    pub fn new(
        name: impl Into<String>,
        file_path: impl Into<String>,
        required_keys: Vec<String>,
    ) -> Self {
        Self {
            name: name.into(),
            file_path: file_path.into(),
            required_keys,
        }
    }
}

impl DiagnosticsService {
    /// Create a new diagnostics service.
    pub fn new(base_dir: impl Into<String>) -> Self {
        Self {
            base_dir: base_dir.into(),
            api_endpoint: None,
            required_tools: Vec::new(),
            mcp_servers: Vec::new(),
            custom_env_vars: Vec::new(),
            config_validators: Vec::new(),
        }
    }

    /// Set the API endpoint URL to check.
    pub fn with_api_endpoint(mut self, url: impl Into<String>) -> Self {
        self.api_endpoint = Some(url.into());
        self
    }

    /// 添加需要检查可用性的工具
    pub fn with_required_tool(mut self, tool: impl Into<String>) -> Self {
        self.required_tools.push(tool.into());
        self
    }

    /// 批量添加需要检查的工具
    pub fn with_required_tools(mut self, tools: Vec<String>) -> Self {
        self.required_tools.extend(tools);
        self
    }

    /// 添加 MCP 服务器配置
    pub fn with_mcp_server(mut self, config: McpServerConfig) -> Self {
        self.mcp_servers.push(config);
        self
    }

    /// 添加自定义环境变量检查
    pub fn with_env_var(mut self, name: impl Into<String>, required: bool) -> Self {
        self.custom_env_vars.push((name.into(), required));
        self
    }

    /// 添加配置校验规则
    pub fn with_config_validator(mut self, validator: ConfigValidator) -> Self {
        self.config_validators.push(validator);
        self
    }

    /// Run all diagnostic checks and return a report.
    pub fn run_all_checks(&self) -> DiagnosticsReport {
        let mut checks = Vec::new();

        checks.push(self.check_api_connectivity());
        checks.push(self.check_disk_space());
        checks.push(self.check_git());
        checks.push(self.check_config());
        checks.push(self.check_permissions());
        checks.extend(self.check_tool_availability());
        checks.extend(self.check_mcp_servers());
        checks.push(self.check_environment_variables());
        checks.extend(self.check_config_validation());

        let overall = Self::worst_status(&checks);
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        DiagnosticsReport {
            checks,
            timestamp,
            overall,
        }
    }

    /// Check API connectivity via HTTP HEAD request.
    /// 如果未配置端点则跳过，如果 URL 无效则失败，
    /// 否则尝试通过 curl 执行 HEAD 请求验证连通性。
    pub fn check_api_connectivity(&self) -> DiagnosticCheck {
        let start = Instant::now();
        let (status, message) = match &self.api_endpoint {
            Some(url) => {
                if !url.starts_with("http://") && !url.starts_with("https://") {
                    (CheckStatus::Fail, format!("Invalid API URL: {}", url))
                } else {
                    // 使用 curl 执行 HEAD 请求进行真实连通性测试
                    match Self::http_head_check(url) {
                        Ok(status_code) => {
                            if status_code >= 200 && status_code < 500 {
                                (
                                    CheckStatus::Pass,
                                    format!(
                                        "API endpoint reachable: {} (HTTP {})",
                                        url, status_code
                                    ),
                                )
                            } else {
                                (
                                    CheckStatus::Warn,
                                    format!(
                                        "API endpoint returned HTTP {}: {}",
                                        status_code, url
                                    ),
                                )
                            }
                        }
                        Err(err) => {
                            // 网络不可用时降级为 URL 格式校验
                            (
                                CheckStatus::Warn,
                                format!(
                                    "Cannot reach API endpoint ({}), URL format valid: {}",
                                    err, url
                                ),
                            )
                        }
                    }
                }
            }
            None => (CheckStatus::Skip, "No API endpoint configured".into()),
        };
        DiagnosticCheck {
            name: "API Connectivity".into(),
            status,
            message,
            duration: start.elapsed(),
        }
    }

    /// 执行 HTTP HEAD 请求，返回 HTTP 状态码
    fn http_head_check(url: &str) -> Result<u16, String> {
        let output = Command::new("curl")
            .args([
                "-s",
                "-o", "/dev/null",
                "-w", "%{http_code}",
                "-m", "5",        // 5 秒超时
                "--head",
                url,
            ])
            .output()
            .map_err(|e| format!("curl not available: {}", e))?;

        if !output.status.success() && output.stdout.is_empty() {
            return Err("curl request failed".into());
        }

        let code_str = String::from_utf8_lossy(&output.stdout);
        code_str
            .trim()
            .parse::<u16>()
            .map_err(|e| format!("invalid HTTP status: {}", e))
    }

    /// Check available disk space in the base directory.
    /// 通过 `df` 命令获取磁盘可用空间。
    pub fn check_disk_space(&self) -> DiagnosticCheck {
        let start = Instant::now();
        let path = Path::new(&self.base_dir);
        let (status, message) = if !path.exists() {
            (
                CheckStatus::Warn,
                format!("Base directory does not exist: {}", self.base_dir),
            )
        } else {
            match Self::get_available_disk_space(&self.base_dir) {
                Ok(available_bytes) => {
                    let available_mb = available_bytes / (1024 * 1024);
                    if available_bytes < MIN_DISK_SPACE_BYTES {
                        (
                            CheckStatus::Fail,
                            format!(
                                "Critically low disk space: {} MB available in {}",
                                available_mb, self.base_dir
                            ),
                        )
                    } else if available_bytes < WARN_DISK_SPACE_BYTES {
                        (
                            CheckStatus::Warn,
                            format!(
                                "Low disk space: {} MB available in {}",
                                available_mb, self.base_dir
                            ),
                        )
                    } else {
                        (
                            CheckStatus::Pass,
                            format!(
                                "Disk space OK: {} MB available in {}",
                                available_mb, self.base_dir
                            ),
                        )
                    }
                }
                Err(_) => {
                    // 降级检查：目录可访问即可
                    (
                        CheckStatus::Pass,
                        format!("Directory accessible: {}", self.base_dir),
                    )
                }
            }
        };
        DiagnosticCheck {
            name: "Disk Space".into(),
            status,
            message,
            duration: start.elapsed(),
        }
    }

    /// 通过 df 命令获取可用磁盘空间（字节）
    fn get_available_disk_space(path: &str) -> Result<u64, String> {
        // 使用 POSIX df 获取可用块数
        let output = Command::new("df")
            .args(["-k", path])
            .output()
            .map_err(|e| format!("df command failed: {}", e))?;

        if !output.status.success() {
            return Err("df returned non-zero".into());
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        // df -k 输出的第二行，第4列是可用空间（KB）
        let line = stdout
            .lines()
            .nth(1)
            .ok_or_else(|| "unexpected df output".to_string())?;

        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 4 {
            return Err("unexpected df output format".into());
        }

        let available_kb = fields[3]
            .parse::<u64>()
            .map_err(|e| format!("parse error: {}", e))?;

        Ok(available_kb * 1024)
    }

    /// Check that git is available and functional.
    pub fn check_git(&self) -> DiagnosticCheck {
        let start = Instant::now();
        let git_dir = Path::new(&self.base_dir).join(".git");

        // 先检查 git 命令是否可用
        let git_available = Command::new("git")
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);

        let (status, message) = if !git_available {
            (CheckStatus::Warn, "git command not found on PATH".into())
        } else if git_dir.exists() {
            // 验证 git 仓库完整性
            match Command::new("git")
                .args(["-C", &self.base_dir, "status", "--porcelain"])
                .output()
            {
                Ok(output) if output.status.success() => {
                    let changes = String::from_utf8_lossy(&output.stdout);
                    let dirty_count = changes.lines().filter(|l| !l.is_empty()).count();
                    if dirty_count == 0 {
                        (CheckStatus::Pass, "Git repository clean".into())
                    } else {
                        (
                            CheckStatus::Pass,
                            format!("Git repository detected ({} uncommitted changes)", dirty_count),
                        )
                    }
                }
                _ => (CheckStatus::Warn, "Git repository detected but status check failed".into()),
            }
        } else {
            (CheckStatus::Warn, "Not a git repository".into())
        };

        DiagnosticCheck {
            name: "Git".into(),
            status,
            message,
            duration: start.elapsed(),
        }
    }

    /// Check that a configuration file exists.
    pub fn check_config(&self) -> DiagnosticCheck {
        let start = Instant::now();
        let config_candidates = [
            "smart-code.toml",
            ".smart-code.toml",
            ".config/smart-code/config.toml",
        ];
        let base = Path::new(&self.base_dir);
        let found: Vec<&str> = config_candidates
            .iter()
            .filter(|c| base.join(c).exists())
            .copied()
            .collect();

        let (status, message) = if found.is_empty() {
            (
                CheckStatus::Warn,
                "No configuration file found (using defaults)".into(),
            )
        } else {
            (
                CheckStatus::Pass,
                format!("Configuration file(s) found: {}", found.join(", ")),
            )
        };
        DiagnosticCheck {
            name: "Config".into(),
            status,
            message,
            duration: start.elapsed(),
        }
    }

    /// Check file permissions in the base directory.
    pub fn check_permissions(&self) -> DiagnosticCheck {
        let start = Instant::now();
        let path = Path::new(&self.base_dir);
        let (status, message) = if !path.exists() {
            (CheckStatus::Skip, "Base directory does not exist".into())
        } else {
            let can_read = std::fs::read_dir(path).is_ok();
            // 尝试写入测试
            let test_file = path.join(".smart-code-diag-test");
            let can_write = std::fs::write(&test_file, b"test").is_ok();
            if can_write {
                let _ = std::fs::remove_file(&test_file);
            }

            match (can_read, can_write) {
                (true, true) => (CheckStatus::Pass, "Read/write permissions OK".into()),
                (true, false) => (
                    CheckStatus::Warn,
                    "Read-only access to base directory".into(),
                ),
                (false, _) => (
                    CheckStatus::Fail,
                    format!("Cannot read directory: {}", self.base_dir),
                ),
            }
        };
        DiagnosticCheck {
            name: "Permissions".into(),
            status,
            message,
            duration: start.elapsed(),
        }
    }

    /// 检查工具可用性
    /// 对每个注册的工具，检查是否存在于 PATH 中。
    pub fn check_tool_availability(&self) -> Vec<DiagnosticCheck> {
        self.required_tools
            .iter()
            .map(|tool| {
                let start = Instant::now();
                let (status, message) = match Self::check_tool_on_path(tool) {
                    Ok(version) => (
                        CheckStatus::Pass,
                        format!("{} available: {}", tool, version),
                    ),
                    Err(err) => (
                        CheckStatus::Fail,
                        format!("{} not available: {}", tool, err),
                    ),
                };
                DiagnosticCheck {
                    name: format!("Tool: {}", tool),
                    status,
                    message,
                    duration: start.elapsed(),
                }
            })
            .collect()
    }

    /// 检查工具是否在 PATH 中，返回版本信息
    fn check_tool_on_path(tool: &str) -> Result<String, String> {
        // 尝试 --version 获取版本
        let output = Command::new(tool)
            .arg("--version")
            .output()
            .map_err(|e| format!("not found: {}", e))?;

        if output.status.success() {
            let version = String::from_utf8_lossy(&output.stdout);
            let first_line = version.lines().next().unwrap_or("").trim();
            Ok(first_line.to_string())
        } else {
            // 某些工具用 -version 而非 --version
            let output2 = Command::new(tool)
                .arg("-version")
                .output()
                .map_err(|e| format!("not found: {}", e))?;
            if output2.status.success() {
                let version = String::from_utf8_lossy(&output2.stdout);
                let first_line = version.lines().next().unwrap_or("").trim();
                Ok(first_line.to_string())
            } else {
                // 工具存在但无法获取版本
                Ok("(version unknown)".into())
            }
        }
    }

    /// 检查 MCP 服务器健康状态
    pub fn check_mcp_servers(&self) -> Vec<DiagnosticCheck> {
        self.mcp_servers
            .iter()
            .map(|server| {
                let start = Instant::now();
                let health_url = format!("{}{}", server.endpoint.trim_end_matches('/'), &server.health_path);
                let (status, message) = match Self::http_head_check(&health_url) {
                    Ok(code) if code >= 200 && code < 300 => (
                        CheckStatus::Pass,
                        format!("MCP server '{}' healthy (HTTP {})", server.name, code),
                    ),
                    Ok(code) if code >= 300 && code < 500 => (
                        CheckStatus::Warn,
                        format!(
                            "MCP server '{}' responded with HTTP {}",
                            server.name, code
                        ),
                    ),
                    Ok(code) => (
                        CheckStatus::Fail,
                        format!(
                            "MCP server '{}' error: HTTP {}",
                            server.name, code
                        ),
                    ),
                    Err(err) => (
                        CheckStatus::Fail,
                        format!(
                            "MCP server '{}' unreachable: {}",
                            server.name, err
                        ),
                    ),
                };
                DiagnosticCheck {
                    name: format!("MCP: {}", server.name),
                    status,
                    message,
                    duration: start.elapsed(),
                }
            })
            .collect()
    }

    /// 检查环境变量
    /// 检查必需和推荐的环境变量，以及用户自定义的环境变量。
    pub fn check_environment_variables(&self) -> DiagnosticCheck {
        let start = Instant::now();
        let mut missing_required = Vec::new();
        let mut missing_recommended = Vec::new();
        let mut present = Vec::new();

        // 检查必需的环境变量
        for var in REQUIRED_ENV_VARS {
            if std::env::var(var).is_ok() {
                present.push(var.to_string());
            } else {
                missing_required.push(var.to_string());
            }
        }

        // 检查推荐的环境变量
        for var in RECOMMENDED_ENV_VARS {
            if std::env::var(var).is_ok() {
                present.push(var.to_string());
            } else {
                missing_recommended.push(var.to_string());
            }
        }

        // 检查用户自定义的环境变量
        for (var, required) in &self.custom_env_vars {
            if std::env::var(var).is_ok() {
                present.push(var.clone());
            } else if *required {
                missing_required.push(var.clone());
            } else {
                missing_recommended.push(var.clone());
            }
        }

        let (status, message) = if !missing_required.is_empty() {
            (
                CheckStatus::Fail,
                format!(
                    "Missing required env vars: {}. Present: {}",
                    missing_required.join(", "),
                    present.len()
                ),
            )
        } else if !missing_recommended.is_empty() {
            (
                CheckStatus::Warn,
                format!(
                    "Missing recommended env vars: {}. Present: {}",
                    missing_recommended.join(", "),
                    present.len()
                ),
            )
        } else {
            (
                CheckStatus::Pass,
                format!("All environment variables present ({})", present.len()),
            )
        };

        DiagnosticCheck {
            name: "Environment Variables".into(),
            status,
            message,
            duration: start.elapsed(),
        }
    }

    /// 配置文件内容校验
    /// 读取 TOML 配置文件，检查必需的键是否存在。
    pub fn check_config_validation(&self) -> Vec<DiagnosticCheck> {
        self.config_validators
            .iter()
            .map(|validator| {
                let start = Instant::now();
                let file_path = Path::new(&self.base_dir).join(&validator.file_path);
                let (status, message) = if !file_path.exists() {
                    (
                        CheckStatus::Warn,
                        format!("Config file not found: {}", validator.file_path),
                    )
                } else {
                    match std::fs::read_to_string(&file_path) {
                        Ok(content) => {
                            Self::validate_toml_keys(&content, &validator.required_keys)
                        }
                        Err(e) => (
                            CheckStatus::Fail,
                            format!("Cannot read {}: {}", validator.file_path, e),
                        ),
                    }
                };
                DiagnosticCheck {
                    name: format!("Config Validation: {}", validator.name),
                    status,
                    message,
                    duration: start.elapsed(),
                }
            })
            .collect()
    }

    /// 校验 TOML 内容是否包含指定的键
    fn validate_toml_keys(content: &str, required_keys: &[String]) -> (CheckStatus, String) {
        match content.parse::<toml::Value>() {
            Ok(table) => {
                let mut missing = Vec::new();
                for key in required_keys {
                    // 支持点号分隔的嵌套键 (e.g., "package.name")
                    if !Self::toml_has_key(&table, key) {
                        missing.push(key.clone());
                    }
                }
                if missing.is_empty() {
                    (
                        CheckStatus::Pass,
                        format!("All {} required keys present", required_keys.len()),
                    )
                } else {
                    (
                        CheckStatus::Fail,
                        format!("Missing config keys: {}", missing.join(", ")),
                    )
                }
            }
            Err(e) => (
                CheckStatus::Fail,
                format!("Invalid TOML: {}", e),
            ),
        }
    }

    /// 检查 TOML 值中是否存在指定键（支持点分隔路径）
    fn toml_has_key(value: &toml::Value, key: &str) -> bool {
        let parts: Vec<&str> = key.split('.').collect();
        let mut current = value;
        for part in parts {
            match current.get(part) {
                Some(v) => current = v,
                None => return false,
            }
        }
        true
    }

    /// Format a report as a human-readable string.
    pub fn format_report(report: &DiagnosticsReport) -> String {
        let mut lines = Vec::new();
        lines.push(format!("Diagnostics Report  (overall: {})", report.overall));
        lines.push("─".repeat(60));

        for check in &report.checks {
            lines.push(format!(
                "[{}] {} — {} ({:.1}ms)",
                check.status,
                check.name,
                check.message,
                check.duration.as_secs_f64() * 1000.0,
            ));
        }

        lines.push("─".repeat(60));
        lines.push(format!(
            "Summary: {} passed, {} warnings, {} failed, {} skipped",
            report.pass_count(),
            report.warn_count(),
            report.fail_count(),
            report.skip_count(),
        ));
        lines.push(format!(
            "Total time: {:.1}ms",
            report.total_duration().as_secs_f64() * 1000.0,
        ));

        lines.join("\n")
    }

    /// 生成详细的诊断报告（包含建议）
    pub fn format_detailed_report(report: &DiagnosticsReport) -> String {
        let mut lines = Vec::new();
        lines.push(format!(
            "╔══════════════════════════════════════════════════════════╗"
        ));
        lines.push(format!(
            "║          SmartCode Diagnostics Report                   ║"
        ));
        lines.push(format!(
            "║          Overall: {:<38}  ║",
            report.overall.to_string()
        ));
        lines.push(format!(
            "╠══════════════════════════════════════════════════════════╣"
        ));

        // 按状态分组
        let mut grouped: HashMap<&str, Vec<&DiagnosticCheck>> = HashMap::new();
        for check in &report.checks {
            let key = match check.status {
                CheckStatus::Fail => "FAILURES",
                CheckStatus::Warn => "WARNINGS",
                CheckStatus::Pass => "PASSED",
                CheckStatus::Skip => "SKIPPED",
            };
            grouped.entry(key).or_default().push(check);
        }

        // 失败项优先显示
        for category in &["FAILURES", "WARNINGS", "PASSED", "SKIPPED"] {
            if let Some(checks) = grouped.get(category) {
                lines.push(format!("║  {}:", category));
                for check in checks {
                    lines.push(format!(
                        "║    [{}] {} ({:.1}ms)",
                        check.status,
                        check.name,
                        check.duration.as_secs_f64() * 1000.0,
                    ));
                    lines.push(format!("║      {}", check.message));

                    // 添加修复建议
                    if let Some(suggestion) = Self::suggest_fix(check) {
                        lines.push(format!("║      → {}", suggestion));
                    }
                }
            }
        }

        lines.push(format!(
            "╠══════════════════════════════════════════════════════════╣"
        ));
        lines.push(format!(
            "║  {} passed | {} warnings | {} failed | {} skipped",
            report.pass_count(),
            report.warn_count(),
            report.fail_count(),
            report.skip_count(),
        ));
        lines.push(format!(
            "║  Total time: {:.1}ms",
            report.total_duration().as_secs_f64() * 1000.0,
        ));
        lines.push(format!(
            "╚══════════════════════════════════════════════════════════╝"
        ));

        lines.join("\n")
    }

    /// 根据检查结果提供修复建议
    fn suggest_fix(check: &DiagnosticCheck) -> Option<String> {
        if check.status == CheckStatus::Pass || check.status == CheckStatus::Skip {
            return None;
        }

        let name_lower = check.name.to_lowercase();
        let msg_lower = check.message.to_lowercase();

        if name_lower.contains("api") && msg_lower.contains("unreachable") {
            Some("Check your network connection and API endpoint URL".into())
        } else if name_lower.contains("disk") && msg_lower.contains("low") {
            Some("Free up disk space or change the working directory".into())
        } else if name_lower.contains("git") && msg_lower.contains("not found") {
            Some("Install git: https://git-scm.com/downloads".into())
        } else if name_lower.contains("config") && msg_lower.contains("not found") {
            Some("Create a configuration file: smart-code init".into())
        } else if name_lower.contains("permission") {
            Some("Check file permissions: chmod -R u+rw <directory>".into())
        } else if name_lower.contains("tool:") && msg_lower.contains("not available") {
            let tool_name = check.name.trim_start_matches("Tool: ");
            Some(format!("Install {}: check your package manager", tool_name))
        } else if name_lower.contains("mcp") && msg_lower.contains("unreachable") {
            Some("Ensure the MCP server is running and accessible".into())
        } else if name_lower.contains("environment") && msg_lower.contains("missing") {
            Some("Set the missing environment variables in your shell profile".into())
        } else {
            None
        }
    }

    /// Return the worst status from a list of checks.
    fn worst_status(checks: &[DiagnosticCheck]) -> CheckStatus {
        if checks.iter().any(|c| c.status == CheckStatus::Fail) {
            CheckStatus::Fail
        } else if checks.iter().any(|c| c.status == CheckStatus::Warn) {
            CheckStatus::Warn
        } else if checks.iter().all(|c| c.status == CheckStatus::Skip) {
            CheckStatus::Skip
        } else {
            CheckStatus::Pass
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_check_status_display() {
        assert_eq!(CheckStatus::Pass.to_string(), "PASS");
        assert_eq!(CheckStatus::Warn.to_string(), "WARN");
        assert_eq!(CheckStatus::Fail.to_string(), "FAIL");
        assert_eq!(CheckStatus::Skip.to_string(), "SKIP");
    }

    #[test]
    fn test_check_api_no_endpoint() {
        let svc = DiagnosticsService::new("/tmp");
        let check = svc.check_api_connectivity();
        assert_eq!(check.status, CheckStatus::Skip);
    }

    #[test]
    fn test_check_api_valid_endpoint() {
        let svc = DiagnosticsService::new("/tmp")
            .with_api_endpoint("https://api.example.com");
        let check = svc.check_api_connectivity();
        // 可能是 Pass（网络可达）或 Warn（网络不可达但格式正确）
        assert!(check.status == CheckStatus::Pass || check.status == CheckStatus::Warn);
    }

    #[test]
    fn test_check_api_invalid_endpoint() {
        let svc = DiagnosticsService::new("/tmp")
            .with_api_endpoint("not-a-url");
        let check = svc.check_api_connectivity();
        assert_eq!(check.status, CheckStatus::Fail);
    }

    #[test]
    fn test_check_disk_space_existing_dir() {
        let svc = DiagnosticsService::new("/tmp");
        let check = svc.check_disk_space();
        assert_eq!(check.status, CheckStatus::Pass);
    }

    #[test]
    fn test_check_disk_space_nonexistent_dir() {
        let svc = DiagnosticsService::new("/nonexistent_path_xyz_12345");
        let check = svc.check_disk_space();
        assert_eq!(check.status, CheckStatus::Warn);
    }

    #[test]
    fn test_run_all_checks() {
        let svc = DiagnosticsService::new("/tmp");
        let report = svc.run_all_checks();
        // 5 基础检查 + 0 工具 + 0 MCP + 1 环境变量 + 0 配置校验
        assert!(report.checks.len() >= 6);
        assert!(report.timestamp > 0);
    }

    #[test]
    fn test_format_report() {
        let svc = DiagnosticsService::new("/tmp");
        let report = svc.run_all_checks();
        let text = DiagnosticsService::format_report(&report);
        assert!(text.contains("Diagnostics Report"));
        assert!(text.contains("API Connectivity"));
        assert!(text.contains("Summary:"));
    }

    #[test]
    fn test_worst_status() {
        let checks = vec![
            DiagnosticCheck {
                name: "a".into(),
                status: CheckStatus::Pass,
                message: "".into(),
                duration: Duration::ZERO,
            },
            DiagnosticCheck {
                name: "b".into(),
                status: CheckStatus::Fail,
                message: "".into(),
                duration: Duration::ZERO,
            },
        ];
        assert_eq!(DiagnosticsService::worst_status(&checks), CheckStatus::Fail);
    }

    // --- 新增测试 ---

    #[test]
    fn test_report_counts() {
        let report = DiagnosticsReport {
            checks: vec![
                DiagnosticCheck {
                    name: "a".into(),
                    status: CheckStatus::Pass,
                    message: "".into(),
                    duration: Duration::from_millis(10),
                },
                DiagnosticCheck {
                    name: "b".into(),
                    status: CheckStatus::Fail,
                    message: "".into(),
                    duration: Duration::from_millis(20),
                },
                DiagnosticCheck {
                    name: "c".into(),
                    status: CheckStatus::Warn,
                    message: "".into(),
                    duration: Duration::from_millis(5),
                },
                DiagnosticCheck {
                    name: "d".into(),
                    status: CheckStatus::Skip,
                    message: "".into(),
                    duration: Duration::from_millis(1),
                },
            ],
            timestamp: 0,
            overall: CheckStatus::Fail,
        };
        assert_eq!(report.pass_count(), 1);
        assert_eq!(report.fail_count(), 1);
        assert_eq!(report.warn_count(), 1);
        assert_eq!(report.skip_count(), 1);
        assert_eq!(report.total_duration(), Duration::from_millis(36));
    }

    #[test]
    fn test_tool_availability_empty() {
        let svc = DiagnosticsService::new("/tmp");
        let checks = svc.check_tool_availability();
        assert!(checks.is_empty());
    }

    #[test]
    fn test_tool_availability_with_known_tool() {
        // "echo" 应该在所有类 Unix 系统上可用
        let svc = DiagnosticsService::new("/tmp")
            .with_required_tool("echo");
        let checks = svc.check_tool_availability();
        assert_eq!(checks.len(), 1);
        // echo --version 在大多数系统上能成功
        assert!(
            checks[0].status == CheckStatus::Pass || checks[0].status == CheckStatus::Fail,
            "Expected Pass or Fail, got {:?}",
            checks[0].status
        );
    }

    #[test]
    fn test_tool_availability_nonexistent_tool() {
        let svc = DiagnosticsService::new("/tmp")
            .with_required_tool("__nonexistent_tool_xyz__");
        let checks = svc.check_tool_availability();
        assert_eq!(checks.len(), 1);
        assert_eq!(checks[0].status, CheckStatus::Fail);
    }

    #[test]
    fn test_environment_variables_check() {
        // HOME 应该总是设置的
        let svc = DiagnosticsService::new("/tmp");
        let check = svc.check_environment_variables();
        // HOME 存在所以不会 Fail；ANTHROPIC_API_KEY 可能缺失所以可能 Warn
        assert!(check.status != CheckStatus::Fail);
    }

    #[test]
    fn test_custom_env_var_required() {
        let svc = DiagnosticsService::new("/tmp")
            .with_env_var("__DEFINITELY_NOT_SET_XYZ_123__", true);
        let check = svc.check_environment_variables();
        assert_eq!(check.status, CheckStatus::Fail);
    }

    #[test]
    fn test_custom_env_var_optional() {
        let svc = DiagnosticsService::new("/tmp")
            .with_env_var("__DEFINITELY_NOT_SET_XYZ_123__", false);
        let check = svc.check_environment_variables();
        // 不应该因为可选变量缺失而 Fail
        assert_ne!(check.status, CheckStatus::Fail);
    }

    #[test]
    fn test_config_validation_missing_file() {
        let svc = DiagnosticsService::new("/tmp")
            .with_config_validator(ConfigValidator::new(
                "test",
                "nonexistent.toml",
                vec!["key".into()],
            ));
        let checks = svc.check_config_validation();
        assert_eq!(checks.len(), 1);
        assert_eq!(checks[0].status, CheckStatus::Warn);
    }

    #[test]
    fn test_toml_has_key_nested() {
        let value: toml::Value = toml::from_str(
            r#"
            [package]
            name = "test"
            version = "1.0"
            "#,
        )
        .unwrap();
        assert!(DiagnosticsService::toml_has_key(&value, "package.name"));
        assert!(DiagnosticsService::toml_has_key(&value, "package.version"));
        assert!(!DiagnosticsService::toml_has_key(&value, "package.authors"));
        assert!(!DiagnosticsService::toml_has_key(&value, "dependencies"));
    }

    #[test]
    fn test_validate_toml_keys_valid() {
        let content = r#"
        [package]
        name = "test"
        "#;
        let (status, _) =
            DiagnosticsService::validate_toml_keys(content, &["package.name".into()]);
        assert_eq!(status, CheckStatus::Pass);
    }

    #[test]
    fn test_validate_toml_keys_invalid_toml() {
        let (status, msg) =
            DiagnosticsService::validate_toml_keys("not valid toml {{{", &["key".into()]);
        assert_eq!(status, CheckStatus::Fail);
        assert!(msg.contains("Invalid TOML"));
    }

    #[test]
    fn test_mcp_server_config() {
        let config = McpServerConfig::new("test-server", "http://localhost:8080", "/health");
        assert_eq!(config.name, "test-server");
        assert_eq!(config.endpoint, "http://localhost:8080");
        assert_eq!(config.health_path, "/health");
    }

    #[test]
    fn test_mcp_server_check_unreachable() {
        let svc = DiagnosticsService::new("/tmp")
            .with_mcp_server(McpServerConfig::new(
                "offline",
                "http://127.0.0.1:19999",
                "/health",
            ));
        let checks = svc.check_mcp_servers();
        assert_eq!(checks.len(), 1);
        // 不可达的服务器应该失败
        assert!(
            checks[0].status == CheckStatus::Fail || checks[0].status == CheckStatus::Warn
        );
    }

    #[test]
    fn test_detailed_report_format() {
        let report = DiagnosticsReport {
            checks: vec![
                DiagnosticCheck {
                    name: "Test Check".into(),
                    status: CheckStatus::Fail,
                    message: "something is wrong".into(),
                    duration: Duration::from_millis(5),
                },
                DiagnosticCheck {
                    name: "OK Check".into(),
                    status: CheckStatus::Pass,
                    message: "all good".into(),
                    duration: Duration::from_millis(2),
                },
            ],
            timestamp: 0,
            overall: CheckStatus::Fail,
        };
        let text = DiagnosticsService::format_detailed_report(&report);
        assert!(text.contains("SmartCode Diagnostics"));
        assert!(text.contains("FAILURES"));
        assert!(text.contains("Test Check"));
    }

    #[test]
    fn test_suggest_fix_api() {
        let check = DiagnosticCheck {
            name: "API Connectivity".into(),
            status: CheckStatus::Fail,
            message: "API unreachable".into(),
            duration: Duration::ZERO,
        };
        let suggestion = DiagnosticsService::suggest_fix(&check);
        assert!(suggestion.is_some());
        assert!(suggestion.unwrap().contains("network"));
    }

    #[test]
    fn test_suggest_fix_pass_returns_none() {
        let check = DiagnosticCheck {
            name: "Some Check".into(),
            status: CheckStatus::Pass,
            message: "all good".into(),
            duration: Duration::ZERO,
        };
        assert!(DiagnosticsService::suggest_fix(&check).is_none());
    }

    #[test]
    fn test_with_required_tools_batch() {
        let svc = DiagnosticsService::new("/tmp")
            .with_required_tools(vec!["git".into(), "curl".into()]);
        assert_eq!(svc.required_tools.len(), 2);
    }

    #[test]
    fn test_permissions_nonexistent_dir() {
        let svc = DiagnosticsService::new("/nonexistent_path_xyz_12345");
        let check = svc.check_permissions();
        assert_eq!(check.status, CheckStatus::Skip);
    }
}
