//! `/files` command -- list tracked files
//!
//! Shows files tracked by git in the working directory, with filtering support.

use async_trait::async_trait;
use super::types::*;

/// File listing command
pub struct FilesCommand;

/// File entry with metadata
#[derive(Debug, Clone)]
struct FileEntry {
    path: String,
    status: FileStatus,
    size: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum FileStatus {
    Tracked,
    Modified,
    Staged,
    Untracked,
    #[allow(dead_code)]
    Deleted,
}

impl FileStatus {
    fn icon(&self) -> &'static str {
        match self {
            Self::Tracked => " ",
            Self::Modified => "M",
            Self::Staged => "A",
            Self::Untracked => "?",
            Self::Deleted => "D",
        }
    }
}

impl FileEntry {
    fn format(&self) -> String {
        let size_str = match self.size {
            Some(s) if s >= 1_048_576 => format!("{:.1}M", s as f64 / 1_048_576.0),
            Some(s) if s >= 1_024 => format!("{:.1}K", s as f64 / 1_024.0),
            Some(s) => format!("{}B", s),
            None => "?".to_string(),
        };
        format!("  {} {:>8}  {}", self.status.icon(), size_str, self.path)
    }
}

/// Get git-tracked files
fn git_tracked_files(cwd: &str) -> Result<Vec<String>, String> {
    match std::process::Command::new("git")
        .args(["ls-files"])
        .current_dir(cwd)
        .output()
    {
        Ok(output) if output.status.success() => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            Ok(stdout
                .lines()
                .filter(|l| !l.is_empty())
                .map(|l| l.to_string())
                .collect())
        }
        Ok(output) => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            Err(format!("git ls-files failed: {}", stderr.trim()))
        }
        Err(e) => Err(format!("Failed to run git: {}", e)),
    }
}

