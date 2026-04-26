use std::path::{Path, PathBuf};
use std::process::Command;

/// Git 仓库操作封装
///
/// 通过 git CLI 交互，提供高层 API。
/// 不依赖 libgit2，保持部署简单。
pub struct GitRepo {
    /// 仓库工作目录
    pub workdir: PathBuf,
}

/// Git 仓库状态
#[derive(Debug, Clone, Default)]
pub struct GitStatus {
    /// 已暂存的文件
    pub staged: Vec<FileStatus>,
    /// 未暂存的修改
    pub unstaged: Vec<FileStatus>,
    /// 未跟踪的文件
    pub untracked: Vec<String>,
    /// 是否有冲突
    pub has_conflicts: bool,
    /// 是否干净（无任何变更）
    pub is_clean: bool,
}

/// 文件状态
#[derive(Debug, Clone)]
pub struct FileStatus {
    /// 文件路径
    pub path: String,
    /// 状态码
    pub status: FileStatusKind,
}

/// 文件状态类型
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileStatusKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    Copied,
    Unmerged,
    Unknown,
}

impl FileStatusKind {
    fn from_char(c: char) -> Self {
        match c {
            'A' => FileStatusKind::Added,
            'M' => FileStatusKind::Modified,
            'D' => FileStatusKind::Deleted,
            'R' => FileStatusKind::Renamed,
            'C' => FileStatusKind::Copied,
            'U' => FileStatusKind::Unmerged,
            _ => FileStatusKind::Unknown,
        }
    }
}

impl std::fmt::Display for FileStatusKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            FileStatusKind::Added => "A",
            FileStatusKind::Modified => "M",
            FileStatusKind::Deleted => "D",
            FileStatusKind::Renamed => "R",
            FileStatusKind::Copied => "C",
            FileStatusKind::Unmerged => "U",
            FileStatusKind::Unknown => "?",
        };
        write!(f, "{}", s)
    }
}

/// 分支信息
#[derive(Debug, Clone)]
pub struct BranchInfo {
    /// 当前分支名
    pub current: String,
    /// 默认分支名（main/master）
    pub default: Option<String>,
    /// 远程跟踪分支
    pub tracking: Option<String>,
    /// 领先远程的 commit 数
    pub ahead: usize,
    /// 落后远程的 commit 数
    pub behind: usize,
}

impl GitRepo {
    /// 从工作目录创建 GitRepo
    pub fn new(workdir: impl Into<PathBuf>) -> Self {
        Self {
            workdir: workdir.into(),
        }
    }

    /// 检测当前目录是否是 Git 仓库
    pub fn is_git_repo(path: &Path) -> bool {
        Command::new("git")
            .args(["rev-parse", "--is-inside-work-tree"])
            .current_dir(path)
            .output()
            .map_or(false, |o| o.status.success())
    }

    /// 从当前目录向上查找 Git 仓库根目录
    pub fn find_root(start: &Path) -> Option<PathBuf> {
        let output = Command::new("git")
            .args(["rev-parse", "--show-toplevel"])
            .current_dir(start)
            .output()
            .ok()?;
        if output.status.success() {
            let root = String::from_utf8_lossy(&output.stdout).trim().to_string();
            Some(PathBuf::from(root))
        } else {
            None
        }
    }

    /// 运行 git 命令
    fn git(&self, args: &[&str]) -> std::io::Result<std::process::Output> {
        Command::new("git")
            .args(args)
            .current_dir(&self.workdir)
            .output()
    }

