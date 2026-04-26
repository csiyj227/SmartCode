use serde::{Deserialize, Serialize};

/// High-level permission mode for a session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PermissionMode {
    /// Default interactive mode: asks the user for approval.
    Default,
    /// Automatically accept file edits without prompting.
    AcceptEdits,
    /// Bypass all permission checks (dangerous).
    BypassAll,
    /// Read-only planning mode; no writes allowed.
    PlanOnly,
}

/// What action a permission rule prescribes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PermissionAction {
    Allow,
    Deny,
    Ask,
}

/// Scope at which a permission rule applies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PermissionScope {
    /// Applies only for the current session.
    Session,
    /// Applies to the current project.
    Project,
    /// Applies globally across all projects.
    Global,
}

/// A single permission rule matching a tool pattern to an action.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PermissionRule {
    /// Glob or exact pattern matching tool names (e.g. "bash*", "write").
    pub tool_pattern: String,
    /// The action to take when the pattern matches.
    pub action: PermissionAction,
    /// The scope of this rule.
    pub scope: PermissionScope,
}

/// A record of a permission rule change.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PermissionUpdate {
    /// The rule that was added or changed.
    pub rule: PermissionRule,
    /// Who or what triggered this update (e.g. "user", "hook:pre-tool").
    pub source: String,
    /// Unix timestamp (seconds) when the update occurred.
    pub timestamp: u64,
}

impl PermissionRule {
    /// Create a new permission rule.
    pub fn new(tool_pattern: &str, action: PermissionAction, scope: PermissionScope) -> Self {
        Self {
            tool_pattern: tool_pattern.to_string(),
            action,
            scope,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_permission_rule_creation() {
        let rule = PermissionRule::new("bash*", PermissionAction::Ask, PermissionScope::Project);
        assert_eq!(rule.tool_pattern, "bash*");
        assert_eq!(rule.action, PermissionAction::Ask);
        assert_eq!(rule.scope, PermissionScope::Project);
    }

    #[test]
    fn test_permission_mode_serialization() {
        let mode = PermissionMode::AcceptEdits;
        let json = serde_json::to_string(&mode).unwrap();
        let back: PermissionMode = serde_json::from_str(&json).unwrap();
        assert_eq!(back, mode);
    }

    #[test]
    fn test_permission_update() {
        let update = PermissionUpdate {
            rule: PermissionRule::new("write", PermissionAction::Allow, PermissionScope::Session),
            source: "user".to_string(),
            timestamp: 1234567890,
        };
        assert_eq!(update.source, "user");
        assert_eq!(update.rule.action, PermissionAction::Allow);
    }

    #[test]
    fn test_permission_scope_variants() {
        let scopes = vec![
            PermissionScope::Session,
            PermissionScope::Project,
            PermissionScope::Global,
        ];
        for scope in scopes {
            let json = serde_json::to_string(&scope).unwrap();
            let back: PermissionScope = serde_json::from_str(&json).unwrap();
            assert_eq!(back, scope);
        }
    }
}
