//! LspTool — Language Server Protocol integration
//!
//! Provides hover, go-to-definition, references, completions,
//! diagnostics, and format actions via JSON-RPC requests to an LSP server.
//! Manages LSP server lifecycle (initialize, shutdown) and request routing.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fmt;
use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;
use tokio::sync::RwLock;

use crate::agent::context::ToolUseContext;
use crate::tools::r#trait::Tool;
use crate::tools::result::ToolResult;

// ── LSP Types ────────────────────────────────────────────────────────

/// Supported LSP actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LspAction {
    Hover,
    Definition,
    References,
    Completions,
    Diagnostics,
    Format,
}

impl LspAction {
    /// Parse from a string (case-insensitive).
    pub fn from_str_loose(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "hover" => Some(Self::Hover),
            "definition" | "goto_definition" | "go_to_definition" => Some(Self::Definition),
            "references" | "find_references" => Some(Self::References),
            "completions" | "completion" | "complete" => Some(Self::Completions),
            "diagnostics" | "diagnostic" => Some(Self::Diagnostics),
            "format" | "formatting" => Some(Self::Format),
            _ => None,
        }
    }

    /// The JSON-RPC method name for this action.
    pub fn rpc_method(&self) -> &'static str {
        match self {
            Self::Hover => "textDocument/hover",
            Self::Definition => "textDocument/definition",
            Self::References => "textDocument/references",
            Self::Completions => "textDocument/completion",
            Self::Diagnostics => "textDocument/publishDiagnostics",
            Self::Format => "textDocument/formatting",
        }
    }
}

impl fmt::Display for LspAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.rpc_method())
    }
}

/// A position within a text document (0-based line and character).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Position {
    pub line: u64,
    pub character: u64,
}

/// A range within a text document.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Range {
    pub start: Position,
    pub end: Position,
}

/// A location in a text document (URI + range).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Location {
    pub uri: String,
    pub range: Range,
}

/// Hover result from the LSP server.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HoverResult {
    pub contents: String,
    pub range: Option<Range>,
}

/// Completion item from the LSP server.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompletionItem {
    pub label: String,
    pub kind: Option<u32>,
    pub detail: Option<String>,
    pub documentation: Option<String>,
    pub insert_text: Option<String>,
}

/// Diagnostic severity levels.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum DiagnosticSeverity {
    Error = 1,
    Warning = 2,
    Information = 3,
    Hint = 4,
}

impl DiagnosticSeverity {
    pub fn from_value(v: u64) -> Option<Self> {
        match v {
            1 => Some(Self::Error),
            2 => Some(Self::Warning),
            3 => Some(Self::Information),
            4 => Some(Self::Hint),
            _ => None,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Information => "info",
            Self::Hint => "hint",
        }
    }
}

/// A diagnostic message from the LSP server.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Diagnostic {
    pub range: Range,
    pub severity: Option<u32>,
    pub message: String,
    pub source: Option<String>,
}

/// Text edit returned by formatting.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextEdit {
    pub range: Range,
    pub new_text: String,
}

/// LSP error codes as defined by the specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LspErrorCode {
    ParseError,
    InvalidRequest,
    MethodNotFound,
    InvalidParams,
    InternalError,
    ServerNotInitialized,
    RequestCancelled,
    ContentModified,
    Unknown(i64),
}

impl LspErrorCode {
    pub fn from_code(code: i64) -> Self {
        match code {
            -32700 => Self::ParseError,
            -32600 => Self::InvalidRequest,
            -32601 => Self::MethodNotFound,
            -32602 => Self::InvalidParams,
            -32603 => Self::InternalError,
            -32002 => Self::ServerNotInitialized,
            -32800 => Self::RequestCancelled,
            -32801 => Self::ContentModified,
            c => Self::Unknown(c),
        }
    }

