//! Status bar footer component
//!
//! Shows model name, cost, token count, mode, keybinding hints.
//! Responsive width handling.

/// Status bar data
#[derive(Debug, Clone)]
pub struct FooterData {
    pub model: String,
    pub cost: String,
    pub tokens: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_tokens: u64,
    pub permission_mode: String,
    pub git_branch: Option<String>,
    pub plan_mode: bool,
    pub fast_mode: bool,
    pub vim_mode: bool,
    /// Currently active keybinding hints
    pub keybinding_hints: Vec<KeyHint>,
    /// Number of messages in conversation
    pub message_count: usize,
    /// Whether the system is currently processing
    pub is_busy: bool,
}

/// A keybinding hint displayed in the footer
#[derive(Debug, Clone)]
pub struct KeyHint {
    pub key: String,
    pub action: String,
    /// Priority for display when space is limited (lower = more important)
    pub priority: u8,
}

impl KeyHint {
    pub fn new(key: impl Into<String>, action: impl Into<String>, priority: u8) -> Self {
        Self {
            key: key.into(),
            action: action.into(),
            priority,
        }
    }

    pub fn render(&self) -> String {
        format!("{}: {}", self.key, self.action)
    }
}

impl Default for FooterData {
    fn default() -> Self {
        Self {
            model: "unknown".into(),
            cost: "$0.00".into(),
            tokens: "0".into(),
            input_tokens: 0,
            output_tokens: 0,
            cache_tokens: 0,
            permission_mode: "default".into(),
            git_branch: None,
            plan_mode: false,
            fast_mode: false,
            vim_mode: false,
            keybinding_hints: default_hints(),
            message_count: 0,
            is_busy: false,
        }
    }
}

/// Default keybinding hints
fn default_hints() -> Vec<KeyHint> {
    vec![
        KeyHint::new("Enter", "Send", 0),
        KeyHint::new("Ctrl+C", "Cancel", 1),
        KeyHint::new("Ctrl+L", "Clear", 2),
        KeyHint::new("Ctrl+D", "Quit", 3),
        KeyHint::new("F1", "Help", 4),
    ]
}

