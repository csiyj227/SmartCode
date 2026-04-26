//! Git utilities
//!
//! Wrappers around git CLI commands for inspecting repository state.

use std::process::Command;

/// Status of a git working tree.
#[derive(Debug, Clone)]
pub struct GitStatus {
    pub modified: Vec<String>,
    pub added: Vec<String>,
    pub deleted: Vec<String>,
    pub untracked: Vec<String>,
    pub is_clean: bool,
}

impl Default for GitStatus {
    fn default() -> Self {
        Self {
            modified: Vec::new(),
            added: Vec::new(),
            deleted: Vec::new(),
            untracked: Vec::new(),
            is_clean: true,
        }
    }
}

/// A single git log entry.
#[derive(Debug, Clone)]
pub struct GitLogEntry {
    pub hash: String,
    pub author: String,
    pub date: String,
    pub message: String,
}

/// Check whether the given path is inside a git repository.
pub fn is_git_repo(path: &str) -> bool {
    Command::new("git")
        .args(["rev-parse", "--is-inside-work-tree"])
        .current_dir(path)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Find the root of the git repository containing `cwd`.
pub fn git_root(cwd: &str) -> Option<String> {
    let output = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .current_dir(cwd)
        .output()
        .ok()?;
    if output.status.success() {
        Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        None
    }
}

/// Get the current branch name.
pub fn git_branch(cwd: &str) -> Option<String> {
    let output = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(cwd)
        .output()
        .ok()?;
    if output.status.success() {
        let branch = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if branch == "HEAD" {
            // Detached HEAD — try symbolic-ref
            None
        } else {
            Some(branch)
        }
    } else {
        None
    }
}

/// Get the working tree status.
pub fn git_status(cwd: &str) -> anyhow::Result<GitStatus> {
    let output = Command::new("git")
        .args(["status", "--porcelain=v1"])
        .current_dir(cwd)
        .output()?;

    if !output.status.success() {
        anyhow::bail!(
            "git status failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut status = GitStatus::default();

    for line in stdout.lines() {
        if line.len() < 4 {
            continue;
        }
        // Git status --porcelain format: "XY filename" where XY are ASCII status codes.
        // The length check above (line.len() < 4) guarantees at least 4 bytes, and the
        // first 3 bytes are always ASCII (two status chars + space), so this is safe.
        let xy = &line[..2];
        let file = line[3..].to_string();

        match xy {
            "??" => status.untracked.push(file),
            _ => {
                let x = xy.as_bytes()[0];
                let y = xy.as_bytes()[1];
                match (x, y) {
                    (b'A', _) | (_, b'A') => status.added.push(file),
                    (b'D', _) | (_, b'D') => status.deleted.push(file),
                    (b'M', _) | (_, b'M') | (b'R', _) | (b'C', _) => {
                        status.modified.push(file)
                    }
                    _ => status.modified.push(file),
                }
            }
        }
    }

    status.is_clean = status.modified.is_empty()
        && status.added.is_empty()
        && status.deleted.is_empty()
        && status.untracked.is_empty();

    Ok(status)
}

/// Get the diff output. If `staged` is true, shows only staged changes.
pub fn git_diff(cwd: &str, staged: bool) -> anyhow::Result<String> {
    let mut args = vec!["diff"];
    if staged {
        args.push("--cached");
    }
    let output = Command::new("git")
        .args(&args)
        .current_dir(cwd)
        .output()?;

    if !output.status.success() {
        anyhow::bail!(
            "git diff failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

/// Get the last `n` log entries.
pub fn git_log(cwd: &str, n: usize) -> anyhow::Result<Vec<GitLogEntry>> {
    let output = Command::new("git")
        .args([
            "log",
            &format!("-{}", n),
            "--format=%H%n%an%n%aI%n%s%n---END---",
        ])
        .current_dir(cwd)
        .output()?;

    if !output.status.success() {
        anyhow::bail!(
            "git log failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut entries = Vec::new();
    let mut lines = stdout.lines().peekable();

    while lines.peek().is_some() {
        let hash = match lines.next() {
            Some(h) if !h.is_empty() => h.to_string(),
            _ => break,
        };
        let author = lines.next().unwrap_or("").to_string();
        let date = lines.next().unwrap_or("").to_string();
        let message = lines.next().unwrap_or("").to_string();
        // consume ---END--- separator
        let _ = lines.next();

        entries.push(GitLogEntry {
            hash,
            author,
            date,
            message,
        });
    }

    Ok(entries)
}

/// Get the global git user name.
pub fn git_user_name() -> Option<String> {
    let output = Command::new("git")
        .args(["config", "user.name"])
        .output()
        .ok()?;
    if output.status.success() {
        Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        None
    }
}

/// Get the global git user email.
pub fn git_user_email() -> Option<String> {
    let output = Command::new("git")
        .args(["config", "user.email"])
        .output()
        .ok()?;
    if output.status.success() {
        Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_git_repo_nonexistent() {
        assert!(!is_git_repo("/tmp/definitely-not-a-git-repo-xyz"));
    }

    #[test]
    fn test_git_root_nonexistent() {
        assert!(git_root("/tmp/definitely-not-a-git-repo-xyz").is_none());
    }

    #[test]
    fn test_git_branch_nonexistent() {
        assert!(git_branch("/tmp/definitely-not-a-git-repo-xyz").is_none());
    }

    #[test]
    fn test_git_status_nonexistent() {
        assert!(git_status("/tmp/definitely-not-a-git-repo-xyz").is_err());
    }

    #[test]
    fn test_git_status_default() {
        let status = GitStatus::default();
        assert!(status.is_clean);
        assert!(status.modified.is_empty());
    }

    #[test]
    fn test_git_user_name() {
        // This may or may not return a value depending on git config,
        // but it should not panic.
        let _ = git_user_name();
    }

    #[test]
    fn test_git_user_email() {
        let _ = git_user_email();
    }

    #[test]
    fn test_git_log_entry_fields() {
        let entry = GitLogEntry {
            hash: "abc123".to_string(),
            author: "Test User".to_string(),
            date: "2025-01-01".to_string(),
            message: "Initial commit".to_string(),
        };
        assert_eq!(entry.hash, "abc123");
        assert_eq!(entry.message, "Initial commit");
    }
}