    pub fn to_code(&self) -> i64 {
        match self {
            Self::ParseError => -32700,
            Self::InvalidRequest => -32600,
            Self::MethodNotFound => -32601,
            Self::InvalidParams => -32602,
            Self::InternalError => -32603,
            Self::ServerNotInitialized => -32002,
            Self::RequestCancelled => -32800,
            Self::ContentModified => -32801,
            Self::Unknown(c) => *c,
        }
    }

    pub fn description(&self) -> &str {
        match self {
            Self::ParseError => "Parse error",
            Self::InvalidRequest => "Invalid request",
            Self::MethodNotFound => "Method not found",
            Self::InvalidParams => "Invalid params",
            Self::InternalError => "Internal error",
            Self::ServerNotInitialized => "Server not initialized",
            Self::RequestCancelled => "Request cancelled",
            Self::ContentModified => "Content modified",
            Self::Unknown(_) => "Unknown error",
        }
    }
}

// ── LSP Server Connection State ──────────────────────────────────────

/// Tracks the lifecycle state of an LSP server connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LspServerState {
    /// Not yet started.
    Disconnected,
    /// Initialize request sent, waiting for response.
    Initializing,
    /// Server is ready to handle requests.
    Ready,
    /// Shutdown request sent.
    ShuttingDown,
}

/// Metadata about a connected LSP server.
#[derive(Debug, Clone)]
pub struct LspServerInfo {
    /// Language ID this server handles (e.g. "rust", "python").
    pub language_id: String,
    /// Command used to launch the server.
    pub command: String,
    /// Current lifecycle state.
    pub state: LspServerState,
    /// Server capabilities received during initialization.
    pub capabilities: Value,
    /// Root URI for the workspace.
    pub root_uri: Option<String>,
}

/// Registry of LSP server connections, keyed by language ID.
#[derive(Debug)]
pub struct LspRegistry {
    servers: HashMap<String, LspServerInfo>,
}

impl LspRegistry {
    pub fn new() -> Self {
        Self {
            servers: HashMap::new(),
        }
    }

    /// Register a server configuration for a language.
    pub fn register(&mut self, language_id: String, command: String, root_uri: Option<String>) {
        self.servers.insert(
            language_id.clone(),
            LspServerInfo {
                language_id,
                command,
                state: LspServerState::Disconnected,
                capabilities: json!({}),
                root_uri,
            },
        );
    }

    /// Look up a server by language ID.
    pub fn get(&self, language_id: &str) -> Option<&LspServerInfo> {
        self.servers.get(language_id)
    }

    /// Look up a server by language ID (mutable).
    pub fn get_mut(&mut self, language_id: &str) -> Option<&mut LspServerInfo> {
        self.servers.get_mut(language_id)
    }

    /// Set the state of a server.
    pub fn set_state(&mut self, language_id: &str, state: LspServerState) -> bool {
        if let Some(info) = self.servers.get_mut(language_id) {
            info.state = state;
            true
        } else {
            false
        }
    }

    /// List all registered language IDs.
    pub fn languages(&self) -> Vec<&str> {
        self.servers.keys().map(|s| s.as_str()).collect()
    }

    /// Remove a server registration.
    pub fn remove(&mut self, language_id: &str) -> Option<LspServerInfo> {
        self.servers.remove(language_id)
    }

    /// Find the best server for a file based on extension.
    pub fn server_for_file(&self, file_path: &str) -> Option<&LspServerInfo> {
        let lang = detect_language(file_path)?;
        self.servers.get(lang)
    }
}

/// Global LSP registry singleton.
static LSP_REGISTRY: std::sync::OnceLock<Arc<RwLock<LspRegistry>>> = std::sync::OnceLock::new();

fn global_lsp_registry() -> &'static Arc<RwLock<LspRegistry>> {
    LSP_REGISTRY.get_or_init(|| Arc::new(RwLock::new(LspRegistry::new())))
}

/// Register an LSP server for a language.
pub async fn register_lsp_server(language_id: String, command: String, root_uri: Option<String>) {
    let registry = global_lsp_registry();
    let mut guard = registry.write().await;
    guard.register(language_id, command, root_uri);
}

