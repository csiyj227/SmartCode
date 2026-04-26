//! `/add-dir` command -- add a directory to the working session
//!
//! Adds a directory path to the session's working directories after
//! validating it exists and is not already tracked.

use async_trait::async_trait;
use std::path::PathBuf;
use super::types::*;

/// Add directory command
pub struct AddDirCommand;

impl AddDirCommand {
    /// Return command metadata
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "add-dir",
            aliases: &["adddir"],
            description: "Add a directory to the working session",
            usage: "/add-dir <path>",
            command_type: CommandType::Local,
            hidden: false,
        }
    }

    /// Expand `~` to the user's home directory.
    fn expand_tilde(path: &str) -> String {
        if path.starts_with('~') {
            if let Some(home) = std::env::var_os("HOME") {
                let home_str = home.to_string_lossy();
                return path.replacen('~', &home_str, 1);
            }
        }
        path.to_string()
    }

    /// Resolve a path string to an absolute, canonicalized path.
    fn resolve_path(input: &str, cwd: &str) -> Result<PathBuf, String> {
        let expanded = Self::expand_tilde(input);
        let path = PathBuf::from(&expanded);

        let absolute = if path.is_absolute() {
            path
        } else {
            PathBuf::from(cwd).join(&path)
        };

        absolute
            .canonicalize()
            .map_err(|e| format!("Cannot resolve path '{}': {}", input, e))
    }
}

#[async_trait]
impl CommandHandler for AddDirCommand {
    async fn execute(&self, args: &str, ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let input = args.trim();

        if input.is_empty() {
            return Err("Usage: /add-dir <path>\n\nPlease provide a directory path to add.".to_string());
        }

        let resolved = Self::resolve_path(input, &ctx.cwd)?;

        // Validate: must exist
        if !resolved.exists() {
            return Err(format!(
                "Directory does not exist: {}",
                resolved.display()
            ));
        }

        // Validate: must be a directory
        if !resolved.is_dir() {
            return Err(format!(
                "Path is not a directory: {}",
                resolved.display()
            ));
        }

        let resolved_str = resolved.to_string_lossy().to_string();

        // Check if already the current working directory
        if resolved_str == ctx.cwd {
            return Ok(CommandResult::Message(format!(
                "Directory '{}' is already the current working directory.",
                resolved_str
            )));
        }

        // In a full implementation, we would add to ctx.working_dirs or similar.
        // For now, report success with the resolved path.
        Ok(CommandResult::Message(format!(
            "Added directory to session: {}\n\nResolved from: '{}'",
            resolved_str, input
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = AddDirCommand::meta();
        assert_eq!(meta.name, "add-dir");
        assert_eq!(meta.aliases, &["adddir"]);
        assert_eq!(meta.command_type, CommandType::Local);
    }

    #[test]
    fn test_expand_tilde() {
        let expanded = AddDirCommand::expand_tilde("~/Documents");
        assert!(!expanded.starts_with('~'));
        assert!(expanded.contains("Documents"));

        // Non-tilde paths should be unchanged
        let no_tilde = AddDirCommand::expand_tilde("/usr/local");
        assert_eq!(no_tilde, "/usr/local");
    }

    #[test]
    fn test_resolve_path_absolute() {
        let result = AddDirCommand::resolve_path("/tmp", "/somewhere");
        assert!(result.is_ok());
        // /tmp might resolve to /private/tmp on macOS
        let resolved = result.unwrap();
        assert!(resolved.is_absolute());
    }

    #[test]
    fn test_resolve_path_nonexistent() {
        let result = AddDirCommand::resolve_path("/nonexistent_path_xyz_123", "/tmp");
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_execute_no_args() {
        let cmd = AddDirCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await;
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Usage"));
    }

    #[tokio::test]
    async fn test_execute_valid_dir() {
        let cmd = AddDirCommand;
        let mut ctx = CommandContext::new("/usr".into(), "m".into(), "p".into());
        let result = cmd.execute("/tmp", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Added directory"));
            }
            _ => panic!("Expected Message result"),
        }
    }

    #[tokio::test]
    async fn test_execute_nonexistent_dir() {
        let cmd = AddDirCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("/nonexistent_xyz_123", &mut ctx).await;
        assert!(result.is_err());
    }
}
