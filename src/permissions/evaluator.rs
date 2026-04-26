use super::mode::PermissionMode;
use super::rules::{PermissionRule, RuleBehavior};

/// 权限评估结果
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PermissionDecision {
    Allow,
    Deny,
    Ask { reason: String },
}

/// 会话权限上下文
///
/// 携带当前权限模式和所有已加载的规则。
/// 在整个会话生命周期中维护拒绝计数。
#[derive(Debug, Clone)]
pub struct PermissionContext {
    pub mode: PermissionMode,
    pub rules: Vec<PermissionRule>,
    /// 连续拒绝次数（用于自动升级提示）
    pub consecutive_denials: u32,
    /// 本会话总拒绝次数
    pub total_denials: u32,
    /// 禁用的工具名称列表
    pub disabled_tools: Vec<String>,
}

impl PermissionContext {
    pub fn new(mode: PermissionMode) -> Self {
        Self {
            mode,
            rules: Vec::new(),
            consecutive_denials: 0,
            total_denials: 0,
            disabled_tools: Vec::new(),
        }
    }

    /// 添加会话级规则（如 "Always Allow"）
    pub fn add_session_rule(&mut self, rule: PermissionRule) {
        self.rules.push(rule);
    }

    /// 记录一次拒绝
    pub fn record_denial(&mut self) {
        self.consecutive_denials += 1;
        self.total_denials += 1;
    }

    /// 记录一次允许（重置连续拒绝计数）
    pub fn record_allow(&mut self) {
        self.consecutive_denials = 0;
    }

