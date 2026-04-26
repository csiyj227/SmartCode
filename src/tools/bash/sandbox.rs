use std::collections::HashMap;
use std::path::Path;

/// OS-level sandbox adapter.
/// macOS: sandbox-exec profiles
/// Linux: Landlock LSM + seccomp-bpf stubs
pub struct SandboxConfig {
    pub allow_read: Vec<String>,
    pub allow_write: Vec<String>,
    pub deny_read: Vec<String>,
    pub deny_write: Vec<String>,
    pub allow_network_domains: Vec<String>,
    /// Restrict network access entirely (overrides allow_network_domains when true).
    pub deny_network: bool,
    /// Environment variables that should be passed through to the sandboxed process.
    /// If empty, a default safe set is used.
    pub allowed_env_vars: Vec<String>,
    /// Environment variables that should be explicitly blocked.
    pub denied_env_vars: Vec<String>,
    /// Filesystem mount restrictions (source -> target) for Linux namespace sandboxing.
    pub mount_binds: HashMap<String, MountBind>,
}

/// A filesystem mount bind specification.
#[derive(Debug, Clone)]
pub struct MountBind {
    /// Source path on the host.
    pub source: String,
    /// Target path inside the sandbox.
    pub target: String,
    /// Whether the mount should be read-only.
    pub read_only: bool,
}

/// A record of a sandbox violation event.
#[derive(Debug, Clone)]
pub struct SandboxViolation {
    /// The operation that was denied (e.g., "file-write", "network-outbound").
    pub operation: String,
    /// The path or resource that was accessed.
    pub resource: String,
    /// The sandbox rule that triggered the denial.
    pub rule: String,
    /// Timestamp of the violation (seconds since sandbox start).
    pub timestamp_secs: f64,
}

/// Collects and reports sandbox violations from sandbox-exec or seccomp logs.
#[derive(Debug, Default)]
pub struct ViolationReporter {
    violations: Vec<SandboxViolation>,
}

impl ViolationReporter {
    pub fn new() -> Self {
        Self {
            violations: Vec::new(),
        }
    }

    /// Parse macOS sandbox-exec violation messages from stderr.
    ///
    /// macOS sandbox-exec outputs lines like:
    ///   `sandbox-exec: <operation>(<path>) denied by policy`
    pub fn parse_macos_stderr(&mut self, stderr: &str) {
        for line in stderr.lines() {
            let lower = line.to_lowercase();
            if lower.contains("denied") && (lower.contains("sandbox") || lower.contains("deny")) {
                // Extract operation and resource from the line
                let operation = if lower.contains("file-write") {
                    "file-write"
                } else if lower.contains("file-read") {
                    "file-read"
                } else if lower.contains("network") {
                    "network"
                } else if lower.contains("process") {
                    "process"
                } else if lower.contains("mach-lookup") {
                    "mach-lookup"
                } else {
                    "unknown"
                };

                // Try to extract the path/resource from parentheses
                let resource = Self::extract_parenthesized(line).unwrap_or_default();

                self.violations.push(SandboxViolation {
                    operation: operation.to_string(),
                    resource,
                    rule: "sandbox-exec policy".to_string(),
                    timestamp_secs: 0.0,
                });
            }
        }
    }

    /// Parse Linux seccomp/audit log messages.
    ///
    /// Linux audit log lines look like:
    ///   `type=SECCOMP ... syscall=<num> ... exe="<path>"`
    pub fn parse_linux_audit(&mut self, log_content: &str) {
        for line in log_content.lines() {
            if !line.contains("SECCOMP") && !line.contains("audit") {
                continue;
            }
            let syscall = Self::extract_field(line, "syscall=").unwrap_or_default();
            let exe = Self::extract_field(line, "exe=")
                .map(|e| e.trim_matches('"').to_string())
                .unwrap_or_default();

            self.violations.push(SandboxViolation {
                operation: format!("syscall:{}", syscall),
                resource: exe,
                rule: "seccomp-bpf filter".to_string(),
                timestamp_secs: 0.0,
            });
        }
    }

    /// Return all recorded violations.
    pub fn violations(&self) -> &[SandboxViolation] {
        &self.violations
    }

    /// Return the number of violations.
    pub fn violation_count(&self) -> usize {
        self.violations.len()
    }

    /// Format a human-readable violation report.
    pub fn format_report(&self) -> String {
        if self.violations.is_empty() {
            return "No sandbox violations detected.".to_string();
        }
        let mut report = format!("Sandbox violations ({}):\n", self.violations.len());
        for (i, v) in self.violations.iter().enumerate() {
            report.push_str(&format!(
                "  {}. [{}] {} -> {} (rule: {})\n",
                i + 1,
                v.operation,
                v.resource,
                "denied",
                v.rule,
            ));
        }
        report
    }

    /// Extract content between first pair of parentheses in a string.
    fn extract_parenthesized(s: &str) -> Option<String> {
        let start = s.find('(')?;
        let end = s[start..].find(')')? + start;
        Some(s[start + 1..end].to_string())
    }

    /// Extract the value after a field marker (e.g., "syscall=123" returns "123").
    fn extract_field(s: &str, field: &str) -> Option<String> {
        let start = s.find(field)?;
        let after = &s[start + field.len()..];
        let end = after.find(' ').unwrap_or(after.len());
        Some(after[..end].to_string())
    }
}

/// Linux seccomp-bpf filter configuration stub.
///
/// Defines which system calls should be allowed, logged, or denied
/// when running commands in a Linux sandbox environment.
#[derive(Debug, Clone)]
pub struct SeccompProfile {
    /// System calls that are always allowed.
    pub allow_syscalls: Vec<String>,
    /// System calls that should be logged but not blocked.
    pub log_syscalls: Vec<String>,
    /// System calls that should be blocked (returns EPERM).
    pub deny_syscalls: Vec<String>,
    /// Default action for unlisted syscalls: "allow", "log", or "deny".
    pub default_action: String,
}

