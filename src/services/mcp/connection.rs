//! MCP 连接管理
//!
//! 管理多个 MCP 服务器的连接状态、工具聚合和重连调度。

use tracing;

/// MCP 连接管理器
pub struct McpConnectionManager {
    /// 已注册的服务器列表
    servers: Vec<super::types::McpServerInfo>,
    /// 最大重连尝试次数
    max_reconnect_attempts: u32,
}

impl McpConnectionManager {
    /// 创建新的连接管理器
    pub fn new() -> Self {
        Self {
            servers: Vec::new(),
            max_reconnect_attempts: 5,
        }
    }

    /// 设置最大重连次数
    pub fn with_max_reconnect(mut self, max: u32) -> Self {
        self.max_reconnect_attempts = max;
        self
    }

    /// 添加服务器
    pub fn add_server(&mut self, server: super::types::McpServerInfo) {
        tracing::info!(name = %server.name, "添加 MCP 服务器");
        self.servers.push(server);
    }

    /// 移除服务器
    pub fn remove_server(&mut self, name: &str) -> bool {
        let before = self.servers.len();
        self.servers.retain(|s| s.name != name);
        let removed = self.servers.len() < before;
        if removed {
            tracing::info!(name = %name, "移除 MCP 服务器");
        }
        removed
    }

    /// 获取服务器引用
    pub fn get_server(&self, name: &str) -> Option<&super::types::McpServerInfo> {
        self.servers.iter().find(|s| s.name == name)
    }

    /// 获取服务器可变引用
    pub fn get_server_mut(&mut self, name: &str) -> Option<&mut super::types::McpServerInfo> {
        self.servers.iter_mut().find(|s| s.name == name)
    }

    /// 获取所有服务器
    pub fn servers(&self) -> &[super::types::McpServerInfo] {
        &self.servers
    }

    /// 已连接的服务器数量
    pub fn connected_count(&self) -> usize {
        self.servers.iter().filter(|s| s.is_connected()).count()
    }

    /// 获取所有已连接服务器的工具
    pub fn all_tools(&self) -> Vec<&super::types::McpToolInfo> {
        self.servers
            .iter()
            .filter(|s| s.is_connected())
            .flat_map(|s| &s.tools)
            .collect()
    }

    /// 更新服务器连接状态
    pub fn update_state(&mut self, name: &str, state: super::types::ConnectionState) {
        if let Some(server) = self.servers.iter_mut().find(|s| s.name == name) {
            tracing::info!(
                server = %name,
                old_state = %server.state,
                new_state = %state,
                "更新 MCP 服务器状态"
            );
            server.state = state;
        }
    }

    /// 获取需要重连的服务器名称列表
    pub fn servers_needing_reconnect(&self) -> Vec<&str> {
        self.servers
            .iter()
            .filter(|s| match &s.state {
                super::types::ConnectionState::Error(_) => true,
                super::types::ConnectionState::Reconnecting { attempt } => {
                    *attempt < self.max_reconnect_attempts
                }
                super::types::ConnectionState::Disconnected => false,
                _ => false,
            })
            .map(|s| s.name.as_str())
            .collect()
    }

    /// 服务器总数
    pub fn server_count(&self) -> usize {
        self.servers.len()
    }
}

impl Default for McpConnectionManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::mcp::types::*;

    fn make_server(name: &str) -> McpServerInfo {
        McpServerInfo::new(name.into(), "cmd".into(), vec![])
    }

    #[test]
    fn test_new_manager() {
        let manager = McpConnectionManager::new();
        assert_eq!(manager.server_count(), 0);
        assert_eq!(manager.connected_count(), 0);
    }

    #[test]
    fn test_add_remove_server() {
        let mut manager = McpConnectionManager::new();
        manager.add_server(make_server("server1"));
        manager.add_server(make_server("server2"));
        assert_eq!(manager.server_count(), 2);

        assert!(manager.remove_server("server1"));
        assert_eq!(manager.server_count(), 1);

        assert!(!manager.remove_server("nonexistent"));
    }

    #[test]
    fn test_get_server() {
        let mut manager = McpConnectionManager::new();
        manager.add_server(make_server("test"));
        assert!(manager.get_server("test").is_some());
        assert!(manager.get_server("missing").is_none());
    }

    #[test]
    fn test_connected_count() {
        let mut manager = McpConnectionManager::new();
        let mut s1 = make_server("s1");
        s1.state = ConnectionState::Connected;
        let s2 = make_server("s2"); // Disconnected
        manager.add_server(s1);
        manager.add_server(s2);
        assert_eq!(manager.connected_count(), 1);
    }

    #[test]
    fn test_all_tools() {
        let mut manager = McpConnectionManager::new();
        let mut server = make_server("s1");
        server.state = ConnectionState::Connected;
        server.tools.push(McpToolInfo {
            name: "tool1".into(),
            description: "desc".into(),
            input_schema: serde_json::json!({}),
        });
        manager.add_server(server);

        let disconnected = make_server("s2"); // tools won't be included
        manager.add_server(disconnected);

        let tools = manager.all_tools();
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].name, "tool1");
    }

    #[test]
    fn test_update_state() {
        let mut manager = McpConnectionManager::new();
        manager.add_server(make_server("s1"));
        manager.update_state("s1", ConnectionState::Connected);
        assert_eq!(
            manager.get_server("s1").unwrap().state,
            ConnectionState::Connected
        );
    }

    #[test]
    fn test_servers_needing_reconnect() {
        let mut manager = McpConnectionManager::new();
        let mut s1 = make_server("s1");
        s1.state = ConnectionState::Error("timeout".into());
        let mut s2 = make_server("s2");
        s2.state = ConnectionState::Reconnecting { attempt: 2 };
        let mut s3 = make_server("s3");
        s3.state = ConnectionState::Connected;
        let mut s4 = make_server("s4");
        s4.state = ConnectionState::Reconnecting { attempt: 10 }; // 超过上限
        manager.add_server(s1);
        manager.add_server(s2);
        manager.add_server(s3);
        manager.add_server(s4);

        let needing = manager.servers_needing_reconnect();
        assert!(needing.contains(&"s1"));
        assert!(needing.contains(&"s2"));
        assert!(!needing.contains(&"s3"));
        assert!(!needing.contains(&"s4"));
    }
}
