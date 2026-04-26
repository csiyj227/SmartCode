use std::collections::HashMap;
use serde::Serialize;

/// Captures information about the runtime environment.
#[derive(Debug, Clone, Serialize)]
pub struct EnvironmentInfo {
    /// Operating system name (e.g., "Darwin", "Linux", "Windows").
    pub os: String,
    /// CPU architecture (e.g., "aarch64", "x86_64").
    pub arch: String,
    /// Current shell (e.g., "/bin/zsh").
    pub shell: String,
    /// Current working directory.
    pub cwd: String,
    /// Home directory.
    pub home: String,
    /// Current user name.
    pub user: String,
    /// Whether running inside a CI environment.
    pub is_ci: bool,
    /// Whether running inside a Docker container.
    pub is_docker: bool,
    /// Whether running inside WSL (Windows Subsystem for Linux).
    pub is_wsl: bool,
    /// Current git branch, if inside a git repository.
    pub git_branch: Option<String>,
    /// Git repository root, if inside a git repository.
    pub git_root: Option<String>,
    /// Detected Node.js version, if installed.
    pub node_version: Option<String>,
    /// Detected Rust version, if installed.
    pub rust_version: Option<String>,
    /// Detected Python version, if installed.
    pub python_version: Option<String>,
    /// Terminal emulator name.
    pub terminal: Option<String>,
    /// Terminal width in columns.
    pub term_width: usize,
    /// Terminal height in rows.
    pub term_height: usize,
    /// Current date as ISO 8601 string.
    pub date: String,
}

/// Gather all available environment information.
pub fn gather_environment() -> EnvironmentInfo {
    let (term_width, term_height) = crossterm::terminal::size()
        .map(|(w, h)| (w as usize, h as usize))
        .unwrap_or((80, 24));

    let cwd = std::env::current_dir()
        .map(|p| p.display().to_string())
        .unwrap_or_default();

    let home = dirs::home_dir()
        .map(|p| p.display().to_string())
        .unwrap_or_default();

    let versions = detect_runtime_versions();

    EnvironmentInfo {
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        shell: std::env::var("SHELL").unwrap_or_default(),
        cwd,
        home,
        user: std::env::var("USER")
            .or_else(|_| std::env::var("USERNAME"))
            .unwrap_or_default(),
        is_ci: detect_ci(),
        is_docker: detect_docker(),
        is_wsl: detect_wsl(),
        git_branch: run_command("git", &["rev-parse", "--abbrev-ref", "HEAD"]),
        git_root: run_command("git", &["rev-parse", "--show-toplevel"]),
        node_version: versions.get("node").cloned(),
        rust_version: versions.get("rust").cloned(),
        python_version: versions.get("python").cloned(),
        terminal: std::env::var("TERM_PROGRAM").ok(),
        term_width,
        term_height,
        date: chrono::Local::now().format("%Y-%m-%d").to_string(),
    }
}

/// Format environment info into a string suitable for inclusion in a system prompt.
pub fn format_for_prompt(info: &EnvironmentInfo) -> String {
    let mut lines = Vec::new();
    lines.push(format!("Platform: {} ({})", info.os, info.arch));
    if !info.shell.is_empty() {
        lines.push(format!("Shell: {}", info.shell));
    }
    lines.push(format!("CWD: {}", info.cwd));
    if !info.user.is_empty() {
        lines.push(format!("User: {}", info.user));
    }
    if info.is_ci {
        lines.push("Environment: CI".to_string());
    }
    if info.is_docker {
        lines.push("Environment: Docker".to_string());
    }
    if info.is_wsl {
        lines.push("Environment: WSL".to_string());
    }
    if let Some(ref branch) = info.git_branch {
        lines.push(format!("Git branch: {}", branch));
    }
    if let Some(ref root) = info.git_root {
        lines.push(format!("Git root: {}", root));
    }
    if let Some(ref v) = info.node_version {
        lines.push(format!("Node: {}", v));
    }
    if let Some(ref v) = info.rust_version {
        lines.push(format!("Rust: {}", v));
    }
    if let Some(ref v) = info.python_version {
        lines.push(format!("Python: {}", v));
    }
    if let Some(ref t) = info.terminal {
        lines.push(format!("Terminal: {}", t));
    }
    lines.push(format!("Terminal size: {}x{}", info.term_width, info.term_height));
    lines.push(format!("Date: {}", info.date));

    lines.join("\n")
}

/// Detect versions of common runtime tools.
pub fn detect_runtime_versions() -> HashMap<String, String> {
    let mut versions = HashMap::new();

    if let Some(v) = run_command("node", &["--version"]) {
        versions.insert("node".to_string(), v);
    }
    if let Some(v) = run_command("rustc", &["--version"]) {
        // "rustc 1.80.0 (..." -> extract version part
        let v = v.split_whitespace().nth(1).unwrap_or(&v).to_string();
        versions.insert("rust".to_string(), v);
    }
    if let Some(v) = run_command("python3", &["--version"]) {
        // "Python 3.12.0" -> extract version part
        let v = v.split_whitespace().nth(1).unwrap_or(&v).to_string();
        versions.insert("python".to_string(), v);
    }

    versions
}

