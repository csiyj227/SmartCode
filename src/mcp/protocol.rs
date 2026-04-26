use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::atomic::{AtomicU64, Ordering};

// ─── ID Generator ───

/// Global atomic counter for generating unique JSON-RPC request IDs.
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn next_request_id() -> u64 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

// ─── JSON-RPC Structures ───

/// A JSON-RPC 2.0 request message.
#[derive(Debug, Clone, Serialize)]
pub struct McpRequest {
    /// Protocol version, always "2.0".
    pub jsonrpc: String,
    /// Unique request identifier.
    pub id: u64,
    /// Method name to invoke.
    pub method: String,
    /// Optional parameters for the method.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

/// A JSON-RPC 2.0 response message.
#[derive(Debug, Clone, Deserialize)]
pub struct McpResponse {
    /// Protocol version.
    pub jsonrpc: String,
    /// Request ID this response corresponds to (absent for notifications).
    pub id: Option<u64>,
    /// Successful result payload.
    pub result: Option<Value>,
    /// Error payload.
    pub error: Option<McpError>,
}

impl McpResponse {
    /// Whether this response represents an error.
    pub fn is_error(&self) -> bool {
        self.error.is_some()
    }
}

/// A JSON-RPC 2.0 error object.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct McpError {
    /// Numeric error code.
    pub code: i32,
    /// Human-readable error message.
    pub message: String,
    /// Optional structured error data.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl std::fmt::Display for McpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "MCP error {}: {}", self.code, self.message)
    }
}

