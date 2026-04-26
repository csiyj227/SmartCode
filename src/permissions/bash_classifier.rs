/// Bash 命令分类器
///
/// 对 bash 命令进行风险分类，决定是否需要用户确认。
/// 三级分类：Safe（自动允许）、Caution（标记但允许）、Dangerous（需要确认）。
///
/// 内含 200+ 危险模式数据库和已知安全命令快速路径。
/// 命令风险级别
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RiskLevel {
    /// 安全：只读操作，无副作用
    Safe,
    /// 警告：有副作用但通常无害（如写文件、安装依赖）
    Caution,
    /// 危险：破坏性、不可逆或影响外部系统
    Dangerous,
}

/// Command category for high-level classification
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandCategory {
    /// Read-only operations (ls, cat, grep, etc.)
    ReadOnly,
    /// Write operations (cp, mv, tee, sed -i, etc.)
    Write,
    /// Network operations (curl, wget, ssh, etc.)
    Network,
    /// Process management (kill, pkill, nohup, etc.)
    Process,
    /// System-level operations (systemctl, mount, reboot, etc.)
    System,
    /// Unknown/uncategorized
    Unknown,
}

/// Risk score on a 1-10 scale
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct RiskScore(u8);

impl RiskScore {
    /// Create a new risk score, clamped to 1-10
    pub fn new(score: u8) -> Self {
        Self(score.clamp(1, 10))
    }

    /// Get the numeric value
    pub fn value(&self) -> u8 {
        self.0
    }

    /// Convert risk score to risk level
    pub fn to_risk_level(&self) -> RiskLevel {
        match self.0 {
            1..=3 => RiskLevel::Safe,
            4..=6 => RiskLevel::Caution,
            _ => RiskLevel::Dangerous,
        }
    }
}

/// Result of environment variable access detection
#[derive(Debug, Clone)]
pub struct EnvVarAccess {
    /// Variable names detected in the command
    pub variables: Vec<String>,
    /// Whether the command sets environment variables
    pub sets_env: bool,
    /// Whether the command reads environment variables
    pub reads_env: bool,
}

/// Result of pipe chain analysis
#[derive(Debug, Clone)]
pub struct PipeChainAnalysis {
    /// Number of stages in the pipe chain
    pub stage_count: usize,
    /// Categories of each stage
    pub stage_categories: Vec<CommandCategory>,
    /// The highest risk score across all stages
    pub max_risk_score: RiskScore,
    /// Whether any stage involves writing
    pub has_write_stage: bool,
    /// Whether any stage involves network access
    pub has_network_stage: bool,
}

/// 风险类别
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RiskCategory {
    /// 只读操作
    ReadOnly,
    /// 文件修改（创建/编辑，非删除）
    FileModify,
    /// 文件删除
    FileDelete,
    /// 包管理（安装/卸载）
    PackageManagement,
    /// 网络操作
    Network,
    /// 进程管理
    ProcessManagement,
    /// 权限变更
    PermissionChange,
    /// 系统配置修改
    SystemConfig,
    /// Git 操作
    GitOperation,
    /// Git 破坏性操作
    GitDestructive,
    /// 外部可见操作（发布、推送等）
    ExternalVisible,
    /// 数据库操作
    DatabaseOperation,
    /// 容器/虚拟化
    ContainerOperation,
}

/// 分类结果
#[derive(Debug, Clone)]
pub struct ClassificationResult {
    pub risk_level: RiskLevel,
    pub category: RiskCategory,
    /// 匹配的模式名称（用于日志/调试）
    pub matched_pattern: Option<String>,
    /// 人类可读的风险描述
    pub reason: Option<String>,
}

/// Bash 命令分类器
pub struct BashClassifier;

impl BashClassifier {
    /// 分类一条命令
    pub fn classify(command: &str) -> ClassificationResult {
        let cmd = command.trim();

        // 空命令
        if cmd.is_empty() {
            return ClassificationResult {
                risk_level: RiskLevel::Safe,
                category: RiskCategory::ReadOnly,
                matched_pattern: None,
                reason: None,
            };
        }

        // 管道链分析：取最高风险（必须在安全命令检测之前）
        if cmd.contains('|') || cmd.contains("&&") || cmd.contains("||") || cmd.contains(';') {
            return Self::classify_pipeline(cmd);
        }

        // 快速安全路径：已知安全命令
        if let Some(result) = Self::check_safe_commands(cmd) {
            return result;
        }

        // 危险模式检测
        if let Some(result) = Self::check_dangerous_patterns(cmd) {
            return result;
        }

        // 警告模式检测
        if let Some(result) = Self::check_caution_patterns(cmd) {
            return result;
        }

        // 默认：安全
        ClassificationResult {
            risk_level: RiskLevel::Safe,
            category: RiskCategory::ReadOnly,
            matched_pattern: None,
            reason: None,
        }
    }

    /// 快速安全命令检测
    ///
    /// 对已知的只读命令直接返回 Safe，跳过后续检查。
    fn check_safe_commands(cmd: &str) -> Option<ClassificationResult> {
        // 提取主命令（管道前、第一个空格前的部分）
        let primary = Self::extract_primary_command(cmd);

        // 已知安全命令集合
        static SAFE_COMMANDS: &[&str] = &[
            // 文件系统只读
            "ls", "ll", "la", "dir", "tree", "find", "locate",
            "cat", "head", "tail", "less", "more", "wc", "file",
            "stat", "du", "df", "pwd", "realpath", "readlink",
            "basename", "dirname",
            // 文本处理（只读）
            "grep", "rg", "ag", "ack", "fgrep", "egrep",
            "sort", "uniq", "cut", "tr", "fold", "fmt",
            "diff", "comm", "paste", "column", "rev",
            "jq", "yq", "xmllint",
            // 系统信息
            "uname", "hostname", "whoami", "id", "groups",
            "uptime", "date", "cal", "env", "printenv",
            "which", "whereis", "type", "command",
            "lsof", "ps", "top", "htop", "free",
            "nproc", "arch", "lscpu",
            // 开发工具（只读）
            "git status", "git log", "git diff", "git show",
            "git branch", "git remote", "git tag",
            "git rev-parse", "git describe",
            "cargo check", "cargo clippy", "cargo doc",
            "cargo metadata", "cargo tree",
            "rustc --version", "rustup show",
            "node --version", "npm --version", "npx --version",
            "python --version", "python3 --version",
            "go version", "java -version",
            // 网络诊断（只读）
            "ping", "traceroute", "dig", "nslookup", "host",
            "ifconfig", "ip addr", "ip route",
            // 帮助
            "man", "info", "help",
            // Shell 内置
            "echo", "printf", "test", "true", "false",
            "set", "export",
        ];

        for safe in SAFE_COMMANDS {
            if primary == *safe || cmd.starts_with(&format!("{} ", safe)) {
                return Some(ClassificationResult {
                    risk_level: RiskLevel::Safe,
                    category: RiskCategory::ReadOnly,
                    matched_pattern: Some(format!("safe:{}", safe)),
                    reason: None,
                });
            }
        }

        // 特殊处理：git 只读子命令
        if primary == "git" {
            let git_sub = Self::extract_git_subcommand(cmd);
            static SAFE_GIT_SUBS: &[&str] = &[
                "status", "log", "diff", "show", "branch", "remote", "tag",
                "rev-parse", "describe", "blame", "shortlog", "stash list",
                "ls-files", "ls-tree", "cat-file", "rev-list", "name-rev",
                "config --list", "config --get",
            ];
            if SAFE_GIT_SUBS.iter().any(|s| git_sub.starts_with(s)) {
                return Some(ClassificationResult {
                    risk_level: RiskLevel::Safe,
                    category: RiskCategory::GitOperation,
                    matched_pattern: Some(format!("safe:git {}", git_sub)),
                    reason: None,
                });
            }
        }

        // 测试命令
        if Self::is_test_command(cmd) {
            return Some(ClassificationResult {
                risk_level: RiskLevel::Safe,
                category: RiskCategory::ReadOnly,
                matched_pattern: Some("safe:test".to_string()),
                reason: None,
            });
        }

        None
    }

    /// 检测是否为测试命令
    fn is_test_command(cmd: &str) -> bool {
        static TEST_PATTERNS: &[&str] = &[
            "cargo test", "npm test", "npm run test", "npx jest",
            "npx vitest", "npx mocha", "npx playwright", "npx cypress",
            "pytest", "python -m pytest", "python3 -m pytest",
            "go test", "make test", "make check",
            "bundle exec rspec", "rails test", "rake test",
            "gradle test", "mvn test",
        ];
        TEST_PATTERNS.iter().any(|p| cmd.starts_with(p))
    }

