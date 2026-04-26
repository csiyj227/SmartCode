use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::Mutex;

use crate::mcp::client::McpClient;
use crate::mcp::transport::McpTransportConfig;
use crate::mcp::tools::McpToolAdapter;
use crate::tools::r#trait::Tool;

/// MCP 插件桥接器 — 将插件作为 MCP 服务器启动并管理其生命周期
///
/// SmartCode 的插件/MCP 服务器通过 stdio 传输协议通信：
/// 1. 启动插件进程（node/python/binary）
/// 2. 通过 JSON-RPC 完成 MCP 握手
/// 3. 发现插件导出的工具
/// 4. 将工具注册到 ToolRegistry（通过 McpToolAdapter）
/// 5. 管理插件进程生命周期（启动/停止/重启/健康检查）
pub struct PluginMcpBridge {
    /// 已连接的 MCP 插件 (server_name → client)
    clients: HashMap<String, Arc<Mutex<McpClient>>>,
    /// 每个插件发现的工具适配器 (server_name → adapters)
    tool_adapters: HashMap<String, Vec<Arc<dyn Tool>>>,
    /// 插件配置 (server_name → config)
    pub(crate) configs: HashMap<String, McpServerConfig>,
    /// 重启计数（用于限制重启次数）
    restart_counts: HashMap<String, u32>,
}

/// MCP 服务器配置 — 对应 settings.json 中的 mcpServers 字段
///
/// 兼容 SmartCode 格式：
/// ```json
/// {
///   "mcpServers": {
///     "filesystem": {
///       "command": "npx",
///       "args": ["-y", "@modelcontextprotocol/server-filesystem", "/tmp"],
///       "env": { "NODE_ENV": "production" }
///     },
///     "remote-api": {
///       "url": "https://api.example.com/mcp",
///       "type": "http-sse"
///     }
///   }
/// }
/// ```
#[derive(Debug, Clone)]
pub struct McpServerConfig {
    /// 服务器名称
    pub name: String,
    /// 传输配置
    pub transport: McpTransportConfig,
    /// 是否自动启动
    pub auto_start: bool,
    /// 超时（毫秒）
    pub timeout_ms: u64,
    /// 最大重启次数
    pub max_restarts: u32,
}

impl Default for McpServerConfig {
    fn default() -> Self {
        Self {
            name: String::new(),
            transport: McpTransportConfig::Stdio {
                command: String::new(),
                args: Vec::new(),
                env: Vec::new(),
            },
            auto_start: true,
            timeout_ms: 30_000,
            max_restarts: 3,
        }
    }
}

impl PluginMcpBridge {
    pub fn new() -> Self {
        Self {
            clients: HashMap::new(),
            tool_adapters: HashMap::new(),
            configs: HashMap::new(),
            restart_counts: HashMap::new(),
        }
    }

    /// 从 settings.json 的 mcpServers 配置加载
    ///
    /// 解析配置并启动所有 auto_start 的 MCP 服务器。
    pub async fn load_from_config(&mut self, config: &serde_json::Value) -> anyhow::Result<()> {
        let servers = match config.get("mcpServers").and_then(|v| v.as_object()) {
            Some(obj) => obj,
            None => return Ok(()),
        };

        for (name, server_val) in servers {
            match Self::parse_server_config(name, server_val) {
                Some(cfg) => {
                    let auto_start = cfg.auto_start;
                    self.configs.insert(name.clone(), cfg);
                    if auto_start {
                        if let Err(e) = self.start_server(name).await {
                            tracing::warn!("启动 MCP 服务器 '{}' 失败: {}", name, e);
                        }
                    }
                }
                None => {
                    tracing::warn!("跳过无效的 MCP 服务器配置: {}", name);
                }
            }
        }

        Ok(())
    }

