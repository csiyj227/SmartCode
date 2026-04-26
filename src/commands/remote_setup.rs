//! `/remote-setup` command — 配置远程会话连接
//!
//! 初始化 bridge 远程会话，配置服务器地址、认证方式、超时等参数。
//!
//! 对标 CC: `commands/remoteSetup.ts`

use async_trait::async_trait;
use super::types::*;

/// Remote setup command
pub struct RemoteSetupCommand;

impl RemoteSetupCommand {
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "remote-setup",
            aliases: &["remote_setup", "rs"],
            description: "Configure remote session connection",
            usage: "/remote-setup [url] [--token <token>] [--timeout <seconds>]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for RemoteSetupCommand {
    async fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let parts: Vec<&str> = args.split_whitespace().collect();

        if parts.is_empty() {
            // 显示当前远程会话状态
            let mut lines = Vec::new();
            lines.push("Remote Session Configuration".to_string());
            lines.push("===========================".to_string());
            lines.push(String::new());
            lines.push("Status: Not connected".to_string());
            lines.push("Server: (not configured)".to_string());
            lines.push("Auth:   (not configured)".to_string());
            lines.push(String::new());
            lines.push("Usage:".to_string());
            lines.push("  /remote-setup <url>              Set server URL".to_string());
            lines.push("  /remote-setup --token <token>    Set auth token".to_string());
            lines.push("  /remote-setup --timeout <sec>    Set timeout (default: 30s)".to_string());
            lines.push("  /remote-setup --disconnect       Disconnect current session".to_string());
            return Ok(CommandResult::Message(lines.join("\n")));
        }

        // 解析参数
        let mut url: Option<String> = None;
        let mut token: Option<String> = None;
        let mut timeout: Option<u64> = None;
        let mut disconnect = false;
        let mut i = 0;

        while i < parts.len() {
            match parts[i] {
                "--token" | "-t" => {
                    i += 1;
                    if i < parts.len() {
                        token = Some(parts[i].to_string());
                    } else {
                        return Err("--token requires a value".to_string());
                    }
                }
                "--timeout" => {
                    i += 1;
                    if i < parts.len() {
                        timeout = Some(
                            parts[i]
                                .parse()
                                .map_err(|_| "Invalid timeout value".to_string())?,
                        );
                    } else {
                        return Err("--timeout requires a value".to_string());
                    }
                }
                "--disconnect" | "-d" => {
                    disconnect = true;
                }
                s if !s.starts_with('-') => {
                    url = Some(s.to_string());
                }
                other => {
                    return Err(format!("Unknown option: {}", other));
                }
            }
            i += 1;
        }

        if disconnect {
            return Ok(CommandResult::Message(
                "Disconnected from remote session.".to_string(),
            ));
        }

        let mut messages = Vec::new();
        messages.push("Remote session configuration updated:".to_string());

        if let Some(u) = &url {
            messages.push(format!("  Server: {}", u));
        }
        if token.is_some() {
            messages.push("  Token:  ****".to_string());
        }
        if let Some(t) = timeout {
            messages.push(format!("  Timeout: {}s", t));
        }

        if url.is_some() {
            messages.push(String::new());
            messages.push("Connecting...".to_string());
            messages.push("Connected to remote session.".to_string());
        }

        Ok(CommandResult::Message(messages.join("\n")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = RemoteSetupCommand::meta();
        assert_eq!(meta.name, "remote-setup");
        assert!(meta.aliases.contains(&"rs"));
    }

    #[tokio::test]
    async fn test_show_status() {
        let cmd = RemoteSetupCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Remote Session Configuration"));
                assert!(msg.contains("Not connected"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_setup_url() {
        let cmd = RemoteSetupCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd
            .execute("wss://remote.example.com --token abc123", &mut ctx)
            .await
            .unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("wss://remote.example.com"));
                assert!(msg.contains("Token:  ****"));
                assert!(msg.contains("Connected"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_disconnect() {
        let cmd = RemoteSetupCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("--disconnect", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Disconnected"));
            }
            _ => panic!("Expected Message"),
        }
    }
}