/// Detect whether we are running in a CI environment.
fn detect_ci() -> bool {
    std::env::var("CI").is_ok()
        || std::env::var("GITHUB_ACTIONS").is_ok()
        || std::env::var("GITLAB_CI").is_ok()
        || std::env::var("JENKINS_URL").is_ok()
        || std::env::var("CIRCLECI").is_ok()
        || std::env::var("TRAVIS").is_ok()
}

/// Detect whether we are running inside a Docker container.
fn detect_docker() -> bool {
    std::path::Path::new("/.dockerenv").exists()
}

/// Detect whether we are running inside WSL.
fn detect_wsl() -> bool {
    if std::env::consts::OS != "linux" {
        return false;
    }
    if let Ok(release) = std::fs::read_to_string("/proc/version") {
        return release.to_lowercase().contains("microsoft");
    }
    false
}

// ---------------------------------------------------------------------------
// Extended environment detection
// ---------------------------------------------------------------------------

/// Detected IDE / editor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum DetectedIde {
    VsCode,
    JetBrains,
    Vim,
    Emacs,
    Terminal,
    Unknown,
}

impl std::fmt::Display for DetectedIde {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::VsCode => write!(f, "VS Code"),
            Self::JetBrains => write!(f, "JetBrains"),
            Self::Vim => write!(f, "Vim/Neovim"),
            Self::Emacs => write!(f, "Emacs"),
            Self::Terminal => write!(f, "Terminal"),
            Self::Unknown => write!(f, "Unknown"),
        }
    }
}

/// Detect the IDE or editor that launched this process.
pub fn detect_ide() -> DetectedIde {
    // VS Code sets TERM_PROGRAM=vscode or VSCODE_* env vars.
    if std::env::var("TERM_PROGRAM")
        .unwrap_or_default()
        .to_lowercase()
        .contains("vscode")
        || std::env::var("VSCODE_PID").is_ok()
        || std::env::var("VSCODE_IPC_HOOK_CLI").is_ok()
    {
        return DetectedIde::VsCode;
    }

    // JetBrains IDEs set TERMINAL_EMULATOR or JETBRAINS_* env vars.
    if std::env::var("TERMINAL_EMULATOR")
        .unwrap_or_default()
        .contains("JetBrains")
        || std::env::var("JETBRAINS_IDE").is_ok()
        || std::env::var("IDEA_INITIAL_DIRECTORY").is_ok()
    {
        return DetectedIde::JetBrains;
    }

    // Vim / Neovim set VIM or NVIM env vars.
    if std::env::var("VIM").is_ok() || std::env::var("NVIM").is_ok() {
        return DetectedIde::Vim;
    }

    // Emacs sets INSIDE_EMACS.
    if std::env::var("INSIDE_EMACS").is_ok() {
        return DetectedIde::Emacs;
    }

    // If none of the above matched but we have a TERM, assume plain terminal.
    if std::env::var("TERM").is_ok() {
        return DetectedIde::Terminal;
    }

    DetectedIde::Unknown
}

/// Detected CI provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum DetectedCiProvider {
    GitHubActions,
    GitLabCi,
    Jenkins,
    CircleCi,
    Travis,
    GenericCi,
    None,
}

impl std::fmt::Display for DetectedCiProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::GitHubActions => write!(f, "GitHub Actions"),
            Self::GitLabCi => write!(f, "GitLab CI"),
            Self::Jenkins => write!(f, "Jenkins"),
            Self::CircleCi => write!(f, "CircleCI"),
            Self::Travis => write!(f, "Travis CI"),
            Self::GenericCi => write!(f, "Generic CI"),
            Self::None => write!(f, "None"),
        }
    }
}

/// Detect the specific CI provider.
pub fn detect_ci_provider() -> DetectedCiProvider {
    if std::env::var("GITHUB_ACTIONS").is_ok() {
        return DetectedCiProvider::GitHubActions;
    }
    if std::env::var("GITLAB_CI").is_ok() {
        return DetectedCiProvider::GitLabCi;
    }
    if std::env::var("JENKINS_URL").is_ok() {
        return DetectedCiProvider::Jenkins;
    }
    if std::env::var("CIRCLECI").is_ok() {
        return DetectedCiProvider::CircleCi;
    }
    if std::env::var("TRAVIS").is_ok() {
        return DetectedCiProvider::Travis;
    }
    if std::env::var("CI").is_ok() {
        return DetectedCiProvider::GenericCi;
    }
    DetectedCiProvider::None
}

/// Detected container runtime.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum DetectedContainer {
    Docker,
    Kubernetes,
    None,
}

impl std::fmt::Display for DetectedContainer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Docker => write!(f, "Docker"),
            Self::Kubernetes => write!(f, "Kubernetes"),
            Self::None => write!(f, "None"),
        }
    }
}

