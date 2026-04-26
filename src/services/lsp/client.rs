//! LSP client types and protocol handling
//!
//! Implements JSON-RPC message formatting and parsing, client state
//! management, capability negotiation, document synchronization,
//! hover/completion/definition request builders, workspace symbol search,
//! diagnostics collection, and server lifecycle management for the
//! Language Server Protocol.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Configuration
// ---------------------------------------------------------------------------

/// Configuration for connecting to an LSP server.
#[derive(Debug, Clone)]
pub struct LspConfig {
    /// Command to launch the language server
    pub server_command: String,
    /// Arguments passed to the server command
    pub args: Vec<String>,
    /// Root URI of the workspace
    pub root_uri: String,
    /// Capabilities the client requests from the server
    pub capabilities: LspCapabilities,
}

impl LspConfig {
    /// Create a new LSP configuration.
    pub fn new(server_command: impl Into<String>, root_uri: impl Into<String>) -> Self {
        Self {
            server_command: server_command.into(),
            args: Vec::new(),
            root_uri: root_uri.into(),
            capabilities: LspCapabilities::default(),
        }
    }

    /// Set command-line arguments.
    pub fn with_args(mut self, args: Vec<String>) -> Self {
        self.args = args;
        self
    }

    /// Set capabilities.
    pub fn with_capabilities(mut self, capabilities: LspCapabilities) -> Self {
        self.capabilities = capabilities;
        self
    }
}

// ---------------------------------------------------------------------------
// Capabilities
// ---------------------------------------------------------------------------

/// Capabilities that the LSP server may support.
#[derive(Debug, Clone)]
pub struct LspCapabilities {
    pub completion: bool,
    pub hover: bool,
    pub definition: bool,
    pub references: bool,
    pub diagnostics: bool,
    pub formatting: bool,
    pub workspace_symbols: bool,
    pub rename: bool,
    pub code_action: bool,
}

impl Default for LspCapabilities {
    fn default() -> Self {
        Self {
            completion: true,
            hover: true,
            definition: true,
            references: true,
            diagnostics: true,
            formatting: false,
            workspace_symbols: true,
            rename: false,
            code_action: false,
        }
    }
}

// ---------------------------------------------------------------------------
// Client state
// ---------------------------------------------------------------------------

/// State of the LSP client connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LspClientState {
    Disconnected,
    Initializing,
    Ready,
    ShuttingDown,
    Failed(String),
}

// ---------------------------------------------------------------------------
// JSON-RPC types
// ---------------------------------------------------------------------------

/// A JSON-RPC 2.0 request.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcRequest {
    pub jsonrpc: String,
    pub id: u64,
    pub method: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<serde_json::Value>,
}

/// A JSON-RPC 2.0 response.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: String,
    pub id: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

/// A JSON-RPC error object.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcError {
    pub code: i64,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Value>,
}

/// Standard JSON-RPC error codes.
pub mod error_codes {
    pub const PARSE_ERROR: i64 = -32700;
    pub const INVALID_REQUEST: i64 = -32600;
    pub const METHOD_NOT_FOUND: i64 = -32601;
    pub const INVALID_PARAMS: i64 = -32602;
    pub const INTERNAL_ERROR: i64 = -32603;
    pub const SERVER_NOT_INITIALIZED: i64 = -32002;
    pub const REQUEST_CANCELLED: i64 = -32800;
}

/// A JSON-RPC 2.0 notification (no id, no response expected).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcNotification {
    pub jsonrpc: String,
    pub method: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<serde_json::Value>,
}

// ---------------------------------------------------------------------------
// LSP position / location types
// ---------------------------------------------------------------------------

/// A position in a text document (0-indexed line and character).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Position {
    pub line: u32,
    pub character: u32,
}

impl Position {
    pub fn new(line: u32, character: u32) -> Self {
        Self { line, character }
    }
}

/// A range in a text document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Range {
    pub start: Position,
    pub end: Position,
}

impl Range {
    pub fn new(start: Position, end: Position) -> Self {
        Self { start, end }
    }
}

/// A location in a document (URI + range).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Location {
    pub uri: String,
    pub range: Range,
}

/// A text-document identifier (just a URI).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextDocumentIdentifier {
    pub uri: String,
}

/// A versioned text document identifier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionedTextDocumentIdentifier {
    pub uri: String,
    pub version: i64,
}

/// A text document item (full content).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextDocumentItem {
    pub uri: String,
    #[serde(rename = "languageId")]
    pub language_id: String,
    pub version: i64,
    pub text: String,
}

// ---------------------------------------------------------------------------
// Diagnostic severity
// ---------------------------------------------------------------------------

/// LSP diagnostic severity levels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiagnosticSeverity {
    Error = 1,
    Warning = 2,
    Information = 3,
    Hint = 4,
}

