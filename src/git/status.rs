//! Git status parsing
//!
//! Parses the output of `git status --porcelain=v1 -z` into structured
//! types. Tracks modified, staged, untracked, deleted, and renamed files
//! independently.

use std::path::Path;

/// Status code for a single file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileChange {
    Added,
    Modified,
    Deleted,
    Renamed,
    Copied,
    Untracked,
    Ignored,
    Unmerged,
}

impl FileChange {
    /// Parse a single-character porcelain status code.
    pub fn from_porcelain(c: char) -> Option<Self> {
        match c {
            'A' => Some(FileChange::Added),
            'M' => Some(FileChange::Modified),
            'D' => Some(FileChange::Deleted),
            'R' => Some(FileChange::Renamed),
            'C' => Some(FileChange::Copied),
            '?' => Some(FileChange::Untracked),
            '!' => Some(FileChange::Ignored),
            'U' => Some(FileChange::Unmerged),
            _ => None,
        }
    }

    /// Convert to the single-character porcelain representation.
    pub fn as_char(&self) -> char {
        match self {
            FileChange::Added => 'A',
            FileChange::Modified => 'M',
            FileChange::Deleted => 'D',
            FileChange::Renamed => 'R',
            FileChange::Copied => 'C',
            FileChange::Untracked => '?',
            FileChange::Ignored => '!',
            FileChange::Unmerged => 'U',
        }
    }
}

impl std::fmt::Display for FileChange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_char())
    }
}

/// A single file entry from git status output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusEntry {
    /// The file path relative to the repository root.
    pub path: String,
    /// Index (staging area) status.
    pub index: Option<FileChange>,
    /// Working tree status.
    pub worktree: Option<FileChange>,
    /// For renamed/copied files, the original path.
    pub orig_path: Option<String>,
}

/// Parsed git status result.
#[derive(Debug, Clone, Default)]
pub struct GitStatusInfo {
    /// All individual file entries.
    pub entries: Vec<StatusEntry>,
}

impl GitStatusInfo {
    /// Parse the output of `git status --porcelain=v1 -z`.
    ///
    /// The `-z` flag uses NUL as a field terminator. Renamed files produce
    /// two NUL-separated path fields: `R  new_name\0old_name`.
    pub fn parse_status_output(output: &str) -> Self {
        let mut entries = Vec::new();
        let parts: Vec<&str> = output.split('\0').collect();
        let mut i = 0;

        while i < parts.len() {
            let part = parts[i];
            if part.is_empty() {
                i += 1;
                continue;
            }
            if part.len() < 3 {
                i += 1;
                continue;
            }

            let index_char = part.chars().next().unwrap_or(' ');
            let worktree_char = part.chars().nth(1).unwrap_or(' ');
            // Byte 2 is always a space in porcelain v1.
            let path = part[3..].to_string();

            let index = if index_char == ' ' || index_char == '?' {
                if index_char == '?' {
                    Some(FileChange::Untracked)
                } else {
                    None
                }
            } else {
                FileChange::from_porcelain(index_char)
            };

            let worktree = if worktree_char == ' ' {
                None
            } else if worktree_char == '?' {
                Some(FileChange::Untracked)
            } else {
                FileChange::from_porcelain(worktree_char)
            };

            // Renames and copies have an extra NUL-delimited original path.
            let orig_path = if index_char == 'R' || index_char == 'C'
                || worktree_char == 'R' || worktree_char == 'C'
            {
                i += 1;
                parts.get(i).map(|s| s.to_string())
            } else {
                None
            };

            entries.push(StatusEntry {
                path,
                index,
                worktree,
                orig_path,
            });
            i += 1;
        }

        GitStatusInfo { entries }
    }

    /// Whether there are any changes at all (staged, unstaged, or untracked).
    pub fn has_changes(&self) -> bool {
        !self.entries.is_empty()
    }

