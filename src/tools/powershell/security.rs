//! PowerShell 命令安全检查
//!
//! 对标 CC: `tools/PowerShellTool/security.ts`

/// 危险命令模式
const DANGEROUS_PATTERNS: &[&str] = &[
    "Remove-Item -Recurse -Force",
    "rm -rf",
    "Format-Volume",
    "Clear-Disk",
    "Stop-Computer",
    "Restart-Computer",
    "Set-ExecutionPolicy Unrestricted",
    "Invoke-Expression",
    "iex(",
    "DownloadString(",
    "New-Object Net.WebClient",
    "Start-BitsTransfer",
    "reg delete",
    "Remove-ItemProperty",
];

/// 安全只读命令前缀
const SAFE_READONLY: &[&str] = &[
    "Get-",
    "Test-",
    "Measure-",
    "Select-",
    "Where-Object",
    "Format-",
    "ConvertTo-",
    "ConvertFrom-",
    "Out-String",
    "Write-Host",
    "Write-Output",
    "dir",
    "ls",
    "cat",
    "type",
    "echo",
];

/// 检查命令安全性，返回 None 为安全，Some(reason) 为不安全
pub fn check_command(command: &str) -> Option<String> {
    let lower = command.to_lowercase();

    for pattern in DANGEROUS_PATTERNS {
        if lower.contains(&pattern.to_lowercase()) {
            return Some(format!("Command contains dangerous pattern: {}", pattern));
        }
    }

    // 检查潜在的命令注入
    if lower.contains("$(") || lower.contains("`(") {
        // Subexpression is allowed but flagged
        // Only block obvious injection patterns
        if lower.contains("iex") || lower.contains("invoke-expression") {
            return Some("Potential code injection via subexpression".to_string());
        }
    }

    None
}

/// 检查命令是否为安全只读命令
pub fn is_safe_readonly(command: &str) -> bool {
    let trimmed = command.trim();
    SAFE_READONLY
        .iter()
        .any(|prefix| trimmed.starts_with(prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_safe_commands() {
        assert!(is_safe_readonly("Get-Process"));
        assert!(is_safe_readonly("Test-Path C:\\temp"));
        assert!(is_safe_readonly("dir C:\\"));
        assert!(!is_safe_readonly("Remove-Item foo"));
    }

    #[test]
    fn test_dangerous_commands() {
        assert!(check_command("Remove-Item -Recurse -Force C:\\").is_some());
        assert!(check_command("Format-Volume D:").is_some());
        assert!(check_command("Invoke-Expression $code").is_some());
    }

    #[test]
    fn test_safe_pass() {
        assert!(check_command("Get-ChildItem C:\\").is_none());
        assert!(check_command("Set-Location C:\\Users").is_none());
    }
}
