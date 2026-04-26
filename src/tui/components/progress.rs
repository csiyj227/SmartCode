//! Progress bar widget
//!
//! Percentage display, ETA estimation, styled bar characters, indeterminate mode.

use std::time::Instant;

/// Bar display style
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarStyle {
    /// Block chars: filled=█  empty=░
    Block,
    /// Hash style: filled=#  empty=-
    Hash,
    /// Arrow style: filled==> empty= (space)
    Arrow,
    /// Thin line: filled=━  empty=─
    Thin,
}

impl BarStyle {
    /// Get the filled character
    pub fn filled_char(&self) -> &str {
        match self {
            BarStyle::Block => "\u{2588}",
            BarStyle::Hash => "#",
            BarStyle::Arrow => "=",
            BarStyle::Thin => "\u{2501}",
        }
    }

    /// Get the empty character
    pub fn empty_char(&self) -> &str {
        match self {
            BarStyle::Block => "\u{2591}",
            BarStyle::Hash => "-",
            BarStyle::Arrow => " ",
            BarStyle::Thin => "\u{2500}",
        }
    }

    /// Get the tip character (for arrow style)
    pub fn tip_char(&self) -> &str {
        match self {
            BarStyle::Arrow => ">",
            _ => "",
        }
    }
}

/// Progress bar mode
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgressMode {
    /// Known total, shows percentage
    Determinate,
    /// Unknown total, shows animation
    Indeterminate,
}

/// Progress bar widget with ETA estimation and styling
pub struct ProgressBar {
    current: u64,
    total: u64,
    width: usize,
    label: String,
    style: BarStyle,
    mode: ProgressMode,
    started_at: Instant,
    /// Animation frame for indeterminate mode
    indeterminate_pos: usize,
}

impl ProgressBar {
    /// Create a new determinate progress bar
    pub fn new(total: u64, label: impl Into<String>) -> Self {
        Self {
            current: 0,
            total,
            width: 30,
            label: label.into(),
            style: BarStyle::Block,
            mode: ProgressMode::Determinate,
            started_at: Instant::now(),
            indeterminate_pos: 0,
        }
    }

    /// Create an indeterminate progress bar (unknown total)
    pub fn indeterminate(label: impl Into<String>) -> Self {
        Self {
            current: 0,
            total: 0,
            width: 30,
            label: label.into(),
            style: BarStyle::Block,
            mode: ProgressMode::Indeterminate,
            started_at: Instant::now(),
            indeterminate_pos: 0,
        }
    }

    /// Set bar visual width
    pub fn with_width(mut self, width: usize) -> Self {
        self.width = width.max(5);
        self
    }

    /// Set bar style
    pub fn with_style(mut self, style: BarStyle) -> Self {
        self.style = style;
        self
    }

    /// Set current progress value
    pub fn set(&mut self, current: u64) {
        self.current = current.min(self.total);
    }

    /// Increment progress
    pub fn increment(&mut self, delta: u64) {
        self.set(self.current + delta);
    }

    /// Get current value
    pub fn current(&self) -> u64 {
        self.current
    }

    /// Get total value
    pub fn total(&self) -> u64 {
        self.total
    }

    /// Check if progress is complete
    pub fn is_complete(&self) -> bool {
        self.mode == ProgressMode::Determinate && self.current >= self.total
    }

    /// Get current percentage (0.0 - 100.0)
    pub fn percentage(&self) -> f64 {
        if self.mode == ProgressMode::Indeterminate {
            return 0.0;
        }
        if self.total == 0 {
            return 100.0;
        }
        (self.current as f64 / self.total as f64) * 100.0
    }

    /// Estimate remaining time based on elapsed progress
    pub fn eta(&self) -> Option<std::time::Duration> {
        if self.mode == ProgressMode::Indeterminate || self.current == 0 {
            return None;
        }
        let elapsed = self.started_at.elapsed();
        let rate = self.current as f64 / elapsed.as_secs_f64();
        if rate <= 0.0 {
            return None;
        }
        let remaining = (self.total - self.current) as f64 / rate;
        Some(std::time::Duration::from_secs_f64(remaining))
    }

    /// Format ETA for display
    pub fn eta_display(&self) -> String {
        match self.eta() {
            Some(d) => {
                let secs = d.as_secs();
                if secs < 60 {
                    format!("ETA: {}s", secs)
                } else if secs < 3600 {
                    format!("ETA: {}m{}s", secs / 60, secs % 60)
                } else {
                    format!("ETA: {}h{}m", secs / 3600, (secs % 3600) / 60)
                }
            }
            None => String::new(),
        }
    }

