/// Shell 规则匹配引擎
///
/// 支持灵活的工具+内容匹配模式：
/// - 工具名精确匹配：`Bash`
/// - 工具名通配符：`mcp__*`
/// - 命令前缀匹配：`Bash(npm test)`
/// - 路径 Glob 匹配：`Edit(/src/**/*.rs)`
/// - 规则冲突解决：最具体的规则优先
use super::rules::{PermissionRule, RuleBehavior, RuleSource};

/// 规则匹配器
pub struct ShellRuleMatcher;

/// 匹配结果
#[derive(Debug, Clone)]
pub struct MatchResult {
    pub matched: bool,
    pub behavior: RuleBehavior,
    pub source: RuleSource,
    /// 匹配的具体程度（越高越具体）
    pub specificity: u32,
    /// 匹配的规则（用于审计日志）
    pub rule_desc: String,
}

impl ShellRuleMatcher {
    /// 在规则列表中查找最佳匹配
    ///
    /// 返回最具体的匹配规则。如果有多个同等具体的规则，
    /// 取优先级最高的来源。
    pub fn find_best_match(
        rules: &[PermissionRule],
        tool_name: &str,
        content: Option<&str>,
    ) -> Option<MatchResult> {
        let mut best: Option<MatchResult> = None;

        for rule in rules {
            if let Some(result) = Self::match_rule(rule, tool_name, content) {
                if result.matched {
                    let is_better = match &best {
                        None => true,
                        Some(prev) => {
                            // 更具体的规则优先
                            if result.specificity > prev.specificity {
                                true
                            } else if result.specificity == prev.specificity {
                                // 同等具体：更高优先级来源胜出
                                (result.source as u8) > (prev.source as u8)
                            } else {
                                false
                            }
                        }
                    };
                    if is_better {
                        best = Some(result);
                    }
                }
            }
        }

        best
    }

    /// 匹配单条规则
    fn match_rule(
        rule: &PermissionRule,
        tool_name: &str,
        content: Option<&str>,
    ) -> Option<MatchResult> {
        // ── Step 1: 解析工具名模式 ──
        // 支持格式：
        //   "Bash"           — 精确匹配工具名
        //   "mcp__*"         — 通配符工具名
        //   "Bash(npm test)" — 工具名 + 命令前缀
        //   "Edit(/src/**)"  — 工具名 + 路径 glob

        let (tool_pattern, content_pattern) = Self::parse_tool_pattern(&rule.tool_name);

        // 匹配工具名
        if !Self::match_tool_name(tool_pattern, tool_name) {
            return None;
        }

        // 计算基础具体程度
        let mut specificity: u32 = 0;

        // 精确工具名比通配符更具体
        if !tool_pattern.contains('*') {
            specificity += 10;
        } else {
            specificity += 5;
        }

        // ── Step 2: 匹配内容模式 ──
        let content_matched = match (content_pattern, &rule.rule_content, content) {
            // 括号内模式优先（如 "Bash(npm test)"）
            (Some(pattern), _, Some(content)) => {
                let m = Self::match_content(pattern, content);
                if m {
                    specificity += Self::content_specificity(pattern);
                }
                m
            }
            // rule_content 字段模式
            (None, Some(pattern), Some(content)) => {
                let m = Self::match_content(pattern, content);
                if m {
                    specificity += Self::content_specificity(pattern);
                }
                m
            }
            // 有模式但无内容 → 不匹配
            (Some(_), _, None) => false,
            (None, Some(_), None) => false,
            // 无模式 → 通配匹配
            (None, None, _) => {
                specificity += 1; // 低具体程度
                true
            }
        };

        if !content_matched {
            return None;
        }

        Some(MatchResult {
            matched: true,
            behavior: rule.behavior,
            source: rule.source,
            specificity,
            rule_desc: format!("{}:{}", rule.tool_name,
                rule.rule_content.as_deref().unwrap_or("*")),
        })
    }

    /// 解析工具名模式：分离工具名和括号内的内容模式
    ///
    /// "Bash(npm test)" → ("Bash", Some("npm test"))
    /// "Edit(/src/**)"  → ("Edit", Some("/src/**"))
    /// "Bash"           → ("Bash", None)
    fn parse_tool_pattern(pattern: &str) -> (&str, Option<&str>) {
        if let Some(paren_start) = pattern.find('(') {
            if pattern.ends_with(')') {
                let tool = &pattern[..paren_start];
                let content = &pattern[paren_start + 1..pattern.len() - 1];
                return (tool, Some(content));
            }
        }
        (pattern, None)
    }

