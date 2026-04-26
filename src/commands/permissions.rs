//! `/permissions` command -- manage permission modes and rules
//!
//! Switch between permission modes: default, approved, plan.
//! Each mode controls how tool use and file operations are authorized.
//! Supports rule management (add/remove/list), per-tool permission display,
//! session vs persistent rules, rule priority resolution, and import/export.

use async_trait::async_trait;
use super::types::*;
use std::collections::HashMap;

/// Permission management command
pub struct PermissionsCommand;

/// Available permission modes
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PermissionMode {
    Default,
    Approved,
    Plan,
}

impl PermissionMode {
    fn from_str(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "default" => Some(Self::Default),
            "approved" | "approve" => Some(Self::Approved),
            "plan" => Some(Self::Plan),
            _ => None,
        }
    }

    fn as_str(&self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Approved => "approved",
            Self::Plan => "plan",
        }
    }

    fn description(&self) -> &'static str {
        match self {
            Self::Default => "Prompt for confirmation on each tool use (safest)",
            Self::Approved => "Auto-approve tools that have been previously approved",
            Self::Plan => "Auto-approve all tool use in the current plan",
        }
    }

    fn icon(&self) -> &'static str {
        match self {
            Self::Default => "[*]",
            Self::Approved => "[+]",
            Self::Plan => "[!]",
        }
    }
}

const ALL_MODES: &[PermissionMode] = &[
    PermissionMode::Default,
    PermissionMode::Approved,
    PermissionMode::Plan,
];

/// Permission decision for a tool
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PermissionDecision {
    Allow,
    Deny,
    Ask,
}

impl PermissionDecision {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::Deny => "deny",
            Self::Ask => "ask",
        }
    }

    fn from_str(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "allow" | "yes" | "y" => Some(Self::Allow),
            "deny" | "no" | "n" | "block" => Some(Self::Deny),
            "ask" | "prompt" | "default" => Some(Self::Ask),
            _ => None,
        }
    }

    fn icon(&self) -> &'static str {
        match self {
            Self::Allow => "[+]",
            Self::Deny => "[x]",
            Self::Ask => "[?]",
        }
    }
}

/// Rule scope: session-only or persistent across sessions
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RuleScope {
    Session,
    Persistent,
}

impl RuleScope {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Session => "session",
            Self::Persistent => "persistent",
        }
    }

    fn from_str(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "session" | "s" | "temp" => Some(Self::Session),
            "persistent" | "p" | "perm" | "permanent" => Some(Self::Persistent),
            _ => None,
        }
    }
}

/// A single permission rule
#[derive(Debug, Clone)]
struct PermissionRule {
    /// The tool name this rule applies to (or "*" for all tools)
    tool: String,
    /// Optional path pattern (glob) the rule applies to
    path_pattern: Option<String>,
    /// The permission decision
    decision: PermissionDecision,
    /// Rule scope
    scope: RuleScope,
    /// Priority (higher = more important, 0 = default)
    priority: u32,
    /// Human-readable reason for the rule
    reason: Option<String>,
}

impl PermissionRule {
    fn new(tool: &str, decision: PermissionDecision) -> Self {
        Self {
            tool: tool.to_string(),
            path_pattern: None,
            decision,
            scope: RuleScope::Session,
            priority: 0,
            reason: None,
        }
    }

    fn with_scope(mut self, scope: RuleScope) -> Self {
        self.scope = scope;
        self
    }

    fn with_priority(mut self, priority: u32) -> Self {
        self.priority = priority;
        self
    }

    fn with_path_pattern(mut self, pattern: &str) -> Self {
        self.path_pattern = Some(pattern.to_string());
        self
    }

    fn with_reason(mut self, reason: &str) -> Self {
        self.reason = Some(reason.to_string());
        self
    }

    fn matches_tool(&self, tool_name: &str) -> bool {
        self.tool == "*" || self.tool.eq_ignore_ascii_case(tool_name)
    }

    fn matches_path(&self, path: Option<&str>) -> bool {
        match (&self.path_pattern, path) {
            (None, _) => true, // No pattern = match everything
            (Some(pattern), Some(p)) => {
                // Simple glob matching: support * and **
                if pattern == "*" || pattern == "**" {
                    return true;
                }
                if pattern.ends_with("/*") {
                    let prefix = &pattern[..pattern.len() - 2];
                    return p.starts_with(prefix);
                }
                if pattern.ends_with("/**") {
                    let prefix = &pattern[..pattern.len() - 3];
                    return p.starts_with(prefix);
                }
                p == pattern
            }
            (Some(_), None) => false,
        }
    }

