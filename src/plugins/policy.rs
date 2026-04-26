//! Enterprise policy enforcement
//!
//! Manages allow/block lists for plugin sources to enforce organizational
//! security policies. Blocklist takes priority over allowlist.

/// Plugin source policy enforcer.
///
/// Evaluates whether a plugin source is permitted based on blocklist/allowlist rules.
/// Priority: blocklist (explicit deny) > allowlist (explicit allow) > allow all.
pub struct PluginPolicy {
    /// Sources explicitly blocked.
    blocklist: Vec<PolicyEntry>,
    /// If set, only these sources are allowed. If None, all non-blocked sources pass.
    allowlist: Option<Vec<PolicyEntry>>,
}

/// A policy entry matching sources by pattern.
pub struct PolicyEntry {
    /// Exact source string or pattern.
    pub source: String,
    /// Optional host pattern (simple glob matching).
    pub host_pattern: Option<String>,
    /// Optional path pattern (simple glob matching).
    pub path_pattern: Option<String>,
}

impl PluginPolicy {
    /// Create a new empty policy (everything allowed).
    pub fn new() -> Self {
        Self {
            blocklist: Vec::new(),
            allowlist: None,
        }
    }

    /// Load policy from settings (placeholder -- returns empty policy).
    pub fn load_from_settings() -> Self {
        // In production, this would read from ~/.smartcode/settings.json
        // or an enterprise policy file. For now, return permissive default.
        Self::new()
    }

    /// Create a policy with explicit block and allow lists.
    pub fn with_lists(blocklist: Vec<PolicyEntry>, allowlist: Option<Vec<PolicyEntry>>) -> Self {
        Self {
            blocklist,
            allowlist,
        }
    }

    /// Add an entry to the blocklist.
    pub fn block(&mut self, entry: PolicyEntry) {
        self.blocklist.push(entry);
    }

    /// Set the allowlist. Pass `None` to allow everything not blocked.
    pub fn set_allowlist(&mut self, allowlist: Option<Vec<PolicyEntry>>) {
        self.allowlist = allowlist;
    }

    /// Check if a source is allowed.
    ///
    /// Priority: blocklist > allowlist > allow all.
    pub fn is_source_allowed(&self, source: &str) -> bool {
        // 1. Check blocklist (explicit denies) -- fastest exit
        if self.is_blocked(source) {
            return false;
        }
        // 2. Check allowlist (if set, source must match)
        match &self.allowlist {
            None => true,
            Some(list) => list.iter().any(|entry| self.matches(entry, source)),
        }
    }

    /// Check if a source matches any blocklist entry.
    fn is_blocked(&self, source: &str) -> bool {
        self.blocklist.iter().any(|entry| self.matches(entry, source))
    }

    /// Check if a source matches a policy entry.
    fn matches(&self, entry: &PolicyEntry, source: &str) -> bool {
        // Exact source match
        if entry.source == source || entry.source == "*" {
            return true;
        }

        // Host pattern matching
        if let Some(ref host_pattern) = entry.host_pattern {
            if let Some(host) = Self::extract_host(source) {
                if Self::glob_match(host_pattern, &host) {
                    return true;
                }
            }
        }

        // Path pattern matching
        if let Some(ref path_pattern) = entry.path_pattern {
            if let Some(path) = Self::extract_path(source) {
                if Self::glob_match(path_pattern, &path) {
                    return true;
                }
            }
        }

        false
    }

    /// Extract the host portion from a URL-like source.
    fn extract_host(source: &str) -> Option<String> {
        if let Some(idx) = source.find("://") {
            let after_scheme = &source[idx + 3..];
            let host_end = after_scheme.find('/').unwrap_or(after_scheme.len());
            Some(after_scheme[..host_end].to_string())
        } else {
            None
        }
    }

    /// Extract the path portion from a URL-like source.
    fn extract_path(source: &str) -> Option<String> {
        if let Some(idx) = source.find("://") {
            let after_scheme = &source[idx + 3..];
            if let Some(path_start) = after_scheme.find('/') {
                return Some(after_scheme[path_start..].to_string());
            }
        }
        None
    }

