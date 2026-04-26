//! Environment variable configuration — read SMART_CODE_* and ANTHROPIC_* env vars.
//!
//! `EnvConfig` provides a structured view of all environment-based overrides.
//! Priority order: env vars > config file > defaults.

use std::collections::HashMap;

/// Prefix used for SmartCode-specific environment variables.
const SMART_CODE_PREFIX: &str = "SMART_CODE_";

/// Prefix used for Anthropic-specific environment variables.
const ANTHROPIC_PREFIX: &str = "ANTHROPIC_";

/// Configuration values sourced from environment variables.
#[derive(Debug, Clone, Default)]
pub struct EnvConfig {
    /// All captured SMART_CODE_* variables (with prefix stripped).
    pub smart_code_vars: HashMap<String, String>,
    /// All captured ANTHROPIC_* variables (with prefix stripped).
    pub anthropic_vars: HashMap<String, String>,
}

impl EnvConfig {
    /// Read all relevant environment variables from the current process.
    pub fn from_env() -> Self {
        let mut smart_code_vars = HashMap::new();
        let mut anthropic_vars = HashMap::new();

        for (key, value) in std::env::vars() {
            if let Some(suffix) = key.strip_prefix(SMART_CODE_PREFIX) {
                smart_code_vars.insert(suffix.to_string(), value);
            } else if let Some(suffix) = key.strip_prefix(ANTHROPIC_PREFIX) {
                anthropic_vars.insert(suffix.to_string(), value);
            }
        }

        Self {
            smart_code_vars,
            anthropic_vars,
        }
    }

    /// Construct from explicit maps (useful for testing).
    pub fn from_maps(
        smart_code_vars: HashMap<String, String>,
        anthropic_vars: HashMap<String, String>,
    ) -> Self {
        Self {
            smart_code_vars,
            anthropic_vars,
        }
    }

    /// Get the API key, checking in order:
    /// 1. `SMART_CODE_API_KEY`
    /// 2. `ANTHROPIC_API_KEY`
    pub fn get_api_key(&self) -> Option<&str> {
        self.smart_code_vars
            .get("API_KEY")
            .or_else(|| self.anthropic_vars.get("API_KEY"))
            .map(|s| s.as_str())
    }

    /// Get the model name from `SMART_CODE_MODEL`.
    pub fn get_model(&self) -> Option<&str> {
        self.smart_code_vars.get("MODEL").map(|s| s.as_str())
    }

    /// Get the base URL, checking:
    /// 1. `SMART_CODE_BASE_URL`
    /// 2. `ANTHROPIC_BASE_URL`
    pub fn get_base_url(&self) -> Option<&str> {
        self.smart_code_vars
            .get("BASE_URL")
            .or_else(|| self.anthropic_vars.get("BASE_URL"))
            .map(|s| s.as_str())
    }

    /// Get the provider from `SMART_CODE_PROVIDER`.
    pub fn get_provider(&self) -> Option<&str> {
        self.smart_code_vars.get("PROVIDER").map(|s| s.as_str())
    }

    /// Get the permission mode from `SMART_CODE_PERMISSION_MODE`.
    pub fn get_permission_mode(&self) -> Option<&str> {
        self.smart_code_vars.get("PERMISSION_MODE").map(|s| s.as_str())
    }

    /// Get the max budget from `SMART_CODE_MAX_BUDGET`.
    pub fn get_max_budget(&self) -> Option<f64> {
        self.smart_code_vars
            .get("MAX_BUDGET")
            .and_then(|s| s.parse::<f64>().ok())
    }

    /// Get the language from `SMART_CODE_LANGUAGE`.
    pub fn get_language(&self) -> Option<&str> {
        self.smart_code_vars.get("LANGUAGE").map(|s| s.as_str())
    }

    /// Get the theme from `SMART_CODE_THEME`.
    pub fn get_theme(&self) -> Option<&str> {
        self.smart_code_vars.get("THEME").map(|s| s.as_str())
    }

    /// Get a custom SmartCode variable by its suffix (e.g. "TIMEOUT" for SMART_CODE_TIMEOUT).
    pub fn get_smart_code_var(&self, suffix: &str) -> Option<&str> {
        self.smart_code_vars.get(suffix).map(|s| s.as_str())
    }

    /// Get a custom Anthropic variable by its suffix.
    pub fn get_anthropic_var(&self, suffix: &str) -> Option<&str> {
        self.anthropic_vars.get(suffix).map(|s| s.as_str())
    }

