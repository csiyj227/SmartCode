//! PowerShell 特有权限检查
//!
//! 对标 CC: `tools/PowerShellTool/permissions.ts`

/// PowerShell 执行策略
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecutionPolicy {
    Restricted,
    AllSigned,
    RemoteSigned,
    Unrestricted,
    Bypass,
}

/// 权限检查结果
#[derive(Debug, Clone)]
pub struct PermissionCheck {
    pub allowed: bool,
    pub reason: Option<String>,
    pub requires_elevation: bool,
}

/// 检查命令是否需要管理员权限
pub fn needs_elevation(command: &str) -> bool {
    let lower = command.to_lowercase();
    let elevated_patterns = [
        "set-executionpolicy",
        "new-service",
        "stop-service",
        "start-service",
        "restart-service",
        "install-module",
        "set-itemproper",
        "net user",
        "net localgroup",
        "netsh",
        "bcdedit",
        "dism",
        "sfc",
    ];
    elevated_patterns.iter().any(|p| lower.contains(p))
}

/// 检查命令是否访问敏感注册表路径
pub fn accesses_sensitive_registry(command: &str) -> bool {
    let lower = command.to_lowercase();
    let sensitive = [
        "hklm:\\software\\microsoft\\windows\\currentversion\\run",
        "hklm:\\system\\currentcontrolset\\services",
        "hklm:\\software\\policies",
        "hkcu:\\software\\microsoft\\windows\\currentversion\\run",
    ];
    sensitive.iter().any(|p| lower.contains(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_elevation_needed() {
        assert!(needs_elevation("Set-ExecutionPolicy RemoteSigned"));
        assert!(needs_elevation("Stop-Service wuauserv"));
        assert!(!needs_elevation("Get-Process"));
    }

    #[test]
    fn test_sensitive_registry() {
        assert!(accesses_sensitive_registry(
            "Get-ItemProperty HKLM:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run"
        ));
        assert!(!accesses_sensitive_registry("Get-ItemProperty HKCU:\\Software\\MyApp"));
    }
}