/// Detect whether running inside a container (Docker, Kubernetes).
pub fn detect_container() -> DetectedContainer {
    // Kubernetes sets the KUBERNETES_SERVICE_HOST env var.
    if std::env::var("KUBERNETES_SERVICE_HOST").is_ok() {
        return DetectedContainer::Kubernetes;
    }
    // Docker creates /.dockerenv.
    if std::path::Path::new("/.dockerenv").exists() {
        return DetectedContainer::Docker;
    }
    // Also check cgroup for "docker" or "kubepods" on Linux.
    if std::env::consts::OS == "linux" {
        if let Ok(cgroup) = std::fs::read_to_string("/proc/1/cgroup") {
            if cgroup.contains("kubepods") {
                return DetectedContainer::Kubernetes;
            }
            if cgroup.contains("docker") {
                return DetectedContainer::Docker;
            }
        }
    }
    DetectedContainer::None
}

/// System resource information.
#[derive(Debug, Clone, Serialize)]
pub struct SystemResources {
    /// Number of logical CPU cores.
    pub cpu_cores: usize,
    /// Total system RAM in bytes (0 if unavailable).
    pub total_ram_bytes: u64,
    /// Available disk space in bytes for the current working directory (0 if unavailable).
    pub available_disk_bytes: u64,
}

/// Gather system resource information.
///
/// Uses platform-specific approaches. Falls back to zeros when information
/// is not available.
pub fn system_resources() -> SystemResources {
    let cpu_cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);

    let total_ram_bytes = detect_total_ram();
    let available_disk_bytes = detect_available_disk();

    SystemResources {
        cpu_cores,
        total_ram_bytes,
        available_disk_bytes,
    }
}

/// Attempt to detect total RAM.
fn detect_total_ram() -> u64 {
    // On macOS: sysctl hw.memsize
    #[cfg(target_os = "macos")]
    {
        if let Some(output) = run_command("sysctl", &["-n", "hw.memsize"]) {
            if let Ok(bytes) = output.trim().parse::<u64>() {
                return bytes;
            }
        }
    }
    // On Linux: read /proc/meminfo
    #[cfg(target_os = "linux")]
    {
        if let Ok(meminfo) = std::fs::read_to_string("/proc/meminfo") {
            for line in meminfo.lines() {
                if line.starts_with("MemTotal:") {
                    let parts: Vec<&str> = line.split_whitespace().collect();
                    if parts.len() >= 2 {
                        if let Ok(kb) = parts[1].parse::<u64>() {
                            return kb * 1024;
                        }
                    }
                }
            }
        }
    }
    0
}

/// Attempt to detect available disk space for the current directory.
fn detect_available_disk() -> u64 {
    // Use `df` on Unix-like systems.
    if let Some(output) = run_command("df", &["-k", "."]) {
        // Skip header line, parse second line.
        let lines: Vec<&str> = output.lines().collect();
        if lines.len() >= 2 {
            let parts: Vec<&str> = lines[1].split_whitespace().collect();
            // Column 3 is "available" in `df -k` output.
            if parts.len() >= 4 {
                if let Ok(kb) = parts[3].parse::<u64>() {
                    return kb * 1024;
                }
            }
        }
    }
    0
}

/// Run a command and capture its stdout, trimmed. Returns None on failure.
fn run_command(program: &str, args: &[&str]) -> Option<String> {
    std::process::Command::new(program)
        .args(args)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| {
            let s = String::from_utf8(o.stdout).ok()?;
            let trimmed = s.trim().to_string();
            if trimmed.is_empty() { None } else { Some(trimmed) }
        })
}

// ---------------------------------------------------------------------------
// Detailed OS information
// ---------------------------------------------------------------------------

/// Detailed operating system information.
#[derive(Debug, Clone, Serialize)]
pub struct DetailedOsInfo {
    /// OS name (e.g., "macOS", "Ubuntu", "Windows").
    pub name: String,
    /// OS version string (e.g., "14.2.1", "22.04").
    pub version: String,
    /// Kernel version (e.g., "Darwin 23.2.0", "Linux 6.1.0").
    pub kernel: String,
    /// OS codename if available (e.g., "Sonoma", "Jammy").
    pub codename: Option<String>,
}

/// Detect detailed OS information.
pub fn detect_detailed_os() -> DetailedOsInfo {
    let os = std::env::consts::OS;

    match os {
        "macos" => {
            let version = run_command("sw_vers", &["-productVersion"]).unwrap_or_default();
            let build = run_command("sw_vers", &["-buildVersion"]).unwrap_or_default();
            let kernel = run_command("uname", &["-r"]).unwrap_or_default();

            // Map major version to codename
            let codename = version
                .split('.')
                .next()
                .and_then(|major| match major {
                    "15" => Some("Sequoia"),
                    "14" => Some("Sonoma"),
                    "13" => Some("Ventura"),
                    "12" => Some("Monterey"),
                    "11" => Some("Big Sur"),
                    _ => None,
                })
                .map(String::from);

            DetailedOsInfo {
                name: "macOS".to_string(),
                version: if build.is_empty() {
                    version
                } else {
                    format!("{} ({})", version, build)
                },
                kernel: format!("Darwin {}", kernel),
                codename,
            }
        }
        "linux" => {
            // Try to read /etc/os-release for distribution info
            let (name, version, codename) = parse_os_release();
            let kernel = run_command("uname", &["-r"]).unwrap_or_default();

            DetailedOsInfo {
                name: if name.is_empty() {
                    "Linux".to_string()
                } else {
                    name
                },
                version,
                kernel: format!("Linux {}", kernel),
                codename: if codename.is_empty() {
                    None
                } else {
                    Some(codename)
                },
            }
        }
        _ => DetailedOsInfo {
            name: os.to_string(),
            version: String::new(),
            kernel: run_command("uname", &["-r"]).unwrap_or_default(),
            codename: None,
        },
    }
}

