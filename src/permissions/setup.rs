use super::rules::{PermissionRule, RuleBehavior, RuleSource};

/// Interactive permission setup for new sessions/projects.
pub struct PermissionSetup;

impl PermissionRule {
    /// Create an allow rule for a Bash command pattern.
    pub fn allow_bash(pattern: &str) -> Self {
        PermissionRule {
            source: RuleSource::Project,
            behavior: RuleBehavior::Allow,
            tool_name: "Bash".to_string(),
            rule_content: Some(pattern.to_string()),
        }
    }
}

impl PermissionSetup {
    /// Generate initial permission configuration based on project type.
    pub fn generate_defaults(project_type: &str) -> Vec<PermissionRule> {
        match project_type {
            "rust" => vec![
                PermissionRule::allow_bash("cargo *"),
                PermissionRule::allow_bash("rustc *"),
                PermissionRule::allow_bash("rustfmt *"),
            ],
            "node" | "javascript" | "typescript" => vec![
                PermissionRule::allow_bash("npm *"),
                PermissionRule::allow_bash("yarn *"),
                PermissionRule::allow_bash("pnpm *"),
                PermissionRule::allow_bash("node *"),
                PermissionRule::allow_bash("npx *"),
            ],
            "python" => vec![
                PermissionRule::allow_bash("python *"),
                PermissionRule::allow_bash("pip *"),
                PermissionRule::allow_bash("poetry *"),
                PermissionRule::allow_bash("pytest *"),
            ],
            "go" => vec![PermissionRule::allow_bash("go *")],
            _ => vec![],
        }
    }

    /// Suggest permission mode based on user experience.
    pub fn suggest_mode(is_experienced: bool) -> &'static str {
        if is_experienced {
            "auto"
        } else {
            "normal"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_defaults_rust() {
        let rules = PermissionSetup::generate_defaults("rust");
        assert_eq!(rules.len(), 3);
        assert!(rules[0].matches("Bash", Some("cargo build")));
        assert!(rules[1].matches("Bash", Some("rustc main.rs")));
    }

    #[test]
    fn test_generate_defaults_node() {
        let rules = PermissionSetup::generate_defaults("node");
        assert_eq!(rules.len(), 5);
        assert!(rules[0].matches("Bash", Some("npm install")));
    }

    #[test]
    fn test_generate_defaults_python() {
        let rules = PermissionSetup::generate_defaults("python");
        assert_eq!(rules.len(), 4);
        assert!(rules[0].matches("Bash", Some("python script.py")));
    }

    #[test]
    fn test_generate_defaults_go() {
        let rules = PermissionSetup::generate_defaults("go");
        assert_eq!(rules.len(), 1);
        assert!(rules[0].matches("Bash", Some("go build")));
    }

    #[test]
    fn test_generate_defaults_unknown() {
        let rules = PermissionSetup::generate_defaults("unknown");
        assert!(rules.is_empty());
    }

    #[test]
    fn test_suggest_mode_experienced() {
        assert_eq!(PermissionSetup::suggest_mode(true), "auto");
    }

    #[test]
    fn test_suggest_mode_not_experienced() {
        assert_eq!(PermissionSetup::suggest_mode(false), "normal");
    }

    #[test]
    fn test_allow_bash_helper() {
        let rule = PermissionRule::allow_bash("cargo test*");
        assert_eq!(rule.tool_name, "Bash");
        assert_eq!(rule.behavior, RuleBehavior::Allow);
        assert_eq!(rule.rule_content, Some("cargo test*".to_string()));
        assert!(rule.matches("Bash", Some("cargo test --lib")));
    }
}
