//! `/release-notes` command — 查看版本更新日志
//!
//! 对标 CC: `commands/releaseNotes.ts`

use async_trait::async_trait;
use super::types::*;

pub struct ReleaseNotesCommand;

impl ReleaseNotesCommand {
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "release-notes",
            aliases: &["release_notes", "changelog", "whats-new"],
            description: "View release notes and changelog",
            usage: "/release-notes [version]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for ReleaseNotesCommand {
    async fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let version = args.trim();
        let ver = if version.is_empty() {
            env!("CARGO_PKG_VERSION")
        } else {
            version
        };

        let mut lines = Vec::new();
        lines.push(format!("SmartCode Release Notes — v{}", ver));
        lines.push("=".repeat(40));
        lines.push(String::new());
        lines.push("Highlights:".to_string());
        lines.push("  - Computer Use support (Phase 10)".to_string());
        lines.push("  - Plugin Marketplace (Phase 11)".to_string());
        lines.push("  - IDE Integration (Phase 12)".to_string());
        lines.push("  - Bridge Remote Sessions (Phase 13)".to_string());
        lines.push(String::new());
        lines.push("For full changelog, visit: https://github.com/anthropics/smart-code/releases".to_string());

        Ok(CommandResult::Message(lines.join("\n")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = ReleaseNotesCommand::meta();
        assert_eq!(meta.name, "release-notes");
        assert!(meta.aliases.contains(&"changelog"));
    }

    #[tokio::test]
    async fn test_current() {
        let cmd = ReleaseNotesCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("Release Notes")),
            _ => panic!("Expected Message"),
        }
    }
}
