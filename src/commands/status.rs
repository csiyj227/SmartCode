//! `/status` command -- system status display
//!
//! Shows git status, session info, model, and other environment details.

use async_trait::async_trait;
use super::types::*;

/// Status command
pub struct StatusCommand;

/// Run a git command in the given directory and return trimmed stdout
fn git_output(cwd: &str, args: &[&str]) -> Option<String> {
    std::process::Command::new("git")
        .args(args)
        .current_dir(cwd)
        .output()
        .ok()
        .and_then(|o| {
            if o.status.success() {
                Some(String::from_utf8_lossy(&o.stdout).trim().to_string())
            } else {
                None
            }
        })
}

/// Check if directory is a git repo
fn is_git_repo(cwd: &str) -> bool {
    git_output(cwd, &["rev-parse", "--git-dir"]).is_some()
}

/// Get current branch name
fn git_branch(cwd: &str) -> Option<String> {
    git_output(cwd, &["rev-parse", "--abbrev-ref", "HEAD"])
}

/// Get short commit hash
fn git_commit_short(cwd: &str) -> Option<String> {
    git_output(cwd, &["rev-parse", "--short", "HEAD"])
}

/// Get count of changed files
fn git_changed_count(cwd: &str) -> (usize, usize, usize) {
    // staged, unstaged, untracked
    let staged = git_output(cwd, &["diff", "--cached", "--name-only"])
        .map(|s| s.lines().filter(|l| !l.is_empty()).count())
        .unwrap_or(0);
    let unstaged = git_output(cwd, &["diff", "--name-only"])
        .map(|s| s.lines().filter(|l| !l.is_empty()).count())
        .unwrap_or(0);
    let untracked = git_output(cwd, &["ls-files", "--others", "--exclude-standard"])
        .map(|s| s.lines().filter(|l| !l.is_empty()).count())
        .unwrap_or(0);
    (staged, unstaged, untracked)
}

/// Get remote tracking info
fn git_remote_status(cwd: &str) -> Option<String> {
    let ahead = git_output(cwd, &["rev-list", "--count", "@{upstream}..HEAD"])
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(0);
    let behind = git_output(cwd, &["rev-list", "--count", "HEAD..@{upstream}"])
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(0);

    if ahead == 0 && behind == 0 {
        Some("up to date".to_string())
    } else {
        let mut parts = Vec::new();
        if ahead > 0 {
            parts.push(format!("{} ahead", ahead));
        }
        if behind > 0 {
            parts.push(format!("{} behind", behind));
        }
        Some(parts.join(", "))
    }
}

impl StatusCommand {
    /// Return command metadata
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "status",
            aliases: &["st"],
            description: "Show system status",
            usage: "/status",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for StatusCommand {
    async fn execute(&self, _args: &str, ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let mut lines = vec![
            "SmartCode Status".to_string(),
            "=".repeat(35),
            String::new(),
        ];

        // Session info
        lines.push("Session:".to_string());
        let session_id = ctx.session_id.as_deref().unwrap_or("(none)");
        lines.push(format!("  Session ID:  {}", session_id));
        lines.push(format!("  Model:       {}", ctx.model));
        lines.push(format!("  Provider:    {}", ctx.provider));
        lines.push(format!("  Permissions: {}", ctx.permission_mode));
        lines.push(format!("  Directory:   {}", ctx.cwd));
        lines.push(String::new());

        // Git info
        if is_git_repo(&ctx.cwd) {
            lines.push("Git:".to_string());

            if let Some(branch) = git_branch(&ctx.cwd) {
                let commit = git_commit_short(&ctx.cwd).unwrap_or_else(|| "???".to_string());
                lines.push(format!("  Branch: {} ({})", branch, commit));
            }

            let (staged, unstaged, untracked) = git_changed_count(&ctx.cwd);
            lines.push(format!(
                "  Changes: {} staged, {} unstaged, {} untracked",
                staged, unstaged, untracked,
            ));

            if let Some(remote) = git_remote_status(&ctx.cwd) {
                lines.push(format!("  Remote: {}", remote));
            }
        } else {
            lines.push("Git: (not a git repository)".to_string());
        }

        lines.push(String::new());

        // Environment
        lines.push("Environment:".to_string());
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "unknown".to_string());
        lines.push(format!("  Shell: {}", shell));
        let term = std::env::var("TERM").unwrap_or_else(|_| "unknown".to_string());
        lines.push(format!("  Terminal: {}", term));

        // API key status
        let has_anthropic = std::env::var("ANTHROPIC_API_KEY").is_ok();
        let has_openai = std::env::var("OPENAI_API_KEY").is_ok();
        let api_status = match (has_anthropic, has_openai) {
            (true, true) => "Anthropic + OpenAI",
            (true, false) => "Anthropic",
            (false, true) => "OpenAI",
            (false, false) => "None configured",
        };
        lines.push(format!("  API Keys: {}", api_status));

        Ok(CommandResult::Message(lines.join("\n")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = StatusCommand::meta();
        assert_eq!(meta.name, "status");
        assert!(meta.aliases.contains(&"st"));
    }

    #[test]
    fn test_is_git_repo_tmp() {
        // /tmp is typically not a git repo, but test should not panic
        let _ = is_git_repo("/tmp");
    }

    #[test]
    fn test_git_branch_non_repo() {
        let result = git_branch("/tmp");
        // Should return None for non-repo
        // (or Some if /tmp happens to be in a repo)
        let _ = result;
    }

    #[test]
    fn test_git_changed_count_non_repo() {
        let (s, u, ut) = git_changed_count("/tmp");
        assert_eq!(s, 0);
        assert_eq!(u, 0);
        assert_eq!(ut, 0);
    }

    #[test]
    fn test_git_output_helper() {
        // git --version should work anywhere
        let result = git_output("/tmp", &["--version"]);
        if let Some(v) = result {
            assert!(v.contains("git"));
        }
    }

    #[tokio::test]
    async fn test_execute() {
        let cmd = StatusCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "smartcode-3".into(), "anthropic".into());
        ctx.session_id = Some("test-id".to_string());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("SmartCode Status"));
                assert!(msg.contains("smartcode-3"));
                assert!(msg.contains("test-id"));
                assert!(msg.contains("Session:"));
                assert!(msg.contains("Environment:"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_no_session() {
        let cmd = StatusCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("(none)"));
            }
            _ => panic!("Expected Message"),
        }
    }
}