    /// 匹配工具名（支持通配符）
    fn match_tool_name(pattern: &str, name: &str) -> bool {
        if pattern == name {
            return true;
        }
        if pattern == "*" {
            return true;
        }
        if pattern.ends_with('*') {
            let prefix = &pattern[..pattern.len() - 1];
            return name.starts_with(prefix);
        }
        false
    }

    /// 匹配内容（支持多种模式）
    fn match_content(pattern: &str, content: &str) -> bool {
        // 精确匹配
        if pattern == content {
            return true;
        }

        // 前缀匹配（命令前缀）
        if content.starts_with(pattern) {
            return true;
        }

        // Glob 模式匹配
        if pattern.contains('*') || pattern.contains('?') {
            return Self::glob_match(pattern, content);
        }

        false
    }

    /// 简单 Glob 匹配
    ///
    /// 支持：
    /// - `*` 匹配任意字符（不含路径分隔符）
    /// - `**` 匹配任意路径（含分隔符）
    /// - `?` 匹配单个字符
    fn glob_match(pattern: &str, text: &str) -> bool {
        // 将 glob 模式转换为正则表达式
        let mut regex = String::from("^");
        let mut chars = pattern.chars().peekable();

        while let Some(ch) = chars.next() {
            match ch {
                '*' => {
                    if chars.peek() == Some(&'*') {
                        chars.next(); // 消费第二个 *
                        // 跳过可能的路径分隔符
                        if chars.peek() == Some(&'/') {
                            chars.next();
                        }
                        regex.push_str(".*"); // ** 匹配任意路径
                    } else {
                        regex.push_str("[^/]*"); // * 不匹配路径分隔符
                    }
                }
                '?' => regex.push('.'),
                '.' | '+' | '(' | ')' | '[' | ']' | '{' | '}' | '^' | '$' | '|' | '\\' => {
                    regex.push('\\');
                    regex.push(ch);
                }
                _ => regex.push(ch),
            }
        }
        regex.push('$');

        // 简单正则匹配（不依赖 regex crate）
        // 对于简单模式使用手动匹配
        Self::simple_regex_match(&regex, text)
    }

    /// 简单正则匹配（仅支持 `.` `*` `[^/]*` `.*`）
    ///
    /// 为避免引入 regex crate，使用简化的匹配逻辑。
    fn simple_regex_match(pattern: &str, text: &str) -> bool {
        // 去掉 ^ 和 $ 锚点
        let pattern = pattern.trim_start_matches('^').trim_end_matches('$');

        // 直接用 glob crate 进行匹配（项目已依赖 glob crate）
        // 但 glob crate 只做文件系统匹配，这里用简单递归
        Self::wildcard_match(pattern.as_bytes(), text.as_bytes())
    }

    /// 通配符递归匹配
    fn wildcard_match(pattern: &[u8], text: &[u8]) -> bool {
        if pattern.is_empty() {
            return text.is_empty();
        }

        // 检查 [^/]* 模式
        if pattern.starts_with(b"[^/]*") {
            let rest_pattern = &pattern[5..];
            // 尝试匹配 0 到 N 个非 / 字符
            for i in 0..=text.len() {
                if i > 0 && text[i - 1] == b'/' {
                    break; // 不匹配 /
                }
                if Self::wildcard_match(rest_pattern, &text[i..]) {
                    return true;
                }
            }
            return false;
        }

        // 检查 .* 模式
        if pattern.starts_with(b".*") {
            let rest_pattern = &pattern[2..];
            for i in 0..=text.len() {
                if Self::wildcard_match(rest_pattern, &text[i..]) {
                    return true;
                }
            }
            return false;
        }

        // 检查 . 模式（单个字符）
        if pattern[0] == b'.' && !pattern.starts_with(b".*") {
            if text.is_empty() {
                return false;
            }
            return Self::wildcard_match(&pattern[1..], &text[1..]);
        }

        // 检查转义字符
        if pattern[0] == b'\\' && pattern.len() > 1 {
            if text.is_empty() || text[0] != pattern[1] {
                return false;
            }
            return Self::wildcard_match(&pattern[2..], &text[1..]);
        }

        // 普通字符匹配
        if text.is_empty() || pattern[0] != text[0] {
            return false;
        }
        Self::wildcard_match(&pattern[1..], &text[1..])
    }

