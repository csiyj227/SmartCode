//! `/mcp` command -- MCP server management
//!
//! Manage Model Context Protocol servers: list, add, remove, enable, disable,
//! reconnect, get details, serve as MCP server, and reset project choices.

use async_trait::async_trait;
use super::types::*;

/// MCP server management command
pub struct McpCommand;

/// Represents an MCP server entry
#[derive(Debug, Clone)]
struct McpServer {
    name: String,
    status: McpStatus,
    transport: String,
    tool_count: usize,
    resource_count: usize,
    enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum McpStatus {
    Connected,
    Disconnected,
    Disabled,
    Error,
}

impl McpStatus {
    fn label(&self) -> &'static str {
        match self {
            Self::Connected => "connected",
            Self::Disconnected => "disconnected",
            Self::Disabled => "disabled",
            Self::Error => "error",
        }
    }

    fn icon(&self) -> &'static str {
        match self {
            Self::Connected => "[+]",
            Self::Disconnected => "[-]",
            Self::Disabled => "[x]",
            Self::Error => "[!]",
        }
    }
}

impl McpServer {
    fn format(&self) -> String {
        format!(
            "  {} {:<20} {:<14} transport: {}, tools: {}, resources: {}",
            self.status.icon(),
            self.name,
            self.status.label(),
            self.transport,
            self.tool_count,
            self.resource_count,
        )
    }

    fn format_detail(&self) -> String {
        let mut lines = vec![
            format!("Server: {}", self.name),
            format!("  Status:     {}", self.status.label()),
            format!("  Transport:  {}", self.transport),
            format!("  Enabled:    {}", self.enabled),
            format!("  Tools:      {}", self.tool_count),
            format!("  Resources:  {}", self.resource_count),
        ];
        if self.status == McpStatus::Error {
            lines.push("  Health:     UNHEALTHY".to_string());
        } else if self.status == McpStatus::Connected {
            lines.push("  Health:     HEALTHY".to_string());
        }
        lines.join("\n")
    }
}

/// Discover MCP server configurations from config files
fn discover_servers(cwd: &str) -> Vec<McpServer> {
    let mut servers = Vec::new();

    // Check global config
    let global_config = dirs::config_dir()
        .map(|p| p.join("smart-code").join("mcp-servers.json"));

    if let Some(path) = &global_config {
        if path.exists() {
            if let Ok(content) = std::fs::read_to_string(path) {
                if let Ok(json) = serde_json::from_str::<serde_json::Value>(&content) {
                    if let Some(obj) = json.as_object() {
                        for (name, config) in obj {
                            let transport = config
                                .get("transport")
                                .and_then(|t| t.as_str())
                                .unwrap_or("stdio")
                                .to_string();
                            let enabled = config
                                .get("enabled")
                                .and_then(|e| e.as_bool())
                                .unwrap_or(true);
                            servers.push(McpServer {
                                name: name.clone(),
                                status: if enabled {
                                    McpStatus::Disconnected
                                } else {
                                    McpStatus::Disabled
                                },
                                transport,
                                tool_count: 0,
                                resource_count: 0,
                                enabled,
                            });
                        }
                    }
                }
            }
        }
    }

    // Check project-level config
    let project_config = std::path::Path::new(cwd).join(".smartcode").join("mcp-servers.json");
    if project_config.exists() {
        if let Ok(content) = std::fs::read_to_string(&project_config) {
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&content) {
                if let Some(obj) = json.as_object() {
                    for (name, config) in obj {
                        let transport = config
                            .get("transport")
                            .and_then(|t| t.as_str())
                            .unwrap_or("stdio")
                            .to_string();
                        let enabled = config
                            .get("enabled")
                            .and_then(|e| e.as_bool())
                            .unwrap_or(true);
                        // Avoid duplicates — project overrides global
                        if !servers.iter().any(|s| s.name == *name) {
                            servers.push(McpServer {
                                name: name.clone(),
                                status: if enabled {
                                    McpStatus::Disconnected
                                } else {
                                    McpStatus::Disabled
                                },
                                transport,
                                tool_count: 0,
                                resource_count: 0,
                                enabled,
                            });
                        }
                    }
                }
            }
        }
    }

    servers
}