impl DiagnosticSeverity {
    pub fn from_i64(v: i64) -> Option<Self> {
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

/// A diagnostic message collected from the server.
#[derive(Debug, Clone)]
pub struct Diagnostic {
    pub uri: String,
    pub range: Range,
    pub severity: DiagnosticSeverity,
    pub message: String,
    pub source: Option<String>,
    pub code: Option<String>,
}

impl Diagnostic {
    /// Format this diagnostic as a human-readable string.
    pub fn format(&self) -> String {
        let loc = format!(
            "{}:{}:{}",
            self.uri,
            self.range.start.line + 1,
            self.range.start.character + 1
        );
        let src = self
            .source
            .as_deref()
            .map(|s| format!("[{}] ", s))
            .unwrap_or_default();
        format!("{} {}{}: {}", self.severity.label(), src, loc, self.message)
    }
}

// ---------------------------------------------------------------------------
// Document version tracker
// ---------------------------------------------------------------------------

/// Tracks open document versions for didChange versioning.
#[derive(Debug, Default)]
pub struct DocumentVersionTracker {
    versions: HashMap<String, i64>,
}

impl DocumentVersionTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Open a document, setting its initial version to 1.
    pub fn open(&mut self, uri: &str) -> i64 {
        self.versions.insert(uri.to_string(), 1);
        1
    }

    /// Bump the version and return the new value.
    pub fn bump(&mut self, uri: &str) -> i64 {
        let v = self.versions.entry(uri.to_string()).or_insert(0);
        *v += 1;
        *v
    }

    /// Close the document.
    pub fn close(&mut self, uri: &str) {
        self.versions.remove(uri);
    }

    /// Current version, if tracked.
    pub fn version(&self, uri: &str) -> Option<i64> {
        self.versions.get(uri).copied()
    }

    pub fn is_open(&self, uri: &str) -> bool {
        self.versions.contains_key(uri)
    }

    pub fn open_count(&self) -> usize {
        self.versions.len()
    }
}

// ---------------------------------------------------------------------------
// Diagnostics store
// ---------------------------------------------------------------------------

/// Collects diagnostics from `textDocument/publishDiagnostics` notifications.
#[derive(Debug, Default)]
pub struct DiagnosticsStore {
    entries: HashMap<String, Vec<Diagnostic>>,
}

impl DiagnosticsStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Replace diagnostics for a URI (the server always sends the full set).
    pub fn publish(&mut self, uri: &str, diagnostics: Vec<Diagnostic>) {
        self.entries.insert(uri.to_string(), diagnostics);
    }

    /// Get diagnostics for a specific URI.
    pub fn get(&self, uri: &str) -> &[Diagnostic] {
        self.entries.get(uri).map(|v| v.as_slice()).unwrap_or(&[])
    }

    /// Get all diagnostics across all files.
    pub fn all(&self) -> Vec<&Diagnostic> {
        self.entries.values().flat_map(|v| v.iter()).collect()
    }

    /// Count of diagnostics at a given severity or worse.
    pub fn count_at_severity(&self, max_severity: DiagnosticSeverity) -> usize {
        self.all()
            .iter()
            .filter(|d| (d.severity as i64) <= (max_severity as i64))
            .count()
    }

    /// Count errors only.
    pub fn error_count(&self) -> usize {
        self.count_at_severity(DiagnosticSeverity::Error)
    }

    /// Clear diagnostics for a given URI (e.g. on file close).
    pub fn clear(&mut self, uri: &str) {
        self.entries.remove(uri);
    }

    /// Clear all diagnostics.
    pub fn clear_all(&mut self) {
        self.entries.clear();
    }

    /// Format all diagnostics as human-readable lines.
    pub fn format_all(&self) -> Vec<String> {
        self.all().iter().map(|d| d.format()).collect()
    }

    /// Number of URIs with diagnostics.
    pub fn file_count(&self) -> usize {
        self.entries.len()
    }
}

/// Parse diagnostics from a `textDocument/publishDiagnostics` notification
/// params JSON value.
pub fn parse_publish_diagnostics(params: &serde_json::Value) -> Option<(String, Vec<Diagnostic>)> {
    let uri = params.get("uri")?.as_str()?.to_string();
    let diags_arr = params.get("diagnostics")?.as_array()?;
    let mut diagnostics = Vec::new();
    for d in diags_arr {
        let range_val = d.get("range")?;
        let start = range_val.get("start")?;
        let end = range_val.get("end")?;
        let range = Range::new(
            Position::new(
                start.get("line")?.as_u64()? as u32,
                start.get("character")?.as_u64()? as u32,
            ),
            Position::new(
                end.get("line")?.as_u64()? as u32,
                end.get("character")?.as_u64()? as u32,
            ),
        );
        let severity_val = d.get("severity").and_then(|s| s.as_i64()).unwrap_or(1);
        let severity = DiagnosticSeverity::from_i64(severity_val).unwrap_or(DiagnosticSeverity::Error);
        let message = d.get("message")?.as_str()?.to_string();
        let source = d.get("source").and_then(|s| s.as_str()).map(String::from);
        let code = d
            .get("code")
            .map(|c| {
                if let Some(s) = c.as_str() {
                    s.to_string()
                } else if let Some(n) = c.as_i64() {
                    n.to_string()
                } else {
                    c.to_string()
                }
            });
        diagnostics.push(Diagnostic {
            uri: uri.clone(),
            range,
            severity,
            message,
            source,
            code,
        });
    }
    Some((uri, diagnostics))
}

// ---------------------------------------------------------------------------
// LSP Client
// ---------------------------------------------------------------------------

/// LSP client managing state and protocol message handling.
pub struct LspClient {
    config: LspConfig,
    state: LspClientState,
    request_id: AtomicU64,
    pending_requests: HashMap<u64, String>,
    documents: DocumentVersionTracker,
    diagnostics: DiagnosticsStore,
    server_capabilities: Option<serde_json::Value>,
}

impl LspClient {
    /// Create a new LSP client in the Disconnected state.
    pub fn new(config: LspConfig) -> Self {
        Self {
            config,
            state: LspClientState::Disconnected,
            request_id: AtomicU64::new(1),
            pending_requests: HashMap::new(),
            documents: DocumentVersionTracker::new(),
            diagnostics: DiagnosticsStore::new(),
            server_capabilities: None,
        }
    }

