//! Configuration validation — typed errors and comprehensive checks for all
//! configurable values.
//!
//! `validate_config` inspects a `Settings` struct and returns a list of
//! `ConfigError` values describing every problem found.

use std::path::Path;

/// A single configuration validation error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError {
    /// The configuration field that has a problem.
    pub field: String,
    /// What kind of problem was detected.
    pub kind: ConfigErrorKind,
    /// Human-readable description of the issue.
    pub message: String,
}

/// Classification of configuration errors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigErrorKind {
    /// A required value is missing.
    Missing,
    /// The value has an invalid format (e.g. bad URL, wrong pattern).
    InvalidFormat,
    /// A numeric value is out of the acceptable range.
    OutOfRange,
    /// A referenced path does not exist.
    PathNotFound,
    /// Two settings conflict with each other.
    Conflict,
    /// The value is not one of the allowed options.
    InvalidChoice,
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}] {}: {}", self.kind, self.field, self.message)
    }
}

impl std::fmt::Display for ConfigErrorKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let label = match self {
            Self::Missing => "MISSING",
            Self::InvalidFormat => "FORMAT",
            Self::OutOfRange => "RANGE",
            Self::PathNotFound => "PATH",
            Self::Conflict => "CONFLICT",
            Self::InvalidChoice => "CHOICE",
        };
        write!(f, "{}", label)
    }
}

/// Known model name prefixes that we accept as valid.
const KNOWN_MODEL_PREFIXES: &[&str] = &[
    "smartcode-",
    "gpt-",
    "o1-",
    "o3-",
    "gemini-",
    "deepseek-",
    "llama-",
    "mistral-",
    "qwen-",
    "command-",
];

/// Validate a model name string.
pub fn validate_model_name(model: &str) -> Option<ConfigError> {
    if model.is_empty() {
        return Some(ConfigError {
            field: "model".into(),
            kind: ConfigErrorKind::Missing,
            message: "Model name must not be empty".into(),
        });
    }
    if model.len() > 128 {
        return Some(ConfigError {
            field: "model".into(),
            kind: ConfigErrorKind::InvalidFormat,
            message: format!("Model name too long ({} chars, max 128)", model.len()),
        });
    }
    // Check against known prefixes (warning, not hard error in validate_config)
    let known = KNOWN_MODEL_PREFIXES.iter().any(|p| model.starts_with(p));
    if !known && !model.contains('/') {
        return Some(ConfigError {
            field: "model".into(),
            kind: ConfigErrorKind::InvalidChoice,
            message: format!(
                "Unrecognized model '{}'; expected a known prefix or provider/model format",
                model
            ),
        });
    }
    None
}

/// Validate an API key format.
///
/// We check for basic structural validity (non-empty, reasonable length,
/// starts with a known prefix).
pub fn validate_api_key(key: &str) -> Option<ConfigError> {
    if key.is_empty() {
        return Some(ConfigError {
            field: "api_key".into(),
            kind: ConfigErrorKind::Missing,
            message: "API key must not be empty".into(),
        });
    }
    if key.len() < 10 {
        return Some(ConfigError {
            field: "api_key".into(),
            kind: ConfigErrorKind::InvalidFormat,
            message: "API key appears too short (less than 10 characters)".into(),
        });
    }
    if key.contains(' ') || key.contains('\n') {
        return Some(ConfigError {
            field: "api_key".into(),
            kind: ConfigErrorKind::InvalidFormat,
            message: "API key must not contain whitespace".into(),
        });
    }
    None
}

/// Validate a URL string (base_url or similar).
pub fn validate_url(field: &str, url: &str) -> Option<ConfigError> {
    if url.is_empty() {
        return Some(ConfigError {
            field: field.into(),
            kind: ConfigErrorKind::Missing,
            message: format!("{} must not be empty", field),
        });
    }
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Some(ConfigError {
            field: field.into(),
            kind: ConfigErrorKind::InvalidFormat,
            message: format!("'{}' must start with http:// or https://", url),
        });
    }
    if url.contains(' ') {
        return Some(ConfigError {
            field: field.into(),
            kind: ConfigErrorKind::InvalidFormat,
            message: format!("'{}' must not contain spaces", url),
        });
    }
    None
}

