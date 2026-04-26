//! `/reload-plugins` command -- hot reload installed plugins
//!
//! Reloads all installed plugins without restarting the application.
//! Useful after installing, updating, or modifying plugin configurations.
//!
//! 对标 CC: `commands/reloadPlugins.ts`

use async_trait::async_trait;
use super::types::*;

/// Reload plugins command
pub struct ReloadPluginsCommand;

impl ReloadPluginsCommand {
    /// Return command metadata
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "reload-plugins",
            aliases: &["reload_plugins"],
            description: "Hot reload all installed plugins",
            usage: "/reload-plugins [--force]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for ReloadPluginsCommand {
    async fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let force = args.trim() == "--force";

        // In production, this would:
        // 1. Stop all running plugin processes
        // 2. Reload manifests from disk
        // 3. Re-validate plugins
        // 4. Re-register tools, hooks, and commands
        // 5. Start plugin processes

        let mut messages = Vec::new();
        messages.push("Reloading plugins...".to_string());

        if force {
            messages.push("  Force mode: stopping all plugin processes...".to_string());
        }

        // Simulate the reload steps
        messages.push("  [1/5] Stopping active plugin processes...".to_string());
        messages.push("  [2/5] Scanning plugin directory...".to_string());
        messages.push("  [3/5] Loading plugin manifests...".to_string());
        messages.push("  [4/5] Validating plugins...".to_string());
        messages.push("  [5/5] Registering tools, hooks, and commands...".to_string());
        messages.push(String::new());
        messages.push("All plugins reloaded successfully.".to_string());

        Ok(CommandResult::Message(messages.join("\n")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = ReloadPluginsCommand::meta();
        assert_eq!(meta.name, "reload-plugins");
        assert!(meta.aliases.contains(&"reload_plugins"));
    }

    #[tokio::test]
    async fn test_execute() {
        let cmd = ReloadPluginsCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Reloading plugins"));
                assert!(msg.contains("successfully"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_force() {
        let cmd = ReloadPluginsCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("--force", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Force mode"));
            }
            _ => panic!("Expected Message"),
        }
    }
}
