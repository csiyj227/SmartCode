use std::path::Path;
use serde::{Deserialize, Serialize};

/// Visual theme configuration for the TUI.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Theme {
    /// Theme name identifier.
    pub name: String,
    /// Primary UI color (hex, e.g., "#61afef").
    pub primary_color: String,
    /// Secondary UI color.
    pub secondary_color: String,
    /// Color for error messages.
    pub error_color: String,
    /// Color for warning messages.
    pub warning_color: String,
    /// Color for success messages.
    pub success_color: String,
    /// Color for informational messages.
    pub info_color: String,
    /// Optional background color override.
    pub background: Option<String>,
    /// Syntax highlighting theme name (for syntect).
    pub code_theme: String,
}

impl Default for Theme {
    fn default() -> Self {
        dark_theme()
    }
}

/// Returns all built-in themes.
pub fn builtin_themes() -> Vec<Theme> {
    vec![
        dark_theme(),
        light_theme(),
        monokai_theme(),
        solarized_theme(),
    ]
}

fn dark_theme() -> Theme {
    Theme {
        name: "dark".to_string(),
        primary_color: "#61afef".to_string(),
        secondary_color: "#c678dd".to_string(),
        error_color: "#e06c75".to_string(),
        warning_color: "#e5c07b".to_string(),
        success_color: "#98c379".to_string(),
        info_color: "#56b6c2".to_string(),
        background: Some("#282c34".to_string()),
        code_theme: "base16-ocean.dark".to_string(),
    }
}

fn light_theme() -> Theme {
    Theme {
        name: "light".to_string(),
        primary_color: "#4078f2".to_string(),
        secondary_color: "#a626a4".to_string(),
        error_color: "#e45649".to_string(),
        warning_color: "#c18401".to_string(),
        success_color: "#50a14f".to_string(),
        info_color: "#0184bc".to_string(),
        background: Some("#fafafa".to_string()),
        code_theme: "InspiredGitHub".to_string(),
    }
}

fn monokai_theme() -> Theme {
    Theme {
        name: "monokai".to_string(),
        primary_color: "#66d9ef".to_string(),
        secondary_color: "#ae81ff".to_string(),
        error_color: "#f92672".to_string(),
        warning_color: "#fd971f".to_string(),
        success_color: "#a6e22e".to_string(),
        info_color: "#e6db74".to_string(),
        background: Some("#272822".to_string()),
        code_theme: "Monokai Extended".to_string(),
    }
}

fn solarized_theme() -> Theme {
    Theme {
        name: "solarized".to_string(),
        primary_color: "#268bd2".to_string(),
        secondary_color: "#6c71c4".to_string(),
        error_color: "#dc322f".to_string(),
        warning_color: "#b58900".to_string(),
        success_color: "#859900".to_string(),
        info_color: "#2aa198".to_string(),
        background: Some("#002b36".to_string()),
        code_theme: "Solarized (dark)".to_string(),
    }
}

/// Load a theme by name from the built-in set.
///
/// Falls back to the dark theme if the name is not recognized.
pub fn load_theme(name: &str) -> Theme {
    builtin_themes()
        .into_iter()
        .find(|t| t.name == name)
        .unwrap_or_else(dark_theme)
}

/// Load a custom theme from a TOML file.
pub fn load_custom_theme(path: &Path) -> anyhow::Result<Theme> {
    let content = std::fs::read_to_string(path)?;
    let theme: Theme = toml::from_str(&content)?;
    Ok(theme)
}

/// Load the current theme based on configuration.
///
/// Checks the `SMARTCODE_THEME` environment variable first,
/// then falls back to the default dark theme.
pub fn current_theme() -> Theme {
    if let Ok(name) = std::env::var("SMARTCODE_THEME") {
        return load_theme(&name);
    }
    dark_theme()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_builtin_themes_count() {
        let themes = builtin_themes();
        assert_eq!(themes.len(), 4);
    }

    #[test]
    fn test_builtin_theme_names() {
        let themes = builtin_themes();
        let names: Vec<&str> = themes.iter().map(|t| t.name.as_str()).collect();
        assert!(names.contains(&"dark"));
        assert!(names.contains(&"light"));
        assert!(names.contains(&"monokai"));
        assert!(names.contains(&"solarized"));
    }

    #[test]
    fn test_load_theme_known() {
        let theme = load_theme("monokai");
        assert_eq!(theme.name, "monokai");
        assert_eq!(theme.error_color, "#f92672");
    }

    #[test]
    fn test_load_theme_unknown_falls_back() {
        let theme = load_theme("nonexistent");
        assert_eq!(theme.name, "dark");
    }

    #[test]
    fn test_default_theme_is_dark() {
        let theme = Theme::default();
        assert_eq!(theme.name, "dark");
    }

    #[test]
    fn test_theme_serialization_roundtrip() {
        let theme = monokai_theme();
        let toml_str = toml::to_string_pretty(&theme).unwrap();
        let parsed: Theme = toml::from_str(&toml_str).unwrap();
        assert_eq!(parsed, theme);
    }

    #[test]
    fn test_load_custom_theme_from_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("custom.toml");
        let theme = Theme {
            name: "custom".to_string(),
            primary_color: "#ffffff".to_string(),
            secondary_color: "#000000".to_string(),
            error_color: "#ff0000".to_string(),
            warning_color: "#ffff00".to_string(),
            success_color: "#00ff00".to_string(),
            info_color: "#00ffff".to_string(),
            background: None,
            code_theme: "base16-ocean.dark".to_string(),
        };
        let content = toml::to_string_pretty(&theme).unwrap();
        std::fs::write(&path, &content).unwrap();

        let loaded = load_custom_theme(&path).unwrap();
        assert_eq!(loaded.name, "custom");
        assert!(loaded.background.is_none());
    }

    #[test]
    fn test_load_custom_theme_invalid_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.toml");
        std::fs::write(&path, "not valid toml {{{{").unwrap();
        assert!(load_custom_theme(&path).is_err());
    }
}
