//! Guard hooks for pre-execution validation
//!
//! Guards inspect a tool invocation context and decide whether to allow,
//! block, or require user confirmation before execution proceeds.

use serde_json::Value;

/// Decision returned by a guard after inspecting a context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuardDecision {
    /// Allow the operation to proceed
    Allow,
    /// Block the operation with a reason
    Block(String),
    /// Require explicit user confirmation
    RequireConfirmation(String),
}

/// Context provided to guards for evaluation.
#[derive(Debug, Clone)]
pub struct GuardContext {
    /// Name of the tool being invoked
    pub tool_name: String,
    /// Arguments passed to the tool
    pub arguments: Value,
    /// Whether the user has already confirmed this action
    pub user_confirmed: bool,
}

impl GuardContext {
    /// Create a new guard context.
    pub fn new(tool_name: impl Into<String>, arguments: Value) -> Self {
        Self {
            tool_name: tool_name.into(),
            arguments,
            user_confirmed: false,
        }
    }

    /// Mark this context as user-confirmed.
    pub fn with_confirmation(mut self) -> Self {
        self.user_confirmed = true;
        self
    }
}

/// Trait for pre-execution guard hooks.
pub trait Guard: Send + Sync {
    /// Evaluate whether the operation described by `ctx` should proceed.
    fn check(&self, ctx: &GuardContext) -> GuardDecision;

    /// A short name identifying this guard (for logging).
    fn name(&self) -> &str;
}

/// A chain of guards evaluated in order. The first non-Allow decision wins.
pub struct GuardChain {
    guards: Vec<Box<dyn Guard + Send + Sync>>,
}

impl GuardChain {
    /// Create an empty guard chain.
    pub fn new() -> Self {
        Self {
            guards: Vec::new(),
        }
    }

    /// Add a guard to the chain.
    pub fn add(&mut self, guard: Box<dyn Guard + Send + Sync>) {
        self.guards.push(guard);
    }

    /// Evaluate all guards in order. Returns the first non-Allow decision,
    /// or `Allow` if all guards pass.
    pub fn evaluate(&self, ctx: &GuardContext) -> GuardDecision {
        for guard in &self.guards {
            let decision = guard.check(ctx);
            if decision != GuardDecision::Allow {
                return decision;
            }
        }
        GuardDecision::Allow
    }

    /// Return the number of guards in the chain.
    pub fn len(&self) -> usize {
        self.guards.len()
    }

    /// Check whether the chain is empty.
    pub fn is_empty(&self) -> bool {
        self.guards.is_empty()
    }
}

impl Default for GuardChain {
    fn default() -> Self {
        Self::new()
    }
}

// ── Built-in guards ─────────────────────────────────────────────────

/// Blocks known dangerous shell commands (rm -rf /, etc.).
pub struct DangerousCommandGuard {
    blocked_patterns: Vec<String>,
}

impl DangerousCommandGuard {
    pub fn new() -> Self {
        Self {
            blocked_patterns: vec![
                "rm -rf /".into(),
                "mkfs".into(),
                "dd if=".into(),
                ":(){:|:&};:".into(),
            ],
        }
    }
}

impl Default for DangerousCommandGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl Guard for DangerousCommandGuard {
    fn check(&self, ctx: &GuardContext) -> GuardDecision {
        if ctx.tool_name != "bash" && ctx.tool_name != "shell" {
            return GuardDecision::Allow;
        }
        let command = ctx.arguments.get("command")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        for pattern in &self.blocked_patterns {
            if command.contains(pattern.as_str()) {
                return GuardDecision::Block(format!(
                    "dangerous command blocked: contains '{pattern}'"
                ));
            }
        }
        GuardDecision::Allow
    }

    fn name(&self) -> &str {
        "DangerousCommandGuard"
    }
}

/// Requires confirmation for file-system write operations outside the workspace.
pub struct FileSystemGuard {
    /// Allowed base paths
    allowed_paths: Vec<String>,
}

impl FileSystemGuard {
    pub fn new(allowed_paths: Vec<String>) -> Self {
        Self { allowed_paths }
    }
}

