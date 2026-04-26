use std::collections::HashMap;

/// Policy controlling whether a tool call requires user approval.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalPolicy {
    /// Automatically approve all tool calls.
    AutoApprove,
    /// Ask the user once per tool; remember the decision for the session.
    AskOnce,
    /// Ask the user every time a tool is invoked.
    AskAlways,
    /// Deny all tool calls unconditionally.
    Deny,
}

impl Default for ApprovalPolicy {
    fn default() -> Self {
        Self::AskOnce
    }
}

impl std::fmt::Display for ApprovalPolicy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AutoApprove => write!(f, "AutoApprove"),
            Self::AskOnce => write!(f, "AskOnce"),
            Self::AskAlways => write!(f, "AskAlways"),
            Self::Deny => write!(f, "Deny"),
        }
    }
}

/// The result of an approval check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApprovalResult {
    /// The call is approved and may proceed.
    Approved,
    /// The user must be prompted for approval.
    NeedsApproval { reason: String },
    /// The call is denied and must not proceed.
    Denied { reason: String },
}

/// A recorded decision for a specific tool on a specific server.
#[derive(Debug, Clone)]
#[allow(dead_code)]
struct Decision {
    tool_name: String,
    server_name: String,
    approved: bool,
}

/// Manages tool-call approval state for a single session.
///
/// Holds per-server policies and remembers per-tool decisions so that
/// `AskOnce` only prompts the user on the first invocation.
#[derive(Debug)]
pub struct ApprovalManager {
    /// Per-server approval policy.
    server_policies: HashMap<String, ApprovalPolicy>,
    /// Default policy for servers without an explicit entry.
    default_policy: ApprovalPolicy,
    /// Session-level decision memory: key = "server::tool".
    decisions: HashMap<String, Decision>,
}

impl ApprovalManager {
    /// Create a new manager with the given default policy.
    pub fn new(default_policy: ApprovalPolicy) -> Self {
        Self {
            server_policies: HashMap::new(),
            default_policy,
            decisions: HashMap::new(),
        }
    }

    /// Set the approval policy for a specific server, overriding the default.
    pub fn set_server_policy(&mut self, server_name: &str, policy: ApprovalPolicy) {
        self.server_policies.insert(server_name.to_string(), policy);
    }

    /// Return the effective policy for the given server.
    pub fn get_policy_for_server(&self, server_name: &str) -> ApprovalPolicy {
        self.server_policies
            .get(server_name)
            .copied()
            .unwrap_or(self.default_policy)
    }

    /// Check whether a tool call should be approved, needs user input, or is denied.
    pub fn check_approval(&self, server_name: &str, tool_name: &str) -> ApprovalResult {
        let policy = self.get_policy_for_server(server_name);
        match policy {
            ApprovalPolicy::AutoApprove => ApprovalResult::Approved,
            ApprovalPolicy::Deny => ApprovalResult::Denied {
                reason: format!(
                    "Policy for server '{}' denies all tool calls",
                    server_name
                ),
            },
            ApprovalPolicy::AskAlways => ApprovalResult::NeedsApproval {
                reason: format!(
                    "Policy requires approval for every call to '{}' on '{}'",
                    tool_name, server_name
                ),
            },
            ApprovalPolicy::AskOnce => {
                let key = Self::decision_key(server_name, tool_name);
                match self.decisions.get(&key) {
                    Some(d) if d.approved => ApprovalResult::Approved,
                    Some(_) => ApprovalResult::Denied {
                        reason: format!(
                            "Tool '{}' on '{}' was previously denied this session",
                            tool_name, server_name
                        ),
                    },
                    None => ApprovalResult::NeedsApproval {
                        reason: format!(
                            "First call to '{}' on '{}' requires approval",
                            tool_name, server_name
                        ),
                    },
                }
            }
        }
    }

    /// Record the user's approval or denial for a tool so future checks can use it.
    pub fn record_decision(&mut self, server_name: &str, tool_name: &str, approved: bool) {
        let key = Self::decision_key(server_name, tool_name);
        self.decisions.insert(
            key,
            Decision {
                tool_name: tool_name.to_string(),
                server_name: server_name.to_string(),
                approved,
            },
        );
    }

    /// Clear all recorded decisions (e.g. on session reset).
    pub fn clear_decisions(&mut self) {
        self.decisions.clear();
    }

    /// Return the number of recorded decisions.
    pub fn decision_count(&self) -> usize {
        self.decisions.len()
    }

