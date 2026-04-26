use std::collections::HashMap;
use std::path::Path;
use serde::{Deserialize, Serialize};

/// Configuration for a single LLM model.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModelConfig {
    /// Model identifier (e.g., "smartcode-sonnet-4-20250514").
    pub model_id: String,
    /// Provider name (e.g., "anthropic", "openai").
    pub provider: String,
    /// Environment variable name that holds the API key.
    pub api_key_env: Option<String>,
    /// Custom base URL for the API.
    pub base_url: Option<String>,
    /// Maximum output tokens.
    pub max_tokens: Option<usize>,
    /// Temperature for generation.
    pub temperature: Option<f64>,
    /// Custom HTTP headers to include in requests.
    #[serde(default)]
    pub custom_headers: HashMap<String, String>,
}

/// Registry of available model configurations.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelRegistry {
    /// All registered model configurations.
    pub models: Vec<ModelConfig>,
    /// The default model ID to use when none is specified.
    pub default_model: String,
}

impl ModelConfig {
    /// Create a new model configuration with the minimum required fields.
    pub fn new(model_id: &str, provider: &str) -> Self {
        Self {
            model_id: model_id.to_string(),
            provider: provider.to_string(),
            api_key_env: None,
            base_url: None,
            max_tokens: None,
            temperature: None,
            custom_headers: HashMap::new(),
        }
    }
}

impl ModelRegistry {
    /// Create a new registry with builtin models.
    pub fn new() -> Self {
        let models = Self::builtin_models();
        let default_model = models
            .first()
            .map(|m| m.model_id.clone())
            .unwrap_or_default();
        Self {
            models,
            default_model,
        }
    }

    /// Register a new model configuration.
    ///
    /// If a model with the same ID already exists, it is replaced.
    pub fn register(&mut self, config: ModelConfig) {
        if let Some(existing) = self.models.iter_mut().find(|m| m.model_id == config.model_id) {
            *existing = config;
        } else {
            self.models.push(config);
        }
    }

    /// Get a model configuration by ID.
    pub fn get(&self, model_id: &str) -> Option<&ModelConfig> {
        self.models.iter().find(|m| m.model_id == model_id)
    }

    /// List all registered model IDs.
    pub fn list(&self) -> Vec<&str> {
        self.models.iter().map(|m| m.model_id.as_str()).collect()
    }

    /// Set the default model ID.
    ///
    /// Returns `true` if the model exists in the registry, `false` otherwise
    /// (the default is still updated).
    pub fn set_default(&mut self, model_id: &str) -> bool {
        self.default_model = model_id.to_string();
        self.models.iter().any(|m| m.model_id == model_id)
    }

    /// Load a model registry from a TOML config file.
    pub fn from_config_file(path: &Path) -> anyhow::Result<Self> {
        let content = std::fs::read_to_string(path)?;
        let registry: ModelRegistry = toml::from_str(&content)?;
        Ok(registry)
    }

    /// Return the set of built-in model configurations.
    pub fn builtin_models() -> Vec<ModelConfig> {
        vec![
            ModelConfig {
                model_id: "smartcode-sonnet-4-20250514".to_string(),
                provider: "anthropic".to_string(),
                api_key_env: Some("ANTHROPIC_API_KEY".to_string()),
                base_url: None,
                max_tokens: Some(16384),
                temperature: None,
                custom_headers: HashMap::new(),
            },
            ModelConfig {
                model_id: "smartcode-opus-4-20250514".to_string(),
                provider: "anthropic".to_string(),
                api_key_env: Some("ANTHROPIC_API_KEY".to_string()),
                base_url: None,
                max_tokens: Some(16384),
                temperature: None,
                custom_headers: HashMap::new(),
            },
            ModelConfig {
                model_id: "smartcode-haiku-3-5-20241022".to_string(),
                provider: "anthropic".to_string(),
                api_key_env: Some("ANTHROPIC_API_KEY".to_string()),
                base_url: None,
                max_tokens: Some(8192),
                temperature: None,
                custom_headers: HashMap::new(),
            },
            ModelConfig {
                model_id: "gpt-4o".to_string(),
                provider: "openai".to_string(),
                api_key_env: Some("OPENAI_API_KEY".to_string()),
                base_url: None,
                max_tokens: Some(4096),
                temperature: None,
                custom_headers: HashMap::new(),
            },
        ]
    }
}