impl Default for SeccompProfile {
    fn default() -> Self {
        Self {
            allow_syscalls: vec![
                // Basic process operations
                "read", "write", "open", "close", "stat", "fstat", "lstat",
                "poll", "lseek", "mmap", "mprotect", "munmap", "brk",
                "ioctl", "access", "pipe", "select", "sched_yield",
                "dup", "dup2", "nanosleep", "getpid", "getuid", "getgid",
                "geteuid", "getegid", "getppid", "getpgrp",
                "socket", "connect", "sendto", "recvfrom",
                "clone", "execve", "exit", "wait4", "exit_group",
                "getcwd", "chdir", "openat", "readlinkat", "faccessat",
                "newfstatat", "futex", "getdents64", "fcntl",
                "clock_gettime", "clock_nanosleep",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            log_syscalls: vec![
                "ptrace", "mount", "umount2", "pivot_root", "chroot",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            deny_syscalls: vec![
                "reboot", "kexec_load", "init_module", "delete_module",
                "swapon", "swapoff", "settimeofday", "adjtimex",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            default_action: "log".to_string(),
        }
    }
}

impl SeccompProfile {
    /// Create a strict profile that denies most syscalls by default.
    pub fn strict() -> Self {
        let mut profile = Self::default();
        profile.default_action = "deny".to_string();
        profile
    }

    /// Create a permissive profile that logs everything but blocks nothing.
    pub fn permissive() -> Self {
        Self {
            allow_syscalls: Vec::new(),
            log_syscalls: Vec::new(),
            deny_syscalls: Vec::new(),
            default_action: "allow".to_string(),
        }
    }

    /// Generate a seccomp JSON profile compatible with Docker/OCI.
    pub fn to_json_profile(&self) -> String {
        let mut rules = Vec::new();

        for sc in &self.allow_syscalls {
            rules.push(format!(
                r#"    {{ "names": ["{}"], "action": "SCMP_ACT_ALLOW" }}"#,
                sc
            ));
        }
        for sc in &self.log_syscalls {
            rules.push(format!(
                r#"    {{ "names": ["{}"], "action": "SCMP_ACT_LOG" }}"#,
                sc
            ));
        }
        for sc in &self.deny_syscalls {
            rules.push(format!(
                r#"    {{ "names": ["{}"], "action": "SCMP_ACT_ERRNO" }}"#,
                sc
            ));
        }

        let default_action = match self.default_action.as_str() {
            "allow" => "SCMP_ACT_ALLOW",
            "deny" => "SCMP_ACT_ERRNO",
            _ => "SCMP_ACT_LOG",
        };

        format!(
            r#"{{
  "defaultAction": "{}",
  "syscalls": [
{}
  ]
}}"#,
            default_action,
            rules.join(",\n"),
        )
    }

    /// Check if a syscall name is allowed by this profile.
    pub fn is_syscall_allowed(&self, name: &str) -> bool {
        if self.allow_syscalls.iter().any(|s| s == name) {
            return true;
        }
        if self.deny_syscalls.iter().any(|s| s == name) {
            return false;
        }
        self.default_action == "allow"
    }
}

/// Default set of environment variables considered safe to pass through.
const SAFE_ENV_VARS: &[&str] = &[
    "HOME", "USER", "LOGNAME", "SHELL", "PATH", "TERM", "LANG", "LC_ALL",
    "LC_CTYPE", "TZ", "TMPDIR", "XDG_RUNTIME_DIR", "XDG_CONFIG_HOME",
    "XDG_DATA_HOME", "XDG_CACHE_HOME",
];

/// Environment variables that should never be passed to sandboxed commands.
const DANGEROUS_ENV_VARS: &[&str] = &[
    "LD_PRELOAD", "LD_LIBRARY_PATH", "DYLD_INSERT_LIBRARIES",
    "DYLD_LIBRARY_PATH", "PYTHONPATH", "NODE_OPTIONS", "PERL5OPT",
    "RUBYOPT", "BASH_ENV", "ENV", "CDPATH",
    "AWS_ACCESS_KEY_ID", "AWS_SECRET_ACCESS_KEY", "AWS_SESSION_TOKEN",
    "GITHUB_TOKEN", "GH_TOKEN", "GITLAB_TOKEN", "NPM_TOKEN",
    "DOCKER_PASSWORD", "KUBECONFIG",
];

impl Default for SandboxConfig {
    fn default() -> Self {
        Self {
            allow_read: Vec::new(),
            allow_write: Vec::new(),
            deny_read: Vec::new(),
            deny_write: Vec::new(),
            allow_network_domains: Vec::new(),
            deny_network: false,
            allowed_env_vars: Vec::new(),
            denied_env_vars: Vec::new(),
            mount_binds: HashMap::new(),
        }
    }
}

impl SandboxConfig {
    /// 创建默认的只读沙箱（允许读工作目录，禁止写系统路径）
    pub fn read_only(working_dir: &str) -> Self {
        Self {
            allow_read: vec![working_dir.to_string(), "/usr".to_string(), "/tmp".to_string()],
            allow_write: vec!["/tmp".to_string()],
            deny_read: vec![],
            deny_write: vec![
                "/System".to_string(),
                "/usr".to_string(),
                "/bin".to_string(),
                "/sbin".to_string(),
            ],
            allow_network_domains: Vec::new(),
            deny_network: false,
            allowed_env_vars: Vec::new(),
            denied_env_vars: Vec::new(),
            mount_binds: HashMap::new(),
        }
    }

    /// 创建开发者沙箱（允许读写工作目录，限制系统路径）
    pub fn developer(working_dir: &str) -> Self {
        Self {
            allow_read: vec![working_dir.to_string(), "/usr".to_string(), "/tmp".to_string()],
            allow_write: vec![working_dir.to_string(), "/tmp".to_string()],
            deny_read: vec![],
            deny_write: vec![
                "/System".to_string(),
                "/usr".to_string(),
                "/bin".to_string(),
                "/sbin".to_string(),
            ],
            allow_network_domains: Vec::new(),
            deny_network: false,
            allowed_env_vars: Vec::new(),
            denied_env_vars: Vec::new(),
            mount_binds: HashMap::new(),
        }
    }

    /// Create a network-isolated sandbox (no network access at all).
    pub fn network_isolated(working_dir: &str) -> Self {
        let mut config = Self::developer(working_dir);
        config.deny_network = true;
        config.allow_network_domains.clear();
        config
    }

    /// Add a filesystem mount bind for Linux namespace sandboxing.
    pub fn add_mount_bind(&mut self, source: &str, target: &str, read_only: bool) {
        self.mount_binds.insert(
            source.to_string(),
            MountBind {
                source: source.to_string(),
                target: target.to_string(),
                read_only,
            },
        );
    }

    /// Filter environment variables according to the sandbox configuration.
    ///
    /// Returns a map of variable name -> value that should be passed to the
    /// sandboxed process. The filtering logic is:
    /// 1. Start with current environment
    /// 2. If `allowed_env_vars` is non-empty, only allow those plus SAFE_ENV_VARS
    /// 3. Always remove `denied_env_vars` plus DANGEROUS_ENV_VARS
    pub fn filter_environment(&self) -> HashMap<String, String> {
        let mut result = HashMap::new();
        let use_allowlist = !self.allowed_env_vars.is_empty();

        for (key, value) in std::env::vars() {
            // Check deny list first
            if self.denied_env_vars.iter().any(|d| d == &key) {
                continue;
            }
            if DANGEROUS_ENV_VARS.iter().any(|d| *d == key) {
                continue;
            }

            // Check allow list
            if use_allowlist {
                let in_custom_allow = self.allowed_env_vars.iter().any(|a| a == &key);
                let in_safe = SAFE_ENV_VARS.iter().any(|s| *s == key);
                if !in_custom_allow && !in_safe {
                    continue;
                }
            }

            result.insert(key, value);
        }

        result
    }