    /// 计算内容模式的具体程度
    fn content_specificity(pattern: &str) -> u32 {
        let base = pattern.len() as u32;
        let wildcard_penalty: u32 = pattern.matches('*').count() as u32 * 5;
        base.saturating_sub(wildcard_penalty).max(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_rule(tool: &str, content: Option<&str>, behavior: RuleBehavior, source: RuleSource) -> PermissionRule {
        PermissionRule {
            tool_name: tool.to_string(),
            rule_content: content.map(|s| s.to_string()),
            behavior,
            source,
        }
    }

    #[test]
    fn test_exact_tool_match() {
        let rules = vec![
            make_rule("Bash", None, RuleBehavior::Allow, RuleSource::User),
        ];
        let result = ShellRuleMatcher::find_best_match(&rules, "Bash", None);
        assert!(result.is_some());
        assert_eq!(result.unwrap().behavior, RuleBehavior::Allow);
    }

    #[test]
    fn test_wildcard_tool_match() {
        let rules = vec![
            make_rule("mcp__*", None, RuleBehavior::Allow, RuleSource::User),
        ];
        let result = ShellRuleMatcher::find_best_match(&rules, "mcp__server1", None);
        assert!(result.is_some());
    }

    #[test]
    fn test_command_prefix_match() {
        let rules = vec![
            make_rule("Bash(npm test)", None, RuleBehavior::Allow, RuleSource::User),
        ];
        let result = ShellRuleMatcher::find_best_match(&rules, "Bash", Some("npm test --coverage"));
        assert!(result.is_some());
        assert_eq!(result.unwrap().behavior, RuleBehavior::Allow);
    }

    #[test]
    fn test_command_prefix_no_match() {
        let rules = vec![
            make_rule("Bash(npm test)", None, RuleBehavior::Allow, RuleSource::User),
        ];
        let result = ShellRuleMatcher::find_best_match(&rules, "Bash", Some("npm publish"));
        assert!(result.is_none());
    }

    #[test]
    fn test_path_glob_match() {
        let rules = vec![
            make_rule("Edit", Some("/src/**/*.rs"), RuleBehavior::Allow, RuleSource::User),
        ];
        let result = ShellRuleMatcher::find_best_match(&rules, "Edit", Some("/src/main.rs"));
        assert!(result.is_some());

        let result2 = ShellRuleMatcher::find_best_match(&rules, "Edit", Some("/tests/foo.rs"));
        assert!(result2.is_none());
    }

    #[test]
    fn test_specificity_resolution() {
        let rules = vec![
            // 宽泛规则：允许所有 Bash
            make_rule("Bash", None, RuleBehavior::Allow, RuleSource::User),
            // 具体规则：拒绝 rm 命令
            make_rule("Bash(rm )", None, RuleBehavior::Deny, RuleSource::User),
        ];

        // "ls" 只匹配宽泛规则 → Allow
        let result = ShellRuleMatcher::find_best_match(&rules, "Bash", Some("ls -la"));
        assert!(result.is_some());
        assert_eq!(result.unwrap().behavior, RuleBehavior::Allow);

        // "rm file" 匹配更具体的 Deny 规则
        let result2 = ShellRuleMatcher::find_best_match(&rules, "Bash", Some("rm file.txt"));
        assert!(result2.is_some());
        assert_eq!(result2.unwrap().behavior, RuleBehavior::Deny);
    }

    #[test]
    fn test_source_priority() {
        let rules = vec![
            make_rule("Bash", None, RuleBehavior::Allow, RuleSource::Session),
            make_rule("Bash", None, RuleBehavior::Deny, RuleSource::Policy),
        ];
        // 同等具体程度，Policy (7) > Session (1)
        let result = ShellRuleMatcher::find_best_match(&rules, "Bash", None);
        assert!(result.is_some());
        assert_eq!(result.unwrap().behavior, RuleBehavior::Deny);
    }

    #[test]
    fn test_no_match() {
        let rules = vec![
            make_rule("Edit", None, RuleBehavior::Allow, RuleSource::User),
        ];
        let result = ShellRuleMatcher::find_best_match(&rules, "Bash", None);
        assert!(result.is_none());
    }

    #[test]
    fn test_parse_tool_pattern() {
        assert_eq!(ShellRuleMatcher::parse_tool_pattern("Bash"), ("Bash", None));
        assert_eq!(ShellRuleMatcher::parse_tool_pattern("Bash(npm test)"), ("Bash", Some("npm test")));
        assert_eq!(ShellRuleMatcher::parse_tool_pattern("Edit(/src/**)"), ("Edit", Some("/src/**")));
    }
}