/// Format a token count for compact display
pub fn format_token_count(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 100_000 {
        format!("{:.0}K", n as f64 / 1_000.0)
    } else if n >= 1_000 {
        format!("{:.1}K", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

/// Layout tier based on available width
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FooterTier {
    /// Full display: all sections + key hints
    Full,
    /// Medium: main sections, no hints
    Medium,
    /// Compact: model + cost only
    Compact,
    /// Minimal: model only
    Minimal,
}

impl FooterTier {
    /// Determine the appropriate tier for a given width
    pub fn for_width(width: usize) -> Self {
        if width >= 120 {
            FooterTier::Full
        } else if width >= 80 {
            FooterTier::Medium
        } else if width >= 40 {
            FooterTier::Compact
        } else {
            FooterTier::Minimal
        }
    }
}

/// Render the footer bar for a given width
pub fn render_footer(data: &FooterData, width: usize) -> String {
    let tier = FooterTier::for_width(width);

    let mut sections: Vec<String> = Vec::new();

    // Status icon
    let icon = if data.is_busy { "\u{27F3}" } else { "\u{25CF}" };

    // Model name (always shown)
    sections.push(format!("{} {}", icon, data.model));

    if tier != FooterTier::Minimal {
        // Token display
        let token_str = format!(
            "{}\u{2193} {}\u{2191}",
            format_token_count(data.input_tokens),
            format_token_count(data.output_tokens),
        );
        let token_with_cache = if data.cache_tokens > 0 {
            format!("{} {}\u{26A1}", token_str, format_token_count(data.cache_tokens))
        } else {
            token_str
        };
        sections.push(token_with_cache);

        // Cost
        sections.push(data.cost.clone());
    }

    if tier == FooterTier::Full || tier == FooterTier::Medium {
        // Permission mode
        let mode_display = match data.permission_mode.as_str() {
            "approved" => "Approved",
            "plan" => "Plan",
            _ => "Default",
        };
        sections.push(format!("Mode: {}", mode_display));

        // Git branch
        if let Some(branch) = &data.git_branch {
            sections.push(format!("\u{23C7} {}", branch));
        }

        // Mode indicators
        let mut modes = Vec::new();
        if data.plan_mode {
            modes.push("PLAN");
        }
        if data.fast_mode {
            modes.push("FAST");
        }
        if data.vim_mode {
            modes.push("VIM");
        }
        if !modes.is_empty() {
            sections.push(format!("[{}]", modes.join("|")));
        }

        // Message count
        if data.message_count > 0 {
            sections.push(format!("{} msgs", data.message_count));
        }
    }

    let main_content = sections.join(" \u{2502} ");

    if tier == FooterTier::Full {
        // Add keybinding hints on the right side
        let mut hints = data.keybinding_hints.clone();
        hints.sort_by_key(|h| h.priority);

        let hints_str: String = hints
            .iter()
            .map(|h| h.render())
            .collect::<Vec<_>>()
            .join("  ");

        let available = width.saturating_sub(main_content.len() + 3);
        if available >= hints_str.len() {
            let padding = width.saturating_sub(main_content.len() + hints_str.len());
            format!("{}{}{}", main_content, " ".repeat(padding), hints_str)
        } else {
            // Truncate hints to fit
            let truncated_hints: String = hints
                .iter()
                .take(3)
                .map(|h| h.render())
                .collect::<Vec<_>>()
                .join("  ");
            let padding = width.saturating_sub(main_content.len() + truncated_hints.len());
            format!("{}{}{}", main_content, " ".repeat(padding), truncated_hints)
        }
    } else {
        // Pad to width
        if main_content.len() < width {
            format!("{}{}", main_content, " ".repeat(width - main_content.len()))
        } else if main_content.len() > width && width > 3 {
            format!("{}...", &main_content[..width.saturating_sub(3)])
        } else {
            main_content
        }
    }
}

/// Render a minimal one-line status suitable for very small terminals
pub fn render_footer_minimal(data: &FooterData) -> String {
    let icon = if data.is_busy { "\u{27F3}" } else { "\u{25CF}" };
    format!("{} {} {}", icon, data.model, data.cost)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_footer_default_render() {
        let data = FooterData::default();
        let rendered = render_footer(&data, 80);
        assert!(rendered.contains("unknown"));
        assert!(rendered.contains("$0.00"));
    }

    #[test]
    fn test_footer_with_git_branch() {
        let data = FooterData {
            git_branch: Some("main".into()),
            ..Default::default()
        };
        let rendered = render_footer(&data, 120);
        assert!(rendered.contains("main"));
    }

    #[test]
    fn test_footer_with_modes() {
        let data = FooterData {
            plan_mode: true,
            fast_mode: true,
            vim_mode: true,
            ..Default::default()
        };
        let rendered = render_footer(&data, 120);
        assert!(rendered.contains("PLAN"));
        assert!(rendered.contains("FAST"));
        assert!(rendered.contains("VIM"));
    }

    #[test]
    fn test_footer_permission_display() {
        let data = FooterData {
            permission_mode: "approved".into(),
            ..Default::default()
        };
        let rendered = render_footer(&data, 100);
        assert!(rendered.contains("Approved"));
    }

    #[test]
    fn test_footer_tier_selection() {
        assert_eq!(FooterTier::for_width(150), FooterTier::Full);
        assert_eq!(FooterTier::for_width(100), FooterTier::Medium);
        assert_eq!(FooterTier::for_width(50), FooterTier::Compact);
        assert_eq!(FooterTier::for_width(30), FooterTier::Minimal);
    }

    #[test]
    fn test_format_token_count() {
        assert_eq!(format_token_count(0), "0");
        assert_eq!(format_token_count(999), "999");
        assert_eq!(format_token_count(1500), "1.5K");
        assert_eq!(format_token_count(100_000), "100K");
        assert_eq!(format_token_count(1_500_000), "1.5M");
    }

    #[test]
    fn test_footer_compact_mode() {
        let data = FooterData::default();
        let rendered = render_footer(&data, 50);
        // Compact mode should still show model and cost
        assert!(rendered.contains("unknown"));
    }

    #[test]
    fn test_footer_minimal_render() {
        let data = FooterData::default();
        let rendered = render_footer_minimal(&data);
        assert!(rendered.contains("unknown"));
        assert!(rendered.contains("$0.00"));
    }

    #[test]
    fn test_key_hint_render() {
        let hint = KeyHint::new("Ctrl+C", "Cancel", 1);
        assert_eq!(hint.render(), "Ctrl+C: Cancel");
    }

    #[test]
    fn test_footer_busy_indicator() {
        let data = FooterData {
            is_busy: true,
            ..Default::default()
        };
        let rendered = render_footer(&data, 80);
        assert!(rendered.contains("\u{27F3}"));
    }

    #[test]
    fn test_footer_message_count() {
        let data = FooterData {
            message_count: 42,
            ..Default::default()
        };
        let rendered = render_footer(&data, 120);
        assert!(rendered.contains("42 msgs"));
    }
}
