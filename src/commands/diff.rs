//! `/diff` command -- show recent file changes
//!
//! Runs git diff in the working directory to show uncommitted changes.
//! Optionally targets a specific file.

use async_trait::async_trait;
use super::types::*;

/// File diff command
pub struct DiffCommand;

/// Run a git command and return its stdout as a string
fn run_git(cwd: &str, args: &[&str]) -> Result<String, String> {
    match std::process::Command::new("git")
        .args(args)
        .current_dir(cwd)
        .output()
    {
        Ok(output) => {
            if output.status.success() {
                Ok(String::from_utf8_lossy(&output.stdout).to_string())
            } else {
                let stderr = String::from_utf8_lossy(&output.stderr).to_string();
                Err(format!("git error: {}", stderr.trim()))
            }
        }
        Err(e) => Err(format!("Failed to run git: {}", e)),
    }
}

/// Get a summary of changed files (git diff --stat)
fn diff_stat(cwd: &str, file: Option<&str>) -> Result<String, String> {
    let mut args = vec!["diff", "--stat"];
    if let Some(f) = file {
        args.push("--");
        args.push(f);
    }
    run_git(cwd, &args)
}

/// Get the full diff (git diff)
fn diff_full(cwd: &str, file: Option<&str>) -> Result<String, String> {
    let mut args = vec!["diff"];
    if let Some(f) = file {
        args.push("--");
        args.push(f);
    }
    run_git(cwd, &args)
}

/// Get staged diff (git diff --cached)
fn diff_staged(cwd: &str, file: Option<&str>) -> Result<String, String> {
    let mut args = vec!["diff", "--cached"];
    if let Some(f) = file {
        args.push("--");
        args.push(f);
    }
    run_git(cwd, &args)
}

/// Check if cwd is a git repository
fn is_git_repo(cwd: &str) -> bool {
    std::process::Command::new("git")
        .args(["rev-parse", "--git-dir"])
        .current_dir(cwd)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Truncate diff output if too long
fn truncate_diff(diff: &str, max_lines: usize) -> (String, bool) {
    let lines: Vec<&str> = diff.lines().collect();
    if lines.len() <= max_lines {
        (diff.to_string(), false)
    } else {
        let truncated: String = lines[..max_lines].join("\n");
        (truncated, true)
    }
}

impl DiffCommand {
    /// Return command metadata
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "diff",
            aliases: &[],
            description: "Show file changes",
            usage: "/diff [file_path] [--staged]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for DiffCommand {
    async fn execute(&self, args: &str, ctx: &mut CommandContext) -> Result<CommandResult, String> {
        if !is_git_repo(&ctx.cwd) {
            return Err("Not a git repository. The /diff command requires git.".to_string());
        }

        let args = args.trim();
        let (file, staged) = if args.contains("--staged") {
            let file_part = args.replace("--staged", "").trim().to_string();
            let file = if file_part.is_empty() { None } else { Some(file_part) };
            (file, true)
        } else {
            let file = if args.is_empty() { None } else { Some(args.to_string()) };
            (file, false)
        };

        let file_ref = file.as_deref();

        let mut lines = vec![];

        // Get stat first
        let stat_label = if staged { "Staged changes" } else { "Unstaged changes" };
        let stat = if staged {
            diff_staged(&ctx.cwd, file_ref)
        } else {
            diff_stat(&ctx.cwd, file_ref)
        };

        match stat {
            Ok(s) if s.trim().is_empty() => {
                let scope = match file_ref {
                    Some(f) => format!(" for '{}'", f),
                    None => String::new(),
                };
                return Ok(CommandResult::Message(format!(
                    "No {}{} found.",
                    stat_label.to_lowercase(),
                    scope,
                )));
            }
            Ok(s) => {
                lines.push(format!("{}:", stat_label));
                lines.push(s.trim().to_string());
                lines.push(String::new());
            }
            Err(e) => return Err(e),
        }

        // Get full diff
        let full = if staged {
            diff_staged(&ctx.cwd, file_ref)
        } else {
            diff_full(&ctx.cwd, file_ref)
        };

        match full {
            Ok(d) if !d.trim().is_empty() => {
                let (content, was_truncated) = truncate_diff(&d, 100);
                lines.push("Diff:".to_string());
                lines.push(content);
                if was_truncated {
                    lines.push(String::new());
                    lines.push("... (output truncated, showing first 100 lines)".to_string());
                }
            }
            Ok(_) => {}
            Err(e) => lines.push(format!("Warning: {}", e)),
        }

        Ok(CommandResult::Message(lines.join("\n")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = DiffCommand::meta();
        assert_eq!(meta.name, "diff");
    }

    #[test]
    fn test_truncate_diff_short() {
        let diff = "line1\nline2\nline3";
        let (result, truncated) = truncate_diff(diff, 10);
        assert_eq!(result, diff);
        assert!(!truncated);
    }

    #[test]
    fn test_truncate_diff_long() {
        let diff = (0..50).map(|i| format!("line {}", i)).collect::<Vec<_>>().join("\n");
        let (result, truncated) = truncate_diff(&diff, 5);
        assert!(truncated);
        assert_eq!(result.lines().count(), 5);
    }

    #[test]
    fn test_is_git_repo_tmp() {
        // /tmp is typically not a git repo
        let result = is_git_repo("/tmp");
        // We just test it returns a bool without panicking
        let _ = result;
    }

    #[test]
    fn test_run_git_version() {
        let result = run_git("/tmp", &["--version"]);
        // git should be available
        if result.is_ok() {
            assert!(result.unwrap().contains("git version"));
        }
    }

    #[test]
    fn test_run_git_invalid_dir() {
        let result = run_git("/nonexistent_dir_12345", &["status"]);
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_execute_not_git_repo() {
        let cmd = DiffCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await;
        // /tmp is typically not a git repo
        if result.is_err() {
            assert!(result.unwrap_err().contains("git"));
        }
    }

    #[test]
    fn test_truncate_diff_exact() {
        let diff = "a\nb\nc";
        let (result, truncated) = truncate_diff(diff, 3);
        assert_eq!(result, diff);
        assert!(!truncated);
    }
}