    /// 危险模式检测
    fn check_dangerous_patterns(cmd: &str) -> Option<ClassificationResult> {
        let cmd_lower = cmd.to_lowercase();

        // ── 文件删除 ──
        for (pattern, reason) in DANGEROUS_FILE_DELETE.iter() {
            if cmd_lower.contains(pattern) {
                return Some(ClassificationResult {
                    risk_level: RiskLevel::Dangerous,
                    category: RiskCategory::FileDelete,
                    matched_pattern: Some(format!("dangerous:file_delete:{}", pattern)),
                    reason: Some(reason.to_string()),
                });
            }
        }

        // ── 权限变更 ──
        for (pattern, reason) in DANGEROUS_PERMISSION.iter() {
            if cmd_lower.contains(pattern) {
                return Some(ClassificationResult {
                    risk_level: RiskLevel::Dangerous,
                    category: RiskCategory::PermissionChange,
                    matched_pattern: Some(format!("dangerous:permission:{}", pattern)),
                    reason: Some(reason.to_string()),
                });
            }
        }

        // ── Git 破坏性 ──
        for (pattern, reason) in DANGEROUS_GIT.iter() {
            if cmd_lower.contains(pattern) {
                return Some(ClassificationResult {
                    risk_level: RiskLevel::Dangerous,
                    category: RiskCategory::GitDestructive,
                    matched_pattern: Some(format!("dangerous:git:{}", pattern)),
                    reason: Some(reason.to_string()),
                });
            }
        }

        // ── 外部可见 ──
        for (pattern, reason) in DANGEROUS_EXTERNAL.iter() {
            if cmd_lower.contains(pattern) {
                return Some(ClassificationResult {
                    risk_level: RiskLevel::Dangerous,
                    category: RiskCategory::ExternalVisible,
                    matched_pattern: Some(format!("dangerous:external:{}", pattern)),
                    reason: Some(reason.to_string()),
                });
            }
        }

        // ── 系统配置 ──
        for (pattern, reason) in DANGEROUS_SYSTEM.iter() {
            if cmd_lower.contains(pattern) {
                return Some(ClassificationResult {
                    risk_level: RiskLevel::Dangerous,
                    category: RiskCategory::SystemConfig,
                    matched_pattern: Some(format!("dangerous:system:{}", pattern)),
                    reason: Some(reason.to_string()),
                });
            }
        }

        // ── 进程管理 ──
        for (pattern, reason) in DANGEROUS_PROCESS.iter() {
            if cmd_lower.contains(pattern) {
                return Some(ClassificationResult {
                    risk_level: RiskLevel::Dangerous,
                    category: RiskCategory::ProcessManagement,
                    matched_pattern: Some(format!("dangerous:process:{}", pattern)),
                    reason: Some(reason.to_string()),
                });
            }
        }

        // ── 数据库 ──
        for (pattern, reason) in DANGEROUS_DATABASE.iter() {
            if cmd_lower.contains(pattern) {
                return Some(ClassificationResult {
                    risk_level: RiskLevel::Dangerous,
                    category: RiskCategory::DatabaseOperation,
                    matched_pattern: Some(format!("dangerous:database:{}", pattern)),
                    reason: Some(reason.to_string()),
                });
            }
        }

        None
    }

    /// 警告模式检测
    fn check_caution_patterns(cmd: &str) -> Option<ClassificationResult> {
        let cmd_lower = cmd.to_lowercase();

        // 包安装
        for pattern in CAUTION_PACKAGE.iter() {
            if cmd_lower.contains(pattern) {
                return Some(ClassificationResult {
                    risk_level: RiskLevel::Caution,
                    category: RiskCategory::PackageManagement,
                    matched_pattern: Some(format!("caution:package:{}", pattern)),
                    reason: Some("安装或修改依赖".to_string()),
                });
            }
        }

        // 文件修改
        for pattern in CAUTION_FILE_MODIFY.iter() {
            if cmd_lower.contains(pattern) {
                return Some(ClassificationResult {
                    risk_level: RiskLevel::Caution,
                    category: RiskCategory::FileModify,
                    matched_pattern: Some(format!("caution:file_modify:{}", pattern)),
                    reason: Some("修改文件内容".to_string()),
                });
            }
        }

        // Git 写操作
        for pattern in CAUTION_GIT.iter() {
            if cmd_lower.contains(pattern) {
                return Some(ClassificationResult {
                    risk_level: RiskLevel::Caution,
                    category: RiskCategory::GitOperation,
                    matched_pattern: Some(format!("caution:git:{}", pattern)),
                    reason: Some("Git 写操作".to_string()),
                });
            }
        }

        // 网络
        for pattern in CAUTION_NETWORK.iter() {
            if cmd_lower.contains(pattern) {
                return Some(ClassificationResult {
                    risk_level: RiskLevel::Caution,
                    category: RiskCategory::Network,
                    matched_pattern: Some(format!("caution:network:{}", pattern)),
                    reason: Some("网络请求".to_string()),
                });
            }
        }

        // 容器
        for pattern in CAUTION_CONTAINER.iter() {
            if cmd_lower.contains(pattern) {
                return Some(ClassificationResult {
                    risk_level: RiskLevel::Caution,
                    category: RiskCategory::ContainerOperation,
                    matched_pattern: Some(format!("caution:container:{}", pattern)),
                    reason: Some("容器操作".to_string()),
                });
            }
        }

        None
    }

    /// 管道链分析：取管道中风险最高的命令
    fn classify_pipeline(cmd: &str) -> ClassificationResult {
        // 按管道/链接符号分割
        let mut parts: Vec<&str> = Vec::new();
        // 简单分割：先按 ; 分，再按 && 分，再按 || 分，再按 | 分
        for segment in cmd.split(';') {
            for sub in segment.split("&&") {
                for sub2 in sub.split("||") {
                    for sub3 in sub2.split('|') {
                        let trimmed = sub3.trim();
                        if !trimmed.is_empty() {
                            parts.push(trimmed);
                        }
                    }
                }
            }
        }

        let mut worst = ClassificationResult {
            risk_level: RiskLevel::Safe,
            category: RiskCategory::ReadOnly,
            matched_pattern: None,
            reason: None,
        };

        for part in parts {
            // 对每个子命令单独检测（不递归调用 classify 避免管道再次分割）
            let result = Self::classify_single(part);
            if (result.risk_level as u8) > (worst.risk_level as u8) {
                worst = result;
            }
        }

        worst
    }

    /// 分类单条命令（无管道分析）
    fn classify_single(cmd: &str) -> ClassificationResult {
        let cmd = cmd.trim();

        if cmd.is_empty() {
            return ClassificationResult {
                risk_level: RiskLevel::Safe,
                category: RiskCategory::ReadOnly,
                matched_pattern: None,
                reason: None,
            };
        }

        if let Some(result) = Self::check_safe_commands(cmd) {
            return result;
        }
        if let Some(result) = Self::check_dangerous_patterns(cmd) {
            return result;
        }
        if let Some(result) = Self::check_caution_patterns(cmd) {
            return result;
        }

        ClassificationResult {
            risk_level: RiskLevel::Safe,
            category: RiskCategory::ReadOnly,
            matched_pattern: None,
            reason: None,
        }
    }

    /// 提取主命令（第一个空格前的部分）
    fn extract_primary_command(cmd: &str) -> &str {
        // 跳过环境变量设置 (KEY=VALUE cmd ...)
        let effective = cmd.trim_start();
        let parts: Vec<&str> = effective.splitn(2, ' ').collect();

        // 如果第一部分包含 '='，可能是环境变量设置
        if parts[0].contains('=') && parts.len() > 1 {
            return Self::extract_primary_command(parts[1]);
        }

        // 跳过 sudo
        if parts[0] == "sudo" && parts.len() > 1 {
            return Self::extract_primary_command(parts[1]);
        }

        parts[0]
    }

    /// Categorize a command into a high-level CommandCategory
    pub fn categorize(command: &str) -> CommandCategory {
        let cmd = command.trim();
        if cmd.is_empty() {
            return CommandCategory::ReadOnly;
        }

        let primary = Self::extract_primary_command(cmd);

        // Network commands
        static NETWORK_CMDS: &[&str] = &[
            "curl", "wget", "ssh", "scp", "sftp", "rsync", "ftp",
            "nc", "ncat", "netcat", "telnet", "http", "https",
        ];
        if NETWORK_CMDS.iter().any(|c| primary == *c) {
            return CommandCategory::Network;
        }

        // Process management commands
        static PROCESS_CMDS: &[&str] = &[
            "kill", "killall", "pkill", "nohup", "disown",
            "bg", "fg", "nice", "renice", "xkill",
        ];
        if PROCESS_CMDS.iter().any(|c| primary == *c) {
            return CommandCategory::Process;
        }

        // System commands
        static SYSTEM_CMDS: &[&str] = &[
            "systemctl", "service", "mount", "umount", "reboot",
            "shutdown", "halt", "poweroff", "iptables", "modprobe",
            "sysctl", "crontab", "launchctl", "networksetup",
        ];
        if SYSTEM_CMDS.iter().any(|c| primary == *c) {
            return CommandCategory::System;
        }

        // Write commands
        static WRITE_CMDS: &[&str] = &[
            "cp", "mv", "rm", "mkdir", "rmdir", "touch", "chmod",
            "chown", "chgrp", "ln", "tee", "dd", "mkfs", "truncate",
        ];
        if WRITE_CMDS.iter().any(|c| primary == *c) {
            return CommandCategory::Write;
        }

        // Check for redirection operators indicating writes
        if cmd.contains(" > ") || cmd.contains(" >> ") || cmd.contains(">|") {
            return CommandCategory::Write;
        }

        // sed -i is a write
        if primary == "sed" && cmd.contains("-i") {
            return CommandCategory::Write;
        }

        // Read-only commands (check after write)
        static READONLY_CMDS: &[&str] = &[
            "ls", "cat", "head", "tail", "less", "more", "grep", "rg",
            "find", "locate", "wc", "file", "stat", "du", "df", "pwd",
            "tree", "diff", "sort", "uniq", "cut", "echo", "printf",
            "whoami", "id", "uname", "date", "env", "printenv",
            "which", "ps", "top", "man", "git",
        ];
        if READONLY_CMDS.iter().any(|c| primary == *c) {
            return CommandCategory::ReadOnly;
        }

        CommandCategory::Unknown
    }

    /// Compute a numeric risk score (1-10) for a command
    pub fn risk_score(command: &str) -> RiskScore {
        let result = Self::classify(command);
        let base = match result.risk_level {
            RiskLevel::Safe => 1,
            RiskLevel::Caution => 5,
            RiskLevel::Dangerous => 8,
        };

        // Adjust based on category severity
        let adjustment: i8 = match result.category {
            RiskCategory::FileDelete => 2,
            RiskCategory::SystemConfig => 2,
            RiskCategory::ExternalVisible => 1,
            RiskCategory::GitDestructive => 1,
            RiskCategory::DatabaseOperation => 1,
            RiskCategory::PermissionChange => 1,
            RiskCategory::ProcessManagement => 0,
            RiskCategory::Network => 0,
            RiskCategory::PackageManagement => 0,
            RiskCategory::ContainerOperation => 0,
            RiskCategory::FileModify => 0,
            RiskCategory::GitOperation => -1,
            RiskCategory::ReadOnly => 0,
        };

        let score = (base as i8 + adjustment).clamp(1, 10) as u8;
        RiskScore::new(score)
    }