/// A JSON-RPC 2.0 notification (no `id`, no response expected).
#[derive(Debug, Clone, Serialize)]
pub struct McpNotification {
    /// Protocol version.
    pub jsonrpc: String,
    /// Notification method.
    pub method: String,
    /// Optional parameters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

// ─── MCP Method Constants ───

/// Well-known MCP method names.
pub struct McpMethod;

impl McpMethod {
    pub const INITIALIZE: &'static str = "initialize";
    pub const LIST_TOOLS: &'static str = "tools/list";
    pub const CALL_TOOL: &'static str = "tools/call";
    pub const LIST_RESOURCES: &'static str = "resources/list";
    pub const READ_RESOURCE: &'static str = "resources/read";
    pub const LIST_PROMPTS: &'static str = "prompts/list";
    pub const GET_PROMPT: &'static str = "prompts/get";
    pub const SUBSCRIBE: &'static str = "resources/subscribe";
    pub const UNSUBSCRIBE: &'static str = "resources/unsubscribe";
    pub const COMPLETE: &'static str = "completion/complete";
    pub const SET_LEVEL: &'static str = "logging/setLevel";
}

// ─── Builder Functions ───

/// Build a generic JSON-RPC request.
pub fn build_request(method: &str, params: Option<Value>) -> McpRequest {
    McpRequest {
        jsonrpc: "2.0".to_string(),
        id: next_request_id(),
        method: method.to_string(),
        params,
    }
}

/// Build a JSON-RPC notification (no id, no response expected).
pub fn build_notification(method: &str, params: Option<Value>) -> McpNotification {
    McpNotification {
        jsonrpc: "2.0".to_string(),
        method: method.to_string(),
        params,
    }
}

/// Parse a raw JSON value into an `McpResponse`.
pub fn parse_response(value: &Value) -> Result<McpResponse, String> {
    serde_json::from_value::<McpResponse>(value.clone())
        .map_err(|e| format!("failed to parse MCP response: {}", e))
}

// ─── Convenience Builders ───

/// Build an `initialize` request.
pub fn initialize_request(client_name: &str, version: &str, capabilities: &[&str]) -> McpRequest {
    let mut caps = serde_json::Map::new();
    for cap in capabilities {
        caps.insert(cap.to_string(), Value::Object(serde_json::Map::new()));
    }

    let params = serde_json::json!({
        "protocolVersion": "2024-11-05",
        "capabilities": caps,
        "clientInfo": {
            "name": client_name,
            "version": version,
        }
    });

    build_request(McpMethod::INITIALIZE, Some(params))
}

/// Build a `tools/list` request.
pub fn list_tools_request() -> McpRequest {
    build_request(McpMethod::LIST_TOOLS, Some(serde_json::json!({})))
}

/// Build a `tools/call` request.
pub fn call_tool_request(name: &str, args: &Value) -> McpRequest {
    let params = serde_json::json!({
        "name": name,
        "arguments": args,
    });
    build_request(McpMethod::CALL_TOOL, Some(params))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_build_request_structure() {
        let req = build_request("test/method", Some(json!({"key": "value"})));
        assert_eq!(req.jsonrpc, "2.0");
        assert_eq!(req.method, "test/method");
        assert!(req.id > 0);
        assert!(req.params.is_some());
    }

    #[test]
    fn test_build_request_serializes() {
        let req = build_request("tools/list", Some(json!({})));
        let json = serde_json::to_value(&req).unwrap();
        assert_eq!(json["jsonrpc"], "2.0");
        assert_eq!(json["method"], "tools/list");
        assert!(json["id"].as_u64().is_some());
    }

    #[test]
    fn test_build_notification_no_id() {
        let notif = build_notification("notifications/initialized", None);
        assert_eq!(notif.jsonrpc, "2.0");
        assert_eq!(notif.method, "notifications/initialized");
        let json = serde_json::to_value(&notif).unwrap();
        assert!(json.get("id").is_none());
    }

    #[test]
    fn test_parse_response_success() {
        let raw = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": {"tools": []}
        });
        let resp = parse_response(&raw).unwrap();
        assert_eq!(resp.id, Some(1));
        assert!(resp.result.is_some());
        assert!(!resp.is_error());
    }

    #[test]
    fn test_parse_response_error() {
        let raw = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "error": {"code": -32601, "message": "Method not found"}
        });
        let resp = parse_response(&raw).unwrap();
        assert!(resp.is_error());
        let err = resp.error.unwrap();
        assert_eq!(err.code, -32601);
        assert_eq!(err.message, "Method not found");
    }

    #[test]
    fn test_initialize_request() {
        let req = initialize_request("SmartCode", "0.1.0", &["roots"]);
        assert_eq!(req.method, "initialize");
        let params = req.params.unwrap();
        assert_eq!(params["clientInfo"]["name"], "SmartCode");
        assert_eq!(params["clientInfo"]["version"], "0.1.0");
        assert!(params["capabilities"]["roots"].is_object());
    }

    #[test]
    fn test_list_tools_request() {
        let req = list_tools_request();
        assert_eq!(req.method, "tools/list");
    }

    #[test]
    fn test_call_tool_request() {
        let req = call_tool_request("read_file", &json!({"path": "/tmp/test.txt"}));
        assert_eq!(req.method, "tools/call");
        let params = req.params.unwrap();
        assert_eq!(params["name"], "read_file");
        assert_eq!(params["arguments"]["path"], "/tmp/test.txt");
    }

    #[test]
    fn test_mcp_error_display() {
        let err = McpError {
            code: -32600,
            message: "Invalid request".to_string(),
            data: None,
        };
        let s = format!("{}", err);
        assert!(s.contains("-32600"));
        assert!(s.contains("Invalid request"));
    }

    #[test]
    fn test_mcp_method_constants() {
        assert_eq!(McpMethod::INITIALIZE, "initialize");
        assert_eq!(McpMethod::LIST_TOOLS, "tools/list");
        assert_eq!(McpMethod::CALL_TOOL, "tools/call");
        assert_eq!(McpMethod::LIST_RESOURCES, "resources/list");
        assert_eq!(McpMethod::READ_RESOURCE, "resources/read");
        assert_eq!(McpMethod::LIST_PROMPTS, "prompts/list");
        assert_eq!(McpMethod::GET_PROMPT, "prompts/get");
        assert_eq!(McpMethod::SUBSCRIBE, "resources/subscribe");
        assert_eq!(McpMethod::UNSUBSCRIBE, "resources/unsubscribe");
        assert_eq!(McpMethod::COMPLETE, "completion/complete");
        assert_eq!(McpMethod::SET_LEVEL, "logging/setLevel");
    }

    #[test]
    fn test_request_ids_are_unique() {
        let r1 = build_request("a", None);
        let r2 = build_request("b", None);
        let r3 = build_request("c", None);
        assert_ne!(r1.id, r2.id);
        assert_ne!(r2.id, r3.id);
    }
}