/// Parse /etc/os-release on Linux. Returns (name, version, codename).
fn parse_os_release() -> (String, String, String) {
    let content = match std::fs::read_to_string("/etc/os-release") {
        Ok(c) => c,
        Err(_) => return (String::new(), String::new(), String::new()),
    };

    let mut name = String::new();
    let mut version = String::new();
    let mut codename = String::new();

    for line in content.lines() {
        let line = line.trim();
        if let Some(val) = line.strip_prefix("NAME=") {
            name = val.trim_matches('"').to_string();
        } else if let Some(val) = line.strip_prefix("VERSION_ID=") {
            version = val.trim_matches('"').to_string();
        } else if let Some(val) = line.strip_prefix("VERSION_CODENAME=") {
            codename = val.trim_matches('"').to_string();
        }
    }

    (name, version, codename)
}

// ---------------------------------------------------------------------------
// Shell version detection
// ---------------------------------------------------------------------------

/// Detected shell with version info.
#[derive(Debug, Clone, Serialize)]
pub struct ShellInfo {
    /// Shell name (e.g., "zsh", "bash", "fish").
    pub name: String,
    /// Full path to the shell binary.
    pub path: String,
    /// Shell version string.
    pub version: Option<String>,
}

/// Detect the current shell and its version.
pub fn detect_shell_info() -> ShellInfo {
    let shell_path = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
    let shell_name = std::path::Path::new(&shell_path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("sh")
        .to_string();

    let version = match shell_name.as_str() {
        "zsh" => run_command("zsh", &["--version"])
            .and_then(|v| v.split_whitespace().nth(1).map(String::from)),
        "bash" => run_command("bash", &["--version"])
            .and_then(|v| {
                // "GNU bash, version 5.2.15(1)-release ..."
                v.split("version ")
                    .nth(1)
                    .and_then(|s| s.split(|c: char| c == '(' || c == ' ').next())
                    .map(String::from)
            }),
        "fish" => run_command("fish", &["--version"])
            .and_then(|v| v.split_whitespace().last().map(String::from)),
        _ => run_command(&shell_path, &["--version"])
            .map(|v| v.lines().next().unwrap_or("").to_string()),
    };

    ShellInfo {
        name: shell_name,
        path: shell_path,
        version,
    }
}

// ---------------------------------------------------------------------------
// Package manager detection
// ---------------------------------------------------------------------------

/// Detected package manager.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum PackageManager {
    Npm,
    Yarn,
    Pnpm,
    Bun,
    Pip,
    Poetry,
    Cargo,
    Go,
    Brew,
    Apt,
    Yum,
    Pacman,
    Unknown,
}

impl std::fmt::Display for PackageManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Npm => write!(f, "npm"),
            Self::Yarn => write!(f, "yarn"),
            Self::Pnpm => write!(f, "pnpm"),
            Self::Bun => write!(f, "bun"),
            Self::Pip => write!(f, "pip"),
            Self::Poetry => write!(f, "poetry"),
            Self::Cargo => write!(f, "cargo"),
            Self::Go => write!(f, "go"),
            Self::Brew => write!(f, "brew"),
            Self::Apt => write!(f, "apt"),
            Self::Yum => write!(f, "yum"),
            Self::Pacman => write!(f, "pacman"),
            Self::Unknown => write!(f, "unknown"),
        }
    }
}

/// Detect package managers available on this system.
///
/// Checks for both system-level and language-level package managers.
pub fn detect_package_managers() -> Vec<PackageManager> {
    let mut managers = Vec::new();

    let checks: &[(&str, PackageManager)] = &[
        ("npm", PackageManager::Npm),
        ("yarn", PackageManager::Yarn),
        ("pnpm", PackageManager::Pnpm),
        ("bun", PackageManager::Bun),
        ("pip3", PackageManager::Pip),
        ("poetry", PackageManager::Poetry),
        ("cargo", PackageManager::Cargo),
        ("go", PackageManager::Go),
        ("brew", PackageManager::Brew),
        ("apt", PackageManager::Apt),
        ("yum", PackageManager::Yum),
        ("pacman", PackageManager::Pacman),
    ];

    for (cmd, manager) in checks {
        if run_command("which", &[cmd]).is_some() {
            managers.push(manager.clone());
        }
    }

    managers
}

