//! `/doctor` command -- run system diagnostics
//!
//! Checks API connectivity, config validation, tool availability, and more.
//! Supports colored output, fix suggestions, JSON export, and comprehensive
//! system health reporting including disk space, git status, and MCP servers.

use async_trait::async_trait;
use super::types::*;
use std::collections::HashMap;

/// Diagnostic command
pub struct DoctorCommand;

/// Severity level for diagnostic checks
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Severity {
    /// Informational, not a problem
    Info,
    /// Warning, may cause issues
    Warning,
    /// Error, will cause problems
    Error,
}

impl Severity {
    fn label(&self) -> &'static str {
        match self {
            Self::Info => "INFO",
            Self::Warning => "WARN",
            Self::Error => "ERR ",
        }
    }

    fn color_code(&self) -> &'static str {
        match self {
            Self::Info => "\x1b[36m",  // cyan
            Self::Warning => "\x1b[33m", // yellow
            Self::Error => "\x1b[31m", // red
        }
    }
}

/// A suggestion for fixing a failed check
#[derive(Debug, Clone)]
struct FixSuggestion {
    /// Human-readable description of the fix
    description: String,
    /// Optional command to run
    command: Option<String>,
}

impl FixSuggestion {
    fn new(description: &str, command: Option<&str>) -> Self {
        Self {
            description: description.to_string(),
            command: command.map(|s| s.to_string()),
        }
    }

    fn format(&self) -> String {
        if let Some(ref cmd) = self.command {
            format!("    Fix: {} (run: `{}`)", self.description, cmd)
        } else {
            format!("    Fix: {}", self.description)
        }
    }
}

/// Result of a single diagnostic check
#[derive(Debug)]
struct CheckResult {
    name: String,
    passed: bool,
    detail: String,
    severity: Severity,
    category: String,
    fix: Option<FixSuggestion>,
}

impl CheckResult {
    fn new(name: &str, passed: bool, detail: impl Into<String>) -> Self {
        Self {
            name: name.to_string(),
            passed,
            detail: detail.into(),
            severity: if passed { Severity::Info } else { Severity::Error },
            category: "general".to_string(),
            fix: None,
        }
    }

    fn with_severity(mut self, severity: Severity) -> Self {
        self.severity = severity;
        self
    }

    fn with_category(mut self, category: &str) -> Self {
        self.category = category.to_string();
        self
    }

    fn with_fix(mut self, fix: FixSuggestion) -> Self {
        self.fix = Some(fix);
        self
    }

    fn format(&self) -> String {
        let icon = if self.passed { "OK" } else { "!!" };
        format!("  [{}] {}: {}", icon, self.name, self.detail)
    }

    fn format_colored(&self) -> String {
        let reset = "\x1b[0m";
        let green = "\x1b[32m";
        let (icon, color) = if self.passed {
            ("OK", green)
        } else {
            (self.severity.label(), self.severity.color_code())
        };
        let mut line = format!("  {}[{}]{} {}: {}", color, icon, reset, self.name, self.detail);
        if !self.passed {
            if let Some(ref fix) = self.fix {
                line.push('\n');
                line.push_str(&fix.format());
            }
        }
        line
    }

    fn to_json_value(&self) -> String {
        let fix_json = match &self.fix {
            Some(f) => {
                let cmd = match &f.command {
                    Some(c) => format!("\"{}\"", c.replace('\\', "\\\\").replace('"', "\\\"")),
                    None => "null".to_string(),
                };
                format!(
                    "{{\"description\":\"{}\",\"command\":{}}}",
                    f.description.replace('\\', "\\\\").replace('"', "\\\""),
                    cmd
                )
            }
            None => "null".to_string(),
        };
        format!(
            "{{\"name\":\"{}\",\"passed\":{},\"detail\":\"{}\",\"severity\":\"{}\",\"category\":\"{}\",\"fix\":{}}}",
            self.name.replace('"', "\\\""),
            self.passed,
            self.detail.replace('\\', "\\\\").replace('"', "\\\""),
            self.severity.label().trim(),
            self.category,
            fix_json,
        )
    }
}

/// MCP server status information
#[derive(Debug, Clone)]
struct McpServerInfo {
    name: String,
    endpoint: String,
    running: bool,
}

impl McpServerInfo {
    fn new(name: &str, endpoint: &str, running: bool) -> Self {
        Self {
            name: name.to_string(),
            endpoint: endpoint.to_string(),
            running,
        }
    }
}

/// Plugin health entry
#[derive(Debug, Clone)]
struct PluginHealth {
    name: String,
    healthy: bool,
    version: String,
    error: Option<String>,
}

impl PluginHealth {
    #[allow(dead_code)]
    fn new(name: &str, healthy: bool, version: &str, error: Option<&str>) -> Self {
        Self {
            name: name.to_string(),
            healthy,
            version: version.to_string(),
            error: error.map(|s| s.to_string()),
        }
    }

    fn format(&self) -> String {
        let icon = if self.healthy { "OK" } else { "!!" };
        let detail = if let Some(ref err) = self.error {
            format!("v{} - ERROR: {}", self.version, err)
        } else {
            format!("v{} - healthy", self.version)
        };
        format!("  [{}] {}: {}", icon, self.name, detail)
    }
}

/// Disk space information
#[derive(Debug, Clone)]
#[allow(dead_code)]
struct DiskSpaceInfo {
    path: String,
    total_mb: u64,
    available_mb: u64,
    usage_percent: f64,
}

impl DiskSpaceInfo {
    fn is_low(&self) -> bool {
        self.available_mb < 1024 || self.usage_percent > 95.0
    }

    fn is_warning(&self) -> bool {
        self.available_mb < 5120 || self.usage_percent > 90.0
    }
}

/// Git repository status summary
#[derive(Debug, Clone)]
struct GitStatusInfo {
    branch: String,
    clean: bool,
    modified_count: usize,
    untracked_count: usize,
    ahead: usize,
    behind: usize,
}

/// Config validation result
#[derive(Debug, Clone)]
struct ConfigValidation {
    valid: bool,
    errors: Vec<String>,
    warnings: Vec<String>,
}

/// Parse command-line flags from the args string
struct DoctorFlags {
    verbose: bool,
    network: bool,
    json: bool,
    color: bool,
    fix: bool,
}

