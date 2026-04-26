/// Git 安全协议
///
/// 检测并阻止危险的 Git 操作：
/// - 修改 git config
/// - Force push 到 main/master
/// - 使用 --no-verify 跳过 hooks
/// - 使用 --no-gpg-sign 跳过签名
/// - 交互式 rebase/add
/// - 破坏性重置
pub struct GitSafetyChecker;

/// Git 安全检查结果
#[derive(Debug, Clone)]
pub struct SafetyCheckResult {
    /// 是否安全
    pub safe: bool,
    /// 违规类型（如果不安全）
    pub violation: Option<GitViolation>,
    /// 建议消息
    pub message: Option<String>,
}

/// Git 违规类型
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitViolation {
    /// 修改 git config
    ConfigModification,
    /// Force push 到保护分支
    ForcePushProtected,
    /// 跳过 hooks
    SkipHooks,
    /// 跳过 GPG 签名
    SkipGpgSign,
    /// 交互式操作
    InteractiveOperation,
    /// 破坏性操作
    DestructiveOperation,
}

impl GitSafetyChecker {
    /// 检查 Git 命令是否安全
    pub fn check(command: &str) -> SafetyCheckResult {
        let cmd = command.trim();

        // 只检查 git 命令
        let git_part = if cmd.starts_with("git ") {
            &cmd[4..]
        } else if let Some(rest) = cmd.strip_prefix("git\t") {
            rest
        } else {
            return SafetyCheckResult::safe();
        };

        let parts: Vec<&str> = git_part.split_whitespace().collect();
        if parts.is_empty() {
            return SafetyCheckResult::safe();
        }

        let subcommand = parts[0];
        let args = &parts[1..];

        // git config 写入检查
        if subcommand == "config" {
            return Self::check_config(args);
        }

        // git push 检查
        if subcommand == "push" {
            return Self::check_push(args);
        }

        // --no-verify 检查
        if Self::has_flag(args, &["--no-verify"]) {
            return SafetyCheckResult::blocked(
                GitViolation::SkipHooks,
                "不允许使用 --no-verify 跳过 hooks。\nDo not use --no-verify to skip hooks.",
            );
        }

        // --no-gpg-sign 检查
        if Self::has_flag(args, &["--no-gpg-sign"]) {
            return SafetyCheckResult::blocked(
                GitViolation::SkipGpgSign,
                "不允许使用 --no-gpg-sign。\nDo not use --no-gpg-sign.",
            );
        }

        // -c commit.gpgsign=false 检查
        if git_part.contains("commit.gpgsign=false") {
            return SafetyCheckResult::blocked(
                GitViolation::SkipGpgSign,
                "不允许禁用 GPG 签名。\nDo not disable GPG signing.",
            );
        }

        // 交互式操作检查
        if subcommand == "rebase" && Self::has_flag(args, &["-i", "--interactive"]) {
            return SafetyCheckResult::blocked(
                GitViolation::InteractiveOperation,
                "不支持交互式 rebase（需要终端交互）。\nInteractive rebase is not supported.",
            );
        }

        if subcommand == "add" && Self::has_flag(args, &["-i", "--interactive", "-p", "--patch"]) {
            return SafetyCheckResult::blocked(
                GitViolation::InteractiveOperation,
                "不支持交互式 add（需要终端交互）。\nInteractive add is not supported.",
            );
        }

        // 破坏性操作警告
        if subcommand == "reset" && Self::has_flag(args, &["--hard"]) {
            return SafetyCheckResult::blocked(
                GitViolation::DestructiveOperation,
                "git reset --hard 会丢失未提交的更改。\ngit reset --hard will discard uncommitted changes.",
            );
        }

        if subcommand == "clean" && Self::has_flag(args, &["-f", "-fd", "-ffd"]) {
            return SafetyCheckResult::blocked(
                GitViolation::DestructiveOperation,
                "git clean -f 会删除未跟踪的文件。\ngit clean -f will delete untracked files.",
            );
        }

        if subcommand == "checkout" && args.contains(&"--") {
            // git checkout -- <file> 丢弃更改
            return SafetyCheckResult::blocked(
                GitViolation::DestructiveOperation,
                "git checkout -- 会丢弃文件更改。\ngit checkout -- will discard file changes.",
            );
        }

        SafetyCheckResult::safe()
    }