    /// Return entries that have staged (index) changes.
    pub fn staged_files(&self) -> Vec<&StatusEntry> {
        self.entries
            .iter()
            .filter(|e| {
                matches!(
                    e.index,
                    Some(FileChange::Added)
                        | Some(FileChange::Modified)
                        | Some(FileChange::Deleted)
                        | Some(FileChange::Renamed)
                        | Some(FileChange::Copied)
                )
            })
            .collect()
    }

    /// Return entries that have unstaged (working tree) changes.
    pub fn unstaged_files(&self) -> Vec<&StatusEntry> {
        self.entries
            .iter()
            .filter(|e| {
                matches!(
                    e.worktree,
                    Some(FileChange::Modified) | Some(FileChange::Deleted)
                )
            })
            .collect()
    }

    /// Return untracked file paths.
    pub fn untracked_files(&self) -> Vec<&str> {
        self.entries
            .iter()
            .filter(|e| e.index == Some(FileChange::Untracked))
            .map(|e| e.path.as_str())
            .collect()
    }

    /// Return deleted file paths (either staged or unstaged).
    pub fn deleted_files(&self) -> Vec<&str> {
        self.entries
            .iter()
            .filter(|e| {
                e.index == Some(FileChange::Deleted) || e.worktree == Some(FileChange::Deleted)
            })
            .map(|e| e.path.as_str())
            .collect()
    }

    /// Return renamed file entries.
    pub fn renamed_files(&self) -> Vec<&StatusEntry> {
        self.entries
            .iter()
            .filter(|e| {
                e.index == Some(FileChange::Renamed) || e.worktree == Some(FileChange::Renamed)
            })
            .collect()
    }

    /// Return modified file paths (either staged or unstaged).
    pub fn modified_files(&self) -> Vec<&str> {
        self.entries
            .iter()
            .filter(|e| {
                e.index == Some(FileChange::Modified) || e.worktree == Some(FileChange::Modified)
            })
            .map(|e| e.path.as_str())
            .collect()
    }

    /// Check if the working tree has conflicts.
    pub fn has_conflicts(&self) -> bool {
        self.entries.iter().any(|e| {
            e.index == Some(FileChange::Unmerged) || e.worktree == Some(FileChange::Unmerged)
        })
    }

    /// Total number of file entries.
    pub fn file_count(&self) -> usize {
        self.entries.len()
    }
}

// ════════════════════════════════════════════════════════
// Branch tracking info (ahead/behind)
// ════════════════════════════════════════════════════════

/// Branch tracking relationship with upstream.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BranchTrackingInfo {
    /// Local branch name.
    pub local_branch: String,
    /// Remote tracking branch (e.g., "origin/main").
    pub upstream: Option<String>,
    /// Number of commits ahead of upstream.
    pub ahead: u32,
    /// Number of commits behind upstream.
    pub behind: u32,
}

impl BranchTrackingInfo {
    /// Parse the output of `git status --porcelain=v2 --branch` header lines.
    /// Expects lines like:
    ///   `# branch.oid <sha>`
    ///   `# branch.head <name>`
    ///   `# branch.upstream <remote>/<branch>`
    ///   `# branch.ab +N -M`
    pub fn parse_branch_status(output: &str) -> Self {
        let mut info = BranchTrackingInfo::default();

        for line in output.lines() {
            if let Some(rest) = line.strip_prefix("# branch.head ") {
                info.local_branch = rest.trim().to_string();
            } else if let Some(rest) = line.strip_prefix("# branch.upstream ") {
                info.upstream = Some(rest.trim().to_string());
            } else if let Some(rest) = line.strip_prefix("# branch.ab ") {
                // Format: "+N -M"
                let parts: Vec<&str> = rest.split_whitespace().collect();
                if parts.len() >= 2 {
                    if let Some(ahead_str) = parts[0].strip_prefix('+') {
                        info.ahead = ahead_str.parse().unwrap_or(0);
                    }
                    if let Some(behind_str) = parts[1].strip_prefix('-') {
                        info.behind = behind_str.parse().unwrap_or(0);
                    }
                }
            }
        }

        info
    }

