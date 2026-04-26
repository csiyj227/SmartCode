use std::collections::HashMap;

/// Risk level for a permission prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PromptRiskLevel {
    Low,
    Medium,
    High,
    Critical,
}

impl std::fmt::Display for PromptRiskLevel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Low => write!(f, "Low"),
            Self::Medium => write!(f, "Medium"),
            Self::High => write!(f, "High"),
            Self::Critical => write!(f, "Critical"),
        }
    }
}

/// User response to a permission prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionResponse {
    /// Allow this single invocation.
    Allow,
    /// Allow for the rest of the session.
    AllowSession,
    /// Always allow (persisted).
    AllowAlways,
    /// Deny this single invocation.
    Deny,
    /// Always deny (persisted).
    DenyAlways,
}

/// A permission prompt presented to the user.
#[derive(Debug, Clone)]
pub struct PermissionPrompt {
    pub tool_name: String,
    pub description: String,
    pub risk_level: PromptRiskLevel,
    pub details: HashMap<String, String>,
}

impl PermissionPrompt {
    /// Create a new permission prompt.
    pub fn new(tool_name: impl Into<String>, description: impl Into<String>) -> Self {
        let tool = tool_name.into();
        let desc = description.into();
        let risk_level = Self::assess_risk_from_tool(&tool);
        Self {
            tool_name: tool,
            description: desc,
            risk_level,
            details: HashMap::new(),
        }
    }

    /// Format the prompt for human-readable display.
    pub fn format_prompt(&self) -> String {
        let mut lines = Vec::new();
        lines.push(format!(
            "[{}] {} wants to use: {}",
            self.risk_level, self.tool_name, self.description
        ));
        if !self.details.is_empty() {
            lines.push("Details:".to_string());
            for (key, value) in &self.details {
                lines.push(format!("  {}: {}", key, value));
            }
        }
        lines.push("Allow? [y/n/a(lways)/s(ession)/d(eny always)]".to_string());
        lines.join("\n")
    }

    /// Assess risk level from tool name.
    pub fn assess_risk(tool: &str, args: &serde_json::Value) -> PromptRiskLevel {
        // Check args for high-risk indicators
        let args_str = args.to_string().to_lowercase();
        if args_str.contains("rm -rf")
            || args_str.contains("sudo")
            || args_str.contains("format")
            || args_str.contains("drop table")
        {
            return PromptRiskLevel::Critical;
        }
        if args_str.contains("delete")
            || args_str.contains("remove")
            || args_str.contains("push")
            || args_str.contains("publish")
        {
            return PromptRiskLevel::High;
        }
        // Fall back to tool-based classification.
        Self::assess_risk_from_tool(tool)
    }

    /// Format the details map as a string.
    pub fn format_details(&self) -> String {
        self.details
            .iter()
            .map(|(k, v)| format!("{}: {}", k, v))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Suggest a response based on risk level.
    pub fn suggested_response(&self) -> PermissionResponse {
        match self.risk_level {
            PromptRiskLevel::Low => PermissionResponse::AllowSession,
            PromptRiskLevel::Medium => PermissionResponse::Allow,
            PromptRiskLevel::High => PermissionResponse::Deny,
            PromptRiskLevel::Critical => PermissionResponse::Deny,
        }
    }

    /// Internal: determine risk from tool name alone.
    fn assess_risk_from_tool(tool: &str) -> PromptRiskLevel {
        match tool {
            "Read" | "FileRead" | "Glob" | "Grep" => PromptRiskLevel::Low,
            "Edit" | "FileEdit" | "Write" | "FileWrite" => PromptRiskLevel::Medium,
            "Bash" => PromptRiskLevel::High,
            _ => PromptRiskLevel::Medium,
        }
    }
}

/// Classify the risk of a tool call given the tool name and arguments.
pub fn classify_risk(tool: &str, args: &serde_json::Value) -> PromptRiskLevel {
    PermissionPrompt::assess_risk(tool, args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_prompt_new_sets_risk() {
        let p = PermissionPrompt::new("Bash", "Run a shell command");
        assert_eq!(p.risk_level, PromptRiskLevel::High);
        let p2 = PermissionPrompt::new("Read", "Read a file");
        assert_eq!(p2.risk_level, PromptRiskLevel::Low);
    }

    #[test]
    fn test_format_prompt_basic() {
        let p = PermissionPrompt::new("Edit", "Edit a source file");
        let formatted = p.format_prompt();
        assert!(formatted.contains("Edit"));
        assert!(formatted.contains("Medium"));
        assert!(formatted.contains("Allow?"));
    }

    #[test]
    fn test_format_prompt_with_details() {
        let mut p = PermissionPrompt::new("Bash", "Run command");
        p.details.insert("command".to_string(), "ls -la".to_string());
        let formatted = p.format_prompt();
        assert!(formatted.contains("command: ls -la"));
    }

    #[test]
    fn test_assess_risk_with_dangerous_args() {
        let risk = PermissionPrompt::assess_risk("Bash", &serde_json::json!({"command": "rm -rf /"}));
        assert_eq!(risk, PromptRiskLevel::Critical);

        let risk2 = PermissionPrompt::assess_risk("Bash", &serde_json::json!({"command": "git push"}));
        assert_eq!(risk2, PromptRiskLevel::High);
    }

    #[test]
    fn test_assess_risk_safe_tool() {
        let risk = PermissionPrompt::assess_risk("Read", &serde_json::json!({"path": "/tmp/a"}));
        assert_eq!(risk, PromptRiskLevel::Low);
    }

    #[test]
    fn test_suggested_response() {
        let low = PermissionPrompt::new("Read", "read");
        assert_eq!(low.suggested_response(), PermissionResponse::AllowSession);

        let high = PermissionPrompt::new("Bash", "cmd");
        assert_eq!(high.suggested_response(), PermissionResponse::Deny);
    }

    #[test]
    fn test_classify_risk_function() {
        assert_eq!(classify_risk("Read", &serde_json::json!({})), PromptRiskLevel::Low);
        assert_eq!(classify_risk("Bash", &serde_json::json!({"cmd": "sudo rm -rf /"})), PromptRiskLevel::Critical);
    }

    #[test]
    fn test_format_details_empty() {
        let p = PermissionPrompt::new("Edit", "edit");
        assert_eq!(p.format_details(), "");
    }

    #[test]
    fn test_risk_level_ordering() {
        assert!(PromptRiskLevel::Low < PromptRiskLevel::Medium);
        assert!(PromptRiskLevel::Medium < PromptRiskLevel::High);
        assert!(PromptRiskLevel::High < PromptRiskLevel::Critical);
    }

    #[test]
    fn test_permission_response_variants() {
        assert_ne!(PermissionResponse::Allow, PermissionResponse::Deny);
        assert_eq!(PermissionResponse::AllowAlways, PermissionResponse::AllowAlways);
    }
}