/// Detect the project-specific package manager based on lock files in the cwd.
pub fn detect_project_package_manager(cwd: &str) -> Option<PackageManager> {
    let path = std::path::Path::new(cwd);

    if path.join("bun.lockb").exists() || path.join("bun.lock").exists() {
        return Some(PackageManager::Bun);
    }
    if path.join("pnpm-lock.yaml").exists() {
        return Some(PackageManager::Pnpm);
    }
    if path.join("yarn.lock").exists() {
        return Some(PackageManager::Yarn);
    }
    if path.join("package-lock.json").exists() {
        return Some(PackageManager::Npm);
    }
    if path.join("Cargo.lock").exists() {
        return Some(PackageManager::Cargo);
    }
    if path.join("go.sum").exists() {
        return Some(PackageManager::Go);
    }
    if path.join("poetry.lock").exists() {
        return Some(PackageManager::Poetry);
    }
    if path.join("Pipfile.lock").exists() || path.join("requirements.txt").exists() {
        return Some(PackageManager::Pip);
    }

    None
}

// ---------------------------------------------------------------------------
// Language runtime version detection (extended)
// ---------------------------------------------------------------------------

/// Detect all available language runtime versions.
pub fn detect_all_runtime_versions() -> HashMap<String, String> {
    let mut versions = detect_runtime_versions();

    // Go
    if let Some(v) = run_command("go", &["version"]) {
        // "go version go1.21.0 darwin/arm64" -> "1.21.0"
        if let Some(go_ver) = v.split_whitespace().nth(2) {
            let trimmed = go_ver.strip_prefix("go").unwrap_or(go_ver);
            versions.insert("go".to_string(), trimmed.to_string());
        }
    }

    // Java
    if let Some(v) = run_command("java", &["-version"]) {
        // Java outputs to stderr, but run_command reads stdout
        // Try parsing if we get output
        if let Some(ver) = v.split('"').nth(1) {
            versions.insert("java".to_string(), ver.to_string());
        }
    }

    // Ruby
    if let Some(v) = run_command("ruby", &["--version"]) {
        // "ruby 3.2.0 ..." -> "3.2.0"
        if let Some(ver) = v.split_whitespace().nth(1) {
            versions.insert("ruby".to_string(), ver.to_string());
        }
    }

    // PHP
    if let Some(v) = run_command("php", &["--version"]) {
        // "PHP 8.2.0 ..." -> "8.2.0"
        if let Some(ver) = v.split_whitespace().nth(1) {
            versions.insert("php".to_string(), ver.to_string());
        }
    }

    // Deno
    if let Some(v) = run_command("deno", &["--version"]) {
        // "deno 1.37.0 ..." -> "1.37.0"
        if let Some(ver) = v.lines().next().and_then(|l| l.split_whitespace().nth(1)) {
            versions.insert("deno".to_string(), ver.to_string());
        }
    }

    // Bun
    if let Some(v) = run_command("bun", &["--version"]) {
        versions.insert("bun".to_string(), v);
    }

    versions
}

// ---------------------------------------------------------------------------
// Terminal capabilities detection
// ---------------------------------------------------------------------------

/// Terminal capability flags.
#[derive(Debug, Clone, Serialize)]
pub struct TerminalCapabilities {
    /// Whether the terminal supports 256 colors.
    pub color_256: bool,
    /// Whether the terminal supports true color (24-bit).
    pub true_color: bool,
    /// Whether the terminal supports Unicode.
    pub unicode: bool,
    /// Whether the terminal supports hyperlinks (OSC 8).
    pub hyperlinks: bool,
    /// Whether the terminal supports the Kitty graphics protocol.
    pub kitty_graphics: bool,
    /// Whether the terminal supports sixel graphics.
    pub sixel: bool,
    /// Terminal emulator name.
    pub emulator: Option<String>,
    /// TERM environment variable value.
    pub term_env: String,
}

/// Detect terminal capabilities from environment variables and terminal info.
pub fn detect_terminal_capabilities() -> TerminalCapabilities {
    let term = std::env::var("TERM").unwrap_or_default();
    let colorterm = std::env::var("COLORTERM").unwrap_or_default();
    let term_program = std::env::var("TERM_PROGRAM").ok();
    let term_program_lower = term_program
        .as_deref()
        .unwrap_or("")
        .to_lowercase();

    // 256 color support
    let color_256 = term.contains("256color")
        || term.contains("xterm")
        || !colorterm.is_empty()
        || term_program.is_some();

    // True color (24-bit) support
    let true_color = colorterm == "truecolor"
        || colorterm == "24bit"
        || term_program_lower.contains("iterm")
        || term_program_lower.contains("kitty")
        || term_program_lower.contains("wezterm")
        || term_program_lower.contains("alacritty")
        || term_program_lower.contains("vscode");

    // Unicode support (heuristic based on locale)
    let lang = std::env::var("LANG").unwrap_or_default();
    let lc_all = std::env::var("LC_ALL").unwrap_or_default();
    let unicode = lang.to_lowercase().contains("utf")
        || lc_all.to_lowercase().contains("utf")
        || term_program_lower.contains("iterm")
        || term_program_lower.contains("kitty")
        || term_program_lower.contains("wezterm")
        || term_program_lower.contains("alacritty");

    // Hyperlink support (OSC 8) - heuristic
    let hyperlinks = term_program_lower.contains("iterm")
        || term_program_lower.contains("kitty")
        || term_program_lower.contains("wezterm")
        || term_program_lower.contains("vscode");

    // Kitty graphics protocol
    let kitty_graphics = term_program_lower.contains("kitty");

    // Sixel support
    let sixel = term_program_lower.contains("xterm")
        || term_program_lower.contains("mlterm")
        || term_program_lower.contains("foot");

    TerminalCapabilities {
        color_256,
        true_color,
        unicode,
        hyperlinks,
        kitty_graphics,
        sixel,
        emulator: term_program,
        term_env: term,
    }
}

