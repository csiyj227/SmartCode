use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PermissionRule {
    pub source: RuleSource,
    pub behavior: RuleBehavior,
    pub tool_name: String,
    /// Optional content pattern (e.g. "npm publish:*", "/etc/**").
    pub rule_content: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuleBehavior {
    Allow,
    Deny,
    Ask,
}

/// Where a permission rule comes from. Higher priority sources override lower.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuleSource {
    /// Organizational policy (highest priority, immutable).
    Policy = 7,
    /// User-level settings (~/.config/smart-code/settings.json).
    User = 6,
    /// Project-level settings (.smart-code/settings.json).
    Project = 5,
    /// Local overrides (.smart-code/local-settings.json).
    Local = 4,
    /// CLI argument (--allow, --deny).
    CliArg = 3,
    /// Dynamic command during session.
    Command = 2,
    /// Session-level (temporary).
    Session = 1,
}

impl PermissionRule {
    /// Does this rule match a given tool name and optional content?
    pub fn matches(&self, tool_name: &str, content: Option<&str>) -> bool {
        if self.tool_name != tool_name && !self.tool_name.ends_with('*') {
            return false;
        }

        // Wildcard tool match (e.g. "mcp__server*")
        if self.tool_name.ends_with('*') {
            let prefix = &self.tool_name[..self.tool_name.len() - 1];
            if !tool_name.starts_with(prefix) {
                return false;
            }
        }

        // Content match (if rule has content pattern)
        match (&self.rule_content, content) {
            (Some(pattern), Some(content)) => {
                if pattern.ends_with('*') {
                    let prefix = &pattern[..pattern.len() - 1];
                    content.starts_with(prefix)
                } else {
                    pattern == content
                }
            }
            (Some(_), None) => false,
            (None, _) => true, // Blanket rule matches everything
        }
    }
}

// ════════════════════════════════════════════════════════
// Extended Rule System
// ════════════════════════════════════════════════════════

/// Fine-grained action for extended rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuleAction {
    Allow,
    Deny,
    AskOnce,
    AskAlways,
}

/// Scope that determines when a rule is active.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuleScope {
    Session,
    Project,
    Global,
}

/// An extended permission rule with metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtendedPermissionRule {
    pub id: String,
    pub tool_pattern: String,
    pub path_pattern: Option<String>,
    pub action: RuleAction,
    pub scope: RuleScope,
    /// Unix timestamp when the rule was created.
    pub created_at: u64,
    /// Optional expiration timestamp.
    pub expires_at: Option<u64>,
    /// Human-readable description.
    pub description: Option<String>,
}

impl ExtendedPermissionRule {
    /// Check whether this rule has expired relative to the given timestamp.
    pub fn is_expired(&self, now: u64) -> bool {
        match self.expires_at {
            Some(exp) => now >= exp,
            None => false,
        }
    }
}

/// A collection of extended permission rules with a default action.
#[derive(Debug, Clone)]
pub struct PermissionRuleSet {
    rules: Vec<ExtendedPermissionRule>,
    pub default_action: RuleAction,
}

impl PermissionRuleSet {
    /// Create a new rule set with the given default action.
    pub fn new(default_action: RuleAction) -> Self {
        Self {
            rules: Vec::new(),
            default_action,
        }
    }

    /// Add a rule to the set.
    pub fn add_rule(&mut self, rule: ExtendedPermissionRule) {
        self.rules.push(rule);
    }

    /// Remove a rule by ID. Returns whether a rule was removed.
    pub fn remove_rule(&mut self, id: &str) -> bool {
        let before = self.rules.len();
        self.rules.retain(|r| r.id != id);
        self.rules.len() < before
    }