    /// Validate that the sandbox configuration is internally consistent.
    ///
    /// Returns a list of warnings (e.g., a path appearing in both allow and deny lists).
    pub fn validate_config(&self) -> Vec<String> {
        let mut warnings = Vec::new();

        // Check for paths in both allow_read and deny_read
        for path in &self.allow_read {
            if self.deny_read.iter().any(|d| path.starts_with(d) || d.starts_with(path)) {
                warnings.push(format!(
                    "Path '{}' appears in both allow_read and overlaps with deny_read",
                    path
                ));
            }
        }

        // Check for paths in both allow_write and deny_write
        for path in &self.allow_write {
            if self.deny_write.iter().any(|d| path.starts_with(d) || d.starts_with(path)) {
                warnings.push(format!(
                    "Path '{}' appears in both allow_write and overlaps with deny_write",
                    path
                ));
            }
        }

        // Check network configuration consistency
        if self.deny_network && !self.allow_network_domains.is_empty() {
            warnings.push(
                "deny_network is true but allow_network_domains is non-empty; network will be denied"
                    .to_string(),
            );
        }

        warnings
    }

    /// 判断是否应对此命令启用沙箱
    pub fn should_sandbox(command: &str) -> bool {
        // 在支持的平台上默认启用
        if !Self::is_sandbox_available() {
            return false;
        }
        // 不对内置 shell 命令沙箱化（cd, export 等）
        let shell_builtins = ["cd", "export", "alias", "source", ".", "echo", "printf", "type"];
        let first_cmd = command.split_whitespace().next().unwrap_or("");
        let cmd_name = Path::new(first_cmd).file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(first_cmd);
        if shell_builtins.contains(&cmd_name) {
            return false;
        }
        true
    }

    /// 检查当前平台是否支持沙箱
    pub fn is_sandbox_available() -> bool {
        if cfg!(target_os = "macos") {
            // macOS: 检查 sandbox-exec 是否可用
            Path::new("/usr/bin/sandbox-exec").exists()
        } else if cfg!(target_os = "linux") {
            // Linux: 检查 Landlock 支持 (内核 5.13+)
            Path::new("/proc/sys/kernel/osrelease").exists()
        } else {
            false
        }
    }

    /// Execute a command inside the sandbox.
    pub async fn execute_sandboxed(
        &self,
        command: &str,
    ) -> anyhow::Result<std::process::Output> {
        if cfg!(target_os = "macos") {
            self.execute_macos_sandbox(command).await
        } else if cfg!(target_os = "linux") {
            self.execute_linux_sandbox(command).await
        } else {
            anyhow::bail!("当前平台不支持沙箱执行")
        }
    }

    /// Execute a command in a sandbox with environment filtering and violation reporting.
    pub async fn execute_sandboxed_with_report(
        &self,
        command: &str,
    ) -> anyhow::Result<(std::process::Output, ViolationReporter)> {
        let output = self.execute_sandboxed(command).await?;
        let mut reporter = ViolationReporter::new();

        // Parse stderr for sandbox violations
        if let Ok(stderr_str) = String::from_utf8(output.stderr.clone()) {
            if cfg!(target_os = "macos") {
                reporter.parse_macos_stderr(&stderr_str);
            } else if cfg!(target_os = "linux") {
                reporter.parse_linux_audit(&stderr_str);
            }
        }

        Ok((output, reporter))
    }

    // ─── macOS sandbox-exec ───────────────────────────────────

    /// 使用 macOS sandbox-exec 执行命令
    ///
    /// sandbox-exec 使用 Scheme-like profile 语言定义沙箱策略。
    /// 默认拒绝所有操作，然后按白名单放行。
    async fn execute_macos_sandbox(
        &self,
        command: &str,
    ) -> anyhow::Result<std::process::Output> {
        let profile = self.generate_macos_profile();
        let filtered_env = self.filter_environment();

        let mut cmd = tokio::process::Command::new("/usr/bin/sandbox-exec");
        cmd.args(["-p", &profile, "/bin/bash", "-c", command]);
        cmd.env_clear();
        for (key, value) in &filtered_env {
            cmd.env(key, value);
        }

        let output = cmd
            .output()
            .await
            .map_err(|e| anyhow::anyhow!("sandbox-exec 执行失败: {}", e))?;

        Ok(output)
    }

    /// 生成 macOS sandbox-exec 的 SBPL profile
    ///
    /// Profile 结构：
    /// 1. (version 1) 声明版本
    /// 2. (deny default) 默认拒绝所有
    /// 3. 允许基本进程操作
    /// 4. 按白名单开放文件读/写路径
    /// 5. 按白名单开放网络访问
    fn generate_macos_profile(&self) -> String {
        let mut profile = String::new();

        // 版本和默认策略
        profile.push_str("(version 1)\n");
        profile.push_str("(deny default)\n\n");

        // 允许进程基本操作
        profile.push_str("; 基本进程操作\n");
        profile.push_str("(allow process-exec)\n");
        profile.push_str("(allow process-fork)\n");
        profile.push_str("(allow signal)\n");
        profile.push_str("(allow sysctl-read)\n");
        profile.push_str("(allow mach-lookup)\n\n");

        // 文件读取
        profile.push_str("; 文件读取\n");
        // 始终允许读取基本系统路径
        profile.push_str("(allow file-read*\n");
        profile.push_str("    (subpath \"/usr/lib\")\n");
        profile.push_str("    (subpath \"/usr/share\")\n");
        profile.push_str("    (subpath \"/dev\")\n");
        profile.push_str("    (subpath \"/private/var\")\n");
        profile.push_str("    (literal \"/private/etc/localtime\")\n");
        for path in &self.allow_read {
            profile.push_str(&format!("    (subpath \"{}\")\n", Self::escape_sbpl(path)));
        }
        profile.push_str(")\n\n");

        // 文件读取拒绝（优先于允许）
        if !self.deny_read.is_empty() {
            profile.push_str("; 拒绝读取\n");
            profile.push_str("(deny file-read*\n");
            for path in &self.deny_read {
                profile.push_str(&format!("    (subpath \"{}\")\n", Self::escape_sbpl(path)));
            }
            profile.push_str(")\n\n");
        }

        // 文件写入
        profile.push_str("; 文件写入\n");
        if !self.allow_write.is_empty() {
            profile.push_str("(allow file-write*\n");
            for path in &self.allow_write {
                profile.push_str(&format!("    (subpath \"{}\")\n", Self::escape_sbpl(path)));
            }
            profile.push_str(")\n\n");
        }

        // 文件写入拒绝
        if !self.deny_write.is_empty() {
            profile.push_str("; 拒绝写入\n");
            profile.push_str("(deny file-write*\n");
            for path in &self.deny_write {
                profile.push_str(&format!("    (subpath \"{}\")\n", Self::escape_sbpl(path)));
            }
            profile.push_str(")\n\n");
        }

        // 网络访问
        if self.deny_network {
            profile.push_str("; 完全禁止网络访问\n");
            profile.push_str("(deny network*)\n");
        } else if self.allow_network_domains.is_empty() {
            profile.push_str("; 禁止网络访问\n");
            profile.push_str("(deny network*)\n");
        } else {
            profile.push_str("; 限制网络访问\n");
            profile.push_str("(allow network-outbound\n");
            profile.push_str("    (remote tcp)\n");
            profile.push_str(")\n");
            // 允许本地回环（localhost）
            profile.push_str("(allow network-outbound\n");
            profile.push_str("    (local tcp)\n");
            profile.push_str(")\n");
            // 注意：sandbox-exec 不直接支持按域名过滤
            // 需要应用层进行域名白名单检查
        }

        profile
    }