    /// Whether the branch is synchronized with upstream.
    pub fn is_synced(&self) -> bool {
        self.ahead == 0 && self.behind == 0
    }

    /// Whether there is a configured upstream.
    pub fn has_upstream(&self) -> bool {
        self.upstream.is_some()
    }

    /// Human-readable summary of the tracking status.
    pub fn summary(&self) -> String {
        match (&self.upstream, self.ahead, self.behind) {
            (None, _, _) => format!("{} (no upstream)", self.local_branch),
            (Some(up), 0, 0) => format!("{} is up to date with {}", self.local_branch, up),
            (Some(up), a, 0) => format!("{} is {} ahead of {}", self.local_branch, a, up),
            (Some(up), 0, b) => format!("{} is {} behind {}", self.local_branch, b, up),
            (Some(up), a, b) => format!(
                "{} is {} ahead, {} behind {}",
                self.local_branch, a, b, up
            ),
        }
    }
}

// ════════════════════════════════════════════════════════
// Stash count
// ════════════════════════════════════════════════════════

/// Parse the output of `git stash list` to count stash entries.
pub fn parse_stash_count(stash_output: &str) -> u32 {
    stash_output
        .lines()
        .filter(|l| !l.trim().is_empty())
        .count() as u32
}

/// Stash entry info.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StashEntry {
    pub index: u32,
    pub branch: Option<String>,
    pub message: String,
}

/// Parse `git stash list` output into structured entries.
pub fn parse_stash_list(output: &str) -> Vec<StashEntry> {
    let mut entries = Vec::new();
    for line in output.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        // Format: stash@{0}: On branch_name: message
        //     or: stash@{0}: WIP on branch_name: sha message
        let index = line
            .find('{')
            .and_then(|start| line[start + 1..].find('}').map(|end| &line[start + 1..start + 1 + end]))
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0);

        let after_colon = line.find(':').map(|i| &line[i + 1..]).unwrap_or("").trim();

        let (branch, message) = if let Some(rest) = after_colon.strip_prefix("On ") {
            if let Some(colon_pos) = rest.find(':') {
                (Some(rest[..colon_pos].to_string()), rest[colon_pos + 1..].trim().to_string())
            } else {
                (None, rest.to_string())
            }
        } else if let Some(rest) = after_colon.strip_prefix("WIP on ") {
            if let Some(colon_pos) = rest.find(':') {
                (Some(rest[..colon_pos].to_string()), rest[colon_pos + 1..].trim().to_string())
            } else {
                (None, rest.to_string())
            }
        } else {
            (None, after_colon.to_string())
        };

        entries.push(StashEntry { index, branch, message });
    }
    entries
}

// ════════════════════════════════════════════════════════
// Submodule status
// ════════════════════════════════════════════════════════

/// Status of a git submodule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubmoduleStatus {
    pub path: String,
    pub sha: String,
    /// Whether the submodule has uncommitted changes.
    pub is_dirty: bool,
    /// Whether the submodule is not initialized.
    pub is_uninitialized: bool,
    /// Whether the submodule SHA differs from what is recorded.
    pub has_sha_mismatch: bool,
}

/// Parse the output of `git submodule status`.
/// Format per line: `[+-U ]<sha> <path> (<describe>)`
pub fn parse_submodule_status(output: &str) -> Vec<SubmoduleStatus> {
    let mut statuses = Vec::new();
    for line in output.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }

        let first_char = line.chars().next().unwrap_or(' ');
        let is_dirty = first_char == '+';
        let is_uninitialized = first_char == '-';
        let has_sha_mismatch = first_char == 'U';

        let rest = if first_char == '+' || first_char == '-' || first_char == 'U' || first_char == ' ' {
            &line[1..]
        } else {
            line
        };

        let parts: Vec<&str> = rest.split_whitespace().collect();
        if parts.len() >= 2 {
            statuses.push(SubmoduleStatus {
                sha: parts[0].to_string(),
                path: parts[1].to_string(),
                is_dirty,
                is_uninitialized,
                has_sha_mismatch,
            });
        }
    }
    statuses
}