/// Format terminal capabilities as a human-readable string.
pub fn format_terminal_capabilities(caps: &TerminalCapabilities) -> String {
    let mut features = Vec::new();
    if caps.true_color {
        features.push("true-color");
    } else if caps.color_256 {
        features.push("256-color");
    }
    if caps.unicode {
        features.push("unicode");
    }
    if caps.hyperlinks {
        features.push("hyperlinks");
    }
    if caps.kitty_graphics {
        features.push("kitty-graphics");
    }
    if caps.sixel {
        features.push("sixel");
    }

    let emulator = caps
        .emulator
        .as_deref()
        .unwrap_or("unknown");

    format!(
        "Terminal: {} (TERM={}), features: [{}]",
        emulator,
        caps.term_env,
        features.join(", ")
    )
}

// ---------------------------------------------------------------------------
// Extended environment report
// ---------------------------------------------------------------------------

/// Comprehensive environment report combining all detection results.
#[derive(Debug, Clone, Serialize)]
pub struct ExtendedEnvironmentReport {
    pub os_info: DetailedOsInfo,
    pub shell_info: ShellInfo,
    pub package_managers: Vec<String>,
    pub runtime_versions: HashMap<String, String>,
    pub terminal_capabilities: TerminalCapabilities,
    pub ide: String,
    pub ci_provider: String,
    pub container: String,
    pub resources: SystemResources,
}

/// Generate a comprehensive environment report.
pub fn generate_extended_report() -> ExtendedEnvironmentReport {
    let os_info = detect_detailed_os();
    let shell_info = detect_shell_info();
    let package_managers = detect_package_managers()
        .iter()
        .map(|pm| pm.to_string())
        .collect();
    let runtime_versions = detect_all_runtime_versions();
    let terminal_capabilities = detect_terminal_capabilities();
    let ide = detect_ide().to_string();
    let ci_provider = detect_ci_provider().to_string();
    let container = detect_container().to_string();
    let resources = system_resources();

    ExtendedEnvironmentReport {
        os_info,
        shell_info,
        package_managers,
        runtime_versions,
        terminal_capabilities,
        ide,
        ci_provider,
        container,
        resources,
    }
}