    /// Return the current client state.
    pub fn state(&self) -> &LspClientState {
        &self.state
    }

    /// Set the client state.
    pub fn set_state(&mut self, state: LspClientState) {
        self.state = state;
    }

    /// Check whether the client is in the Ready state.
    pub fn is_ready(&self) -> bool {
        self.state == LspClientState::Ready
    }

    /// Generate the next unique request ID.
    pub fn next_request_id(&self) -> u64 {
        self.request_id.fetch_add(1, Ordering::SeqCst)
    }

    /// Check whether the server supports a given capability by name.
    pub fn supports_capability(&self, capability: &str) -> bool {
        match capability {
            "completion" => self.config.capabilities.completion,
            "hover" => self.config.capabilities.hover,
            "definition" => self.config.capabilities.definition,
            "references" => self.config.capabilities.references,
            "diagnostics" => self.config.capabilities.diagnostics,
            "formatting" => self.config.capabilities.formatting,
            "workspace_symbols" | "workspaceSymbols" => self.config.capabilities.workspace_symbols,
            "rename" => self.config.capabilities.rename,
            "code_action" | "codeAction" => self.config.capabilities.code_action,
            _ => false,
        }
    }

    // -----------------------------------------------------------------------
    // Generic JSON-RPC helpers
    // -----------------------------------------------------------------------