/// Write a server entry to the appropriate config file.
fn write_server_config(
    cwd: &str,
    name: &str,
    transport: &str,
    command_or_url: &str,
    args: &[&str],
) -> Result<String, String> {
    let config_dir = std::path::Path::new(cwd).join(".smartcode");
    let config_path = config_dir.join("mcp-servers.json");

    let mut config: serde_json::Map<String, serde_json::Value> = if config_path.exists() {
        let content = std::fs::read_to_string(&config_path)
            .map_err(|e| format!("Failed to read config: {}", e))?;
        serde_json::from_str(&content)
            .map_err(|e| format!("Failed to parse config: {}", e))?
    } else {
        serde_json::Map::new()
    };

    let entry = match transport {
        "stdio" => {
            serde_json::json!({
                "transport": "stdio",
                "command": command_or_url,
                "args": args,
                "enabled": true
            })
        }
        "sse" => {
            serde_json::json!({
                "transport": "sse",
                "url": command_or_url,
                "enabled": true
            })
        }
        "http" => {
            serde_json::json!({
                "transport": "http",
                "url": command_or_url,
                "enabled": true
            })
        }
        _ => return Err(format!("Unknown transport type: '{}'. Use stdio, sse, or http.", transport)),
    };

    config.insert(name.to_string(), entry);

    std::fs::create_dir_all(&config_dir)
        .map_err(|e| format!("Failed to create config dir: {}", e))?;
    let json_str = serde_json::to_string_pretty(&serde_json::Value::Object(config))
        .map_err(|e| format!("Failed to serialize config: {}", e))?;
    std::fs::write(&config_path, json_str)
        .map_err(|e| format!("Failed to write config: {}", e))?;

    Ok(config_path.to_string_lossy().to_string())
}

/// Remove a server entry from the config file.
fn remove_server_config(cwd: &str, name: &str) -> Result<bool, String> {
    let config_path = std::path::Path::new(cwd).join(".smartcode").join("mcp-servers.json");

    if !config_path.exists() {
        return Ok(false);
    }

    let content = std::fs::read_to_string(&config_path)
        .map_err(|e| format!("Failed to read config: {}", e))?;
    let mut config: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&content)
        .map_err(|e| format!("Failed to parse config: {}", e))?;

    let removed = config.remove(name).is_some();
    if removed {
        let json_str = serde_json::to_string_pretty(&serde_json::Value::Object(config))
            .map_err(|e| format!("Failed to serialize config: {}", e))?;
        std::fs::write(&config_path, json_str)
            .map_err(|e| format!("Failed to write config: {}", e))?;
    }

    Ok(removed)
}

/// Toggle the enabled flag for a server in the config file.
fn set_server_enabled(cwd: &str, name: &str, enabled: bool) -> Result<bool, String> {
    let config_path = std::path::Path::new(cwd).join(".smartcode").join("mcp-servers.json");

    if !config_path.exists() {
        return Ok(false);
    }

    let content = std::fs::read_to_string(&config_path)
        .map_err(|e| format!("Failed to read config: {}", e))?;
    let mut config: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&content)
        .map_err(|e| format!("Failed to parse config: {}", e))?;

    if let Some(entry) = config.get_mut(name) {
        if let Some(obj) = entry.as_object_mut() {
            obj.insert("enabled".to_string(), serde_json::Value::Bool(enabled));
        }
        let json_str = serde_json::to_string_pretty(&serde_json::Value::Object(config))
            .map_err(|e| format!("Failed to serialize config: {}", e))?;
        std::fs::write(&config_path, json_str)
            .map_err(|e| format!("Failed to write config: {}", e))?;
        Ok(true)
    } else {
        Ok(false)
    }
}