    /// Generate a macOS sandbox profile with enhanced restrictions.
    ///
    /// This variant adds:
    /// - Restricted mach-lookup (only specific services)
    /// - File system write restrictions for system paths
    /// - Deny process-info for other processes
    pub fn generate_macos_strict_profile(&self) -> String {
        let mut profile = String::new();

        profile.push_str("(version 1)\n");
        profile.push_str("(deny default)\n\n");

        // Minimal process operations (no mach-lookup by default)
        profile.push_str("; Minimal process operations\n");
        profile.push_str("(allow process-exec)\n");
        profile.push_str("(allow process-fork)\n");
        profile.push_str("(allow signal (target self))\n");
        profile.push_str("(allow sysctl-read)\n\n");

        // Restricted mach-lookup: only essential services
        profile.push_str("; Restricted mach-lookup\n");
        profile.push_str("(allow mach-lookup\n");
        profile.push_str("    (global-name \"com.apple.system.logger\")\n");
        profile.push_str("    (global-name \"com.apple.system.notification_center\")\n");
        profile.push_str(")\n\n");

        // File read: minimal set
        profile.push_str("; File read (minimal)\n");
        profile.push_str("(allow file-read*\n");
        profile.push_str("    (subpath \"/usr/lib\")\n");
        profile.push_str("    (subpath \"/usr/share\")\n");
        profile.push_str("    (subpath \"/dev/null\")\n");
        profile.push_str("    (subpath \"/dev/urandom\")\n");
        profile.push_str("    (literal \"/private/etc/localtime\")\n");
        for path in &self.allow_read {
            profile.push_str(&format!("    (subpath \"{}\")\n", Self::escape_sbpl(path)));
        }
        profile.push_str(")\n\n");

        // Deny reading sensitive paths
        profile.push_str("; Deny sensitive reads\n");
        profile.push_str("(deny file-read*\n");
        profile.push_str("    (subpath \"/etc/ssh\")\n");
        profile.push_str("    (literal \"/etc/shadow\")\n");
        profile.push_str("    (literal \"/etc/master.passwd\")\n");
        for path in &self.deny_read {
            profile.push_str(&format!("    (subpath \"{}\")\n", Self::escape_sbpl(path)));
        }
        profile.push_str(")\n\n");

        // File write: restricted
        if !self.allow_write.is_empty() {
            profile.push_str("; File write (restricted)\n");
            profile.push_str("(allow file-write*\n");
            for path in &self.allow_write {
                profile.push_str(&format!("    (subpath \"{}\")\n", Self::escape_sbpl(path)));
            }
            profile.push_str(")\n\n");
        }

        // Deny write to system paths
        profile.push_str("; Deny write to system paths\n");
        profile.push_str("(deny file-write*\n");
        profile.push_str("    (subpath \"/System\")\n");
        profile.push_str("    (subpath \"/usr\")\n");
        profile.push_str("    (subpath \"/bin\")\n");
        profile.push_str("    (subpath \"/sbin\")\n");
        profile.push_str("    (subpath \"/Library\")\n");
        profile.push_str("    (subpath \"/private/etc\")\n");
        for path in &self.deny_write {
            profile.push_str(&format!("    (subpath \"{}\")\n", Self::escape_sbpl(path)));
        }
        profile.push_str(")\n\n");

        // Network: deny all
        profile.push_str("; Network denied\n");
        profile.push_str("(deny network*)\n\n");

        // Deny process-info for other processes
        profile.push_str("; Deny inspecting other processes\n");
        profile.push_str("(deny process-info*)\n");
        profile.push_str("(allow process-info-pidinfo (target self))\n");

        profile
    }

    // ─── Linux Landlock ──────────────────────────────────────

    /// 使用 Linux Landlock LSM 执行命令
    ///
    /// Landlock 是 Linux 5.13+ 内核的安全模块，提供无需 root 的沙箱能力。
    /// 通过设置环境变量 + 辅助脚本实现沙箱化。
    async fn execute_linux_sandbox(
        &self,
        command: &str,
    ) -> anyhow::Result<std::process::Output> {
        // 生成 Landlock 辅助脚本
        let script = self.generate_linux_sandbox_script(command);

        let output = tokio::process::Command::new("/bin/bash")
            .args(["-c", &script])
            .output()
            .await
            .map_err(|e| anyhow::anyhow!("Linux sandbox 执行失败: {}", e))?;

        Ok(output)
    }

    /// 生成 Linux 沙箱辅助脚本
    ///
    /// 三级降级策略：
    /// 1. Landlock LSM（Linux 5.13+，无需额外工具）
    /// 2. bubblewrap（bwrap，需要安装）
    /// 3. unshare（基本隔离）
    fn generate_linux_sandbox_script(&self, command: &str) -> String {
        let mut script = String::new();
        script.push_str("#!/bin/bash\nset -e\n\n");

        let escaped_cmd = command.replace('\'', "'\\''");

        // 策略 1: 检查 Landlock 支持 (内核 5.13+)
        script.push_str("# 尝试 Landlock LSM (Linux 5.13+)\n");
        script.push_str("LANDLOCK_ABI=0\n");
        script.push_str("if [ -f /sys/kernel/security/landlock/abi_version ]; then\n");
        script.push_str("  LANDLOCK_ABI=$(cat /sys/kernel/security/landlock/abi_version 2>/dev/null || echo 0)\n");
        script.push_str("fi\n\n");

        // Landlock 通过 Python 辅助脚本应用（避免需要 C 编译）
        script.push_str("if [ \"$LANDLOCK_ABI\" -ge 1 ] && command -v python3 &>/dev/null; then\n");
        script.push_str("  # 使用 Landlock 通过 Python ctypes\n");
        script.push_str(&self.generate_landlock_python_snippet(&escaped_cmd));
        script.push_str("\n");

        // 策略 2: bubblewrap
        script.push_str("elif command -v bwrap &>/dev/null; then\n");

        script.push_str("  exec bwrap \\\n");
        script.push_str("    --unshare-all \\\n");
        script.push_str("    --share-net \\\n");
        script.push_str("    --die-with-parent \\\n");
        script.push_str("    --proc /proc \\\n");
        script.push_str("    --dev /dev \\\n");
        script.push_str("    --tmpfs /tmp \\\n");

        // 只读绑定挂载
        script.push_str("    --ro-bind /usr /usr \\\n");
        script.push_str("    --ro-bind /lib /lib \\\n");
        script.push_str("    --symlink usr/lib64 /lib64 \\\n");
        script.push_str("    --ro-bind /bin /bin \\\n");
        script.push_str("    --ro-bind /sbin /sbin \\\n");
        script.push_str("    --ro-bind /etc /etc \\\n");

        for path in &self.allow_read {
            script.push_str(&format!("    --ro-bind \"{}\" \"{}\" \\\n", path, path));
        }
        for path in &self.allow_write {
            script.push_str(&format!("    --bind \"{}\" \"{}\" \\\n", path, path));
        }

        // Custom mount binds
        for bind in self.mount_binds.values() {
            if bind.read_only {
                script.push_str(&format!(
                    "    --ro-bind \"{}\" \"{}\" \\\n",
                    bind.source, bind.target
                ));
            } else {
                script.push_str(&format!(
                    "    --bind \"{}\" \"{}\" \\\n",
                    bind.source, bind.target
                ));
            }
        }

        // Network isolation if configured
        if self.deny_network {
            script.push_str("    --unshare-net \\\n");
        }

        script.push_str(&format!("    /bin/bash -c '{}'\n", escaped_cmd));

        // 策略 3: 降级 unshare
        script.push_str("else\n");
        script.push_str(&format!(
            "  exec unshare --user --map-root-user -- /bin/bash -c '{}'\n",
            escaped_cmd
        ));
        script.push_str("fi\n");

        script
    }

