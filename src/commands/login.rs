//! `/login` command -- authenticate with SmartCode.

use async_trait::async_trait;

use super::types::*;
use crate::auth::provider::{AuthProvider, LocalAuthProvider};

/// The `/login` slash command.
pub struct LoginCommand;

impl LoginCommand {
    /// Return command metadata.
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "login",
            aliases: &[],
            description: "Log in to SmartCode",
            usage: "/login",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for LoginCommand {
    async fn execute(&self, _args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let mut provider = LocalAuthProvider::new();

        // Already authenticated?
        if provider.is_authenticated() {
            let info = match provider.get_profile() {
                Some(profile) => format!(
                    "Already logged in as {} (plan: {}).",
                    profile.id, profile.plan_tier
                ),
                None => "Already logged in.".to_string(),
            };
            return Ok(CommandResult::Message(info));
        }

        // Attempt login.
        match provider.login().await {
            Ok(token) => {
                let api_key_note = if LocalAuthProvider::has_api_key() {
                    " (using SMARTCODE_API_KEY)"
                } else {
                    ""
                };
                let msg = format!(
                    "Logged in successfully{}.\nUser ID: {}\nToken expires: {}",
                    api_key_note,
                    token.user_id,
                    format_expiry(token.expires_at),
                );
                Ok(CommandResult::Message(msg))
            }
            Err(e) => Err(format!("Login failed: {}", e)),
        }
    }
}

/// Format a UNIX timestamp into a human-readable date string.
fn format_expiry(ts: u64) -> String {
    use chrono::{DateTime, Utc};
    let dt = DateTime::<Utc>::from_timestamp(ts as i64, 0);
    match dt {
        Some(d) => d.format("%Y-%m-%d %H:%M:%S UTC").to_string(),
        None => format!("timestamp {}", ts),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_login_meta() {
        let meta = LoginCommand::meta();
        assert_eq!(meta.name, "login");
        assert_eq!(meta.command_type, CommandType::Local);
        assert!(!meta.hidden);
    }

    #[test]
    fn test_format_expiry() {
        let s = format_expiry(1_700_000_000);
        assert!(s.contains("2023"));
        assert!(s.contains("UTC"));
    }

    #[tokio::test]
    async fn test_login_execute() {
        let cmd = LoginCommand;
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
                    msg.contains("Logged in") || msg.contains("Already logged in"),
                    "Unexpected message: {}",
                    msg
                );
            }
            _ => panic!("login should return Message"),
        }
    }
}
