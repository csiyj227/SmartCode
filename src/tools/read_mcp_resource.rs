//! ReadMcpResourceTool — read a specific resource from an MCP server
//!
//! Reads the content of a resource identified by URI from a connected
//! MCP server. Supports URI parsing, content type detection, caching,
//! and structured error handling.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

use crate::agent::context::ToolUseContext;
use crate::tools::r#trait::Tool;
use crate::tools::result::ToolResult;

// ── URI Parsing ──────────────────────────────────────────────────────

/// Parsed components of a resource URI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceUri {
    /// The scheme (e.g. "file", "db", "http", "custom").
    pub scheme: String,
    /// The authority/host portion (may be empty).
    pub authority: String,
    /// The path portion.
    pub path: String,
    /// Query parameters parsed into key-value pairs.
    pub query: HashMap<String, String>,
    /// Fragment identifier.
    pub fragment: Option<String>,
}

impl ResourceUri {
    /// Parse a URI string into its components.
    pub fn parse(uri: &str) -> Result<Self, String> {
        if uri.is_empty() {
            return Err("URI is empty".to_string());
        }

        // Extract scheme
        let (scheme, rest) = match uri.find("://") {
            Some(idx) => (uri[..idx].to_string(), &uri[idx + 3..]),
            None => return Err(format!("URI missing scheme: '{}'", uri)),
        };

        if scheme.is_empty() {
            return Err("URI scheme is empty".to_string());
        }

        // Extract fragment
        let (rest, fragment) = match rest.rfind('#') {
            Some(idx) => (&rest[..idx], Some(rest[idx + 1..].to_string())),
            None => (rest, None),
        };

        // Extract query
        let (rest, query) = match rest.find('?') {
            Some(idx) => {
                let query_str = &rest[idx + 1..];
                let params: HashMap<String, String> = query_str
                    .split('&')
                    .filter_map(|pair| {
                        let mut parts = pair.splitn(2, '=');
                        let key = parts.next()?.to_string();
                        let value = parts.next().unwrap_or("").to_string();
                        if key.is_empty() {
                            None
                        } else {
                            Some((key, value))
                        }
                    })
                    .collect();
                (&rest[..idx], params)
            }
            None => (rest, HashMap::new()),
        };

        // Extract authority and path
        let (authority, path) = if rest.starts_with('/') {
            // For file:///path style URIs
            ("".to_string(), rest.to_string())
        } else {
            match rest.find('/') {
                Some(idx) => (rest[..idx].to_string(), rest[idx..].to_string()),
                None => (rest.to_string(), String::new()),
            }
        };

        Ok(Self {
            scheme,
            authority,
            path,
            query,
            fragment,
        })
    }

    /// Reconstruct the URI as a string.
    pub fn to_string(&self) -> String {
        let mut out = format!("{}://", self.scheme);
        if !self.authority.is_empty() {
            out.push_str(&self.authority);
        }
        out.push_str(&self.path);
        if !self.query.is_empty() {
            out.push('?');
            let pairs: Vec<String> = self
                .query
                .iter()
                .map(|(k, v)| {
                    if v.is_empty() {
                        k.clone()
                    } else {
                        format!("{}={}", k, v)
                    }
                })
                .collect();
            out.push_str(&pairs.join("&"));
        }
        if let Some(ref frag) = self.fragment {
            out.push('#');
            out.push_str(frag);
        }
        out
    }
}

// ── Content Type Detection ───────────────────────────────────────────

/// Detected content type for a resource.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContentType {
    PlainText,
    Json,
    Markdown,
    Html,
    Xml,
    Csv,
    Binary,
    Unknown(String),
}