    /// Simple glob matching with `*` as wildcard.
    fn glob_match(pattern: &str, value: &str) -> bool {
        if pattern == "*" {
            return true;
        }
        if pattern.starts_with('*') && pattern.ends_with('*') {
            let inner = &pattern[1..pattern.len() - 1];
            return value.contains(inner);
        }
        if pattern.starts_with('*') {
            return value.ends_with(&pattern[1..]);
        }
        if pattern.ends_with('*') {
            return value.starts_with(&pattern[..pattern.len() - 1]);
        }
        pattern == value
    }
}

impl Default for PluginPolicy {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(source: &str) -> PolicyEntry {
        PolicyEntry {
            source: source.to_string(),
            host_pattern: None,
            path_pattern: None,
        }
    }

    fn host_entry(host: &str) -> PolicyEntry {
        PolicyEntry {
            source: String::new(),
            host_pattern: Some(host.to_string()),
            path_pattern: None,
        }
    }

    fn path_entry(path: &str) -> PolicyEntry {
        PolicyEntry {
            source: String::new(),
            host_pattern: None,
            path_pattern: Some(path.to_string()),
        }
    }

    #[test]
    fn test_empty_policy_allows_all() {
        let policy = PluginPolicy::new();
        assert!(policy.is_source_allowed("https://github.com/user/repo"));
        assert!(policy.is_source_allowed("anything"));
    }

    #[test]
    fn test_blocklist_exact() {
        let mut policy = PluginPolicy::new();
        policy.block(entry("https://evil.com/malware"));
        assert!(!policy.is_source_allowed("https://evil.com/malware"));
        assert!(policy.is_source_allowed("https://good.com/plugin"));
    }

    #[test]
    fn test_blocklist_wildcard() {
        let mut policy = PluginPolicy::new();
        policy.block(entry("*"));
        assert!(!policy.is_source_allowed("anything"));
    }

    #[test]
    fn test_blocklist_host_pattern() {
        let mut policy = PluginPolicy::new();
        policy.block(host_entry("*.evil.com"));
        assert!(!policy.is_source_allowed("https://malware.evil.com/plugin"));
        assert!(policy.is_source_allowed("https://github.com/user/repo"));
    }

    #[test]
    fn test_blocklist_path_pattern() {
        let mut policy = PluginPolicy::new();
        policy.block(path_entry("/banned/*"));
        assert!(!policy.is_source_allowed("https://registry.com/banned/plugin"));
        assert!(policy.is_source_allowed("https://registry.com/good/plugin"));
    }

    #[test]
    fn test_allowlist_restricts() {
        let policy = PluginPolicy::with_lists(
            vec![],
            Some(vec![entry("https://official.com/plugin")]),
        );
        assert!(policy.is_source_allowed("https://official.com/plugin"));
        assert!(!policy.is_source_allowed("https://random.com/plugin"));
    }

    #[test]
    fn test_blocklist_overrides_allowlist() {
        let policy = PluginPolicy::with_lists(
            vec![entry("https://official.com/banned")],
            Some(vec![host_entry("official.com")]),
        );
        // This exact source is blocked even though the host is allowed
        assert!(!policy.is_source_allowed("https://official.com/banned"));
        // Other paths on the host are allowed
        assert!(policy.is_source_allowed("https://official.com/good"));
    }

    #[test]
    fn test_load_from_settings() {
        let policy = PluginPolicy::load_from_settings();
        // Default policy allows everything
        assert!(policy.is_source_allowed("anything"));
    }

    #[test]
    fn test_extract_host() {
        assert_eq!(
            PluginPolicy::extract_host("https://github.com/user/repo"),
            Some("github.com".to_string())
        );
        assert_eq!(
            PluginPolicy::extract_host("http://localhost:8080/path"),
            Some("localhost:8080".to_string())
        );
        assert_eq!(PluginPolicy::extract_host("no-scheme"), None);
    }

    #[test]
    fn test_extract_path() {
        assert_eq!(
            PluginPolicy::extract_path("https://github.com/user/repo"),
            Some("/user/repo".to_string())
        );
        assert_eq!(PluginPolicy::extract_path("https://host"), None);
    }

    #[test]
    fn test_glob_match() {
        assert!(PluginPolicy::glob_match("*", "anything"));
        assert!(PluginPolicy::glob_match("*.com", "example.com"));
        assert!(PluginPolicy::glob_match("github.*", "github.com"));
        assert!(PluginPolicy::glob_match("*hub*", "github.com"));
        assert!(PluginPolicy::glob_match("exact", "exact"));
        assert!(!PluginPolicy::glob_match("exact", "other"));
    }
}