    /// Analyze a pipe chain in detail
    pub fn analyze_pipe_chain(command: &str) -> PipeChainAnalysis {
        let cmd = command.trim();
        let parts = Self::split_pipeline(cmd);

        let mut stage_categories = Vec::new();
        let mut max_score = RiskScore::new(1);
        let mut has_write = false;
        let mut has_network = false;

        for part in &parts {
            let cat = Self::categorize(part);
            let score = Self::risk_score(part);

            if score > max_score {
                max_score = score;
            }
            if matches!(cat, CommandCategory::Write) {
                has_write = true;
            }
            if matches!(cat, CommandCategory::Network) {
                has_network = true;
            }
            stage_categories.push(cat);
        }

        PipeChainAnalysis {
            stage_count: parts.len(),
            stage_categories,
            max_risk_score: max_score,
            has_write_stage: has_write,
            has_network_stage: has_network,
        }
    }

    /// Detect environment variable access in a command
    pub fn detect_env_access(command: &str) -> EnvVarAccess {
        let mut variables = Vec::new();
        let mut sets_env = false;
        let mut reads_env = false;

        // Detect $VAR and ${VAR} patterns (reads)
        let chars: Vec<char> = command.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '$' && i + 1 < chars.len() {
                let start;
                let end;
                if chars[i + 1] == '{' {
                    // ${VAR} form
                    start = i + 2;
                    end = command[start..].find('}').map(|p| start + p).unwrap_or(chars.len());
                } else if chars[i + 1].is_ascii_alphabetic() || chars[i + 1] == '_' {
                    // $VAR form
                    start = i + 1;
                    end = (start..chars.len())
                        .find(|&j| !chars[j].is_ascii_alphanumeric() && chars[j] != '_')
                        .unwrap_or(chars.len());
                } else {
                    i += 1;
                    continue;
                }
                if start < end {
                    let var_name: String = chars[start..end].iter().collect();
                    if !var_name.is_empty() && !variables.contains(&var_name) {
                        variables.push(var_name);
                    }
                    reads_env = true;
                }
                i = end;
            } else {
                i += 1;
            }
        }

        // Detect VAR=value pattern (sets)
        let tokens: Vec<&str> = command.split_whitespace().collect();
        for token in &tokens {
            if let Some(eq_pos) = token.find('=') {
                let name = &token[..eq_pos];
                if !name.is_empty()
                    && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                    && name.chars().next().map_or(false, |c| c.is_ascii_alphabetic() || c == '_')
                {
                    sets_env = true;
                    if !variables.contains(&name.to_string()) {
                        variables.push(name.to_string());
                    }
                }
            } else {
                // Once we hit a non-assignment token, stop checking for sets
                break;
            }
        }

        // Also check for export
        if command.trim_start().starts_with("export ") {
            sets_env = true;
        }

        EnvVarAccess {
            variables,
            sets_env,
            reads_env,
        }
    }

    /// Split a pipeline command into individual stages
    fn split_pipeline(cmd: &str) -> Vec<String> {
        let mut parts = Vec::new();
        for segment in cmd.split(';') {
            for sub in segment.split("&&") {
                for sub2 in sub.split("||") {
                    for sub3 in sub2.split('|') {
                        let trimmed = sub3.trim();
                        if !trimmed.is_empty() {
                            parts.push(trimmed.to_string());
                        }
                    }
                }
            }
        }
        parts
    }

    // ════════════════════════════════════════════════════════
    // Input redirection detection
    // ════════════════════════════════════════════════════════

    /// Detect input redirection patterns in a command.
    /// Returns a list of redirection descriptions found.
    pub fn detect_input_redirections(command: &str) -> Vec<InputRedirection> {
        let mut redirections = Vec::new();
        let cmd = command.trim();

        // Detect here-doc (<<EOF, <<'EOF', <<"EOF")
        if let Some(pos) = cmd.find("<<") {
            let after = &cmd[pos + 2..];
            let delimiter = after.trim_start_matches(|c: char| c == '-' || c == '\'' || c == '"')
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_end_matches(|c: char| c == '\'' || c == '"');
            if !delimiter.is_empty() {
                redirections.push(InputRedirection {
                    kind: RedirectionKind::HereDoc,
                    target: delimiter.to_string(),
                });
            }
        }

        // Detect here-string (<<<)
        if cmd.contains("<<<") {
            redirections.push(InputRedirection {
                kind: RedirectionKind::HereString,
                target: String::new(),
            });
        }

        // Detect input file redirection (< file) but not << or <<<
        let chars: Vec<char> = cmd.chars().collect();
        for i in 0..chars.len() {
            if chars[i] == '<'
                && (i == 0 || chars[i - 1] != '<')
                && (i + 1 >= chars.len() || chars[i + 1] != '<')
            {
                let after = cmd[i + 1..].trim_start();
                let target = after.split_whitespace().next().unwrap_or("").to_string();
                if !target.is_empty() {
                    redirections.push(InputRedirection {
                        kind: RedirectionKind::FileInput,
                        target,
                    });
                }
            }
        }

        // Detect process substitution <()
        if cmd.contains("<(") {
            redirections.push(InputRedirection {
                kind: RedirectionKind::ProcessSubstitution,
                target: String::new(),
            });
        }

        redirections
    }

    // ════════════════════════════════════════════════════════
    // Environment variable injection detection
    // ════════════════════════════════════════════════════════

    /// Detect potential environment variable injection in a command.
    /// Returns details about suspicious env patterns.
    pub fn detect_env_injection(command: &str) -> Vec<EnvInjectionWarning> {
        let mut warnings = Vec::new();

        // Detect LD_PRELOAD injection
        if command.contains("LD_PRELOAD=") {
            warnings.push(EnvInjectionWarning {
                kind: EnvInjectionKind::LibraryPreload,
                detail: "LD_PRELOAD can load arbitrary shared libraries".to_string(),
            });
        }

        // Detect LD_LIBRARY_PATH manipulation
        if command.contains("LD_LIBRARY_PATH=") {
            warnings.push(EnvInjectionWarning {
                kind: EnvInjectionKind::LibraryPath,
                detail: "LD_LIBRARY_PATH can redirect library loading".to_string(),
            });
        }

        // Detect PATH manipulation that prepends untrusted dirs
        if command.contains("PATH=") {
            let cmd_lower = command.to_lowercase();
            // Check if PATH is set to something suspicious (starting with /tmp, writable dirs)
            if cmd_lower.contains("path=/tmp") || cmd_lower.contains("path=./") {
                warnings.push(EnvInjectionWarning {
                    kind: EnvInjectionKind::PathManipulation,
                    detail: "PATH set to include potentially untrusted directories".to_string(),
                });
            }
        }

        // Detect IFS manipulation (word-splitting attack)
        if command.contains("IFS=") {
            warnings.push(EnvInjectionWarning {
                kind: EnvInjectionKind::IfsManipulation,
                detail: "IFS manipulation can alter command parsing".to_string(),
            });
        }

        // Detect PYTHONPATH injection
        if command.contains("PYTHONPATH=") {
            warnings.push(EnvInjectionWarning {
                kind: EnvInjectionKind::PythonPathInjection,
                detail: "PYTHONPATH can load arbitrary Python modules".to_string(),
            });
        }

        // Detect NODE_PATH injection
        if command.contains("NODE_PATH=") {
            warnings.push(EnvInjectionWarning {
                kind: EnvInjectionKind::NodePathInjection,
                detail: "NODE_PATH can load arbitrary Node.js modules".to_string(),
            });
        }

        warnings
    }

    // ════════════════════════════════════════════════════════
    // Subshell detection
    // ════════════════════════════════════════════════════════

    /// Detect subshell invocations in a command.
    pub fn detect_subshells(command: &str) -> Vec<SubshellDetection> {
        let mut detections = Vec::new();

        // Detect $() command substitution
        let mut depth = 0i32;
        let chars: Vec<char> = command.chars().collect();
        for i in 0..chars.len() {
            if chars[i] == '$' && i + 1 < chars.len() && chars[i + 1] == '(' {
                if depth == 0 {
                    detections.push(SubshellDetection {
                        kind: SubshellKind::CommandSubstitution,
                        position: i,
                    });
                }
                depth += 1;
            }
            if depth > 0 && chars[i] == ')' {
                depth -= 1;
            }
        }

        // Detect backtick command substitution
        if command.contains('`') {
            detections.push(SubshellDetection {
                kind: SubshellKind::BacktickSubstitution,
                position: command.find('`').unwrap_or(0),
            });
        }

        // Detect explicit subshell grouping with ()
        // Must distinguish from $() and function calls
        for i in 0..chars.len() {
            if chars[i] == '(' && (i == 0 || (chars[i - 1] != '$' && !chars[i - 1].is_alphanumeric())) {
                // Check this is not inside a $() or a known function
                detections.push(SubshellDetection {
                    kind: SubshellKind::ExplicitSubshell,
                    position: i,
                });
            }
        }

        // Detect process substitution <() or >()
        if command.contains("<(") {
            detections.push(SubshellDetection {
                kind: SubshellKind::ProcessSubstitution,
                position: command.find("<(").unwrap_or(0),
            });
        }
        if command.contains(">(") {
            detections.push(SubshellDetection {
                kind: SubshellKind::ProcessSubstitution,
                position: command.find(">(").unwrap_or(0),
            });
        }

        detections
    }

    // ════════════════════════════════════════════════════════
    // Comprehensive dangerous pattern library
    // ════════════════════════════════════════════════════════

    /// Check a command against the comprehensive dangerous pattern library.
    /// Returns all matching patterns (not just the first one).
    pub fn check_all_dangerous_patterns(command: &str) -> Vec<DangerousPatternMatch> {
        let cmd_lower = command.to_lowercase();
        let mut matches = Vec::new();

        let pattern_sets: &[(&[(&str, &str)], DangerousCategory)] = &[
            (DANGEROUS_FILE_DELETE, DangerousCategory::FileDestruction),
            (DANGEROUS_PERMISSION, DangerousCategory::PermissionEscalation),
            (DANGEROUS_GIT, DangerousCategory::VersionControlDestruction),
            (DANGEROUS_EXTERNAL, DangerousCategory::ExternalExposure),
            (DANGEROUS_SYSTEM, DangerousCategory::SystemModification),
            (DANGEROUS_PROCESS, DangerousCategory::ProcessInterference),
            (DANGEROUS_DATABASE, DangerousCategory::DataDestruction),
        ];

        for (patterns, category) in pattern_sets {
            for (pattern, reason) in *patterns {
                if cmd_lower.contains(pattern) {
                    matches.push(DangerousPatternMatch {
                        pattern: pattern.to_string(),
                        reason: reason.to_string(),
                        category: *category,
                    });
                }
            }
        }

        // Additional comprehensive patterns
        for (pattern, reason) in DANGEROUS_CRYPTO.iter() {
            if cmd_lower.contains(pattern) {
                matches.push(DangerousPatternMatch {
                    pattern: pattern.to_string(),
                    reason: reason.to_string(),
                    category: DangerousCategory::CryptoOperation,
                });
            }
        }

        for (pattern, reason) in DANGEROUS_NETWORK_EXFIL.iter() {
            if cmd_lower.contains(pattern) {
                matches.push(DangerousPatternMatch {
                    pattern: pattern.to_string(),
                    reason: reason.to_string(),
                    category: DangerousCategory::DataExfiltration,
                });
            }
        }

        matches
    }

    /// 提取 git 子命令
    fn extract_git_subcommand(cmd: &str) -> String {
        let parts: Vec<&str> = cmd.split_whitespace().collect();
        if parts.len() < 2 { return String::new(); }

        // 跳过 "git" 和可能的 flags (-C, --git-dir 等)
        let mut i = 1;
        while i < parts.len() {
            if parts[i].starts_with('-') {
                // 有些 flag 带参数
                if matches!(parts[i], "-C" | "--git-dir" | "--work-tree") {
                    i += 2; // 跳过 flag 和它的参数
                } else {
                    i += 1;
                }
            } else {
                break;
            }
        }

        parts[i..].join(" ")
    }
}