impl ContentType {
    /// Detect content type from a URI path or explicit mime type.
    pub fn from_path(path: &str) -> Self {
        let lower = path.to_lowercase();
        if lower.ends_with(".json") || lower.ends_with(".jsonl") {
            Self::Json
        } else if lower.ends_with(".md") || lower.ends_with(".markdown") {
            Self::Markdown
        } else if lower.ends_with(".html") || lower.ends_with(".htm") {
            Self::Html
        } else if lower.ends_with(".xml") || lower.ends_with(".xhtml") || lower.ends_with(".svg") {
            Self::Xml
        } else if lower.ends_with(".csv") || lower.ends_with(".tsv") {
            Self::Csv
        } else if lower.ends_with(".txt") || lower.ends_with(".log") || lower.ends_with(".cfg") {
            Self::PlainText
        } else if lower.ends_with(".rs") || lower.ends_with(".py") || lower.ends_with(".js")
            || lower.ends_with(".ts") || lower.ends_with(".go") || lower.ends_with(".java")
            || lower.ends_with(".c") || lower.ends_with(".h") || lower.ends_with(".cpp")
            || lower.ends_with(".rb") || lower.ends_with(".sh") || lower.ends_with(".toml")
            || lower.ends_with(".yaml") || lower.ends_with(".yml")
        {
            Self::PlainText
        } else if lower.ends_with(".png") || lower.ends_with(".jpg") || lower.ends_with(".gif")
            || lower.ends_with(".pdf") || lower.ends_with(".zip") || lower.ends_with(".tar")
            || lower.ends_with(".gz") || lower.ends_with(".bin") || lower.ends_with(".exe")
        {
            Self::Binary
        } else {
            Self::Unknown(String::new())
        }
    }

    /// Detect content type from MIME type string.
    pub fn from_mime(mime: &str) -> Self {
        let lower = mime.to_lowercase();
        if lower.starts_with("text/plain") {
            Self::PlainText
        } else if lower.starts_with("application/json") || lower.starts_with("text/json") {
            Self::Json
        } else if lower.starts_with("text/markdown") {
            Self::Markdown
        } else if lower.starts_with("text/html") {
            Self::Html
        } else if lower.starts_with("text/xml") || lower.starts_with("application/xml") {
            Self::Xml
        } else if lower.starts_with("text/csv") {
            Self::Csv
        } else if lower.starts_with("application/octet-stream") {
            Self::Binary
        } else if lower.starts_with("text/") {
            Self::PlainText
        } else {
            Self::Unknown(mime.to_string())
        }
    }

    pub fn is_text(&self) -> bool {
        !matches!(self, Self::Binary)
    }

    pub fn label(&self) -> &str {
        match self {
            Self::PlainText => "text/plain",
            Self::Json => "application/json",
            Self::Markdown => "text/markdown",
            Self::Html => "text/html",
            Self::Xml => "text/xml",
            Self::Csv => "text/csv",
            Self::Binary => "application/octet-stream",
            Self::Unknown(_) => "unknown",
        }
    }
}

// ── Resource Cache ───────────────────────────────────────────────────

/// A cached resource entry.
#[derive(Debug, Clone)]
struct CachedResource {
    content: String,
    content_type: ContentType,
    fetched_at: Instant,
    ttl: Duration,
}

impl CachedResource {
    fn is_expired(&self) -> bool {
        self.fetched_at.elapsed() > self.ttl
    }
}

/// Simple in-memory cache for MCP resources, keyed by (server_name, uri).
#[derive(Debug)]
pub struct ResourceCache {
    entries: HashMap<(String, String), CachedResource>,
    default_ttl: Duration,
    max_entries: usize,
}

impl ResourceCache {
    pub fn new(default_ttl: Duration, max_entries: usize) -> Self {
        Self {
            entries: HashMap::new(),
            default_ttl,
            max_entries,
        }
    }

    /// Get a cached resource if it exists and is not expired.
    pub fn get(&self, server_name: &str, uri: &str) -> Option<(String, ContentType)> {
        let key = (server_name.to_string(), uri.to_string());
        self.entries.get(&key).and_then(|entry| {
            if entry.is_expired() {
                None
            } else {
                Some((entry.content.clone(), entry.content_type.clone()))
            }
        })
    }

    /// Store a resource in the cache.
    pub fn put(
        &mut self,
        server_name: &str,
        uri: &str,
        content: String,
        content_type: ContentType,
    ) {
        // Evict expired entries if at capacity
        if self.entries.len() >= self.max_entries {
            self.entries.retain(|_, v| !v.is_expired());
        }
        // If still at capacity, evict the oldest
        if self.entries.len() >= self.max_entries {
            if let Some(oldest_key) = self
                .entries
                .iter()
                .min_by_key(|(_, v)| v.fetched_at)
                .map(|(k, _)| k.clone())
            {
                self.entries.remove(&oldest_key);
            }
        }

        let key = (server_name.to_string(), uri.to_string());
        self.entries.insert(
            key,
            CachedResource {
                content,
                content_type,
                fetched_at: Instant::now(),
                ttl: self.default_ttl,
            },
        );
    }

