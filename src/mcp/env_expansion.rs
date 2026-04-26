use std::env;
use regex::Regex;

/// Expand environment variables in MCP server configurations
/// Supports: ${VAR}, $VAR, ${VAR:-default}
pub fn expand_env_vars(input: &str) -> String {
    let re = Regex::new(r"\$\{(\w+)(?::-(.*?))?\}|\$(\w+)").unwrap();
    re.replace_all(input, |caps: &regex::Captures| {
        let var_name = caps.get(1).or(caps.get(3)).map(|m| m.as_str()).unwrap_or("");
        let default = caps.get(2).map(|m| m.as_str()).unwrap_or("");
        env::var(var_name).unwrap_or_else(|_| default.to_string())
    })
    .to_string()
}

/// Expand common path variables
pub fn expand_path(path: &str) -> String {
    let expanded = path.replace(
        "~",
        &dirs::home_dir()
            .unwrap_or_default()
            .to_string_lossy(),
    );
    expand_env_vars(&expanded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_expand_env_vars_braced() {
        env::set_var("SMARTCODE_TEST_VAR", "hello");
        assert_eq!(expand_env_vars("${SMARTCODE_TEST_VAR}"), "hello");
        env::remove_var("SMARTCODE_TEST_VAR");
    }

    #[test]
    fn test_expand_env_vars_bare() {
        env::set_var("SMARTCODE_TEST_VAR2", "world");
        assert_eq!(expand_env_vars("$SMARTCODE_TEST_VAR2/path"), "world/path");
        env::remove_var("SMARTCODE_TEST_VAR2");
    }

    #[test]
    fn test_expand_env_vars_default() {
        assert_eq!(
            expand_env_vars("${SMARTCODE_NONEXISTENT_VAR:-fallback}"),
            "fallback"
        );
    }

    #[test]
    fn test_expand_env_vars_missing_no_default() {
        assert_eq!(
            expand_env_vars("${SMARTCODE_NONEXISTENT_VAR2}"),
            ""
        );
    }

    #[test]
    fn test_expand_path_tilde() {
        let result = expand_path("~/some/path");
        assert!(!result.starts_with('~'));
        assert!(result.ends_with("/some/path"));
    }

    #[test]
    fn test_expand_path_with_env() {
        env::set_var("SMARTCODE_TEST_DIR", "/opt/mcp");
        let result = expand_path("${SMARTCODE_TEST_DIR}/server.js");
        assert_eq!(result, "/opt/mcp/server.js");
        env::remove_var("SMARTCODE_TEST_DIR");
    }

    #[test]
    fn test_expand_no_vars() {
        assert_eq!(expand_env_vars("plain string"), "plain string");
    }

    #[test]
    fn test_expand_multiple_vars() {
        env::set_var("SMARTCODE_A", "foo");
        env::set_var("SMARTCODE_B", "bar");
        assert_eq!(
            expand_env_vars("${SMARTCODE_A}/${SMARTCODE_B}"),
            "foo/bar"
        );
        env::remove_var("SMARTCODE_A");
        env::remove_var("SMARTCODE_B");
    }
}