    /// Resolve a value with priority: env > config_value > default_value.
    pub fn resolve<'a>(
        &'a self,
        env_key: &str,
        config_value: Option<&'a str>,
        default_value: &'a str,
    ) -> &'a str {
        if let Some(env_val) = self.smart_code_vars.get(env_key).map(|s| s.as_str()) {
            env_val
        } else if let Some(cfg) = config_value {
            cfg
        } else {
            default_value
        }
    }

    /// Return true if any API key is available from the environment.
    pub fn has_api_key(&self) -> bool {
        self.get_api_key().is_some()
    }

    /// Return the total count of captured environment variables.
    pub fn var_count(&self) -> usize {
        self.smart_code_vars.len() + self.anthropic_vars.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_env(sc: &[(&str, &str)], an: &[(&str, &str)]) -> EnvConfig {
        let smart_code_vars = sc.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let anthropic_vars = an.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        EnvConfig::from_maps(smart_code_vars, anthropic_vars)
    }

    #[test]
    fn test_default_is_empty() {
        let env = EnvConfig::default();
        assert!(env.smart_code_vars.is_empty());
        assert!(env.anthropic_vars.is_empty());
        assert_eq!(env.var_count(), 0);
    }

    #[test]
    fn test_get_api_key_smart_code() {
        let env = make_env(&[("API_KEY", "sk-sc-123")], &[]);
        assert_eq!(env.get_api_key(), Some("sk-sc-123"));
    }

    #[test]
    fn test_get_api_key_anthropic_fallback() {
        let env = make_env(&[], &[("API_KEY", "sk-ant-456")]);
        assert_eq!(env.get_api_key(), Some("sk-ant-456"));
    }

    #[test]
    fn test_get_api_key_smart_code_priority() {
        let env = make_env(
            &[("API_KEY", "sk-sc-first")],
            &[("API_KEY", "sk-ant-second")],
        );
        assert_eq!(env.get_api_key(), Some("sk-sc-first"));
    }

    #[test]
    fn test_get_api_key_none() {
        let env = make_env(&[], &[]);
        assert!(env.get_api_key().is_none());
    }

    #[test]
    fn test_get_model() {
        let env = make_env(&[("MODEL", "smartcode-sonnet")], &[]);
        assert_eq!(env.get_model(), Some("smartcode-sonnet"));
    }

    #[test]
    fn test_get_model_none() {
        let env = make_env(&[], &[]);
        assert!(env.get_model().is_none());
    }

    #[test]
    fn test_get_base_url_smart_code() {
        let env = make_env(&[("BASE_URL", "http://localhost:8080")], &[]);
        assert_eq!(env.get_base_url(), Some("http://localhost:8080"));
    }

    #[test]
    fn test_get_base_url_anthropic_fallback() {
        let env = make_env(&[], &[("BASE_URL", "https://api.anthropic.com")]);
        assert_eq!(env.get_base_url(), Some("https://api.anthropic.com"));
    }

    #[test]
    fn test_get_provider() {
        let env = make_env(&[("PROVIDER", "openai")], &[]);
        assert_eq!(env.get_provider(), Some("openai"));
    }

    #[test]
    fn test_get_permission_mode() {
        let env = make_env(&[("PERMISSION_MODE", "bypass")], &[]);
        assert_eq!(env.get_permission_mode(), Some("bypass"));
    }

    #[test]
    fn test_get_max_budget() {
        let env = make_env(&[("MAX_BUDGET", "10.5")], &[]);
        assert_eq!(env.get_max_budget(), Some(10.5));
    }

    #[test]
    fn test_get_max_budget_invalid() {
        let env = make_env(&[("MAX_BUDGET", "not-a-number")], &[]);
        assert!(env.get_max_budget().is_none());
    }

    #[test]
    fn test_get_language() {
        let env = make_env(&[("LANGUAGE", "en")], &[]);
        assert_eq!(env.get_language(), Some("en"));
    }

    #[test]
    fn test_get_theme() {
        let env = make_env(&[("THEME", "dark")], &[]);
        assert_eq!(env.get_theme(), Some("dark"));
    }

    #[test]
    fn test_get_smart_code_var() {
        let env = make_env(&[("CUSTOM_FLAG", "true")], &[]);
        assert_eq!(env.get_smart_code_var("CUSTOM_FLAG"), Some("true"));
        assert!(env.get_smart_code_var("MISSING").is_none());
    }

    #[test]
    fn test_get_anthropic_var() {
        let env = make_env(&[], &[("VERSION", "2024-01-01")]);
        assert_eq!(env.get_anthropic_var("VERSION"), Some("2024-01-01"));
    }

    #[test]
    fn test_resolve_env_priority() {
        let env = make_env(&[("MODEL", "env-model")], &[]);
        let result = env.resolve("MODEL", Some("config-model"), "default-model");
        assert_eq!(result, "env-model");
    }

    #[test]
    fn test_resolve_config_priority() {
        let env = make_env(&[], &[]);
        let result = env.resolve("MODEL", Some("config-model"), "default-model");
        assert_eq!(result, "config-model");
    }

    #[test]
    fn test_resolve_default_fallback() {
        let env = make_env(&[], &[]);
        let result = env.resolve("MODEL", None, "default-model");
        assert_eq!(result, "default-model");
    }

    #[test]
    fn test_has_api_key() {
        let env = make_env(&[("API_KEY", "sk-123")], &[]);
        assert!(env.has_api_key());

        let env2 = make_env(&[], &[]);
        assert!(!env2.has_api_key());
    }

    #[test]
    fn test_var_count() {
        let env = make_env(
            &[("A", "1"), ("B", "2")],
            &[("C", "3")],
        );
        assert_eq!(env.var_count(), 3);
    }

    #[test]
    fn test_from_env_captures_vars() {
        // This test verifies from_env() works; the actual vars captured
        // depend on the test environment so we just check it doesn't panic.
        let env = EnvConfig::from_env();
        // var_count may be 0 or more depending on the env
        let _ = env.var_count();
    }
}
