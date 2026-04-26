use ratatui::prelude::*;
use ratatui::widgets::Paragraph;

use super::theme::Theme;

/// 底部状态栏
///
/// 显示模型名称、token 使用量、费用、权限模式、Git 分支等信息。
pub struct StatusBar {
    /// 当前模型名
    pub model: String,
    /// 输入 token
    pub input_tokens: u64,
    /// 输出 token
    pub output_tokens: u64,
    /// 缓存命中 token
    pub cache_read_tokens: u64,
    /// 缓存写入 token
    pub cache_write_tokens: u64,
    /// 累计费用（美元）
    pub cost_usd: f64,
    /// 缓存节省金额（美元）
    pub cache_savings_usd: f64,
    /// 权限模式
    pub permission_mode: String,
    /// Git 分支名
    pub git_branch: Option<String>,
    /// 是否处于计划模式
    pub plan_mode: bool,
    /// 对话消息数
    pub message_count: usize,
    /// 快速模式
    pub fast_mode: bool,
}

impl StatusBar {
    pub fn new() -> Self {
        Self {
            model: String::from("unknown"),
            input_tokens: 0,
            output_tokens: 0,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
            cost_usd: 0.0,
            cache_savings_usd: 0.0,
            permission_mode: String::from("default"),
            git_branch: None,
            plan_mode: false,
            message_count: 0,
            fast_mode: false,
        }
    }

    /// 检测当前 Git 分支
    pub fn detect_git_branch(&mut self) {
        if let Ok(output) = std::process::Command::new("git")
            .args(["rev-parse", "--abbrev-ref", "HEAD"])
            .output()
        {
            if output.status.success() {
                let branch = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !branch.is_empty() {
                    self.git_branch = Some(branch);
                }
            }
        }
    }

    /// 格式化 token 数量（超过 1000 用 K 表示）— public version
    pub fn format_tokens_pub(n: u64) -> String {
        Self::format_tokens(n)
    }

    /// 格式化 token 数量（超过 1000 用 K 表示）
    fn format_tokens(n: u64) -> String {
        if n >= 100_000 {
            format!("{:.0}K", n as f64 / 1000.0)
        } else if n >= 1_000 {
            format!("{:.1}K", n as f64 / 1000.0)
        } else {
            n.to_string()
        }
    }

    /// 渲染状态栏
    pub fn render(&self, frame: &mut Frame, area: Rect, waiting: bool, theme: &Theme) {
        let status_icon = if waiting { "⟳" } else { "●" };

        let mut parts: Vec<String> = Vec::new();

        // 模型名 + 状态
        parts.push(format!("{} {}", status_icon, self.model));

        // Token 使用 + 上下文窗口百分比
        let mut token_str = format!(
            "{}↓ {}↑",
            Self::format_tokens(self.input_tokens),
            Self::format_tokens(self.output_tokens),
        );
        if self.cache_read_tokens > 0 {
            token_str.push_str(&format!(" {}⚡", Self::format_tokens(self.cache_read_tokens)));
        }
        if self.cache_write_tokens > 0 {
            token_str.push_str(&format!(" {}📝", Self::format_tokens(self.cache_write_tokens)));
        }
        // 显示上下文窗口使用百分比
        let context_window = crate::commands::context::context_window_for_model(&self.model);
        if context_window > 0 && self.input_tokens > 0 {
            let pct = (self.input_tokens as f64 / context_window as f64 * 100.0).min(100.0);
            token_str.push_str(&format!(" ({:.0}%)", pct));
        }
        parts.push(token_str);

        // 权限模式
        parts.push(self.permission_mode.clone());

        // Git 分支
        if let Some(ref branch) = self.git_branch {
            parts.push(format!("⎇ {}", branch));
        }

        // 计划模式
        if self.plan_mode {
            parts.push("📋 Plan".to_string());
        }

        // 快速模式
        if self.fast_mode {
            parts.push("Fast".to_string());
        }

        // 消息数
        if self.message_count > 0 {
            parts.push(format!("{}条", self.message_count));
        }

        let status = format!(" {} ", parts.join(" │ "));

        let bar = Paragraph::new(status).style(theme.status_bar);
        frame.render_widget(bar, area);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_tokens() {
        assert_eq!(StatusBar::format_tokens(0), "0");
        assert_eq!(StatusBar::format_tokens(999), "999");
        assert_eq!(StatusBar::format_tokens(1000), "1.0K");
        assert_eq!(StatusBar::format_tokens(1500), "1.5K");
        assert_eq!(StatusBar::format_tokens(100_000), "100K");
    }

    #[test]
    fn test_new_defaults() {
        let bar = StatusBar::new();
        assert_eq!(bar.model, "unknown");
        assert_eq!(bar.cost_usd, 0.0);
        assert!(bar.git_branch.is_none());
        assert!(!bar.plan_mode);
    }
}