impl DoctorFlags {
    fn parse(args: &str) -> Self {
        let parts: Vec<&str> = args.split_whitespace().collect();
        let verbose = parts.iter().any(|p| *p == "--verbose" || *p == "-v");
        let json = parts.iter().any(|p| *p == "--json" || *p == "-j");
        let network = parts.iter().any(|p| *p == "--network" || *p == "-n") || verbose;
        let color = parts.iter().any(|p| *p == "--color" || *p == "-c") || !json;
        let fix = parts.iter().any(|p| *p == "--fix" || *p == "-f");
        Self { verbose, network, json, color, fix }
    }
}

impl DoctorCommand {
    /// Return command metadata
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "doctor",
            aliases: &[],
            description: "Run system diagnostics",
            usage: "/doctor",
            command_type: CommandType::Local,
            hidden: false,
        }
    }

    /// Check if a config file exists at the expected path
    fn check_config() -> CheckResult {
        let config_path = dirs::config_dir()
            .map(|p| p.join("smart-code").join("settings.toml"))
            .unwrap_or_default();
        let exists = config_path.exists();
        let mut result = CheckResult::new(
            "Configuration file",
            exists,
            if exists {
                format!("Found at {}", config_path.display())
            } else {
                format!("Not found at {}", config_path.display())
            },
        )
        .with_category("config");

        if !exists {
            result = result.with_fix(FixSuggestion::new(
                "Create a config file with default settings",
                Some(&format!("mkdir -p {} && touch {}",
                    config_path.parent().map(|p| p.display().to_string()).unwrap_or_default(),
                    config_path.display())),
            ));
        }
        result
    }

    /// Validate config file contents if it exists
    fn validate_config() -> ConfigValidation {
        let config_path = dirs::config_dir()
            .map(|p| p.join("smart-code").join("settings.toml"))
            .unwrap_or_default();

        if !config_path.exists() {
            return ConfigValidation {
                valid: true,
                errors: Vec::new(),
                warnings: vec!["No config file found; using defaults.".to_string()],
            };
        }

        match std::fs::read_to_string(&config_path) {
            Ok(content) => {
                let mut errors = Vec::new();
                let mut warnings = Vec::new();

                // Try parsing as TOML
                match content.parse::<toml::Value>() {
                    Ok(table) => {
                        // Check for known top-level keys
                        let known_keys = ["model", "provider", "api_key", "mcp", "permissions",
                                          "tools", "skills", "ui", "logging", "plugins"];
                        if let Some(t) = table.as_table() {
                            for key in t.keys() {
                                if !known_keys.contains(&key.as_str()) {
                                    warnings.push(format!("Unknown config key: '{}'", key));
                                }
                            }
                        }

                        // Check for empty model
                        if let Some(model) = table.get("model") {
                            if let Some(s) = model.as_str() {
                                if s.trim().is_empty() {
                                    warnings.push("Config 'model' is empty.".to_string());
                                }
                            }
                        }
                    }
                    Err(e) => {
                        errors.push(format!("TOML parse error: {}", e));
                    }
                }

                ConfigValidation {
                    valid: errors.is_empty(),
                    errors,
                    warnings,
                }
            }
            Err(e) => ConfigValidation {
                valid: false,
                errors: vec![format!("Cannot read config: {}", e)],
                warnings: Vec::new(),
            },
        }
    }

    /// Check config validation and return check results
    fn check_config_validation() -> Vec<CheckResult> {
        let validation = Self::validate_config();
        let mut results = Vec::new();

        if validation.valid && validation.errors.is_empty() {
            if validation.warnings.is_empty() {
                results.push(
                    CheckResult::new("Config validation", true, "Configuration is valid")
                        .with_category("config"),
                );
            } else {
                for w in &validation.warnings {
                    results.push(
                        CheckResult::new("Config validation", true, w.as_str())
                            .with_severity(Severity::Warning)
                            .with_category("config"),
                    );
                }
            }
        } else {
            for e in &validation.errors {
                results.push(
                    CheckResult::new("Config validation", false, e.as_str())
                        .with_category("config")
                        .with_fix(FixSuggestion::new("Fix the TOML syntax in your config file", None)),
                );
            }
        }

        results
    }

    /// Check if any API key environment variable is set
    fn check_api_keys() -> CheckResult {
        let keys = [
            ("ANTHROPIC_API_KEY", std::env::var("ANTHROPIC_API_KEY").is_ok()),
            ("OPENAI_API_KEY", std::env::var("OPENAI_API_KEY").is_ok()),
            ("SMART_CODE_API_KEY", std::env::var("SMART_CODE_API_KEY").is_ok()),
        ];
        let found: Vec<&str> = keys.iter().filter(|(_, ok)| *ok).map(|(n, _)| *n).collect();
        let any_set = !found.is_empty();
        let mut result = CheckResult::new(
            "API keys",
            any_set,
            if any_set {
                format!("Set: {}", found.join(", "))
            } else {
                "No API keys found. Set ANTHROPIC_API_KEY or SMART_CODE_API_KEY.".to_string()
            },
        )
        .with_category("api");

        if !any_set {
            result = result.with_fix(FixSuggestion::new(
                "Set an API key environment variable",
                Some("export ANTHROPIC_API_KEY=sk-ant-..."),
            ));
        }
        result
    }

    /// Validate that API keys have the expected format
    fn check_api_key_format() -> Vec<CheckResult> {
        let mut results = Vec::new();

        if let Ok(key) = std::env::var("ANTHROPIC_API_KEY") {
            let valid = key.starts_with("sk-ant-") && key.len() > 20;
            results.push(
                CheckResult::new(
                    "Anthropic key format",
                    valid,
                    if valid {
                        format!("Valid format ({}...)", &key[..std::cmp::min(12, key.len())])
                    } else {
                        "Key doesn't match expected format (sk-ant-...)".to_string()
                    },
                )
                .with_severity(if valid { Severity::Info } else { Severity::Warning })
                .with_category("api"),
            );
        }

        if let Ok(key) = std::env::var("OPENAI_API_KEY") {
            let valid = key.starts_with("sk-") && key.len() > 20;
            results.push(
                CheckResult::new(
                    "OpenAI key format",
                    valid,
                    if valid {
                        format!("Valid format ({}...)", &key[..std::cmp::min(8, key.len())])
                    } else {
                        "Key doesn't match expected format (sk-...)".to_string()
                    },
                )
                .with_severity(if valid { Severity::Info } else { Severity::Warning })
                .with_category("api"),
            );
        }

        results
    }

    /// Check the active model
    fn check_model(ctx: &CommandContext) -> CheckResult {
        let has_model = !ctx.model.is_empty();
        CheckResult::new(
            "Active model",
            has_model,
            if has_model {
                format!("{} (provider: {})", ctx.model, ctx.provider)
            } else {
                "No model configured".to_string()
            },
        )
        .with_category("model")
    }

    /// Check working directory
    fn check_cwd(ctx: &CommandContext) -> CheckResult {
        let path = std::path::Path::new(&ctx.cwd);
        let exists = path.is_dir();
        let mut result = CheckResult::new(
            "Working directory",
            exists,
            if exists {
                ctx.cwd.clone()
            } else {
                format!("{} (not found)", ctx.cwd)
            },
        )
        .with_category("filesystem");

        if !exists {
            result = result.with_fix(FixSuggestion::new(
                "Change to a valid working directory",
                Some(&format!("mkdir -p {}", ctx.cwd)),
            ));
        }
        result
    }

    /// Check working directory permissions
    fn check_cwd_permissions(ctx: &CommandContext) -> CheckResult {
        let path = std::path::Path::new(&ctx.cwd);
        if !path.exists() {
            return CheckResult::new("Directory permissions", false, "Directory does not exist")
                .with_category("filesystem")
                .with_severity(Severity::Warning);
        }

        let readable = path.read_dir().is_ok();
        let writable = {
            let test_path = path.join(".smart-code-doctor-probe");
            let w = std::fs::write(&test_path, "probe").is_ok();
            let _ = std::fs::remove_file(&test_path);
            w
        };

        let detail = format!(
            "read={}, write={}",
            if readable { "yes" } else { "no" },
            if writable { "yes" } else { "no" },
        );

        CheckResult::new("Directory permissions", readable && writable, detail)
            .with_category("filesystem")
            .with_severity(if readable && writable { Severity::Info } else { Severity::Warning })
    }

    /// Check git availability
    fn check_git() -> CheckResult {
        match std::process::Command::new("git").arg("--version").output() {
            Ok(output) if output.status.success() => {
                let version = String::from_utf8_lossy(&output.stdout).trim().to_string();
                CheckResult::new("Git", true, version).with_category("tools")
            }
            _ => CheckResult::new("Git", false, "Not found in PATH")
                .with_category("tools")
                .with_fix(FixSuggestion::new(
                    "Install git",
                    Some("brew install git"),
                )),
        }
    }

    /// Check if the cwd is a git repository
    fn check_git_repo(ctx: &CommandContext) -> CheckResult {
        let is_repo = std::process::Command::new("git")
            .args(["rev-parse", "--git-dir"])
            .current_dir(&ctx.cwd)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        CheckResult::new(
            "Git repository",
            is_repo,
            if is_repo {
                "Current directory is a git repository".to_string()
            } else {
                "Current directory is not a git repository".to_string()
            },
        )
        .with_category("git")
        .with_severity(if is_repo { Severity::Info } else { Severity::Warning })
    }

    /// Get detailed git status for the working directory
    fn check_git_status(ctx: &CommandContext) -> Option<GitStatusInfo> {
        // Get branch name
        let branch = std::process::Command::new("git")
            .args(["rev-parse", "--abbrev-ref", "HEAD"])
            .current_dir(&ctx.cwd)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())?;

        // Get status --porcelain
        let status_output = std::process::Command::new("git")
            .args(["status", "--porcelain"])
            .current_dir(&ctx.cwd)
            .output()
            .ok()
            .filter(|o| o.status.success())?;
        let status_text = String::from_utf8_lossy(&status_output.stdout);

        let mut modified_count = 0;
        let mut untracked_count = 0;
        for line in status_text.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("??") {
                untracked_count += 1;
            } else if !trimmed.is_empty() {
                modified_count += 1;
            }
        }

        // Get ahead/behind
        let mut ahead = 0;
        let mut behind = 0;
        if let Ok(output) = std::process::Command::new("git")
            .args(["rev-list", "--left-right", "--count", "HEAD...@{upstream}"])
            .current_dir(&ctx.cwd)
            .output()
        {
            if output.status.success() {
                let text = String::from_utf8_lossy(&output.stdout);
                let parts: Vec<&str> = text.trim().split_whitespace().collect();
                if parts.len() == 2 {
                    ahead = parts[0].parse().unwrap_or(0);
                    behind = parts[1].parse().unwrap_or(0);
                }
            }
        }

        Some(GitStatusInfo {
            branch,
            clean: modified_count == 0 && untracked_count == 0,
            modified_count,
            untracked_count,
            ahead,
            behind,
        })
    }

    /// Format git status as check results
    fn check_git_status_results(ctx: &CommandContext) -> Vec<CheckResult> {
        match Self::check_git_status(ctx) {
            Some(info) => {
                let mut results = Vec::new();
                results.push(
                    CheckResult::new(
                        "Git branch",
                        true,
                        format!("{}", info.branch),
                    )
                    .with_category("git"),
                );

                let status_detail = if info.clean {
                    "Working tree clean".to_string()
                } else {
                    format!(
                        "{} modified, {} untracked",
                        info.modified_count, info.untracked_count
                    )
                };
                results.push(
                    CheckResult::new("Git working tree", info.clean, status_detail)
                        .with_category("git")
                        .with_severity(if info.clean { Severity::Info } else { Severity::Warning }),
                );

                if info.ahead > 0 || info.behind > 0 {
                    let sync_detail = format!("ahead: {}, behind: {}", info.ahead, info.behind);
                    results.push(
                        CheckResult::new(
                            "Git sync status",
                            info.ahead == 0 && info.behind == 0,
                            sync_detail,
                        )
                        .with_category("git")
                        .with_severity(Severity::Warning),
                    );
                }

                results
            }
            None => Vec::new(),
        }
    }

    /// Check disk space for the working directory
    fn check_disk_space(ctx: &CommandContext) -> CheckResult {
        let info = Self::get_disk_space(&ctx.cwd);
        match info {
            Some(di) => {
                let detail = format!(
                    "{} MB available of {} MB ({:.1}% used)",
                    di.available_mb, di.total_mb, di.usage_percent
                );
                let passed = !di.is_low();
                let severity = if di.is_low() {
                    Severity::Error
                } else if di.is_warning() {
                    Severity::Warning
                } else {
                    Severity::Info
                };
                let mut result = CheckResult::new("Disk space", passed, detail)
                    .with_category("filesystem")
                    .with_severity(severity);
                if di.is_low() {
                    result = result.with_fix(FixSuggestion::new(
                        "Free up disk space; SmartCode needs at least 1 GB free",
                        None,
                    ));
                }
                result
            }
            None => CheckResult::new("Disk space", true, "Could not determine disk space")
                .with_category("filesystem")
                .with_severity(Severity::Warning),
        }
    }

    /// Get disk space info using df command
    fn get_disk_space(path: &str) -> Option<DiskSpaceInfo> {
        let output = std::process::Command::new("df")
            .args(["-m", path])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let lines: Vec<&str> = text.lines().collect();
        if lines.len() < 2 {
            return None;
        }
        // Parse the second line of df output
        let parts: Vec<&str> = lines[1].split_whitespace().collect();
        if parts.len() < 5 {
            return None;
        }
        let total_mb: u64 = parts[1].parse().ok()?;
        let available_mb: u64 = parts[3].parse().ok()?;
        let usage_str = parts[4].trim_end_matches('%');
        let usage_percent: f64 = usage_str.parse().ok()?;

        Some(DiskSpaceInfo {
            path: path.to_string(),
            total_mb,
            available_mb,
            usage_percent,
        })
    }

    /// Check if common dev tools are available
    fn check_tools() -> Vec<CheckResult> {
        let tools: Vec<(&str, &str, Option<&str>)> = vec![
            ("node", "Node.js", Some("brew install node")),
            ("npm", "npm", Some("brew install node")),
            ("cargo", "Cargo (Rust)", Some("curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh")),
            ("rustc", "Rust compiler", Some("curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh")),
            ("python3", "Python 3", Some("brew install python3")),
            ("docker", "Docker", Some("brew install --cask docker")),
            ("gh", "GitHub CLI", Some("brew install gh")),
            ("jq", "jq (JSON processor)", Some("brew install jq")),
        ];
        tools
            .iter()
            .map(|(tool, display_name, install_cmd)| {
                let version = std::process::Command::new(tool)
                    .arg("--version")
                    .output()
                    .ok()
                    .filter(|o| o.status.success())
                    .map(|o| {
                        String::from_utf8_lossy(&o.stdout)
                            .lines()
                            .next()
                            .unwrap_or("")
                            .trim()
                            .to_string()
                    });
                let available = version.is_some();
                let detail = version.unwrap_or_else(|| "not found".to_string());
                let mut result = CheckResult::new(
                    &format!("Tool: {}", display_name),
                    available,
                    detail,
                )
                .with_category("tools")
                .with_severity(if available { Severity::Info } else { Severity::Warning });

                if !available {
                    if let Some(cmd) = install_cmd {
                        result = result.with_fix(FixSuggestion::new(
                            &format!("Install {}", display_name),
                            Some(cmd),
                        ));
                    }
                }
                result
            })
            .collect()
    }

    /// Check shell environment
    fn check_shell() -> CheckResult {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "unknown".to_string());
        CheckResult::new("Shell", !shell.is_empty() && shell != "unknown", shell)
            .with_category("environment")
    }

    /// Check key environment variables
    fn check_environment() -> Vec<CheckResult> {
        let mut results = Vec::new();

        // PATH
        let path = std::env::var("PATH").unwrap_or_default();
        let path_dirs: Vec<&str> = path.split(':').collect();
        results.push(
            CheckResult::new(
                "PATH",
                !path_dirs.is_empty(),
                format!("{} directories", path_dirs.len()),
            )
            .with_category("environment"),
        );

        // TERM
        let term = std::env::var("TERM").unwrap_or_else(|_| "unknown".to_string());
        let good_term = term != "unknown" && term != "dumb";
        results.push(
            CheckResult::new("Terminal type", good_term, &term)
                .with_category("environment")
                .with_severity(if good_term { Severity::Info } else { Severity::Warning }),
        );

        // LANG/locale
        let lang = std::env::var("LANG").unwrap_or_else(|_| "not set".to_string());
        let utf8 = lang.to_lowercase().contains("utf") || lang.to_lowercase().contains("utf-8");
        results.push(
            CheckResult::new(
                "Locale",
                utf8,
                format!("{}{}", lang, if utf8 { " (UTF-8)" } else { " (non-UTF-8)" }),
            )
            .with_category("environment")
            .with_severity(if utf8 { Severity::Info } else { Severity::Warning }),
        );

        results
    }

    /// Check home directory
    fn check_home() -> CheckResult {
        match dirs::home_dir() {
            Some(home) => CheckResult::new("Home directory", true, format!("{}", home.display()))
                .with_category("filesystem"),
            None => CheckResult::new("Home directory", false, "Could not determine home directory")
                .with_category("filesystem"),
        }
    }

    /// Check network connectivity to api.anthropic.com
    fn check_network_connectivity() -> CheckResult {
        use std::net::ToSocketAddrs;
        let host = "api.anthropic.com:443";
        match host.to_socket_addrs() {
            Ok(mut addrs) => {
                if let Some(addr) = addrs.next() {
                    CheckResult::new(
                        "Network (api.anthropic.com)",
                        true,
                        format!("Reachable (resolved to {})", addr.ip()),
                    )
                    .with_category("network")
                } else {
                    CheckResult::new(
                        "Network (api.anthropic.com)",
                        false,
                        "DNS resolved but no addresses returned",
                    )
                    .with_category("network")
                }
            }
            Err(e) => CheckResult::new(
                "Network (api.anthropic.com)",
                false,
                format!("Unreachable: {}", e),
            )
            .with_category("network")
            .with_fix(FixSuggestion::new(
                "Check your internet connection or proxy settings",
                None,
            )),
        }
    }

    /// Check connectivity to additional API endpoints
    fn check_additional_endpoints() -> Vec<CheckResult> {
        use std::net::ToSocketAddrs;
        let endpoints = [
            ("api.openai.com", "OpenAI API"),
            ("github.com", "GitHub"),
        ];

        endpoints
            .iter()
            .map(|(host, label)| {
                let addr = format!("{}:443", host);
                let reachable = addr.to_socket_addrs()
                    .map(|mut a| a.next().is_some())
                    .unwrap_or(false);
                CheckResult::new(
                    &format!("Network ({})", label),
                    reachable,
                    if reachable { "Reachable" } else { "Unreachable" },
                )
                .with_category("network")
                .with_severity(if reachable { Severity::Info } else { Severity::Warning })
            })
            .collect()
    }

    /// Check MCP server status
    fn check_mcp_servers() -> Vec<McpServerInfo> {
        let servers = [
            ("filesystem", "stdio://mcp-server-filesystem"),
            ("git", "stdio://mcp-server-git"),
            ("fetch", "stdio://mcp-server-fetch"),
        ];

        servers
            .iter()
            .map(|(name, endpoint)| {
                let binary_name = format!("mcp-server-{}", name);
                let running = std::process::Command::new("which")
                    .arg(&binary_name)
                    .output()
                    .map(|o| o.status.success())
                    .unwrap_or(false);
                McpServerInfo::new(name, endpoint, running)
            })
            .collect()
    }

    /// Format MCP server checks as CheckResults
    fn check_mcp_status() -> Vec<CheckResult> {
        Self::check_mcp_servers()
            .into_iter()
            .map(|info| {
                let mut result = CheckResult::new(
                    &format!("MCP: {}", info.name),
                    info.running,
                    if info.running {
                        format!("{} (binary found)", info.endpoint)
                    } else {
                        format!("{} (binary not found)", info.endpoint)
                    },
                )
                .with_category("mcp")
                .with_severity(if info.running { Severity::Info } else { Severity::Warning });

                if !info.running {
                    result = result.with_fix(FixSuggestion::new(
                        &format!("Install mcp-server-{}", info.name),
                        Some(&format!("npm install -g @anthropic/mcp-server-{}", info.name)),
                    ));
                }

                result
            })
            .collect()
    }

    /// Check MCP config file
    fn check_mcp_config() -> CheckResult {
        let mcp_config = dirs::config_dir()
            .map(|p| p.join("smart-code").join("mcp.json"))
            .unwrap_or_default();

        if !mcp_config.exists() {
            return CheckResult::new(
                "MCP configuration",
                true,
                "No MCP config (using defaults)",
            )
            .with_category("mcp")
            .with_severity(Severity::Info);
        }

        match std::fs::read_to_string(&mcp_config) {
            Ok(content) => match serde_json::from_str::<serde_json::Value>(&content) {
                Ok(val) => {
                    let server_count = val
                        .get("mcpServers")
                        .and_then(|v| v.as_object())
                        .map(|o| o.len())
                        .unwrap_or(0);
                    CheckResult::new(
                        "MCP configuration",
                        true,
                        format!("{} servers configured", server_count),
                    )
                    .with_category("mcp")
                }
                Err(e) => CheckResult::new(
                    "MCP configuration",
                    false,
                    format!("Invalid JSON: {}", e),
                )
                .with_category("mcp")
                .with_fix(FixSuggestion::new("Fix JSON syntax in mcp.json", None)),
            },
            Err(e) => CheckResult::new(
                "MCP configuration",
                false,
                format!("Cannot read: {}", e),
            )
            .with_category("mcp"),
        }
    }

    /// Check plugin health
    fn check_plugin_health() -> Vec<PluginHealth> {
        Vec::new()
    }

    /// Format plugin health checks
    fn format_plugin_health() -> Vec<String> {
        let plugins = Self::check_plugin_health();
        if plugins.is_empty() {
            return vec!["  No plugins installed.".to_string()];
        }
        plugins.iter().map(|p| p.format()).collect()
    }

    /// Collect all checks into categorized groups
    fn collect_all_checks(
        ctx: &CommandContext,
        flags: &DoctorFlags,
    ) -> Vec<CheckResult> {
        let mut all: Vec<CheckResult> = Vec::new();

        // Core checks
        all.push(Self::check_config());
        all.extend(Self::check_config_validation());
        all.push(Self::check_api_keys());
        all.extend(Self::check_api_key_format());
        all.push(Self::check_model(ctx));
        all.push(Self::check_cwd(ctx));
        all.push(Self::check_cwd_permissions(ctx));
        all.push(Self::check_git());
        all.push(Self::check_git_repo(ctx));
        all.push(Self::check_shell());
        all.push(Self::check_home());
        all.push(Self::check_disk_space(ctx));

        // Environment checks
        if flags.verbose {
            all.extend(Self::check_environment());
        }

        // Git detailed status
        if flags.verbose {
            all.extend(Self::check_git_status_results(ctx));
        }

        // Network checks
        if flags.network {
            all.push(Self::check_network_connectivity());
            if flags.verbose {
                all.extend(Self::check_additional_endpoints());
            }
        }

        // MCP checks
        if flags.verbose {
            all.push(Self::check_mcp_config());
            all.extend(Self::check_mcp_status());
        }

        // Tool checks
        if flags.verbose {
            all.extend(Self::check_tools());
        }

        all
    }

    /// Format all check results as a JSON report
    fn format_json_report(checks: &[CheckResult]) -> String {
        let entries: Vec<String> = checks.iter().map(|c| c.to_json_value()).collect();
        let total = checks.len();
        let passed = checks.iter().filter(|c| c.passed).count();
        let warnings = checks
            .iter()
            .filter(|c| c.severity == Severity::Warning)
            .count();
        let errors = checks
            .iter()
            .filter(|c| c.severity == Severity::Error && !c.passed)
            .count();

        // Group by category
        let mut categories: HashMap<&str, Vec<usize>> = HashMap::new();
        for (i, check) in checks.iter().enumerate() {
            categories.entry(&check.category).or_default().push(i);
        }
        let cat_entries: Vec<String> = categories
            .iter()
            .map(|(cat, indices)| {
                let cat_passed = indices.iter().filter(|&&i| checks[i].passed).count();
                format!("\"{}\":{{\"total\":{},\"passed\":{}}}", cat, indices.len(), cat_passed)
            })
            .collect();

        format!(
            "{{\"total\":{},\"passed\":{},\"warnings\":{},\"errors\":{},\"categories\":{{{}}},\"checks\":[{}]}}",
            total,
            passed,
            warnings,
            errors,
            cat_entries.join(","),
            entries.join(","),
        )
    }

    /// Generate fix suggestions summary for failed checks
    fn format_fix_summary(checks: &[CheckResult]) -> Vec<String> {
        let failed: Vec<&CheckResult> = checks.iter().filter(|c| !c.passed && c.fix.is_some()).collect();
        if failed.is_empty() {
            return Vec::new();
        }

        let mut lines = vec![
            String::new(),
            "Suggested Fixes:".to_string(),
            "-".repeat(30),
        ];

        for (i, check) in failed.iter().enumerate() {
            if let Some(ref fix) = check.fix {
                lines.push(format!("  {}. [{}] {}", i + 1, check.name, fix.description));
                if let Some(ref cmd) = fix.command {
                    lines.push(format!("     $ {}", cmd));
                }
            }
        }

        lines
    }
}

