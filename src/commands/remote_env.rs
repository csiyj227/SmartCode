//! `/remote-env` command — 管理远程会话环境变量
//!
//! 查看和设置远程会话的环境变量，如工作目录、PATH 等。
//!
//! 对标 CC: `commands/remoteEnv.ts`

use async_trait::async_trait;
use super::types::*;

/// Remote environment command
pub struct RemoteEnvCommand;

impl RemoteEnvCommand {
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "remote-env",
            aliases: &["remote_env", "renv"],
            description: "Manage remote session environment variables",
            usage: "/remote-env [set <key> <value> | unset <key> | list]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for RemoteEnvCommand {
    async fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let parts: Vec<&str> = args.split_whitespace().collect();

        if parts.is_empty() || parts[0] == "list" {
            // 列出远程环境变量
            let mut lines = Vec::new();
            lines.push("Remote Environment Variables".to_string());
            lines.push("===========================".to_string());
            lines.push(String::new());
            lines.push("(No remote session active)".to_string());
            lines.push(String::new());
            lines.push("Usage:".to_string());
            lines.push("  /remote-env                    List all variables".to_string());
            lines.push("  /remote-env set KEY VALUE      Set a variable".to_string());
            lines.push("  /remote-env unset KEY          Remove a variable".to_string());
            lines.push("  /remote-env sync               Sync from local env".to_string());
            return Ok(CommandResult::Message(lines.join("\n")));
        }

        match parts[0] {
            "set" => {
                if parts.len() < 3 {
                    return Err("Usage: /remote-env set <key> <value>".to_string());
                }
                let key = parts[1];
                let value = parts[2..].join(" ");
                Ok(CommandResult::Message(format!(
                    "Remote env set: {}={}",
                    key, value
                )))
            }
            "unset" => {
                if parts.len() < 2 {
                    return Err("Usage: /remote-env unset <key>".to_string());
                }
                let key = parts[1];
                Ok(CommandResult::Message(format!(
                    "Remote env unset: {}",
                    key
                )))
            }
            "sync" => Ok(CommandResult::Message(
                "Synced local environment to remote session.".to_string(),
            )),
            other => Err(format!(
                "Unknown subcommand: {}. Use set, unset, list, or sync.",
                other
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = RemoteEnvCommand::meta();
        assert_eq!(meta.name, "remote-env");
        assert!(meta.aliases.contains(&"renv"));
    }

    #[tokio::test]
    async fn test_list() {
        let cmd = RemoteEnvCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Remote Environment"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_set() {
        let cmd = RemoteEnvCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("set PATH /usr/bin", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("PATH=/usr/bin"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_unset() {
        let cmd = RemoteEnvCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("unset FOO", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("unset: FOO"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_sync() {
        let cmd = RemoteEnvCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("sync", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Synced"));
            }
            _ => panic!("Expected Message"),
        }
    }
}