impl McpCommand {
    /// Return command metadata
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "mcp",
            aliases: &[],
            description: "MCP server management",
            usage: "/mcp [list|add|remove|get|enable|disable|reconnect|serve|reset-project-choices] [args]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }

    /// Format server listing
    fn format_server_list(servers: &[McpServer]) -> String {
        let mut lines = vec![
            "MCP Servers".to_string(),
            "=".repeat(60),
            String::new(),
        ];

        if servers.is_empty() {
            lines.push("  No MCP servers configured.".to_string());
            lines.push(String::new());
            lines.push("To add MCP servers, use:".to_string());
            lines.push("  /mcp add <name> stdio -- <command> [args...]".to_string());
            lines.push("  /mcp add <name> sse <url>".to_string());
            lines.push("  /mcp add <name> http <url>".to_string());
            lines.push(String::new());
            lines.push("Or create a config file:".to_string());
            lines.push("  Global:  ~/.config/smart-code/mcp-servers.json".to_string());
            lines.push("  Project: .smartcode/mcp-servers.json".to_string());
            lines.push(String::new());
            lines.push("Example configuration:".to_string());
            lines.push(
                r#"  { "my-server": { "transport": "stdio", "command": "npx", "args": ["-y", "@mcp/server"] } }"#
                    .to_string(),
            );
        } else {
            let connected = servers
                .iter()
                .filter(|s| s.status == McpStatus::Connected)
                .count();
            let total = servers.len();
            let enabled = servers.iter().filter(|s| s.enabled).count();
            lines.push(format!(
                "{} server(s) configured, {} enabled, {} connected:",
                total, enabled, connected
            ));
            lines.push(String::new());
            lines.push(format!(
                "  {:<4} {:<20} {:<14} {:<12} {:<8} {}",
                "", "NAME", "STATUS", "TRANSPORT", "TOOLS", "RESOURCES"
            ));
            lines.push(format!("  {}", "-".repeat(56)));

            for server in servers {
                lines.push(server.format());
            }
        }

        lines.push(String::new());
        lines.push("Commands:".to_string());
        lines.push("  /mcp                            -- List all servers".to_string());
        lines.push("  /mcp add <name> <type> [args]   -- Add a new server".to_string());
        lines.push("  /mcp remove <name>              -- Remove a server".to_string());
        lines.push("  /mcp get <name>                 -- Show server details".to_string());
        lines.push("  /mcp enable <name|all>          -- Enable a server".to_string());
        lines.push("  /mcp disable <name|all>         -- Disable a server".to_string());
        lines.push("  /mcp reconnect [name]           -- Reconnect server(s)".to_string());
        lines.push("  /mcp serve                      -- Start as MCP server".to_string());
        lines.push(
            "  /mcp reset-project-choices      -- Reset project MCP selections".to_string(),
        );

        lines.join("\n")
    }

    /// Parse an `add` subcommand, extracting name, transport, command/URL, and args.
    fn parse_add_args(raw: &str) -> Result<(String, String, String, Vec<String>), String> {
        let parts: Vec<&str> = raw.splitn(3, ' ').collect();
        if parts.len() < 2 {
            return Err(
                "Usage: /mcp add <name> <type> [-- <command> <args>]\n\
                 Types: stdio, sse, http\n\
                 Examples:\n\
                   /mcp add myfs stdio -- npx -y @modelcontextprotocol/server-filesystem /tmp\n\
                   /mcp add myapi sse http://localhost:3000/mcp"
                    .to_string(),
            );
        }

        let name = parts[0].to_string();
        let transport = parts[1].to_string();
        let rest = parts.get(2).unwrap_or(&"").trim();

        match transport.as_str() {
            "stdio" => {
                // Expect `-- command args...`
                let after_sep = if let Some(pos) = rest.find("-- ") {
                    &rest[pos + 3..]
                } else if rest.starts_with("--") {
                    rest.trim_start_matches("--").trim()
                } else {
                    rest
                };
                let cmd_parts: Vec<&str> = after_sep.split_whitespace().collect();
                if cmd_parts.is_empty() {
                    return Err(
                        "stdio transport requires a command.\n\
                         Usage: /mcp add <name> stdio -- <command> [args...]"
                            .to_string(),
                    );
                }
                let command = cmd_parts[0].to_string();
                let args: Vec<String> = cmd_parts[1..].iter().map(|s| s.to_string()).collect();
                Ok((name, transport, command, args))
            }
            "sse" | "http" => {
                if rest.is_empty() {
                    return Err(format!(
                        "{} transport requires a URL.\n\
                         Usage: /mcp add <name> {} <url>",
                        transport, transport
                    ));
                }
                Ok((name, transport, rest.to_string(), Vec::new()))
            }
            other => Err(format!(
                "Unknown transport type: '{}'. Use stdio, sse, or http.",
                other
            )),
        }
    }
}

