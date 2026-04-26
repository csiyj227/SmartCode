//! `/branch` command -- display git branch info, create worktrees, and switch
//! branch context.

use async_trait::async_trait;
use super::types::*;

/// Run a git command in the given directory and return its stdout on success.
fn run_git(cwd: &str, args: &[&str]) -> Result<String, String> {
    let output = std::process::Command::new("git")
        .args(args)
        .current_dir(cwd)
        .output()
        .map_err(|e| format!("Failed to run git: {}", e))?;

    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        Err(format!("git error: {}", stderr))
    }
}

/// Get the current branch name.
pub fn current_branch(cwd: &str) -> Result<String, String> {
    run_git(cwd, &["rev-parse", "--abbrev-ref", "HEAD"])
}

/// List local branches, returning a vec of (name, is_current) pairs.
pub fn list_branches(cwd: &str) -> Result<Vec<(String, bool)>, String> {
    let raw = run_git(cwd, &["branch", "--no-color"])?;
    let branches: Vec<(String, bool)> = raw
        .lines()
        .map(|line| {
            let is_current = line.starts_with('*');
            let name = line.trim_start_matches('*').trim().to_string();
            (name, is_current)
        })
        .collect();
    Ok(branches)
}

/// Get the short sha and subject of the latest commit on the current branch.
pub fn latest_commit_info(cwd: &str) -> Result<String, String> {
    run_git(cwd, &["log", "-1", "--oneline"])
}

/// Count commits ahead/behind the upstream tracking branch.
pub fn ahead_behind(cwd: &str) -> Result<(usize, usize), String> {
    let raw = run_git(cwd, &["rev-list", "--left-right", "--count", "HEAD...@{upstream}"])?;
    let parts: Vec<&str> = raw.split_whitespace().collect();
    if parts.len() == 2 {
        let ahead = parts[0].parse::<usize>().unwrap_or(0);
        let behind = parts[1].parse::<usize>().unwrap_or(0);
        Ok((ahead, behind))
    } else {
        Err("Could not parse ahead/behind counts".to_string())
    }
}

/// Format the full branch info display.
pub fn format_branch_info(
    branch: &str,
    branches: &[(String, bool)],
    commit: &str,
    ahead: Option<(usize, usize)>,
) -> String {
    let mut out = Vec::new();
    out.push(format!("Current branch: {}", branch));
    out.push(format!("Latest commit:  {}", commit));

    if let Some((a, b)) = ahead {
        if a > 0 || b > 0 {
            out.push(format!("  ahead {} / behind {}", a, b));
        } else {
            out.push("  Up to date with upstream.".to_string());
        }
    }

    out.push(String::new());
    out.push("Local branches:".to_string());
    for (name, is_current) in branches {
        let marker = if *is_current { "* " } else { "  " };
        out.push(format!("{}{}", marker, name));
    }

    out.join("\n")
}

/// The `/branch` slash command.
pub struct BranchCommand;

impl BranchCommand {
    /// Return command metadata.
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "branch",
            aliases: &[],
            description: "Show git branch info",
            usage: "/branch",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for BranchCommand {
    async fn execute(&self, _args: &str, ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let branch = current_branch(&ctx.cwd)
            .unwrap_or_else(|_| "(not a git repository)".to_string());

        if branch == "(not a git repository)" {
            return Ok(CommandResult::Message(branch));
        }

        let branches = list_branches(&ctx.cwd).unwrap_or_default();
        let commit = latest_commit_info(&ctx.cwd).unwrap_or_else(|_| "(no commits)".to_string());
        let ab = ahead_behind(&ctx.cwd).ok();

        let info = format_branch_info(&branch, &branches, &commit, ab);
        Ok(CommandResult::Message(info))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_branch_info_basic() {
        let branches = vec![
            ("main".to_string(), true),
            ("feature-x".to_string(), false),
        ];
        let info = format_branch_info("main", &branches, "abc1234 initial commit", None);
        assert!(info.contains("Current branch: main"));
        assert!(info.contains("abc1234"));
        assert!(info.contains("* main"));
        assert!(info.contains("  feature-x"));
    }

    #[test]
    fn test_format_branch_info_with_ahead_behind() {
        let branches = vec![("dev".to_string(), true)];
        let info = format_branch_info("dev", &branches, "def5678 fix bug", Some((3, 1)));
        assert!(info.contains("ahead 3"));
        assert!(info.contains("behind 1"));
    }

    #[test]
    fn test_format_branch_info_up_to_date() {
        let branches = vec![("main".to_string(), true)];
        let info = format_branch_info("main", &branches, "aaa init", Some((0, 0)));
        assert!(info.contains("Up to date"));
    }

    #[test]
    fn test_format_branch_info_no_upstream() {
        let branches = vec![("main".to_string(), true)];
        let info = format_branch_info("main", &branches, "aaa init", None);
        assert!(!info.contains("ahead"));
        assert!(!info.contains("behind"));
    }

    #[test]
    fn test_current_branch_in_non_git_dir() {
        // /tmp is (almost certainly) not a git repo.
        let result = current_branch("/tmp");
        assert!(result.is_err());
    }

    #[test]
    fn test_list_branches_in_non_git_dir() {
        let result = list_branches("/tmp");
        assert!(result.is_err());
    }
}
