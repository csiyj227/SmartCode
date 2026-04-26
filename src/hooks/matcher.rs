//! Hook 条件匹配器
//!
//! 提供灵活的模式匹配机制，支持精确匹配、前缀匹配、
//! glob 模式匹配、全匹配和否定匹配（! 前缀）。
//! 用于决定 hook 是否应用于特定工具、路径或命令。

/// 条件匹配模式
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MatchPattern {
    /// 精确匹配
    Exact(String),
    /// 前缀匹配
    Prefix(String),
    /// Glob 模式匹配（支持 `*` 和 `?`）
    Glob(String),
    /// 匹配所有
    All,
    /// 否定匹配：匹配不满足内部模式的值
    Negated(Box<MatchPattern>),
}

impl MatchPattern {
    /// 从字符串解析匹配模式
    ///
    /// - `"*"` -> `All`
    /// - `"!pattern"` -> `Negated(parse(pattern))`
    /// - 包含 `*` 或 `?` -> `Glob`
    /// - 以 `*` 结尾的前缀 -> `Prefix`（优化路径）
    /// - 其他 -> `Exact`
    pub fn parse(pattern: &str) -> Self {
        // Handle negation prefix
        if let Some(inner) = pattern.strip_prefix('!') {
            let inner_pattern = Self::parse_inner(inner);
            return Self::Negated(Box::new(inner_pattern));
        }

        Self::parse_inner(pattern)
    }

    /// Parse without checking for negation (inner pattern)
    fn parse_inner(pattern: &str) -> Self {
        if pattern == "*" {
            Self::All
        } else if pattern.ends_with('*') && !pattern[..pattern.len() - 1].contains('*') && !pattern.contains('?') {
            // 仅末尾有 * 且无其他通配符：视为前缀匹配
            Self::Prefix(pattern[..pattern.len() - 1].to_string())
        } else if pattern.contains('*') || pattern.contains('?') {
            Self::Glob(pattern.to_string())
        } else {
            Self::Exact(pattern.to_string())
        }
    }

    /// 检查是否匹配给定值
    pub fn matches(&self, value: &str) -> bool {
        match self {
            Self::All => true,
            Self::Exact(pattern) => value == pattern,
            Self::Prefix(prefix) => value.starts_with(prefix.as_str()),
            Self::Glob(pattern) => Self::glob_match(pattern, value),
            Self::Negated(inner) => !inner.matches(value),
        }
    }

    /// 简单的 glob 匹配实现
    ///
    /// 支持 `*`（匹配任意多个字符）和 `?`（匹配单个字符）。
    fn glob_match(pattern: &str, value: &str) -> bool {
        let pattern_chars: Vec<char> = pattern.chars().collect();
        let value_chars: Vec<char> = value.chars().collect();
        Self::glob_match_recursive(&pattern_chars, &value_chars, 0, 0)
    }

    fn glob_match_recursive(
        pattern: &[char],
        value: &[char],
        pi: usize,
        vi: usize,
    ) -> bool {
        // 两者都到达末尾
        if pi == pattern.len() && vi == value.len() {
            return true;
        }

        // pattern 到达末尾但 value 还有剩余
        if pi == pattern.len() {
            return false;
        }

        // 当前 pattern 字符是 *
        if pattern[pi] == '*' {
            // * 匹配零个或多个字符
            // 尝试 * 匹配零个字符
            if Self::glob_match_recursive(pattern, value, pi + 1, vi) {
                return true;
            }
            // 尝试 * 匹配一个或多个字符
            if vi < value.len() && Self::glob_match_recursive(pattern, value, pi, vi + 1) {
                return true;
            }
            return false;
        }

        // value 到达末尾但 pattern 还有非 * 字符
        if vi == value.len() {
            return false;
        }

        // 当前 pattern 字符是 ? 或精确匹配
        if pattern[pi] == '?' || pattern[pi] == value[vi] {
            return Self::glob_match_recursive(pattern, value, pi + 1, vi + 1);
        }

        false
    }
}

/// Hook 条件匹配器
///
/// 用于判断 hook 是否应该应用于特定工具、路径或命令。
/// 支持多维度匹配：工具名、路径模式和命令模式。
#[derive(Debug, Clone)]
pub struct HookMatcher {
    /// 工具名称匹配模式
    pub tool_pattern: Option<MatchPattern>,
    /// 路径匹配模式 (for file-related hooks)
    pub path_pattern: Option<MatchPattern>,
    /// 命令匹配模式 (for bash/shell hooks)
    pub command_pattern: Option<MatchPattern>,
}