// ════════════════════════════════════════════════════════
// Worktree detection
// ════════════════════════════════════════════════════════

/// Information about git worktrees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeInfo {
    pub path: String,
    pub head: String,
    pub branch: Option<String>,
    pub is_bare: bool,
}

/// Parse the output of `git worktree list --porcelain`.
pub fn parse_worktree_list(output: &str) -> Vec<WorktreeInfo> {
    let mut worktrees = Vec::new();
    let mut current_path = String::new();
    let mut current_head = String::new();
    let mut current_branch: Option<String> = None;
    let mut is_bare = false;

    for line in output.lines() {
        if let Some(rest) = line.strip_prefix("worktree ") {
            // Flush previous entry if any
            if !current_path.is_empty() {
                worktrees.push(WorktreeInfo {
                    path: current_path.clone(),
                    head: current_head.clone(),
                    branch: current_branch.take(),
                    is_bare,
                });
            }
            current_path = rest.to_string();
            current_head.clear();
            current_branch = None;
            is_bare = false;
        } else if let Some(rest) = line.strip_prefix("HEAD ") {
            current_head = rest.to_string();
        } else if let Some(rest) = line.strip_prefix("branch ") {
            current_branch = Some(rest.to_string());
        } else if line == "bare" {
            is_bare = true;
        }
    }

    // Flush the last entry
    if !current_path.is_empty() {
        worktrees.push(WorktreeInfo {
            path: current_path,
            head: current_head,
            branch: current_branch,
            is_bare,
        });
    }

    worktrees
}

/// Check if the current directory is inside a git worktree (not the main worktree).
pub fn is_linked_worktree(git_dir_contents: &str) -> bool {
    // In a linked worktree, .git is a file containing "gitdir: <path>"
    git_dir_contents.trim().starts_with("gitdir:")
}

// ════════════════════════════════════════════════════════
// Merge/rebase state detection
// ════════════════════════════════════════════════════════

/// Current repository operation state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepoState {
    /// Normal state, no ongoing operation.
    Clean,
    /// Merge in progress.
    Merging,
    /// Rebase in progress.
    Rebasing,
    /// Interactive rebase in progress.
    RebasingInteractive,
    /// Cherry-pick in progress.
    CherryPicking,
    /// Revert in progress.
    Reverting,
    /// Bisect in progress.
    Bisecting,
}

/// Detect the current repository state by checking for state files in .git/.
/// Pass the path to the `.git` directory.
pub fn detect_repo_state(git_dir: &Path) -> RepoState {
    if git_dir.join("MERGE_HEAD").exists() {
        return RepoState::Merging;
    }
    if git_dir.join("rebase-merge").exists() {
        if git_dir.join("rebase-merge").join("interactive").exists() {
            return RepoState::RebasingInteractive;
        }
        return RepoState::Rebasing;
    }
    if git_dir.join("rebase-apply").exists() {
        return RepoState::Rebasing;
    }
    if git_dir.join("CHERRY_PICK_HEAD").exists() {
        return RepoState::CherryPicking;
    }
    if git_dir.join("REVERT_HEAD").exists() {
        return RepoState::Reverting;
    }
    if git_dir.join("BISECT_LOG").exists() {
        return RepoState::Bisecting;
    }
    RepoState::Clean
}

// ════════════════════════════════════════════════════════
// Untracked file categorization
// ════════════════════════════════════════════════════════

/// Category for untracked files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UntrackedCategory {
    /// Source code file.
    Source,
    /// Configuration file.
    Config,
    /// Build artifact.
    BuildArtifact,
    /// Documentation.
    Documentation,
    /// Binary / media file.
    Binary,
    /// Other/unknown.
    Other,
}

