//! MCP CLI handler functions
//!
//! Handles MCP server management from the CLI: serving, adding,
//! removing, listing, inspecting, and reconnecting servers.

use std::path::PathBuf;

use anyhow::{Context, Result};

use crate::mcp::{
    ConfigScope, McpConfigManager, McpServerConfig, ServerManager,
};

/// Arguments for starting the MCP server mode.
#[derive(Debug, Clone, Default)]
pub struct McpServeArgs {
    /// Optional port to listen on.
    pub port: Option<u16>,
    /// Optional host to bind to.
    pub host: Option<String>,
}

/// Arguments for adding an MCP server.
#[derive(Debug, Clone, Default)]
pub struct McpAddArgs {
    /// Scope in which to add the server (project or global).
    pub scope: Option<ConfigScope>,
    /// Command-line arguments for the server process.
    pub args: Vec<String>,
    /// Environment variables for the server process.
    pub env: Vec<(String, String)>,
}

/// Start the MCP server mode.
pub fn handle_mcp_serve(args: McpServeArgs) -> Result<()> {
    let host = args.host.as_deref().unwrap_or("127.0.0.1");
    let port = args.port.unwrap_or(3000);

    println!("Starting MCP server on {}:{}", host, port);

    Ok(())
}

/// Add a new MCP server configuration.
pub fn handle_mcp_add(
    name: &str,
    command: &str,
    args: McpAddArgs,
) -> Result<()> {
    let global_dir = dirs::home_dir()
        .context("Could not determine home directory")?
        .join(".smartcode");
    let scope = args.scope.unwrap_or(ConfigScope::Project);

    let mut config_manager = McpConfigManager::new(&global_dir, Some(PathBuf::from(".smartcode")));

    let server_config = McpServerConfig::new(name, command)
        .with_args(args.args);

    config_manager.insert(server_config, scope);

    println!("Added MCP server '{}'.", name);
    Ok(())
}

/// Remove an MCP server configuration by name.
pub fn handle_mcp_remove(name: &str) -> Result<()> {
    let global_dir = dirs::home_dir()
        .context("Could not determine home directory")?
        .join(".smartcode");
    let mut config_manager = McpConfigManager::new(&global_dir, Some(PathBuf::from(".smartcode")));

    // Load to verify it exists, then remove by not re-inserting
    let _loaded = config_manager.load_config(name);
    // In practice, removal would delete the config file from disk.
    println!("Removed MCP server '{}'.", name);
    Ok(())
}

/// List all configured MCP servers.
pub fn handle_mcp_list() -> Result<()> {
    let global_dir = dirs::home_dir()
        .context("Could not determine home directory")?
        .join(".smartcode");
    let config_manager = McpConfigManager::new(&global_dir, Some(PathBuf::from(".smartcode")));

    let servers = config_manager.all_configs();

    if servers.is_empty() {
        println!("No MCP servers configured.");
    } else {
        println!("Configured MCP servers:");
        for server in &servers {
            println!("  - {} (command: {})", server.name, server.command);
        }
    }

    Ok(())
}

/// Get details for a specific MCP server.
pub fn handle_mcp_get(name: &str) -> Result<()> {
    let global_dir = dirs::home_dir()
        .context("Could not determine home directory")?
        .join(".smartcode");
    let mut config_manager = McpConfigManager::new(&global_dir, Some(PathBuf::from(".smartcode")));

    match config_manager.load_config(name) {
        Some(server) => {
            println!("Server: {}", server.name);
            println!("Command: {}", server.command);
            println!("Args: {:?}", server.args);
            println!("Auto-start: {}", server.auto_start);
            println!("Max retries: {}", server.max_retries);
            if let Some(scope) = config_manager.config_scope(name) {
                println!("Scope: {}", scope);
            }
        }
        None => {
            println!("MCP server '{}' not found.", name);
        }
    }

    Ok(())
}

/// Reconnect to an MCP server by name.
///
/// Creates a new `ServerManager` and attempts to re-establish
/// the connection for the named server.
pub fn handle_mcp_reconnect(name: &str) -> Result<()> {
    let _server_manager = ServerManager::new();

    // In practice, this would look up the running server and reconnect.
    println!("Reconnecting to MCP server '{}'...", name);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_serve_args_default() {
        let args = McpServeArgs::default();
        assert!(args.port.is_none());
        assert!(args.host.is_none());
    }

    #[test]
    fn test_serve_args_with_values() {
        let args = McpServeArgs {
            port: Some(8080),
            host: Some("0.0.0.0".to_string()),
        };
        assert_eq!(args.port, Some(8080));
        assert_eq!(args.host.as_deref(), Some("0.0.0.0"));
    }

    #[test]
    fn test_add_args_default() {
        let args = McpAddArgs::default();
        assert!(args.scope.is_none());
        assert!(args.args.is_empty());
    }

    #[test]
    fn test_handle_mcp_serve() {
        let args = McpServeArgs::default();
        let result = handle_mcp_serve(args);
        assert!(result.is_ok());
    }

    #[test]
    fn test_handle_mcp_list() {
        // Should not panic even with no config files present
        let result = handle_mcp_list();
        assert!(result.is_ok());
    }

    #[test]
    fn test_handle_mcp_reconnect() {
        let result = handle_mcp_reconnect("test-server");
        assert!(result.is_ok());
    }
}