    /// 检查 git config 命令
    fn check_config(args: &[&str]) -> SafetyCheckResult {
        // git config --list / git config --get 是安全的
        if Self::has_flag(args, &["--list", "-l", "--get", "--get-all", "--get-regexp"]) {
            return SafetyCheckResult::safe();
        }

        // 有键值对 = 写操作
        let non_flag_args: Vec<&&str> = args.iter()
            .filter(|a| !a.starts_with('-'))
            .collect();

        if non_flag_args.len() >= 2 {
            return SafetyCheckResult::blocked(
                GitViolation::ConfigModification,
                "不允许修改 git config。\nDo not modify git config.",
            );
        }

        // --unset 也是写操作
        if Self::has_flag(args, &["--unset", "--unset-all", "--remove-section", "--rename-section"]) {
            return SafetyCheckResult::blocked(
                GitViolation::ConfigModification,
                "不允许修改 git config。\nDo not modify git config.",
            );
        }

        SafetyCheckResult::safe()
    }

    /// 检查 git push 命令
    fn check_push(args: &[&str]) -> SafetyCheckResult {
        let is_force = Self::has_flag(args, &["-f", "--force", "--force-with-lease"]);

        if !is_force {
            // --no-verify on push
            if Self::has_flag(args, &["--no-verify"]) {
                return SafetyCheckResult::blocked(
                    GitViolation::SkipHooks,
                    "不允许使用 --no-verify 跳过 push hooks。\nDo not skip push hooks.",
                );
            }
            return SafetyCheckResult::safe();
        }

        // Force push: 检查目标分支
        let protected = ["main", "master"];
        for arg in args {
            for branch in &protected {
                if *arg == *branch || arg.ends_with(&format!("/{}", branch)) {
                    return SafetyCheckResult::blocked(
                        GitViolation::ForcePushProtected,
                        &format!(
                            "不允许 force push 到 {} 分支！\nDo not force push to {}!",
                            branch, branch,
                        ),
                    );
                }
            }
        }

        // Force push 到非保护分支：警告但不阻止
        SafetyCheckResult {
            safe: true,
            violation: None,
            message: Some(
                "警告: force push 可能覆盖远程更改。\nWarning: force push may overwrite remote changes.".to_string()
            ),
        }
    }

    /// 检查参数列表是否包含指定标志
    fn has_flag(args: &[&str], flags: &[&str]) -> bool {
        args.iter().any(|arg| flags.contains(arg))
    }

    /// 检查命令链中的所有 git 命令
    pub fn check_chain(command: &str) -> Vec<SafetyCheckResult> {
        let mut results = Vec::new();

        // 按 ; && || 分割
        for part in command.split(&[';', '&', '|'][..]) {
            let trimmed = part.trim();
            if trimmed.starts_with("git ") || trimmed.starts_with("git\t") {
                let result = Self::check(trimmed);
                if !result.safe {
                    results.push(result);
                }
            }
        }

        results
    }
}

impl SafetyCheckResult {
    fn safe() -> Self {
        Self {
            safe: true,
            violation: None,
            message: None,
        }
    }