/// List registered LSP language IDs.
pub async fn list_lsp_languages() -> Vec<String> {
    let registry = global_lsp_registry();
    let guard = registry.read().await;
    guard.languages().iter().map(|s| s.to_string()).collect()
}

// ── Language Detection ───────────────────────────────────────────────

/// Detect the LSP language ID from a file extension.
pub fn detect_language(file_path: &str) -> Option<&'static str> {
    let ext = Path::new(file_path).extension()?.to_str()?;
    match ext {
        "rs" => Some("rust"),
        "py" | "pyi" => Some("python"),
        "js" | "mjs" | "cjs" => Some("javascript"),
        "ts" | "mts" | "cts" => Some("typescript"),
        "tsx" => Some("typescriptreact"),
        "jsx" => Some("javascriptreact"),
        "go" => Some("go"),
        "java" => Some("java"),
        "c" | "h" => Some("c"),
        "cpp" | "cc" | "cxx" | "hpp" => Some("cpp"),
        "rb" => Some("ruby"),
        "lua" => Some("lua"),
        "zig" => Some("zig"),
        "swift" => Some("swift"),
        "kt" | "kts" => Some("kotlin"),
        "cs" => Some("csharp"),
        "ex" | "exs" => Some("elixir"),
        "hs" => Some("haskell"),
        _ => None,
    }
}

// ── JSON-RPC Request Building ────────────────────────────────────────

/// Monotonically increasing request ID generator.
static REQUEST_ID: AtomicI64 = AtomicI64::new(1);

/// Allocate the next JSON-RPC request ID.
pub fn next_request_id() -> i64 {
    REQUEST_ID.fetch_add(1, Ordering::SeqCst)
}

/// Convert a file path to an LSP document URI.
pub fn file_path_to_uri(path: &str) -> String {
    if path.starts_with("file://") {
        path.to_string()
    } else if path.starts_with('/') {
        format!("file://{}", path)
    } else {
        format!("file:///{}", path)
    }
}

/// Build a JSON-RPC 2.0 request for the given LSP action.
pub fn build_jsonrpc_request(
    action: &LspAction,
    file_path: &str,
    line: u64,
    character: u64,
) -> Value {
    let id = next_request_id();
    let uri = file_path_to_uri(file_path);
    let position = json!({ "line": line, "character": character });
    let text_document = json!({ "uri": uri });

    let params = match action {
        LspAction::Format => json!({
            "textDocument": text_document,
            "options": { "tabSize": 4, "insertSpaces": true }
        }),
        LspAction::Diagnostics => json!({
            "textDocument": text_document
        }),
        LspAction::References => json!({
            "textDocument": text_document,
            "position": position,
            "context": { "includeDeclaration": true }
        }),
        _ => json!({
            "textDocument": text_document,
            "position": position
        }),
    };

    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": action.rpc_method(),
        "params": params
    })
}

/// Build the LSP `initialize` request.
pub fn build_initialize_request(root_uri: Option<&str>) -> Value {
    let id = next_request_id();
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "initialize",
        "params": {
            "processId": std::process::id(),
            "rootUri": root_uri,
            "capabilities": {
                "textDocument": {
                    "hover": { "contentFormat": ["markdown", "plaintext"] },
                    "completion": {
                        "completionItem": {
                            "snippetSupport": false,
                            "documentationFormat": ["markdown", "plaintext"]
                        }
                    },
                    "definition": { "linkSupport": false },
                    "references": {},
                    "formatting": {},
                    "publishDiagnostics": { "relatedInformation": true }
                }
            },
            "clientInfo": { "name": "smart-code", "version": "0.1.0" }
        }
    })
}

/// Build the `initialized` notification (sent after initialize response).
pub fn build_initialized_notification() -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "initialized",
        "params": {}
    })
}

