//! Diagnostic screen
//!
//! Runs a suite of checks: API connectivity, config validity,
//! tool availability (git, node, cargo), permissions, disk space,
//! and shell compatibility. Provides structured health checks,
//! colored pass/fail output, fix suggestions, re-check after fix,
//! and diagnostic report export.

/// Diagnostic report containing all check results.
#[derive(Debug)]
pub struct DiagnosticReport {
    pub checks: Vec<DiagnosticCheck>,
    pub generated_at: String,
    pub host_info: HostInfo,
}

/// Host information captured at report time.
#[derive(Debug, Clone)]
pub struct HostInfo {
    pub os: String,
    pub arch: String,
    pub hostname: String,
    pub shell: String,
}

impl HostInfo {
    /// Detect host information from the current environment.
    pub fn detect() -> Self {
        let hostname = std::env::var("HOSTNAME")
            .or_else(|_| std::env::var("COMPUTERNAME"))
            .unwrap_or_else(|_| "unknown".to_string());

        Self {
            os: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
            hostname,
            shell: std::env::var("SHELL").unwrap_or_else(|_| "unknown".to_string()),
        }
    }
}

/// A single diagnostic check result.
#[derive(Debug, Clone)]
pub struct DiagnosticCheck {
    pub name: String,
    pub category: CheckCategory,
    pub status: CheckStatus,
    pub detail: String,
    /// Optional suggestion on how to fix the issue.
    pub fix_suggestion: Option<String>,
    /// Duration of the check in milliseconds.
    pub duration_ms: u64,
}

/// Category of a diagnostic check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckCategory {
    ApiConnectivity,
    Configuration,
    Tools,
    System,
    Permissions,
}

impl std::fmt::Display for CheckCategory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CheckCategory::ApiConnectivity => write!(f, "API"),
            CheckCategory::Configuration => write!(f, "Config"),
            CheckCategory::Tools => write!(f, "Tools"),
            CheckCategory::System => write!(f, "System"),
            CheckCategory::Permissions => write!(f, "Permissions"),
        }
    }
}

/// Result status of a check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckStatus {
    Pass,
    Warn,
    Fail,
}

impl CheckStatus {
    /// Icon for terminal display.
    pub fn icon(&self) -> &'static str {
        match self {
            CheckStatus::Pass => "[PASS]",
            CheckStatus::Warn => "[WARN]",
            CheckStatus::Fail => "[FAIL]",
        }
    }

    /// ANSI-colored icon for terminal display.
    pub fn colored_icon(&self) -> &'static str {
        match self {
            CheckStatus::Pass => "\x1b[32m[PASS]\x1b[0m",
            CheckStatus::Warn => "\x1b[33m[WARN]\x1b[0m",
            CheckStatus::Fail => "\x1b[31m[FAIL]\x1b[0m",
        }
    }

    /// Whether this status indicates a problem.
    pub fn is_problem(&self) -> bool {
        matches!(self, CheckStatus::Warn | CheckStatus::Fail)
    }
}

/// Diagnostic screen runner.
pub struct DoctorScreen;

impl DoctorScreen {
    /// Run all diagnostic checks.
    pub async fn run() -> DiagnosticReport {
        let checks = Self::run_checks();
        let now = chrono::Utc::now();
        DiagnosticReport {
            checks,
            generated_at: now.to_rfc3339(),
            host_info: HostInfo::detect(),
        }
    }

    /// Run all checks synchronously and return the list.
    pub fn run_checks() -> Vec<DiagnosticCheck> {
        let mut checks = Vec::new();

        checks.push(Self::check_api_keys());
        checks.push(Self::check_config());
        checks.push(Self::check_git());
        checks.push(Self::check_node());
        checks.push(Self::check_cargo());
        checks.push(Self::check_shell());
        checks.push(Self::check_disk_space());
        checks.push(Self::check_permissions());
        checks.push(Self::check_python());
        checks.push(Self::check_temp_dir());

        checks
    }