    fn format(&self) -> String {
        let path_info = match &self.path_pattern {
            Some(p) => format!(" (path: {})", p),
            None => String::new(),
        };
        let scope_info = format!(" [{}]", self.scope.as_str());
        let reason_info = match &self.reason {
            Some(r) => format!(" -- {}", r),
            None => String::new(),
        };
        format!(
            "  {} {} -> {} (priority: {}){}{}{}",
            self.decision.icon(),
            self.tool,
            self.decision.as_str(),
            self.priority,
            path_info,
            scope_info,
            reason_info,
        )
    }

    /// Serialize a rule to a line-based format
    fn to_export_line(&self) -> String {
        let path = self.path_pattern.as_deref().unwrap_or("-");
        let reason = self.reason.as_deref().unwrap_or("");
        format!(
            "{}:{}:{}:{}:{}:{}",
            self.tool,
            self.decision.as_str(),
            self.scope.as_str(),
            self.priority,
            path,
            reason,
        )
    }

    /// Parse a rule from export format
    fn from_export_line(line: &str) -> Result<Self, String> {
        let parts: Vec<&str> = line.splitn(6, ':').collect();
        if parts.len() < 4 {
            return Err(format!("Invalid rule format: '{}'", line));
        }
        let tool = parts[0].to_string();
        let decision = PermissionDecision::from_str(parts[1])
            .ok_or_else(|| format!("Invalid decision: '{}'", parts[1]))?;
        let scope = RuleScope::from_str(parts[2])
            .ok_or_else(|| format!("Invalid scope: '{}'", parts[2]))?;
        let priority: u32 = parts[3].parse().map_err(|_| format!("Invalid priority: '{}'", parts[3]))?;

        let mut rule = PermissionRule::new(&tool, decision)
            .with_scope(scope)
            .with_priority(priority);

        if parts.len() > 4 && parts[4] != "-" {
            rule = rule.with_path_pattern(parts[4]);
        }
        if parts.len() > 5 && !parts[5].is_empty() {
            rule = rule.with_reason(parts[5]);
        }

        Ok(rule)
    }
}

/// Permission rule store
struct PermissionRuleStore {
    rules: Vec<PermissionRule>,
}

impl PermissionRuleStore {
    fn new() -> Self {
        Self { rules: Vec::new() }
    }

    fn add_rule(&mut self, rule: PermissionRule) {
        self.rules.push(rule);
    }

    fn remove_rule(&mut self, tool: &str, path_pattern: Option<&str>) -> bool {
        let before = self.rules.len();
        self.rules.retain(|r| {
            !(r.tool.eq_ignore_ascii_case(tool)
                && r.path_pattern.as_deref() == path_pattern)
        });
        self.rules.len() < before
    }

    #[allow(dead_code)]
    fn remove_all_for_tool(&mut self, tool: &str) -> usize {
        let before = self.rules.len();
        self.rules.retain(|r| !r.tool.eq_ignore_ascii_case(tool));
        before - self.rules.len()
    }

    fn clear_session_rules(&mut self) -> usize {
        let before = self.rules.len();
        self.rules.retain(|r| r.scope != RuleScope::Session);
        before - self.rules.len()
    }

    fn clear_all(&mut self) -> usize {
        let count = self.rules.len();
        self.rules.clear();
        count
    }

    /// Resolve the effective decision for a tool + optional path
    ///
    /// Rules are evaluated by priority (highest first). If multiple rules
    /// match at the same priority, deny takes precedence.
    fn resolve(&self, tool_name: &str, path: Option<&str>) -> PermissionDecision {
        let mut matching: Vec<&PermissionRule> = self
            .rules
            .iter()
            .filter(|r| r.matches_tool(tool_name) && r.matches_path(path))
            .collect();

        if matching.is_empty() {
            return PermissionDecision::Ask;
        }

        // Sort by priority descending
        matching.sort_by(|a, b| b.priority.cmp(&a.priority));

        let top_priority = matching[0].priority;
        let top_rules: Vec<&&PermissionRule> = matching
            .iter()
            .filter(|r| r.priority == top_priority)
            .collect();

        // At equal priority: deny > ask > allow
        if top_rules.iter().any(|r| r.decision == PermissionDecision::Deny) {
            return PermissionDecision::Deny;
        }
        if top_rules.iter().any(|r| r.decision == PermissionDecision::Ask) {
            return PermissionDecision::Ask;
        }
        PermissionDecision::Allow
    }

    /// Get per-tool permission summary
    fn tool_summary(&self) -> HashMap<String, PermissionDecision> {
        let tools = [
            "Bash", "Read", "Edit", "Write", "Glob", "Grep",
            "WebSearch", "NotebookEdit",
        ];
        let mut summary = HashMap::new();
        for tool in &tools {
            summary.insert(tool.to_string(), self.resolve(tool, None));
        }
        summary
    }

