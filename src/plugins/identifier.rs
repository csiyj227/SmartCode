//! Plugin identity
//!
//! Unique plugin identifiers with optional marketplace and version qualifiers.
//! Supports parsing from string specs and source URL normalization.

use anyhow::Result;
use serde::{Deserialize, Serialize};

/// Unique plugin identifier.
#[derive(Debug, Clone, Hash, Eq, PartialEq, Serialize, Deserialize)]
pub struct PluginId {
    /// Plugin name (kebab-case).
    pub name: String,
    /// Optional marketplace source.
    pub marketplace: Option<String>,
    /// Optional version constraint.
    pub version: Option<String>,
}

impl PluginId {
    /// Create a new plugin ID with just a name.
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            marketplace: None,
            version: None,
        }
    }

    /// Create a plugin ID with a marketplace qualifier.
    pub fn with_marketplace(name: &str, marketplace: &str) -> Self {
        Self {
            name: name.to_string(),
            marketplace: Some(marketplace.to_string()),
            version: None,
        }
    }

    /// Parse a plugin spec string.
    ///
    /// Supported formats:
    /// - `"name"` -- just the plugin name
    /// - `"name@marketplace"` -- name with marketplace
    /// - `"name@marketplace@version"` -- name with marketplace and version
    pub fn parse(spec: &str) -> Result<Self> {
        let spec = spec.trim();
        if spec.is_empty() {
            anyhow::bail!("Empty plugin identifier");
        }

        let parts: Vec<&str> = spec.split('@').collect();
        match parts.len() {
            1 => Ok(Self::new(parts[0])),
            2 => Ok(Self {
                name: parts[0].to_string(),
                marketplace: Some(parts[1].to_string()),
                version: None,
            }),
            3 => Ok(Self {
                name: parts[0].to_string(),
                marketplace: Some(parts[1].to_string()),
                version: Some(parts[2].to_string()),
            }),
            _ => anyhow::bail!(
                "Invalid plugin identifier '{}': too many '@' separators",
                spec
            ),
        }
    }

    /// Return a human-readable display name.
    pub fn display_name(&self) -> String {
        let mut result = self.name.clone();
        if let Some(ref mp) = self.marketplace {
            result.push('@');
            result.push_str(mp);
        }
        if let Some(ref ver) = self.version {
            result.push('@');
            result.push_str(ver);
        }
        result
    }
}

impl std::fmt::Display for PluginId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.display_name())
    }
}

/// Normalize a source address for comparison.
///
/// Strips trailing `.git`, normalizes GitHub URLs (SSH to HTTPS), and
/// lowercases the host portion.
pub fn normalize_source(source: &str) -> String {
    let mut s = source.trim().to_string();

    // Strip trailing .git
    if s.ends_with(".git") {
        s = s[..s.len() - 4].to_string();
    }

    // Normalize git@ SSH URLs to HTTPS
    if s.starts_with("git@github.com:") {
        let path = &s["git@github.com:".len()..];
        s = format!("https://github.com/{}", path);
    }

    // Normalize trailing slashes
    while s.ends_with('/') {
        s.pop();
    }

    // Lowercase the scheme and host portion
    if let Some(idx) = s.find("://") {
        let (scheme_host, path) = if let Some(path_idx) = s[idx + 3..].find('/') {
            let split = idx + 3 + path_idx;
            (&s[..split], &s[split..])
        } else {
            (s.as_str(), "")
        };
        s = format!("{}{}", scheme_host.to_lowercase(), path);
    }

    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_plugin_id_new() {
        let id = PluginId::new("my-plugin");
        assert_eq!(id.name, "my-plugin");
        assert!(id.marketplace.is_none());
        assert!(id.version.is_none());
    }

    #[test]
    fn test_plugin_id_with_marketplace() {
        let id = PluginId::with_marketplace("my-plugin", "official");
        assert_eq!(id.name, "my-plugin");
        assert_eq!(id.marketplace, Some("official".to_string()));
    }

    #[test]
    fn test_plugin_id_parse_name_only() {
        let id = PluginId::parse("my-plugin").unwrap();
        assert_eq!(id.name, "my-plugin");
        assert!(id.marketplace.is_none());
        assert!(id.version.is_none());
    }

    #[test]
    fn test_plugin_id_parse_with_marketplace() {
        let id = PluginId::parse("my-plugin@official").unwrap();
        assert_eq!(id.name, "my-plugin");
        assert_eq!(id.marketplace, Some("official".to_string()));
        assert!(id.version.is_none());
    }

    #[test]
    fn test_plugin_id_parse_full() {
        let id = PluginId::parse("my-plugin@official@1.0.0").unwrap();
        assert_eq!(id.name, "my-plugin");
        assert_eq!(id.marketplace, Some("official".to_string()));
        assert_eq!(id.version, Some("1.0.0".to_string()));
    }

    #[test]
    fn test_plugin_id_parse_empty() {
        assert!(PluginId::parse("").is_err());
    }

    #[test]
    fn test_plugin_id_parse_too_many_parts() {
        assert!(PluginId::parse("a@b@c@d").is_err());
    }

    #[test]
    fn test_plugin_id_display() {
        let id = PluginId::parse("my-plugin@official@1.0.0").unwrap();
        assert_eq!(id.display_name(), "my-plugin@official@1.0.0");
        assert_eq!(format!("{}", id), "my-plugin@official@1.0.0");

        let simple = PluginId::new("simple");
        assert_eq!(simple.display_name(), "simple");
    }

    #[test]
    fn test_plugin_id_hash_eq() {
        let a = PluginId::new("test");
        let b = PluginId::new("test");
        assert_eq!(a, b);

        let c = PluginId::new("other");
        assert_ne!(a, c);
    }

    #[test]
    fn test_normalize_source_strip_git() {
        let result = normalize_source("https://github.com/user/repo.git");
        assert_eq!(result, "https://github.com/user/repo");
    }

    #[test]
    fn test_normalize_source_ssh_to_https() {
        let result = normalize_source("git@github.com:user/repo.git");
        assert_eq!(result, "https://github.com/user/repo");
    }

    #[test]
    fn test_normalize_source_trailing_slash() {
        let result = normalize_source("https://github.com/user/repo/");
        assert_eq!(result, "https://github.com/user/repo");
    }

    #[test]
    fn test_normalize_source_lowercase_host() {
        let result = normalize_source("https://GitHub.com/User/Repo");
        assert_eq!(result, "https://github.com/User/Repo");
    }

    #[test]
    fn test_plugin_id_serde_roundtrip() {
        let id = PluginId::parse("my-plugin@official@1.0.0").unwrap();
        let json = serde_json::to_string(&id).unwrap();
        let parsed: PluginId = serde_json::from_str(&json).unwrap();
        assert_eq!(id, parsed);
    }
}
