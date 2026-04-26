//! 权限相关常量
//!
//! 定义危险命令、敏感路径、只读工具等权限控制相关的常量和判断函数。

/// 危险命令列表（可能造成不可逆操作）
pub const DANGEROUS_COMMANDS: &[&str] = &[
    "rm",
    "rmdir",
    "kill",
    "killall",
    "shutdown",
    "reboot",
    "halt",
    "poweroff",
    "mkfs",
    "dd",
    "fdisk",
    "parted",
    "format",
    "del",
    "chmod",
    "chown",
    "chgrp",
    "iptables",
    "systemctl",
    "launchctl",
];

/// 敏感文件路径（不应被读取或修改）
pub const SENSITIVE_PATHS: &[&str] = &[
    "/etc/passwd",
    "/etc/shadow",
    "/etc/sudoers",
    "~/.ssh",
    "~/.gnupg",
    "~/.aws/credentials",
    "~/.config/gcloud",
    "~/.netrc",
    "~/.npmrc",
    "~/.pypirc",
    ".env",
    ".env.local",
    ".env.production",
    "id_rsa",
    "id_ed25519",
    "credentials.json",
    "service-account.json",
];

/// 只读工具（不会修改文件系统或外部状态）
pub const SAFE_READ_ONLY_TOOLS: &[&str] = &[
    "Read",
    "Glob",
    "Grep",
    "WebSearch",
    "WebFetch",
    "TaskList",
    "TaskGet",
    "CronList",
];

/// 需要用户确认的工具
pub const REQUIRES_CONFIRMATION: &[&str] = &[
    "Bash",
    "Write",
    "Edit",
    "NotebookEdit",
    "TaskCreate",
    "CronCreate",
    "CronDelete",
];

/// 判断命令是否属于危险命令
///
/// 提取命令行的第一个 token（基本命令名）与危险命令列表比对。
pub fn is_dangerous_command(cmd: &str) -> bool {
    let trimmed = cmd.trim();
    // 提取第一个 token（忽略 sudo、env 等前缀）
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    for token in &tokens {
        // 跳过常见的前缀命令
        if *token == "sudo" || *token == "env" || *token == "nohup" || *token == "nice" {
            continue;
        }
        // 提取命令基本名（去掉路径前缀，如 /usr/bin/rm -> rm）
        let base = token.rsplit('/').next().unwrap_or(token);
        // 精确匹配或前缀匹配（如 mkfs.ext4 匹配 mkfs）
        return DANGEROUS_COMMANDS.iter().any(|&cmd| {
            base == cmd || base.starts_with(&format!("{}.", cmd))
        });
    }
    false
}

/// 判断路径是否为敏感路径
///
/// 检查给定路径是否包含敏感路径列表中的任意一项。
pub fn is_sensitive_path(path: &str) -> bool {
    let normalized = path.replace('\\', "/");
    SENSITIVE_PATHS.iter().any(|sensitive| {
        let s = sensitive.replace('\\', "/");
        normalized.contains(&s) || normalized.ends_with(&s)
    })
}

/// 判断工具是否需要用户确认
pub fn requires_confirmation(tool: &str) -> bool {
    REQUIRES_CONFIRMATION.contains(&tool)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_dangerous_command_basic() {
        assert!(is_dangerous_command("rm -rf /"));
        assert!(is_dangerous_command("kill -9 1234"));
        assert!(is_dangerous_command("shutdown -h now"));
        assert!(is_dangerous_command("mkfs.ext4 /dev/sda1"));
    }

    #[test]
    fn test_is_dangerous_command_with_sudo() {
        assert!(is_dangerous_command("sudo rm -rf /tmp"));
        assert!(is_dangerous_command("sudo kill 1234"));
    }

    #[test]
    fn test_is_dangerous_command_safe() {
        assert!(!is_dangerous_command("ls -la"));
        assert!(!is_dangerous_command("cat /etc/hosts"));
        assert!(!is_dangerous_command("echo hello"));
        assert!(!is_dangerous_command("git status"));
    }

    #[test]
    fn test_is_dangerous_command_full_path() {
        assert!(is_dangerous_command("/usr/bin/rm -rf /tmp"));
        assert!(is_dangerous_command("sudo /sbin/shutdown -h now"));
    }

    #[test]
    fn test_is_sensitive_path() {
        assert!(is_sensitive_path("/etc/passwd"));
        assert!(is_sensitive_path("/home/user/.ssh/id_rsa"));
        assert!(is_sensitive_path("/project/.env"));
        assert!(is_sensitive_path("~/.aws/credentials"));
        assert!(!is_sensitive_path("/home/user/project/src/main.rs"));
        assert!(!is_sensitive_path("/tmp/output.txt"));
    }

    #[test]
    fn test_requires_confirmation() {
        assert!(requires_confirmation("Bash"));
        assert!(requires_confirmation("Write"));
        assert!(requires_confirmation("Edit"));
        assert!(!requires_confirmation("Read"));
        assert!(!requires_confirmation("Glob"));
        assert!(!requires_confirmation("Grep"));
    }

    #[test]
    fn test_safe_read_only_tools_no_overlap() {
        // 只读工具不应出现在需要确认的列表中
        for tool in SAFE_READ_ONLY_TOOLS {
            assert!(
                !REQUIRES_CONFIRMATION.contains(tool),
                "read-only tool '{}' should not require confirmation",
                tool
            );
        }
    }

    #[test]
    fn test_is_dangerous_command_empty() {
        assert!(!is_dangerous_command(""));
        assert!(!is_dangerous_command("   "));
    }
}
