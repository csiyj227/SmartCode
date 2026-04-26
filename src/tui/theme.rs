use ratatui::style::{Color, Modifier, Style};

/// TUI 主题配置
///
/// 支持亮/暗两种预设主题，通过 Alt+T 切换。
/// 包含消息样式、Markdown 渲染样式、Diff 样式、表格样式。
#[derive(Debug, Clone)]
pub struct Theme {
    // ── 消息样式 ──
    pub user_message: Style,
    pub assistant_message: Style,
    pub tool_output: Style,
    pub error: Style,
    pub status_bar: Style,
    pub border: Style,

    // ── Markdown 样式 ──
    pub heading: Style,
    pub bold: Style,
    pub italic: Style,
    pub code_inline: Style,
    pub code_block: Style,
    pub code_block_border: Style,
    pub quote: Style,
    pub link: Style,
    pub list_bullet: Style,

    // ── Diff 样式 ──
    pub diff_added: Style,
    pub diff_removed: Style,
    pub diff_hunk: Style,
    pub diff_header: Style,

    // ── 表格样式 ──
    pub table_header: Style,
    pub table_border: Style,
    pub table_cell: Style,

    // ── 状态 ──
    pub success: Style,
    pub warning: Style,
    pub info: Style,

    // ── 新增：布局元素 ──
    pub separator: Style,
    pub prompt_icon: Style,

    /// 全局背景（聊天区、分隔线等区域的底色）
    pub background: Style,

    /// 当前是否为暗色主题
    pub is_dark: bool,

    // ── 输入区域样式 ──
    pub input_background: Style,
    pub input_text: Style,
    pub input_prompt: Style,
    pub input_placeholder: Style,

    // ── 次要/辅助文本 ──
    /// 次要文本（标签、时间戳、元数据等），替代硬编码 DarkGray
    pub dim_text: Style,
    /// 更弱的次要文本（提示、占位等）
    pub muted_text: Style,
    /// 文本选中高亮背景
    pub selection: Style,
}

impl Theme {
    /// 暗色主题（默认）
    ///
    /// 参考 SmartCode 暗色风格，显式设置深色背景，
    /// 确保在浅色/深色终端上都能清晰可读。
    pub fn dark() -> Self {
        Self {
            user_message: Style::default().fg(Color::Rgb(190, 200, 255)),
            assistant_message: Style::default().fg(Color::Rgb(230, 230, 235)),
            tool_output: Style::default().fg(Color::Rgb(150, 155, 165)),
            error: Style::default().fg(Color::Rgb(255, 100, 100)),
            status_bar: Style::default().fg(Color::Rgb(160, 165, 180)).bg(Color::Rgb(25, 25, 38)),
            border: Style::default().fg(Color::Rgb(55, 55, 70)),

            heading: Style::default().fg(Color::Rgb(255, 200, 80)).add_modifier(Modifier::BOLD),
            bold: Style::default().add_modifier(Modifier::BOLD),
            italic: Style::default().add_modifier(Modifier::ITALIC),
            code_inline: Style::default().fg(Color::Rgb(130, 220, 130)).bg(Color::Rgb(30, 32, 42)),
            code_block: Style::default().fg(Color::Rgb(200, 205, 215)).bg(Color::Rgb(22, 22, 35)),
            code_block_border: Style::default().fg(Color::Rgb(55, 55, 70)),
            quote: Style::default().fg(Color::Rgb(140, 145, 155)).add_modifier(Modifier::ITALIC),
            link: Style::default().fg(Color::Rgb(110, 165, 255)).add_modifier(Modifier::UNDERLINED),
            list_bullet: Style::default().fg(Color::Rgb(255, 200, 80)),

            diff_added: Style::default().fg(Color::Rgb(100, 220, 100)).bg(Color::Rgb(15, 40, 15)),
            diff_removed: Style::default().fg(Color::Rgb(255, 120, 120)).bg(Color::Rgb(50, 15, 15)),
            diff_hunk: Style::default().fg(Color::Rgb(100, 200, 255)),
            diff_header: Style::default().fg(Color::Rgb(220, 220, 230)).bg(Color::Rgb(35, 35, 55)),

            table_header: Style::default().fg(Color::Rgb(255, 200, 80)).add_modifier(Modifier::BOLD),
            table_border: Style::default().fg(Color::Rgb(55, 55, 70)),
            table_cell: Style::default().fg(Color::Rgb(220, 220, 230)),

            success: Style::default().fg(Color::Rgb(80, 220, 120)),
            warning: Style::default().fg(Color::Rgb(255, 200, 80)),
            info: Style::default().fg(Color::Rgb(100, 200, 255)),

            separator: Style::default().fg(Color::Rgb(45, 45, 60)).bg(Color::Rgb(15, 15, 25)),
            prompt_icon: Style::default().fg(Color::Rgb(100, 200, 255)).add_modifier(Modifier::BOLD),

            // 全局背景 — 深蓝黑底
            background: Style::default().bg(Color::Rgb(15, 15, 25)),

            // 输入区域样式 — 深色背景 + 高对比亮色文字
            input_background: Style::default().fg(Color::Rgb(225, 225, 235)).bg(Color::Rgb(22, 22, 35)),
            input_text: Style::default().fg(Color::Rgb(225, 225, 235)),
            input_prompt: Style::default().fg(Color::Rgb(100, 200, 255)).add_modifier(Modifier::BOLD),
            input_placeholder: Style::default().fg(Color::Rgb(80, 80, 100)),

            // 次要文本 — 在深色背景上保持可读性
            dim_text: Style::default().fg(Color::Rgb(130, 135, 150)),
            muted_text: Style::default().fg(Color::Rgb(90, 95, 110)),
            selection: Style::default().bg(Color::Rgb(50, 60, 110)),

            is_dark: true,
        }
    }