    /// 运行 git 命令并返回 stdout 字符串
    fn git_output(&self, args: &[&str]) -> anyhow::Result<String> {
        let output = self.git(args)?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).to_string())
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr);
            anyhow::bail!("git {} 失败: {}", args.join(" "), stderr.trim());
        }
    }

    /// 获取仓库状态
    pub fn status(&self) -> anyhow::Result<GitStatus> {
        let output = self.git_output(&["status", "--porcelain=v1", "-z"])?;

        let mut status = GitStatus::default();
        let entries: Vec<&str> = output.split('\0').filter(|s| !s.is_empty()).collect();

        for entry in entries {
            if entry.len() < 3 {
                continue;
            }
            let index_status = entry.chars().next().unwrap_or(' ');
            let worktree_status = entry.chars().nth(1).unwrap_or(' ');
            let path = entry[3..].to_string();

            // 冲突检测
            if index_status == 'U' || worktree_status == 'U'
                || (index_status == 'A' && worktree_status == 'A')
                || (index_status == 'D' && worktree_status == 'D')
            {
                status.has_conflicts = true;
            }

            // 未跟踪文件
            if index_status == '?' {
                status.untracked.push(path);
                continue;
            }

            // 暂存区状态
            if index_status != ' ' && index_status != '?' {
                status.staged.push(FileStatus {
                    path: path.clone(),
                    status: FileStatusKind::from_char(index_status),
                });
            }

            // 工作区状态
            if worktree_status != ' ' && worktree_status != '?' {
                status.unstaged.push(FileStatus {
                    path,
                    status: FileStatusKind::from_char(worktree_status),
                });
            }
        }

        status.is_clean = status.staged.is_empty()
            && status.unstaged.is_empty()
            && status.untracked.is_empty();

        Ok(status)
    }

    /// 获取分支信息
    pub fn branch_info(&self) -> anyhow::Result<BranchInfo> {
        let current = self.git_output(&["rev-parse", "--abbrev-ref", "HEAD"])?
            .trim().to_string();

        // 检测默认分支
        let default = self.detect_default_branch();

        // 检测远程跟踪
        let tracking = self.git_output(&[
            "rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{upstream}"
        ]).ok().map(|s| s.trim().to_string());

        // 计算 ahead/behind
        let (ahead, behind) = if tracking.is_some() {
            self.ahead_behind().unwrap_or((0, 0))
        } else {
            (0, 0)
        };

        Ok(BranchInfo {
            current,
            default,
            tracking,
            ahead,
            behind,
        })
    }

    /// 检测默认分支（main 或 master）
    fn detect_default_branch(&self) -> Option<String> {
        // 先检查远程 HEAD 指向
        if let Ok(output) = self.git_output(&["symbolic-ref", "refs/remotes/origin/HEAD"]) {
            let trimmed = output.trim();
            if let Some(branch) = trimmed.strip_prefix("refs/remotes/origin/") {
                return Some(branch.to_string());
            }
        }

        // 回退：检查 main/master 是否存在
        for name in &["main", "master"] {
            if self.git(&["rev-parse", "--verify", name])
                .map_or(false, |o| o.status.success())
            {
                return Some(name.to_string());
            }
        }

        None
    }

    /// 计算当前分支相对远程的 ahead/behind
    fn ahead_behind(&self) -> anyhow::Result<(usize, usize)> {
        let output = self.git_output(&[
            "rev-list", "--left-right", "--count", "HEAD...@{upstream}"
        ])?;
        let parts: Vec<&str> = output.trim().split('\t').collect();
        if parts.len() == 2 {
            let ahead = parts[0].parse().unwrap_or(0);
            let behind = parts[1].parse().unwrap_or(0);
            Ok((ahead, behind))
        } else {
            Ok((0, 0))
        }
    }

    /// 获取 staged diff
    pub fn staged_diff(&self) -> anyhow::Result<String> {
        self.git_output(&["diff", "--cached"])
    }

    /// 获取 unstaged diff
    pub fn unstaged_diff(&self) -> anyhow::Result<String> {
        self.git_output(&["diff"])
    }

    /// 获取 staged + unstaged diff
    pub fn full_diff(&self) -> anyhow::Result<String> {
        self.git_output(&["diff", "HEAD"])
    }

    /// 获取相对某个分支的 diff
    pub fn diff_from_branch(&self, base: &str) -> anyhow::Result<String> {
        self.git_output(&["diff", &format!("{}...HEAD", base)])
    }

    /// 获取最近 N 条 commit 日志
    pub fn recent_commits(&self, count: usize) -> anyhow::Result<Vec<CommitLog>> {
        let output = self.git_output(&[
            "log",
            &format!("-{}", count),
            "--format=%H%n%an%n%ae%n%s%n%b%n---END---",
        ])?;

        let mut commits = Vec::new();
        let mut lines = output.lines().peekable();

        while lines.peek().is_some() {
            let hash = match lines.next() {
                Some(h) if !h.is_empty() => h.to_string(),
                _ => break,
            };
            let author_name = lines.next().unwrap_or("").to_string();
            let author_email = lines.next().unwrap_or("").to_string();
            let subject = lines.next().unwrap_or("").to_string();

            let mut body = String::new();
            for line in lines.by_ref() {
                if line == "---END---" {
                    break;
                }
                if !body.is_empty() {
                    body.push('\n');
                }
                body.push_str(line);
            }

            commits.push(CommitLog {
                hash,
                author_name,
                author_email,
                subject,
                body: if body.trim().is_empty() { None } else { Some(body.trim().to_string()) },
            });
        }

        Ok(commits)
    }

    /// 获取分支上自 base 以来的所有 commit
    pub fn commits_since(&self, base: &str) -> anyhow::Result<Vec<CommitLog>> {
        let output = self.git_output(&[
            "log",
            &format!("{}..HEAD", base),
            "--format=%H%n%an%n%ae%n%s%n%b%n---END---",
        ])?;

        let mut commits = Vec::new();
        let mut lines = output.lines().peekable();

        while lines.peek().is_some() {
            let hash = match lines.next() {
                Some(h) if !h.is_empty() => h.to_string(),
                _ => break,
            };
            let author_name = lines.next().unwrap_or("").to_string();
            let author_email = lines.next().unwrap_or("").to_string();
            let subject = lines.next().unwrap_or("").to_string();

            let mut body = String::new();
            for line in lines.by_ref() {
                if line == "---END---" {
                    break;
                }
                if !body.is_empty() {
                    body.push('\n');
                }
                body.push_str(line);
            }

            commits.push(CommitLog {
                hash,
                author_name,
                author_email,
                subject,
                body: if body.trim().is_empty() { None } else { Some(body.trim().to_string()) },
            });
        }

        Ok(commits)
    }

    /// 暂存指定文件
    pub fn stage_files(&self, paths: &[&str]) -> anyhow::Result<()> {
        let mut args = vec!["add", "--"];
        args.extend(paths);
        self.git_output(&args)?;
        Ok(())
    }

    /// 创建 commit
    pub fn commit(&self, message: &str) -> anyhow::Result<String> {
        let output = self.git_output(&["commit", "-m", message])?;
        Ok(output)
    }

    /// 推送到远程
    pub fn push(&self, set_upstream: bool) -> anyhow::Result<String> {
        let mut args = vec!["push"];
        if set_upstream {
            let branch = self.git_output(&["rev-parse", "--abbrev-ref", "HEAD"])?;
            args.extend(&["-u", "origin"]);
            args.push(Box::leak(branch.trim().to_string().into_boxed_str()));
        }
        self.git_output(&args)
    }

    /// 创建新分支
    pub fn create_branch(&self, name: &str) -> anyhow::Result<()> {
        self.git_output(&["checkout", "-b", name])?;
        Ok(())
    }

    /// 获取当前 HEAD 的短 hash
    pub fn head_short(&self) -> anyhow::Result<String> {
        let output = self.git_output(&["rev-parse", "--short", "HEAD"])?;
        Ok(output.trim().to_string())
    }

    /// Worktree 列表
    pub fn list_worktrees(&self) -> anyhow::Result<Vec<WorktreeInfo>> {
        let output = self.git_output(&["worktree", "list", "--porcelain"])?;
        let mut worktrees = Vec::new();
        let mut current = WorktreeInfo::default();

        for line in output.lines() {
            if line.starts_with("worktree ") {
                if !current.path.is_empty() {
                    worktrees.push(std::mem::take(&mut current));
                }
                current.path = line[9..].to_string();
            } else if line.starts_with("branch ") {
                current.branch = Some(line[7..].to_string());
            } else if line == "bare" {
                current.is_bare = true;
            } else if line.is_empty() && !current.path.is_empty() {
                worktrees.push(std::mem::take(&mut current));
            }
        }
        if !current.path.is_empty() {
            worktrees.push(current);
        }

        Ok(worktrees)
    }

    /// 创建 worktree
    pub fn add_worktree(&self, path: &str, branch: &str) -> anyhow::Result<()> {
        self.git_output(&["worktree", "add", "-b", branch, path])?;
        Ok(())
    }

    /// 删除 worktree
    pub fn remove_worktree(&self, path: &str, force: bool) -> anyhow::Result<()> {
        let mut args = vec!["worktree", "remove"];
        if force {
            args.push("--force");
        }
        args.push(path);
        self.git_output(&args)?;
        Ok(())
    }
}