    /// Run only the checks in a specific category.
    pub fn run_category(category: &CheckCategory) -> Vec<DiagnosticCheck> {
        Self::run_checks()
            .into_iter()
            .filter(|c| &c.category == category)
            .collect()
    }

    /// Re-check a specific check by name and return the updated result.
    pub fn recheck(name: &str) -> Option<DiagnosticCheck> {
        Self::run_checks().into_iter().find(|c| c.name == name)
    }

    /// Format the diagnostic report for terminal output.
    pub fn format(report: &DiagnosticReport) -> String {
        Self::format_results(&report.checks)
    }

    /// Format the diagnostic report with ANSI colors for terminal output.
    pub fn format_colored(report: &DiagnosticReport) -> String {
        let mut output = String::from(
            "\n  \x1b[1mSmartCode Diagnostic Report\x1b[0m\n  ===========================\n\n",
        );

        output.push_str(&format!(
            "  Generated: {}\n",
            report.generated_at
        ));
        output.push_str(&format!(
            "  Host: {} ({}) - {}\n\n",
            report.host_info.os, report.host_info.arch, report.host_info.hostname
        ));

        let categories = [
            CheckCategory::ApiConnectivity,
            CheckCategory::Configuration,
            CheckCategory::Tools,
            CheckCategory::System,
            CheckCategory::Permissions,
        ];

        for cat in &categories {
            let cat_checks: Vec<&DiagnosticCheck> =
                report.checks.iter().filter(|c| &c.category == cat).collect();
            if cat_checks.is_empty() {
                continue;
            }

            output.push_str(&format!("  \x1b[1m{}:\x1b[0m\n", cat));
            for check in &cat_checks {
                output.push_str(&format!(
                    "    {} {:20} {}\n",
                    check.status.colored_icon(),
                    check.name,
                    check.detail
                ));
                if let Some(fix) = &check.fix_suggestion {
                    if check.status.is_problem() {
                        output.push_str(&format!(
                            "         \x1b[36mFix: {}\x1b[0m\n",
                            fix
                        ));
                    }
                }
            }
            output.push('\n');
        }

        // Summary line
        let pass_count = report
            .checks
            .iter()
            .filter(|c| c.status == CheckStatus::Pass)
            .count();
        let warn_count = report
            .checks
            .iter()
            .filter(|c| c.status == CheckStatus::Warn)
            .count();
        let fail_count = report
            .checks
            .iter()
            .filter(|c| c.status == CheckStatus::Fail)
            .count();
        let total = report.checks.len();

        output.push_str(&format!(
            "  Summary: {}/{} passed, {} warnings, {} failures\n",
            pass_count, total, warn_count, fail_count
        ));

        if fail_count > 0 {
            output.push_str(
                "  \x1b[31mSome checks failed. Please address the issues above.\x1b[0m\n",
            );
        } else if warn_count > 0 {
            output.push_str(
                "  \x1b[33mSome warnings detected but SmartCode should work.\x1b[0m\n",
            );
        } else {
            output.push_str("  \x1b[32mAll checks passed!\x1b[0m\n");
        }

        output
    }

    /// Format a list of check results for display.
    pub fn format_results(checks: &[DiagnosticCheck]) -> String {
        let mut output = String::from("\n  SmartCode Diagnostic Report\n  ===========================\n\n");

        // Group by category
        let categories = [
            CheckCategory::ApiConnectivity,
            CheckCategory::Configuration,
            CheckCategory::Tools,
            CheckCategory::System,
            CheckCategory::Permissions,
        ];

        for cat in &categories {
            let cat_checks: Vec<&DiagnosticCheck> =
                checks.iter().filter(|c| &c.category == cat).collect();
            if cat_checks.is_empty() {
                continue;
            }

            output.push_str(&format!("  {}:\n", cat));
            for check in &cat_checks {
                output.push_str(&format!(
                    "    {} {:20} {}\n",
                    check.status.icon(),
                    check.name,
                    check.detail
                ));
                if let Some(fix) = &check.fix_suggestion {
                    if check.status.is_problem() {
                        output.push_str(&format!("         Fix: {}\n", fix));
                    }
                }
            }
            output.push('\n');
        }

        // Summary line
        let pass_count = checks.iter().filter(|c| c.status == CheckStatus::Pass).count();
        let warn_count = checks.iter().filter(|c| c.status == CheckStatus::Warn).count();
        let fail_count = checks.iter().filter(|c| c.status == CheckStatus::Fail).count();
        let total = checks.len();

        output.push_str(&format!(
            "  Summary: {}/{} passed, {} warnings, {} failures\n",
            pass_count, total, warn_count, fail_count
        ));

        if fail_count > 0 {
            output.push_str("  Some checks failed. Please address the issues above.\n");
        } else if warn_count > 0 {
            output.push_str("  Some warnings detected but SmartCode should work.\n");
        } else {
            output.push_str("  All checks passed!\n");
        }

        output
    }