    fn list_rules(&self) -> &[PermissionRule] {
        &self.rules
    }

    fn session_rules(&self) -> Vec<&PermissionRule> {
        self.rules.iter().filter(|r| r.scope == RuleScope::Session).collect()
    }

    fn persistent_rules(&self) -> Vec<&PermissionRule> {
        self.rules.iter().filter(|r| r.scope == RuleScope::Persistent).collect()
    }

    /// Export all rules to a string
    fn export_rules(&self) -> String {
        let mut lines = Vec::new();
        lines.push("# SmartCode permission rules".to_string());
        lines.push(format!("# Exported: {}", chrono::Utc::now().format("%Y-%m-%d %H:%M:%S UTC")));
        lines.push(format!("# Rules: {}", self.rules.len()));
        lines.push(String::new());
        for rule in &self.rules {
            lines.push(rule.to_export_line());
        }
        lines.join("\n")
    }

    /// Import rules from a string
    fn import_rules(&mut self, content: &str) -> Result<usize, String> {
        let mut imported = 0;
        for line in content.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let rule = PermissionRule::from_export_line(line)?;
            self.add_rule(rule);
            imported += 1;
        }
        Ok(imported)
    }
}

impl PermissionsCommand {
    /// Return command metadata
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "permissions",
            aliases: &["perms"],
            description: "Manage permission mode",
            usage: "/permissions [default|approved|plan]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }

    /// Format current mode and list all available modes
    fn format_mode_list(current: &str) -> String {
        let mut lines = vec![
            "Permission Modes".to_string(),
            "=".repeat(30),
            String::new(),
        ];

        for mode in ALL_MODES {
            let marker = if mode.as_str() == current {
                " <-- current"
            } else {
                ""
            };
            lines.push(format!(
                "  {} {:<12} {}{}",
                mode.icon(),
                mode.as_str(),
                mode.description(),
                marker,
            ));
        }

        lines.push(String::new());
        lines.push("Usage: /permissions <mode> to switch.".to_string());
        lines.push(String::new());
        lines.push("Note: 'approved' and 'plan' modes reduce safety prompts.".to_string());
        lines.push("Use with caution in production environments.".to_string());

        lines.join("\n")
    }

    /// Format per-tool permission status
    fn format_tool_permissions(store: &PermissionRuleStore) -> String {
        let summary = store.tool_summary();
        let mut lines = vec![
            "Per-Tool Permissions".to_string(),
            "=".repeat(40),
            String::new(),
        ];

        let mut tools: Vec<(&String, &PermissionDecision)> = summary.iter().collect();
        tools.sort_by_key(|(name, _)| name.to_string());

        for (tool, decision) in &tools {
            lines.push(format!("  {} {}: {}", decision.icon(), tool, decision.as_str()));
        }

        lines.push(String::new());
        lines.push("Legend: [+] allow, [x] deny, [?] ask".to_string());
        lines.join("\n")
    }

    /// Format rule list
    fn format_rule_list(store: &PermissionRuleStore, filter_scope: Option<RuleScope>) -> String {
        let rules = match filter_scope {
            Some(RuleScope::Session) => store.session_rules().into_iter().cloned().collect::<Vec<_>>(),
            Some(RuleScope::Persistent) => store.persistent_rules().into_iter().cloned().collect::<Vec<_>>(),
            None => store.list_rules().to_vec(),
        };

        if rules.is_empty() {
            return "No permission rules defined.".to_string();
        }

        let mut lines = vec![
            format!("Permission Rules ({})", rules.len()),
            "=".repeat(40),
            String::new(),
        ];

        for rule in &rules {
            lines.push(rule.format());
        }

        lines.join("\n")
    }

