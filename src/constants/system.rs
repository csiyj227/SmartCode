//! 系统检测工具
//!
//! 操作系统、Shell、平台信息检测及常用系统函数。

use std::path::PathBuf;

/// 检测当前操作系统
///
/// 返回 "darwin"、"linux" 或 "windows"
pub fn detect_os() -> &'static str {
    if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "unknown"
    }
}

/// 检测当前 Shell
///
/// 读取 SHELL 环境变量，提取 Shell 名称（如 "zsh"、"bash"）。
/// Windows 下返回 "powershell"。
pub fn detect_shell() -> String {
    if cfg!(target_os = "windows") {
        return std::env::var("COMSPEC")
            .unwrap_or_else(|_| "powershell".to_string());
    }
    std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string())
}

/// 检测平台详细信息
///
/// 返回类似 "darwin arm64"、"linux x86_64" 的字符串
pub fn detect_platform_info() -> String {
    let os = detect_os();
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else if cfg!(target_arch = "x86_64") {
        "x86_64"
    } else if cfg!(target_arch = "x86") {
        "x86"
    } else {
        "unknown"
    };
    format!("{os} {arch}")
}

/// 检测指定路径是否是 Git 仓库
///
/// 通过检查 `.git` 目录或文件是否存在来判断
pub fn is_git_repo(path: &str) -> bool {
    let git_path = PathBuf::from(path).join(".git");
    git_path.exists()
}

/// 获取当前日期（YYYY-MM-DD 格式）
pub fn current_date() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// 获取用户主目录
pub fn home_dir() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

/// 获取 Shell 名称（从完整路径中提取）
///
/// 例如 "/bin/zsh" -> "zsh"
pub fn shell_name(shell_path: &str) -> &str {
    shell_path
        .rsplit('/')
        .next()
        .unwrap_or(shell_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_detect_os_returns_known_value() {
        let os = detect_os();
        assert!(
            ["darwin", "linux", "windows", "unknown"].contains(&os),
            "Unexpected OS: {}",
            os,
        );
    }

    #[test]
    fn test_detect_shell_not_empty() {
        let shell = detect_shell();
        assert!(!shell.is_empty());
    }

    #[test]
    fn test_detect_platform_info_format() {
        let info = detect_platform_info();
        // 应包含 OS 和架构，以空格分隔
        assert!(info.contains(' '), "Expected space in platform info: {}", info);
    }

    #[test]
    fn test_is_git_repo_nonexistent() {
        assert!(!is_git_repo("/tmp/nonexistent_path_12345"));
    }

    #[test]
    fn test_current_date_format() {
        let date = current_date();
        // 格式: YYYY-MM-DD
        assert_eq!(date.len(), 10);
        assert_eq!(date.as_bytes()[4], b'-');
        assert_eq!(date.as_bytes()[7], b'-');
    }

    #[test]
    fn test_home_dir_not_empty() {
        let home = home_dir();
        assert!(!home.as_os_str().is_empty());
    }

    #[test]
    fn test_shell_name_extraction() {
        assert_eq!(shell_name("/bin/zsh"), "zsh");
        assert_eq!(shell_name("/usr/bin/bash"), "bash");
        assert_eq!(shell_name("powershell"), "powershell");
    }
}
