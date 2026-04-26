//! MCP 类型定义
//!
//! 定义 MCP 服务器连接状态、服务器信息、工具和资源等类型。

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// MCP 连接状态
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConnectionState {
    /// 未连接
    Disconnected,
    /// 正在连接
    Connecting,
    /// 已连接
    Connected,
    /// 连接出错
    Error(String),
    /// 重连中
    Reconnecting { attempt: u32 },
}

impl std::fmt::Display for ConnectionState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConnectionState::Disconnected => write!(f, "disconnected"),
            ConnectionState::Connecting => write!(f, "connecting"),
            ConnectionState::Connected => write!(f, "connected"),
            ConnectionState::Error(msg) => write!(f, "error: {}", msg),
            ConnectionState::Reconnecting { attempt } => {
                write!(f, "reconnecting (attempt {})", attempt)
            }
        }
    }
}

/// MCP 服务器信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpServerInfo {
    /// 服务器名称
    pub name: String,
    /// 启动命令
    pub command: String,
    /// 命令参数
    pub args: Vec<String>,
    /// 环境变量
    pub env: HashMap<String, String>,
    /// 连接状态
    pub state: ConnectionState,
    /// 提供的工具列表
    pub tools: Vec<McpToolInfo>,
    /// 提供的资源列表
    pub resources: Vec<McpResourceInfo>,
}

impl McpServerInfo {
    /// 创建新的服务器信息（初始为 Disconnected 状态）
    pub fn new(name: String, command: String, args: Vec<String>) -> Self {
        Self {
            name,
            command,
            args,
            env: HashMap::new(),
            state: ConnectionState::Disconnected,
            tools: Vec::new(),
            resources: Vec::new(),
        }
    }

    /// 是否已连接
    pub fn is_connected(&self) -> bool {
        self.state == ConnectionState::Connected
    }

    /// 工具数量
    pub fn tool_count(&self) -> usize {
        self.tools.len()
    }

    /// 资源数量
    pub fn resource_count(&self) -> usize {
        self.resources.len()
    }
}

/// MCP 工具信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpToolInfo {
    /// 工具名称
    pub name: String,
    /// 工具描述
    pub description: String,
    /// 输入参数的 JSON Schema
    pub input_schema: serde_json::Value,
}

/// MCP 资源信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpResourceInfo {
    /// 资源 URI
    pub uri: String,
    /// 资源名称
    pub name: String,
    /// 资源描述
    pub description: Option<String>,
    /// MIME 类型
    pub mime_type: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_connection_state_display() {
        assert_eq!(ConnectionState::Disconnected.to_string(), "disconnected");
        assert_eq!(ConnectionState::Connected.to_string(), "connected");
        assert_eq!(
            ConnectionState::Error("timeout".into()).to_string(),
            "error: timeout"
        );
        assert_eq!(
            ConnectionState::Reconnecting { attempt: 3 }.to_string(),
            "reconnecting (attempt 3)"
        );
    }

    #[test]
    fn test_server_info_new() {
        let server = McpServerInfo::new(
            "test-server".into(),
            "npx".into(),
            vec!["-y".into(), "@test/server".into()],
        );
        assert_eq!(server.name, "test-server");
        assert!(!server.is_connected());
        assert_eq!(server.tool_count(), 0);
        assert_eq!(server.resource_count(), 0);
    }

    #[test]
    fn test_server_info_connected() {
        let mut server = McpServerInfo::new("test".into(), "cmd".into(), vec![]);
        server.state = ConnectionState::Connected;
        assert!(server.is_connected());
    }

    #[test]
    fn test_server_info_with_tools() {
        let mut server = McpServerInfo::new("test".into(), "cmd".into(), vec![]);
        server.tools.push(McpToolInfo {
            name: "read_file".into(),
            description: "Read a file".into(),
            input_schema: json!({"type": "object", "properties": {"path": {"type": "string"}}}),
        });
        assert_eq!(server.tool_count(), 1);
    }

    #[test]
    fn test_serialization_roundtrip() {
        let server = McpServerInfo {
            name: "test".into(),
            command: "node".into(),
            args: vec!["server.js".into()],
            env: HashMap::from([("KEY".into(), "value".into())]),
            state: ConnectionState::Connected,
            tools: vec![McpToolInfo {
                name: "tool1".into(),
                description: "A tool".into(),
                input_schema: json!({}),
            }],
            resources: vec![McpResourceInfo {
                uri: "file:///test".into(),
                name: "test".into(),
                description: Some("A resource".into()),
                mime_type: Some("text/plain".into()),
            }],
        };
        let json = serde_json::to_string(&server).unwrap();
        let deserialized: McpServerInfo = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized.name, "test");
        assert_eq!(deserialized.tools.len(), 1);
        assert_eq!(deserialized.resources.len(), 1);
    }

    #[test]
    fn test_connection_state_equality() {
        assert_eq!(ConnectionState::Connected, ConnectionState::Connected);
        assert_ne!(ConnectionState::Connected, ConnectionState::Disconnected);
        assert_eq!(
            ConnectionState::Reconnecting { attempt: 1 },
            ConnectionState::Reconnecting { attempt: 1 }
        );
    }
}
