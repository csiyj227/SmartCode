//! Layout computation for the TUI application.
//!
//! Splits a terminal `Rect` into the main application regions
//! (header, chat, optional sidebar, input, footer) according to
//! a `LayoutConfig`.

use ratatui::layout::Rect;

/// Configuration knobs for the TUI layout.
#[derive(Debug, Clone)]
pub struct LayoutConfig {
    /// Percentage of width allocated to the chat area (vs sidebar).
    pub chat_width_percent: u16,
    /// Whether the sidebar panel is visible.
    pub sidebar_visible: bool,
    /// Height of the footer status bar in rows.
    pub footer_height: u16,
    /// Height of the header bar in rows.
    pub header_height: u16,
    /// Minimum rows for the input area.
    pub min_input_height: u16,
    /// Maximum rows for the input area.
    pub max_input_height: u16,
}

impl Default for LayoutConfig {
    fn default() -> Self {
        Self {
            chat_width_percent: 75,
            sidebar_visible: false,
            footer_height: 1,
            header_height: 1,
            min_input_height: 3,
            max_input_height: 10,
        }
    }
}

/// Computed layout rectangles for each app region.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppLayout {
    pub header: Rect,
    pub chat: Rect,
    pub sidebar: Option<Rect>,
    pub input: Rect,
    pub footer: Rect,
}

/// Compute the layout from the total terminal area and config.
pub fn compute_layout(area: Rect, config: &LayoutConfig) -> AppLayout {
    let total_h = area.height;
    let header_h = config.header_height.min(total_h);
    let footer_h = config.footer_height.min(total_h.saturating_sub(header_h));
    let remaining = total_h.saturating_sub(header_h + footer_h);

    // Input takes its minimum, capped by remaining space and max
    let input_h = config
        .min_input_height
        .min(remaining)
        .min(config.max_input_height);
    let chat_h = remaining.saturating_sub(input_h);

    let header = Rect::new(area.x, area.y, area.width, header_h);
    let footer = Rect::new(area.x, area.y + total_h - footer_h, area.width, footer_h);

    let content_y = area.y + header_h;

    let (chat, sidebar) = if config.sidebar_visible && area.width > 40 {
        let chat_w = (area.width as u32 * config.chat_width_percent as u32 / 100) as u16;
        let sidebar_w = area.width.saturating_sub(chat_w);
        let chat_rect = Rect::new(area.x, content_y, chat_w, chat_h);
        let sidebar_rect = Rect::new(area.x + chat_w, content_y, sidebar_w, chat_h);
        (chat_rect, Some(sidebar_rect))
    } else {
        (Rect::new(area.x, content_y, area.width, chat_h), None)
    };

    let input = Rect::new(area.x, content_y + chat_h, area.width, input_h);

    AppLayout {
        header,
        chat,
        sidebar,
        input,
        footer,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config() {
        let cfg = LayoutConfig::default();
        assert_eq!(cfg.chat_width_percent, 75);
        assert!(!cfg.sidebar_visible);
    }

    #[test]
    fn test_layout_no_sidebar() {
        let area = Rect::new(0, 0, 120, 40);
        let cfg = LayoutConfig::default();
        let layout = compute_layout(area, &cfg);
        assert!(layout.sidebar.is_none());
        assert_eq!(layout.header.height, 1);
        assert_eq!(layout.footer.height, 1);
        assert_eq!(layout.chat.width, 120);
        // Total height should be accounted for
        assert_eq!(
            layout.header.height + layout.chat.height + layout.input.height + layout.footer.height,
            40
        );
    }

    #[test]
    fn test_layout_with_sidebar() {
        let area = Rect::new(0, 0, 120, 40);
        let cfg = LayoutConfig {
            sidebar_visible: true,
            ..Default::default()
        };
        let layout = compute_layout(area, &cfg);
        assert!(layout.sidebar.is_some());
        let sb = layout.sidebar.unwrap();
        assert_eq!(layout.chat.width + sb.width, 120);
    }

    #[test]
    fn test_layout_tiny_terminal() {
        let area = Rect::new(0, 0, 30, 5);
        let cfg = LayoutConfig::default();
        let layout = compute_layout(area, &cfg);
        // Should not panic; everything fits somehow
        assert!(layout.header.height + layout.footer.height <= 5);
    }

    #[test]
    fn test_sidebar_hidden_on_narrow_terminal() {
        let area = Rect::new(0, 0, 30, 40);
        let cfg = LayoutConfig {
            sidebar_visible: true,
            ..Default::default()
        };
        let layout = compute_layout(area, &cfg);
        // Terminal too narrow, sidebar suppressed
        assert!(layout.sidebar.is_none());
    }
}