    /// Return the number of server-specific policy overrides.
    pub fn server_policy_count(&self) -> usize {
        self.server_policies.len()
    }

    // -- private helpers --

    fn decision_key(server_name: &str, tool_name: &str) -> String {
        format!("{}::{}", server_name, tool_name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_policy() {
        assert_eq!(ApprovalPolicy::default(), ApprovalPolicy::AskOnce);
    }

    #[test]
    fn test_auto_approve_always_approves() {
        let mgr = ApprovalManager::new(ApprovalPolicy::AutoApprove);
        let result = mgr.check_approval("srv", "tool");
        assert_eq!(result, ApprovalResult::Approved);
    }

    #[test]
    fn test_deny_always_denies() {
        let mgr = ApprovalManager::new(ApprovalPolicy::Deny);
        let result = mgr.check_approval("srv", "tool");
        assert!(matches!(result, ApprovalResult::Denied { .. }));
    }

    #[test]
    fn test_ask_always_needs_approval_every_time() {
        let mut mgr = ApprovalManager::new(ApprovalPolicy::AskAlways);
        // Even after recording an approval, AskAlways still asks.
        mgr.record_decision("srv", "tool", true);
        let result = mgr.check_approval("srv", "tool");
        assert!(matches!(result, ApprovalResult::NeedsApproval { .. }));
    }

    #[test]
    fn test_ask_once_remembers_approval() {
        let mut mgr = ApprovalManager::new(ApprovalPolicy::AskOnce);

        // First call needs approval.
        let result = mgr.check_approval("srv", "read_file");
        assert!(matches!(result, ApprovalResult::NeedsApproval { .. }));

        // Record approval.
        mgr.record_decision("srv", "read_file", true);
        let result = mgr.check_approval("srv", "read_file");
        assert_eq!(result, ApprovalResult::Approved);
    }

    #[test]
    fn test_ask_once_remembers_denial() {
        let mut mgr = ApprovalManager::new(ApprovalPolicy::AskOnce);
        mgr.record_decision("srv", "delete_all", false);
        let result = mgr.check_approval("srv", "delete_all");
        assert!(matches!(result, ApprovalResult::Denied { .. }));
    }

    #[test]
    fn test_server_specific_policy_overrides_default() {
        let mut mgr = ApprovalManager::new(ApprovalPolicy::AskOnce);
        mgr.set_server_policy("trusted", ApprovalPolicy::AutoApprove);

        // trusted server auto-approves
        assert_eq!(
            mgr.check_approval("trusted", "any_tool"),
            ApprovalResult::Approved,
        );
        // other servers still use default
        assert!(matches!(
            mgr.check_approval("untrusted", "any_tool"),
            ApprovalResult::NeedsApproval { .. },
        ));
    }

    #[test]
    fn test_get_policy_for_server_fallback() {
        let mgr = ApprovalManager::new(ApprovalPolicy::Deny);
        assert_eq!(mgr.get_policy_for_server("unknown"), ApprovalPolicy::Deny);
    }

    #[test]
    fn test_clear_decisions() {
        let mut mgr = ApprovalManager::new(ApprovalPolicy::AskOnce);
        mgr.record_decision("srv", "tool_a", true);
        mgr.record_decision("srv", "tool_b", false);
        assert_eq!(mgr.decision_count(), 2);

        mgr.clear_decisions();
        assert_eq!(mgr.decision_count(), 0);

        // After clearing, AskOnce should ask again.
        assert!(matches!(
            mgr.check_approval("srv", "tool_a"),
            ApprovalResult::NeedsApproval { .. },
        ));
    }

    #[test]
    fn test_policy_display() {
        assert_eq!(ApprovalPolicy::AutoApprove.to_string(), "AutoApprove");
        assert_eq!(ApprovalPolicy::AskOnce.to_string(), "AskOnce");
        assert_eq!(ApprovalPolicy::AskAlways.to_string(), "AskAlways");
        assert_eq!(ApprovalPolicy::Deny.to_string(), "Deny");
    }

    #[test]
    fn test_server_policy_count() {
        let mut mgr = ApprovalManager::new(ApprovalPolicy::AskOnce);
        assert_eq!(mgr.server_policy_count(), 0);
        mgr.set_server_policy("a", ApprovalPolicy::Deny);
        mgr.set_server_policy("b", ApprovalPolicy::AutoApprove);
        assert_eq!(mgr.server_policy_count(), 2);
    }
}