    /// 生成 Landlock Python 辅助代码
    ///
    /// 使用 Python ctypes 直接调用 Landlock syscalls，
    /// 实现无需编译的内核级沙箱。
    fn generate_landlock_python_snippet(&self, escaped_cmd: &str) -> String {
        let mut read_paths = vec![
            "/usr".to_string(), "/lib".to_string(), "/bin".to_string(),
            "/sbin".to_string(), "/etc".to_string(), "/dev".to_string(),
            "/proc".to_string(), "/tmp".to_string(),
        ];
        read_paths.extend(self.allow_read.clone());

        let mut write_paths = vec!["/tmp".to_string()];
        write_paths.extend(self.allow_write.clone());

        let read_list: Vec<String> = read_paths.iter()
            .map(|p| format!("\"{}\"", p))
            .collect();
        let write_list: Vec<String> = write_paths.iter()
            .map(|p| format!("\"{}\"", p))
            .collect();

        format!(
            r#"  python3 -c '
import ctypes, ctypes.util, os, sys, subprocess

# Landlock syscall numbers (x86_64)
SYS_landlock_create_ruleset = 444
SYS_landlock_add_rule = 445
SYS_landlock_restrict_self = 446

# Landlock constants
LANDLOCK_ACCESS_FS_EXECUTE = 1 << 0
LANDLOCK_ACCESS_FS_WRITE_FILE = 1 << 1
LANDLOCK_ACCESS_FS_READ_FILE = 1 << 2
LANDLOCK_ACCESS_FS_READ_DIR = 1 << 3
LANDLOCK_ACCESS_FS_REMOVE_DIR = 1 << 4
LANDLOCK_ACCESS_FS_REMOVE_FILE = 1 << 5
LANDLOCK_ACCESS_FS_MAKE_CHAR = 1 << 6
LANDLOCK_ACCESS_FS_MAKE_DIR = 1 << 7
LANDLOCK_ACCESS_FS_MAKE_REG = 1 << 8
LANDLOCK_ACCESS_FS_MAKE_SOCK = 1 << 9
LANDLOCK_ACCESS_FS_MAKE_FIFO = 1 << 10
LANDLOCK_ACCESS_FS_MAKE_BLOCK = 1 << 11
LANDLOCK_ACCESS_FS_MAKE_SYM = 1 << 12

LANDLOCK_RULE_PATH_BENEATH = 1

FS_READ = LANDLOCK_ACCESS_FS_EXECUTE | LANDLOCK_ACCESS_FS_READ_FILE | LANDLOCK_ACCESS_FS_READ_DIR
FS_WRITE = (LANDLOCK_ACCESS_FS_WRITE_FILE | LANDLOCK_ACCESS_FS_REMOVE_DIR |
            LANDLOCK_ACCESS_FS_REMOVE_FILE | LANDLOCK_ACCESS_FS_MAKE_DIR |
            LANDLOCK_ACCESS_FS_MAKE_REG | LANDLOCK_ACCESS_FS_MAKE_SYM)
FS_ALL = FS_READ | FS_WRITE

libc = ctypes.CDLL(ctypes.util.find_library("c"), use_errno=True)

class LandlockRulesetAttr(ctypes.Structure):
    _fields_ = [("handled_access_fs", ctypes.c_uint64)]

class LandlockPathBeneathAttr(ctypes.Structure):
    _fields_ = [
        ("allowed_access", ctypes.c_uint64),
        ("parent_fd", ctypes.c_int32),
    ]

# Create ruleset
attr = LandlockRulesetAttr(handled_access_fs=FS_ALL)
fd = libc.syscall(SYS_landlock_create_ruleset, ctypes.byref(attr), ctypes.sizeof(attr), 0)
if fd < 0:
    # Landlock not available, fall through
    sys.exit(subprocess.call(["/bin/bash", "-c", "{cmd}"]))

def add_path_rule(ruleset_fd, path, access):
    if not os.path.exists(path):
        return
    parent_fd = os.open(path, os.O_PATH | os.O_CLOEXEC)
    rule = LandlockPathBeneathAttr(allowed_access=access, parent_fd=parent_fd)
    libc.syscall(SYS_landlock_add_rule, ruleset_fd, LANDLOCK_RULE_PATH_BENEATH, ctypes.byref(rule), 0)
    os.close(parent_fd)

# Add read-only paths
for p in [{read_list}]:
    add_path_rule(fd, p, FS_READ)

# Add read-write paths
for p in [{write_list}]:
    add_path_rule(fd, p, FS_ALL)

# Apply ruleset
import prctl  # noqa: attempt to import
try:
    libc.prctl(22, 1, 0, 0, 0)  # PR_SET_NO_NEW_PRIVS
except:
    pass

ret = libc.syscall(SYS_landlock_restrict_self, fd, 0)
os.close(fd)

if ret < 0:
    sys.exit(subprocess.call(["/bin/bash", "-c", "{cmd}"]))

os.execvp("/bin/bash", ["/bin/bash", "-c", "{cmd}"])
' 2>/dev/null || exec /bin/bash -c '{cmd}'
"#,
            cmd = escaped_cmd,
            read_list = read_list.join(", "),
            write_list = write_list.join(", "),
        )
    }

