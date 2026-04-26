//! Git worktree operations
//!
//! Higher-level abstraction over `git worktree` commands.
//! Provides create, remove, list, and prune operations with
//! structured parsing of porcelain output.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Represents a single git worktree entry parsed from porcelain output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeEntry {
    /// Absolute filesystem path of the worktree.
    pub path: PathBuf,
    /// HEAD commit hash (abbreviated or full).
    pub head: Option<String>,
    /// Branch name (e.g. `refs/heads/feature`), `None` if detached.
    pub branch: Option<String>,
    /// Whether this is the bare repository entry.
    pub is_bare: bool,
    /// Whether HEAD is detached.
    pub is_detached: bool,
    /// Whether the worktree is prunable (missing on disk).
    pub is_prunable: bool,
}

impl Default for WorktreeEntry {
    fn default() -> Self {
        Self {
            path: PathBuf::new(),
            head: None,
            branch: None,
            is_bare: false,
            is_detached: false,
            is_prunable: false,
        }
    }
}

/// Manager for git worktree operations.
///
/// Wraps the `git worktree` sub-commands and provides structured
/// results instead of raw CLI output.
pub struct GitWorktree {
    /// Root repository working directory.
    repo_dir: PathBuf,
}

impl GitWorktree {
    /// Create a new `GitWorktree` bound to the given repository directory.
    pub fn new(repo_dir: impl Into<PathBuf>) -> Self {
        Self {
            repo_dir: repo_dir.into(),
        }
    }

    /// Run a git command in the repository directory.
    fn git(&self, args: &[&str]) -> std::io::Result<std::process::Output> {
        Command::new("git")
            .args(args)
            .current_dir(&self.repo_dir)
            .output()
    }