impl HookMatcher {
    /// 创建新的匹配器 (tool name only)
    pub fn new(tool_pattern: Option<&str>) -> Self {
        Self {
            tool_pattern: tool_pattern.map(MatchPattern::parse),
            path_pattern: None,
            command_pattern: None,
        }
    }

    /// 创建匹配所有工具的匹配器
    pub fn match_all() -> Self {
        Self {
            tool_pattern: Some(MatchPattern::All),
            path_pattern: None,
            command_pattern: None,
        }
    }

    /// Create a matcher with all three patterns
    pub fn full(
        tool_pattern: Option<&str>,
        path_pattern: Option<&str>,
        command_pattern: Option<&str>,
    ) -> Self {
        Self {
            tool_pattern: tool_pattern.map(MatchPattern::parse),
            path_pattern: path_pattern.map(MatchPattern::parse),
            command_pattern: command_pattern.map(MatchPattern::parse),
        }
    }

    /// Set the path pattern
    pub fn with_path_pattern(mut self, pattern: &str) -> Self {
        self.path_pattern = Some(MatchPattern::parse(pattern));
        self
    }

    /// Set the command pattern
    pub fn with_command_pattern(mut self, pattern: &str) -> Self {
        self.command_pattern = Some(MatchPattern::parse(pattern));
        self
    }

    /// 检查是否匹配给定工具
    ///
    /// 如果没有配置工具模式，默认匹配所有工具。
    pub fn matches_tool(&self, tool_name: &str) -> bool {
        match &self.tool_pattern {
            Some(pattern) => pattern.matches(tool_name),
            None => true, // 无模式时匹配所有
        }
    }

    /// Check if a path matches the path pattern
    pub fn matches_path(&self, path: &str) -> bool {
        match &self.path_pattern {
            Some(pattern) => pattern.matches(path),
            None => true,
        }
    }

    /// Check if a command matches the command pattern
    pub fn matches_command(&self, command: &str) -> bool {
        match &self.command_pattern {
            Some(pattern) => pattern.matches(command),
            None => true,
        }
    }

    /// Check if all configured patterns match
    pub fn matches(&self, tool_name: &str, path: Option<&str>, command: Option<&str>) -> bool {
        if !self.matches_tool(tool_name) {
            return false;
        }
        if let Some(p) = path {
            if !self.matches_path(p) {
                return false;
            }
        }
        if let Some(c) = command {
            if !self.matches_command(c) {
                return false;
            }
        }
        true
    }
}

/// Parse a comma-separated list of patterns into a Vec of MatchPattern
pub fn parse_pattern_list(patterns: &str) -> Vec<MatchPattern> {
    patterns
        .split(',')
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .map(MatchPattern::parse)
        .collect()
}