impl Guard for FileSystemGuard {
    fn check(&self, ctx: &GuardContext) -> GuardDecision {
        if ctx.user_confirmed {
            return GuardDecision::Allow;
        }
        let path = ctx.arguments.get("path")
            .or_else(|| ctx.arguments.get("file_path"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if path.is_empty() {
            return GuardDecision::Allow;
        }
        let is_allowed = self.allowed_paths.iter().any(|base| path.starts_with(base.as_str()));
        if is_allowed {
            GuardDecision::Allow
        } else {
            GuardDecision::RequireConfirmation(format!(
                "file operation outside allowed paths: {path}"
            ))
        }
    }

    fn name(&self) -> &str {
        "FileSystemGuard"
    }
}

/// Requires confirmation for any network-related tool invocations.
pub struct NetworkGuard;

impl NetworkGuard {
    pub fn new() -> Self {
        Self
    }
}

impl Default for NetworkGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl Guard for NetworkGuard {
    fn check(&self, ctx: &GuardContext) -> GuardDecision {
        if ctx.user_confirmed {
            return GuardDecision::Allow;
        }
        let network_tools = ["curl", "wget", "fetch", "http_request"];
        if network_tools.contains(&ctx.tool_name.as_str()) {
            GuardDecision::RequireConfirmation(format!(
                "network access via tool '{}'",
                ctx.tool_name
            ))
        } else {
            GuardDecision::Allow
        }
    }

    fn name(&self) -> &str {
        "NetworkGuard"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_guard_chain_all_allow() {
        let chain = GuardChain::new();
        let ctx = GuardContext::new("bash", json!({"command": "ls"}));
        assert_eq!(chain.evaluate(&ctx), GuardDecision::Allow);
    }

    #[test]
    fn test_dangerous_command_guard_blocks() {
        let guard = DangerousCommandGuard::new();
        let ctx = GuardContext::new("bash", json!({"command": "rm -rf / --no-preserve-root"}));
        match guard.check(&ctx) {
            GuardDecision::Block(msg) => assert!(msg.contains("rm -rf /")),
            other => panic!("expected Block, got {:?}", other),
        }
    }

    #[test]
    fn test_dangerous_command_guard_allows_safe() {
        let guard = DangerousCommandGuard::new();
        let ctx = GuardContext::new("bash", json!({"command": "ls -la"}));
        assert_eq!(guard.check(&ctx), GuardDecision::Allow);
    }

    #[test]
    fn test_filesystem_guard_outside_allowed() {
        let guard = FileSystemGuard::new(vec!["/workspace".into()]);
        let ctx = GuardContext::new("write", json!({"path": "/etc/passwd"}));
        match guard.check(&ctx) {
            GuardDecision::RequireConfirmation(msg) => {
                assert!(msg.contains("/etc/passwd"));
            }
            other => panic!("expected RequireConfirmation, got {:?}", other),
        }
    }

    #[test]
    fn test_filesystem_guard_inside_allowed() {
        let guard = FileSystemGuard::new(vec!["/workspace".into()]);
        let ctx = GuardContext::new("write", json!({"path": "/workspace/src/main.rs"}));
        assert_eq!(guard.check(&ctx), GuardDecision::Allow);
    }

    #[test]
    fn test_network_guard_requires_confirmation() {
        let guard = NetworkGuard::new();
        let ctx = GuardContext::new("curl", json!({"url": "https://example.com"}));
        match guard.check(&ctx) {
            GuardDecision::RequireConfirmation(msg) => {
                assert!(msg.contains("curl"));
            }
            other => panic!("expected RequireConfirmation, got {:?}", other),
        }
    }

    #[test]
    fn test_network_guard_allows_with_confirmation() {
        let guard = NetworkGuard::new();
        let ctx = GuardContext::new("curl", json!({"url": "https://example.com"}))
            .with_confirmation();
        assert_eq!(guard.check(&ctx), GuardDecision::Allow);
    }

    #[test]
    fn test_chain_stops_at_first_block() {
        let mut chain = GuardChain::new();
        chain.add(Box::new(DangerousCommandGuard::new()));
        chain.add(Box::new(NetworkGuard::new()));
        let ctx = GuardContext::new("bash", json!({"command": "rm -rf /"}));
        match chain.evaluate(&ctx) {
            GuardDecision::Block(_) => {}
            other => panic!("expected Block, got {:?}", other),
        }
    }
}