    /// 启动一个 MCP 服务器并完成初始化
    pub async fn start_server(&mut self, name: &str) -> anyhow::Result<()> {
        let config = self.configs.get(name)
            .ok_or_else(|| anyhow::anyhow!("MCP 服务器 '{}' 未配置", name))?
            .clone();

        tracing::info!("正在启动 MCP 服务器: {}", name);

        // 创建 MCP 客户端
        let mut client = McpClient::new(name, config.transport.clone());

        // 初始化连接（MCP 握手）
        client.initialize().await
            .map_err(|e| anyhow::anyhow!("MCP '{}' 初始化失败: {}", name, e))?;

        // 发现工具
        client.discover_tools().await
            .map_err(|e| anyhow::anyhow!("MCP '{}' 工具发现失败: {}", name, e))?;

        let tool_count = client.tools().len();
        let client = Arc::new(Mutex::new(client));

        // 创建工具适配器
        let adapters = McpToolAdapter::from_client(client.clone(), name);
        let tool_arcs: Vec<Arc<dyn Tool>> = adapters.into_iter()
            .map(|a| Arc::new(a) as Arc<dyn Tool>)
            .collect();

        tracing::info!(
            "MCP 服务器 '{}' 已启动，发现 {} 个工具",
            name, tool_count
        );

        self.clients.insert(name.to_string(), client);
        self.tool_adapters.insert(name.to_string(), tool_arcs);
        self.restart_counts.insert(name.to_string(), 0);

        Ok(())
    }

    /// 停止一个 MCP 服务器
    pub async fn stop_server(&mut self, name: &str) -> anyhow::Result<()> {
        if let Some(client) = self.clients.remove(name) {
            let mut c = client.lock().await;
            c.close().await;
            tracing::info!("MCP 服务器 '{}' 已停止", name);
        }
        self.tool_adapters.remove(name);
        Ok(())
    }

    /// 重启一个 MCP 服务器
    pub async fn restart_server(&mut self, name: &str) -> anyhow::Result<()> {
        let count = self.restart_counts.get(name).copied().unwrap_or(0);
        let max = self.configs.get(name)
            .map(|c| c.max_restarts)
            .unwrap_or(3);

        if count >= max {
            anyhow::bail!(
                "MCP 服务器 '{}' 已达到最大重启次数 ({}/{})",
                name, count, max
            );
        }

        self.stop_server(name).await?;
        self.start_server(name).await?;
        *self.restart_counts.entry(name.to_string()).or_insert(0) += 1;

        Ok(())
    }

    /// 获取所有已发现的工具（用于注册到 ToolRegistry）
    pub fn all_tools(&self) -> Vec<Arc<dyn Tool>> {
        self.tool_adapters.values()
            .flat_map(|tools| tools.iter().cloned())
            .collect()
    }

    /// 获取特定服务器的工具
    pub fn server_tools(&self, name: &str) -> Vec<Arc<dyn Tool>> {
        self.tool_adapters.get(name)
            .map(|tools| tools.clone())
            .unwrap_or_default()
    }

    /// 检查服务器是否在线
    pub async fn is_server_alive(&self, name: &str) -> bool {
        if let Some(client) = self.clients.get(name) {
            let c = client.lock().await;
            c.is_connected()
        } else {
            false
        }
    }

    /// 获取所有已连接的服务器名称
    pub fn connected_servers(&self) -> Vec<&str> {
        self.clients.keys().map(|k| k.as_str()).collect()
    }

    /// 获取服务器状态摘要
    pub fn status_summary(&self) -> Vec<McpServerStatus> {
        self.configs.keys().map(|name| {
            let connected = self.clients.contains_key(name);
            let tool_count = self.tool_adapters.get(name)
                .map(|t| t.len())
                .unwrap_or(0);
            let restarts = self.restart_counts.get(name).copied().unwrap_or(0);

            McpServerStatus {
                name: name.clone(),
                connected,
                tool_count,
                restart_count: restarts,
            }
        }).collect()
    }

    /// 关闭所有 MCP 连接
    pub async fn shutdown(&mut self) {
        let names: Vec<String> = self.clients.keys().cloned().collect();
        for name in names {
            if let Err(e) = self.stop_server(&name).await {
                tracing::warn!("关闭 MCP '{}' 时出错: {}", name, e);
            }
        }
    }

    /// 解析单个 MCP 服务器配置（公开用于测试）
    pub fn parse_server_config_public(name: &str, val: &serde_json::Value) -> Option<McpServerConfig> {
        Self::parse_server_config(name, val)
    }