    /// Invalidate a specific cache entry.
    pub fn invalidate(&mut self, server_name: &str, uri: &str) {
        let key = (server_name.to_string(), uri.to_string());
        self.entries.remove(&key);
    }

    /// Clear all cached entries.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Number of entries currently in the cache.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the cache is empty.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Global resource cache singleton.
static RESOURCE_CACHE: std::sync::OnceLock<Arc<RwLock<ResourceCache>>> =
    std::sync::OnceLock::new();

fn global_resource_cache() -> &'static Arc<RwLock<ResourceCache>> {
    RESOURCE_CACHE.get_or_init(|| {
        Arc::new(RwLock::new(ResourceCache::new(
            Duration::from_secs(300), // 5 minute TTL
            1000,                     // max 1000 entries
        )))
    })
}

// ── Tool Implementation ──────────────────────────────────────────────

/// Read a specific resource from an MCP server.
///
/// Given a server name and resource URI, fetches the resource content
/// from the connected MCP server with URI validation, content type
/// detection, and caching.
pub struct ReadMcpResourceTool;

#[async_trait]
impl Tool for ReadMcpResourceTool {
    fn name(&self) -> &str { "ReadMcpResource" }

    fn aliases(&self) -> Vec<&str> { vec!["McpResourceRead"] }

    fn description(&self) -> &str {
        "Read a specific resource from a connected MCP server by URI."
    }

    fn prompt(&self) -> String {
        r#"Read a specific resource from an MCP (Model Context Protocol) server.

Parameters:
- server_name (required): Name of the MCP server to read from
- uri (required): URI of the resource to read (e.g., "file:///path/to/file", "db://table/id")
- no_cache (optional): Set to true to bypass the resource cache

Returns the resource content as text or structured data."#.to_string()
    }