    /// 评估工具调用是否应被允许
    ///
    /// 多阶段评估管线：
    /// Phase 1: 规则检查（不可绕过）
    /// Phase 2: 模式决策
    /// Phase 3: 后处理
    pub fn evaluate(
        &self,
        tool_name: &str,
        content: Option<&str>,
        tool_decision: PermissionDecision,
        is_read_only: bool,
    ) -> PermissionDecision {
        // ── Phase 1: 不可绕过的规则检查 ──

        // 1a. 全局拒绝规则
        for rule in &self.rules {
            if rule.behavior == RuleBehavior::Deny
                && rule.rule_content.is_none()
                && rule.matches(tool_name, None)
            {
                return PermissionDecision::Deny;
            }
        }

        // 1b. 工具自身的权限检查
        if tool_decision == PermissionDecision::Deny {
            return PermissionDecision::Deny;
        }

        // 1c. 内容级 Ask 规则
        for rule in &self.rules {
            if rule.behavior == RuleBehavior::Ask && rule.matches(tool_name, content) {
                return PermissionDecision::Ask {
                    reason: format!("规则要求确认: {}", tool_name),
                };
            }
        }

        // ── Phase 2: 模式决策 ──

        match self.mode {
            // Bypass 模式：跳过所有检查
            PermissionMode::Bypass => return PermissionDecision::Allow,

            // Plan 模式：只读工具自动通过，写操作需确认
            PermissionMode::Plan => {
                if is_read_only {
                    return PermissionDecision::Allow;
                }
                // 写操作 fall through 到规则检查
            }

            // AcceptEdits 模式：文件编辑自动通过，Shell 需确认
            PermissionMode::AcceptEdits => {
                let edit_tools = ["Edit", "FileEdit", "Write", "FileWrite", "Read", "FileRead", "Glob", "Grep"];
                if edit_tools.iter().any(|t| *t == tool_name) {
                    return PermissionDecision::Allow;
                }
                // Bash 等其他工具 fall through
            }

            // Default 模式：只读工具自动通过（复刻 SmartCode 行为）
            // Read、Glob、Grep 等只读操作无需确认，仅写操作和 Bash 需要
            PermissionMode::Default => {
                if is_read_only {
                    return PermissionDecision::Allow;
                }
                // 写操作 fall through 到规则检查
            }

            _ => {}
        }

        // 2b. 显式允许规则
        for rule in &self.rules {
            if rule.behavior == RuleBehavior::Allow && rule.matches(tool_name, content) {
                return PermissionDecision::Allow;
            }
        }

        // ── Phase 3: 后处理 ──

        match self.mode {
            // DontAsk 模式：所有 Ask 转为 Deny
            PermissionMode::DontAsk => PermissionDecision::Deny,

            // Auto 模式：先返回 Allow，由 agent_loop 中的 PermissionClassifier
            // 对非只读工具进行二次 AI 分类判断，必要时降级为 Ask
            PermissionMode::Auto => PermissionDecision::Allow,

            // Default 等其他模式：需要用户确认
            _ => PermissionDecision::Ask {
                reason: format!("{} 需要权限确认", tool_name),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::rules::{PermissionRule, RuleBehavior, RuleSource};

    fn make_context(mode: PermissionMode) -> PermissionContext {
        PermissionContext::new(mode)
    }

    fn make_rule(tool: &str, content: Option<&str>, behavior: RuleBehavior) -> PermissionRule {
        PermissionRule {
            tool_name: tool.to_string(),
            rule_content: content.map(|s| s.to_string()),
            behavior,
            source: RuleSource::User,
        }
    }

    // ── Default mode tests ──

    #[test]
    fn test_default_mode_asks_for_write_tools() {
        let ctx = make_context(PermissionMode::Default);
        let result = ctx.evaluate("Bash", Some("ls"), PermissionDecision::Allow, false);
        assert!(matches!(result, PermissionDecision::Ask { .. }));
        let result = ctx.evaluate("Edit", None, PermissionDecision::Allow, false);
        assert!(matches!(result, PermissionDecision::Ask { .. }));
    }

    #[test]
    fn test_default_mode_allows_read_only() {
        // 复刻 SmartCode 行为：Default 模式下只读工具自动放行
        let ctx = make_context(PermissionMode::Default);
        assert_eq!(ctx.evaluate("Read", None, PermissionDecision::Allow, true), PermissionDecision::Allow);
        assert_eq!(ctx.evaluate("Glob", None, PermissionDecision::Allow, true), PermissionDecision::Allow);
        assert_eq!(ctx.evaluate("Grep", None, PermissionDecision::Allow, true), PermissionDecision::Allow);
    }

    // ── Bypass mode tests ──

    #[test]
    fn test_bypass_mode_allows_everything() {
        let ctx = make_context(PermissionMode::Bypass);
        assert_eq!(ctx.evaluate("Bash", Some("rm -rf /"), PermissionDecision::Allow, false), PermissionDecision::Allow);
        assert_eq!(ctx.evaluate("Edit", None, PermissionDecision::Allow, false), PermissionDecision::Allow);
    }

    #[test]
    fn test_bypass_mode_still_respects_deny_rules() {
        let mut ctx = make_context(PermissionMode::Bypass);
        ctx.add_session_rule(make_rule("Bash", None, RuleBehavior::Deny));
        assert_eq!(ctx.evaluate("Bash", Some("ls"), PermissionDecision::Allow, false), PermissionDecision::Deny);
    }

    // ── Plan mode tests ──

    #[test]
    fn test_plan_mode_allows_read_only() {
        let ctx = make_context(PermissionMode::Plan);
        assert_eq!(ctx.evaluate("Read", None, PermissionDecision::Allow, true), PermissionDecision::Allow);
        assert_eq!(ctx.evaluate("Grep", None, PermissionDecision::Allow, true), PermissionDecision::Allow);
    }

    #[test]
    fn test_plan_mode_asks_for_writes() {
        let ctx = make_context(PermissionMode::Plan);
        let result = ctx.evaluate("Edit", None, PermissionDecision::Allow, false);
        assert!(matches!(result, PermissionDecision::Ask { .. }));
    }

    // ── AcceptEdits mode tests ──

    #[test]
    fn test_accept_edits_allows_file_tools() {
        let ctx = make_context(PermissionMode::AcceptEdits);
        assert_eq!(ctx.evaluate("Edit", None, PermissionDecision::Allow, false), PermissionDecision::Allow);
        assert_eq!(ctx.evaluate("Write", None, PermissionDecision::Allow, false), PermissionDecision::Allow);
        assert_eq!(ctx.evaluate("Read", None, PermissionDecision::Allow, true), PermissionDecision::Allow);
        assert_eq!(ctx.evaluate("Glob", None, PermissionDecision::Allow, true), PermissionDecision::Allow);
        assert_eq!(ctx.evaluate("Grep", None, PermissionDecision::Allow, true), PermissionDecision::Allow);
    }

    #[test]
    fn test_accept_edits_asks_for_bash() {
        let ctx = make_context(PermissionMode::AcceptEdits);
        let result = ctx.evaluate("Bash", Some("ls"), PermissionDecision::Allow, false);
        assert!(matches!(result, PermissionDecision::Ask { .. }));
    }

    // ── DontAsk mode tests ──

    #[test]
    fn test_dont_ask_mode_denies_unmatched() {
        let ctx = make_context(PermissionMode::DontAsk);
        assert_eq!(ctx.evaluate("Bash", Some("ls"), PermissionDecision::Allow, false), PermissionDecision::Deny);
    }

    #[test]
    fn test_dont_ask_mode_allows_with_rule() {
        let mut ctx = make_context(PermissionMode::DontAsk);
        ctx.add_session_rule(make_rule("Bash", None, RuleBehavior::Allow));
        assert_eq!(ctx.evaluate("Bash", Some("ls"), PermissionDecision::Allow, false), PermissionDecision::Allow);
    }

    // ── Auto mode tests ──

    #[test]
    fn test_auto_mode_allows_by_default() {
        let ctx = make_context(PermissionMode::Auto);
        assert_eq!(ctx.evaluate("Bash", Some("ls"), PermissionDecision::Allow, false), PermissionDecision::Allow);
    }

    // ── Rule priority tests ──

    #[test]
    fn test_deny_rule_overrides_mode() {
        let mut ctx = make_context(PermissionMode::Auto);
        ctx.add_session_rule(make_rule("Bash", None, RuleBehavior::Deny));
        assert_eq!(ctx.evaluate("Bash", Some("ls"), PermissionDecision::Allow, false), PermissionDecision::Deny);
    }

    #[test]
    fn test_tool_decision_deny_overrides() {
        let ctx = make_context(PermissionMode::Bypass);
        assert_eq!(ctx.evaluate("Bash", Some("ls"), PermissionDecision::Deny, false), PermissionDecision::Deny);
    }

    #[test]
    fn test_ask_rule_triggers_confirmation() {
        let mut ctx = make_context(PermissionMode::Bypass);
        ctx.add_session_rule(PermissionRule {
            tool_name: "Bash".to_string(),
            rule_content: Some("rm *".to_string()),
            behavior: RuleBehavior::Ask,
            source: RuleSource::User,
        });
        let result = ctx.evaluate("Bash", Some("rm file.txt"), PermissionDecision::Allow, false);
        assert!(matches!(result, PermissionDecision::Ask { .. }));
    }

    #[test]
    fn test_allow_rule_in_default_mode() {
        let mut ctx = make_context(PermissionMode::Default);
        ctx.add_session_rule(make_rule("Bash", Some("npm test*"), RuleBehavior::Allow));
        assert_eq!(ctx.evaluate("Bash", Some("npm test --coverage"), PermissionDecision::Allow, false), PermissionDecision::Allow);
    }

    #[test]
    fn test_allow_rule_does_not_match_other_tool() {
        let mut ctx = make_context(PermissionMode::Default);
        ctx.add_session_rule(make_rule("Bash", None, RuleBehavior::Allow));
        // Allow rule for Bash should not affect Edit
        let result = ctx.evaluate("Edit", None, PermissionDecision::Allow, false);
        assert!(matches!(result, PermissionDecision::Ask { .. }));
    }

    // ── Denial tracking tests ──

    #[test]
    fn test_record_denial_increments() {
        let mut ctx = make_context(PermissionMode::Default);
        assert_eq!(ctx.consecutive_denials, 0);
        assert_eq!(ctx.total_denials, 0);

        ctx.record_denial();
        assert_eq!(ctx.consecutive_denials, 1);
        assert_eq!(ctx.total_denials, 1);

        ctx.record_denial();
        assert_eq!(ctx.consecutive_denials, 2);
        assert_eq!(ctx.total_denials, 2);
    }

    #[test]
    fn test_record_allow_resets_consecutive() {
        let mut ctx = make_context(PermissionMode::Default);
        ctx.record_denial();
        ctx.record_denial();
        assert_eq!(ctx.consecutive_denials, 2);

        ctx.record_allow();
        assert_eq!(ctx.consecutive_denials, 0);
        assert_eq!(ctx.total_denials, 2); // total not reset
    }

    // ── Multiple rules interaction ──

    #[test]
    fn test_deny_rule_beats_allow_rule() {
        let mut ctx = make_context(PermissionMode::Auto);
        ctx.add_session_rule(make_rule("Bash", None, RuleBehavior::Allow));
        ctx.add_session_rule(make_rule("Bash", None, RuleBehavior::Deny));
        // Deny checked first (Phase 1a), so Deny wins
        assert_eq!(ctx.evaluate("Bash", Some("ls"), PermissionDecision::Allow, false), PermissionDecision::Deny);
    }

    #[test]
    fn test_content_deny_does_not_block_blanket() {
        let mut ctx = make_context(PermissionMode::Auto);
        // Content-specific deny rule (has rule_content)
        ctx.add_session_rule(PermissionRule {
            tool_name: "Bash".to_string(),
            rule_content: Some("rm".to_string()),
            behavior: RuleBehavior::Deny,
            source: RuleSource::User,
        });
        // Blanket deny checks rule_content.is_none(), so this content deny won't match Phase 1a
        // The command "ls" does not match rm content, so it falls through to Auto → Allow
        assert_eq!(ctx.evaluate("Bash", Some("ls"), PermissionDecision::Allow, false), PermissionDecision::Allow);
    }

    #[test]
    fn test_wildcard_tool_rule() {
        let mut ctx = make_context(PermissionMode::Default);
        ctx.add_session_rule(make_rule("mcp__*", None, RuleBehavior::Allow));
        assert_eq!(ctx.evaluate("mcp__server1", None, PermissionDecision::Allow, false), PermissionDecision::Allow);
        // Non-matching tool still asks
        let result = ctx.evaluate("Bash", None, PermissionDecision::Allow, false);
        assert!(matches!(result, PermissionDecision::Ask { .. }));
    }
}