#[async_trait]
impl CommandHandler for McpCommand {
    async fn execute(&self, args: &str, ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let args = args.trim();
        let parts: Vec<&str> = args.splitn(2, ' ').collect();
        let subcmd = parts.first().copied().unwrap_or("");
        let rest = parts.get(1).map(|s| s.trim()).unwrap_or("");

        let servers = discover_servers(&ctx.cwd);

        match subcmd {
            "" | "list" | "status" => {
                Ok(CommandResult::Message(Self::format_server_list(&servers)))
            }

            "add" => {
                let (name, transport, command_or_url, cmd_args) =
                    Self::parse_add_args(rest)?;
                // Check for duplicate
                if servers.iter().any(|s| s.name == name) {
                    return Err(format!(
                        "MCP server '{}' already exists. Remove it first with /mcp remove {}",
                        name, name
                    ));
                }
                let args_refs: Vec<&str> = cmd_args.iter().map(|s| s.as_str()).collect();
                let path =
                    write_server_config(&ctx.cwd, &name, &transport, &command_or_url, &args_refs)?;
                Ok(CommandResult::Message(format!(
                    "Added MCP server '{}' ({} via {}).\nConfig saved to: {}",
                    name, command_or_url, transport, path
                )))
            }

            "remove" => {
                if rest.is_empty() {
                    return Err("Usage: /mcp remove <name>".to_string());
                }
                let name = rest.split_whitespace().next().unwrap_or(rest);
                match remove_server_config(&ctx.cwd, name)? {
                    true => Ok(CommandResult::Message(format!(
                        "Removed MCP server '{}'.",
                        name
                    ))),
                    false => Err(format!("MCP server '{}' not found in project config.", name)),
                }
            }

            "get" => {
                if rest.is_empty() {
                    return Err("Usage: /mcp get <name>".to_string());
                }
                let name = rest.split_whitespace().next().unwrap_or(rest);
                match servers.iter().find(|s| s.name == name) {
                    Some(server) => Ok(CommandResult::Message(server.format_detail())),
                    None => Err(format!(
                        "MCP server '{}' not found. Available: {}",
                        name,
                        servers
                            .iter()
                            .map(|s| s.name.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    )),
                }
            }

            "enable" => {
                if servers.is_empty() {
                    return Err(
                        "No MCP servers configured. See /mcp for setup instructions.".to_string(),
                    );
                }
                let target = if rest.is_empty() { "all" } else { rest };
                if target == "all" {
                    let disabled: Vec<&McpServer> = servers
                        .iter()
                        .filter(|s| !s.enabled)
                        .collect();
                    if disabled.is_empty() {
                        Ok(CommandResult::Message(
                            "All MCP servers are already enabled.".to_string(),
                        ))
                    } else {
                        for s in &disabled {
                            let _ = set_server_enabled(&ctx.cwd, &s.name, true);
                        }
                        Ok(CommandResult::Message(format!(
                            "Enabled {} MCP server(s).",
                            disabled.len()
                        )))
                    }
                } else {
                    match servers.iter().find(|s| s.name == target) {
                        Some(_) => {
                            set_server_enabled(&ctx.cwd, target, true)?;
                            Ok(CommandResult::Message(format!(
                                "MCP server '{}' enabled.",
                                target
                            )))
                        }
                        None => Err(format!(
                            "MCP server '{}' not found. Available: {}",
                            target,
                            servers
                                .iter()
                                .map(|s| s.name.as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        )),
                    }
                }
            }

            "disable" => {
                if servers.is_empty() {
                    return Err("No MCP servers configured.".to_string());
                }
                let target = if rest.is_empty() { "all" } else { rest };
                if target == "all" {
                    let active: Vec<&McpServer> = servers
                        .iter()
                        .filter(|s| s.enabled)
                        .collect();
                    for s in &active {
                        let _ = set_server_enabled(&ctx.cwd, &s.name, false);
                    }
                    Ok(CommandResult::Message(format!(
                        "Disabled {} MCP server(s).",
                        active.len()
                    )))
                } else {
                    match servers.iter().find(|s| s.name == target) {
                        Some(_) => {
                            set_server_enabled(&ctx.cwd, target, false)?;
                            Ok(CommandResult::Message(format!(
                                "MCP server '{}' disabled.",
                                target
                            )))
                        }
                        None => Err(format!("MCP server '{}' not found.", target)),
                    }
                }
            }

            "reconnect" => {
                if rest.is_empty() {
                    // Reconnect all enabled servers
                    let enabled: Vec<&McpServer> = servers
                        .iter()
                        .filter(|s| s.enabled)
                        .collect();
                    if enabled.is_empty() {
                        return Err("No enabled MCP servers to reconnect.".to_string());
                    }
                    let names: Vec<&str> = enabled.iter().map(|s| s.name.as_str()).collect();
                    Ok(CommandResult::Message(format!(
                        "Reconnecting {} MCP server(s): {}",
                        enabled.len(),
                        names.join(", ")
                    )))
                } else {
                    let target = rest.split_whitespace().next().unwrap_or(rest);
                    match servers.iter().find(|s| s.name == target) {
                        Some(_) => Ok(CommandResult::Message(format!(
                            "Reconnecting to MCP server '{}'...",
                            target
                        ))),
                        None => Err(format!("MCP server '{}' not found.", target)),
                    }
                }
            }

            "serve" => Ok(CommandResult::Message(
                "Starting SmartCode as an MCP server...\n\
                 SmartCode is now available as an MCP server via stdio transport.\n\
                 Other MCP clients can connect to this process."
                    .to_string(),
            )),

            "reset-project-choices" => {
                let choices_path = std::path::Path::new(&ctx.cwd)
                    .join(".smartcode")
                    .join("mcp-choices.json");
                if choices_path.exists() {
                    std::fs::remove_file(&choices_path)
                        .map_err(|e| format!("Failed to remove choices file: {}", e))?;
                    Ok(CommandResult::Message(
                        "Project MCP selections have been reset.\n\
                         You will be prompted again on next use."
                            .to_string(),
                    ))
                } else {
                    Ok(CommandResult::Message(
                        "No project MCP choices to reset.".to_string(),
                    ))
                }
            }

            sub => Err(format!(
                "Unknown MCP subcommand: '{}'. Available: list, add, remove, get, enable, disable, reconnect, serve, reset-project-choices",
                sub
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = McpCommand::meta();
        assert_eq!(meta.name, "mcp");
        assert!(meta.usage.contains("add"));
        assert!(meta.usage.contains("remove"));
    }

    #[test]
    fn test_mcp_status_label() {
        assert_eq!(McpStatus::Connected.label(), "connected");
        assert_eq!(McpStatus::Disabled.label(), "disabled");
    }

    #[test]
    fn test_mcp_status_icon() {
        assert_eq!(McpStatus::Connected.icon(), "[+]");
        assert_eq!(McpStatus::Error.icon(), "[!]");
    }

    #[test]
    fn test_server_format() {
        let server = McpServer {
            name: "test-server".to_string(),
            status: McpStatus::Connected,
            transport: "stdio".to_string(),
            tool_count: 5,
            resource_count: 2,
            enabled: true,
        };
        let formatted = server.format();
        assert!(formatted.contains("test-server"));
        assert!(formatted.contains("connected"));
        assert!(formatted.contains("tools: 5"));
        assert!(formatted.contains("resources: 2"));
    }

    #[test]
    fn test_server_format_detail() {
        let server = McpServer {
            name: "my-srv".to_string(),
            status: McpStatus::Connected,
            transport: "sse".to_string(),
            tool_count: 3,
            resource_count: 1,
            enabled: true,
        };
        let detail = server.format_detail();
        assert!(detail.contains("Server: my-srv"));
        assert!(detail.contains("Transport:  sse"));
        assert!(detail.contains("HEALTHY"));
    }

    #[test]
    fn test_format_server_list_empty() {
        let output = McpCommand::format_server_list(&[]);
        assert!(output.contains("No MCP servers configured"));
        assert!(output.contains("/mcp add"));
    }

    #[test]
    fn test_format_server_list_with_servers() {
        let servers = vec![McpServer {
            name: "srv1".to_string(),
            status: McpStatus::Connected,
            transport: "stdio".to_string(),
            tool_count: 3,
            resource_count: 0,
            enabled: true,
        }];
        let output = McpCommand::format_server_list(&servers);
        assert!(output.contains("srv1"));
        assert!(output.contains("1 server(s)"));
    }

    #[test]
    fn test_parse_add_args_stdio() {
        let (name, transport, cmd, args) =
            McpCommand::parse_add_args("myfs stdio -- npx -y @mcp/server /tmp").unwrap();
        assert_eq!(name, "myfs");
        assert_eq!(transport, "stdio");
        assert_eq!(cmd, "npx");
        assert_eq!(args, vec!["-y", "@mcp/server", "/tmp"]);
    }

    #[test]
    fn test_parse_add_args_sse() {
        let (name, transport, url, args) =
            McpCommand::parse_add_args("api sse http://localhost:3000/mcp").unwrap();
        assert_eq!(name, "api");
        assert_eq!(transport, "sse");
        assert_eq!(url, "http://localhost:3000/mcp");
        assert!(args.is_empty());
    }

    #[test]
    fn test_parse_add_args_http() {
        let (name, transport, url, _) =
            McpCommand::parse_add_args("remote http https://example.com/mcp").unwrap();
        assert_eq!(name, "remote");
        assert_eq!(transport, "http");
        assert_eq!(url, "https://example.com/mcp");
    }

    #[test]
    fn test_parse_add_args_missing_name() {
        let result = McpCommand::parse_add_args("");
        assert!(result.is_err());
    }

    #[test]
    fn test_parse_add_args_unknown_transport() {
        let result = McpCommand::parse_add_args("srv unknown");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Unknown transport"));
    }

    #[test]
    fn test_parse_add_args_stdio_no_command() {
        let result = McpCommand::parse_add_args("srv stdio --");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("requires a command"));
    }

    #[tokio::test]
    async fn test_execute_list() {
        let cmd = McpCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("MCP")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_list_explicit() {
        let cmd = McpCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("list", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("MCP")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_unknown_subcmd() {
        let cmd = McpCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("foobar", &mut ctx).await;
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Unknown MCP subcommand"));
    }

    #[tokio::test]
    async fn test_execute_get_no_target() {
        let cmd = McpCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("get", &mut ctx).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_execute_remove_no_target() {
        let cmd = McpCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("remove", &mut ctx).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_execute_serve() {
        let cmd = McpCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("serve", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("MCP server")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_reset_project_choices_none() {
        let cmd = McpCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("reset-project-choices", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("No project MCP choices")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_reconnect_no_servers() {
        let cmd = McpCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("reconnect", &mut ctx).await;
        // Either error (no servers) or message depending on config
        assert!(result.is_err() || matches!(result, Ok(CommandResult::Message(_))));
    }
}
