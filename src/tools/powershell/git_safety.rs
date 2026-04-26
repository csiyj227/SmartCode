//! PowerShell 中的 Git 命令安全检查
//!
//! 对标 CC: `tools/PowerShellTool/gitSafety.ts`

/// 危险 Git 操作
const DANGEROUS_GIT_OPS: &[&str] = &[
    "git push --force",
    "git push -f",
    "git reset --hard",
    "git clean -fd",
    "git clean -fx",
    "git checkout -- .",
    "git stash drop",
    "git branch -D",
    "git rebase -i",
];

/// 检查 PowerShell 命令中的 Git 安全
pub fn check_git_safety(command: &str) -> Option<GitSafetyWarning> {
    let lower = command.to_lowercase();

    if !lower.contains("git") {
        return None;
    }

    for op in DANGEROUS_GIT_OPS {
        if lower.contains(&op.to_lowercase()) {
            return Some(GitSafetyWarning {
                command: op.to_string(),
                severity: if op.contains("--force") || op.contains("-f") || op.contains("--hard") {
                    Severity::High
                } else {
                    Severity::Medium
                },
                message: format!("Dangerous git operation: {}", op),
            });
        }
    }

    // Check force push to main/master
    if (lower.contains("git push") && lower.contains("--force"))
        || (lower.contains("git push") && lower.contains("-f"))
    {
        if lower.contains("main") || lower.contains("master") {
            return Some(GitSafetyWarning {
                command: command.to_string(),
                severity: Severity::Critical,
                message: "Force pushing to main/master branch".to_string(),
            });
        }
    }

    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Low,
    Medium,
    High,
    Critical,
}

#[derive(Debug, Clone)]
pub struct GitSafetyWarning {
    pub command: String,
    pub severity: Severity,
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_safe_git() {
        assert!(check_git_safety("git status").is_none());
        assert!(check_git_safety("git log --oneline").is_none());
        assert!(check_git_safety("git add .").is_none());
    }

    #[test]
    fn test_dangerous_git() {
        let w = check_git_safety("git push --force origin main").unwrap();
        assert_eq!(w.severity, Severity::High);

        let w = check_git_safety("git reset --hard HEAD~3").unwrap();
        assert_eq!(w.severity, Severity::High);
    }

    #[test]
    fn test_non_git() {
        assert!(check_git_safety("Get-Process").is_none());
    }
}
