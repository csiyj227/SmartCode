//! `/logout` command -- log out of SmartCode.

use async_trait::async_trait;

use super::types::*;
use crate::auth::provider::{AuthProvider, LocalAuthProvider};
use crate::auth::cache::AuthCache;

/// The `/logout` slash command.
pub struct LogoutCommand;

impl LogoutCommand {
    /// Return command metadata.
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "logout",
            aliases: &[],
            description: "Log out of SmartCode",
            usage: "/logout",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for LogoutCommand {
    async fn execute(&self, _args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let mut provider = LocalAuthProvider::new();

        if !provider.is_authenticated() {
            return Ok(CommandResult::Message(
                "Not currently logged in.".to_string(),
            ));
        }

        // Clear caches.
        let mut cache = AuthCache::new();
        cache.invalidate();

        // Perform logout.
        match provider.logout().await {
            Ok(()) => Ok(CommandResult::Message(
                "Logged out successfully. Token and caches cleared.".to_string(),
            )),
            Err(e) => Err(format!("Logout failed: {}", e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_logout_meta() {
        let meta = LogoutCommand::meta();
        assert_eq!(meta.name, "logout");
        assert_eq!(meta.command_type, CommandType::Local);
        assert!(!meta.hidden);
    }

    #[tokio::test]
    async fn test_logout_execute() {
        let cmd = LogoutCommand;
        let mut ctx = CommandContext::new(
            "/tmp".to_string(),
            "smartcode-3".to_string(),
            "anthropic".to_string(),
        );
        let result = cmd.execute("", &mut ctx).await;
        assert!(result.is_ok());
        match result.unwrap() {
            CommandResult::Message(msg) => {
                assert!(
                    msg.contains("Logged out") || msg.contains("Not currently logged in"),
                    "Unexpected message: {}",
                    msg
                );
            }
            _ => panic!("logout should return Message"),
        }
    }
}
