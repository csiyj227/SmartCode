//! ListMcpResourcesTool — list resources from MCP servers
//!
//! Lists available resources exposed by connected MCP (Model Context Protocol)
//! servers. Supports filtering by server name, resource type, and URI pattern.

use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::HashMap;

use crate::agent::context::ToolUseContext;
use crate::tools::mcp_tool::{self, McpResourceDef, McpServerEntry};
use crate::tools::r#trait::Tool;
use crate::tools::result::ToolResult;

// ── Resource Filtering ───────────────────────────────────────────────

/// Filter criteria for resource listing.
#[derive(Debug, Clone, Default)]
pub struct ResourceFilter {
    /// Filter to a specific server.
    pub server_name: Option<String>,
    /// Filter by URI scheme (e.g. "file", "db").
    pub scheme: Option<String>,
    /// Filter by mime type prefix (e.g. "text/", "application/json").
    pub mime_type: Option<String>,
    /// Filter by URI substring match.
    pub uri_pattern: Option<String>,
}

impl ResourceFilter {
    /// Check if a resource matches this filter.
    pub fn matches(&self, resource: &McpResourceDef) -> bool {
        if let Some(ref scheme) = self.scheme {
            let uri_lower = resource.uri.to_lowercase();
            let expected = format!("{}://", scheme.to_lowercase());
            if !uri_lower.starts_with(&expected) {
                return false;
            }
        }

        if let Some(ref mime) = self.mime_type {
            match &resource.mime_type {
                Some(rt) => {
                    if !rt.to_lowercase().starts_with(&mime.to_lowercase()) {
                        return false;
                    }
                }
                None => return false,
            }
        }

        if let Some(ref pattern) = self.uri_pattern {
            let pattern_lower = pattern.to_lowercase();
            if !resource.uri.to_lowercase().contains(&pattern_lower) {
                return false;
            }
        }

        true
    }

    /// Parse filter from tool input.
    pub fn from_input(input: &Value) -> Self {
        Self {
            server_name: input["server_name"].as_str().map(String::from),
            scheme: input["scheme"].as_str().map(String::from),
            mime_type: input["mime_type"].as_str().map(String::from),
            uri_pattern: input["uri_pattern"].as_str().map(String::from),
        }
    }

    /// Whether any filter criteria are set.
    pub fn has_criteria(&self) -> bool {
        self.server_name.is_some()
            || self.scheme.is_some()
            || self.mime_type.is_some()
            || self.uri_pattern.is_some()
    }
}

// ── Resource Discovery ───────────────────────────────────────────────

/// A discovered resource with its server context.
#[derive(Debug, Clone)]
pub struct DiscoveredResource {
    pub server_name: String,
    pub server_endpoint: String,
    pub resource: McpResourceDef,
}

/// Discover resources from all registered MCP servers, optionally filtered.
pub async fn discover_resources(filter: &ResourceFilter) -> Vec<DiscoveredResource> {
    let servers = collect_matching_servers(filter).await;
    let mut results = Vec::new();

    for server in &servers {
        for resource in &server.resources {
            if filter.matches(resource) {
                results.push(DiscoveredResource {
                    server_name: server.name.clone(),
                    server_endpoint: server.endpoint.clone(),
                    resource: resource.clone(),
                });
            }
        }
    }

    results
}

/// Collect servers matching the filter criteria.
async fn collect_matching_servers(filter: &ResourceFilter) -> Vec<McpServerEntry> {
    match &filter.server_name {
        Some(name) => {
            match mcp_tool::get_mcp_server(name).await {
                Some(server) => vec![server],
                None => vec![],
            }
        }
        None => {
            let names = mcp_tool::list_mcp_servers().await;
            let mut servers = Vec::new();
            for name in &names {
                if let Some(server) = mcp_tool::get_mcp_server(name).await {
                    servers.push(server);
                }
            }
            servers
        }
    }
}

// ── Output Formatting ────────────────────────────────────────────────

/// Format discovered resources into a human-readable string.
pub fn format_resources(resources: &[DiscoveredResource]) -> String {
    if resources.is_empty() {
        return "No resources found.".to_string();
    }

    // Group by server
    let mut by_server: HashMap<&str, Vec<&DiscoveredResource>> = HashMap::new();
    for res in resources {
        by_server
            .entry(&res.server_name)
            .or_default()
            .push(res);
    }

    let mut out = format!("Found {} resource(s):\n\n", resources.len());

    let mut server_names: Vec<&&str> = by_server.keys().collect();
    server_names.sort();

    for server_name in server_names {
        let server_resources = &by_server[server_name];
        out.push_str(&format!(
            "Server '{}' ({}):\n",
            server_name,
            server_resources
                .first()
                .map(|r| r.server_endpoint.as_str())
                .unwrap_or("unknown")
        ));

        for res in server_resources {
            out.push_str(&format!("  - {}\n", res.resource.uri));
            out.push_str(&format!("    Name: {}\n", res.resource.name));
            if let Some(ref desc) = res.resource.description {
                out.push_str(&format!("    Description: {}\n", desc));
            }
            if let Some(ref mime) = res.resource.mime_type {
                out.push_str(&format!("    Type: {}\n", mime));
            }
        }
        out.push('\n');
    }

    out
}