    /// Format a JSON-RPC request, register it as pending, and return the
    /// serialized JSON string.
    pub fn format_request(
        &mut self,
        method: impl Into<String>,
        params: Option<serde_json::Value>,
    ) -> String {
        let id = self.next_request_id();
        let method = method.into();
        self.pending_requests.insert(id, method.clone());

        let request = JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id,
            method,
            params,
        };
        serde_json::to_string(&request).expect("request serialization should not fail")
    }

    /// Format a JSON-RPC notification (no id, no response expected).
    pub fn format_notification(
        method: impl Into<String>,
        params: Option<serde_json::Value>,
    ) -> String {
        let notification = JsonRpcNotification {
            jsonrpc: "2.0".into(),
            method: method.into(),
            params,
        };
        serde_json::to_string(&notification).expect("notification serialization should not fail")
    }

    /// Wrap a JSON-RPC message with the Content-Length header for LSP stdio.
    pub fn wrap_with_header(json: &str) -> String {
        format!("Content-Length: {}\r\n\r\n{}", json.len(), json)
    }

    /// Parse a JSON-RPC response and resolve the pending request.
    pub fn parse_response(
        &mut self,
        raw: &str,
    ) -> Result<(String, JsonRpcResponse), String> {
        let response: JsonRpcResponse =
            serde_json::from_str(raw).map_err(|e| format!("parse error: {e}"))?;
        let method = self
            .pending_requests
            .remove(&response.id)
            .ok_or_else(|| format!("no pending request for id {}", response.id))?;
        Ok((method, response))
    }

    /// Parse an incoming notification from the server.
    pub fn parse_notification(raw: &str) -> Result<JsonRpcNotification, String> {
        serde_json::from_str(raw).map_err(|e| format!("notification parse error: {e}"))
    }

    /// Handle a server notification (e.g. publishDiagnostics).
    pub fn handle_notification(&mut self, notification: &JsonRpcNotification) {
        if notification.method == "textDocument/publishDiagnostics" {
            if let Some(params) = &notification.params {
                if let Some((uri, diags)) = parse_publish_diagnostics(params) {
                    self.diagnostics.publish(&uri, diags);
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // Lifecycle: initialize / initialized / shutdown / exit
    // -----------------------------------------------------------------------

    /// Build the `initialize` request.
    pub fn build_initialize_request(&mut self) -> String {
        self.state = LspClientState::Initializing;
        let params = serde_json::json!({
            "processId": std::process::id(),
            "rootUri": self.config.root_uri,
            "capabilities": {
                "textDocument": {
                    "completion": {
                        "completionItem": {
                            "snippetSupport": false
                        }
                    },
                    "hover": {
                        "contentFormat": ["plaintext", "markdown"]
                    },
                    "definition": {},
                    "references": {},
                    "publishDiagnostics": {
                        "relatedInformation": true
                    },
                    "synchronization": {
                        "didSave": true,
                        "willSave": false
                    }
                },
                "workspace": {
                    "symbol": {
                        "dynamicRegistration": false
                    }
                }
            },
            "clientInfo": {
                "name": "smart-code",
                "version": "0.1.0"
            }
        });
        self.format_request("initialize", Some(params))
    }

    /// Handle the initialize response and store server capabilities.
    pub fn handle_initialize_response(&mut self, response: &JsonRpcResponse) -> Result<(), String> {
        if let Some(err) = &response.error {
            self.state = LspClientState::Failed(err.message.clone());
            return Err(format!("initialize failed: {}", err.message));
        }
        if let Some(result) = &response.result {
            self.server_capabilities = result.get("capabilities").cloned();
        }
        Ok(())
    }

    /// Build the `initialized` notification (must be sent after initialize response).
    pub fn build_initialized_notification(&mut self) -> String {
        self.state = LspClientState::Ready;
        Self::format_notification("initialized", Some(serde_json::json!({})))
    }

    /// Build the `shutdown` request.
    pub fn build_shutdown_request(&mut self) -> String {
        self.state = LspClientState::ShuttingDown;
        self.format_request("shutdown", None)
    }

    /// Build the `exit` notification.
    pub fn build_exit_notification(&mut self) -> String {
        self.state = LspClientState::Disconnected;
        Self::format_notification("exit", None)
    }

    /// Full restart sequence: returns (shutdown_request, exit_notification, initialize_request).
    pub fn build_restart_sequence(&mut self) -> (String, String, String) {
        let shutdown = self.build_shutdown_request();
        // Simulate receiving the shutdown response (clear pending)
        let exit = self.build_exit_notification();
        self.diagnostics.clear_all();
        self.server_capabilities = None;
        let init = self.build_initialize_request();
        (shutdown, exit, init)
    }

    // -----------------------------------------------------------------------
    // Document synchronization
    // -----------------------------------------------------------------------

    /// Build a `textDocument/didOpen` notification.
    pub fn build_did_open(&mut self, uri: &str, language_id: &str, text: &str) -> String {
        let version = self.documents.open(uri);
        let params = serde_json::json!({
            "textDocument": {
                "uri": uri,
                "languageId": language_id,
                "version": version,
                "text": text
            }
        });
        Self::format_notification("textDocument/didOpen", Some(params))
    }

    /// Build a `textDocument/didChange` notification (full content sync).
    pub fn build_did_change(&mut self, uri: &str, new_text: &str) -> String {
        let version = self.documents.bump(uri);
        let params = serde_json::json!({
            "textDocument": {
                "uri": uri,
                "version": version
            },
            "contentChanges": [
                { "text": new_text }
            ]
        });
        Self::format_notification("textDocument/didChange", Some(params))
    }

    /// Build a `textDocument/didClose` notification.
    pub fn build_did_close(&mut self, uri: &str) -> String {
        self.documents.close(uri);
        self.diagnostics.clear(uri);
        let params = serde_json::json!({
            "textDocument": { "uri": uri }
        });
        Self::format_notification("textDocument/didClose", Some(params))
    }

    /// Build a `textDocument/didSave` notification.
    pub fn build_did_save(&mut self, uri: &str, text: Option<&str>) -> String {
        let mut params = serde_json::json!({
            "textDocument": { "uri": uri }
        });
        if let Some(t) = text {
            params["text"] = serde_json::Value::String(t.to_string());
        }
        Self::format_notification("textDocument/didSave", Some(params))
    }

    // -----------------------------------------------------------------------
    // Feature requests
    // -----------------------------------------------------------------------

    /// Build a `textDocument/hover` request.
    pub fn build_hover_request(&mut self, uri: &str, line: u32, character: u32) -> String {
        let params = serde_json::json!({
            "textDocument": { "uri": uri },
            "position": { "line": line, "character": character }
        });
        self.format_request("textDocument/hover", Some(params))
    }

    /// Build a `textDocument/completion` request.
    pub fn build_completion_request(&mut self, uri: &str, line: u32, character: u32) -> String {
        let params = serde_json::json!({
            "textDocument": { "uri": uri },
            "position": { "line": line, "character": character }
        });
        self.format_request("textDocument/completion", Some(params))
    }

    /// Build a `textDocument/definition` request.
    pub fn build_definition_request(&mut self, uri: &str, line: u32, character: u32) -> String {
        let params = serde_json::json!({
            "textDocument": { "uri": uri },
            "position": { "line": line, "character": character }
        });
        self.format_request("textDocument/definition", Some(params))
    }

    /// Build a `textDocument/references` request.
    pub fn build_references_request(
        &mut self,
        uri: &str,
        line: u32,
        character: u32,
        include_declaration: bool,
    ) -> String {
        let params = serde_json::json!({
            "textDocument": { "uri": uri },
            "position": { "line": line, "character": character },
            "context": { "includeDeclaration": include_declaration }
        });
        self.format_request("textDocument/references", Some(params))
    }

    /// Build a `workspace/symbol` request.
    pub fn build_workspace_symbol_request(&mut self, query: &str) -> String {
        let params = serde_json::json!({
            "query": query
        });
        self.format_request("workspace/symbol", Some(params))
    }

    /// Build a `textDocument/formatting` request.
    pub fn build_formatting_request(&mut self, uri: &str, tab_size: u32, insert_spaces: bool) -> String {
        let params = serde_json::json!({
            "textDocument": { "uri": uri },
            "options": {
                "tabSize": tab_size,
                "insertSpaces": insert_spaces
            }
        });
        self.format_request("textDocument/formatting", Some(params))
    }

    /// Build a `textDocument/codeAction` request.
    pub fn build_code_action_request(&mut self, uri: &str, range: Range) -> String {
        let params = serde_json::json!({
            "textDocument": { "uri": uri },
            "range": {
                "start": { "line": range.start.line, "character": range.start.character },
                "end": { "line": range.end.line, "character": range.end.character }
            },
            "context": { "diagnostics": [] }
        });
        self.format_request("textDocument/codeAction", Some(params))
    }

    // -----------------------------------------------------------------------
    // Response parsing helpers
    // -----------------------------------------------------------------------

    /// Parse hover response content from a successful hover result.
    pub fn parse_hover_result(result: &serde_json::Value) -> Option<String> {
        if result.is_null() {
            return None;
        }
        let contents = result.get("contents")?;
        // contents can be a string, MarkupContent, or MarkedString
        if let Some(s) = contents.as_str() {
            return Some(s.to_string());
        }
        if let Some(val) = contents.get("value") {
            return val.as_str().map(String::from);
        }
        // MarkedString array
        if let Some(arr) = contents.as_array() {
            let parts: Vec<String> = arr
                .iter()
                .filter_map(|item| {
                    item.as_str()
                        .map(String::from)
                        .or_else(|| item.get("value")?.as_str().map(String::from))
                })
                .collect();
            if !parts.is_empty() {
                return Some(parts.join("\n\n"));
            }
        }
        None
    }

    /// Parse completion items from a completion response.
    pub fn parse_completion_result(result: &serde_json::Value) -> Vec<CompletionItem> {
        let items = if let Some(arr) = result.as_array() {
            arr.clone()
        } else if let Some(arr) = result.get("items").and_then(|v| v.as_array()) {
            arr.clone()
        } else {
            return Vec::new();
        };

        items
            .iter()
            .filter_map(|item| {
                let label = item.get("label")?.as_str()?.to_string();
                let kind = item.get("kind").and_then(|k| k.as_i64());
                let detail = item
                    .get("detail")
                    .and_then(|d| d.as_str())
                    .map(String::from);
                let insert_text = item
                    .get("insertText")
                    .and_then(|t| t.as_str())
                    .map(String::from);
                Some(CompletionItem {
                    label,
                    kind,
                    detail,
                    insert_text,
                })
            })
            .collect()
    }

    /// Parse definition locations from a definition response.
    pub fn parse_definition_result(result: &serde_json::Value) -> Vec<Location> {
        if result.is_null() {
            return Vec::new();
        }
        // Can be a single Location, an array of Locations, or an array of LocationLinks
        let arr = if result.is_array() {
            result.as_array().unwrap().clone()
        } else {
            vec![result.clone()]
        };

        arr.iter()
            .filter_map(|loc| {
                let uri = loc
                    .get("uri")
                    .or_else(|| loc.get("targetUri"))
                    .and_then(|u| u.as_str())
                    .map(String::from)?;
                let range_val = loc
                    .get("range")
                    .or_else(|| loc.get("targetRange"))?;
                let start = range_val.get("start")?;
                let end = range_val.get("end")?;
                let range = Range::new(
                    Position::new(
                        start.get("line")?.as_u64()? as u32,
                        start.get("character")?.as_u64()? as u32,
                    ),
                    Position::new(
                        end.get("line")?.as_u64()? as u32,
                        end.get("character")?.as_u64()? as u32,
                    ),
                );
                Some(Location { uri, range })
            })
            .collect()
    }

    // -----------------------------------------------------------------------
    // Accessors
    // -----------------------------------------------------------------------

    /// Return a reference to the configuration.
    pub fn config(&self) -> &LspConfig {
        &self.config
    }

    /// Return the number of pending requests.
    pub fn pending_count(&self) -> usize {
        self.pending_requests.len()
    }

    /// Return a reference to the diagnostics store.
    pub fn diagnostics(&self) -> &DiagnosticsStore {
        &self.diagnostics
    }

    /// Return a mutable reference to the diagnostics store.
    pub fn diagnostics_mut(&mut self) -> &mut DiagnosticsStore {
        &mut self.diagnostics
    }

    /// Return a reference to the document version tracker.
    pub fn documents(&self) -> &DocumentVersionTracker {
        &self.documents
    }

    /// Return the stored server capabilities, if available.
    pub fn server_capabilities(&self) -> Option<&serde_json::Value> {
        self.server_capabilities.as_ref()
    }
}

/// A parsed completion item.
#[derive(Debug, Clone)]
pub struct CompletionItem {
    pub label: String,
    pub kind: Option<i64>,
    pub detail: Option<String>,
    pub insert_text: Option<String>,
}

// ---------------------------------------------------------------------------
// Detect language ID from file extension
// ---------------------------------------------------------------------------

/// Infer an LSP language ID from a file extension.
pub fn language_id_from_extension(ext: &str) -> &str {
    match ext {
        "rs" => "rust",
        "py" => "python",
        "js" | "mjs" | "cjs" => "javascript",
        "ts" | "mts" | "cts" => "typescript",
        "jsx" => "javascriptreact",
        "tsx" => "typescriptreact",
        "go" => "go",
        "java" => "java",
        "c" | "h" => "c",
        "cpp" | "cc" | "cxx" | "hpp" => "cpp",
        "rb" => "ruby",
        "swift" => "swift",
        "toml" => "toml",
        "json" => "json",
        "yaml" | "yml" => "yaml",
        "md" => "markdown",
        "html" | "htm" => "html",
        "css" => "css",
        "sh" | "bash" | "zsh" => "shellscript",
        _ => "plaintext",
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_config() -> LspConfig {
        LspConfig::new("rust-analyzer", "file:///workspace")
    }

    #[test]
    fn test_new_client_is_disconnected() {
        let client = LspClient::new(sample_config());
        assert_eq!(*client.state(), LspClientState::Disconnected);
        assert!(!client.is_ready());
    }

    #[test]
    fn test_set_state_ready() {
        let mut client = LspClient::new(sample_config());
        client.set_state(LspClientState::Ready);
        assert!(client.is_ready());
    }

    #[test]
    fn test_request_id_increments() {
        let client = LspClient::new(sample_config());
        let id1 = client.next_request_id();
        let id2 = client.next_request_id();
        assert_eq!(id2, id1 + 1);
    }

    #[test]
    fn test_supports_capability() {
        let client = LspClient::new(sample_config());
        assert!(client.supports_capability("completion"));
        assert!(client.supports_capability("hover"));
        assert!(!client.supports_capability("formatting"));
        assert!(!client.supports_capability("nonexistent"));
        assert!(client.supports_capability("workspace_symbols"));
    }

    #[test]
    fn test_format_request_json() {
        let mut client = LspClient::new(sample_config());
        let json = client.format_request(
            "textDocument/completion",
            Some(serde_json::json!({"textDocument": {"uri": "file:///test.rs"}})),
        );
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["jsonrpc"], "2.0");
        assert_eq!(parsed["method"], "textDocument/completion");
        assert!(parsed["id"].is_number());
        assert_eq!(client.pending_count(), 1);
    }

    #[test]
    fn test_parse_response_success() {
        let mut client = LspClient::new(sample_config());
        let json = client.format_request("initialize", None);
        let req: JsonRpcRequest = serde_json::from_str(&json).unwrap();

        let response_json = serde_json::json!({
            "jsonrpc": "2.0",
            "id": req.id,
            "result": {"capabilities": {}}
        });
        let (method, resp) = client
            .parse_response(&response_json.to_string())
            .unwrap();
        assert_eq!(method, "initialize");
        assert!(resp.result.is_some());
        assert!(resp.error.is_none());
        assert_eq!(client.pending_count(), 0);
    }

    #[test]
    fn test_parse_response_unknown_id() {
        let mut client = LspClient::new(sample_config());
        let response_json = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 9999,
            "result": null
        });
        let result = client.parse_response(&response_json.to_string());
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("no pending request"));
    }

    #[test]
    fn test_parse_response_invalid_json() {
        let mut client = LspClient::new(sample_config());
        let result = client.parse_response("not json");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("parse error"));
    }

    #[test]
    fn test_config_builder() {
        let caps = LspCapabilities {
            completion: false,
            hover: false,
            definition: true,
            references: false,
            diagnostics: false,
            formatting: true,
            workspace_symbols: false,
            rename: true,
            code_action: false,
        };
        let config = LspConfig::new("gopls", "file:///go-project")
            .with_args(vec!["--verbose".into()])
            .with_capabilities(caps);
        assert_eq!(config.server_command, "gopls");
        assert_eq!(config.args, vec!["--verbose"]);
        assert!(config.capabilities.formatting);
        assert!(!config.capabilities.completion);
        assert!(config.capabilities.rename);
    }

    #[test]
    fn test_build_initialize_request() {
        let mut client = LspClient::new(sample_config());
        let json = client.build_initialize_request();
        assert_eq!(*client.state(), LspClientState::Initializing);
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["method"], "initialize");
        assert!(parsed["params"]["rootUri"].is_string());
        assert!(parsed["params"]["capabilities"].is_object());
        assert_eq!(client.pending_count(), 1);
    }

    #[test]
    fn test_initialize_then_initialized() {
        let mut client = LspClient::new(sample_config());
        let req_json = client.build_initialize_request();
        let req: JsonRpcRequest = serde_json::from_str(&req_json).unwrap();

        // Simulate server response
        let resp_json = serde_json::json!({
            "jsonrpc": "2.0",
            "id": req.id,
            "result": {
                "capabilities": {
                    "completionProvider": {},
                    "hoverProvider": true
                }
            }
        });
        let (_, resp) = client.parse_response(&resp_json.to_string()).unwrap();
        client.handle_initialize_response(&resp).unwrap();
        assert!(client.server_capabilities().is_some());

        let notif = client.build_initialized_notification();
        assert!(client.is_ready());
        let parsed: serde_json::Value = serde_json::from_str(&notif).unwrap();
        assert_eq!(parsed["method"], "initialized");
        // Notifications have no id
        assert!(parsed.get("id").is_none());
    }

    #[test]
    fn test_initialize_error_response() {
        let mut client = LspClient::new(sample_config());
        let resp = JsonRpcResponse {
            jsonrpc: "2.0".into(),
            id: 1,
            result: None,
            error: Some(JsonRpcError {
                code: error_codes::INTERNAL_ERROR,
                message: "init failed".into(),
                data: None,
            }),
        };
        let err = client.handle_initialize_response(&resp);
        assert!(err.is_err());
        assert_eq!(
            *client.state(),
            LspClientState::Failed("init failed".into())
        );
    }

    #[test]
    fn test_shutdown_and_exit() {
        let mut client = LspClient::new(sample_config());
        client.set_state(LspClientState::Ready);

        let shutdown = client.build_shutdown_request();
        assert_eq!(*client.state(), LspClientState::ShuttingDown);
        let parsed: serde_json::Value = serde_json::from_str(&shutdown).unwrap();
        assert_eq!(parsed["method"], "shutdown");

        let exit = client.build_exit_notification();
        assert_eq!(*client.state(), LspClientState::Disconnected);
        let parsed: serde_json::Value = serde_json::from_str(&exit).unwrap();
        assert_eq!(parsed["method"], "exit");
    }

    #[test]
    fn test_did_open_close() {
        let mut client = LspClient::new(sample_config());
        client.set_state(LspClientState::Ready);

        let open = client.build_did_open("file:///test.rs", "rust", "fn main() {}");
        let parsed: serde_json::Value = serde_json::from_str(&open).unwrap();
        assert_eq!(parsed["method"], "textDocument/didOpen");
        assert_eq!(parsed["params"]["textDocument"]["version"], 1);
        assert!(client.documents().is_open("file:///test.rs"));

        let close = client.build_did_close("file:///test.rs");
        let parsed: serde_json::Value = serde_json::from_str(&close).unwrap();
        assert_eq!(parsed["method"], "textDocument/didClose");
        assert!(!client.documents().is_open("file:///test.rs"));
    }

    #[test]
    fn test_did_change_bumps_version() {
        let mut client = LspClient::new(sample_config());
        client.build_did_open("file:///f.rs", "rust", "v1");
        let change = client.build_did_change("file:///f.rs", "v2");
        let parsed: serde_json::Value = serde_json::from_str(&change).unwrap();
        assert_eq!(parsed["params"]["textDocument"]["version"], 2);
        assert_eq!(client.documents().version("file:///f.rs"), Some(2));
    }

    #[test]
    fn test_hover_request() {
        let mut client = LspClient::new(sample_config());
        let json = client.build_hover_request("file:///f.rs", 10, 5);
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["method"], "textDocument/hover");
        assert_eq!(parsed["params"]["position"]["line"], 10);
        assert_eq!(parsed["params"]["position"]["character"], 5);
    }

    #[test]
    fn test_completion_request() {
        let mut client = LspClient::new(sample_config());
        let json = client.build_completion_request("file:///f.rs", 3, 7);
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["method"], "textDocument/completion");
    }

    #[test]
    fn test_definition_request() {
        let mut client = LspClient::new(sample_config());
        let json = client.build_definition_request("file:///f.rs", 5, 10);
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["method"], "textDocument/definition");
    }

    #[test]
    fn test_workspace_symbol_request() {
        let mut client = LspClient::new(sample_config());
        let json = client.build_workspace_symbol_request("MyStruct");
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["method"], "workspace/symbol");
        assert_eq!(parsed["params"]["query"], "MyStruct");
    }

    #[test]
    fn test_wrap_with_header() {
        let body = r#"{"jsonrpc":"2.0","method":"exit"}"#;
        let wrapped = LspClient::wrap_with_header(body);
        assert!(wrapped.starts_with("Content-Length: "));
        assert!(wrapped.contains("\r\n\r\n"));
        let parts: Vec<&str> = wrapped.splitn(2, "\r\n\r\n").collect();
        let declared_len: usize = parts[0].trim_start_matches("Content-Length: ").parse().unwrap();
        assert_eq!(declared_len, parts[1].len());
    }

    #[test]
    fn test_parse_hover_result_string() {
        let result = serde_json::json!({ "contents": "fn main()" });
        assert_eq!(
            LspClient::parse_hover_result(&result),
            Some("fn main()".into())
        );
    }

    #[test]
    fn test_parse_hover_result_markup() {
        let result = serde_json::json!({
            "contents": { "kind": "markdown", "value": "**bold**" }
        });
        assert_eq!(
            LspClient::parse_hover_result(&result),
            Some("**bold**".into())
        );
    }

    #[test]
    fn test_parse_hover_result_null() {
        assert_eq!(
            LspClient::parse_hover_result(&serde_json::Value::Null),
            None
        );
    }

    #[test]
    fn test_parse_completion_result_array() {
        let result = serde_json::json!([
            { "label": "foo", "kind": 6, "detail": "fn foo()" },
            { "label": "bar" }
        ]);
        let items = LspClient::parse_completion_result(&result);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].label, "foo");
        assert_eq!(items[0].kind, Some(6));
        assert_eq!(items[0].detail, Some("fn foo()".into()));
        assert_eq!(items[1].label, "bar");
        assert!(items[1].kind.is_none());
    }

    #[test]
    fn test_parse_completion_result_list_object() {
        let result = serde_json::json!({
            "isIncomplete": false,
            "items": [
                { "label": "baz", "insertText": "baz()" }
            ]
        });
        let items = LspClient::parse_completion_result(&result);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].insert_text, Some("baz()".into()));
    }

    #[test]
    fn test_parse_definition_result_single() {
        let result = serde_json::json!({
            "uri": "file:///a.rs",
            "range": {
                "start": { "line": 10, "character": 0 },
                "end": { "line": 10, "character": 5 }
            }
        });
        let locs = LspClient::parse_definition_result(&result);
        assert_eq!(locs.len(), 1);
        assert_eq!(locs[0].uri, "file:///a.rs");
        assert_eq!(locs[0].range.start.line, 10);
    }

    #[test]
    fn test_parse_definition_result_null() {
        let locs = LspClient::parse_definition_result(&serde_json::Value::Null);
        assert!(locs.is_empty());
    }

    #[test]
    fn test_diagnostics_store() {
        let mut store = DiagnosticsStore::new();
        let diag = Diagnostic {
            uri: "file:///a.rs".into(),
            range: Range::new(Position::new(0, 0), Position::new(0, 5)),
            severity: DiagnosticSeverity::Error,
            message: "undefined variable".into(),
            source: Some("rustc".into()),
            code: Some("E0425".into()),
        };
        store.publish("file:///a.rs", vec![diag]);
        assert_eq!(store.error_count(), 1);
        assert_eq!(store.file_count(), 1);
        assert!(store.format_all()[0].contains("undefined variable"));

        store.clear("file:///a.rs");
        assert_eq!(store.error_count(), 0);
    }

    #[test]
    fn test_diagnostics_from_notification() {
        let mut client = LspClient::new(sample_config());
        let notif = JsonRpcNotification {
            jsonrpc: "2.0".into(),
            method: "textDocument/publishDiagnostics".into(),
            params: Some(serde_json::json!({
                "uri": "file:///b.rs",
                "diagnostics": [
                    {
                        "range": {
                            "start": { "line": 5, "character": 0 },
                            "end": { "line": 5, "character": 10 }
                        },
                        "severity": 2,
                        "message": "unused import",
                        "source": "rustc"
                    }
                ]
            })),
        };
        client.handle_notification(&notif);
        let diags = client.diagnostics().get("file:///b.rs");
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].severity, DiagnosticSeverity::Warning);
        assert_eq!(diags[0].message, "unused import");
    }

    #[test]
    fn test_document_version_tracker() {
        let mut tracker = DocumentVersionTracker::new();
        assert_eq!(tracker.open_count(), 0);
        let v = tracker.open("file:///a.rs");
        assert_eq!(v, 1);
        assert!(tracker.is_open("file:///a.rs"));
        let v2 = tracker.bump("file:///a.rs");
        assert_eq!(v2, 2);
        tracker.close("file:///a.rs");
        assert!(!tracker.is_open("file:///a.rs"));
    }

    #[test]
    fn test_language_id_from_extension() {
        assert_eq!(language_id_from_extension("rs"), "rust");
        assert_eq!(language_id_from_extension("py"), "python");
        assert_eq!(language_id_from_extension("tsx"), "typescriptreact");
        assert_eq!(language_id_from_extension("unknown"), "plaintext");
    }

    #[test]
    fn test_diagnostic_severity_label() {
        assert_eq!(DiagnosticSeverity::Error.label(), "error");
        assert_eq!(DiagnosticSeverity::Warning.label(), "warning");
        assert_eq!(DiagnosticSeverity::Information.label(), "info");
        assert_eq!(DiagnosticSeverity::Hint.label(), "hint");
    }

    #[test]
    fn test_diagnostic_format() {
        let d = Diagnostic {
            uri: "file:///x.rs".into(),
            range: Range::new(Position::new(9, 4), Position::new(9, 10)),
            severity: DiagnosticSeverity::Error,
            message: "type mismatch".into(),
            source: Some("rustc".into()),
            code: None,
        };
        let formatted = d.format();
        assert!(formatted.contains("error"));
        assert!(formatted.contains("[rustc]"));
        assert!(formatted.contains("10:5")); // 1-indexed
        assert!(formatted.contains("type mismatch"));
    }

    #[test]
    fn test_error_codes_constants() {
        assert_eq!(error_codes::PARSE_ERROR, -32700);
        assert_eq!(error_codes::METHOD_NOT_FOUND, -32601);
        assert_eq!(error_codes::REQUEST_CANCELLED, -32800);
    }

    #[test]
    fn test_restart_sequence() {
        let mut client = LspClient::new(sample_config());
        client.set_state(LspClientState::Ready);
        let (shutdown, exit, init) = client.build_restart_sequence();

        let s: serde_json::Value = serde_json::from_str(&shutdown).unwrap();
        assert_eq!(s["method"], "shutdown");
        let e: serde_json::Value = serde_json::from_str(&exit).unwrap();
        assert_eq!(e["method"], "exit");
        let i: serde_json::Value = serde_json::from_str(&init).unwrap();
        assert_eq!(i["method"], "initialize");
        assert_eq!(*client.state(), LspClientState::Initializing);
    }

    #[test]
    fn test_references_request() {
        let mut client = LspClient::new(sample_config());
        let json = client.build_references_request("file:///f.rs", 1, 2, true);
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["method"], "textDocument/references");
        assert_eq!(parsed["params"]["context"]["includeDeclaration"], true);
    }

    #[test]
    fn test_formatting_request() {
        let mut client = LspClient::new(sample_config());
        let json = client.build_formatting_request("file:///f.rs", 4, true);
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["method"], "textDocument/formatting");
        assert_eq!(parsed["params"]["options"]["tabSize"], 4);
    }

    #[test]
    fn test_did_save_with_text() {
        let mut client = LspClient::new(sample_config());
        let json = client.build_did_save("file:///f.rs", Some("saved content"));
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["method"], "textDocument/didSave");
        assert_eq!(parsed["params"]["text"], "saved content");
    }

    #[test]
    fn test_parse_notification_valid() {
        let raw = r#"{"jsonrpc":"2.0","method":"window/logMessage","params":{"type":3,"message":"hello"}}"#;
        let notif = LspClient::parse_notification(raw).unwrap();
        assert_eq!(notif.method, "window/logMessage");
    }

    #[test]
    fn test_parse_notification_invalid() {
        let result = LspClient::parse_notification("bad json");
        assert!(result.is_err());
    }

    #[test]
    fn test_diagnostics_count_at_severity() {
        let mut store = DiagnosticsStore::new();
        store.publish(
            "file:///a.rs",
            vec![
                Diagnostic {
                    uri: "file:///a.rs".into(),
                    range: Range::new(Position::new(0, 0), Position::new(0, 1)),
                    severity: DiagnosticSeverity::Error,
                    message: "e".into(),
                    source: None,
                    code: None,
                },
                Diagnostic {
                    uri: "file:///a.rs".into(),
                    range: Range::new(Position::new(1, 0), Position::new(1, 1)),
                    severity: DiagnosticSeverity::Warning,
                    message: "w".into(),
                    source: None,
                    code: None,
                },
                Diagnostic {
                    uri: "file:///a.rs".into(),
                    range: Range::new(Position::new(2, 0), Position::new(2, 1)),
                    severity: DiagnosticSeverity::Hint,
                    message: "h".into(),
                    source: None,
                    code: None,
                },
            ],
        );
        assert_eq!(store.error_count(), 1);
        assert_eq!(store.count_at_severity(DiagnosticSeverity::Warning), 2);
        assert_eq!(store.count_at_severity(DiagnosticSeverity::Hint), 3);
    }
}