/// Build a `shutdown` request.
pub fn build_shutdown_request() -> Value {
    let id = next_request_id();
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "shutdown",
        "params": null
    })
}

/// Build an `exit` notification.
pub fn build_exit_notification() -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "exit",
        "params": null
    })
}

// ── Response Parsing ─────────────────────────────────────────────────

/// Parse a hover response into a human-readable string.
pub fn parse_hover_response(result: &Value) -> String {
    if result.is_null() {
        return "No hover information available.".to_string();
    }
    let contents = &result["contents"];
    if let Some(s) = contents.as_str() {
        return s.to_string();
    }
    if let Some(value) = contents["value"].as_str() {
        let lang = contents["language"].as_str().unwrap_or("");
        if lang.is_empty() {
            return value.to_string();
        }
        return format!("```{}\n{}\n```", lang, value);
    }
    if let Some(arr) = contents.as_array() {
        let parts: Vec<String> = arr
            .iter()
            .map(|item| {
                if let Some(s) = item.as_str() {
                    s.to_string()
                } else if let Some(v) = item["value"].as_str() {
                    v.to_string()
                } else {
                    item.to_string()
                }
            })
            .collect();
        return parts.join("\n\n");
    }
    serde_json::to_string_pretty(contents).unwrap_or_else(|_| contents.to_string())
}

/// Parse definition response into a list of locations.
pub fn parse_definition_response(result: &Value) -> Vec<Location> {
    if result.is_null() {
        return vec![];
    }
    if result.is_array() {
        result
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| serde_json::from_value(v.clone()).ok())
            .collect()
    } else if result.is_object() && result.get("uri").is_some() {
        match serde_json::from_value(result.clone()) {
            Ok(loc) => vec![loc],
            Err(_) => vec![],
        }
    } else {
        vec![]
    }
}

/// Parse references response into locations.
pub fn parse_references_response(result: &Value) -> Vec<Location> {
    parse_definition_response(result)
}

/// Parse completion response into items.
pub fn parse_completion_response(result: &Value) -> Vec<CompletionItem> {
    if result.is_null() {
        return vec![];
    }
    let items_val = if result.is_array() {
        result.clone()
    } else if let Some(items) = result.get("items") {
        items.clone()
    } else {
        return vec![];
    };
    items_val
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| serde_json::from_value(v.clone()).ok())
                .collect()
        })
        .unwrap_or_default()
}

/// Format a list of locations into a human-readable string.
pub fn format_locations(locations: &[Location]) -> String {
    if locations.is_empty() {
        return "No results found.".to_string();
    }
    let mut out = String::new();
    for (i, loc) in locations.iter().enumerate() {
        let path = loc.uri.strip_prefix("file://").unwrap_or(&loc.uri);
        out.push_str(&format!(
            "{}. {}:{}:{}\n",
            i + 1,
            path,
            loc.range.start.line + 1,
            loc.range.start.character + 1,
        ));
    }
    out
}

/// Format completion items into a human-readable string.
pub fn format_completions(items: &[CompletionItem], max_items: usize) -> String {
    if items.is_empty() {
        return "No completions available.".to_string();
    }
    let mut out = String::new();
    let display_count = items.len().min(max_items);
    for item in items.iter().take(display_count) {
        out.push_str(&format!("- {}", item.label));
        if let Some(ref detail) = item.detail {
            out.push_str(&format!("  ({})", detail));
        }
        out.push('\n');
    }
    if items.len() > max_items {
        out.push_str(&format!("... and {} more items\n", items.len() - max_items));
    }
    out
}

// ── Tool Implementation ──────────────────────────────────────────────

/// Language Server Protocol integration tool.
///
/// Supports hover, go-to-definition, references, completions, diagnostics,
/// and formatting via JSON-RPC communication with LSP servers.
pub struct LspTool;

#[async_trait]
impl Tool for LspTool {
    fn name(&self) -> &str { "Lsp" }

    fn aliases(&self) -> Vec<&str> { vec!["LspTool"] }

