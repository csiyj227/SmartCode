use async_trait::async_trait;
use serde_json::Value;

use super::result::ToolResult;
use crate::agent::context::ToolUseContext;
use crate::permissions::PermissionDecision;

/// Core tool abstraction. Every capability (file ops, shell, search, agent
/// collaboration) implements this trait.
///
/// Design: Fail-Closed defaults — new tools are assumed unsafe until
/// explicitly marked otherwise.
#[async_trait]
pub trait Tool: Send + Sync {
    // ── Identity ──

    /// Primary tool name (used in API tool definitions).
    fn name(&self) -> &str;

    /// Backward-compatible aliases.
    fn aliases(&self) -> Vec<&str> {
        vec![]
    }

    /// Description shown to the model.
    fn description(&self) -> &str;

    /// Full prompt text injected into system prompt.
    fn prompt(&self) -> String {
        self.description().to_string()
    }

    /// Keywords for tool search/discovery.
    fn search_hint(&self) -> Option<&str> {
        None
    }

    // ── Schema ──

    /// JSON Schema for input validation.
    fn input_schema(&self) -> Value;

    /// Maximum result size in chars before persisting to disk.
    fn max_result_size_chars(&self) -> usize {
        30_000
    }

    // ── Execution ──

    /// Execute the tool with the given input.
    async fn call(
        &self,
        input: Value,
        context: &ToolUseContext,
    ) -> anyhow::Result<ToolResult>;

    /// Pre-execution input validation. Return Err to block execution.
    async fn validate_input(
        &self,
        _input: &Value,
        _context: &ToolUseContext,
    ) -> anyhow::Result<()> {
        Ok(())
    }

    /// Check tool-specific permissions. Called before the global permission
    /// pipeline.
    async fn check_permissions(
        &self,
        _input: &Value,
        _context: &ToolUseContext,
    ) -> PermissionDecision {
        PermissionDecision::Allow
    }

    // ── Safety Properties (Fail-Closed defaults) ──

    /// Is this tool read-only? Read-only tools can be cached and run concurrently.
    /// Default: false (assume writes).
    fn is_read_only(&self, _input: &Value) -> bool {
        false
    }

    /// Is this tool destructive (irreversible)?
    /// Default: false.
    fn is_destructive(&self, _input: &Value) -> bool {
        false
    }

    /// Can this tool be run concurrently with other tools?
    /// Default: false (assume exclusive access needed).
    fn is_concurrency_safe(&self, _input: &Value) -> bool {
        false
    }

    /// Is this tool currently enabled?
    fn is_enabled(&self) -> bool {
        true
    }

    // ── Interrupt Behavior ──

    /// What happens when the user interrupts this tool?
    fn interrupt_behavior(&self) -> InterruptBehavior {
        InterruptBehavior::Cancel
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InterruptBehavior {
    /// Cancel the tool execution immediately.
    Cancel,
    /// Block until the tool finishes.
    Block,
}
