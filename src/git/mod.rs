//! Git 工作流集成模块
//!
//! 提供 Git 操作的高层抽象：
//! - 仓库状态检测
//! - Diff 解析
//! - 分支管理
//! - Worktree 管理
//! - Commit 历史解析
//! - 智能 Commit Message 生成
//! - PR 创建辅助
//! - Git 安全协议

pub mod repo;
pub mod diff;
pub mod commit;
pub mod safety;
pub mod blame;
pub mod stash;
pub mod remote;
pub mod log;
pub mod worktree;
pub mod hooks;
pub mod status;

pub use repo::{GitRepo, GitStatus, FileStatus, BranchInfo};
pub use diff::{DiffParser, DiffFile, DiffHunk, DiffLine, DiffLineKind};
pub use commit::{CommitInfo, CommitGenerator};
pub use safety::GitSafetyChecker;
pub use blame::{BlameLine, BlameResult};
pub use stash::StashEntry;
pub use remote::{RemoteInfo, RemoteType};
pub use log::{LogEntry, LogFormat};
pub use worktree::{GitWorktree, WorktreeEntry};
pub use hooks::{GitHookManager, HookType, InstalledHook};
pub use status::{GitStatusInfo, FileChange, StatusEntry};