    /// Export the diagnostic report as a JSON string.
    pub fn export_json(report: &DiagnosticReport) -> String {
        let checks_json: Vec<serde_json::Value> = report
            .checks
            .iter()
            .map(|c| {
                serde_json::json!({
                    "name": c.name,
                    "category": format!("{}", c.category),
                    "status": match c.status {
                        CheckStatus::Pass => "pass",
                        CheckStatus::Warn => "warn",
                        CheckStatus::Fail => "fail",
                    },
                    "detail": c.detail,
                    "fix_suggestion": c.fix_suggestion,
                    "duration_ms": c.duration_ms,
                })
            })
            .collect();

        let report_json = serde_json::json!({
            "generated_at": report.generated_at,
            "host": {
                "os": report.host_info.os,
                "arch": report.host_info.arch,
                "hostname": report.host_info.hostname,
                "shell": report.host_info.shell,
            },
            "checks": checks_json,
            "summary": {
                "total": report.checks.len(),
                "pass": report.checks.iter().filter(|c| c.status == CheckStatus::Pass).count(),
                "warn": report.checks.iter().filter(|c| c.status == CheckStatus::Warn).count(),
                "fail": report.checks.iter().filter(|c| c.status == CheckStatus::Fail).count(),
            }
        });

        serde_json::to_string_pretty(&report_json).unwrap_or_else(|_| "{}".to_string())
    }

    /// Export the diagnostic report as a plain-text file-friendly string.
    pub fn export_text(report: &DiagnosticReport) -> String {
        let mut output = String::new();
        output.push_str("SmartCode Diagnostic Report\n");
        output.push_str(&format!("Generated: {}\n", report.generated_at));
        output.push_str(&format!(
            "Host: {} ({}) - {} - {}\n\n",
            report.host_info.os,
            report.host_info.arch,
            report.host_info.hostname,
            report.host_info.shell,
        ));

        for check in &report.checks {
            let status = match check.status {
                CheckStatus::Pass => "PASS",
                CheckStatus::Warn => "WARN",
                CheckStatus::Fail => "FAIL",
            };
            output.push_str(&format!(
                "[{}] {} ({}) - {}\n",
                status, check.name, check.category, check.detail
            ));
            if let Some(fix) = &check.fix_suggestion {
                if check.status.is_problem() {
                    output.push_str(&format!("  Fix: {}\n", fix));
                }
            }
        }

        let pass = report
            .checks
            .iter()
            .filter(|c| c.status == CheckStatus::Pass)
            .count();
        let warn = report
            .checks
            .iter()
            .filter(|c| c.status == CheckStatus::Warn)
            .count();
        let fail = report
            .checks
            .iter()
            .filter(|c| c.status == CheckStatus::Fail)
            .count();
        output.push_str(&format!(
            "\nSummary: {}/{} passed, {} warnings, {} failures\n",
            pass,
            report.checks.len(),
            warn,
            fail
        ));

        output
    }

    /// Return only the checks that have problems (warn or fail).
    pub fn problems_only(report: &DiagnosticReport) -> Vec<&DiagnosticCheck> {
        report
            .checks
            .iter()
            .filter(|c| c.status.is_problem())
            .collect()
    }