    /// Evaluate rules for a given tool and optional path.
    ///
    /// Returns the action of the first matching rule, or the default action.
    /// Expired rules are skipped.
    pub fn evaluate(&self, tool: &str, path: Option<&str>, now: u64) -> RuleAction {
        for rule in &self.rules {
            if rule.is_expired(now) {
                continue;
            }
            // Match tool pattern (exact or trailing wildcard).
            let tool_matches = if rule.tool_pattern.ends_with('*') {
                let prefix = &rule.tool_pattern[..rule.tool_pattern.len() - 1];
                tool.starts_with(prefix)
            } else {
                rule.tool_pattern == tool
            };
            if !tool_matches {
                continue;
            }
            // Match path pattern if present.
            let path_matches = match (&rule.path_pattern, path) {
                (Some(pattern), Some(p)) => {
                    if pattern.ends_with('*') {
                        let prefix = &pattern[..pattern.len() - 1];
                        p.starts_with(prefix)
                    } else {
                        pattern == p
                    }
                }
                (Some(_), None) => false,
                (None, _) => true,
            };
            if path_matches {
                return rule.action;
            }
        }
        self.default_action
    }

    /// Return all rules.
    pub fn list_rules(&self) -> &[ExtendedPermissionRule] {
        &self.rules
    }

    /// Remove all rules with session scope.
    pub fn clear_session_rules(&mut self) {
        self.rules.retain(|r| r.scope != RuleScope::Session);
    }

    /// Load rules from a JSON file (sync, returns error on failure).
    pub fn load_from_file(path: &std::path::Path) -> Result<Self, String> {
        let content = std::fs::read_to_string(path)
            .map_err(|e| format!("Failed to read rules file: {}", e))?;
        #[derive(Deserialize)]
        struct FileFormat {
            default_action: RuleAction,
            rules: Vec<ExtendedPermissionRule>,
        }
        let data: FileFormat = serde_json::from_str(&content)
            .map_err(|e| format!("Failed to parse rules file: {}", e))?;
        let mut set = Self::new(data.default_action);
        set.rules = data.rules;
        Ok(set)
    }