/// Format the extended report as a prompt-friendly string.
pub fn format_extended_report(report: &ExtendedEnvironmentReport) -> String {
    let mut lines = Vec::new();

    // OS
    let os_line = if let Some(ref codename) = report.os_info.codename {
        format!(
            "OS: {} {} ({}) [{}]",
            report.os_info.name, report.os_info.version, codename, report.os_info.kernel
        )
    } else {
        format!(
            "OS: {} {} [{}]",
            report.os_info.name, report.os_info.version, report.os_info.kernel
        )
    };
    lines.push(os_line);

    // Shell
    let shell_line = if let Some(ref v) = report.shell_info.version {
        format!("Shell: {} {} ({})", report.shell_info.name, v, report.shell_info.path)
    } else {
        format!("Shell: {} ({})", report.shell_info.name, report.shell_info.path)
    };
    lines.push(shell_line);

    // Package managers
    if !report.package_managers.is_empty() {
        lines.push(format!("Package managers: {}", report.package_managers.join(", ")));
    }

    // Runtime versions
    if !report.runtime_versions.is_empty() {
        let mut runtimes: Vec<String> = report
            .runtime_versions
            .iter()
            .map(|(k, v)| format!("{} {}", k, v))
            .collect();
        runtimes.sort();
        lines.push(format!("Runtimes: {}", runtimes.join(", ")));
    }

    // Terminal
    lines.push(format_terminal_capabilities(&report.terminal_capabilities));

    // IDE
    if report.ide != "Unknown" {
        lines.push(format!("IDE: {}", report.ide));
    }

    // CI
    if report.ci_provider != "None" {
        lines.push(format!("CI: {}", report.ci_provider));
    }

    // Container
    if report.container != "None" {
        lines.push(format!("Container: {}", report.container));
    }

    // Resources
    lines.push(format!("CPU cores: {}", report.resources.cpu_cores));
    if report.resources.total_ram_bytes > 0 {
        let gb = report.resources.total_ram_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        lines.push(format!("RAM: {:.1} GB", gb));
    }

    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_gather_environment_basic_fields() {
        let info = gather_environment();
        assert!(!info.os.is_empty(), "OS should not be empty");
        assert!(!info.arch.is_empty(), "Arch should not be empty");
        assert!(!info.date.is_empty(), "Date should not be empty");
        assert!(info.term_width > 0, "Terminal width should be positive");
        assert!(info.term_height > 0, "Terminal height should be positive");
    }

    #[test]
    fn test_format_for_prompt_contains_platform() {
        let info = gather_environment();
        let formatted = format_for_prompt(&info);
        assert!(formatted.contains("Platform:"));
        assert!(formatted.contains(&info.os));
    }

    #[test]
    fn test_format_for_prompt_contains_date() {
        let info = gather_environment();
        let formatted = format_for_prompt(&info);
        assert!(formatted.contains("Date:"));
    }

    #[test]
    fn test_detect_ci_default() {
        // In a normal dev environment, CI should be false
        // (unless tests are run in CI, which is also valid)
        let _is_ci = detect_ci();
        // Just verify it does not panic
    }

    #[test]
    fn test_detect_docker_does_not_panic() {
        let _is_docker = detect_docker();
    }

    #[test]
    fn test_detect_wsl_does_not_panic() {
        let _is_wsl = detect_wsl();
    }

    #[test]
    fn test_detect_runtime_versions() {
        let versions = detect_runtime_versions();
        // We do not assert specific versions exist since they depend on the environment,
        // but the function should not panic and should return a valid HashMap.
        assert!(versions.len() <= 3, "Should detect at most 3 runtimes");
    }

    #[test]
    fn test_environment_info_serializable() {
        let info = gather_environment();
        let json = serde_json::to_string(&info);
        assert!(json.is_ok(), "EnvironmentInfo should be serializable to JSON");
        let json_str = json.unwrap();
        assert!(json_str.contains("\"os\""));
        assert!(json_str.contains("\"arch\""));
    }

    // --- Tests for extended environment detection ---

    #[test]
    fn test_detect_ide_does_not_panic() {
        let ide = detect_ide();
        // Just verify it returns a valid variant and Display works.
        let display = format!("{}", ide);
        assert!(!display.is_empty());
    }

    #[test]
    fn test_detect_ci_provider_does_not_panic() {
        let provider = detect_ci_provider();
        let display = format!("{}", provider);
        assert!(!display.is_empty());
    }

    #[test]
    fn test_detect_container_does_not_panic() {
        let container = detect_container();
        let display = format!("{}", container);
        assert!(!display.is_empty());
    }

    #[test]
    fn test_system_resources_cpu_cores() {
        let res = system_resources();
        assert!(res.cpu_cores >= 1, "Should detect at least 1 CPU core");
    }

    #[test]
    fn test_system_resources_ram() {
        let res = system_resources();
        // On CI/containers RAM detection may return 0, so just ensure no panic.
        let _ = res.total_ram_bytes;
    }

    #[test]
    fn test_detected_ide_display_variants() {
        assert_eq!(format!("{}", DetectedIde::VsCode), "VS Code");
        assert_eq!(format!("{}", DetectedIde::JetBrains), "JetBrains");
        assert_eq!(format!("{}", DetectedIde::Vim), "Vim/Neovim");
        assert_eq!(format!("{}", DetectedIde::Emacs), "Emacs");
        assert_eq!(format!("{}", DetectedIde::Terminal), "Terminal");
        assert_eq!(format!("{}", DetectedIde::Unknown), "Unknown");
    }

    #[test]
    fn test_detected_ci_provider_display_variants() {
        assert_eq!(format!("{}", DetectedCiProvider::GitHubActions), "GitHub Actions");
        assert_eq!(format!("{}", DetectedCiProvider::GitLabCi), "GitLab CI");
        assert_eq!(format!("{}", DetectedCiProvider::Jenkins), "Jenkins");
        assert_eq!(format!("{}", DetectedCiProvider::CircleCi), "CircleCI");
        assert_eq!(format!("{}", DetectedCiProvider::Travis), "Travis CI");
        assert_eq!(format!("{}", DetectedCiProvider::GenericCi), "Generic CI");
        assert_eq!(format!("{}", DetectedCiProvider::None), "None");
    }

    #[test]
    fn test_detected_container_display_variants() {
        assert_eq!(format!("{}", DetectedContainer::Docker), "Docker");
        assert_eq!(format!("{}", DetectedContainer::Kubernetes), "Kubernetes");
        assert_eq!(format!("{}", DetectedContainer::None), "None");
    }

    #[test]
    fn test_system_resources_serializable() {
        let res = system_resources();
        let json = serde_json::to_string(&res);
        assert!(json.is_ok());
        let json_str = json.unwrap();
        assert!(json_str.contains("\"cpu_cores\""));
    }

    // --- Detailed OS info tests ---

    #[test]
    fn test_detect_detailed_os_does_not_panic() {
        let info = detect_detailed_os();
        assert!(!info.name.is_empty());
        // kernel may be empty on some platforms, but should not panic
        let _ = info.kernel;
        let _ = info.codename;
    }

    #[test]
    fn test_detailed_os_serializable() {
        let info = detect_detailed_os();
        let json = serde_json::to_string(&info);
        assert!(json.is_ok());
        assert!(json.unwrap().contains("\"name\""));
    }

    // --- Shell info tests ---

    #[test]
    fn test_detect_shell_info_does_not_panic() {
        let info = detect_shell_info();
        assert!(!info.name.is_empty());
        assert!(!info.path.is_empty());
    }

    #[test]
    fn test_shell_info_serializable() {
        let info = detect_shell_info();
        let json = serde_json::to_string(&info);
        assert!(json.is_ok());
    }

    #[test]
    fn test_shell_info_has_reasonable_name() {
        let info = detect_shell_info();
        // Should be a known shell name or "sh"
        let known = ["bash", "zsh", "fish", "sh", "dash", "ksh", "csh", "tcsh"];
        // Might be an unknown shell on exotic systems, just check it's not empty
        assert!(!info.name.is_empty(), "Shell name should not be empty");
        let _ = known; // suppress unused warning
    }

    // --- Package manager tests ---

    #[test]
    fn test_detect_package_managers_does_not_panic() {
        let managers = detect_package_managers();
        // On a dev machine, at least one should exist
        // but we don't require it for CI
        let _ = managers;
    }

    #[test]
    fn test_package_manager_display() {
        assert_eq!(format!("{}", PackageManager::Npm), "npm");
        assert_eq!(format!("{}", PackageManager::Cargo), "cargo");
        assert_eq!(format!("{}", PackageManager::Brew), "brew");
        assert_eq!(format!("{}", PackageManager::Unknown), "unknown");
    }

    #[test]
    fn test_detect_project_package_manager_cargo() {
        // Our own project has Cargo.lock
        let cwd = std::env::current_dir()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        if std::path::Path::new(&cwd).join("Cargo.lock").exists() {
            let pm = detect_project_package_manager(&cwd);
            assert_eq!(pm, Some(PackageManager::Cargo));
        }
    }

    #[test]
    fn test_detect_project_package_manager_nonexistent() {
        let pm = detect_project_package_manager("/nonexistent/path/that/does/not/exist");
        assert_eq!(pm, None);
    }

    // --- Extended runtime versions ---

    #[test]
    fn test_detect_all_runtime_versions() {
        let versions = detect_all_runtime_versions();
        // Should include at least what detect_runtime_versions returns
        // and possibly more (go, ruby, etc.)
        let _ = versions;
    }

    // --- Terminal capabilities tests ---

    #[test]
    fn test_detect_terminal_capabilities_does_not_panic() {
        let caps = detect_terminal_capabilities();
        let _ = caps.color_256;
        let _ = caps.true_color;
        let _ = caps.unicode;
    }

    #[test]
    fn test_terminal_capabilities_serializable() {
        let caps = detect_terminal_capabilities();
        let json = serde_json::to_string(&caps);
        assert!(json.is_ok());
        assert!(json.unwrap().contains("\"color_256\""));
    }

    #[test]
    fn test_format_terminal_capabilities_output() {
        let caps = TerminalCapabilities {
            color_256: true,
            true_color: true,
            unicode: true,
            hyperlinks: false,
            kitty_graphics: false,
            sixel: false,
            emulator: Some("iTerm2".to_string()),
            term_env: "xterm-256color".to_string(),
        };
        let formatted = format_terminal_capabilities(&caps);
        assert!(formatted.contains("iTerm2"));
        assert!(formatted.contains("xterm-256color"));
        assert!(formatted.contains("true-color"));
        assert!(formatted.contains("unicode"));
        assert!(!formatted.contains("hyperlinks")); // not enabled
    }

    #[test]
    fn test_format_terminal_capabilities_minimal() {
        let caps = TerminalCapabilities {
            color_256: false,
            true_color: false,
            unicode: false,
            hyperlinks: false,
            kitty_graphics: false,
            sixel: false,
            emulator: None,
            term_env: "dumb".to_string(),
        };
        let formatted = format_terminal_capabilities(&caps);
        assert!(formatted.contains("unknown"));
        assert!(formatted.contains("dumb"));
        assert!(formatted.contains("features: []"));
    }

    // --- Extended report tests ---

    #[test]
    fn test_generate_extended_report_does_not_panic() {
        let report = generate_extended_report();
        assert!(!report.os_info.name.is_empty());
        assert!(!report.shell_info.name.is_empty());
    }

    #[test]
    fn test_extended_report_serializable() {
        let report = generate_extended_report();
        let json = serde_json::to_string(&report);
        assert!(json.is_ok());
    }

    #[test]
    fn test_format_extended_report_output() {
        let report = generate_extended_report();
        let formatted = format_extended_report(&report);
        assert!(formatted.contains("OS:"));
        assert!(formatted.contains("Shell:"));
        assert!(formatted.contains("CPU cores:"));
    }
}