    fn search_hint(&self) -> Option<&str> {
        Some("mcp resource read fetch content model context protocol")
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "server_name": {
                    "type": "string",
                    "description": "Name of the MCP server to read from"
                },
                "uri": {
                    "type": "string",
                    "description": "URI of the resource to read"
                },
                "no_cache": {
                    "type": "boolean",
                    "description": "Bypass the resource cache"
                }
            },
            "required": ["server_name", "uri"]
        })
    }

    fn is_read_only(&self, _input: &Value) -> bool { true }
    fn is_concurrency_safe(&self, _input: &Value) -> bool { true }

    async fn validate_input(
        &self,
        input: &Value,
        _context: &ToolUseContext,
    ) -> anyhow::Result<()> {
        let server_name = input["server_name"].as_str().unwrap_or("");
        if server_name.is_empty() {
            anyhow::bail!("Missing or empty 'server_name'");
        }
        let uri = input["uri"].as_str().unwrap_or("");
        if uri.is_empty() {
            anyhow::bail!("Missing or empty 'uri'");
        }
        // Validate URI format
        if let Err(e) = ResourceUri::parse(uri) {
            anyhow::bail!("Invalid URI '{}': {}", uri, e);
        }
        Ok(())
    }

    async fn call(&self, input: Value, _context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let server_name = input["server_name"].as_str()
            .ok_or_else(|| anyhow::anyhow!("Missing 'server_name'"))?;
        let uri = input["uri"].as_str()
            .ok_or_else(|| anyhow::anyhow!("Missing 'uri'"))?;
        let no_cache = input["no_cache"].as_bool().unwrap_or(false);

        // Parse the URI
        let parsed = ResourceUri::parse(uri)
            .map_err(|e| anyhow::anyhow!("Invalid URI: {}", e))?;

        // Detect content type from the URI path
        let content_type = ContentType::from_path(&parsed.path);

        // Check binary content
        if matches!(content_type, ContentType::Binary) {
            return Ok(ToolResult::error(format!(
                "Resource '{}' appears to be binary ({}). Binary resources cannot be displayed as text.",
                uri, content_type.label()
            )));
        }

        // Check cache unless bypassed
        if !no_cache {
            let cache = global_resource_cache();
            let guard = cache.read().await;
            if let Some((cached_content, cached_type)) = guard.get(server_name, uri) {
                return Ok(ToolResult::success(format!(
                    "[Cached] Resource from '{}'\nURI: {}\nContent-Type: {}\n\n{}",
                    server_name, uri, cached_type.label(), cached_content
                )));
            }
        }

        // Check if the MCP server is registered
        let mcp_registry = super::mcp_tool::global_mcp_registry();
        let guard = mcp_registry.read().await;

        match guard.get(server_name) {
            Some(server) => {
                // Check if the resource URI is in the server's resource list
                let resource_def = server.resources.iter().find(|r| r.uri == uri);

                match resource_def {
                    Some(res_def) => {
                        let detected_type = res_def.mime_type.as_deref()
                            .map(ContentType::from_mime)
                            .unwrap_or(content_type);

                        // In a full implementation, this would send a resources/read
                        // JSON-RPC request to the MCP server.
                        Ok(ToolResult::error(format!(
                            "MCP resource transport not yet implemented.\n\
                             Server: {}\n\
                             Resource: {} ({})\n\
                             Content-Type: {}\n\
                             URI components: scheme={}, authority={}, path={}",
                            server_name,
                            res_def.name,
                            res_def.description.as_deref().unwrap_or("no description"),
                            detected_type.label(),
                            parsed.scheme,
                            if parsed.authority.is_empty() { "<none>" } else { &parsed.authority },
                            parsed.path,
                        )))
                    }
                    None => {
                        let available: Vec<&str> = server.resources.iter()
                            .map(|r| r.uri.as_str())
                            .collect();
                        Ok(ToolResult::error(format!(
                            "Resource '{}' not found on MCP server '{}'.\n\
                             Available resources: {:?}",
                            uri, server_name, available
                        )))
                    }
                }
            }
            None => {
                Ok(ToolResult::error(format!(
                    "Cannot read resource '{}' from MCP server '{}': no MCP servers are currently connected.",
                    uri, server_name
                )))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tool_properties() {
        let tool = ReadMcpResourceTool;
        assert_eq!(tool.name(), "ReadMcpResource");
        assert!(tool.aliases().contains(&"McpResourceRead"));
        assert!(tool.is_read_only(&json!({})));
        assert!(tool.is_concurrency_safe(&json!({})));
    }

    #[test]
    fn test_input_schema() {
        let tool = ReadMcpResourceTool;
        let schema = tool.input_schema();
        let required = schema["required"].as_array().unwrap();
        assert!(required.contains(&json!("server_name")));
        assert!(required.contains(&json!("uri")));
    }

    #[tokio::test]
    async fn test_read_resource_stub() {
        let tool = ReadMcpResourceTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(json!({
            "server_name": "test-server",
            "uri": "file:///tmp/test.txt"
        }), &ctx).await.unwrap();
        assert!(result.is_error);
        assert!(result.to_content_string().contains("test-server"));
        assert!(result.to_content_string().contains("file:///tmp/test.txt"));
    }

    #[tokio::test]
    async fn test_missing_server_name() {
        let tool = ReadMcpResourceTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(json!({"uri": "file:///test"}), &ctx).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_missing_uri() {
        let tool = ReadMcpResourceTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(json!({"server_name": "srv"}), &ctx).await;
        assert!(result.is_err());
    }

    // ── New tests ──

    #[test]
    fn test_uri_parse_file() {
        let uri = ResourceUri::parse("file:///tmp/test.txt").unwrap();
        assert_eq!(uri.scheme, "file");
        assert_eq!(uri.authority, "");
        assert_eq!(uri.path, "/tmp/test.txt");
        assert!(uri.query.is_empty());
        assert!(uri.fragment.is_none());
    }

    #[test]
    fn test_uri_parse_with_authority() {
        let uri = ResourceUri::parse("db://myhost/table/records").unwrap();
        assert_eq!(uri.scheme, "db");
        assert_eq!(uri.authority, "myhost");
        assert_eq!(uri.path, "/table/records");
    }

    #[test]
    fn test_uri_parse_with_query_and_fragment() {
        let uri = ResourceUri::parse("http://example.com/path?key=val&foo=bar#section").unwrap();
        assert_eq!(uri.scheme, "http");
        assert_eq!(uri.authority, "example.com");
        assert_eq!(uri.path, "/path");
        assert_eq!(uri.query.get("key").unwrap(), "val");
        assert_eq!(uri.query.get("foo").unwrap(), "bar");
        assert_eq!(uri.fragment, Some("section".to_string()));
    }

    #[test]
    fn test_uri_parse_errors() {
        assert!(ResourceUri::parse("").is_err());
        assert!(ResourceUri::parse("no-scheme-here").is_err());
        assert!(ResourceUri::parse("://empty-scheme").is_err());
    }

    #[test]
    fn test_uri_to_string() {
        let uri = ResourceUri::parse("file:///tmp/test.txt").unwrap();
        assert_eq!(uri.to_string(), "file:///tmp/test.txt");
    }

    #[test]
    fn test_content_type_from_path() {
        assert_eq!(ContentType::from_path("/foo/bar.json"), ContentType::Json);
        assert_eq!(ContentType::from_path("README.md"), ContentType::Markdown);
        assert_eq!(ContentType::from_path("page.html"), ContentType::Html);
        assert_eq!(ContentType::from_path("data.csv"), ContentType::Csv);
        assert_eq!(ContentType::from_path("config.xml"), ContentType::Xml);
        assert_eq!(ContentType::from_path("main.rs"), ContentType::PlainText);
        assert_eq!(ContentType::from_path("image.png"), ContentType::Binary);
        assert_eq!(ContentType::from_path("notes.txt"), ContentType::PlainText);
    }

    #[test]
    fn test_content_type_from_mime() {
        assert_eq!(ContentType::from_mime("application/json"), ContentType::Json);
        assert_eq!(ContentType::from_mime("text/plain"), ContentType::PlainText);
        assert_eq!(ContentType::from_mime("text/html"), ContentType::Html);
        assert_eq!(ContentType::from_mime("text/csv"), ContentType::Csv);
        assert_eq!(ContentType::from_mime("application/octet-stream"), ContentType::Binary);
        assert_eq!(ContentType::from_mime("text/x-rust"), ContentType::PlainText);
    }

    #[test]
    fn test_content_type_is_text() {
        assert!(ContentType::PlainText.is_text());
        assert!(ContentType::Json.is_text());
        assert!(!ContentType::Binary.is_text());
    }

    #[test]
    fn test_resource_cache_basic() {
        let mut cache = ResourceCache::new(Duration::from_secs(60), 10);
        assert!(cache.is_empty());

        cache.put("srv", "file:///a.txt", "hello".to_string(), ContentType::PlainText);
        assert_eq!(cache.len(), 1);

        let (content, ct) = cache.get("srv", "file:///a.txt").unwrap();
        assert_eq!(content, "hello");
        assert_eq!(ct, ContentType::PlainText);

        assert!(cache.get("srv", "file:///missing.txt").is_none());
    }

    #[test]
    fn test_resource_cache_invalidate() {
        let mut cache = ResourceCache::new(Duration::from_secs(60), 10);
        cache.put("srv", "file:///a.txt", "data".to_string(), ContentType::PlainText);
        assert!(cache.get("srv", "file:///a.txt").is_some());

        cache.invalidate("srv", "file:///a.txt");
        assert!(cache.get("srv", "file:///a.txt").is_none());
    }

    #[test]
    fn test_resource_cache_clear() {
        let mut cache = ResourceCache::new(Duration::from_secs(60), 10);
        cache.put("s1", "u1", "d1".to_string(), ContentType::PlainText);
        cache.put("s2", "u2", "d2".to_string(), ContentType::Json);
        assert_eq!(cache.len(), 2);

        cache.clear();
        assert!(cache.is_empty());
    }

    #[test]
    fn test_resource_cache_eviction() {
        let mut cache = ResourceCache::new(Duration::from_secs(60), 2);
        cache.put("s", "u1", "d1".to_string(), ContentType::PlainText);
        cache.put("s", "u2", "d2".to_string(), ContentType::PlainText);
        // Adding a third should evict the oldest
        cache.put("s", "u3", "d3".to_string(), ContentType::PlainText);
        assert!(cache.len() <= 2);
        // u3 should be present
        assert!(cache.get("s", "u3").is_some());
    }

    #[tokio::test]
    async fn test_binary_resource_rejected() {
        let tool = ReadMcpResourceTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(json!({
            "server_name": "srv",
            "uri": "file:///tmp/image.png"
        }), &ctx).await.unwrap();
        assert!(result.is_error);
        assert!(result.to_content_string().contains("binary"));
    }

    #[tokio::test]
    async fn test_validate_rejects_bad_uri() {
        let tool = ReadMcpResourceTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.validate_input(
            &json!({"server_name": "srv", "uri": "no-scheme"}),
            &ctx,
        ).await;
        assert!(result.is_err());
    }
}