    /// 解析单个 MCP 服务器配置
    fn parse_server_config(name: &str, val: &serde_json::Value) -> Option<McpServerConfig> {
        let transport = if let Some(command) = val.get("command").and_then(|v| v.as_str()) {
            // Stdio 传输
            let args: Vec<String> = val.get("args")
                .and_then(|a| a.as_array())
                .map(|arr| arr.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect())
                .unwrap_or_default();

            let env: Vec<(String, String)> = val.get("env")
                .and_then(|e| e.as_object())
                .map(|obj| obj.iter()
                    .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                    .collect())
                .unwrap_or_default();

            McpTransportConfig::Stdio { command: command.to_string(), args, env }
        } else if let Some(url) = val.get("url").and_then(|v| v.as_str()) {
            // 远程传输
            let transport_type = val.get("type")
                .and_then(|t| t.as_str())
                .unwrap_or("http-sse");

            match transport_type {
                "http" => McpTransportConfig::Http { url: url.to_string() },
                "http-sse" | "sse" => McpTransportConfig::HttpSse {
                    post_url: url.to_string(),
                    sse_url: val.get("sseUrl")
                        .and_then(|u| u.as_str())
                        .unwrap_or(url)
                        .to_string(),
                },
                "websocket" | "ws" => McpTransportConfig::WebSocket { url: url.to_string() },
                _ => {
                    tracing::warn!("未知的 MCP 传输类型: {}", transport_type);
                    return None;
                }
            }
        } else {
            tracing::warn!("MCP 服务器 '{}' 缺少 command 或 url", name);
            return None;
        };

        let auto_start = val.get("autoStart")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);

        let timeout_ms = val.get("timeout")
            .and_then(|v| v.as_u64())
            .unwrap_or(30_000);

        let max_restarts = val.get("maxRestarts")
            .and_then(|v| v.as_u64())
            .unwrap_or(3) as u32;

        Some(McpServerConfig {
            name: name.to_string(),
            transport,
            auto_start,
            timeout_ms,
            max_restarts,
        })
    }
}

/// MCP 服务器状态信息
#[derive(Debug, Clone)]
pub struct McpServerStatus {
    pub name: String,
    pub connected: bool,
    pub tool_count: usize,
    pub restart_count: u32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_parse_server_config_stdio() {
        let val = json!({
            "command": "npx",
            "args": ["-y", "@modelcontextprotocol/server-filesystem", "/tmp"],
            "env": { "NODE_ENV": "production" }
        });
        let cfg = PluginMcpBridge::parse_server_config("filesystem", &val).unwrap();
        assert_eq!(cfg.name, "filesystem");
        assert!(cfg.auto_start);
        assert_eq!(cfg.timeout_ms, 30_000);
        match &cfg.transport {
            McpTransportConfig::Stdio { command, args, env } => {
                assert_eq!(command, "npx");
                assert_eq!(args.len(), 3);
                assert_eq!(env.len(), 1);
                assert_eq!(env[0], ("NODE_ENV".to_string(), "production".to_string()));
            }
            _ => panic!("Expected Stdio transport"),
        }
    }

    #[test]
    fn test_parse_server_config_http_sse() {
        let val = json!({
            "url": "https://api.example.com/mcp",
            "type": "http-sse"
        });
        let cfg = PluginMcpBridge::parse_server_config("remote", &val).unwrap();
        match &cfg.transport {
            McpTransportConfig::HttpSse { post_url, sse_url } => {
                assert_eq!(post_url, "https://api.example.com/mcp");
                assert_eq!(sse_url, "https://api.example.com/mcp");
            }
            _ => panic!("Expected HttpSse transport"),
        }
    }

    #[test]
    fn test_parse_server_config_websocket() {
        let val = json!({
            "url": "wss://api.example.com/mcp",
            "type": "ws"
        });
        let cfg = PluginMcpBridge::parse_server_config("ws-server", &val).unwrap();
        match &cfg.transport {
            McpTransportConfig::WebSocket { url } => {
                assert_eq!(url, "wss://api.example.com/mcp");
            }
            _ => panic!("Expected WebSocket transport"),
        }
    }

    #[test]
    fn test_parse_server_config_http() {
        let val = json!({
            "url": "https://api.example.com/rpc",
            "type": "http"
        });
        let cfg = PluginMcpBridge::parse_server_config("http-server", &val).unwrap();
        match &cfg.transport {
            McpTransportConfig::Http { url } => {
                assert_eq!(url, "https://api.example.com/rpc");
            }
            _ => panic!("Expected Http transport"),
        }
    }