    /// Parse a rule add command
    /// Format: rule add <tool> <allow|deny|ask> [--scope session|persistent] [--path <pattern>] [--priority N] [--reason text]
    fn parse_rule_add(args: &str) -> Result<PermissionRule, String> {
        let parts: Vec<&str> = args.split_whitespace().collect();
        if parts.len() < 2 {
            return Err("Usage: /permissions rule add <tool> <allow|deny|ask> [--scope session|persistent] [--path <pattern>] [--priority N] [--reason text]".to_string());
        }

        let tool = parts[0];
        let decision = PermissionDecision::from_str(parts[1])
            .ok_or_else(|| format!("Invalid decision '{}'. Use allow, deny, or ask.", parts[1]))?;

        let mut rule = PermissionRule::new(tool, decision);

        // Parse optional flags
        let mut i = 2;
        while i < parts.len() {
            match parts[i] {
                "--scope" | "-s" => {
                    i += 1;
                    if i < parts.len() {
                        let scope = RuleScope::from_str(parts[i])
                            .ok_or_else(|| format!("Invalid scope '{}'. Use session or persistent.", parts[i]))?;
                        rule = rule.with_scope(scope);
                    }
                }
                "--path" | "-p" => {
                    i += 1;
                    if i < parts.len() {
                        rule = rule.with_path_pattern(parts[i]);
                    }
                }
                "--priority" => {
                    i += 1;
                    if i < parts.len() {
                        let priority: u32 = parts[i].parse()
                            .map_err(|_| format!("Invalid priority '{}'. Must be a number.", parts[i]))?;
                        rule = rule.with_priority(priority);
                    }
                }
                "--reason" => {
                    // Collect all remaining args as reason
                    let reason_parts: Vec<&str> = parts[i + 1..].to_vec();
                    if !reason_parts.is_empty() {
                        rule = rule.with_reason(&reason_parts.join(" "));
                    }
                    break;
                }
                _ => {
                    return Err(format!("Unknown flag '{}'. Valid flags: --scope, --path, --priority, --reason", parts[i]));
                }
            }
            i += 1;
        }

        Ok(rule)
    }
}

