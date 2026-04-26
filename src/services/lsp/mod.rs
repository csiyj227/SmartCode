//! LSP client service
//!
//! Provides LSP protocol types, client state management, document
//! synchronization, hover/completion/definition request builders,
//! workspace symbol search, diagnostics collection and formatting,
//! server lifecycle management, and JSON-RPC 2.0 message serialization.

pub mod client;
pub mod diagnostic_registry;

pub use diagnostic_registry::{
    DiagnosticRegistry, DiagnosticEntry,
    DiagnosticSeverity as RegistryDiagnosticSeverity,
    DiagnosticSummary,
};

pub use client::{
    CompletionItem, Diagnostic, DiagnosticSeverity, DiagnosticsStore, DocumentVersionTracker,
    JsonRpcError, JsonRpcNotification, JsonRpcRequest, JsonRpcResponse, Location, LspCapabilities,
    LspClient, LspClientState, LspConfig, Position, Range, TextDocumentIdentifier,
    TextDocumentItem, VersionedTextDocumentIdentifier, error_codes, language_id_from_extension,
    parse_publish_diagnostics,
};
