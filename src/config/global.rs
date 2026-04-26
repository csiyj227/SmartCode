use std::path::PathBuf;

/// Global configuration for smart-code, stored at ~/.config/smart-code/config.toml.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct GlobalConfig {
    /// Default LLM model to use.
    pub default_model: Option<String>,
    /// Default LLM provider.
    pub default_provider: Option<String>,
    /// UI theme name.
    pub theme: Option<String>,
    /// Language code (e.g., "en", "zh").
    pub language: Option<String>,
    /// Enable vim-style keybindings in the TUI.
    #[serde(default)]
    pub vim_mode: bool,
    /// Automatically compact conversation context when it grows too large.
    #[serde(default)]
    pub auto_compact: bool,
    /// Maximum spending budget in USD.
    pub max_budget_usd: Option<f64>,
    /// Whether telemetry is enabled.
    #[serde(default = "default_true")]
    pub telemetry: bool,
    /// Whether to check for updates on startup.
    #[serde(default = "default_true")]
    pub auto_update_check: bool,
    /// Custom API base URL override.
    pub custom_api_url: Option<String>,
}

fn default_true() -> bool {
    true
}

impl Default for GlobalConfig {
    fn default() -> Self {
        Self {
            default_model: None,
            default_provider: None,
            theme: None,
            language: None,
            vim_mode: false,
            auto_compact: false,
            max_budget_usd: None,
            telemetry: true,
            auto_update_check: true,
            custom_api_url: None,
        }
    }
}

impl GlobalConfig {
    /// Returns the path to the global configuration file.
    pub fn config_path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("smart-code")
            .join("config.toml")
    }

    /// Load global configuration from disk, falling back to defaults.
    pub fn load() -> anyhow::Result<Self> {
        let path = Self::config_path();
        if !path.exists() {
            return Ok(Self::default());
        }
        let content = std::fs::read_to_string(&path)?;
        let config: GlobalConfig = toml::from_str(&content)?;
        Ok(config)
    }

    /// Save the current configuration to disk.
    pub fn save(&self) -> anyhow::Result<()> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let content = toml::to_string_pretty(self)?;
        std::fs::write(&path, content)?;
        Ok(())
    }

    /// Merge non-None fields from `other` into `self`.
    pub fn merge_with(&mut self, other: &GlobalConfig) {
        if other.default_model.is_some() {
            self.default_model.clone_from(&other.default_model);
        }
        if other.default_provider.is_some() {
            self.default_provider.clone_from(&other.default_provider);
        }
        if other.theme.is_some() {
            self.theme.clone_from(&other.theme);
        }
        if other.language.is_some() {
            self.language.clone_from(&other.language);
        }
        if other.max_budget_usd.is_some() {
            self.max_budget_usd = other.max_budget_usd;
        }
        if other.custom_api_url.is_some() {
            self.custom_api_url.clone_from(&other.custom_api_url);
        }
        // Always apply bool fields from `other`
        self.vim_mode = other.vim_mode;
        self.auto_compact = other.auto_compact;
        self.telemetry = other.telemetry;
        self.auto_update_check = other.auto_update_check;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config() {
        let config = GlobalConfig::default();
        assert!(config.default_model.is_none());
        assert!(!config.vim_mode);
        assert!(!config.auto_compact);
        assert!(config.telemetry);
        assert!(config.auto_update_check);
    }

    #[test]
    fn test_config_path_not_empty() {
        let path = GlobalConfig::config_path();
        assert!(path.to_str().unwrap().contains("smart-code"));
    }

    #[test]
    fn test_serialize_deserialize() {
        let config = GlobalConfig {
            default_model: Some("smartcode-3".to_string()),
            vim_mode: true,
            max_budget_usd: Some(10.0),
            ..GlobalConfig::default()
        };
        let toml_str = toml::to_string_pretty(&config).unwrap();
        let parsed: GlobalConfig = toml::from_str(&toml_str).unwrap();
        assert_eq!(parsed.default_model, Some("smartcode-3".to_string()));
        assert!(parsed.vim_mode);
        assert_eq!(parsed.max_budget_usd, Some(10.0));
    }

    #[test]
    fn test_merge_with() {
        let mut base = GlobalConfig::default();
        let overlay = GlobalConfig {
            default_model: Some("gpt-4".to_string()),
            theme: Some("dark".to_string()),
            vim_mode: true,
            ..GlobalConfig::default()
        };
        base.merge_with(&overlay);
        assert_eq!(base.default_model, Some("gpt-4".to_string()));
        assert_eq!(base.theme, Some("dark".to_string()));
        assert!(base.vim_mode);
        assert!(base.default_provider.is_none());
    }

    #[test]
    fn test_save_and_load() {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("config.toml");

        let config = GlobalConfig {
            default_model: Some("test-model".to_string()),
            language: Some("en".to_string()),
            ..GlobalConfig::default()
        };

        let content = toml::to_string_pretty(&config).unwrap();
        std::fs::write(&config_path, &content).unwrap();

        let loaded: GlobalConfig =
            toml::from_str(&std::fs::read_to_string(&config_path).unwrap()).unwrap();
        assert_eq!(loaded.default_model, Some("test-model".to_string()));
        assert_eq!(loaded.language, Some("en".to_string()));
    }

    #[test]
    fn test_deserialize_minimal_toml() {
        let toml_str = "";
        let config: GlobalConfig = toml::from_str(toml_str).unwrap();
        assert!(config.default_model.is_none());
        assert!(config.telemetry); // default_true
    }
}