#[async_trait]
impl CommandHandler for PermissionsCommand {
    async fn execute(&self, args: &str, ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let args = args.trim();

        // Empty args or show/list: display mode list
        if args.is_empty() || args == "show" || args == "list" {
            return Ok(CommandResult::Message(Self::format_mode_list(
                &ctx.permission_mode,
            )));
        }

        // Help
        if args == "--help" || args == "-h" || args == "help" {
            return Ok(CommandResult::Message(
                "Usage: /permissions [subcommand|mode]\n\n\
                 Modes:\n\
                 \x20 default       Prompt for confirmation on each tool use\n\
                 \x20 approved      Auto-approve previously approved tools\n\
                 \x20 plan          Auto-approve all tool use in current plan\n\n\
                 Subcommands:\n\
                 \x20 show/list               Show current mode and all modes\n\
                 \x20 tools                   Show per-tool permission status\n\
                 \x20 rules [session|persistent]  List permission rules\n\
                 \x20 rule add <tool> <allow|deny|ask> [--scope s|p] [--path pat] [--priority N] [--reason text]\n\
                 \x20 rule remove <tool> [--path pat]\n\
                 \x20 rule clear [session|all]    Clear rules\n\
                 \x20 export                  Export rules to text format\n\
                 \x20 import <content>         Import rules from text"
                    .to_string(),
            ));
        }

        // Tools subcommand
        if args == "tools" {
            let store = PermissionRuleStore::new();
            return Ok(CommandResult::Message(Self::format_tool_permissions(&store)));
        }

        // Rules subcommand
        if args == "rules" {
            let store = PermissionRuleStore::new();
            return Ok(CommandResult::Message(Self::format_rule_list(&store, None)));
        }
        if args == "rules session" {
            let store = PermissionRuleStore::new();
            return Ok(CommandResult::Message(Self::format_rule_list(
                &store,
                Some(RuleScope::Session),
            )));
        }
        if args == "rules persistent" {
            let store = PermissionRuleStore::new();
            return Ok(CommandResult::Message(Self::format_rule_list(
                &store,
                Some(RuleScope::Persistent),
            )));
        }

        // Rule add subcommand
        if args.starts_with("rule add ") {
            let rule_args = args.strip_prefix("rule add ").unwrap();
            let rule = Self::parse_rule_add(rule_args)?;
            let msg = format!(
                "Rule added: {} {} -> {} [{}]",
                rule.decision.icon(),
                rule.tool,
                rule.decision.as_str(),
                rule.scope.as_str(),
            );
            return Ok(CommandResult::Message(msg));
        }

        // Rule remove subcommand
        if args.starts_with("rule remove ") {
            let remove_args = args.strip_prefix("rule remove ").unwrap().trim();
            let parts: Vec<&str> = remove_args.split_whitespace().collect();
            if parts.is_empty() {
                return Err("Usage: /permissions rule remove <tool> [--path <pattern>]".to_string());
            }
            let tool = parts[0];
            let mut store = PermissionRuleStore::new();
            let path_pattern = if parts.len() > 2 && parts[1] == "--path" {
                Some(parts[2])
            } else {
                None
            };
            let removed = store.remove_rule(tool, path_pattern);
            return Ok(CommandResult::Message(
                if removed {
                    format!("Rule removed for tool '{}'.", tool)
                } else {
                    format!("No matching rule found for tool '{}'.", tool)
                },
            ));
        }

        // Rule clear subcommand
        if args == "rule clear" || args == "rule clear session" {
            let mut store = PermissionRuleStore::new();
            let count = store.clear_session_rules();
            return Ok(CommandResult::Message(format!(
                "Cleared {} session rule(s).",
                count
            )));
        }
        if args == "rule clear all" {
            let mut store = PermissionRuleStore::new();
            let count = store.clear_all();
            return Ok(CommandResult::Message(format!(
                "Cleared all {} rule(s).",
                count
            )));
        }

        // Export subcommand
        if args == "export" {
            let store = PermissionRuleStore::new();
            let export = store.export_rules();
            return Ok(CommandResult::Message(export));
        }

        // Import subcommand
        if args.starts_with("import ") {
            let content = args.strip_prefix("import ").unwrap();
            let mut store = PermissionRuleStore::new();
            let count = store.import_rules(content)?;
            return Ok(CommandResult::Message(format!(
                "Imported {} rule(s).",
                count
            )));
        }

        // Mode switching (original behavior)
        match PermissionMode::from_str(args) {
            Some(mode) => {
                let old_mode = ctx.permission_mode.clone();
                ctx.permission_mode = mode.as_str().to_string();

                let _msg = if old_mode == mode.as_str() {
                    format!("Permission mode is already set to '{}'.", mode.as_str())
                } else {
                    format!(
                        "Permission mode changed: {} -> {}\n{}",
                        old_mode,
                        mode.as_str(),
                        mode.description(),
                    )
                };

                Ok(CommandResult::ModeSwitch {
                    mode: format!("permission:{}", mode.as_str()),
                    enabled: true,
                })
            }
            None => Err(format!(
                "Unknown permission mode or subcommand: '{}'. Run /permissions help for usage.",
                args,
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = PermissionsCommand::meta();
        assert_eq!(meta.name, "permissions");
        assert!(meta.aliases.contains(&"perms"));
    }

    #[test]
    fn test_permission_mode_from_str() {
        assert_eq!(PermissionMode::from_str("default"), Some(PermissionMode::Default));
        assert_eq!(PermissionMode::from_str("approved"), Some(PermissionMode::Approved));
        assert_eq!(PermissionMode::from_str("approve"), Some(PermissionMode::Approved));
        assert_eq!(PermissionMode::from_str("plan"), Some(PermissionMode::Plan));
        assert_eq!(PermissionMode::from_str("invalid"), None);
    }

    #[test]
    fn test_permission_mode_as_str() {
        assert_eq!(PermissionMode::Default.as_str(), "default");
        assert_eq!(PermissionMode::Approved.as_str(), "approved");
        assert_eq!(PermissionMode::Plan.as_str(), "plan");
    }

    #[test]
    fn test_format_mode_list() {
        let output = PermissionsCommand::format_mode_list("default");
        assert!(output.contains("default"));
        assert!(output.contains("approved"));
        assert!(output.contains("plan"));
        assert!(output.contains("<-- current"));
    }

    #[test]
    fn test_mode_description() {
        assert!(!PermissionMode::Default.description().is_empty());
        assert!(!PermissionMode::Approved.description().is_empty());
        assert!(!PermissionMode::Plan.description().is_empty());
    }

    #[tokio::test]
    async fn test_execute_no_args() {
        let cmd = PermissionsCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Permission Modes"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_switch() {
        let cmd = PermissionsCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("plan", &mut ctx).await.unwrap();
        match result {
            CommandResult::ModeSwitch { mode, enabled } => {
                assert!(mode.contains("plan"));
                assert!(enabled);
            }
            _ => panic!("Expected ModeSwitch"),
        }
        assert_eq!(ctx.permission_mode, "plan");
    }

    #[tokio::test]
    async fn test_execute_invalid() {
        let cmd = PermissionsCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("invalid", &mut ctx).await;
        assert!(result.is_err());
    }

    // --- New tests ---

    #[test]
    fn test_permission_decision_from_str() {
        assert_eq!(PermissionDecision::from_str("allow"), Some(PermissionDecision::Allow));
        assert_eq!(PermissionDecision::from_str("yes"), Some(PermissionDecision::Allow));
        assert_eq!(PermissionDecision::from_str("deny"), Some(PermissionDecision::Deny));
        assert_eq!(PermissionDecision::from_str("no"), Some(PermissionDecision::Deny));
        assert_eq!(PermissionDecision::from_str("ask"), Some(PermissionDecision::Ask));
        assert_eq!(PermissionDecision::from_str("unknown"), None);
    }

    #[test]
    fn test_permission_decision_icon() {
        assert_eq!(PermissionDecision::Allow.icon(), "[+]");
        assert_eq!(PermissionDecision::Deny.icon(), "[x]");
        assert_eq!(PermissionDecision::Ask.icon(), "[?]");
    }

    #[test]
    fn test_rule_scope_from_str() {
        assert_eq!(RuleScope::from_str("session"), Some(RuleScope::Session));
        assert_eq!(RuleScope::from_str("persistent"), Some(RuleScope::Persistent));
        assert_eq!(RuleScope::from_str("perm"), Some(RuleScope::Persistent));
        assert_eq!(RuleScope::from_str("garbage"), None);
    }

    #[test]
    fn test_permission_rule_new() {
        let rule = PermissionRule::new("Bash", PermissionDecision::Allow);
        assert_eq!(rule.tool, "Bash");
        assert_eq!(rule.decision, PermissionDecision::Allow);
        assert_eq!(rule.scope, RuleScope::Session);
        assert_eq!(rule.priority, 0);
    }

    #[test]
    fn test_permission_rule_builder() {
        let rule = PermissionRule::new("Edit", PermissionDecision::Deny)
            .with_scope(RuleScope::Persistent)
            .with_priority(10)
            .with_path_pattern("/etc/**")
            .with_reason("Safety: no editing system files");
        assert_eq!(rule.scope, RuleScope::Persistent);
        assert_eq!(rule.priority, 10);
        assert_eq!(rule.path_pattern.as_deref(), Some("/etc/**"));
        assert!(rule.reason.as_deref().unwrap().contains("Safety"));
    }

    #[test]
    fn test_permission_rule_matches_tool() {
        let rule = PermissionRule::new("Bash", PermissionDecision::Allow);
        assert!(rule.matches_tool("Bash"));
        assert!(rule.matches_tool("bash")); // case insensitive
        assert!(!rule.matches_tool("Read"));

        let wildcard = PermissionRule::new("*", PermissionDecision::Deny);
        assert!(wildcard.matches_tool("Bash"));
        assert!(wildcard.matches_tool("anything"));
    }

    #[test]
    fn test_permission_rule_matches_path() {
        let rule_no_pattern = PermissionRule::new("Edit", PermissionDecision::Allow);
        assert!(rule_no_pattern.matches_path(Some("/any/path")));
        assert!(rule_no_pattern.matches_path(None));

        let rule_prefix = PermissionRule::new("Edit", PermissionDecision::Deny)
            .with_path_pattern("/etc/*");
        assert!(rule_prefix.matches_path(Some("/etc/passwd")));
        assert!(!rule_prefix.matches_path(Some("/home/user/file")));
        assert!(!rule_prefix.matches_path(None));

        let rule_exact = PermissionRule::new("Edit", PermissionDecision::Deny)
            .with_path_pattern("/etc/hosts");
        assert!(rule_exact.matches_path(Some("/etc/hosts")));
        assert!(!rule_exact.matches_path(Some("/etc/passwd")));
    }

    #[test]
    fn test_permission_rule_format() {
        let rule = PermissionRule::new("Bash", PermissionDecision::Allow)
            .with_scope(RuleScope::Session)
            .with_priority(5);
        let formatted = rule.format();
        assert!(formatted.contains("[+]"));
        assert!(formatted.contains("Bash"));
        assert!(formatted.contains("allow"));
        assert!(formatted.contains("session"));
        assert!(formatted.contains("priority: 5"));
    }

    #[test]
    fn test_permission_rule_export_import() {
        let rule = PermissionRule::new("Bash", PermissionDecision::Allow)
            .with_scope(RuleScope::Persistent)
            .with_priority(10)
            .with_path_pattern("/home/**")
            .with_reason("Safe directory");
        let exported = rule.to_export_line();
        let imported = PermissionRule::from_export_line(&exported).unwrap();
        assert_eq!(imported.tool, "Bash");
        assert_eq!(imported.decision, PermissionDecision::Allow);
        assert_eq!(imported.scope, RuleScope::Persistent);
        assert_eq!(imported.priority, 10);
        assert_eq!(imported.path_pattern.as_deref(), Some("/home/**"));
        assert_eq!(imported.reason.as_deref(), Some("Safe directory"));
    }

    #[test]
    fn test_permission_rule_from_export_invalid() {
        assert!(PermissionRule::from_export_line("too:few").is_err());
        assert!(PermissionRule::from_export_line("Bash:badchoice:session:0").is_err());
    }

    #[test]
    fn test_rule_store_add_and_list() {
        let mut store = PermissionRuleStore::new();
        store.add_rule(PermissionRule::new("Bash", PermissionDecision::Allow));
        store.add_rule(PermissionRule::new("Edit", PermissionDecision::Deny));
        assert_eq!(store.list_rules().len(), 2);
    }

    #[test]
    fn test_rule_store_remove() {
        let mut store = PermissionRuleStore::new();
        store.add_rule(PermissionRule::new("Bash", PermissionDecision::Allow));
        store.add_rule(PermissionRule::new("Edit", PermissionDecision::Deny));
        assert!(store.remove_rule("Bash", None));
        assert_eq!(store.list_rules().len(), 1);
        assert!(!store.remove_rule("Bash", None)); // already removed
    }

    #[test]
    fn test_rule_store_remove_all_for_tool() {
        let mut store = PermissionRuleStore::new();
        store.add_rule(PermissionRule::new("Bash", PermissionDecision::Allow));
        store.add_rule(
            PermissionRule::new("Bash", PermissionDecision::Deny)
                .with_path_pattern("/etc/*"),
        );
        store.add_rule(PermissionRule::new("Edit", PermissionDecision::Allow));
        let removed = store.remove_all_for_tool("Bash");
        assert_eq!(removed, 2);
        assert_eq!(store.list_rules().len(), 1);
    }

    #[test]
    fn test_rule_store_clear_session() {
        let mut store = PermissionRuleStore::new();
        store.add_rule(PermissionRule::new("Bash", PermissionDecision::Allow));
        store.add_rule(
            PermissionRule::new("Edit", PermissionDecision::Deny)
                .with_scope(RuleScope::Persistent),
        );
        let cleared = store.clear_session_rules();
        assert_eq!(cleared, 1);
        assert_eq!(store.list_rules().len(), 1);
        assert_eq!(store.list_rules()[0].tool, "Edit");
    }

    #[test]
    fn test_rule_store_clear_all() {
        let mut store = PermissionRuleStore::new();
        store.add_rule(PermissionRule::new("Bash", PermissionDecision::Allow));
        store.add_rule(
            PermissionRule::new("Edit", PermissionDecision::Deny)
                .with_scope(RuleScope::Persistent),
        );
        let cleared = store.clear_all();
        assert_eq!(cleared, 2);
        assert!(store.list_rules().is_empty());
    }

    #[test]
    fn test_rule_store_resolve_default() {
        let store = PermissionRuleStore::new();
        assert_eq!(store.resolve("Bash", None), PermissionDecision::Ask);
    }

    #[test]
    fn test_rule_store_resolve_simple() {
        let mut store = PermissionRuleStore::new();
        store.add_rule(PermissionRule::new("Bash", PermissionDecision::Allow));
        assert_eq!(store.resolve("Bash", None), PermissionDecision::Allow);
        assert_eq!(store.resolve("Edit", None), PermissionDecision::Ask);
    }

    #[test]
    fn test_rule_store_resolve_priority() {
        let mut store = PermissionRuleStore::new();
        store.add_rule(
            PermissionRule::new("Bash", PermissionDecision::Allow).with_priority(5),
        );
        store.add_rule(
            PermissionRule::new("Bash", PermissionDecision::Deny).with_priority(10),
        );
        assert_eq!(store.resolve("Bash", None), PermissionDecision::Deny);
    }

    #[test]
    fn test_rule_store_resolve_deny_wins_at_equal_priority() {
        let mut store = PermissionRuleStore::new();
        store.add_rule(
            PermissionRule::new("Bash", PermissionDecision::Allow).with_priority(5),
        );
        store.add_rule(
            PermissionRule::new("Bash", PermissionDecision::Deny).with_priority(5),
        );
        assert_eq!(store.resolve("Bash", None), PermissionDecision::Deny);
    }

    #[test]
    fn test_rule_store_resolve_path_specific() {
        let mut store = PermissionRuleStore::new();
        store.add_rule(PermissionRule::new("Edit", PermissionDecision::Allow));
        store.add_rule(
            PermissionRule::new("Edit", PermissionDecision::Deny)
                .with_path_pattern("/etc/*")
                .with_priority(10),
        );
        assert_eq!(
            store.resolve("Edit", Some("/etc/hosts")),
            PermissionDecision::Deny
        );
        assert_eq!(
            store.resolve("Edit", Some("/home/user/file.txt")),
            PermissionDecision::Allow
        );
    }

    #[test]
    fn test_rule_store_tool_summary() {
        let mut store = PermissionRuleStore::new();
        store.add_rule(PermissionRule::new("Bash", PermissionDecision::Allow));
        store.add_rule(PermissionRule::new("Edit", PermissionDecision::Deny));
        let summary = store.tool_summary();
        assert_eq!(summary.get("Bash"), Some(&PermissionDecision::Allow));
        assert_eq!(summary.get("Edit"), Some(&PermissionDecision::Deny));
        assert_eq!(summary.get("Read"), Some(&PermissionDecision::Ask));
    }

    #[test]
    fn test_rule_store_session_persistent_filters() {
        let mut store = PermissionRuleStore::new();
        store.add_rule(PermissionRule::new("Bash", PermissionDecision::Allow));
        store.add_rule(
            PermissionRule::new("Edit", PermissionDecision::Deny)
                .with_scope(RuleScope::Persistent),
        );
        assert_eq!(store.session_rules().len(), 1);
        assert_eq!(store.persistent_rules().len(), 1);
    }

    #[test]
    fn test_rule_store_export_import() {
        let mut store = PermissionRuleStore::new();
        store.add_rule(
            PermissionRule::new("Bash", PermissionDecision::Allow)
                .with_scope(RuleScope::Persistent)
                .with_priority(5),
        );
        store.add_rule(
            PermissionRule::new("Edit", PermissionDecision::Deny)
                .with_path_pattern("/etc/**"),
        );
        let exported = store.export_rules();
        assert!(exported.contains("Bash"));
        assert!(exported.contains("Edit"));

        let mut new_store = PermissionRuleStore::new();
        let count = new_store.import_rules(&exported).unwrap();
        assert_eq!(count, 2);
        assert_eq!(new_store.list_rules().len(), 2);
    }

    #[test]
    fn test_rule_store_import_invalid() {
        let mut store = PermissionRuleStore::new();
        let result = store.import_rules("invalid:baddata");
        assert!(result.is_err());
    }

    #[test]
    fn test_parse_rule_add_basic() {
        let rule = PermissionsCommand::parse_rule_add("Bash allow").unwrap();
        assert_eq!(rule.tool, "Bash");
        assert_eq!(rule.decision, PermissionDecision::Allow);
    }

    #[test]
    fn test_parse_rule_add_with_flags() {
        let rule = PermissionsCommand::parse_rule_add(
            "Edit deny --scope persistent --path /etc/* --priority 10 --reason Safety",
        )
        .unwrap();
        assert_eq!(rule.tool, "Edit");
        assert_eq!(rule.decision, PermissionDecision::Deny);
        assert_eq!(rule.scope, RuleScope::Persistent);
        assert_eq!(rule.path_pattern.as_deref(), Some("/etc/*"));
        assert_eq!(rule.priority, 10);
        assert_eq!(rule.reason.as_deref(), Some("Safety"));
    }

    #[test]
    fn test_parse_rule_add_missing_args() {
        assert!(PermissionsCommand::parse_rule_add("").is_err());
        assert!(PermissionsCommand::parse_rule_add("Bash").is_err());
    }

    #[test]
    fn test_parse_rule_add_invalid_decision() {
        assert!(PermissionsCommand::parse_rule_add("Bash maybe").is_err());
    }

    #[test]
    fn test_format_tool_permissions() {
        let store = PermissionRuleStore::new();
        let output = PermissionsCommand::format_tool_permissions(&store);
        assert!(output.contains("Per-Tool Permissions"));
        assert!(output.contains("Bash"));
        assert!(output.contains("Read"));
        assert!(output.contains("ask"));
    }

    #[test]
    fn test_format_rule_list_empty() {
        let store = PermissionRuleStore::new();
        let output = PermissionsCommand::format_rule_list(&store, None);
        assert!(output.contains("No permission rules"));
    }

    #[test]
    fn test_format_rule_list_with_rules() {
        let mut store = PermissionRuleStore::new();
        store.add_rule(PermissionRule::new("Bash", PermissionDecision::Allow));
        let output = PermissionsCommand::format_rule_list(&store, None);
        assert!(output.contains("Permission Rules"));
        assert!(output.contains("Bash"));
    }

    #[tokio::test]
    async fn test_execute_help() {
        let cmd = PermissionsCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("help", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Usage"));
                assert!(msg.contains("rule add"));
                assert!(msg.contains("export"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_tools() {
        let cmd = PermissionsCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("tools", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Per-Tool Permissions"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_rules() {
        let cmd = PermissionsCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("rules", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("No permission rules"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_rule_add() {
        let cmd = PermissionsCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("rule add Bash allow", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Rule added"));
                assert!(msg.contains("Bash"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_export() {
        let cmd = PermissionsCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("export", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("SmartCode permission rules"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[test]
    fn test_wildcard_rule_matches_all_tools() {
        let mut store = PermissionRuleStore::new();
        store.add_rule(PermissionRule::new("*", PermissionDecision::Deny));
        assert_eq!(store.resolve("Bash", None), PermissionDecision::Deny);
        assert_eq!(store.resolve("Edit", None), PermissionDecision::Deny);
        assert_eq!(store.resolve("anything", None), PermissionDecision::Deny);
    }
}