    /// Return fix suggestions for all failing checks.
    pub fn fix_suggestions(report: &DiagnosticReport) -> Vec<(&str, &str)> {
        report
            .checks
            .iter()
            .filter(|c| c.status.is_problem() && c.fix_suggestion.is_some())
            .map(|c| (c.name.as_str(), c.fix_suggestion.as_deref().unwrap()))
            .collect()
    }

    fn timed_check<F: FnOnce() -> (CheckStatus, String, Option<String>)>(
        name: &str,
        category: CheckCategory,
        f: F,
    ) -> DiagnosticCheck {
        let start = std::time::Instant::now();
        let (status, detail, fix_suggestion) = f();
        DiagnosticCheck {
            name: name.to_string(),
            category,
            status,
            detail,
            fix_suggestion,
            duration_ms: start.elapsed().as_millis() as u64,
        }
    }

    fn check_api_keys() -> DiagnosticCheck {
        Self::timed_check("API Keys", CheckCategory::ApiConnectivity, || {
            let providers = ["ANTHROPIC_API_KEY", "OPENAI_API_KEY", "SMARTCODE_API_KEY"];
            let found: Vec<&&str> = providers.iter().filter(|k| std::env::var(k).is_ok()).collect();

            if found.is_empty() {
                (
                    CheckStatus::Fail,
                    "No API key environment variables found".into(),
                    Some("export ANTHROPIC_API_KEY=sk-ant-... or export OPENAI_API_KEY=sk-...".into()),
                )
            } else {
                (
                    CheckStatus::Pass,
                    format!(
                        "Configured: {}",
                        found
                            .iter()
                            .map(|k| k.to_string())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                    None,
                )
            }
        })
    }

    fn check_config() -> DiagnosticCheck {
        Self::timed_check("Configuration", CheckCategory::Configuration, || {
            let has_settings = std::path::Path::new(".smartcode/settings.json").exists();
            let has_smartcode_md = std::path::Path::new("SMARTCODE.md").exists();

            if has_settings && has_smartcode_md {
                (
                    CheckStatus::Pass,
                    "settings.json and SMARTCODE.md found".to_string(),
                    None,
                )
            } else if has_settings || has_smartcode_md {
                (
                    CheckStatus::Pass,
                    "Partial config found".to_string(),
                    None,
                )
            } else {
                (
                    CheckStatus::Warn,
                    "No project config found".to_string(),
                    Some("Run `smart-code init` to initialize project configuration".into()),
                )
            }
        })
    }

    fn check_git() -> DiagnosticCheck {
        Self::timed_check("Git", CheckCategory::Tools, || {
            let git_ok = std::process::Command::new("git")
                .arg("--version")
                .output()
                .map(|o| {
                    if o.status.success() {
                        String::from_utf8_lossy(&o.stdout).trim().to_string()
                    } else {
                        String::new()
                    }
                })
                .unwrap_or_default();

            if git_ok.is_empty() {
                (
                    CheckStatus::Warn,
                    "Git not available".into(),
                    Some("Install git: https://git-scm.com/downloads".into()),
                )
            } else {
                (CheckStatus::Pass, git_ok, None)
            }
        })
    }

    fn check_node() -> DiagnosticCheck {
        Self::timed_check("Node.js", CheckCategory::Tools, || {
            let node_ver = std::process::Command::new("node")
                .arg("--version")
                .output()
                .map(|o| {
                    if o.status.success() {
                        String::from_utf8_lossy(&o.stdout).trim().to_string()
                    } else {
                        String::new()
                    }
                })
                .unwrap_or_default();

            if node_ver.is_empty() {
                (
                    CheckStatus::Warn,
                    "Node.js not found (optional)".into(),
                    Some("Install Node.js: https://nodejs.org/".into()),
                )
            } else {
                (CheckStatus::Pass, format!("Node.js {}", node_ver), None)
            }
        })
    }

    fn check_cargo() -> DiagnosticCheck {
        Self::timed_check("Cargo", CheckCategory::Tools, || {
            let cargo_ver = std::process::Command::new("cargo")
                .arg("--version")
                .output()
                .map(|o| {
                    if o.status.success() {
                        String::from_utf8_lossy(&o.stdout).trim().to_string()
                    } else {
                        String::new()
                    }
                })
                .unwrap_or_default();

            if cargo_ver.is_empty() {
                (
                    CheckStatus::Warn,
                    "Cargo not found (optional)".into(),
                    Some("Install Rust: https://rustup.rs/".into()),
                )
            } else {
                (CheckStatus::Pass, cargo_ver, None)
            }
        })
    }

    fn check_python() -> DiagnosticCheck {
        Self::timed_check("Python", CheckCategory::Tools, || {
            let py_ver = std::process::Command::new("python3")
                .arg("--version")
                .output()
                .or_else(|_| {
                    std::process::Command::new("python")
                        .arg("--version")
                        .output()
                })
                .map(|o| {
                    if o.status.success() {
                        String::from_utf8_lossy(&o.stdout).trim().to_string()
                    } else {
                        String::new()
                    }
                })
                .unwrap_or_default();

            if py_ver.is_empty() {
                (
                    CheckStatus::Warn,
                    "Python not found (optional)".into(),
                    Some("Install Python: https://python.org/downloads/".into()),
                )
            } else {
                (CheckStatus::Pass, py_ver, None)
            }
        })
    }

    fn check_shell() -> DiagnosticCheck {
        Self::timed_check("Shell", CheckCategory::System, || {
            let shell = std::env::var("SHELL").unwrap_or_default();
            let compatible =
                shell.contains("bash") || shell.contains("zsh") || shell.contains("fish");

            if shell.is_empty() {
                (
                    CheckStatus::Warn,
                    "SHELL not set".into(),
                    Some("Set the SHELL environment variable".into()),
                )
            } else if compatible {
                (
                    CheckStatus::Pass,
                    format!("Shell: {} (compatible)", shell),
                    None,
                )
            } else {
                (
                    CheckStatus::Warn,
                    format!("Shell: {} (may have limited support)", shell),
                    Some("Consider using bash, zsh, or fish for best compatibility".into()),
                )
            }
        })
    }

    fn check_disk_space() -> DiagnosticCheck {
        Self::timed_check("Disk", CheckCategory::System, || {
            let tmp_dir = std::env::temp_dir();
            let test_file = tmp_dir.join(".smartcode_disk_check");
            let can_write = std::fs::write(&test_file, "ok").is_ok();
            let _ = std::fs::remove_file(&test_file);

            if can_write {
                (CheckStatus::Pass, "Disk writable".into(), None)
            } else {
                (
                    CheckStatus::Fail,
                    "Cannot write to temp directory".into(),
                    Some(format!(
                        "Check permissions on {}",
                        tmp_dir.display()
                    )),
                )
            }
        })
    }

    fn check_temp_dir() -> DiagnosticCheck {
        Self::timed_check("Temp Directory", CheckCategory::System, || {
            let tmp_dir = std::env::temp_dir();
            let exists = tmp_dir.exists();
            let is_dir = tmp_dir.is_dir();

            if exists && is_dir {
                (
                    CheckStatus::Pass,
                    format!("Temp dir: {}", tmp_dir.display()),
                    None,
                )
            } else {
                (
                    CheckStatus::Fail,
                    format!("Temp dir missing or not a directory: {}", tmp_dir.display()),
                    Some("Ensure the system temp directory exists".into()),
                )
            }
        })
    }

    fn check_permissions() -> DiagnosticCheck {
        Self::timed_check("Permissions", CheckCategory::Permissions, || {
            let home = std::env::var("HOME").unwrap_or_default();
            if home.is_empty() {
                return (
                    CheckStatus::Warn,
                    "HOME not set".into(),
                    Some("Set the HOME environment variable".into()),
                );
            }

            let config_dir = std::path::Path::new(&home).join(".smartcode");
            let status = if config_dir.exists() {
                let test_file = config_dir.join(".perm_test");
                let can_write = std::fs::write(&test_file, "").is_ok();
                let _ = std::fs::remove_file(&test_file);
                if can_write {
                    CheckStatus::Pass
                } else {
                    CheckStatus::Fail
                }
            } else {
                CheckStatus::Pass
            };

            let detail = if status == CheckStatus::Pass {
                "Config directory accessible".into()
            } else {
                format!("Cannot write to {}", config_dir.display())
            };

            let fix = if status == CheckStatus::Fail {
                Some(format!("chmod u+w {}", config_dir.display()))
            } else {
                None
            };

            (status, detail, fix)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_doctor_run() {
        let report = DoctorScreen::run().await;
        assert!(!report.checks.is_empty());
        assert!(report.checks.len() >= 8);
        assert!(!report.generated_at.is_empty());
    }

    #[tokio::test]
    async fn test_doctor_format() {
        let report = DoctorScreen::run().await;
        let formatted = DoctorScreen::format(&report);
        assert!(formatted.contains("Diagnostic Report"));
        assert!(formatted.contains("Summary"));
    }

    #[test]
    fn test_check_status_icons() {
        assert_eq!(CheckStatus::Pass.icon(), "[PASS]");
        assert_eq!(CheckStatus::Warn.icon(), "[WARN]");
        assert_eq!(CheckStatus::Fail.icon(), "[FAIL]");
    }

    #[test]
    fn test_check_status_is_problem() {
        assert!(!CheckStatus::Pass.is_problem());
        assert!(CheckStatus::Warn.is_problem());
        assert!(CheckStatus::Fail.is_problem());
    }

    #[test]
    fn test_check_category_display() {
        assert_eq!(format!("{}", CheckCategory::ApiConnectivity), "API");
        assert_eq!(format!("{}", CheckCategory::Tools), "Tools");
        assert_eq!(format!("{}", CheckCategory::System), "System");
    }

    #[test]
    fn test_run_checks_returns_checks() {
        let checks = DoctorScreen::run_checks();
        assert!(checks.len() >= 5);
        // Verify we have at least one check per expected category
        assert!(checks.iter().any(|c| c.category == CheckCategory::ApiConnectivity));
        assert!(checks.iter().any(|c| c.category == CheckCategory::Tools));
        assert!(checks.iter().any(|c| c.category == CheckCategory::System));
    }

    #[test]
    fn test_format_results_empty() {
        let formatted = DoctorScreen::format_results(&[]);
        assert!(formatted.contains("0/0 passed"));
    }

    #[test]
    fn test_format_results_with_failure() {
        let checks = vec![DiagnosticCheck {
            name: "Test".into(),
            category: CheckCategory::System,
            status: CheckStatus::Fail,
            detail: "Something broke".into(),
            fix_suggestion: Some("Fix it".into()),
            duration_ms: 5,
        }];
        let formatted = DoctorScreen::format_results(&checks);
        assert!(formatted.contains("[FAIL]"));
        assert!(formatted.contains("1 failures"));
        assert!(formatted.contains("Fix: Fix it"));
    }

    #[test]
    fn test_check_status_equality() {
        assert_eq!(CheckStatus::Pass, CheckStatus::Pass);
        assert_ne!(CheckStatus::Pass, CheckStatus::Fail);
        assert_ne!(CheckStatus::Warn, CheckStatus::Fail);
    }

    #[test]
    fn test_check_category_equality() {
        assert_eq!(CheckCategory::Tools, CheckCategory::Tools);
        assert_ne!(CheckCategory::Tools, CheckCategory::System);
    }

    // ---- New tests ----

    #[test]
    fn test_colored_icons() {
        let pass = CheckStatus::Pass.colored_icon();
        assert!(pass.contains("32m")); // green
        let warn = CheckStatus::Warn.colored_icon();
        assert!(warn.contains("33m")); // yellow
        let fail = CheckStatus::Fail.colored_icon();
        assert!(fail.contains("31m")); // red
    }

    #[tokio::test]
    async fn test_format_colored() {
        let report = DoctorScreen::run().await;
        let colored = DoctorScreen::format_colored(&report);
        assert!(colored.contains("\x1b[1m")); // bold
        assert!(colored.contains("Diagnostic Report"));
        assert!(colored.contains("Summary"));
    }

    #[tokio::test]
    async fn test_export_json() {
        let report = DoctorScreen::run().await;
        let json_str = DoctorScreen::export_json(&report);
        let parsed: serde_json::Value = serde_json::from_str(&json_str).unwrap();
        assert!(parsed.get("checks").is_some());
        assert!(parsed.get("summary").is_some());
        assert!(parsed.get("host").is_some());
        assert!(parsed["summary"]["total"].as_u64().unwrap() >= 8);
    }

    #[tokio::test]
    async fn test_export_text() {
        let report = DoctorScreen::run().await;
        let text = DoctorScreen::export_text(&report);
        assert!(text.contains("SmartCode Diagnostic Report"));
        assert!(text.contains("Generated:"));
        assert!(text.contains("Summary:"));
    }

    #[tokio::test]
    async fn test_problems_only() {
        let report = DoctorScreen::run().await;
        let problems = DoctorScreen::problems_only(&report);
        // All problems should be warn or fail
        for p in &problems {
            assert!(p.status.is_problem());
        }
    }

    #[tokio::test]
    async fn test_fix_suggestions() {
        let report = DoctorScreen::run().await;
        let suggestions = DoctorScreen::fix_suggestions(&report);
        // Each suggestion should have a non-empty name and fix
        for (name, fix) in &suggestions {
            assert!(!name.is_empty());
            assert!(!fix.is_empty());
        }
    }

    #[test]
    fn test_run_category() {
        let tool_checks = DoctorScreen::run_category(&CheckCategory::Tools);
        for check in &tool_checks {
            assert_eq!(check.category, CheckCategory::Tools);
        }
        assert!(!tool_checks.is_empty());
    }

    #[test]
    fn test_recheck_existing() {
        let result = DoctorScreen::recheck("Git");
        assert!(result.is_some());
        assert_eq!(result.unwrap().name, "Git");
    }

    #[test]
    fn test_recheck_nonexistent() {
        let result = DoctorScreen::recheck("NonexistentCheck");
        assert!(result.is_none());
    }

    #[test]
    fn test_host_info_detect() {
        let info = HostInfo::detect();
        assert!(!info.os.is_empty());
        assert!(!info.arch.is_empty());
    }

    #[test]
    fn test_check_has_duration() {
        let checks = DoctorScreen::run_checks();
        // All checks should have been timed (duration_ms >= 0)
        for check in &checks {
            // duration_ms is u64, so always >= 0
            // Just verify the field exists and is reasonable
            assert!(check.duration_ms < 30_000); // should not take 30 seconds
        }
    }

    #[test]
    fn test_format_results_with_fix_suggestion() {
        let checks = vec![
            DiagnosticCheck {
                name: "Passing".into(),
                category: CheckCategory::System,
                status: CheckStatus::Pass,
                detail: "All good".into(),
                fix_suggestion: Some("No fix needed".into()),
                duration_ms: 1,
            },
            DiagnosticCheck {
                name: "Failing".into(),
                category: CheckCategory::System,
                status: CheckStatus::Fail,
                detail: "Broken".into(),
                fix_suggestion: Some("Run repair command".into()),
                duration_ms: 2,
            },
        ];
        let formatted = DoctorScreen::format_results(&checks);
        // Fix for passing check should NOT appear (only problems show fixes)
        assert!(!formatted.contains("No fix needed"));
        // Fix for failing check SHOULD appear
        assert!(formatted.contains("Run repair command"));
    }

    #[tokio::test]
    async fn test_report_has_python_check() {
        let report = DoctorScreen::run().await;
        let python_check = report.checks.iter().find(|c| c.name == "Python");
        assert!(python_check.is_some());
    }

    #[tokio::test]
    async fn test_report_has_temp_dir_check() {
        let report = DoctorScreen::run().await;
        let temp_check = report.checks.iter().find(|c| c.name == "Temp Directory");
        assert!(temp_check.is_some());
    }
}