/// Check if any pattern in a list matches a value
pub fn any_pattern_matches(patterns: &[MatchPattern], value: &str) -> bool {
    patterns.iter().any(|p| p.matches(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试精确匹配
    #[test]
    fn test_exact_match() {
        let pattern = MatchPattern::parse("bash");
        assert!(pattern.matches("bash"));
        assert!(!pattern.matches("fish"));
        assert!(!pattern.matches("bash_tool"));
    }

    /// 测试全匹配
    #[test]
    fn test_all_match() {
        let pattern = MatchPattern::parse("*");
        assert_eq!(pattern, MatchPattern::All);
        assert!(pattern.matches("anything"));
        assert!(pattern.matches(""));
    }

    /// 测试前缀匹配
    #[test]
    fn test_prefix_match() {
        let pattern = MatchPattern::parse("file_*");
        assert!(matches!(pattern, MatchPattern::Prefix(_)));
        assert!(pattern.matches("file_read"));
        assert!(pattern.matches("file_write"));
        assert!(!pattern.matches("bash"));
    }

    /// 测试 glob 匹配
    #[test]
    fn test_glob_match() {
        let pattern = MatchPattern::parse("*_tool");
        assert!(pattern.matches("bash_tool"));
        assert!(pattern.matches("read_tool"));
        assert!(!pattern.matches("tool_read"));

        let pattern2 = MatchPattern::parse("t?st");
        assert!(pattern2.matches("test"));
        assert!(pattern2.matches("tast"));
        assert!(!pattern2.matches("toast"));
    }

    /// 测试 HookMatcher
    #[test]
    fn test_hook_matcher() {
        let matcher = HookMatcher::new(Some("bash"));
        assert!(matcher.matches_tool("bash"));
        assert!(!matcher.matches_tool("fish"));

        let matcher_all = HookMatcher::new(None);
        assert!(matcher_all.matches_tool("anything"));

        let matcher_glob = HookMatcher::new(Some("file_*"));
        assert!(matcher_glob.matches_tool("file_read"));
        assert!(!matcher_glob.matches_tool("bash"));
    }

    /// 测试 match_all 构造
    #[test]
    fn test_match_all_constructor() {
        let matcher = HookMatcher::match_all();
        assert!(matcher.matches_tool("bash"));
        assert!(matcher.matches_tool("anything"));
    }

    // ── Negation tests ──

    #[test]
    fn test_negated_exact() {
        let pattern = MatchPattern::parse("!bash");
        assert!(!pattern.matches("bash"));
        assert!(pattern.matches("fish"));
        assert!(pattern.matches("zsh"));
    }

    #[test]
    fn test_negated_glob() {
        let pattern = MatchPattern::parse("!*.tmp");
        assert!(!pattern.matches("file.tmp"));
        assert!(pattern.matches("file.rs"));
        assert!(pattern.matches("file.txt"));
    }

    #[test]
    fn test_negated_prefix() {
        let pattern = MatchPattern::parse("!test_*");
        assert!(!pattern.matches("test_foo"));
        assert!(!pattern.matches("test_bar"));
        assert!(pattern.matches("prod_foo"));
    }

    #[test]
    fn test_negated_all() {
        // !* matches nothing
        let pattern = MatchPattern::parse("!*");
        assert!(!pattern.matches("anything"));
        assert!(!pattern.matches(""));
    }

    // ── Path pattern tests ──

    #[test]
    fn test_path_pattern() {
        let matcher = HookMatcher::new(Some("*"))
            .with_path_pattern("src/*.rs");
        assert!(matcher.matches_path("src/main.rs"));
        assert!(!matcher.matches_path("tests/test.rs"));
    }

    #[test]
    fn test_path_pattern_negated() {
        let matcher = HookMatcher::new(Some("*"))
            .with_path_pattern("!*.lock");
        assert!(matcher.matches_path("Cargo.toml"));
        assert!(!matcher.matches_path("Cargo.lock"));
    }

    // ── Command pattern tests ──

    #[test]
    fn test_command_pattern() {
        let matcher = HookMatcher::new(Some("bash"))
            .with_command_pattern("git *");
        assert!(matcher.matches_command("git status"));
        assert!(matcher.matches_command("git push"));
        assert!(!matcher.matches_command("cargo build"));
    }

    #[test]
    fn test_command_pattern_negated() {
        let matcher = HookMatcher::new(Some("bash"))
            .with_command_pattern("!rm *");
        assert!(matcher.matches_command("ls -la"));
        assert!(!matcher.matches_command("rm -rf /"));
    }

    // ── Full matcher tests ──

    #[test]
    fn test_full_matcher() {
        let matcher = HookMatcher::full(
            Some("bash"),
            Some("src/*"),
            Some("git *"),
        );
        assert!(matcher.matches("bash", Some("src/main.rs"), Some("git status")));
        assert!(!matcher.matches("fish", Some("src/main.rs"), Some("git status")));
        assert!(!matcher.matches("bash", Some("tests/t.rs"), Some("git status")));
        assert!(!matcher.matches("bash", Some("src/main.rs"), Some("cargo build")));
    }

    #[test]
    fn test_full_matcher_optional_fields() {
        let matcher = HookMatcher::full(Some("bash"), None, None);
        assert!(matcher.matches("bash", None, None));
        assert!(matcher.matches("bash", Some("any/path"), Some("any command")));
    }

    // ── Pattern list tests ──

    #[test]
    fn test_parse_pattern_list() {
        let patterns = parse_pattern_list("bash, fish, zsh");
        assert_eq!(patterns.len(), 3);
        assert!(any_pattern_matches(&patterns, "bash"));
        assert!(any_pattern_matches(&patterns, "fish"));
        assert!(any_pattern_matches(&patterns, "zsh"));
        assert!(!any_pattern_matches(&patterns, "sh"));
    }

    #[test]
    fn test_parse_pattern_list_with_globs() {
        let patterns = parse_pattern_list("file_*, !file_delete");
        assert_eq!(patterns.len(), 2);
        // file_* matches file_read
        assert!(patterns[0].matches("file_read"));
        // !file_delete does NOT match file_delete
        assert!(!patterns[1].matches("file_delete"));
        // !file_delete matches file_read
        assert!(patterns[1].matches("file_read"));
    }

    #[test]
    fn test_parse_pattern_list_empty() {
        let patterns = parse_pattern_list("");
        assert!(patterns.is_empty());
    }
}