    /// 亮色主题
    pub fn light() -> Self {
        Self {
            user_message: Style::default().fg(Color::Rgb(0, 50, 180)),
            assistant_message: Style::default().fg(Color::Rgb(30, 30, 30)),
            tool_output: Style::default().fg(Color::Rgb(80, 80, 80)),
            error: Style::default().fg(Color::Rgb(180, 0, 0)),
            status_bar: Style::default().bg(Color::Rgb(230, 235, 245)).fg(Color::Rgb(40, 40, 40)),
            border: Style::default().fg(Color::Rgb(160, 160, 160)),

            heading: Style::default().fg(Color::Rgb(140, 40, 140)).add_modifier(Modifier::BOLD),
            bold: Style::default().add_modifier(Modifier::BOLD),
            italic: Style::default().add_modifier(Modifier::ITALIC),
            code_inline: Style::default().fg(Color::Rgb(160, 30, 30)).bg(Color::Rgb(228, 228, 228)),
            code_block: Style::default().fg(Color::Rgb(30, 30, 30)).bg(Color::Rgb(235, 235, 235)),
            code_block_border: Style::default().fg(Color::Rgb(140, 140, 140)),
            quote: Style::default().fg(Color::Rgb(90, 90, 90)).add_modifier(Modifier::ITALIC),
            link: Style::default().fg(Color::Rgb(0, 60, 200)).add_modifier(Modifier::UNDERLINED),
            list_bullet: Style::default().fg(Color::Rgb(140, 40, 140)),

            diff_added: Style::default().fg(Color::Rgb(0, 100, 0)).bg(Color::Rgb(210, 250, 210)),
            diff_removed: Style::default().fg(Color::Rgb(150, 0, 0)).bg(Color::Rgb(255, 215, 215)),
            diff_hunk: Style::default().fg(Color::Rgb(0, 60, 180)),
            diff_header: Style::default().fg(Color::Rgb(30, 30, 30)).bg(Color::Rgb(215, 215, 235)),

            table_header: Style::default().fg(Color::Rgb(140, 40, 140)).add_modifier(Modifier::BOLD),
            table_border: Style::default().fg(Color::Rgb(140, 140, 140)),
            table_cell: Style::default().fg(Color::Rgb(30, 30, 30)),

            success: Style::default().fg(Color::Rgb(0, 130, 0)),
            warning: Style::default().fg(Color::Rgb(180, 120, 0)),
            info: Style::default().fg(Color::Rgb(0, 60, 180)),

            separator: Style::default().fg(Color::Rgb(170, 170, 170)).bg(Color::Rgb(250, 250, 252)),
            prompt_icon: Style::default().fg(Color::Rgb(0, 60, 180)).add_modifier(Modifier::BOLD),

            background: Style::default().bg(Color::Rgb(250, 250, 252)),

            // 输入区域样式
            input_background: Style::default().bg(Color::Rgb(245, 245, 245)).fg(Color::Rgb(30, 30, 30)),
            input_text: Style::default().fg(Color::Rgb(30, 30, 30)),
            input_prompt: Style::default().fg(Color::Rgb(0, 60, 180)).add_modifier(Modifier::BOLD),
            input_placeholder: Style::default().fg(Color::Rgb(120, 120, 120)),

            // 次要文本 — 在浅色背景上清晰可读
            dim_text: Style::default().fg(Color::Rgb(100, 105, 115)),
            muted_text: Style::default().fg(Color::Rgb(140, 145, 155)),
            selection: Style::default().bg(Color::Rgb(200, 215, 245)),

            is_dark: false,
        }
    }

    /// 返回切换后的主题
    pub fn toggled(&self) -> Self {
        if self.is_dark {
            Self::light()
        } else {
            Self::dark()
        }
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::dark()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dark_theme_is_dark() {
        let theme = Theme::dark();
        assert!(theme.is_dark);
    }

    #[test]
    fn test_light_theme_is_not_dark() {
        let theme = Theme::light();
        assert!(!theme.is_dark);
    }

    #[test]
    fn test_default_is_dark() {
        let theme = Theme::default();
        assert!(theme.is_dark);
    }

    #[test]
    fn test_toggle_dark_to_light() {
        let dark = Theme::dark();
        let toggled = dark.toggled();
        assert!(!toggled.is_dark);
    }

    #[test]
    fn test_toggle_light_to_dark() {
        let light = Theme::light();
        let toggled = light.toggled();
        assert!(toggled.is_dark);
    }

    #[test]
    fn test_double_toggle_returns_same() {
        let original = Theme::dark();
        let double_toggled = original.toggled().toggled();
        assert_eq!(original.is_dark, double_toggled.is_dark);
    }
}