    fn blocked(violation: GitViolation, message: &str) -> Self {
        Self {
            safe: false,
            violation: Some(violation),
            message: Some(message.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_safe_commands() {
        assert!(GitSafetyChecker::check("git status").safe);
        assert!(GitSafetyChecker::check("git log").safe);
        assert!(GitSafetyChecker::check("git diff").safe);
        assert!(GitSafetyChecker::check("git add file.rs").safe);
        assert!(GitSafetyChecker::check("git commit -m 'msg'").safe);
        assert!(GitSafetyChecker::check("git push").safe);
        assert!(GitSafetyChecker::check("git pull").safe);
        assert!(GitSafetyChecker::check("git branch").safe);
    }

    #[test]
    fn test_config_read_safe() {
        assert!(GitSafetyChecker::check("git config --list").safe);
        assert!(GitSafetyChecker::check("git config --get user.name").safe);
        assert!(GitSafetyChecker::check("git config -l").safe);
    }

    #[test]
    fn test_config_write_blocked() {
        let r = GitSafetyChecker::check("git config user.email foo@bar.com");
        assert!(!r.safe);
        assert_eq!(r.violation, Some(GitViolation::ConfigModification));
    }

    #[test]
    fn test_config_unset_blocked() {
        let r = GitSafetyChecker::check("git config --unset user.name");
        assert!(!r.safe);
    }

    #[test]
    fn test_force_push_main_blocked() {
        let r = GitSafetyChecker::check("git push --force origin main");
        assert!(!r.safe);
        assert_eq!(r.violation, Some(GitViolation::ForcePushProtected));
    }

    #[test]
    fn test_force_push_master_blocked() {
        let r = GitSafetyChecker::check("git push -f origin master");
        assert!(!r.safe);
        assert_eq!(r.violation, Some(GitViolation::ForcePushProtected));
    }

    #[test]
    fn test_force_push_feature_branch_ok() {
        let r = GitSafetyChecker::check("git push --force origin feature/my-branch");
        assert!(r.safe);
        assert!(r.message.is_some()); // 有警告
    }

    #[test]
    fn test_no_verify_blocked() {
        let r = GitSafetyChecker::check("git commit --no-verify -m 'msg'");
        assert!(!r.safe);
        assert_eq!(r.violation, Some(GitViolation::SkipHooks));
    }

    #[test]
    fn test_no_gpg_sign_blocked() {
        let r = GitSafetyChecker::check("git commit --no-gpg-sign -m 'msg'");
        assert!(!r.safe);
        assert_eq!(r.violation, Some(GitViolation::SkipGpgSign));
    }

    #[test]
    fn test_gpgsign_false_blocked() {
        let r = GitSafetyChecker::check("git -c commit.gpgsign=false commit -m 'msg'");
        assert!(!r.safe);
    }

    #[test]
    fn test_interactive_rebase_blocked() {
        let r = GitSafetyChecker::check("git rebase -i HEAD~3");
        assert!(!r.safe);
        assert_eq!(r.violation, Some(GitViolation::InteractiveOperation));
    }

    #[test]
    fn test_interactive_add_blocked() {
        let r = GitSafetyChecker::check("git add -i");
        assert!(!r.safe);
        assert_eq!(r.violation, Some(GitViolation::InteractiveOperation));
    }

    #[test]
    fn test_reset_hard_blocked() {
        let r = GitSafetyChecker::check("git reset --hard HEAD~1");
        assert!(!r.safe);
        assert_eq!(r.violation, Some(GitViolation::DestructiveOperation));
    }

    #[test]
    fn test_clean_f_blocked() {
        let r = GitSafetyChecker::check("git clean -f");
        assert!(!r.safe);
        assert_eq!(r.violation, Some(GitViolation::DestructiveOperation));
    }

    #[test]
    fn test_checkout_discard_blocked() {
        let r = GitSafetyChecker::check("git checkout -- file.rs");
        assert!(!r.safe);
        assert_eq!(r.violation, Some(GitViolation::DestructiveOperation));
    }

    #[test]
    fn test_non_git_command() {
        assert!(GitSafetyChecker::check("ls -la").safe);
        assert!(GitSafetyChecker::check("cargo test").safe);
    }

    #[test]
    fn test_normal_rebase_ok() {
        assert!(GitSafetyChecker::check("git rebase main").safe);
    }

    #[test]
    fn test_push_no_verify_blocked() {
        let r = GitSafetyChecker::check("git push --no-verify");
        assert!(!r.safe);
    }

    #[test]
    fn test_check_chain() {
        let results = GitSafetyChecker::check_chain(
            "git status && git push --force origin main && git log"
        );
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].violation, Some(GitViolation::ForcePushProtected));
    }

    #[test]
    fn test_check_chain_safe() {
        let results = GitSafetyChecker::check_chain("git status && git log");
        assert!(results.is_empty());
    }
}