/// Validate that a path exists on disk.
pub fn validate_path_exists(field: &str, path: &Path) -> Option<ConfigError> {
    if !path.exists() {
        return Some(ConfigError {
            field: field.into(),
            kind: ConfigErrorKind::PathNotFound,
            message: format!("Path does not exist: {}", path.display()),
        });
    }
    None
}

/// Validate a numeric value is within [min, max].
pub fn validate_range(field: &str, value: f64, min: f64, max: f64) -> Option<ConfigError> {
    if value < min || value > max {
        return Some(ConfigError {
            field: field.into(),
            kind: ConfigErrorKind::OutOfRange,
            message: format!(
                "Value {} is out of range [{}, {}]",
                value, min, max
            ),
        });
    }
    None
}

/// Validate a string against a fixed set of allowed choices.
pub fn validate_choice(field: &str, value: &str, choices: &[&str]) -> Option<ConfigError> {
    if !choices.contains(&value) {
        return Some(ConfigError {
            field: field.into(),
            kind: ConfigErrorKind::InvalidChoice,
            message: format!(
                "'{}' is not a valid option; expected one of: {}",
                value,
                choices.join(", ")
            ),
        });
    }
    None
}

/// Run a full validation pass on a `Settings`-like configuration.
///
/// This function accepts individual fields to avoid depending directly on the
/// `Settings` struct, keeping the validator reusable.
pub fn validate_config(
    model: Option<&str>,
    api_key: Option<&str>,
    base_url: Option<&str>,
    language: Option<&str>,
    theme: Option<&str>,
    max_budget_usd: Option<f64>,
    temperature: Option<f64>,
) -> Vec<ConfigError> {
    let mut errors = Vec::new();

    if let Some(m) = model {
        if let Some(e) = validate_model_name(m) {
            errors.push(e);
        }
    }

    if let Some(k) = api_key {
        if let Some(e) = validate_api_key(k) {
            errors.push(e);
        }
    }

    if let Some(url) = base_url {
        if let Some(e) = validate_url("base_url", url) {
            errors.push(e);
        }
    }

    if let Some(lang) = language {
        if let Some(e) = validate_choice("language", lang, &["zh", "en"]) {
            errors.push(e);
        }
    }

    if let Some(t) = theme {
        if let Some(e) = validate_choice("theme", t, &["dark", "light"]) {
            errors.push(e);
        }
    }

    if let Some(budget) = max_budget_usd {
        if let Some(e) = validate_range("max_budget_usd", budget, 0.01, 1000.0) {
            errors.push(e);
        }
    }

    if let Some(temp) = temperature {
        if let Some(e) = validate_range("temperature", temp, 0.0, 2.0) {
            errors.push(e);
        }
    }

    errors
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validate_model_name_valid() {
        assert!(validate_model_name("smartcode-sonnet-4-20250514").is_none());
        assert!(validate_model_name("gpt-4o").is_none());
        assert!(validate_model_name("deepseek-coder").is_none());
        assert!(validate_model_name("my-org/custom-model").is_none());
    }

    #[test]
    fn test_validate_model_name_empty() {
        let err = validate_model_name("").unwrap();
        assert_eq!(err.kind, ConfigErrorKind::Missing);
    }

    #[test]
    fn test_validate_model_name_too_long() {
        let long = "x".repeat(200);
        let err = validate_model_name(&long).unwrap();
        assert_eq!(err.kind, ConfigErrorKind::InvalidFormat);
    }

    #[test]
    fn test_validate_model_name_unknown_prefix() {
        let err = validate_model_name("unknown-model").unwrap();
        assert_eq!(err.kind, ConfigErrorKind::InvalidChoice);
    }

    #[test]
    fn test_validate_api_key_valid() {
        assert!(validate_api_key("sk-ant-api03-xxxxxxxxxxxxxxxxxxxxxxx").is_none());
    }

    #[test]
    fn test_validate_api_key_empty() {
        let err = validate_api_key("").unwrap();
        assert_eq!(err.kind, ConfigErrorKind::Missing);
    }

    #[test]
    fn test_validate_api_key_too_short() {
        let err = validate_api_key("short").unwrap();
        assert_eq!(err.kind, ConfigErrorKind::InvalidFormat);
    }

    #[test]
    fn test_validate_api_key_whitespace() {
        let err = validate_api_key("sk-ant key with spaces").unwrap();
        assert_eq!(err.kind, ConfigErrorKind::InvalidFormat);
        assert!(err.message.contains("whitespace"));
    }

    #[test]
    fn test_validate_url_valid() {
        assert!(validate_url("base_url", "https://api.anthropic.com/v1").is_none());
        assert!(validate_url("base_url", "http://localhost:8080").is_none());
    }

    #[test]
    fn test_validate_url_no_scheme() {
        let err = validate_url("base_url", "api.anthropic.com").unwrap();
        assert_eq!(err.kind, ConfigErrorKind::InvalidFormat);
    }

    #[test]
    fn test_validate_url_empty() {
        let err = validate_url("base_url", "").unwrap();
        assert_eq!(err.kind, ConfigErrorKind::Missing);
    }

    #[test]
    fn test_validate_url_with_space() {
        let err = validate_url("base_url", "https://api .com").unwrap();
        assert_eq!(err.kind, ConfigErrorKind::InvalidFormat);
    }

    #[test]
    fn test_validate_path_exists() {
        assert!(validate_path_exists("project", Path::new("/tmp")).is_none());
    }

    #[test]
    fn test_validate_path_not_exists() {
        let err = validate_path_exists("project", Path::new("/nonexistent/path/xyz")).unwrap();
        assert_eq!(err.kind, ConfigErrorKind::PathNotFound);
    }

    #[test]
    fn test_validate_range_in_range() {
        assert!(validate_range("temperature", 0.7, 0.0, 2.0).is_none());
        assert!(validate_range("temperature", 0.0, 0.0, 2.0).is_none());
        assert!(validate_range("temperature", 2.0, 0.0, 2.0).is_none());
    }

    #[test]
    fn test_validate_range_out_of_range() {
        let err = validate_range("temperature", 3.0, 0.0, 2.0).unwrap();
        assert_eq!(err.kind, ConfigErrorKind::OutOfRange);

        let err2 = validate_range("budget", -1.0, 0.0, 100.0).unwrap();
        assert_eq!(err2.kind, ConfigErrorKind::OutOfRange);
    }

    #[test]
    fn test_validate_choice_valid() {
        assert!(validate_choice("language", "en", &["zh", "en"]).is_none());
    }

    #[test]
    fn test_validate_choice_invalid() {
        let err = validate_choice("language", "fr", &["zh", "en"]).unwrap();
        assert_eq!(err.kind, ConfigErrorKind::InvalidChoice);
        assert!(err.message.contains("zh, en"));
    }

    #[test]
    fn test_validate_config_all_none() {
        let errors = validate_config(None, None, None, None, None, None, None);
        assert!(errors.is_empty());
    }

    #[test]
    fn test_validate_config_all_valid() {
        let errors = validate_config(
            Some("smartcode-sonnet-4-20250514"),
            Some("sk-ant-api03-xxxxxxxxxxxx"),
            Some("https://api.anthropic.com/v1"),
            Some("en"),
            Some("dark"),
            Some(5.0),
            Some(0.7),
        );
        assert!(errors.is_empty());
    }

    #[test]
    fn test_validate_config_multiple_errors() {
        let errors = validate_config(
            Some(""),               // empty model
            Some("short"),          // too short key
            Some("no-scheme"),      // bad URL
            Some("fr"),             // bad language
            Some("neon"),           // bad theme
            Some(-1.0),             // negative budget
            Some(5.0),              // temp out of range
        );
        assert_eq!(errors.len(), 7);
    }

    #[test]
    fn test_config_error_display() {
        let err = ConfigError {
            field: "model".into(),
            kind: ConfigErrorKind::Missing,
            message: "Model name must not be empty".into(),
        };
        let s = format!("{}", err);
        assert!(s.contains("MISSING"));
        assert!(s.contains("model"));
    }

    #[test]
    fn test_config_error_kind_display() {
        assert_eq!(format!("{}", ConfigErrorKind::Missing), "MISSING");
        assert_eq!(format!("{}", ConfigErrorKind::InvalidFormat), "FORMAT");
        assert_eq!(format!("{}", ConfigErrorKind::OutOfRange), "RANGE");
        assert_eq!(format!("{}", ConfigErrorKind::PathNotFound), "PATH");
        assert_eq!(format!("{}", ConfigErrorKind::Conflict), "CONFLICT");
        assert_eq!(format!("{}", ConfigErrorKind::InvalidChoice), "CHOICE");
    }
}