    /// Run a git command and return stdout as a `String`, or an error on
    /// non-zero exit.
    fn git_output(&self, args: &[&str]) -> anyhow::Result<String> {
        let output = self.git(args)?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).to_string())
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr);
            anyhow::bail!("git {} failed: {}", args.join(" "), stderr.trim());
        }
    }

    /// Create a new worktree at `path` on a new branch `branch`.
    ///
    /// Equivalent to `git worktree add -b <branch> <path>`.
    pub fn create(&self, path: &Path, branch: &str) -> anyhow::Result<WorktreeEntry> {
        let path_str = path.to_string_lossy();
        self.git_output(&["worktree", "add", "-b", branch, &path_str])?;
        // Return a structured entry for the freshly-created worktree.
        Ok(WorktreeEntry {
            path: path.to_path_buf(),
            head: None,
            branch: Some(format!("refs/heads/{}", branch)),
            is_bare: false,
            is_detached: false,
            is_prunable: false,
        })
    }

    /// Create a worktree for an existing branch or commit.
    ///
    /// Equivalent to `git worktree add <path> <commitish>`.
    pub fn create_from_ref(&self, path: &Path, commitish: &str) -> anyhow::Result<WorktreeEntry> {
        let path_str = path.to_string_lossy();
        self.git_output(&["worktree", "add", &path_str, commitish])?;
        Ok(WorktreeEntry {
            path: path.to_path_buf(),
            head: None,
            branch: Some(format!("refs/heads/{}", commitish)),
            is_bare: false,
            is_detached: false,
            is_prunable: false,
        })
    }

    /// Remove a worktree.
    ///
    /// If `force` is true, uses `--force` to remove even if the worktree has
    /// uncommitted changes.
    pub fn remove(&self, path: &Path, force: bool) -> anyhow::Result<()> {
        let path_str = path.to_string_lossy();
        let mut args = vec!["worktree", "remove"];
        if force {
            args.push("--force");
        }
        args.push(&path_str);
        self.git_output(&args)?;
        Ok(())
    }

    /// List all worktrees in porcelain format and parse them into
    /// `WorktreeEntry` values.
    pub fn list(&self) -> anyhow::Result<Vec<WorktreeEntry>> {
        let output = self.git_output(&["worktree", "list", "--porcelain"])?;
        Ok(Self::parse_porcelain_output(&output))
    }

    /// Prune stale worktree bookkeeping entries.
    ///
    /// If `dry_run` is true, only reports what would be pruned without actually
    /// doing it. Returns the raw output from git.
    pub fn prune(&self, dry_run: bool) -> anyhow::Result<String> {
        let mut args = vec!["worktree", "prune"];
        if dry_run {
            args.push("--dry-run");
        }
        args.push("-v");
        self.git_output(&args)
    }

    /// Parse porcelain output from `git worktree list --porcelain`.
    ///
    /// The format consists of blocks separated by blank lines:
    /// ```text
    /// worktree /path/to/repo
    /// HEAD abc123def
    /// branch refs/heads/main
    ///
    /// worktree /path/to/wt
    /// HEAD def456abc
    /// branch refs/heads/feature
    /// ```
    pub fn parse_porcelain_output(output: &str) -> Vec<WorktreeEntry> {
        let mut entries = Vec::new();
        let mut current = WorktreeEntry::default();
        let mut in_entry = false;

        for line in output.lines() {
            if line.is_empty() {
                if in_entry {
                    entries.push(std::mem::take(&mut current));
                    current = WorktreeEntry::default();
                    in_entry = false;
                }
                continue;
            }

            if let Some(rest) = line.strip_prefix("worktree ") {
                // If we already had an in-progress entry without a blank line
                // separator (shouldn't happen, but be defensive).
                if in_entry {
                    entries.push(std::mem::take(&mut current));
                    current = WorktreeEntry::default();
                }
                current.path = PathBuf::from(rest);
                in_entry = true;
            } else if let Some(rest) = line.strip_prefix("HEAD ") {
                current.head = Some(rest.to_string());
            } else if let Some(rest) = line.strip_prefix("branch ") {
                current.branch = Some(rest.to_string());
            } else if line == "bare" {
                current.is_bare = true;
            } else if line == "detached" {
                current.is_detached = true;
            } else if line == "prunable" {
                current.is_prunable = true;
            }
        }

        // Push trailing entry if the output did not end with a blank line.
        if in_entry {
            entries.push(current);
        }

        entries
    }

    /// Return the path to the worktree associated with the given branch, if any.
    pub fn find_by_branch(&self, branch: &str) -> anyhow::Result<Option<WorktreeEntry>> {
        let entries = self.list()?;
        let needle = format!("refs/heads/{}", branch);
        Ok(entries.into_iter().find(|e| e.branch.as_deref() == Some(&needle)))
    }

    /// Return the repository directory this manager operates on.
    pub fn repo_dir(&self) -> &Path {
        &self.repo_dir
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_porcelain() -> &'static str {
        "worktree /home/user/project\n\
         HEAD abc123\n\
         branch refs/heads/main\n\
         \n\
         worktree /home/user/project-wt\n\
         HEAD def456\n\
         branch refs/heads/feature\n\
         \n"
    }

    #[test]
    fn test_parse_porcelain_basic() {
        let entries = GitWorktree::parse_porcelain_output(sample_porcelain());
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].path, PathBuf::from("/home/user/project"));
        assert_eq!(entries[0].head.as_deref(), Some("abc123"));
        assert_eq!(entries[0].branch.as_deref(), Some("refs/heads/main"));
        assert!(!entries[0].is_bare);
        assert!(!entries[0].is_detached);
    }

    #[test]
    fn test_parse_porcelain_bare() {
        let input = "worktree /home/user/bare.git\nHEAD 000000\nbare\n\n";
        let entries = GitWorktree::parse_porcelain_output(input);
        assert_eq!(entries.len(), 1);
        assert!(entries[0].is_bare);
        assert!(entries[0].branch.is_none());
    }

    #[test]
    fn test_parse_porcelain_detached() {
        let input = "worktree /tmp/detached\nHEAD aaa111\ndetached\n\n";
        let entries = GitWorktree::parse_porcelain_output(input);
        assert_eq!(entries.len(), 1);
        assert!(entries[0].is_detached);
        assert!(entries[0].branch.is_none());
    }

    #[test]
    fn test_parse_porcelain_empty_input() {
        let entries = GitWorktree::parse_porcelain_output("");
        assert!(entries.is_empty());
    }

    #[test]
    fn test_parse_porcelain_no_trailing_newline() {
        let input = "worktree /repo\nHEAD fff000\nbranch refs/heads/dev";
        let entries = GitWorktree::parse_porcelain_output(input);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].branch.as_deref(), Some("refs/heads/dev"));
    }

    #[test]
    fn test_parse_porcelain_prunable() {
        let input = "worktree /gone\nHEAD 111aaa\nbranch refs/heads/old\nprunable\n\n";
        let entries = GitWorktree::parse_porcelain_output(input);
        assert_eq!(entries.len(), 1);
        assert!(entries[0].is_prunable);
    }

    #[test]
    fn test_worktree_entry_default() {
        let entry = WorktreeEntry::default();
        assert_eq!(entry.path, PathBuf::new());
        assert!(entry.head.is_none());
        assert!(entry.branch.is_none());
        assert!(!entry.is_bare);
        assert!(!entry.is_detached);
        assert!(!entry.is_prunable);
    }

    #[test]
    fn test_worktree_new_repo_dir() {
        let wt = GitWorktree::new("/tmp/repo");
        assert_eq!(wt.repo_dir(), Path::new("/tmp/repo"));
    }

    #[test]
    fn test_parse_porcelain_multiple_entries() {
        let input = "worktree /a\nHEAD aaa\nbranch refs/heads/a\n\n\
                      worktree /b\nHEAD bbb\nbranch refs/heads/b\n\n\
                      worktree /c\nHEAD ccc\ndetached\n\n";
        let entries = GitWorktree::parse_porcelain_output(input);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[2].path, PathBuf::from("/c"));
        assert!(entries[2].is_detached);
    }
}