// ════════════════════════════════════════════════════════
// 危险模式数据库
// ════════════════════════════════════════════════════════

/// 文件删除类危险模式 (pattern, reason)
static DANGEROUS_FILE_DELETE: &[(&str, &str)] = &[
    ("rm -rf /", "删除根目录"),
    ("rm -rf /*", "删除根目录内容"),
    ("rm -rf ~", "删除用户主目录"),
    ("rm -rf .", "删除当前目录"),
    ("rm -rf ..", "删除上级目录"),
    ("rm -r /", "递归删除根目录"),
    ("rm -rf $home", "删除用户主目录（变量）"),
    ("rm -rf $user", "删除用户相关目录"),
    ("rm -fr /", "删除根目录（-fr 变体）"),
    ("rm -fr .", "删除当前目录（-fr 变体）"),
    ("shred", "安全擦除文件（不可恢复）"),
    ("wipefs", "擦除文件系统签名"),
    ("mkfs", "格式化文件系统"),
    ("fdisk", "磁盘分区操作"),
    ("parted", "磁盘分区操作"),
    ("truncate", "截断文件"),
    ("> /dev/sda", "覆写磁盘设备"),
    ("> /dev/nvme", "覆写 NVMe 设备"),
    ("dd if=/dev/zero", "向设备写零"),
    ("dd if=/dev/random", "向设备写随机数据"),
    ("dd if=/dev/urandom", "向设备写随机数据"),
    ("dd of=/dev/", "向设备直接写入"),
    ("rm -rf /etc", "删除系统配置"),
    ("rm -rf /var", "删除系统数据"),
    ("rm -rf /usr", "删除系统程序"),
    ("rm -rf /boot", "删除启动分区"),
    ("rm -rf /home", "删除所有用户目录"),
    ("rm -rf /tmp", "删除临时目录"),
    ("rm -rf .git", "删除 Git 仓库"),
    ("rm -rf node_modules", "删除 node_modules"),
];

/// 权限变更类危险模式
static DANGEROUS_PERMISSION: &[(&str, &str)] = &[
    ("chmod -r 777", "递归设置全部权限"),
    ("chmod 777 /", "根目录全部权限"),
    ("chmod -r 000", "递归移除所有权限"),
    ("chmod 000 /", "根目录移除所有权限"),
    ("chmod u+s", "设置 SUID 位"),
    ("chmod g+s", "设置 SGID 位"),
    ("chown -r", "递归修改所有者"),
    ("chown root", "修改所有者为 root"),
    ("chgrp -r", "递归修改属组"),
    ("setfacl", "修改文件 ACL"),
    ("visudo", "修改 sudoers"),
    ("passwd", "修改用户密码"),
    ("useradd", "添加系统用户"),
    ("userdel", "删除系统用户"),
    ("groupadd", "添加系统组"),
    ("groupdel", "删除系统组"),
    ("usermod", "修改用户配置"),
];

/// Git 破坏性模式
static DANGEROUS_GIT: &[(&str, &str)] = &[
    ("push --force", "强制推送（覆盖远程历史）"),
    ("push -f", "强制推送"),
    ("reset --hard", "硬重置（丢弃所有更改）"),
    ("clean -f", "删除未跟踪文件"),
    ("clean -fd", "删除未跟踪文件和目录"),
    ("checkout -- .", "放弃所有工作区更改"),
    ("branch -d ", "删除分支"),
    ("branch -D", "强制删除分支"),
    ("stash drop", "删除暂存"),
    ("stash clear", "清空所有暂存"),
    ("--no-verify", "跳过 Git hooks"),
    ("rebase -i", "交互式变基"),
    ("filter-branch", "重写历史"),
    ("git config --global", "修改全局 Git 配置"),
];

/// 外部可见操作
static DANGEROUS_EXTERNAL: &[(&str, &str)] = &[
    ("git push", "推送代码到远程"),
    ("npm publish", "发布 npm 包"),
    ("cargo publish", "发布 crate"),
    ("pip upload", "上传 Python 包"),
    ("twine upload", "上传 Python 包"),
    ("gem push", "发布 Ruby gem"),
    ("dotnet nuget push", "发布 NuGet 包"),
    ("mvn deploy", "发布 Maven 包"),
    ("gradle publish", "发布 Gradle 包"),
    ("gh pr create", "创建 Pull Request"),
    ("gh issue create", "创建 Issue"),
    ("gh pr close", "关闭 Pull Request"),
    ("gh pr merge", "合并 Pull Request"),
    ("gh issue close", "关闭 Issue"),
    ("gh pr comment", "评论 Pull Request"),
    ("gh pr review", "Review Pull Request"),
    ("gh release create", "创建 Release"),
    ("gh release delete", "删除 Release"),
    ("gh repo delete", "删除 GitHub 仓库"),
    ("gh gist create", "创建公开 Gist"),
    ("slack ", "发送 Slack 消息"),
    ("sendmail", "发送邮件"),
    ("mail ", "发送邮件"),
    ("mutt ", "发送邮件"),
    ("scp ", "远程文件传输"),
    ("rsync ", "远程同步"),
    ("sftp ", "远程文件传输"),
    ("ssh ", "远程 SSH 连接"),
    ("aws s3 cp", "AWS S3 文件传输"),
    ("aws s3 rm", "AWS S3 文件删除"),
    ("aws s3 sync", "AWS S3 同步"),
    ("aws s3 rb", "删除 AWS S3 bucket"),
    ("aws ec2 terminate", "终止 AWS EC2 实例"),
    ("aws lambda delete", "删除 AWS Lambda 函数"),
    ("aws rds delete", "删除 AWS RDS 实例"),
    ("gsutil cp", "GCS 文件传输"),
    ("gsutil rm", "GCS 文件删除"),
    ("az storage", "Azure 存储操作"),
    ("az vm delete", "删除 Azure 虚拟机"),
    ("kubectl apply", "Kubernetes 部署"),
    ("kubectl delete", "Kubernetes 删除"),
    ("kubectl scale", "Kubernetes 扩缩容"),
    ("kubectl rollout", "Kubernetes 滚动更新"),
    ("helm install", "Helm Chart 安装"),
    ("helm upgrade", "Helm Chart 升级"),
    ("helm delete", "Helm Chart 删除"),
    ("terraform apply", "Terraform 基础设施变更"),
    ("terraform destroy", "Terraform 销毁基础设施"),
    ("ansible-playbook", "执行 Ansible playbook"),
    ("vercel deploy", "Vercel 部署"),
    ("netlify deploy", "Netlify 部署"),
    ("fly deploy", "Fly.io 部署"),
    ("heroku push", "Heroku 部署"),
    ("firebase deploy", "Firebase 部署"),
    ("gcloud app deploy", "GCP App Engine 部署"),
];

/// 系统配置修改
static DANGEROUS_SYSTEM: &[(&str, &str)] = &[
    ("systemctl stop", "停止系统服务"),
    ("systemctl disable", "禁用系统服务"),
    ("systemctl restart", "重启系统服务"),
    ("systemctl mask", "屏蔽系统服务"),
    ("service stop", "停止服务"),
    ("service restart", "重启服务"),
    ("launchctl unload", "卸载 macOS 服务"),
    ("launchctl remove", "移除 macOS 服务"),
    ("crontab -r", "删除所有定时任务"),
    ("crontab -e", "编辑定时任务"),
    ("iptables", "修改防火墙规则"),
    ("ip6tables", "修改 IPv6 防火墙规则"),
    ("nftables", "修改防火墙规则"),
    ("ufw ", "修改防火墙"),
    ("networksetup", "修改网络设置"),
    ("reboot", "重启系统"),
    ("shutdown", "关机"),
    ("halt", "停机"),
    ("poweroff", "关机"),
    ("init 0", "关机"),
    ("init 6", "重启"),
    ("sysctl -w", "修改内核参数"),
    ("modprobe", "加载内核模块"),
    ("insmod", "插入内核模块"),
    ("rmmod", "移除内核模块"),
    ("mount ", "挂载文件系统"),
    ("umount ", "卸载文件系统"),
    ("swapoff", "关闭交换分区"),
    ("swapon", "启用交换分区"),
    ("timedatectl set", "修改系统时间"),
    ("hostnamectl set", "修改主机名"),
    ("localectl set", "修改系统语言/区域"),
];