    fn description(&self) -> &str {
        "Language Server Protocol integration for code intelligence (hover, definition, references, completions, diagnostics, format)."
    }

    fn prompt(&self) -> String {
        r#"Interact with a Language Server Protocol (LSP) server for code intelligence.

Actions:
- "hover": Get hover information (type info, docs) at a position
- "definition": Go to definition of the symbol at a position
- "references": Find all references of the symbol at a position
- "completions": Get completion suggestions at a position
- "diagnostics": Get diagnostics (errors/warnings) for a file
- "format": Format the entire file

Parameters:
- action (required): One of the above actions
- file_path (required): Absolute path to the source file
- line (required): 0-based line number
- character (required): 0-based character offset

Note: LSP server connection is not yet implemented. This tool currently returns the JSON-RPC request that would be sent."#.to_string()
    }

    fn search_hint(&self) -> Option<&str> {
        Some("lsp language server hover definition references completions diagnostics format")
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "enum": ["hover", "definition", "references", "completions", "diagnostics", "format"],
                    "description": "LSP action to perform"
                },
                "file_path": {
                    "type": "string",
                    "description": "Absolute path to the source file"
                },
                "line": {
                    "type": "integer",
                    "description": "0-based line number",
                    "minimum": 0
                },
                "character": {
                    "type": "integer",
                    "description": "0-based character offset",
                    "minimum": 0
                }
            },
            "required": ["action", "file_path", "line", "character"]
        })
    }

    fn is_read_only(&self, _input: &Value) -> bool { true }
    fn is_concurrency_safe(&self, _input: &Value) -> bool { true }

    async fn validate_input(
        &self,
        input: &Value,
        _context: &ToolUseContext,
    ) -> anyhow::Result<()> {
        let action_str = input["action"].as_str()
            .ok_or_else(|| anyhow::anyhow!("Missing 'action'"))?;
        if LspAction::from_str_loose(action_str).is_none() {
            anyhow::bail!("Invalid action '{}'. Expected: hover, definition, references, completions, diagnostics, format", action_str);
        }
        let file_path = input["file_path"].as_str().unwrap_or("");
        if file_path.is_empty() {
            anyhow::bail!("Missing or empty 'file_path'");
        }
        if !file_path.starts_with('/') {
            anyhow::bail!("file_path must be an absolute path, got: {}", file_path);
        }
        if input["line"].as_u64().is_none() {
            anyhow::bail!("Missing or invalid 'line'");
        }
        if input["character"].as_u64().is_none() {
            anyhow::bail!("Missing or invalid 'character'");
        }
        Ok(())
    }

    async fn call(&self, input: Value, _context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let action_str = input["action"].as_str()
            .ok_or_else(|| anyhow::anyhow!("Missing 'action'"))?;
        let action = LspAction::from_str_loose(action_str)
            .ok_or_else(|| anyhow::anyhow!("Invalid action: {}", action_str))?;
        let file_path = input["file_path"].as_str()
            .ok_or_else(|| anyhow::anyhow!("Missing 'file_path'"))?;
        let line = input["line"].as_u64()
            .ok_or_else(|| anyhow::anyhow!("Missing 'line'"))?;
        let character = input["character"].as_u64()
            .ok_or_else(|| anyhow::anyhow!("Missing 'character'"))?;

        // Check if an LSP server is registered for this file's language
        let language = detect_language(file_path);
        let registry = global_lsp_registry();
        let guard = registry.read().await;

        let server_info = language.and_then(|lang| guard.get(lang));

        match server_info {
            Some(info) if info.state == LspServerState::Ready => {
                // Server is ready -- build and describe the request that would be sent
                let request = build_jsonrpc_request(&action, file_path, line, character);
                let request_pretty = serde_json::to_string_pretty(&request)
                    .unwrap_or_else(|_| request.to_string());

                tracing::info!(
                    "LSP request to {} server: {}",
                    info.language_id,
                    action.rpc_method()
                );

                // In a full implementation this would send over stdin/stdout pipe
                // and await the JSON-RPC response. For now, return the request.
                Ok(ToolResult::error(format!(
                    "LSP server for '{}' is registered but transport is not yet implemented.\n\
                     Server command: {}\n\
                     JSON-RPC request:\n{}",
                    info.language_id, info.command, request_pretty
                )))
            }
            Some(info) => {
                Ok(ToolResult::error(format!(
                    "LSP server for '{}' is in state {:?}. It must be in Ready state to handle requests.",
                    info.language_id, info.state
                )))
            }
            None => {
                let request = build_jsonrpc_request(&action, file_path, line, character);
                let request_pretty = serde_json::to_string_pretty(&request)
                    .unwrap_or_else(|_| request.to_string());

                let lang_hint = language
                    .map(|l| format!(" (detected language: {})", l))
                    .unwrap_or_default();

                Ok(ToolResult::error(format!(
                    "No LSP server connected{}. Would send JSON-RPC request:\n{}",
                    lang_hint, request_pretty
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
        let tool = LspTool;
        assert_eq!(tool.name(), "Lsp");
        assert!(tool.aliases().contains(&"LspTool"));
        assert!(tool.is_read_only(&json!({})));
        assert!(tool.is_concurrency_safe(&json!({})));
    }

    #[test]
    fn test_input_schema() {
        let tool = LspTool;
        let schema = tool.input_schema();
        let required = schema["required"].as_array().unwrap();
        assert!(required.contains(&json!("action")));
        assert!(required.contains(&json!("file_path")));
        assert!(required.contains(&json!("line")));
        assert!(required.contains(&json!("character")));
    }

    #[test]
    fn test_lsp_action_parse() {
        assert_eq!(LspAction::from_str_loose("hover"), Some(LspAction::Hover));
        assert_eq!(LspAction::from_str_loose("DEFINITION"), Some(LspAction::Definition));
        assert_eq!(LspAction::from_str_loose("goto_definition"), Some(LspAction::Definition));
        assert_eq!(LspAction::from_str_loose("completions"), Some(LspAction::Completions));
        assert_eq!(LspAction::from_str_loose("format"), Some(LspAction::Format));
        assert_eq!(LspAction::from_str_loose("diagnostics"), Some(LspAction::Diagnostics));
        assert_eq!(LspAction::from_str_loose("unknown"), None);
    }

    #[test]
    fn test_lsp_action_rpc_method() {
        assert_eq!(LspAction::Hover.rpc_method(), "textDocument/hover");
        assert_eq!(LspAction::Definition.rpc_method(), "textDocument/definition");
        assert_eq!(LspAction::References.rpc_method(), "textDocument/references");
        assert_eq!(LspAction::Format.rpc_method(), "textDocument/formatting");
    }

    #[test]
    fn test_build_jsonrpc_request() {
        let req = build_jsonrpc_request(&LspAction::Hover, "/tmp/test.rs", 10, 5);
        assert_eq!(req["jsonrpc"], "2.0");
        assert_eq!(req["method"], "textDocument/hover");
        assert_eq!(req["params"]["textDocument"]["uri"], "file:///tmp/test.rs");
        assert_eq!(req["params"]["position"]["line"], 10);
        assert_eq!(req["params"]["position"]["character"], 5);
    }

    #[tokio::test]
    async fn test_call_returns_not_connected() {
        let tool = LspTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(json!({
            "action": "hover",
            "file_path": "/tmp/test.rs",
            "line": 0,
            "character": 0
        }), &ctx).await.unwrap();
        assert!(result.is_error);
        assert!(result.to_content_string().contains("No LSP server connected"));
        assert!(result.to_content_string().contains("textDocument/hover"));
    }

    #[tokio::test]
    async fn test_call_format_action() {
        let tool = LspTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(json!({
            "action": "format",
            "file_path": "/tmp/test.rs",
            "line": 0,
            "character": 0
        }), &ctx).await.unwrap();
        assert!(result.to_content_string().contains("textDocument/formatting"));
    }

    #[tokio::test]
    async fn test_call_missing_action() {
        let tool = LspTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(json!({}), &ctx).await;
        assert!(result.is_err());
    }

    // ── New tests ──

    #[test]
    fn test_detect_language() {
        assert_eq!(detect_language("/foo/bar.rs"), Some("rust"));
        assert_eq!(detect_language("/foo/bar.py"), Some("python"));
        assert_eq!(detect_language("/foo/bar.ts"), Some("typescript"));
        assert_eq!(detect_language("/foo/bar.go"), Some("go"));
        assert_eq!(detect_language("/foo/bar.java"), Some("java"));
        assert_eq!(detect_language("/foo/bar.txt"), None);
        assert_eq!(detect_language("no_ext"), None);
    }

    #[test]
    fn test_file_path_to_uri() {
        assert_eq!(file_path_to_uri("/tmp/test.rs"), "file:///tmp/test.rs");
        assert_eq!(file_path_to_uri("file:///already"), "file:///already");
        assert_eq!(file_path_to_uri("relative.rs"), "file:///relative.rs");
    }

    #[test]
    fn test_parse_hover_response_null() {
        assert_eq!(parse_hover_response(&Value::Null), "No hover information available.");
    }

    #[test]
    fn test_parse_hover_response_string() {
        let resp = json!({ "contents": "fn main()" });
        assert_eq!(parse_hover_response(&resp), "fn main()");
    }

    #[test]
    fn test_parse_hover_response_markup() {
        let resp = json!({ "contents": { "language": "rust", "value": "fn foo()" }});
        assert_eq!(parse_hover_response(&resp), "```rust\nfn foo()\n```");
    }

    #[test]
    fn test_parse_definition_response_single() {
        let resp = json!({
            "uri": "file:///src/main.rs",
            "range": {
                "start": { "line": 10, "character": 0 },
                "end": { "line": 10, "character": 5 }
            }
        });
        let locations = parse_definition_response(&resp);
        assert_eq!(locations.len(), 1);
        assert_eq!(locations[0].uri, "file:///src/main.rs");
        assert_eq!(locations[0].range.start.line, 10);
    }

    #[test]
    fn test_parse_definition_response_array() {
        let resp = json!([
            {
                "uri": "file:///a.rs",
                "range": { "start": { "line": 1, "character": 0 }, "end": { "line": 1, "character": 5 } }
            },
            {
                "uri": "file:///b.rs",
                "range": { "start": { "line": 2, "character": 0 }, "end": { "line": 2, "character": 3 } }
            }
        ]);
        let locations = parse_definition_response(&resp);
        assert_eq!(locations.len(), 2);
    }

    #[test]
    fn test_parse_completion_response() {
        let resp = json!({
            "items": [
                { "label": "println!", "kind": 3, "detail": "macro" },
                { "label": "print!", "kind": 3 }
            ]
        });
        let items = parse_completion_response(&resp);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].label, "println!");
        assert_eq!(items[0].detail, Some("macro".to_string()));
    }

    #[test]
    fn test_format_locations() {
        let locations = vec![
            Location {
                uri: "file:///src/main.rs".to_string(),
                range: Range {
                    start: Position { line: 9, character: 4 },
                    end: Position { line: 9, character: 10 },
                },
            },
        ];
        let output = format_locations(&locations);
        assert!(output.contains("/src/main.rs:10:5"));
    }

    #[test]
    fn test_format_completions() {
        let items = vec![
            CompletionItem {
                label: "foo".to_string(),
                kind: None,
                detail: Some("fn foo()".to_string()),
                documentation: None,
                insert_text: None,
            },
            CompletionItem {
                label: "bar".to_string(),
                kind: None,
                detail: None,
                documentation: None,
                insert_text: None,
            },
        ];
        let output = format_completions(&items, 10);
        assert!(output.contains("- foo  (fn foo())"));
        assert!(output.contains("- bar"));
    }

    #[test]
    fn test_format_completions_truncation() {
        let items: Vec<CompletionItem> = (0..20)
            .map(|i| CompletionItem {
                label: format!("item{}", i),
                kind: None,
                detail: None,
                documentation: None,
                insert_text: None,
            })
            .collect();
        let output = format_completions(&items, 5);
        assert!(output.contains("... and 15 more items"));
    }

    #[test]
    fn test_lsp_error_code_roundtrip() {
        let code = LspErrorCode::MethodNotFound;
        assert_eq!(code.to_code(), -32601);
        assert_eq!(LspErrorCode::from_code(-32601), LspErrorCode::MethodNotFound);
        assert_eq!(code.description(), "Method not found");
    }

    #[test]
    fn test_lsp_error_code_unknown() {
        let code = LspErrorCode::from_code(999);
        assert!(matches!(code, LspErrorCode::Unknown(999)));
    }

    #[test]
    fn test_build_initialize_request() {
        let req = build_initialize_request(Some("file:///workspace"));
        assert_eq!(req["method"], "initialize");
        assert_eq!(req["params"]["rootUri"], "file:///workspace");
        assert!(req["params"]["capabilities"]["textDocument"].is_object());
    }

    #[test]
    fn test_build_shutdown_request() {
        let req = build_shutdown_request();
        assert_eq!(req["method"], "shutdown");
        assert!(req["id"].is_number());
    }

    #[test]
    fn test_build_exit_notification() {
        let req = build_exit_notification();
        assert_eq!(req["method"], "exit");
        assert!(req.get("id").is_none());
    }

    #[test]
    fn test_lsp_registry() {
        let mut reg = LspRegistry::new();
        reg.register("rust".to_string(), "rust-analyzer".to_string(), None);
        reg.register("python".to_string(), "pyright".to_string(), Some("file:///ws".to_string()));

        assert_eq!(reg.languages().len(), 2);
        assert!(reg.get("rust").is_some());
        assert_eq!(reg.get("rust").unwrap().command, "rust-analyzer");
        assert_eq!(reg.get("rust").unwrap().state, LspServerState::Disconnected);

        reg.set_state("rust", LspServerState::Ready);
        assert_eq!(reg.get("rust").unwrap().state, LspServerState::Ready);

        let info = reg.server_for_file("/foo/bar.rs");
        assert!(info.is_some());
        assert_eq!(info.unwrap().language_id, "rust");

        let removed = reg.remove("python");
        assert!(removed.is_some());
        assert!(reg.get("python").is_none());
    }

    #[test]
    fn test_diagnostic_severity() {
        assert_eq!(DiagnosticSeverity::from_value(1), Some(DiagnosticSeverity::Error));
        assert_eq!(DiagnosticSeverity::from_value(4), Some(DiagnosticSeverity::Hint));
        assert_eq!(DiagnosticSeverity::from_value(99), None);
        assert_eq!(DiagnosticSeverity::Error.label(), "error");
        assert_eq!(DiagnosticSeverity::Warning.label(), "warning");
    }

    #[test]
    fn test_references_request_includes_declaration() {
        let req = build_jsonrpc_request(&LspAction::References, "/tmp/test.rs", 5, 3);
        assert_eq!(req["params"]["context"]["includeDeclaration"], true);
    }

    #[tokio::test]
    async fn test_register_and_list_lsp() {
        register_lsp_server("zig".to_string(), "zls".to_string(), None).await;
        let langs = list_lsp_languages().await;
        assert!(langs.contains(&"zig".to_string()));
    }

    #[test]
    fn test_position_serialization() {
        let pos = Position { line: 10, character: 5 };
        let json = serde_json::to_value(&pos).unwrap();
        assert_eq!(json["line"], 10);
        assert_eq!(json["character"], 5);
        let back: Position = serde_json::from_value(json).unwrap();
        assert_eq!(back, pos);
    }
}
