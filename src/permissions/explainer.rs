use super::evaluator::{PermissionContext, PermissionDecision};
use super::rules::PermissionRule;

/// Explains why a permission decision was made.
pub struct PermissionExplainer;

impl PermissionExplainer {
    /// Generate a human-readable explanation for a permission decision.
    pub fn explain(
        tool_name: &str,
        decision: &PermissionDecision,
        context: &PermissionContext,
    ) -> String {
        match decision {
            PermissionDecision::Allow => {
                format!(
                    "Allowed: {} is permitted by current mode ({:?})",
                    tool_name, context.mode
                )
            }
            PermissionDecision::Deny => {
                format!(
                    "Denied: {} is not allowed. Reason: {}",
                    tool_name,
                    Self::find_deny_reason(tool_name, context)
                )
            }
            PermissionDecision::Ask { reason } => {
                format!("Needs approval: {} - {}", tool_name, reason)
            }
        }
    }

    fn find_deny_reason(tool_name: &str, context: &PermissionContext) -> String {
        for rule in &context.rules {
            if Self::rule_matches(rule, tool_name) {
                return format!("Matched rule: {:?}", rule);
            }
        }
        "Default deny in current permission mode".to_string()
    }

    fn rule_matches(rule: &PermissionRule, tool_name: &str) -> bool {
        rule.tool_name == tool_name || rule.tool_name == "*"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::mode::PermissionMode;

    #[test]
    fn test_explain_allow() {
        let ctx = PermissionContext::new(PermissionMode::Bypass);
        let msg = PermissionExplainer::explain("Bash", &PermissionDecision::Allow, &ctx);
        assert!(msg.contains("Allowed"));
        assert!(msg.contains("Bash"));
    }

    #[test]
    fn test_explain_deny() {
        let ctx = PermissionContext::new(PermissionMode::Default);
        let msg = PermissionExplainer::explain("Bash", &PermissionDecision::Deny, &ctx);
        assert!(msg.contains("Denied"));
        assert!(msg.contains("Default deny"));
    }

    #[test]
    fn test_explain_ask() {
        let ctx = PermissionContext::new(PermissionMode::Default);
        let decision = PermissionDecision::Ask {
            reason: "risky command".to_string(),
        };
        let msg = PermissionExplainer::explain("Bash", &decision, &ctx);
        assert!(msg.contains("Needs approval"));
        assert!(msg.contains("risky command"));
    }
}