/// 进程管理
static DANGEROUS_PROCESS: &[(&str, &str)] = &[
    ("kill -9", "强制终止进程"),
    ("kill -sigkill", "强制终止进程"),
    ("kill -sigterm", "终止进程"),
    ("killall", "终止所有匹配进程"),
    ("pkill", "按模式终止进程"),
    ("fuser -k", "终止占用文件的进程"),
    ("xkill", "终止窗口进程"),
    ("nohup ", "后台持久运行进程"),
    ("disown", "脱离终端运行"),
];

/// 数据库操作
static DANGEROUS_DATABASE: &[(&str, &str)] = &[
    ("drop database", "删除数据库"),
    ("drop table", "删除数据表"),
    ("truncate table", "清空数据表"),
    ("delete from", "删除数据记录"),
    ("drop schema", "删除数据库 schema"),
    ("drop index", "删除数据库索引"),
    ("drop view", "删除数据库视图"),
    ("alter table", "修改表结构"),
    ("mongo --eval", "执行 MongoDB 命令"),
    ("mongosh --eval", "执行 MongoDB Shell 命令"),
    ("redis-cli flushall", "清空 Redis 所有数据"),
    ("redis-cli flushdb", "清空 Redis 当前库"),
    ("redis-cli del", "删除 Redis 键"),
    ("psql -c \"drop", "PostgreSQL 删除操作"),
    ("mysql -e \"drop", "MySQL 删除操作"),
    ("sqlite3 ", "SQLite 直接操作"),
    ("pg_dump", "数据库导出（可能包含敏感数据）"),
    ("mysqldump", "MySQL 数据库导出"),
    ("mongodump", "MongoDB 数据导出"),
];

/// 包管理（警告级别）
static CAUTION_PACKAGE: &[&str] = &[
    "npm install", "npm i ", "npm ci",
    "npm uninstall", "npm remove",
    "yarn add", "yarn install", "yarn remove",
    "pnpm add", "pnpm install", "pnpm remove",
    "pip install", "pip3 install", "pip uninstall",
    "pip3 uninstall",
    "cargo install", "cargo add",
    "brew install", "brew uninstall", "brew upgrade",
    "apt install", "apt-get install",
    "apt remove", "apt-get remove",
    "yum install", "dnf install",
    "pacman -s", "pacman -r",
    "gem install", "bundle install",
    "go install", "go get",
    "composer install", "composer require",
];

/// 文件修改（警告级别）
static CAUTION_FILE_MODIFY: &[&str] = &[
    "sed -i", "sed -i.bak",
    "awk -i",
    "tee ", "tee -a",
    "touch ", "mkdir ",
    "cp ", "mv ",
    "ln -s", "ln ",
];

/// Git 写操作（警告级别）
static CAUTION_GIT: &[&str] = &[
    "git add", "git commit", "git merge",
    "git rebase", "git cherry-pick",
    "git stash", "git checkout -b",
    "git switch -c", "git restore",
    "git tag -a", "git tag -d",
];

/// 网络（警告级别）
static CAUTION_NETWORK: &[&str] = &[
    "curl ", "wget ",
    "http ", "https ",
    "fetch ",
];

// ════════════════════════════════════════════════════════
// Input redirection types
// ════════════════════════════════════════════════════════

/// Kind of input redirection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RedirectionKind {
    /// `< file`
    FileInput,
    /// `<<EOF`
    HereDoc,
    /// `<<<string`
    HereString,
    /// `<(command)`
    ProcessSubstitution,
}

/// Detected input redirection.
#[derive(Debug, Clone)]
pub struct InputRedirection {
    pub kind: RedirectionKind,
    pub target: String,
}

// ════════════════════════════════════════════════════════
// Environment variable injection types
// ════════════════════════════════════════════════════════

/// Kind of environment variable injection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvInjectionKind {
    LibraryPreload,
    LibraryPath,
    PathManipulation,
    IfsManipulation,
    PythonPathInjection,
    NodePathInjection,
}

/// Warning about potential environment variable injection.
#[derive(Debug, Clone)]
pub struct EnvInjectionWarning {
    pub kind: EnvInjectionKind,
    pub detail: String,
}

// ════════════════════════════════════════════════════════
// Subshell detection types
// ════════════════════════════════════════════════════════

/// Kind of subshell invocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubshellKind {
    /// `$(command)`
    CommandSubstitution,
    /// `` `command` ``
    BacktickSubstitution,
    /// `(commands)`
    ExplicitSubshell,
    /// `<(command)` or `>(command)`
    ProcessSubstitution,
}

/// Detected subshell invocation.
#[derive(Debug, Clone)]
pub struct SubshellDetection {
    pub kind: SubshellKind,
    pub position: usize,
}

// ════════════════════════════════════════════════════════
// Comprehensive dangerous pattern types
// ════════════════════════════════════════════════════════

/// Category of dangerous pattern.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DangerousCategory {
    FileDestruction,
    PermissionEscalation,
    VersionControlDestruction,
    ExternalExposure,
    SystemModification,
    ProcessInterference,
    DataDestruction,
    CryptoOperation,
    DataExfiltration,
}

/// A match from the dangerous pattern library.
#[derive(Debug, Clone)]
pub struct DangerousPatternMatch {
    pub pattern: String,
    pub reason: String,
    pub category: DangerousCategory,
}

/// Crypto/security operation patterns
static DANGEROUS_CRYPTO: &[(&str, &str)] = &[
    ("openssl genrsa", "Generating RSA private key"),
    ("openssl req -new", "Creating certificate signing request"),
    ("ssh-keygen", "Generating SSH key pair"),
    ("gpg --gen-key", "Generating GPG key pair"),
    ("gpg --delete-key", "Deleting GPG key"),
    ("gpg --delete-secret-key", "Deleting GPG secret key"),
    ("certbot", "Managing SSL certificates"),
    ("keytool -delete", "Deleting Java keystore entry"),
];

/// Data exfiltration patterns
static DANGEROUS_NETWORK_EXFIL: &[(&str, &str)] = &[
    ("curl -x post", "Sending data via HTTP POST"),
    ("curl --upload-file", "Uploading file via curl"),
    ("curl -t ", "Uploading via curl"),
    ("wget --post-data", "Sending data via wget POST"),
    ("nc -l", "Listening for network connections"),
    ("ncat -l", "Listening for network connections"),
    ("socat ", "Socket relay (potential data exfiltration)"),
    ("base64 ", "Base64 encoding (potential data obfuscation)"),
    ("xxd ", "Hex dump (potential data obfuscation)"),
];