impl Default for ModelRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_model_config() {
        let config = ModelConfig::new("test-model", "test-provider");
        assert_eq!(config.model_id, "test-model");
        assert_eq!(config.provider, "test-provider");
        assert!(config.api_key_env.is_none());
        assert!(config.base_url.is_none());
        assert!(config.max_tokens.is_none());
        assert!(config.temperature.is_none());
        assert!(config.custom_headers.is_empty());
    }

    #[test]
    fn test_model_registry_new() {
        let registry = ModelRegistry::new();
        assert!(!registry.models.is_empty());
        assert!(!registry.default_model.is_empty());
        assert_eq!(registry.default_model, "smartcode-sonnet-4-20250514");
    }

    #[test]
    fn test_register_new_model() {
        let mut registry = ModelRegistry::new();
        let initial_count = registry.models.len();
        registry.register(ModelConfig::new("new-model", "custom"));
        assert_eq!(registry.models.len(), initial_count + 1);
        assert!(registry.get("new-model").is_some());
    }

    #[test]
    fn test_register_replaces_existing() {
        let mut registry = ModelRegistry::new();
        let initial_count = registry.models.len();
        let mut config = ModelConfig::new("smartcode-sonnet-4-20250514", "anthropic");
        config.max_tokens = Some(99999);
        registry.register(config);
        assert_eq!(registry.models.len(), initial_count);
        assert_eq!(registry.get("smartcode-sonnet-4-20250514").unwrap().max_tokens, Some(99999));
    }

    #[test]
    fn test_get_nonexistent() {
        let registry = ModelRegistry::new();
        assert!(registry.get("nonexistent").is_none());
    }

    #[test]
    fn test_list_models() {
        let registry = ModelRegistry::new();
        let list = registry.list();
        assert!(list.contains(&"smartcode-sonnet-4-20250514"));
        assert!(list.contains(&"gpt-4o"));
    }

    #[test]
    fn test_set_default_existing() {
        let mut registry = ModelRegistry::new();
        let exists = registry.set_default("gpt-4o");
        assert!(exists);
        assert_eq!(registry.default_model, "gpt-4o");
    }

    #[test]
    fn test_set_default_nonexistent() {
        let mut registry = ModelRegistry::new();
        let exists = registry.set_default("nonexistent-model");
        assert!(!exists);
        assert_eq!(registry.default_model, "nonexistent-model");
    }

    #[test]
    fn test_builtin_models_count() {
        let models = ModelRegistry::builtin_models();
        assert!(models.len() >= 4);
    }

    #[test]
    fn test_serialization_roundtrip() {
        let registry = ModelRegistry::new();
        let toml_str = toml::to_string_pretty(&registry).unwrap();
        let parsed: ModelRegistry = toml::from_str(&toml_str).unwrap();
        assert_eq!(parsed.models.len(), registry.models.len());
        assert_eq!(parsed.default_model, registry.default_model);
    }

    #[test]
    fn test_from_config_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("models.toml");
        let registry = ModelRegistry::new();
        let content = toml::to_string_pretty(&registry).unwrap();
        std::fs::write(&path, &content).unwrap();

        let loaded = ModelRegistry::from_config_file(&path).unwrap();
        assert_eq!(loaded.models.len(), registry.models.len());
    }

    #[test]
    fn test_from_config_file_invalid() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.toml");
        std::fs::write(&path, "invalid {{").unwrap();
        assert!(ModelRegistry::from_config_file(&path).is_err());
    }
}