    /// Save rules to a JSON file (sync).
    pub fn save_to_file(&self, path: &std::path::Path) -> Result<(), String> {
        #[derive(Serialize)]
        struct FileFormat<'a> {
            default_action: RuleAction,
            rules: &'a [ExtendedPermissionRule],
        }
        let data = FileFormat {
            default_action: self.default_action,
            rules: &self.rules,
        };
        let json = serde_json::to_string_pretty(&data)
            .map_err(|e| format!("Failed to serialize rules: {}", e))?;
        std::fs::write(path, json)
            .map_err(|e| format!("Failed to write rules file: {}", e))?;
        Ok(())
    }

    /// Merge another rule set into this one. Duplicate IDs are skipped.
    pub fn merge_rules(&mut self, other: &PermissionRuleSet) {
        for rule in &other.rules {
            if !self.rules.iter().any(|r| r.id == rule.id) {
                self.rules.push(rule.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_rule(tool: &str, content: Option<&str>, behavior: RuleBehavior) -> PermissionRule {
        PermissionRule {
            tool_name: tool.to_string(),
            rule_content: content.map(|s| s.to_string()),
            behavior,
            source: RuleSource::User,
        }
    }

    fn make_ext_rule(id: &str, tool: &str, action: RuleAction) -> ExtendedPermissionRule {
        ExtendedPermissionRule {
            id: id.to_string(),
            tool_pattern: tool.to_string(),
            path_pattern: None,
            action,
            scope: RuleScope::Session,
            created_at: 1000,
            expires_at: None,
            description: None,
        }
    }

    #[test]
    fn test_exact_tool_match() {
        let rule = make_rule("Bash", None, RuleBehavior::Allow);
        assert!(rule.matches("Bash", None));
        assert!(rule.matches("Bash", Some("ls")));
        assert!(!rule.matches("Edit", None));
    }

    #[test]
    fn test_wildcard_tool_match() {
        let rule = make_rule("mcp__*", None, RuleBehavior::Allow);
        assert!(rule.matches("mcp__server1", None));
        assert!(rule.matches("mcp__other", Some("arg")));
        assert!(!rule.matches("Bash", None));
        assert!(!rule.matches("mcp_nounderscore", None));
    }

    #[test]
    fn test_exact_content_match() {
        let rule = make_rule("Bash", Some("npm test"), RuleBehavior::Allow);
        assert!(rule.matches("Bash", Some("npm test")));
        assert!(!rule.matches("Bash", Some("npm publish")));
        assert!(!rule.matches("Bash", None));
    }

    #[test]
    fn test_wildcard_content_match() {
        let rule = make_rule("Bash", Some("npm *"), RuleBehavior::Allow);
        assert!(rule.matches("Bash", Some("npm test")));
        assert!(rule.matches("Bash", Some("npm install")));
        assert!(!rule.matches("Bash", Some("cargo test")));
    }

    #[test]
    fn test_blanket_rule_matches_all_content() {
        let rule = make_rule("Bash", None, RuleBehavior::Allow);
        assert!(rule.matches("Bash", None));
        assert!(rule.matches("Bash", Some("anything")));
        assert!(rule.matches("Bash", Some("rm -rf /")));
    }

    #[test]
    fn test_content_rule_requires_content() {
        let rule = make_rule("Bash", Some("npm test"), RuleBehavior::Allow);
        assert!(!rule.matches("Bash", None));
    }

    #[test]
    fn test_rule_source_ordering() {
        assert!(RuleSource::Policy > RuleSource::User);
        assert!(RuleSource::User > RuleSource::Project);
        assert!(RuleSource::Project > RuleSource::Local);
        assert!(RuleSource::Local > RuleSource::CliArg);
        assert!(RuleSource::CliArg > RuleSource::Command);
        assert!(RuleSource::Command > RuleSource::Session);
    }

    #[test]
    fn test_rule_behavior_variants() {
        let allow = make_rule("Bash", None, RuleBehavior::Allow);
        let deny = make_rule("Bash", None, RuleBehavior::Deny);
        let ask = make_rule("Bash", None, RuleBehavior::Ask);
        assert_eq!(allow.behavior, RuleBehavior::Allow);
        assert_eq!(deny.behavior, RuleBehavior::Deny);
        assert_eq!(ask.behavior, RuleBehavior::Ask);
    }

    // ── Extended PermissionRuleSet tests ──

    #[test]
    fn test_ruleset_default_action() {
        let set = PermissionRuleSet::new(RuleAction::Deny);
        assert_eq!(set.evaluate("Bash", None, 1000), RuleAction::Deny);
    }

    #[test]
    fn test_ruleset_add_and_evaluate() {
        let mut set = PermissionRuleSet::new(RuleAction::Deny);
        set.add_rule(make_ext_rule("r1", "Bash", RuleAction::Allow));
        assert_eq!(set.evaluate("Bash", None, 1000), RuleAction::Allow);
        assert_eq!(set.evaluate("Edit", None, 1000), RuleAction::Deny);
    }

    #[test]
    fn test_ruleset_remove_rule() {
        let mut set = PermissionRuleSet::new(RuleAction::Deny);
        set.add_rule(make_ext_rule("r1", "Bash", RuleAction::Allow));
        assert!(set.remove_rule("r1"));
        assert!(!set.remove_rule("r1")); // already removed
        assert_eq!(set.evaluate("Bash", None, 1000), RuleAction::Deny);
    }

    #[test]
    fn test_ruleset_wildcard_tool() {
        let mut set = PermissionRuleSet::new(RuleAction::Deny);
        set.add_rule(make_ext_rule("r1", "mcp__*", RuleAction::Allow));
        assert_eq!(set.evaluate("mcp__server", None, 1000), RuleAction::Allow);
        assert_eq!(set.evaluate("Bash", None, 1000), RuleAction::Deny);
    }

    #[test]
    fn test_ruleset_path_pattern() {
        let mut set = PermissionRuleSet::new(RuleAction::Deny);
        let mut rule = make_ext_rule("r1", "Edit", RuleAction::Allow);
        rule.path_pattern = Some("/src/*".to_string());
        set.add_rule(rule);
        assert_eq!(set.evaluate("Edit", Some("/src/main.rs"), 1000), RuleAction::Allow);
        assert_eq!(set.evaluate("Edit", Some("/etc/passwd"), 1000), RuleAction::Deny);
        assert_eq!(set.evaluate("Edit", None, 1000), RuleAction::Deny);
    }

    #[test]
    fn test_ruleset_expired_rule_skipped() {
        let mut set = PermissionRuleSet::new(RuleAction::Deny);
        let mut rule = make_ext_rule("r1", "Bash", RuleAction::Allow);
        rule.expires_at = Some(500);
        set.add_rule(rule);
        // Expired at t=500, current t=1000 -> skip rule -> default Deny
        assert_eq!(set.evaluate("Bash", None, 1000), RuleAction::Deny);
        // Not yet expired at t=200
        assert_eq!(set.evaluate("Bash", None, 200), RuleAction::Allow);
    }

    #[test]
    fn test_ruleset_clear_session_rules() {
        let mut set = PermissionRuleSet::new(RuleAction::Deny);
        set.add_rule(make_ext_rule("s1", "Bash", RuleAction::Allow));
        let mut global_rule = make_ext_rule("g1", "Edit", RuleAction::Allow);
        global_rule.scope = RuleScope::Global;
        set.add_rule(global_rule);
        assert_eq!(set.list_rules().len(), 2);
        set.clear_session_rules();
        assert_eq!(set.list_rules().len(), 1);
        assert_eq!(set.list_rules()[0].id, "g1");
    }

    #[test]
    fn test_ruleset_merge_rules() {
        let mut set1 = PermissionRuleSet::new(RuleAction::Deny);
        set1.add_rule(make_ext_rule("r1", "Bash", RuleAction::Allow));

        let mut set2 = PermissionRuleSet::new(RuleAction::Deny);
        set2.add_rule(make_ext_rule("r1", "Bash", RuleAction::Deny)); // duplicate ID
        set2.add_rule(make_ext_rule("r2", "Edit", RuleAction::Allow));

        set1.merge_rules(&set2);
        assert_eq!(set1.list_rules().len(), 2);
        // r1 should retain original action (Allow), not overwritten
        assert_eq!(set1.list_rules()[0].action, RuleAction::Allow);
    }

    #[test]
    fn test_ruleset_save_load_roundtrip() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("rules.json");

        let mut set = PermissionRuleSet::new(RuleAction::AskOnce);
        set.add_rule(make_ext_rule("r1", "Bash", RuleAction::Allow));
        set.save_to_file(&path).unwrap();

        let loaded = PermissionRuleSet::load_from_file(&path).unwrap();
        assert_eq!(loaded.default_action, RuleAction::AskOnce);
        assert_eq!(loaded.list_rules().len(), 1);
        assert_eq!(loaded.list_rules()[0].id, "r1");
    }

    #[test]
    fn test_extended_rule_is_expired() {
        let mut rule = make_ext_rule("r1", "Bash", RuleAction::Allow);
        assert!(!rule.is_expired(1000));
        rule.expires_at = Some(500);
        assert!(rule.is_expired(500));
        assert!(rule.is_expired(1000));
        assert!(!rule.is_expired(499));
    }

    #[test]
    fn test_rule_action_serde() {
        let json = r#""allow""#;
        let action: RuleAction = serde_json::from_str(json).unwrap();
        assert_eq!(action, RuleAction::Allow);
        let json2 = serde_json::to_string(&RuleAction::AskAlways).unwrap();
        assert_eq!(json2, r#""askalways""#);
    }
}