    /// Tick the indeterminate animation
    pub fn tick_indeterminate(&mut self) {
        if self.mode == ProgressMode::Indeterminate {
            self.indeterminate_pos = (self.indeterminate_pos + 1) % (self.width * 2);
        }
    }

    /// Render the progress bar as a string
    pub fn render(&self) -> String {
        match self.mode {
            ProgressMode::Determinate => self.render_determinate(),
            ProgressMode::Indeterminate => self.render_indeterminate(),
        }
    }

    fn render_determinate(&self) -> String {
        let filled = if self.total == 0 {
            self.width
        } else {
            (self.current as usize * self.width) / self.total as usize
        };
        let empty = self.width.saturating_sub(filled);

        let bar = if self.style == BarStyle::Arrow && filled > 0 {
            let arrow_filled = filled.saturating_sub(1);
            format!(
                "{}{}{}",
                self.style.filled_char().repeat(arrow_filled),
                self.style.tip_char(),
                self.style.empty_char().repeat(empty),
            )
        } else {
            format!(
                "{}{}",
                self.style.filled_char().repeat(filled),
                self.style.empty_char().repeat(empty),
            )
        };

        let eta = self.eta_display();
        let eta_part = if eta.is_empty() {
            String::new()
        } else {
            format!(" {}", eta)
        };

        format!(
            "{} [{}] {:.0}% ({}/{}){}",
            self.label,
            bar,
            self.percentage(),
            self.current,
            self.total,
            eta_part,
        )
    }

    fn render_indeterminate(&self) -> String {
        let pos = if self.indeterminate_pos >= self.width {
            self.width * 2 - self.indeterminate_pos - 1
        } else {
            self.indeterminate_pos
        };

        let mut bar_chars: Vec<&str> = vec![self.style.empty_char(); self.width];
        let highlight_width = 3.min(self.width);
        for i in 0..highlight_width {
            let idx = pos.wrapping_add(i);
            if idx < self.width {
                bar_chars[idx] = self.style.filled_char();
            }
        }

        let bar: String = bar_chars.into_iter().collect();
        format!("{} [{}] ...", self.label, bar)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_progress_bar_new() {
        let pb = ProgressBar::new(100, "Download");
        assert_eq!(pb.percentage(), 0.0);
        assert_eq!(pb.current(), 0);
        assert_eq!(pb.total(), 100);
        assert!(!pb.is_complete());
    }

    #[test]
    fn test_progress_bar_set_and_percentage() {
        let mut pb = ProgressBar::new(200, "Upload");
        pb.set(100);
        assert_eq!(pb.percentage(), 50.0);
        pb.set(200);
        assert_eq!(pb.percentage(), 100.0);
        assert!(pb.is_complete());
    }

    #[test]
    fn test_progress_bar_increment() {
        let mut pb = ProgressBar::new(10, "Step");
        pb.increment(3);
        assert_eq!(pb.current(), 3);
        pb.increment(5);
        assert_eq!(pb.current(), 8);
    }

    #[test]
    fn test_progress_bar_clamps_at_total() {
        let mut pb = ProgressBar::new(10, "Clamp");
        pb.set(999);
        assert_eq!(pb.current(), 10);
        assert!(pb.is_complete());
    }

    #[test]
    fn test_progress_bar_zero_total() {
        let pb = ProgressBar::new(0, "Zero");
        assert_eq!(pb.percentage(), 100.0);
    }

    #[test]
    fn test_progress_render_contains_label() {
        let mut pb = ProgressBar::new(10, "Files");
        pb.set(5);
        let r = pb.render();
        assert!(r.contains("Files"));
        assert!(r.contains("50%"));
    }

    #[test]
    fn test_progress_indeterminate_mode() {
        let mut pb = ProgressBar::indeterminate("Scanning");
        assert_eq!(pb.percentage(), 0.0);
        assert!(!pb.is_complete());
        pb.tick_indeterminate();
        let r = pb.render();
        assert!(r.contains("Scanning"));
        assert!(r.contains("..."));
    }

    #[test]
    fn test_progress_bar_styles() {
        let pb = ProgressBar::new(10, "Hash").with_style(BarStyle::Hash);
        assert_eq!(pb.style.filled_char(), "#");
        assert_eq!(pb.style.empty_char(), "-");
    }

    #[test]
    fn test_progress_bar_width() {
        let pb = ProgressBar::new(10, "Wide").with_width(50);
        assert_eq!(pb.width, 50);
    }

    #[test]
    fn test_progress_arrow_style_render() {
        let mut pb = ProgressBar::new(10, "Arrow").with_style(BarStyle::Arrow);
        pb.set(5);
        let r = pb.render();
        assert!(r.contains(">"));
    }
}