/// Commit 日志条目
#[derive(Debug, Clone)]
pub struct CommitLog {
    pub hash: String,
    pub author_name: String,
    pub author_email: String,
    pub subject: String,
    pub body: Option<String>,
}

/// Worktree 信息
#[derive(Debug, Clone, Default)]
pub struct WorktreeInfo {
    pub path: String,
    pub branch: Option<String>,
    pub is_bare: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;

    #[test]
    fn test_file_status_kind_from_char() {
        assert_eq!(FileStatusKind::from_char('A'), FileStatusKind::Added);
        assert_eq!(FileStatusKind::from_char('M'), FileStatusKind::Modified);
        assert_eq!(FileStatusKind::from_char('D'), FileStatusKind::Deleted);
        assert_eq!(FileStatusKind::from_char('R'), FileStatusKind::Renamed);
        assert_eq!(FileStatusKind::from_char('X'), FileStatusKind::Unknown);
    }

    #[test]
    fn test_file_status_kind_display() {
        assert_eq!(format!("{}", FileStatusKind::Added), "A");
        assert_eq!(format!("{}", FileStatusKind::Modified), "M");
        assert_eq!(format!("{}", FileStatusKind::Deleted), "D");
    }

    #[test]
    fn test_is_git_repo() {
        // 当前目录可能是也可能不是 git 仓库，只测试不 panic
        let _ = GitRepo::is_git_repo(Path::new("."));
    }

    #[test]
    fn test_find_root() {
        // 只测试不 panic
        let _ = GitRepo::find_root(Path::new("."));
    }

    #[test]
    fn test_repo_operations_no_panic() {
        // 即使不在 git 仓库中也不应 panic
        let repo = GitRepo::new(env::temp_dir());
        let _ = repo.status();
        let _ = repo.branch_info();
        let _ = repo.recent_commits(5);
        let _ = repo.head_short();
    }

    #[test]
    fn test_worktree_info_default() {
        let wt = WorktreeInfo::default();
        assert!(wt.path.is_empty());
        assert!(wt.branch.is_none());
        assert!(!wt.is_bare);
    }

    #[test]
    fn test_commit_log_fields() {
        let log = CommitLog {
            hash: "abc123".to_string(),
            author_name: "Test".to_string(),
            author_email: "test@test.com".to_string(),
            subject: "Initial commit".to_string(),
            body: None,
        };
        assert_eq!(log.hash, "abc123");
        assert!(log.body.is_none());
    }
}