    #[test]
    fn test_parse_server_config_missing_command_and_url() {
        let val = json!({ "type": "stdio" });
        assert!(PluginMcpBridge::parse_server_config("bad", &val).is_none());
    }

    #[test]
    fn test_parse_server_config_unknown_transport_type() {
        let val = json!({
            "url": "tcp://localhost:1234",
            "type": "tcp"
        });
        assert!(PluginMcpBridge::parse_server_config("bad", &val).is_none());
    }

    #[test]
    fn test_parse_server_config_custom_options() {
        let val = json!({
            "command": "node",
            "args": ["server.js"],
            "autoStart": false,
            "timeout": 60000,
            "maxRestarts": 5
        });
        let cfg = PluginMcpBridge::parse_server_config("custom", &val).unwrap();
        assert!(!cfg.auto_start);
        assert_eq!(cfg.timeout_ms, 60_000);
        assert_eq!(cfg.max_restarts, 5);
    }

    #[test]
    fn test_bridge_new_empty() {
        let bridge = PluginMcpBridge::new();
        assert!(bridge.all_tools().is_empty());
        assert!(bridge.connected_servers().is_empty());
        assert!(bridge.status_summary().is_empty());
    }

    #[test]
    fn test_server_tools_nonexistent() {
        let bridge = PluginMcpBridge::new();
        assert!(bridge.server_tools("nonexistent").is_empty());
    }

    #[test]
    fn test_mcp_server_config_default() {
        let cfg = McpServerConfig::default();
        assert!(cfg.name.is_empty());
        assert!(cfg.auto_start);
        assert_eq!(cfg.timeout_ms, 30_000);
        assert_eq!(cfg.max_restarts, 3);
    }

    #[tokio::test]
    async fn test_load_from_config_empty() {
        let mut bridge = PluginMcpBridge::new();
        let config = json!({});
        bridge.load_from_config(&config).await.unwrap();
        assert!(bridge.connected_servers().is_empty());
    }

    #[tokio::test]
    async fn test_load_from_config_no_mcp_servers() {
        let mut bridge = PluginMcpBridge::new();
        let config = json!({ "hooks": {} });
        bridge.load_from_config(&config).await.unwrap();
        assert!(bridge.connected_servers().is_empty());
    }

    #[tokio::test]
    async fn test_stop_nonexistent_server() {
        let mut bridge = PluginMcpBridge::new();
        // Should not error
        bridge.stop_server("nonexistent").await.unwrap();
    }

    #[tokio::test]
    async fn test_is_server_alive_not_connected() {
        let bridge = PluginMcpBridge::new();
        assert!(!bridge.is_server_alive("test").await);
    }

    #[tokio::test]
    async fn test_start_server_unconfigured() {
        let mut bridge = PluginMcpBridge::new();
        let result = bridge.start_server("nonexistent").await;
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("未配置"));
    }

    #[tokio::test]
    async fn test_restart_server_max_retries() {
        let mut bridge = PluginMcpBridge::new();
        bridge.configs.insert("test".to_string(), McpServerConfig {
            name: "test".to_string(),
            transport: McpTransportConfig::Stdio {
                command: "echo".into(),
                args: vec![],
                env: vec![],
            },
            auto_start: false,
            timeout_ms: 5000,
            max_restarts: 2,
        });
        // Simulate having hit the max restart count
        bridge.restart_counts.insert("test".to_string(), 2);
        let result = bridge.restart_server("test").await;
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("最大重启次数"));
    }

    #[tokio::test]
    async fn test_shutdown_empty() {
        let mut bridge = PluginMcpBridge::new();
        bridge.shutdown().await;
        assert!(bridge.connected_servers().is_empty());
    }

    #[test]
    fn test_status_summary_with_configs() {
        let mut bridge = PluginMcpBridge::new();
        bridge.configs.insert("srv1".into(), McpServerConfig {
            name: "srv1".into(),
            ..McpServerConfig::default()
        });
        bridge.configs.insert("srv2".into(), McpServerConfig {
            name: "srv2".into(),
            ..McpServerConfig::default()
        });
        let statuses = bridge.status_summary();
        assert_eq!(statuses.len(), 2);
        for s in &statuses {
            assert!(!s.connected);
            assert_eq!(s.tool_count, 0);
            assert_eq!(s.restart_count, 0);
        }
    }
}
