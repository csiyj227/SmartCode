//! MCP 指令生成
//!
//! 生成 MCP 服务器的系统提示词片段，将可用工具和资源注入对话上下文。

/// 生成 MCP 服务器指令文本
///
/// 将所有已连接的 MCP 服务器的工具和资源信息格式化为系统提示词片段。
///
/// # 参数
/// - `servers`: MCP 服务器信息列表
///
/// # 返回
/// 格式化的指令文本，可直接插入系统提示词
pub fn generate_mcp_instructions(servers: &[super::types::McpServerInfo]) -> String {
    let connected: Vec<_> = servers
        .iter()
        .filter(|s| s.is_connected())
        .collect();

    if connected.is_empty() {
        return String::new();
    }

    let mut instructions = String::new();
    instructions.push_str("# MCP Servers\n\n");
    instructions.push_str("The following MCP servers are connected and provide additional tools:\n\n");

    for server in &connected {
        instructions.push_str(&format!("## {}\n\n", server.name));

        // 工具列表
        if !server.tools.is_empty() {
            instructions.push_str("### Available Tools\n\n");
            for tool in &server.tools {
                instructions.push_str(&format!(
                    "- **{}**: {}\n",
                    tool.name, tool.description
                ));
                // 如果有 input_schema，简要描述参数
                if let Some(props) = tool.input_schema.get("properties") {
                    if let Some(obj) = props.as_object() {
                        let param_names: Vec<&str> =
                            obj.keys().map(|k| k.as_str()).collect();
                        if !param_names.is_empty() {
                            instructions.push_str(&format!(
                                "  Parameters: {}\n",
                                param_names.join(", ")
                            ));
                        }
                    }
                }
            }
            instructions.push('\n');
        }

        // 资源列表
        if !server.resources.is_empty() {
            instructions.push_str("### Available Resources\n\n");
            for resource in &server.resources {
                instructions.push_str(&format!("- **{}**", resource.name));
                if let Some(ref desc) = resource.description {
                    instructions.push_str(&format!(": {}", desc));
                }
                if let Some(ref mime) = resource.mime_type {
                    instructions.push_str(&format!(" ({})", mime));
                }
                instructions.push('\n');
            }
            instructions.push('\n');
        }
    }

    instructions.push_str(
        "To use MCP tools, call them by their full name (e.g., `mcp__server_name__tool_name`).\n",
    );

    instructions
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::mcp::types::*;
    use serde_json::json;

    fn make_connected_server(name: &str) -> McpServerInfo {
        let mut server = McpServerInfo::new(name.into(), "cmd".into(), vec![]);
        server.state = ConnectionState::Connected;
        server
    }

    #[test]
    fn test_empty_servers() {
        let result = generate_mcp_instructions(&[]);
        assert!(result.is_empty());
    }

    #[test]
    fn test_no_connected_servers() {
        let server = McpServerInfo::new("offline".into(), "cmd".into(), vec![]);
        let result = generate_mcp_instructions(&[server]);
        assert!(result.is_empty());
    }

    #[test]
    fn test_connected_server_with_tools() {
        let mut server = make_connected_server("file-server");
        server.tools.push(McpToolInfo {
            name: "read_file".into(),
            description: "Read a file from disk".into(),
            input_schema: json!({"type": "object", "properties": {"path": {"type": "string"}}}),
        });
        server.tools.push(McpToolInfo {
            name: "write_file".into(),
            description: "Write content to a file".into(),
            input_schema: json!({"type": "object", "properties": {"path": {"type": "string"}, "content": {"type": "string"}}}),
        });

        let result = generate_mcp_instructions(&[server]);
        assert!(result.contains("# MCP Servers"));
        assert!(result.contains("file-server"));
        assert!(result.contains("read_file"));
        assert!(result.contains("write_file"));
        assert!(result.contains("path"));
    }

    #[test]
    fn test_connected_server_with_resources() {
        let mut server = make_connected_server("data-server");
        server.resources.push(McpResourceInfo {
            uri: "file:///data/config.json".into(),
            name: "config".into(),
            description: Some("Configuration file".into()),
            mime_type: Some("application/json".into()),
        });

        let result = generate_mcp_instructions(&[server]);
        assert!(result.contains("config"));
        assert!(result.contains("Configuration file"));
        assert!(result.contains("application/json"));
    }

    #[test]
    fn test_multiple_servers() {
        let s1 = make_connected_server("server-a");
        let s2 = make_connected_server("server-b");
        let result = generate_mcp_instructions(&[s1, s2]);
        assert!(result.contains("server-a"));
        assert!(result.contains("server-b"));
    }

    #[test]
    fn test_mcp_tool_usage_instruction() {
        let server = make_connected_server("test");
        let result = generate_mcp_instructions(&[server]);
        assert!(result.contains("mcp__server_name__tool_name"));
    }
}