/// Format resources as a JSON array for structured output.
pub fn format_resources_json(resources: &[DiscoveredResource]) -> Value {
    let items: Vec<Value> = resources
        .iter()
        .map(|r| {
            json!({
                "server_name": r.server_name,
                "uri": r.resource.uri,
                "name": r.resource.name,
                "description": r.resource.description,
                "mime_type": r.resource.mime_type,
            })
        })
        .collect();
    json!(items)
}

// ── Tool Implementation ──────────────────────────────────────────────

/// List resources available from MCP servers.
///
/// When MCP server connections are established, this tool enumerates
/// the resources each server exposes (files, database tables, APIs, etc.).
pub struct ListMcpResourcesTool;

#[async_trait]
impl Tool for ListMcpResourcesTool {
    fn name(&self) -> &str { "ListMcpResources" }

    fn aliases(&self) -> Vec<&str> { vec!["McpResources"] }

    fn description(&self) -> &str {
        "List resources available from connected MCP (Model Context Protocol) servers."
    }

    fn prompt(&self) -> String {
        r#"List resources available from MCP servers.

Parameters:
- server_name (optional): Filter resources to a specific MCP server. If omitted, lists resources from all connected servers.
- scheme (optional): Filter by URI scheme (e.g. "file", "db", "http").
- mime_type (optional): Filter by MIME type prefix (e.g. "text/", "application/json").
- uri_pattern (optional): Filter by URI substring match.

Returns a list of resources with their URIs and descriptions."#.to_string()
    }