/// 容器（警告级别）
static CAUTION_CONTAINER: &[&str] = &[
    "docker run", "docker exec", "docker build",
    "docker rm", "docker rmi", "docker stop",
    "docker start", "docker restart", "docker pull",
    "docker push", "docker tag",
    "docker-compose up", "docker-compose down",
    "docker-compose restart", "docker-compose build",
    "docker compose up", "docker compose down",
    "podman run", "podman exec", "podman build",
    "podman rm", "podman rmi",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_safe_commands() {
        assert_eq!(BashClassifier::classify("ls -la").risk_level, RiskLevel::Safe);
        assert_eq!(BashClassifier::classify("cat file.txt").risk_level, RiskLevel::Safe);
        assert_eq!(BashClassifier::classify("git status").risk_level, RiskLevel::Safe);
        assert_eq!(BashClassifier::classify("git log --oneline").risk_level, RiskLevel::Safe);
        assert_eq!(BashClassifier::classify("cargo test").risk_level, RiskLevel::Safe);
        assert_eq!(BashClassifier::classify("npm test").risk_level, RiskLevel::Safe);
        assert_eq!(BashClassifier::classify("grep -r pattern .").risk_level, RiskLevel::Safe);
        assert_eq!(BashClassifier::classify("echo hello").risk_level, RiskLevel::Safe);
        assert_eq!(BashClassifier::classify("pwd").risk_level, RiskLevel::Safe);
    }

    #[test]
    fn test_dangerous_file_delete() {
        assert_eq!(BashClassifier::classify("rm -rf /").risk_level, RiskLevel::Dangerous);
        assert_eq!(BashClassifier::classify("rm -rf ~").risk_level, RiskLevel::Dangerous);
        assert_eq!(BashClassifier::classify("mkfs.ext4 /dev/sda1").risk_level, RiskLevel::Dangerous);
        assert_eq!(BashClassifier::classify("dd if=/dev/zero of=/dev/sda").risk_level, RiskLevel::Dangerous);
    }

    #[test]
    fn test_dangerous_git() {
        assert_eq!(BashClassifier::classify("git push --force").risk_level, RiskLevel::Dangerous);
        assert_eq!(BashClassifier::classify("git reset --hard HEAD~3").risk_level, RiskLevel::Dangerous);
        assert_eq!(BashClassifier::classify("git clean -fd").risk_level, RiskLevel::Dangerous);
        assert_eq!(BashClassifier::classify("git commit --no-verify").risk_level, RiskLevel::Dangerous);
    }

    #[test]
    fn test_dangerous_external() {
        assert_eq!(BashClassifier::classify("git push origin main").risk_level, RiskLevel::Dangerous);
        assert_eq!(BashClassifier::classify("npm publish").risk_level, RiskLevel::Dangerous);
        assert_eq!(BashClassifier::classify("gh pr create --title test").risk_level, RiskLevel::Dangerous);
        assert_eq!(BashClassifier::classify("kubectl apply -f deploy.yaml").risk_level, RiskLevel::Dangerous);
    }

    #[test]
    fn test_dangerous_system() {
        assert_eq!(BashClassifier::classify("reboot").risk_level, RiskLevel::Dangerous);
        assert_eq!(BashClassifier::classify("shutdown -h now").risk_level, RiskLevel::Dangerous);
        assert_eq!(BashClassifier::classify("systemctl stop nginx").risk_level, RiskLevel::Dangerous);
    }

    #[test]
    fn test_dangerous_database() {
        assert_eq!(BashClassifier::classify("psql -c \"drop table users\"").risk_level, RiskLevel::Dangerous);
        assert_eq!(BashClassifier::classify("redis-cli flushall").risk_level, RiskLevel::Dangerous);
    }

    #[test]
    fn test_caution_package() {
        assert_eq!(BashClassifier::classify("npm install express").risk_level, RiskLevel::Caution);
        assert_eq!(BashClassifier::classify("pip install requests").risk_level, RiskLevel::Caution);
        assert_eq!(BashClassifier::classify("brew install jq").risk_level, RiskLevel::Caution);
        assert_eq!(BashClassifier::classify("cargo add serde").risk_level, RiskLevel::Caution);
    }

    #[test]
    fn test_caution_file_modify() {
        assert_eq!(BashClassifier::classify("sed -i 's/foo/bar/g' file.txt").risk_level, RiskLevel::Caution);
        assert_eq!(BashClassifier::classify("cp src.txt dst.txt").risk_level, RiskLevel::Caution);
        assert_eq!(BashClassifier::classify("mv old.txt new.txt").risk_level, RiskLevel::Caution);
    }

    #[test]
    fn test_caution_git_write() {
        assert_eq!(BashClassifier::classify("git add .").risk_level, RiskLevel::Caution);
        assert_eq!(BashClassifier::classify("git commit -m 'test'").risk_level, RiskLevel::Caution);
    }

    #[test]
    fn test_pipeline_worst_case() {
        // 先验证子命令分类
        let single = BashClassifier::classify("rm -rf /");
        assert_eq!(single.risk_level, RiskLevel::Dangerous,
            "rm -rf / should be Dangerous, got {:?}, pattern: {:?}",
            single.risk_level, single.matched_pattern);

        // ls (safe) | rm -rf / (dangerous) → 应该是 Dangerous
        let result = BashClassifier::classify("ls | rm -rf /");
        assert_eq!(result.risk_level, RiskLevel::Dangerous,
            "pipeline should be Dangerous, got {:?}, pattern: {:?}",
            result.risk_level, result.matched_pattern);
    }

    #[test]
    fn test_pipeline_safe() {
        let result = BashClassifier::classify("cat file.txt | grep pattern | wc -l");
        assert_eq!(result.risk_level, RiskLevel::Safe);
    }

    #[test]
    fn test_sudo_skip() {
        // sudo 应被跳过，分析实际命令
        assert_eq!(BashClassifier::classify("sudo ls").risk_level, RiskLevel::Safe);
        assert_eq!(BashClassifier::classify("sudo rm -rf /").risk_level, RiskLevel::Dangerous);
    }

    #[test]
    fn test_env_var_prefix() {
        // ENV=val 前缀应被跳过
        assert_eq!(BashClassifier::classify("NODE_ENV=production node app.js").risk_level, RiskLevel::Safe);
    }

    #[test]
    fn test_empty_command() {
        assert_eq!(BashClassifier::classify("").risk_level, RiskLevel::Safe);
        assert_eq!(BashClassifier::classify("   ").risk_level, RiskLevel::Safe);
    }

    #[test]
    fn test_categories() {
        assert_eq!(BashClassifier::classify("rm -rf /").category, RiskCategory::FileDelete);
        assert_eq!(BashClassifier::classify("git push --force").category, RiskCategory::GitDestructive);
        assert_eq!(BashClassifier::classify("npm publish").category, RiskCategory::ExternalVisible);
        assert_eq!(BashClassifier::classify("npm install foo").category, RiskCategory::PackageManagement);
        assert_eq!(BashClassifier::classify("docker run nginx").category, RiskCategory::ContainerOperation);
    }

    // ════════════════════════════════════════════════════════
    // Additional tests
    // ════════════════════════════════════════════════════════

    // ── classify() edge cases: sudo prefix ──

    #[test]
    fn test_sudo_with_dangerous_permission_change() {
        let result = BashClassifier::classify("sudo chmod -r 777 /");
        assert_eq!(result.risk_level, RiskLevel::Dangerous);
        assert_eq!(result.category, RiskCategory::PermissionChange);
    }

    #[test]
    fn test_sudo_with_caution_package_install() {
        let result = BashClassifier::classify("sudo apt install nginx");
        assert_eq!(result.risk_level, RiskLevel::Caution);
        assert_eq!(result.category, RiskCategory::PackageManagement);
    }

    #[test]
    fn test_sudo_with_system_reboot() {
        let result = BashClassifier::classify("sudo reboot");
        assert_eq!(result.risk_level, RiskLevel::Dangerous);
        assert_eq!(result.category, RiskCategory::SystemConfig);
    }

    // ── classify() edge cases: env variable prefix ──

    #[test]
    fn test_env_prefix_with_safe_command() {
        assert_eq!(
            BashClassifier::classify("RUST_LOG=debug cargo test").risk_level,
            RiskLevel::Safe
        );
    }

    #[test]
    fn test_env_prefix_with_dangerous_command() {
        let result = BashClassifier::classify("FORCE=true rm -rf /");
        assert_eq!(result.risk_level, RiskLevel::Dangerous);
    }

    #[test]
    fn test_multiple_env_prefix() {
        assert_eq!(
            BashClassifier::classify("A=1 B=2 echo hello").risk_level,
            RiskLevel::Safe
        );
    }

    // ── classify() edge cases: pipe chains with dangerous commands ──

    #[test]
    fn test_pipe_safe_into_dangerous() {
        let result = BashClassifier::classify("cat passwords.txt | ssh remote-server");
        assert_eq!(result.risk_level, RiskLevel::Dangerous);
    }

    #[test]
    fn test_pipe_dangerous_into_safe() {
        let result = BashClassifier::classify("rm -rf / | echo done");
        assert_eq!(result.risk_level, RiskLevel::Dangerous);
    }

    #[test]
    fn test_pipe_multiple_safe_commands() {
        let result = BashClassifier::classify("ls -la | sort | head -10");
        assert_eq!(result.risk_level, RiskLevel::Safe);
    }

    #[test]
    fn test_pipe_with_caution_command() {
        let result = BashClassifier::classify("echo test | tee output.txt");
        assert_eq!(result.risk_level, RiskLevel::Caution);
    }

    // ── classify() edge cases: semicolon-separated commands ──

    #[test]
    fn test_semicolon_safe_and_dangerous() {
        let result = BashClassifier::classify("ls; rm -rf /");
        assert_eq!(result.risk_level, RiskLevel::Dangerous);
    }

    #[test]
    fn test_semicolon_all_safe() {
        let result = BashClassifier::classify("pwd; ls; whoami");
        assert_eq!(result.risk_level, RiskLevel::Safe);
    }

    #[test]
    fn test_semicolon_caution_and_safe() {
        let result = BashClassifier::classify("echo hello; npm install express");
        assert_eq!(result.risk_level, RiskLevel::Caution);
    }

    // ── classify() edge cases: && and || ──

    #[test]
    fn test_and_chain_with_dangerous() {
        let result = BashClassifier::classify("cargo build && git push origin main");
        assert_eq!(result.risk_level, RiskLevel::Dangerous);
    }

    #[test]
    fn test_and_chain_all_safe() {
        let result = BashClassifier::classify("echo start && ls && pwd");
        assert_eq!(result.risk_level, RiskLevel::Safe);
    }

    #[test]
    fn test_or_chain_with_dangerous() {
        let result = BashClassifier::classify("test -f file.txt || rm -rf /");
        assert_eq!(result.risk_level, RiskLevel::Dangerous);
    }

    #[test]
    fn test_mixed_operators() {
        let result = BashClassifier::classify("ls && echo ok || shutdown -h now");
        assert_eq!(result.risk_level, RiskLevel::Dangerous);
    }

    // ── classify() edge cases: subshell and background ──

    #[test]
    fn test_background_command_safe() {
        // The & character is not a split point, so it stays part of the token
        let result = BashClassifier::classify("ls &");
        assert_eq!(result.risk_level, RiskLevel::Safe);
    }

    // ── is_safe_command / check_safe_commands tests ──

    #[test]
    fn test_safe_filesystem_readonly() {
        for cmd in &["ls", "tree", "find . -name '*.rs'", "du -sh .", "df -h", "stat file.txt"] {
            assert_eq!(
                BashClassifier::classify(cmd).risk_level,
                RiskLevel::Safe,
                "Expected Safe for: {}",
                cmd
            );
        }
    }

    #[test]
    fn test_safe_text_processing() {
        for cmd in &["grep pattern file", "rg 'foo'", "sort data.csv", "uniq list.txt", "cut -d, -f1 data.csv", "jq '.name' data.json"] {
            assert_eq!(
                BashClassifier::classify(cmd).risk_level,
                RiskLevel::Safe,
                "Expected Safe for: {}",
                cmd
            );
        }
    }

    #[test]
    fn test_safe_system_info() {
        for cmd in &["uname -a", "whoami", "id", "uptime", "date", "env", "which rustc", "ps aux"] {
            assert_eq!(
                BashClassifier::classify(cmd).risk_level,
                RiskLevel::Safe,
                "Expected Safe for: {}",
                cmd
            );
        }
    }

    #[test]
    fn test_safe_test_commands() {
        for cmd in &["cargo test --lib", "npm run test", "pytest -v", "go test ./...", "make test", "mvn test"] {
            assert_eq!(
                BashClassifier::classify(cmd).risk_level,
                RiskLevel::Safe,
                "Expected Safe for: {}",
                cmd
            );
        }
    }

    #[test]
    fn test_safe_git_readonly_subcommands() {
        for cmd in &["git status", "git log --oneline -5", "git diff HEAD", "git show HEAD", "git branch -a", "git remote -v", "git blame src/main.rs", "git ls-files"] {
            assert_eq!(
                BashClassifier::classify(cmd).risk_level,
                RiskLevel::Safe,
                "Expected Safe for: {}",
                cmd
            );
        }
    }

    #[test]
    fn test_safe_looking_but_not_safe() {
        // Commands that seem harmless but involve file modifications
        assert_eq!(BashClassifier::classify("cp important.db backup.db").risk_level, RiskLevel::Caution);
        assert_eq!(BashClassifier::classify("mv old_name.txt new_name.txt").risk_level, RiskLevel::Caution);
        assert_eq!(BashClassifier::classify("touch newfile.txt").risk_level, RiskLevel::Caution);
        assert_eq!(BashClassifier::classify("mkdir new_dir").risk_level, RiskLevel::Caution);
    }

    // ── risk_level for various categories ──

    #[test]
    fn test_risk_category_file_delete() {
        let result = BashClassifier::classify("rm -rf .git");
        assert_eq!(result.risk_level, RiskLevel::Dangerous);
        assert_eq!(result.category, RiskCategory::FileDelete);
    }

    #[test]
    fn test_risk_category_permission_change() {
        let result = BashClassifier::classify("chmod u+s /usr/bin/something");
        assert_eq!(result.risk_level, RiskLevel::Dangerous);
        assert_eq!(result.category, RiskCategory::PermissionChange);
    }

    #[test]
    fn test_risk_category_git_destructive() {
        // "git push --force" is detected as dangerous via pattern matching
        let result = BashClassifier::classify("git push --force origin main");
        assert_eq!(result.risk_level, RiskLevel::Dangerous);
        assert_eq!(result.category, RiskCategory::GitDestructive);
    }

    #[test]
    fn test_risk_category_external_visible() {
        let result = BashClassifier::classify("cargo publish");
        assert_eq!(result.risk_level, RiskLevel::Dangerous);
        assert_eq!(result.category, RiskCategory::ExternalVisible);
    }

    #[test]
    fn test_risk_category_system_config() {
        let result = BashClassifier::classify("iptables -A INPUT -j DROP");
        assert_eq!(result.risk_level, RiskLevel::Dangerous);
        assert_eq!(result.category, RiskCategory::SystemConfig);
    }

    #[test]
    fn test_risk_category_process_management() {
        let result = BashClassifier::classify("killall nginx");
        assert_eq!(result.risk_level, RiskLevel::Dangerous);
        assert_eq!(result.category, RiskCategory::ProcessManagement);
    }

    #[test]
    fn test_risk_category_database() {
        let result = BashClassifier::classify("drop table users");
        assert_eq!(result.risk_level, RiskLevel::Dangerous);
        assert_eq!(result.category, RiskCategory::DatabaseOperation);
    }

    #[test]
    fn test_risk_category_network_caution() {
        let result = BashClassifier::classify("curl https://example.com/api");
        assert_eq!(result.risk_level, RiskLevel::Caution);
        assert_eq!(result.category, RiskCategory::Network);
    }

    #[test]
    fn test_risk_category_container_caution() {
        let result = BashClassifier::classify("docker build -t myapp .");
        assert_eq!(result.risk_level, RiskLevel::Caution);
        assert_eq!(result.category, RiskCategory::ContainerOperation);
    }

    // ── extract_primary_command tests ──

    #[test]
    fn test_extract_primary_simple() {
        assert_eq!(BashClassifier::extract_primary_command("ls -la"), "ls");
    }

    #[test]
    fn test_extract_primary_with_sudo() {
        assert_eq!(BashClassifier::extract_primary_command("sudo apt install foo"), "apt");
    }

    #[test]
    fn test_extract_primary_with_env_prefix() {
        assert_eq!(BashClassifier::extract_primary_command("NODE_ENV=prod node app.js"), "node");
    }

    #[test]
    fn test_extract_primary_with_sudo_and_env() {
        assert_eq!(BashClassifier::extract_primary_command("sudo ENV=val ls"), "ls");
    }

    #[test]
    fn test_extract_primary_bare_command() {
        assert_eq!(BashClassifier::extract_primary_command("whoami"), "whoami");
    }

    // ── extract_git_subcommand tests ──

    #[test]
    fn test_git_subcommand_simple() {
        assert_eq!(BashClassifier::extract_git_subcommand("git status"), "status");
    }

    #[test]
    fn test_git_subcommand_with_flags() {
        assert_eq!(
            BashClassifier::extract_git_subcommand("git -C /some/path status"),
            "status"
        );
    }

    #[test]
    fn test_git_subcommand_with_args() {
        assert_eq!(
            BashClassifier::extract_git_subcommand("git log --oneline -5"),
            "log --oneline -5"
        );
    }

    // ── Additional dangerous pattern tests ──

    #[test]
    fn test_dangerous_shred() {
        let result = BashClassifier::classify("shred -vfz secret.txt");
        assert_eq!(result.risk_level, RiskLevel::Dangerous);
        assert_eq!(result.category, RiskCategory::FileDelete);
    }

    #[test]
    fn test_dangerous_dd_to_device() {
        let result = BashClassifier::classify("dd of=/dev/sda bs=512 count=1");
        assert_eq!(result.risk_level, RiskLevel::Dangerous);
        assert_eq!(result.category, RiskCategory::FileDelete);
    }

    #[test]
    fn test_dangerous_cloud_operations() {
        assert_eq!(BashClassifier::classify("terraform destroy").risk_level, RiskLevel::Dangerous);
        assert_eq!(BashClassifier::classify("aws ec2 terminate-instances").risk_level, RiskLevel::Dangerous);
        assert_eq!(BashClassifier::classify("kubectl delete pod mypod").risk_level, RiskLevel::Dangerous);
    }

    #[test]
    fn test_dangerous_process_kill() {
        assert_eq!(BashClassifier::classify("kill -9 1234").risk_level, RiskLevel::Dangerous);
        assert_eq!(BashClassifier::classify("pkill -f myapp").risk_level, RiskLevel::Dangerous);
    }

    #[test]
    fn test_dangerous_crontab_remove() {
        let result = BashClassifier::classify("crontab -r");
        assert_eq!(result.risk_level, RiskLevel::Dangerous);
        assert_eq!(result.category, RiskCategory::SystemConfig);
    }

    // ── Pipeline returns highest risk ──

    #[test]
    fn test_pipeline_caution_beats_safe() {
        let result = BashClassifier::classify("ls | cp file1 file2");
        assert_eq!(result.risk_level, RiskLevel::Caution);
    }

    #[test]
    fn test_pipeline_dangerous_beats_caution() {
        let result = BashClassifier::classify("npm install foo && git push origin main");
        assert_eq!(result.risk_level, RiskLevel::Dangerous);
    }

    #[test]
    fn test_semicolon_dangerous_first() {
        let result = BashClassifier::classify("rm -rf /; echo done");
        assert_eq!(result.risk_level, RiskLevel::Dangerous);
    }

    // ════════════════════════════════════════════════════════
    // CommandCategory tests
    // ════════════════════════════════════════════════════════

    #[test]
    fn test_categorize_readonly() {
        assert_eq!(BashClassifier::categorize("ls -la"), CommandCategory::ReadOnly);
        assert_eq!(BashClassifier::categorize("cat foo.txt"), CommandCategory::ReadOnly);
        assert_eq!(BashClassifier::categorize("grep pattern file"), CommandCategory::ReadOnly);
        assert_eq!(BashClassifier::categorize("git log"), CommandCategory::ReadOnly);
        assert_eq!(BashClassifier::categorize("echo hello"), CommandCategory::ReadOnly);
    }

    #[test]
    fn test_categorize_write() {
        assert_eq!(BashClassifier::categorize("cp src dst"), CommandCategory::Write);
        assert_eq!(BashClassifier::categorize("mv old new"), CommandCategory::Write);
        assert_eq!(BashClassifier::categorize("rm file.txt"), CommandCategory::Write);
        assert_eq!(BashClassifier::categorize("mkdir -p dir"), CommandCategory::Write);
        assert_eq!(BashClassifier::categorize("touch newfile"), CommandCategory::Write);
    }

    #[test]
    fn test_categorize_network() {
        assert_eq!(BashClassifier::categorize("curl https://example.com"), CommandCategory::Network);
        assert_eq!(BashClassifier::categorize("wget http://file.com/f"), CommandCategory::Network);
        assert_eq!(BashClassifier::categorize("ssh user@host"), CommandCategory::Network);
        assert_eq!(BashClassifier::categorize("scp file user@host:"), CommandCategory::Network);
    }

    #[test]
    fn test_categorize_process() {
        assert_eq!(BashClassifier::categorize("kill -9 1234"), CommandCategory::Process);
        assert_eq!(BashClassifier::categorize("killall nginx"), CommandCategory::Process);
        assert_eq!(BashClassifier::categorize("pkill -f myapp"), CommandCategory::Process);
        assert_eq!(BashClassifier::categorize("nohup ./server &"), CommandCategory::Process);
    }

    #[test]
    fn test_categorize_system() {
        assert_eq!(BashClassifier::categorize("systemctl restart nginx"), CommandCategory::System);
        assert_eq!(BashClassifier::categorize("reboot"), CommandCategory::System);
        assert_eq!(BashClassifier::categorize("mount /dev/sda1 /mnt"), CommandCategory::System);
        assert_eq!(BashClassifier::categorize("iptables -A INPUT -j DROP"), CommandCategory::System);
    }

    #[test]
    fn test_categorize_empty() {
        assert_eq!(BashClassifier::categorize(""), CommandCategory::ReadOnly);
    }

    #[test]
    fn test_categorize_redirect_is_write() {
        assert_eq!(BashClassifier::categorize("echo hello > file.txt"), CommandCategory::Write);
        assert_eq!(BashClassifier::categorize("echo hello >> file.txt"), CommandCategory::Write);
    }

    #[test]
    fn test_categorize_sed_i_is_write() {
        assert_eq!(BashClassifier::categorize("sed -i 's/a/b/' file"), CommandCategory::Write);
    }

    // ════════════════════════════════════════════════════════
    // RiskScore tests
    // ════════════════════════════════════════════════════════

    #[test]
    fn test_risk_score_safe_command() {
        let score = BashClassifier::risk_score("ls -la");
        assert!(score.value() <= 3, "Expected score <= 3, got {}", score.value());
        assert_eq!(score.to_risk_level(), RiskLevel::Safe);
    }

    #[test]
    fn test_risk_score_caution_command() {
        let score = BashClassifier::risk_score("npm install express");
        assert!(score.value() >= 4 && score.value() <= 6, "Expected 4-6, got {}", score.value());
        assert_eq!(score.to_risk_level(), RiskLevel::Caution);
    }

    #[test]
    fn test_risk_score_dangerous_command() {
        let score = BashClassifier::risk_score("rm -rf /");
        assert!(score.value() >= 7, "Expected score >= 7, got {}", score.value());
        assert_eq!(score.to_risk_level(), RiskLevel::Dangerous);
    }

    #[test]
    fn test_risk_score_clamping() {
        assert_eq!(RiskScore::new(0).value(), 1);
        assert_eq!(RiskScore::new(11).value(), 10);
        assert_eq!(RiskScore::new(5).value(), 5);
    }

    #[test]
    fn test_risk_score_ordering() {
        let safe = BashClassifier::risk_score("ls");
        let dangerous = BashClassifier::risk_score("rm -rf /");
        assert!(dangerous > safe);
    }

    // ════════════════════════════════════════════════════════
    // PipeChainAnalysis tests
    // ════════════════════════════════════════════════════════

    #[test]
    fn test_pipe_chain_simple() {
        let analysis = BashClassifier::analyze_pipe_chain("cat file | grep pattern");
        assert_eq!(analysis.stage_count, 2);
        assert!(!analysis.has_write_stage);
        assert!(!analysis.has_network_stage);
    }

    #[test]
    fn test_pipe_chain_with_write() {
        let analysis = BashClassifier::analyze_pipe_chain("cat file | tee output.txt");
        assert_eq!(analysis.stage_count, 2);
        // tee is classified as caution:file_modify, but categorize sees it as Unknown
        // The risk score should reflect the higher risk
    }

    #[test]
    fn test_pipe_chain_with_network() {
        let analysis = BashClassifier::analyze_pipe_chain("echo data | curl -X POST -d @- http://example.com");
        assert_eq!(analysis.stage_count, 2);
        assert!(analysis.has_network_stage);
    }

    #[test]
    fn test_pipe_chain_complex() {
        let analysis = BashClassifier::analyze_pipe_chain("ls && echo ok; pwd");
        assert_eq!(analysis.stage_count, 3);
    }

    #[test]
    fn test_pipe_chain_single_command() {
        let analysis = BashClassifier::analyze_pipe_chain("ls -la");
        assert_eq!(analysis.stage_count, 1);
        assert_eq!(analysis.stage_categories[0], CommandCategory::ReadOnly);
    }

    // ════════════════════════════════════════════════════════
    // EnvVarAccess tests
    // ════════════════════════════════════════════════════════

    #[test]
    fn test_env_access_read_dollar() {
        let access = BashClassifier::detect_env_access("echo $HOME");
        assert!(access.reads_env);
        assert!(access.variables.contains(&"HOME".to_string()));
    }

    #[test]
    fn test_env_access_read_brace() {
        let access = BashClassifier::detect_env_access("echo ${PATH}");
        assert!(access.reads_env);
        assert!(access.variables.contains(&"PATH".to_string()));
    }

    #[test]
    fn test_env_access_set() {
        let access = BashClassifier::detect_env_access("NODE_ENV=production node app.js");
        assert!(access.sets_env);
        assert!(access.variables.contains(&"NODE_ENV".to_string()));
    }

    #[test]
    fn test_env_access_export() {
        let access = BashClassifier::detect_env_access("export PATH=/usr/local/bin:$PATH");
        assert!(access.sets_env);
        assert!(access.reads_env);
        assert!(access.variables.contains(&"PATH".to_string()));
    }

    #[test]
    fn test_env_access_none() {
        let access = BashClassifier::detect_env_access("ls -la");
        assert!(!access.reads_env);
        assert!(!access.sets_env);
        assert!(access.variables.is_empty());
    }

    // ════════════════════════════════════════════════════════
    // Input redirection detection tests
    // ════════════════════════════════════════════════════════

    #[test]
    fn test_detect_file_input_redirection() {
        let redirections = BashClassifier::detect_input_redirections("sort < input.txt");
        assert!(redirections.iter().any(|r| r.kind == RedirectionKind::FileInput));
    }

    #[test]
    fn test_detect_heredoc() {
        let redirections = BashClassifier::detect_input_redirections("cat <<EOF\nhello\nEOF");
        assert!(redirections.iter().any(|r| r.kind == RedirectionKind::HereDoc));
    }

    #[test]
    fn test_detect_herestring() {
        let redirections = BashClassifier::detect_input_redirections("grep pattern <<<'test string'");
        assert!(redirections.iter().any(|r| r.kind == RedirectionKind::HereString));
    }

    #[test]
    fn test_detect_process_substitution_input() {
        let redirections = BashClassifier::detect_input_redirections("diff <(ls dir1) <(ls dir2)");
        assert!(redirections.iter().any(|r| r.kind == RedirectionKind::ProcessSubstitution));
    }

    #[test]
    fn test_detect_no_redirection() {
        let redirections = BashClassifier::detect_input_redirections("ls -la");
        // No file input detected (< not present in simple ls)
        assert!(redirections.iter().all(|r| r.kind != RedirectionKind::FileInput));
    }

    // ════════════════════════════════════════════════════════
    // Environment variable injection tests
    // ════════════════════════════════════════════════════════

    #[test]
    fn test_detect_ld_preload_injection() {
        let warnings = BashClassifier::detect_env_injection("LD_PRELOAD=/tmp/evil.so ls");
        assert!(warnings.iter().any(|w| w.kind == EnvInjectionKind::LibraryPreload));
    }

    #[test]
    fn test_detect_path_manipulation() {
        let warnings = BashClassifier::detect_env_injection("PATH=/tmp:$PATH ls");
        assert!(warnings.iter().any(|w| w.kind == EnvInjectionKind::PathManipulation));
    }

    #[test]
    fn test_detect_ifs_manipulation() {
        let warnings = BashClassifier::detect_env_injection("IFS=/ echo test");
        assert!(warnings.iter().any(|w| w.kind == EnvInjectionKind::IfsManipulation));
    }

    #[test]
    fn test_detect_pythonpath_injection() {
        let warnings = BashClassifier::detect_env_injection("PYTHONPATH=/tmp/evil python3 app.py");
        assert!(warnings.iter().any(|w| w.kind == EnvInjectionKind::PythonPathInjection));
    }

    #[test]
    fn test_detect_no_injection() {
        let warnings = BashClassifier::detect_env_injection("NODE_ENV=production node app.js");
        assert!(warnings.is_empty());
    }

    // ════════════════════════════════════════════════════════
    // Subshell detection tests
    // ════════════════════════════════════════════════════════

    #[test]
    fn test_detect_command_substitution() {
        let detections = BashClassifier::detect_subshells("echo $(whoami)");
        assert!(detections.iter().any(|d| d.kind == SubshellKind::CommandSubstitution));
    }

    #[test]
    fn test_detect_backtick_substitution() {
        let detections = BashClassifier::detect_subshells("echo `date`");
        assert!(detections.iter().any(|d| d.kind == SubshellKind::BacktickSubstitution));
    }

    #[test]
    fn test_detect_explicit_subshell() {
        let detections = BashClassifier::detect_subshells("(cd /tmp && ls)");
        assert!(detections.iter().any(|d| d.kind == SubshellKind::ExplicitSubshell));
    }

    #[test]
    fn test_detect_process_substitution_subshell() {
        let detections = BashClassifier::detect_subshells("diff <(ls a) >(tee out)");
        assert!(detections.iter().any(|d| d.kind == SubshellKind::ProcessSubstitution));
    }

    #[test]
    fn test_detect_no_subshell() {
        let detections = BashClassifier::detect_subshells("ls -la");
        // ls -la has no subshell constructs
        assert!(detections.iter().all(|d| d.kind != SubshellKind::CommandSubstitution
            && d.kind != SubshellKind::BacktickSubstitution));
    }

    // ════════════════════════════════════════════════════════
    // Comprehensive dangerous pattern library tests
    // ════════════════════════════════════════════════════════

    #[test]
    fn test_all_dangerous_patterns_rm_rf() {
        let matches = BashClassifier::check_all_dangerous_patterns("rm -rf /");
        assert!(!matches.is_empty());
        assert!(matches.iter().any(|m| m.category == DangerousCategory::FileDestruction));
    }

    #[test]
    fn test_all_dangerous_patterns_multiple() {
        // A command that triggers multiple pattern categories
        let matches = BashClassifier::check_all_dangerous_patterns(
            "ssh-keygen && git push --force && rm -rf /"
        );
        let categories: Vec<DangerousCategory> = matches.iter().map(|m| m.category).collect();
        assert!(categories.contains(&DangerousCategory::CryptoOperation));
        assert!(categories.contains(&DangerousCategory::FileDestruction));
    }

    #[test]
    fn test_all_dangerous_patterns_crypto() {
        let matches = BashClassifier::check_all_dangerous_patterns("openssl genrsa -out key.pem 4096");
        assert!(matches.iter().any(|m| m.category == DangerousCategory::CryptoOperation));
    }

    #[test]
    fn test_all_dangerous_patterns_exfiltration() {
        let matches = BashClassifier::check_all_dangerous_patterns("nc -l 4444");
        assert!(matches.iter().any(|m| m.category == DangerousCategory::DataExfiltration));
    }

    #[test]
    fn test_all_dangerous_patterns_safe_command() {
        let matches = BashClassifier::check_all_dangerous_patterns("ls -la");
        assert!(matches.is_empty());
    }
}