/// Categorize an untracked file by its path/extension.
pub fn categorize_untracked(path: &str) -> UntrackedCategory {
    let path_lower = path.to_lowercase();

    // Extension-based classification
    let ext = path_lower.rsplit('.').next().unwrap_or("");

    // Source code
    static SOURCE_EXTS: &[&str] = &[
        "rs", "py", "js", "ts", "tsx", "jsx", "go", "java", "c", "cpp",
        "cc", "h", "hpp", "rb", "swift", "kt", "scala", "cs", "php",
        "sh", "bash", "zsh", "fish", "lua", "r", "m", "mm",
    ];
    if SOURCE_EXTS.contains(&ext) {
        return UntrackedCategory::Source;
    }

    // Configuration
    static CONFIG_EXTS: &[&str] = &[
        "toml", "yaml", "yml", "json", "xml", "ini", "cfg", "conf",
        "env", "properties", "plist",
    ];
    if CONFIG_EXTS.contains(&ext) {
        return UntrackedCategory::Config;
    }
    static CONFIG_NAMES: &[&str] = &[
        "Makefile", "Dockerfile", "Rakefile", "Gemfile",
        ".gitignore", ".gitattributes", ".editorconfig",
    ];
    if CONFIG_NAMES.iter().any(|n| path_lower.ends_with(&n.to_lowercase())) {
        return UntrackedCategory::Config;
    }

    // Build artifacts
    static BUILD_EXTS: &[&str] = &[
        "o", "so", "dylib", "a", "lib", "dll", "exe", "class",
        "pyc", "pyo", "wasm",
    ];
    if BUILD_EXTS.contains(&ext) {
        return UntrackedCategory::BuildArtifact;
    }

    // Documentation
    static DOC_EXTS: &[&str] = &["md", "rst", "txt", "adoc", "org", "tex"];
    if DOC_EXTS.contains(&ext) {
        return UntrackedCategory::Documentation;
    }

    // Binary/media
    static BINARY_EXTS: &[&str] = &[
        "png", "jpg", "jpeg", "gif", "svg", "ico", "bmp", "webp",
        "mp3", "mp4", "wav", "avi", "mkv", "zip", "tar", "gz",
        "bz2", "xz", "7z", "rar", "pdf", "db", "sqlite",
    ];
    if BINARY_EXTS.contains(&ext) {
        return UntrackedCategory::Binary;
    }

    UntrackedCategory::Other
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_empty_output() {
        let info = GitStatusInfo::parse_status_output("");
        assert!(!info.has_changes());
        assert_eq!(info.file_count(), 0);
    }

    #[test]
    fn test_parse_staged_modified() {
        // "M  src/main.rs" with NUL terminator
        let output = "M  src/main.rs\0";
        let info = GitStatusInfo::parse_status_output(output);
        assert!(info.has_changes());
        assert_eq!(info.staged_files().len(), 1);
        assert_eq!(info.staged_files()[0].path, "src/main.rs");
        assert_eq!(info.staged_files()[0].index, Some(FileChange::Modified));
    }

    #[test]
    fn test_parse_unstaged_modified() {
        // " M src/lib.rs"
        let output = " M src/lib.rs\0";
        let info = GitStatusInfo::parse_status_output(output);
        assert_eq!(info.unstaged_files().len(), 1);
        assert_eq!(info.unstaged_files()[0].path, "src/lib.rs");
    }

    #[test]
    fn test_parse_untracked() {
        let output = "?? new_file.txt\0";
        let info = GitStatusInfo::parse_status_output(output);
        let untracked = info.untracked_files();
        assert_eq!(untracked.len(), 1);
        assert_eq!(untracked[0], "new_file.txt");
    }

    #[test]
    fn test_parse_deleted() {
        let output = "D  removed.rs\0";
        let info = GitStatusInfo::parse_status_output(output);
        let deleted = info.deleted_files();
        assert_eq!(deleted.len(), 1);
        assert_eq!(deleted[0], "removed.rs");
    }

    #[test]
    fn test_parse_renamed() {
        // Rename: index='R', worktree=' ', path="new.rs", orig_path="old.rs"
        let output = "R  new.rs\0old.rs\0";
        let info = GitStatusInfo::parse_status_output(output);
        let renamed = info.renamed_files();
        assert_eq!(renamed.len(), 1);
        assert_eq!(renamed[0].path, "new.rs");
        assert_eq!(renamed[0].orig_path.as_deref(), Some("old.rs"));
    }

    #[test]
    fn test_parse_multiple_entries() {
        let output = "M  staged.rs\0 M unstaged.rs\0?? untracked.txt\0D  gone.rs\0";
        let info = GitStatusInfo::parse_status_output(output);
        assert_eq!(info.file_count(), 4);
        assert_eq!(info.staged_files().len(), 2); // M staged.rs + D gone.rs
        assert_eq!(info.unstaged_files().len(), 1);
        assert_eq!(info.untracked_files().len(), 1);
        assert_eq!(info.deleted_files().len(), 1);
    }

    #[test]
    fn test_file_change_roundtrip() {
        let changes = [
            FileChange::Added,
            FileChange::Modified,
            FileChange::Deleted,
            FileChange::Renamed,
            FileChange::Copied,
            FileChange::Untracked,
            FileChange::Unmerged,
        ];
        for ch in &changes {
            let c = ch.as_char();
            let parsed = FileChange::from_porcelain(c).unwrap();
            assert_eq!(&parsed, ch);
        }
    }

    #[test]
    fn test_file_change_display() {
        assert_eq!(format!("{}", FileChange::Added), "A");
        assert_eq!(format!("{}", FileChange::Modified), "M");
        assert_eq!(format!("{}", FileChange::Untracked), "?");
    }

    #[test]
    fn test_has_conflicts() {
        let output = "UU conflict.rs\0";
        let info = GitStatusInfo::parse_status_output(output);
        assert!(info.has_conflicts());
    }

    #[test]
    fn test_no_conflicts() {
        let output = "M  clean.rs\0";
        let info = GitStatusInfo::parse_status_output(output);
        assert!(!info.has_conflicts());
    }

    #[test]
    fn test_modified_files() {
        let output = "M  a.rs\0 M b.rs\0A  c.rs\0";
        let info = GitStatusInfo::parse_status_output(output);
        let modified = info.modified_files();
        assert_eq!(modified.len(), 2);
        assert!(modified.contains(&"a.rs"));
        assert!(modified.contains(&"b.rs"));
    }

    // ════════════════════════════════════════════════════════
    // Branch tracking info tests
    // ════════════════════════════════════════════════════════

    #[test]
    fn test_parse_branch_status_full() {
        let output = "# branch.oid abc123\n# branch.head main\n# branch.upstream origin/main\n# branch.ab +3 -1\n";
        let info = BranchTrackingInfo::parse_branch_status(output);
        assert_eq!(info.local_branch, "main");
        assert_eq!(info.upstream, Some("origin/main".to_string()));
        assert_eq!(info.ahead, 3);
        assert_eq!(info.behind, 1);
    }

    #[test]
    fn test_parse_branch_status_no_upstream() {
        let output = "# branch.oid abc123\n# branch.head feature\n";
        let info = BranchTrackingInfo::parse_branch_status(output);
        assert_eq!(info.local_branch, "feature");
        assert!(info.upstream.is_none());
        assert_eq!(info.ahead, 0);
        assert_eq!(info.behind, 0);
    }

    #[test]
    fn test_branch_tracking_is_synced() {
        let info = BranchTrackingInfo {
            local_branch: "main".into(),
            upstream: Some("origin/main".into()),
            ahead: 0,
            behind: 0,
        };
        assert!(info.is_synced());
        assert!(info.has_upstream());
    }

    #[test]
    fn test_branch_tracking_not_synced() {
        let info = BranchTrackingInfo {
            local_branch: "dev".into(),
            upstream: Some("origin/dev".into()),
            ahead: 2,
            behind: 0,
        };
        assert!(!info.is_synced());
    }

    #[test]
    fn test_branch_tracking_summary() {
        let info = BranchTrackingInfo {
            local_branch: "main".into(),
            upstream: Some("origin/main".into()),
            ahead: 1,
            behind: 2,
        };
        let s = info.summary();
        assert!(s.contains("1 ahead"));
        assert!(s.contains("2 behind"));
    }

    #[test]
    fn test_branch_tracking_summary_no_upstream() {
        let info = BranchTrackingInfo {
            local_branch: "orphan".into(),
            upstream: None,
            ahead: 0,
            behind: 0,
        };
        assert!(info.summary().contains("no upstream"));
    }

    // ════════════════════════════════════════════════════════
    // Stash tests
    // ════════════════════════════════════════════════════════

    #[test]
    fn test_parse_stash_count_empty() {
        assert_eq!(parse_stash_count(""), 0);
    }

    #[test]
    fn test_parse_stash_count() {
        let output = "stash@{0}: WIP on main: abc123 commit msg\nstash@{1}: On dev: saved work\n";
        assert_eq!(parse_stash_count(output), 2);
    }

    #[test]
    fn test_parse_stash_list() {
        let output = "stash@{0}: WIP on main: abc123 fix bug\nstash@{1}: On dev: saving state\n";
        let entries = parse_stash_list(output);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].index, 0);
        assert_eq!(entries[0].branch, Some("main".to_string()));
        assert_eq!(entries[1].index, 1);
        assert_eq!(entries[1].branch, Some("dev".to_string()));
    }

    #[test]
    fn test_parse_stash_list_empty() {
        let entries = parse_stash_list("");
        assert!(entries.is_empty());
    }

    // ════════════════════════════════════════════════════════
    // Submodule status tests
    // ════════════════════════════════════════════════════════

    #[test]
    fn test_parse_submodule_status() {
        let output = " abc1234 vendor/lib (v1.0)\n+def5678 vendor/other (v2.0-dirty)\n-0000000 vendor/new\n";
        let statuses = parse_submodule_status(output);
        assert_eq!(statuses.len(), 3);
        assert!(!statuses[0].is_dirty);
        assert!(statuses[1].is_dirty);
        assert!(statuses[2].is_uninitialized);
    }

    #[test]
    fn test_parse_submodule_status_empty() {
        let statuses = parse_submodule_status("");
        assert!(statuses.is_empty());
    }

    // ════════════════════════════════════════════════════════
    // Worktree detection tests
    // ════════════════════════════════════════════════════════

    #[test]
    fn test_parse_worktree_list() {
        let output = "worktree /home/user/repo\nHEAD abc123\nbranch refs/heads/main\n\nworktree /home/user/repo-wt\nHEAD def456\nbranch refs/heads/feature\n";
        let worktrees = parse_worktree_list(output);
        assert_eq!(worktrees.len(), 2);
        assert_eq!(worktrees[0].path, "/home/user/repo");
        assert_eq!(worktrees[0].branch, Some("refs/heads/main".to_string()));
        assert_eq!(worktrees[1].path, "/home/user/repo-wt");
    }

    #[test]
    fn test_parse_worktree_list_bare() {
        let output = "worktree /home/user/bare.git\nHEAD abc123\nbare\n";
        let worktrees = parse_worktree_list(output);
        assert_eq!(worktrees.len(), 1);
        assert!(worktrees[0].is_bare);
    }

    #[test]
    fn test_is_linked_worktree() {
        assert!(is_linked_worktree("gitdir: /home/user/repo/.git/worktrees/feature"));
        assert!(!is_linked_worktree(""));
        assert!(!is_linked_worktree("ref: refs/heads/main"));
    }

    // ════════════════════════════════════════════════════════
    // Merge/rebase state detection tests
    // ════════════════════════════════════════════════════════

    #[test]
    fn test_detect_repo_state_clean() {
        let tmp = tempfile::TempDir::new().unwrap();
        let git_dir = tmp.path();
        assert_eq!(detect_repo_state(git_dir), RepoState::Clean);
    }

    #[test]
    fn test_detect_repo_state_merging() {
        let tmp = tempfile::TempDir::new().unwrap();
        let git_dir = tmp.path();
        std::fs::write(git_dir.join("MERGE_HEAD"), "abc123").unwrap();
        assert_eq!(detect_repo_state(git_dir), RepoState::Merging);
    }

    #[test]
    fn test_detect_repo_state_rebasing() {
        let tmp = tempfile::TempDir::new().unwrap();
        let git_dir = tmp.path();
        std::fs::create_dir(git_dir.join("rebase-merge")).unwrap();
        assert_eq!(detect_repo_state(git_dir), RepoState::Rebasing);
    }

    #[test]
    fn test_detect_repo_state_interactive_rebase() {
        let tmp = tempfile::TempDir::new().unwrap();
        let git_dir = tmp.path();
        std::fs::create_dir(git_dir.join("rebase-merge")).unwrap();
        std::fs::write(git_dir.join("rebase-merge/interactive"), "").unwrap();
        assert_eq!(detect_repo_state(git_dir), RepoState::RebasingInteractive);
    }

    #[test]
    fn test_detect_repo_state_cherry_picking() {
        let tmp = tempfile::TempDir::new().unwrap();
        let git_dir = tmp.path();
        std::fs::write(git_dir.join("CHERRY_PICK_HEAD"), "abc123").unwrap();
        assert_eq!(detect_repo_state(git_dir), RepoState::CherryPicking);
    }

    #[test]
    fn test_detect_repo_state_bisecting() {
        let tmp = tempfile::TempDir::new().unwrap();
        let git_dir = tmp.path();
        std::fs::write(git_dir.join("BISECT_LOG"), "log").unwrap();
        assert_eq!(detect_repo_state(git_dir), RepoState::Bisecting);
    }

    // ════════════════════════════════════════════════════════
    // Untracked file categorization tests
    // ════════════════════════════════════════════════════════

    #[test]
    fn test_categorize_source_files() {
        assert_eq!(categorize_untracked("src/main.rs"), UntrackedCategory::Source);
        assert_eq!(categorize_untracked("app.py"), UntrackedCategory::Source);
        assert_eq!(categorize_untracked("index.ts"), UntrackedCategory::Source);
        assert_eq!(categorize_untracked("lib.go"), UntrackedCategory::Source);
    }

    #[test]
    fn test_categorize_config_files() {
        assert_eq!(categorize_untracked("config.toml"), UntrackedCategory::Config);
        assert_eq!(categorize_untracked("settings.yaml"), UntrackedCategory::Config);
        assert_eq!(categorize_untracked("data.json"), UntrackedCategory::Config);
    }

    #[test]
    fn test_categorize_build_artifacts() {
        assert_eq!(categorize_untracked("main.o"), UntrackedCategory::BuildArtifact);
        assert_eq!(categorize_untracked("lib.so"), UntrackedCategory::BuildArtifact);
        assert_eq!(categorize_untracked("module.pyc"), UntrackedCategory::BuildArtifact);
    }

    #[test]
    fn test_categorize_documentation() {
        assert_eq!(categorize_untracked("README.md"), UntrackedCategory::Documentation);
        assert_eq!(categorize_untracked("guide.rst"), UntrackedCategory::Documentation);
        assert_eq!(categorize_untracked("notes.txt"), UntrackedCategory::Documentation);
    }

    #[test]
    fn test_categorize_binary() {
        assert_eq!(categorize_untracked("photo.png"), UntrackedCategory::Binary);
        assert_eq!(categorize_untracked("archive.zip"), UntrackedCategory::Binary);
        assert_eq!(categorize_untracked("database.sqlite"), UntrackedCategory::Binary);
    }

    #[test]
    fn test_categorize_other() {
        assert_eq!(categorize_untracked("unknown_file"), UntrackedCategory::Other);
    }
}