/// Get modified files
fn git_modified_files(cwd: &str) -> Vec<String> {
    std::process::Command::new("git")
        .args(["diff", "--name-only"])
        .current_dir(cwd)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .filter(|l| !l.is_empty())
                .map(|l| l.to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// Get staged files
fn git_staged_files(cwd: &str) -> Vec<String> {
    std::process::Command::new("git")
        .args(["diff", "--cached", "--name-only"])
        .current_dir(cwd)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .filter(|l| !l.is_empty())
                .map(|l| l.to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// Get untracked files
fn git_untracked_files(cwd: &str) -> Vec<String> {
    std::process::Command::new("git")
        .args(["ls-files", "--others", "--exclude-standard"])
        .current_dir(cwd)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .filter(|l| !l.is_empty())
                .map(|l| l.to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// Get file size in the working directory
fn file_size(cwd: &str, path: &str) -> Option<u64> {
    let full_path = std::path::Path::new(cwd).join(path);
    std::fs::metadata(&full_path).ok().map(|m| m.len())
}

/// Build file entries with status
fn build_file_entries(cwd: &str, filter: Option<&str>) -> Result<Vec<FileEntry>, String> {
    let tracked = git_tracked_files(cwd)?;
    let modified: std::collections::HashSet<String> = git_modified_files(cwd).into_iter().collect();
    let staged: std::collections::HashSet<String> = git_staged_files(cwd).into_iter().collect();
    let untracked_list = git_untracked_files(cwd);

    let mut entries: Vec<FileEntry> = tracked
        .iter()
        .filter(|f| {
            if let Some(pattern) = filter {
                f.contains(pattern)
            } else {
                true
            }
        })
        .map(|f| {
            let status = if staged.contains(f) {
                FileStatus::Staged
            } else if modified.contains(f) {
                FileStatus::Modified
            } else {
                FileStatus::Tracked
            };
            FileEntry {
                path: f.clone(),
                status,
                size: file_size(cwd, f),
            }
        })
        .collect();

    // Add untracked files if they match the filter
    for f in &untracked_list {
        if filter.map(|p| f.contains(p)).unwrap_or(true) {
            entries.push(FileEntry {
                path: f.clone(),
                status: FileStatus::Untracked,
                size: file_size(cwd, f),
            });
        }
    }

    Ok(entries)
}

impl FilesCommand {
    /// Return command metadata
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "files",
            aliases: &[],
            description: "List tracked files",
            usage: "/files [filter_pattern]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for FilesCommand {
    async fn execute(&self, args: &str, ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let filter = {
            let trimmed = args.trim();
            if trimmed.is_empty() { None } else { Some(trimmed) }
        };

        // Check if git is available
        let is_repo = std::process::Command::new("git")
            .args(["rev-parse", "--git-dir"])
            .current_dir(&ctx.cwd)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);

        if !is_repo {
            // Fall back to directory listing
            let mut lines = vec![
                format!("Files in {} (not a git repository):", ctx.cwd),
                "=".repeat(30),
                String::new(),
            ];

            match std::fs::read_dir(&ctx.cwd) {
                Ok(entries) => {
                    let mut file_list: Vec<String> = entries
                        .flatten()
                        .filter_map(|e| {
                            let name = e.file_name().to_string_lossy().to_string();
                            if filter.map(|f| name.contains(f)).unwrap_or(true) {
                                let meta = e.metadata().ok();
                                let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
                                let size = meta.map(|m| m.len()).unwrap_or(0);
                                let suffix = if is_dir { "/" } else { "" };
                                Some(format!("  {:>8}  {}{}", size, name, suffix))
                            } else {
                                None
                            }
                        })
                        .collect();
                    file_list.sort();
                    lines.extend(file_list);
                }
                Err(e) => lines.push(format!("  Error reading directory: {}", e)),
            }

            return Ok(CommandResult::Message(lines.join("\n")));
        }

        match build_file_entries(&ctx.cwd, filter) {
            Ok(entries) => {
                let mut lines = vec![];
                let total = entries.len();
                let modified_count = entries.iter().filter(|e| e.status == FileStatus::Modified).count();
                let staged_count = entries.iter().filter(|e| e.status == FileStatus::Staged).count();
                let untracked_count = entries.iter().filter(|e| e.status == FileStatus::Untracked).count();

                let header = match filter {
                    Some(f) => format!("Files matching '{}' ({} found):", f, total),
                    None => format!("Tracked Files ({} total):", total),
                };
                lines.push(header);
                lines.push(format!(
                    "  {} modified, {} staged, {} untracked",
                    modified_count, staged_count, untracked_count,
                ));
                lines.push("=".repeat(30));
                lines.push(String::new());

                // Show max 200 files
                let display_count = total.min(200);
                for entry in entries.iter().take(display_count) {
                    lines.push(entry.format());
                }

                if total > display_count {
                    lines.push(format!(
                        "\n... and {} more files. Use /files <pattern> to filter.",
                        total - display_count,
                    ));
                }

                Ok(CommandResult::Message(lines.join("\n")))
            }
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = FilesCommand::meta();
        assert_eq!(meta.name, "files");
    }

    #[test]
    fn test_file_status_icon() {
        assert_eq!(FileStatus::Tracked.icon(), " ");
        assert_eq!(FileStatus::Modified.icon(), "M");
        assert_eq!(FileStatus::Staged.icon(), "A");
        assert_eq!(FileStatus::Untracked.icon(), "?");
        assert_eq!(FileStatus::Deleted.icon(), "D");
    }

    #[test]
    fn test_file_entry_format() {
        let entry = FileEntry {
            path: "src/main.rs".to_string(),
            status: FileStatus::Modified,
            size: Some(1536),
        };
        let formatted = entry.format();
        assert!(formatted.contains("M"));
        assert!(formatted.contains("src/main.rs"));
        assert!(formatted.contains("1.5K"));
    }

    #[test]
    fn test_file_entry_format_large() {
        let entry = FileEntry {
            path: "big.bin".to_string(),
            status: FileStatus::Tracked,
            size: Some(2_097_152),
        };
        let formatted = entry.format();
        assert!(formatted.contains("2.0M"));
    }

    #[test]
    fn test_file_entry_format_small() {
        let entry = FileEntry {
            path: "tiny.txt".to_string(),
            status: FileStatus::Tracked,
            size: Some(42),
        };
        let formatted = entry.format();
        assert!(formatted.contains("42B"));
    }

    #[tokio::test]
    async fn test_execute_non_repo() {
        let cmd = FilesCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await;
        // Should not error out; will show directory listing
        assert!(result.is_ok());
    }

    #[test]
    fn test_file_entry_no_size() {
        let entry = FileEntry {
            path: "unknown.txt".to_string(),
            status: FileStatus::Tracked,
            size: None,
        };
        let formatted = entry.format();
        assert!(formatted.contains("?"));
    }
}
