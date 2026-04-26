//! Extended TUI theme system with named color palettes.
//!
//! Provides a color-palette-based theme (`TuiTheme`) complementing the
//! style-based `Theme` in `theme.rs`.  Supports multiple built-in palettes
//! (dark, light, monokai, solarized-dark) with global get/set accessors.

use ratatui::style::Color;
use std::sync::Mutex;

/// A color-palette theme for the TUI.
#[derive(Debug, Clone, PartialEq)]
pub struct TuiTheme {
    pub name: String,
    pub bg: Color,
    pub fg: Color,
    pub primary: Color,
    pub secondary: Color,
    pub error: Color,
    pub warning: Color,
    pub success: Color,
    pub info: Color,
    pub border: Color,
    pub selection: Color,
    pub code_bg: Color,
}

impl TuiTheme {
    /// Default dark palette.
    pub fn default_dark() -> Self {
        Self {
            name: "dark".to_string(),
            bg: Color::Rgb(24, 24, 24),
            fg: Color::Rgb(220, 220, 220),
            primary: Color::Rgb(97, 175, 239),
            secondary: Color::Rgb(198, 120, 221),
            error: Color::Rgb(224, 108, 117),
            warning: Color::Rgb(229, 192, 123),
            success: Color::Rgb(152, 195, 121),
            info: Color::Rgb(86, 182, 194),
            border: Color::Rgb(80, 80, 80),
            selection: Color::Rgb(55, 55, 75),
            code_bg: Color::Rgb(30, 30, 30),
        }
    }

    /// Default light palette.
    pub fn default_light() -> Self {
        Self {
            name: "light".to_string(),
            bg: Color::Rgb(250, 250, 250),
            fg: Color::Rgb(56, 58, 66),
            primary: Color::Rgb(64, 120, 242),
            secondary: Color::Rgb(166, 38, 164),
            error: Color::Rgb(228, 86, 73),
            warning: Color::Rgb(193, 132, 1),
            success: Color::Rgb(80, 161, 79),
            info: Color::Rgb(1, 132, 188),
            border: Color::Rgb(200, 200, 200),
            selection: Color::Rgb(215, 225, 245),
            code_bg: Color::Rgb(240, 240, 240),
        }
    }

    /// Monokai-inspired palette.
    pub fn monokai() -> Self {
        Self {
            name: "monokai".to_string(),
            bg: Color::Rgb(39, 40, 34),
            fg: Color::Rgb(248, 248, 242),
            primary: Color::Rgb(102, 217, 239),
            secondary: Color::Rgb(174, 129, 255),
            error: Color::Rgb(249, 38, 114),
            warning: Color::Rgb(253, 151, 31),
            success: Color::Rgb(166, 226, 46),
            info: Color::Rgb(102, 217, 239),
            border: Color::Rgb(117, 113, 94),
            selection: Color::Rgb(73, 72, 62),
            code_bg: Color::Rgb(45, 46, 38),
        }
    }

    /// Solarized-dark palette.
    pub fn solarized_dark() -> Self {
        Self {
            name: "solarized-dark".to_string(),
            bg: Color::Rgb(0, 43, 54),
            fg: Color::Rgb(131, 148, 150),
            primary: Color::Rgb(38, 139, 210),
            secondary: Color::Rgb(108, 113, 196),
            error: Color::Rgb(220, 50, 47),
            warning: Color::Rgb(181, 137, 0),
            success: Color::Rgb(133, 153, 0),
            info: Color::Rgb(42, 161, 152),
            border: Color::Rgb(88, 110, 117),
            selection: Color::Rgb(7, 54, 66),
            code_bg: Color::Rgb(0, 36, 46),
        }
    }

    /// Resolve a theme by name (case-insensitive). Falls back to dark.
    pub fn from_name(name: &str) -> Self {
        match name.to_lowercase().as_str() {
            "dark" | "default-dark" => Self::default_dark(),
            "light" | "default-light" => Self::default_light(),
            "monokai" => Self::monokai(),
            "solarized-dark" | "solarized" => Self::solarized_dark(),
            _ => Self::default_dark(),
        }
    }

    /// List all built-in theme names.
    pub fn list_themes() -> Vec<&'static str> {
        vec!["dark", "light", "monokai", "solarized-dark"]
    }
}

impl Default for TuiTheme {
    fn default() -> Self {
        Self::default_dark()
    }
}

// ── Global current theme ────────────────────────────────────────────

static CURRENT_THEME: Mutex<Option<TuiTheme>> = Mutex::new(None);

/// Get the current global theme (returns default dark if none set).
pub fn current_theme() -> TuiTheme {
    let guard = CURRENT_THEME.lock().unwrap();
    guard.clone().unwrap_or_else(TuiTheme::default_dark)
}

/// Set the current global theme.
pub fn set_current_theme(theme: TuiTheme) {
    let mut guard = CURRENT_THEME.lock().unwrap();
    *guard = Some(theme);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_is_dark() {
        let theme = TuiTheme::default();
        assert_eq!(theme.name, "dark");
    }

    #[test]
    fn test_from_name_case_insensitive() {
        let t = TuiTheme::from_name("Monokai");
        assert_eq!(t.name, "monokai");
    }

    #[test]
    fn test_from_name_unknown_falls_back() {
        let t = TuiTheme::from_name("nonexistent");
        assert_eq!(t.name, "dark");
    }

    #[test]
    fn test_list_themes_not_empty() {
        let themes = TuiTheme::list_themes();
        assert!(themes.len() >= 4);
        assert!(themes.contains(&"dark"));
        assert!(themes.contains(&"monokai"));
    }

    #[test]
    fn test_global_get_set() {
        set_current_theme(TuiTheme::monokai());
        let t = current_theme();
        assert_eq!(t.name, "monokai");
        // Reset for other tests
        set_current_theme(TuiTheme::default_dark());
    }

    #[test]
    fn test_themes_have_distinct_bg() {
        let dark = TuiTheme::default_dark();
        let light = TuiTheme::default_light();
        assert_ne!(dark.bg, light.bg);
    }

    #[test]
    fn test_solarized_dark_fields() {
        let t = TuiTheme::solarized_dark();
        assert_eq!(t.name, "solarized-dark");
        assert_eq!(t.bg, Color::Rgb(0, 43, 54));
    }
}