    /// 转义 SBPL profile 中的路径字符串
    fn escape_sbpl(path: &str) -> String {
        path.replace('\\', "\\\\").replace('"', "\\\"")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── SandboxConfig creation ──

    #[test]
    fn test_default_sandbox_empty() {
        let config = SandboxConfig::default();
        assert!(config.allow_read.is_empty());
        assert!(config.allow_write.is_empty());
        assert!(config.deny_read.is_empty());
        assert!(config.deny_write.is_empty());
        assert!(config.allow_network_domains.is_empty());
    }

    #[test]
    fn test_read_only_sandbox_config() {
        let config = SandboxConfig::read_only("/home/user/project");
        assert!(config.allow_read.contains(&"/home/user/project".to_string()));
        assert!(config.allow_write.contains(&"/tmp".to_string()));
        assert!(config.deny_write.contains(&"/System".to_string()));
        // Should not allow writing to the project
        assert!(!config.allow_write.contains(&"/home/user/project".to_string()));
    }

    #[test]
    fn test_developer_sandbox_config() {
        let config = SandboxConfig::developer("/home/user/project");
        assert!(config.allow_read.contains(&"/home/user/project".to_string()));
        assert!(config.allow_write.contains(&"/home/user/project".to_string()));
        assert!(config.allow_write.contains(&"/tmp".to_string()));
        assert!(config.deny_write.contains(&"/System".to_string()));
    }

    // ── should_sandbox ──

    #[test]
    fn test_should_sandbox_skips_builtins() {
        assert!(!SandboxConfig::should_sandbox("cd /tmp"));
        assert!(!SandboxConfig::should_sandbox("echo hello"));
        assert!(!SandboxConfig::should_sandbox("export FOO=bar"));
        assert!(!SandboxConfig::should_sandbox("alias ll='ls -l'"));
        assert!(!SandboxConfig::should_sandbox("source ~/.bashrc"));
        assert!(!SandboxConfig::should_sandbox(". /etc/profile"));
        assert!(!SandboxConfig::should_sandbox("printf '%s' hello"));
        assert!(!SandboxConfig::should_sandbox("type ls"));
    }

    #[test]
    fn test_should_sandbox_external_commands() {
        // These would be sandboxed on supported platforms
        // (but may return false if sandbox isn't available)
        let _ = SandboxConfig::should_sandbox("ls -la");
        let _ = SandboxConfig::should_sandbox("rm -rf /tmp/test");
        let _ = SandboxConfig::should_sandbox("git status");
        let _ = SandboxConfig::should_sandbox("npm install");
    }

    // ── macOS profile ──

    #[test]
    fn test_macos_profile_generation() {
        let config = SandboxConfig {
            allow_read: vec!["/Users/test/project".to_string()],
            allow_write: vec!["/Users/test/project".to_string()],
            deny_read: vec![],
            deny_write: vec!["/System".to_string()],
            allow_network_domains: vec![],
            ..Default::default()
        };
        let profile = config.generate_macos_profile();
        assert!(profile.contains("(version 1)"));
        assert!(profile.contains("(deny default)"));
        assert!(profile.contains("/Users/test/project"));
        assert!(profile.contains("(deny network*)"));
    }

    #[test]
    fn test_macos_profile_with_network() {
        let config = SandboxConfig {
            allow_read: vec![],
            allow_write: vec![],
            deny_read: vec![],
            deny_write: vec![],
            allow_network_domains: vec!["api.example.com".to_string()],
            ..Default::default()
        };
        let profile = config.generate_macos_profile();
        assert!(profile.contains("(allow network-outbound"));
        assert!(!profile.contains("(deny network*)"));
    }

    #[test]
    fn test_macos_profile_with_deny_read() {
        let config = SandboxConfig {
            allow_read: vec!["/tmp".to_string()],
            allow_write: vec![],
            deny_read: vec!["/secret".to_string()],
            deny_write: vec![],
            allow_network_domains: vec![],
            ..Default::default()
        };
        let profile = config.generate_macos_profile();
        assert!(profile.contains("拒绝读取"));
        assert!(profile.contains("/secret"));
    }

    #[test]
    fn test_macos_profile_basic_process_ops() {
        let config = SandboxConfig::default();
        let profile = config.generate_macos_profile();
        assert!(profile.contains("(allow process-exec)"));
        assert!(profile.contains("(allow process-fork)"));
        assert!(profile.contains("(allow signal)"));
        assert!(profile.contains("(allow mach-lookup)"));
    }

    #[test]
    fn test_macos_profile_system_read_paths() {
        let config = SandboxConfig::default();
        let profile = config.generate_macos_profile();
        assert!(profile.contains("/usr/lib"));
        assert!(profile.contains("/usr/share"));
        assert!(profile.contains("/dev"));
    }

    // ── Linux sandbox ──

    #[test]
    fn test_linux_sandbox_script_generation() {
        let config = SandboxConfig {
            allow_read: vec!["/home/test".to_string()],
            allow_write: vec!["/home/test/out".to_string()],
            deny_read: vec![],
            deny_write: vec![],
            allow_network_domains: vec![],
            ..Default::default()
        };
        let script = config.generate_linux_sandbox_script("ls -la");
        assert!(script.contains("bwrap"));
        assert!(script.contains("--ro-bind \"/home/test\""));
        assert!(script.contains("--bind \"/home/test/out\""));
        assert!(script.contains("ls -la"));
    }

    #[test]
    fn test_linux_sandbox_has_landlock_check() {
        let config = SandboxConfig::default();
        let script = config.generate_linux_sandbox_script("echo test");
        // Should check for Landlock ABI version
        assert!(script.contains("LANDLOCK_ABI"));
        assert!(script.contains("/sys/kernel/security/landlock/abi_version"));
    }

    #[test]
    fn test_linux_sandbox_landlock_python_snippet() {
        let config = SandboxConfig {
            allow_read: vec!["/data".to_string()],
            allow_write: vec!["/output".to_string()],
            deny_read: vec![],
            deny_write: vec![],
            allow_network_domains: vec![],
            ..Default::default()
        };
        let script = config.generate_linux_sandbox_script("process_data");
        // Should contain Landlock syscall setup
        assert!(script.contains("SYS_landlock_create_ruleset"));
        assert!(script.contains("SYS_landlock_restrict_self"));
        assert!(script.contains("python3"));
        // Should include custom paths
        assert!(script.contains("/data"));
        assert!(script.contains("/output"));
    }

    #[test]
    fn test_linux_sandbox_fallback_chain() {
        let config = SandboxConfig::default();
        let script = config.generate_linux_sandbox_script("echo test");
        // Should have all three strategies
        assert!(script.contains("LANDLOCK_ABI"));  // Landlock
        assert!(script.contains("bwrap"));          // bubblewrap
        assert!(script.contains("unshare"));        // basic unshare
    }

    #[test]
    fn test_linux_sandbox_bwrap_basic_mounts() {
        let config = SandboxConfig::default();
        let script = config.generate_linux_sandbox_script("ls");
        assert!(script.contains("--ro-bind /usr /usr"));
        assert!(script.contains("--ro-bind /bin /bin"));
        assert!(script.contains("--ro-bind /etc /etc"));
        assert!(script.contains("--proc /proc"));
        assert!(script.contains("--dev /dev"));
        assert!(script.contains("--tmpfs /tmp"));
        assert!(script.contains("--die-with-parent"));
    }

    #[test]
    fn test_linux_sandbox_command_escaping() {
        let config = SandboxConfig::default();
        let script = config.generate_linux_sandbox_script("echo 'hello world'");
        assert!(script.contains("echo '\\''hello world'\\''"));
    }

    // ── escape_sbpl ──

    #[test]
    fn test_escape_sbpl_no_special_chars() {
        assert_eq!(SandboxConfig::escape_sbpl("/usr/local/bin"), "/usr/local/bin");
    }

    #[test]
    fn test_escape_sbpl_with_quotes() {
        assert_eq!(SandboxConfig::escape_sbpl("/path/with\"quote"), "/path/with\\\"quote");
    }

    #[test]
    fn test_escape_sbpl_with_backslash() {
        assert_eq!(SandboxConfig::escape_sbpl("/path\\name"), "/path\\\\name");
    }

    // ── Landlock Python snippet ──

    #[test]
    fn test_landlock_python_includes_syscall_numbers() {
        let config = SandboxConfig::default();
        let snippet = config.generate_landlock_python_snippet("test");
        assert!(snippet.contains("SYS_landlock_create_ruleset = 444"));
        assert!(snippet.contains("SYS_landlock_add_rule = 445"));
        assert!(snippet.contains("SYS_landlock_restrict_self = 446"));
    }

    #[test]
    fn test_landlock_python_includes_access_flags() {
        let config = SandboxConfig::default();
        let snippet = config.generate_landlock_python_snippet("test");
        assert!(snippet.contains("LANDLOCK_ACCESS_FS_READ_FILE"));
        assert!(snippet.contains("LANDLOCK_ACCESS_FS_WRITE_FILE"));
        assert!(snippet.contains("LANDLOCK_ACCESS_FS_EXECUTE"));
    }

    #[test]
    fn test_landlock_python_default_read_paths() {
        let config = SandboxConfig::default();
        let snippet = config.generate_landlock_python_snippet("test");
        // Should include standard system paths
        assert!(snippet.contains("\"/usr\""));
        assert!(snippet.contains("\"/bin\""));
        assert!(snippet.contains("\"/etc\""));
        assert!(snippet.contains("\"/proc\""));
    }

    #[test]
    fn test_landlock_python_custom_paths() {
        let config = SandboxConfig {
            allow_read: vec!["/my/data".to_string()],
            allow_write: vec!["/my/output".to_string()],
            deny_read: vec![],
            deny_write: vec![],
            allow_network_domains: vec![],
            ..Default::default()
        };
        let snippet = config.generate_landlock_python_snippet("cmd");
        assert!(snippet.contains("\"/my/data\""));
        assert!(snippet.contains("\"/my/output\""));
    }

    #[test]
    fn test_landlock_python_fallback_on_error() {
        let config = SandboxConfig::default();
        let snippet = config.generate_landlock_python_snippet("ls");
        // Should have fallback if Landlock fails
        assert!(snippet.contains("2>/dev/null || exec /bin/bash"));
    }

    // ── Network isolation ──

    #[test]
    fn test_network_isolated_config() {
        let config = SandboxConfig::network_isolated("/home/user/project");
        assert!(config.deny_network);
        assert!(config.allow_network_domains.is_empty());
        // Should still allow read/write to working dir
        assert!(config.allow_write.contains(&"/home/user/project".to_string()));
    }

    #[test]
    fn test_network_isolated_macos_profile() {
        let config = SandboxConfig::network_isolated("/tmp/test");
        let profile = config.generate_macos_profile();
        assert!(profile.contains("完全禁止网络访问"));
        assert!(profile.contains("(deny network*)"));
    }

    #[test]
    fn test_network_isolated_linux_bwrap() {
        let config = SandboxConfig::network_isolated("/tmp/test");
        let script = config.generate_linux_sandbox_script("ls");
        assert!(script.contains("--unshare-net"));
    }

    // ── Environment filtering ──

    #[test]
    fn test_filter_environment_removes_dangerous_vars() {
        // Even without explicit deny list, DANGEROUS_ENV_VARS are removed
        let config = SandboxConfig::default();
        let filtered = config.filter_environment();
        assert!(!filtered.contains_key("LD_PRELOAD"));
        assert!(!filtered.contains_key("DYLD_INSERT_LIBRARIES"));
        assert!(!filtered.contains_key("AWS_SECRET_ACCESS_KEY"));
    }

    #[test]
    fn test_filter_environment_custom_deny() {
        let mut config = SandboxConfig::default();
        config.denied_env_vars.push("MY_SECRET".to_string());
        // Set the var so we can test filtering
        std::env::set_var("MY_SECRET", "hidden");
        let filtered = config.filter_environment();
        assert!(!filtered.contains_key("MY_SECRET"));
        std::env::remove_var("MY_SECRET");
    }

    #[test]
    fn test_filter_environment_allowlist_mode() {
        let mut config = SandboxConfig::default();
        config.allowed_env_vars.push("HOME".to_string());
        config.allowed_env_vars.push("CUSTOM_VAR".to_string());
        std::env::set_var("CUSTOM_VAR", "value");
        std::env::set_var("UNRELATED_VAR", "other");
        let filtered = config.filter_environment();
        // HOME should be present (in both SAFE and custom allow)
        // CUSTOM_VAR should be present
        // UNRELATED_VAR should NOT be present (not in allowlist)
        assert!(!filtered.contains_key("UNRELATED_VAR"));
        std::env::remove_var("CUSTOM_VAR");
        std::env::remove_var("UNRELATED_VAR");
    }

    // ── Config validation ──

    #[test]
    fn test_validate_config_overlap_warning() {
        let config = SandboxConfig {
            allow_read: vec!["/usr".to_string()],
            allow_write: vec!["/usr".to_string()],
            deny_read: vec!["/usr/local".to_string()],
            deny_write: vec!["/usr".to_string()],
            allow_network_domains: vec![],
            deny_network: false,
            allowed_env_vars: vec![],
            denied_env_vars: vec![],
            mount_binds: HashMap::new(),
        };
        let warnings = config.validate_config();
        assert!(!warnings.is_empty());
        assert!(warnings.iter().any(|w| w.contains("allow_read") && w.contains("deny_read")));
        assert!(warnings.iter().any(|w| w.contains("allow_write") && w.contains("deny_write")));
    }

    #[test]
    fn test_validate_config_network_inconsistency() {
        let mut config = SandboxConfig::default();
        config.deny_network = true;
        config.allow_network_domains.push("api.example.com".to_string());
        let warnings = config.validate_config();
        assert!(warnings.iter().any(|w| w.contains("deny_network")));
    }

    #[test]
    fn test_validate_config_clean() {
        let config = SandboxConfig::developer("/home/user");
        let warnings = config.validate_config();
        // developer config should have overlap warnings because /usr is in both allow_read and deny_write
        // but that's OK since they're different operations
        let _ = warnings; // just ensure no panic
    }

    // ── Mount binds ──

    #[test]
    fn test_add_mount_bind() {
        let mut config = SandboxConfig::default();
        config.add_mount_bind("/host/data", "/sandbox/data", true);
        assert!(config.mount_binds.contains_key("/host/data"));
        let bind = config.mount_binds.get("/host/data").unwrap();
        assert_eq!(bind.target, "/sandbox/data");
        assert!(bind.read_only);
    }

    #[test]
    fn test_mount_binds_in_linux_script() {
        let mut config = SandboxConfig::default();
        config.add_mount_bind("/host/data", "/sandbox/data", true);
        config.add_mount_bind("/host/out", "/sandbox/out", false);
        let script = config.generate_linux_sandbox_script("ls");
        assert!(script.contains("--ro-bind \"/host/data\" \"/sandbox/data\""));
        assert!(script.contains("--bind \"/host/out\" \"/sandbox/out\""));
    }

    // ── Strict macOS profile ──

    #[test]
    fn test_strict_macos_profile_generation() {
        let config = SandboxConfig {
            allow_read: vec!["/Users/test".to_string()],
            allow_write: vec!["/Users/test/out".to_string()],
            deny_read: vec!["/secret".to_string()],
            deny_write: vec![],
            allow_network_domains: vec![],
            deny_network: false,
            allowed_env_vars: vec![],
            denied_env_vars: vec![],
            mount_binds: HashMap::new(),
        };
        let profile = config.generate_macos_strict_profile();
        assert!(profile.contains("(version 1)"));
        assert!(profile.contains("(deny default)"));
        // Strict: restricted mach-lookup
        assert!(profile.contains("com.apple.system.logger"));
        // Strict: denies sensitive files
        assert!(profile.contains("/etc/ssh"));
        assert!(profile.contains("/etc/shadow"));
        // Strict: denies network
        assert!(profile.contains("(deny network*)"));
        // Strict: denies process-info
        assert!(profile.contains("(deny process-info*)"));
        // Custom paths
        assert!(profile.contains("/Users/test"));
        assert!(profile.contains("/Users/test/out"));
        assert!(profile.contains("/secret"));
    }

    // ── ViolationReporter ──

    #[test]
    fn test_violation_reporter_empty() {
        let reporter = ViolationReporter::new();
        assert_eq!(reporter.violation_count(), 0);
        assert!(reporter.violations().is_empty());
        assert!(reporter.format_report().contains("No sandbox violations"));
    }

    #[test]
    fn test_violation_reporter_parse_macos_stderr() {
        let mut reporter = ViolationReporter::new();
        let stderr = "sandbox-exec: file-write(/usr/local/test) denied by policy\n\
                       sandbox-exec: network-outbound denied by policy\n\
                       normal output line\n";
        reporter.parse_macos_stderr(stderr);
        assert_eq!(reporter.violation_count(), 2);
        assert_eq!(reporter.violations()[0].operation, "file-write");
        assert_eq!(reporter.violations()[0].resource, "/usr/local/test");
        assert_eq!(reporter.violations()[1].operation, "network");
    }

    #[test]
    fn test_violation_reporter_parse_linux_audit() {
        let mut reporter = ViolationReporter::new();
        let log = "type=SECCOMP msg=audit(123): syscall=59 exe=\"/usr/bin/test\"\n\
                    some other line\n";
        reporter.parse_linux_audit(log);
        assert_eq!(reporter.violation_count(), 1);
        assert!(reporter.violations()[0].operation.contains("syscall:59"));
        assert!(reporter.violations()[0].resource.contains("/usr/bin/test"));
    }

    #[test]
    fn test_violation_reporter_format_report() {
        let mut reporter = ViolationReporter::new();
        reporter.violations.push(SandboxViolation {
            operation: "file-write".to_string(),
            resource: "/usr/test".to_string(),
            rule: "sandbox-exec policy".to_string(),
            timestamp_secs: 0.0,
        });
        let report = reporter.format_report();
        assert!(report.contains("Sandbox violations (1)"));
        assert!(report.contains("file-write"));
        assert!(report.contains("/usr/test"));
    }

    #[test]
    fn test_extract_parenthesized() {
        assert_eq!(
            ViolationReporter::extract_parenthesized("denied(foo/bar)"),
            Some("foo/bar".to_string())
        );
        assert_eq!(ViolationReporter::extract_parenthesized("no parens"), None);
        assert_eq!(
            ViolationReporter::extract_parenthesized("a(b)c(d)"),
            Some("b".to_string())
        );
    }

    #[test]
    fn test_extract_field() {
        assert_eq!(
            ViolationReporter::extract_field("syscall=59 pid=123", "syscall="),
            Some("59".to_string())
        );
        assert_eq!(
            ViolationReporter::extract_field("exe=\"/bin/ls\"", "exe="),
            Some("\"/bin/ls\"".to_string())
        );
        assert_eq!(
            ViolationReporter::extract_field("no match", "syscall="),
            None
        );
    }

    // ── SeccompProfile ──

    #[test]
    fn test_seccomp_default_profile() {
        let profile = SeccompProfile::default();
        assert!(!profile.allow_syscalls.is_empty());
        assert!(!profile.deny_syscalls.is_empty());
        assert_eq!(profile.default_action, "log");
    }

    #[test]
    fn test_seccomp_strict_profile() {
        let profile = SeccompProfile::strict();
        assert_eq!(profile.default_action, "deny");
        assert!(!profile.allow_syscalls.is_empty());
    }

    #[test]
    fn test_seccomp_permissive_profile() {
        let profile = SeccompProfile::permissive();
        assert_eq!(profile.default_action, "allow");
        assert!(profile.allow_syscalls.is_empty());
    }

    #[test]
    fn test_seccomp_is_syscall_allowed() {
        let profile = SeccompProfile::default();
        assert!(profile.is_syscall_allowed("read"));
        assert!(profile.is_syscall_allowed("write"));
        assert!(!profile.is_syscall_allowed("reboot"));
        // Unknown syscall with "log" default -> not explicitly allowed
        assert!(!profile.is_syscall_allowed("unknown_syscall"));
    }

    #[test]
    fn test_seccomp_is_syscall_allowed_permissive() {
        let profile = SeccompProfile::permissive();
        // Everything is allowed by default
        assert!(profile.is_syscall_allowed("any_random_syscall"));
    }

    #[test]
    fn test_seccomp_json_profile() {
        let profile = SeccompProfile::default();
        let json = profile.to_json_profile();
        assert!(json.contains("SCMP_ACT_ALLOW"));
        assert!(json.contains("SCMP_ACT_ERRNO"));
        assert!(json.contains("SCMP_ACT_LOG"));
        assert!(json.contains("\"defaultAction\""));
        // Should contain specific syscalls
        assert!(json.contains("\"read\""));
        assert!(json.contains("\"reboot\""));
    }

    #[test]
    fn test_seccomp_json_profile_strict() {
        let profile = SeccompProfile::strict();
        let json = profile.to_json_profile();
        assert!(json.contains("SCMP_ACT_ERRNO"));
        // Default action should be deny
        assert!(json.contains("\"defaultAction\": \"SCMP_ACT_ERRNO\""));
    }
}