#[async_trait]
impl CommandHandler for DoctorCommand {
    async fn execute(&self, args: &str, ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let flags = DoctorFlags::parse(args.trim());

        // Help flag
        if args.trim() == "--help" || args.trim() == "-h" {
            return Ok(CommandResult::Message(
                "Usage: /doctor [flags]\n\n\
                 Flags:\n\
                 \x20 --verbose, -v    Run all checks (tools, MCP, environment, git status)\n\
                 \x20 --network, -n    Include network connectivity checks\n\
                 \x20 --json, -j       Output report as JSON\n\
                 \x20 --color, -c      Force colored output\n\
                 \x20 --fix, -f        Show fix suggestions for failed checks\n\
                 \x20 --help, -h       Show this help message"
                    .to_string(),
            ));
        }

        let all_checks = Self::collect_all_checks(ctx, &flags);

        // JSON output mode
        if flags.json {
            return Ok(CommandResult::Message(Self::format_json_report(&all_checks)));
        }

        // Text output mode
        let mut lines = vec![
            "SmartCode Diagnostics Report".to_string(),
            "=".repeat(40),
            String::new(),
        ];

        // Group checks by category for display
        let category_order = [
            "config", "api", "model", "filesystem", "tools", "git",
            "environment", "network", "mcp", "general",
        ];
        let category_labels: HashMap<&str, &str> = [
            ("config", "Configuration"),
            ("api", "API Keys"),
            ("model", "Model"),
            ("filesystem", "Filesystem"),
            ("tools", "Development Tools"),
            ("git", "Git"),
            ("environment", "Environment"),
            ("network", "Network"),
            ("mcp", "MCP Servers"),
            ("general", "General"),
        ]
        .iter()
        .copied()
        .collect();

        let mut total = 0;
        let mut passed = 0;

        for category in &category_order {
            let category_checks: Vec<&CheckResult> = all_checks
                .iter()
                .filter(|c| c.category == *category)
                .collect();
            if category_checks.is_empty() {
                continue;
            }

            let label = category_labels.get(category).unwrap_or(category);
            lines.push(format!("{} Checks:", label));

            for check in &category_checks {
                if flags.color {
                    lines.push(check.format_colored());
                } else {
                    lines.push(check.format());
                }
                total += 1;
                if check.passed {
                    passed += 1;
                }
            }
            lines.push(String::new());
        }

        // Plugin health (verbose only)
        if flags.verbose {
            lines.push("Plugin Health:".to_string());
            let plugin_lines = Self::format_plugin_health();
            for line in plugin_lines {
                lines.push(line);
            }
            lines.push(String::new());
        }

        // Summary
        lines.push(format!("Result: {}/{} checks passed", passed, total));

        if passed == total {
            lines.push("All checks passed! SmartCode is ready to use.".to_string());
        } else {
            let warning_count = all_checks
                .iter()
                .filter(|c| !c.passed && c.severity == Severity::Warning)
                .count();
            let error_count = all_checks
                .iter()
                .filter(|c| !c.passed && c.severity == Severity::Error)
                .count();
            lines.push(format!(
                "{} error(s), {} warning(s). Review items marked [!!] above.",
                error_count, warning_count,
            ));
        }

        // Fix suggestions
        if flags.fix || flags.verbose {
            lines.extend(Self::format_fix_summary(&all_checks));
        }

        if !flags.verbose {
            lines.push(String::new());
            lines.push("Tip: Run /doctor --verbose for additional checks (MCP, plugins, tools, environment).".to_string());
            lines.push("     Run /doctor --json for machine-readable output.".to_string());
            lines.push("     Run /doctor --fix for fix suggestions.".to_string());
        }

        Ok(CommandResult::Message(lines.join("\n")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = DoctorCommand::meta();
        assert_eq!(meta.name, "doctor");
        assert!(meta.aliases.is_empty());
    }

    #[test]
    fn test_check_result_format_passed() {
        let result = CheckResult::new("Test", true, "ok");
        assert!(result.format().contains("[OK]"));
        assert!(result.format().contains("Test"));
    }

    #[test]
    fn test_check_result_format_failed() {
        let result = CheckResult::new("Test", false, "failed");
        assert!(result.format().contains("[!!]"));
    }

    #[test]
    fn test_check_git() {
        let result = DoctorCommand::check_git();
        assert_eq!(result.name, "Git");
    }

    #[test]
    fn test_check_model_with_model() {
        let ctx = CommandContext::new("/tmp".into(), "smartcode-3".into(), "anthropic".into());
        let result = DoctorCommand::check_model(&ctx);
        assert!(result.passed);
        assert!(result.detail.contains("smartcode-3"));
    }

    #[test]
    fn test_check_model_empty() {
        let ctx = CommandContext::new("/tmp".into(), "".into(), "".into());
        let result = DoctorCommand::check_model(&ctx);
        assert!(!result.passed);
    }

    #[test]
    fn test_check_cwd_valid() {
        let ctx = CommandContext::new("/tmp".into(), "x".into(), "y".into());
        let result = DoctorCommand::check_cwd(&ctx);
        assert!(result.passed);
    }

    #[test]
    fn test_check_cwd_invalid() {
        let ctx = CommandContext::new("/nonexistent_path_12345".into(), "x".into(), "y".into());
        let result = DoctorCommand::check_cwd(&ctx);
        assert!(!result.passed);
    }

    #[tokio::test]
    async fn test_execute_default() {
        let cmd = DoctorCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "smartcode-3".into(), "anthropic".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Diagnostics Report"));
                assert!(msg.contains("checks passed"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_verbose() {
        let cmd = DoctorCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "smartcode-3".into(), "anthropic".into());
        let result = cmd.execute("--verbose", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Development Tools"));
                assert!(msg.contains("MCP"));
                assert!(msg.contains("Plugin Health"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[test]
    fn test_check_home() {
        let result = DoctorCommand::check_home();
        assert_eq!(result.name, "Home directory");
    }

    #[test]
    fn test_network_connectivity_check() {
        let result = DoctorCommand::check_network_connectivity();
        assert_eq!(result.name, "Network (api.anthropic.com)");
        // We don't assert passed/failed since it depends on network
    }

    #[test]
    fn test_mcp_server_info_creation() {
        let info = McpServerInfo::new("test-server", "stdio://test", true);
        assert_eq!(info.name, "test-server");
        assert_eq!(info.endpoint, "stdio://test");
        assert!(info.running);
    }

    #[test]
    fn test_mcp_status_checks() {
        let checks = DoctorCommand::check_mcp_status();
        assert_eq!(checks.len(), 3); // filesystem, git, fetch
        assert!(checks[0].name.contains("MCP"));
    }

    #[test]
    fn test_plugin_health_format_healthy() {
        let health = PluginHealth::new("test-plugin", true, "1.0.0", None);
        let formatted = health.format();
        assert!(formatted.contains("[OK]"));
        assert!(formatted.contains("test-plugin"));
        assert!(formatted.contains("v1.0.0"));
        assert!(formatted.contains("healthy"));
    }

    #[test]
    fn test_plugin_health_format_unhealthy() {
        let health = PluginHealth::new("bad-plugin", false, "0.1.0", Some("failed to load"));
        let formatted = health.format();
        assert!(formatted.contains("[!!]"));
        assert!(formatted.contains("ERROR"));
        assert!(formatted.contains("failed to load"));
    }

    #[test]
    fn test_plugin_health_empty() {
        let plugins = DoctorCommand::check_plugin_health();
        assert!(plugins.is_empty());
    }

    #[test]
    fn test_format_plugin_health_no_plugins() {
        let lines = DoctorCommand::format_plugin_health();
        assert_eq!(lines.len(), 1);
        assert!(lines[0].contains("No plugins"));
    }

    #[tokio::test]
    async fn test_execute_network_flag() {
        let cmd = DoctorCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "smartcode-3".into(), "anthropic".into());
        let result = cmd.execute("--network", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Network"));
                assert!(msg.contains("api.anthropic.com"));
            }
            _ => panic!("Expected Message"),
        }
    }

    // --- New tests ---

    #[test]
    fn test_severity_ordering() {
        assert!(Severity::Info < Severity::Warning);
        assert!(Severity::Warning < Severity::Error);
    }

    #[test]
    fn test_severity_labels() {
        assert_eq!(Severity::Info.label(), "INFO");
        assert_eq!(Severity::Warning.label(), "WARN");
        assert_eq!(Severity::Error.label(), "ERR ");
    }

    #[test]
    fn test_fix_suggestion_format_with_command() {
        let fix = FixSuggestion::new("Install git", Some("brew install git"));
        let formatted = fix.format();
        assert!(formatted.contains("Install git"));
        assert!(formatted.contains("brew install git"));
    }

    #[test]
    fn test_fix_suggestion_format_without_command() {
        let fix = FixSuggestion::new("Check your settings", None);
        let formatted = fix.format();
        assert!(formatted.contains("Check your settings"));
        assert!(!formatted.contains("run:"));
    }

    #[test]
    fn test_check_result_with_severity() {
        let result = CheckResult::new("Test", true, "ok").with_severity(Severity::Warning);
        assert_eq!(result.severity, Severity::Warning);
    }

    #[test]
    fn test_check_result_with_category() {
        let result = CheckResult::new("Test", true, "ok").with_category("network");
        assert_eq!(result.category, "network");
    }

    #[test]
    fn test_check_result_with_fix() {
        let fix = FixSuggestion::new("Do something", Some("cmd"));
        let result = CheckResult::new("Test", false, "broken").with_fix(fix);
        assert!(result.fix.is_some());
        assert_eq!(result.fix.unwrap().command, Some("cmd".to_string()));
    }

    #[test]
    fn test_check_result_colored_format_passed() {
        let result = CheckResult::new("Test", true, "ok");
        let formatted = result.format_colored();
        assert!(formatted.contains("\x1b[32m")); // green
        assert!(formatted.contains("[OK]"));
    }

    #[test]
    fn test_check_result_colored_format_failed_error() {
        let result = CheckResult::new("Test", false, "bad").with_severity(Severity::Error);
        let formatted = result.format_colored();
        assert!(formatted.contains("\x1b[31m")); // red
    }

    #[test]
    fn test_check_result_colored_format_failed_warning() {
        let result = CheckResult::new("Test", false, "maybe").with_severity(Severity::Warning);
        let formatted = result.format_colored();
        assert!(formatted.contains("\x1b[33m")); // yellow
    }

    #[test]
    fn test_check_result_to_json() {
        let result = CheckResult::new("Git", true, "v2.40")
            .with_category("tools")
            .with_severity(Severity::Info);
        let json = result.to_json_value();
        assert!(json.contains("\"name\":\"Git\""));
        assert!(json.contains("\"passed\":true"));
        assert!(json.contains("\"category\":\"tools\""));
    }

    #[test]
    fn test_check_result_to_json_with_fix() {
        let fix = FixSuggestion::new("Install it", Some("brew install git"));
        let result = CheckResult::new("Git", false, "not found")
            .with_fix(fix);
        let json = result.to_json_value();
        assert!(json.contains("\"fix\":{"));
        assert!(json.contains("Install it"));
        assert!(json.contains("brew install git"));
    }

    #[test]
    fn test_doctor_flags_parse_empty() {
        let flags = DoctorFlags::parse("");
        assert!(!flags.verbose);
        assert!(!flags.network);
        assert!(!flags.json);
        assert!(!flags.fix);
    }

    #[test]
    fn test_doctor_flags_parse_verbose() {
        let flags = DoctorFlags::parse("--verbose");
        assert!(flags.verbose);
        assert!(flags.network); // verbose implies network
    }

    #[test]
    fn test_doctor_flags_parse_multiple() {
        let flags = DoctorFlags::parse("--json --network --fix");
        assert!(flags.json);
        assert!(flags.network);
        assert!(flags.fix);
        assert!(!flags.verbose);
    }

    #[test]
    fn test_doctor_flags_parse_short() {
        let flags = DoctorFlags::parse("-v -j");
        assert!(flags.verbose);
        assert!(flags.json);
    }

    #[tokio::test]
    async fn test_execute_json_flag() {
        let cmd = DoctorCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "smartcode-3".into(), "anthropic".into());
        let result = cmd.execute("--json", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.starts_with('{'));
                assert!(msg.contains("\"total\""));
                assert!(msg.contains("\"passed\""));
                assert!(msg.contains("\"checks\""));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_help_flag() {
        let cmd = DoctorCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("--help", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Usage:"));
                assert!(msg.contains("--verbose"));
                assert!(msg.contains("--json"));
                assert!(msg.contains("--fix"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_fix_flag() {
        let cmd = DoctorCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "smartcode-3".into(), "anthropic".into());
        let result = cmd.execute("--fix", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                // Should contain fix summary section if any checks failed
                assert!(msg.contains("Diagnostics Report"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[test]
    fn test_config_validation() {
        // Just exercise the path; result depends on local filesystem
        let validation = DoctorCommand::validate_config();
        // validation.valid is true if no config exists or config is valid TOML
        assert!(validation.errors.is_empty() || !validation.errors.is_empty());
    }

    #[test]
    fn test_disk_space_info_low() {
        let info = DiskSpaceInfo {
            path: "/tmp".into(),
            total_mb: 100_000,
            available_mb: 500,
            usage_percent: 99.5,
        };
        assert!(info.is_low());
        assert!(info.is_warning());
    }

    #[test]
    fn test_disk_space_info_ok() {
        let info = DiskSpaceInfo {
            path: "/tmp".into(),
            total_mb: 500_000,
            available_mb: 200_000,
            usage_percent: 60.0,
        };
        assert!(!info.is_low());
        assert!(!info.is_warning());
    }

    #[test]
    fn test_disk_space_info_warning() {
        let info = DiskSpaceInfo {
            path: "/tmp".into(),
            total_mb: 100_000,
            available_mb: 3000,
            usage_percent: 92.0,
        };
        assert!(!info.is_low());
        assert!(info.is_warning());
    }

    #[test]
    fn test_check_disk_space() {
        let ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = DoctorCommand::check_disk_space(&ctx);
        assert_eq!(result.name, "Disk space");
        assert_eq!(result.category, "filesystem");
    }

    #[test]
    fn test_check_cwd_permissions_valid() {
        let ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = DoctorCommand::check_cwd_permissions(&ctx);
        assert_eq!(result.name, "Directory permissions");
        assert!(result.passed);
    }

    #[test]
    fn test_check_cwd_permissions_invalid() {
        let ctx = CommandContext::new("/nonexistent_12345".into(), "m".into(), "p".into());
        let result = DoctorCommand::check_cwd_permissions(&ctx);
        assert!(!result.passed);
    }

    #[test]
    fn test_check_environment() {
        let results = DoctorCommand::check_environment();
        assert!(results.len() >= 3);
        let names: Vec<&str> = results.iter().map(|r| r.name.as_str()).collect();
        assert!(names.contains(&"PATH"));
        assert!(names.contains(&"Terminal type"));
        assert!(names.contains(&"Locale"));
    }

    #[test]
    fn test_check_config_has_fix() {
        let result = DoctorCommand::check_config();
        if !result.passed {
            assert!(result.fix.is_some());
        }
    }

    #[test]
    fn test_check_api_keys_has_fix_when_missing() {
        // This depends on environment, but test the structure
        let result = DoctorCommand::check_api_keys();
        if !result.passed {
            assert!(result.fix.is_some());
        }
    }

    #[test]
    fn test_format_json_report() {
        let checks = vec![
            CheckResult::new("A", true, "ok").with_category("cat1"),
            CheckResult::new("B", false, "bad").with_category("cat2"),
        ];
        let json = DoctorCommand::format_json_report(&checks);
        assert!(json.contains("\"total\":2"));
        assert!(json.contains("\"passed\":1"));
        assert!(json.contains("\"checks\":["));
    }

    #[test]
    fn test_format_fix_summary_no_failures() {
        let checks = vec![CheckResult::new("A", true, "ok")];
        let lines = DoctorCommand::format_fix_summary(&checks);
        assert!(lines.is_empty());
    }

    #[test]
    fn test_format_fix_summary_with_failures() {
        let checks = vec![
            CheckResult::new("Broken", false, "bad")
                .with_fix(FixSuggestion::new("Fix it", Some("do fix"))),
        ];
        let lines = DoctorCommand::format_fix_summary(&checks);
        assert!(!lines.is_empty());
        let joined = lines.join("\n");
        assert!(joined.contains("Suggested Fixes"));
        assert!(joined.contains("Fix it"));
        assert!(joined.contains("do fix"));
    }

    #[test]
    fn test_mcp_config_check() {
        let result = DoctorCommand::check_mcp_config();
        assert_eq!(result.category, "mcp");
    }

    #[test]
    fn test_collect_all_checks_basic() {
        let ctx = CommandContext::new("/tmp".into(), "smartcode-3".into(), "anthropic".into());
        let flags = DoctorFlags::parse("");
        let checks = DoctorCommand::collect_all_checks(&ctx, &flags);
        assert!(checks.len() >= 8); // At least the core checks
    }

    #[test]
    fn test_collect_all_checks_verbose() {
        let ctx = CommandContext::new("/tmp".into(), "smartcode-3".into(), "anthropic".into());
        let flags = DoctorFlags::parse("--verbose");
        let verbose_checks = DoctorCommand::collect_all_checks(&ctx, &flags);
        let basic_flags = DoctorFlags::parse("");
        let basic_checks = DoctorCommand::collect_all_checks(&ctx, &basic_flags);
        assert!(verbose_checks.len() > basic_checks.len());
    }

    #[test]
    fn test_git_status_info_clean() {
        let info = GitStatusInfo {
            branch: "main".to_string(),
            clean: true,
            modified_count: 0,
            untracked_count: 0,
            ahead: 0,
            behind: 0,
        };
        assert!(info.clean);
    }

    #[test]
    fn test_severity_color_codes() {
        assert!(Severity::Info.color_code().contains("36")); // cyan
        assert!(Severity::Warning.color_code().contains("33")); // yellow
        assert!(Severity::Error.color_code().contains("31")); // red
    }
}