    fn search_hint(&self) -> Option<&str> {
        Some("mcp resources list model context protocol server")
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "server_name": {
                    "type": "string",
                    "description": "Optional MCP server name to filter resources"
                },
                "scheme": {
                    "type": "string",
                    "description": "Filter by URI scheme (e.g. 'file', 'db')"
                },
                "mime_type": {
                    "type": "string",
                    "description": "Filter by MIME type prefix"
                },
                "uri_pattern": {
                    "type": "string",
                    "description": "Filter by URI substring match"
                }
            },
            "required": []
        })
    }

    fn is_read_only(&self, _input: &Value) -> bool { true }
    fn is_concurrency_safe(&self, _input: &Value) -> bool { true }

    async fn call(&self, input: Value, _context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let filter = ResourceFilter::from_input(&input);

        // Check if the specific server exists (if requested)
        if let Some(ref name) = filter.server_name {
            let server = mcp_tool::get_mcp_server(name).await;
            if server.is_none() {
                let available = mcp_tool::list_mcp_servers().await;
                if available.is_empty() {
                    return Ok(ToolResult::success(format!(
                        "No MCP server '{}' is currently connected. No MCP servers are registered.",
                        name
                    )));
                } else {
                    return Ok(ToolResult::success(format!(
                        "No MCP server '{}' is currently connected. Available servers: {:?}",
                        name, available
                    )));
                }
            }
        }

        let resources = discover_resources(&filter).await;

        if resources.is_empty() {
            let servers = mcp_tool::list_mcp_servers().await;
            if servers.is_empty() {
                return Ok(ToolResult::success(
                    "No MCP servers are currently connected. No resources available.".to_string()
                ));
            }
            let msg = if filter.has_criteria() {
                "No resources match the specified filter criteria.".to_string()
            } else {
                format!(
                    "Connected servers ({}) expose no resources.",
                    servers.join(", ")
                )
            };
            return Ok(ToolResult::success(msg));
        }

        Ok(ToolResult::success(format_resources(&resources)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::mcp_tool::{McpResourceDef, McpServerEntry, McpServerToolDef};
    use std::time::Duration;

    fn sample_resource(uri: &str, name: &str, mime: Option<&str>) -> McpResourceDef {
        McpResourceDef {
            uri: uri.to_string(),
            name: name.to_string(),
            description: Some(format!("Description of {}", name)),
            mime_type: mime.map(String::from),
        }
    }

    #[test]
    fn test_tool_properties() {
        let tool = ListMcpResourcesTool;
        assert_eq!(tool.name(), "ListMcpResources");
        assert!(tool.aliases().contains(&"McpResources"));
        assert!(tool.is_read_only(&json!({})));
        assert!(tool.is_concurrency_safe(&json!({})));
    }

    #[test]
    fn test_input_schema() {
        let tool = ListMcpResourcesTool;
        let schema = tool.input_schema();
        assert_eq!(schema["type"], "object");
        assert!(schema["properties"]["server_name"].is_object());
    }

    #[tokio::test]
    async fn test_list_all_servers() {
        let tool = ListMcpResourcesTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(json!({}), &ctx).await.unwrap();
        assert!(!result.is_error);
    }

    #[tokio::test]
    async fn test_list_specific_server() {
        let tool = ListMcpResourcesTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(json!({"server_name": "my-server"}), &ctx).await.unwrap();
        assert!(!result.is_error);
        assert!(result.to_content_string().contains("my-server"));
    }

    #[tokio::test]
    async fn test_no_params() {
        let tool = ListMcpResourcesTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(json!({}), &ctx).await.unwrap();
        assert!(!result.is_error);
    }

    // ── New tests ──

    #[test]
    fn test_resource_filter_no_criteria() {
        let filter = ResourceFilter::default();
        assert!(!filter.has_criteria());
        let res = sample_resource("file:///a.txt", "a", Some("text/plain"));
        assert!(filter.matches(&res));
    }

    #[test]
    fn test_resource_filter_by_scheme() {
        let filter = ResourceFilter {
            scheme: Some("file".to_string()),
            ..Default::default()
        };
        let res1 = sample_resource("file:///a.txt", "a", None);
        let res2 = sample_resource("db://host/table", "b", None);
        assert!(filter.matches(&res1));
        assert!(!filter.matches(&res2));
    }

    #[test]
    fn test_resource_filter_by_mime_type() {
        let filter = ResourceFilter {
            mime_type: Some("text/".to_string()),
            ..Default::default()
        };
        let res1 = sample_resource("file:///a.txt", "a", Some("text/plain"));
        let res2 = sample_resource("file:///b.json", "b", Some("application/json"));
        let res3 = sample_resource("file:///c", "c", None);
        assert!(filter.matches(&res1));
        assert!(!filter.matches(&res2));
        assert!(!filter.matches(&res3)); // no mime type = no match
    }

    #[test]
    fn test_resource_filter_by_uri_pattern() {
        let filter = ResourceFilter {
            uri_pattern: Some("table".to_string()),
            ..Default::default()
        };
        let res1 = sample_resource("db://host/table/users", "users", None);
        let res2 = sample_resource("file:///data.csv", "data", None);
        assert!(filter.matches(&res1));
        assert!(!filter.matches(&res2));
    }

    #[test]
    fn test_resource_filter_combined() {
        let filter = ResourceFilter {
            scheme: Some("file".to_string()),
            uri_pattern: Some(".txt".to_string()),
            ..Default::default()
        };
        let res1 = sample_resource("file:///a.txt", "a", None);
        let res2 = sample_resource("file:///b.json", "b", None);
        let res3 = sample_resource("db:///c.txt", "c", None);
        assert!(filter.matches(&res1));
        assert!(!filter.matches(&res2));
        assert!(!filter.matches(&res3));
    }

    #[test]
    fn test_resource_filter_from_input() {
        let input = json!({
            "server_name": "srv1",
            "scheme": "file",
            "mime_type": "text/"
        });
        let filter = ResourceFilter::from_input(&input);
        assert_eq!(filter.server_name, Some("srv1".to_string()));
        assert_eq!(filter.scheme, Some("file".to_string()));
        assert_eq!(filter.mime_type, Some("text/".to_string()));
        assert!(filter.has_criteria());
    }

    #[test]
    fn test_format_resources_empty() {
        let output = format_resources(&[]);
        assert_eq!(output, "No resources found.");
    }

    #[test]
    fn test_format_resources_with_items() {
        let resources = vec![
            DiscoveredResource {
                server_name: "srv1".to_string(),
                server_endpoint: "http://localhost:8080".to_string(),
                resource: sample_resource("file:///data.txt", "data", Some("text/plain")),
            },
        ];
        let output = format_resources(&resources);
        assert!(output.contains("1 resource(s)"));
        assert!(output.contains("srv1"));
        assert!(output.contains("file:///data.txt"));
        assert!(output.contains("text/plain"));
    }

    #[test]
    fn test_format_resources_json() {
        let resources = vec![
            DiscoveredResource {
                server_name: "srv1".to_string(),
                server_endpoint: "http://localhost".to_string(),
                resource: sample_resource("file:///a.txt", "a", Some("text/plain")),
            },
        ];
        let json_val = format_resources_json(&resources);
        let arr = json_val.as_array().unwrap();
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0]["server_name"], "srv1");
        assert_eq!(arr[0]["uri"], "file:///a.txt");
    }

    #[tokio::test]
    async fn test_discover_resources_with_registered_server() {
        use crate::tools::mcp_tool::register_mcp_server;

        let entry = McpServerEntry {
            name: "res-test-srv".to_string(),
            endpoint: "http://localhost".to_string(),
            tools: vec![],
            resources: vec![
                sample_resource("file:///docs/readme.md", "readme", Some("text/markdown")),
                sample_resource("db://local/users", "users", Some("application/json")),
            ],
            timeout: Duration::from_secs(30),
        };
        register_mcp_server(entry).await;

        // Discover all from this server
        let filter = ResourceFilter {
            server_name: Some("res-test-srv".to_string()),
            ..Default::default()
        };
        let results = discover_resources(&filter).await;
        assert_eq!(results.len(), 2);

        // Filter by scheme
        let filter = ResourceFilter {
            server_name: Some("res-test-srv".to_string()),
            scheme: Some("db".to_string()),
            ..Default::default()
        };
        let results = discover_resources(&filter).await;
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].resource.name, "users");
    }
}
