//! Status line component.
//!
//! Displays current operation, elapsed time, token count, mode indicator,
//! animated processing indicator, and cost information.

use std::time::Instant;

/// Operating mode of the application.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppMode {
    Normal,
    Plan,
    Agent,
}

impl AppMode {
    /// Short label for the mode indicator.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Normal => "NORMAL",
            Self::Plan => "PLAN",
            Self::Agent => "AGENT",
        }
    }
}

/// Animated ellipsis state for processing indication.
#[derive(Debug, Clone)]
struct EllipsisAnimation {
    /// Number of dots currently shown (cycles 0..=3).
    dots: u8,
    /// When the dots were last updated.
    last_update: Instant,
}

impl EllipsisAnimation {
    fn new() -> Self {
        Self {
            dots: 0,
            last_update: Instant::now(),
        }
    }

    /// Tick the animation, cycling dots every ~400ms.
    /// Returns the current ellipsis string.
    fn tick(&mut self) -> &'static str {
        let elapsed = self.last_update.elapsed().as_millis();
        if elapsed >= 400 {
            self.dots = (self.dots + 1) % 4;
            self.last_update = Instant::now();
        }
        match self.dots {
            0 => "",
            1 => ".",
            2 => "..",
            _ => "...",
        }
    }

    fn reset(&mut self) {
        self.dots = 0;
        self.last_update = Instant::now();
    }
}

/// Status line component state.
///
/// Separate from the footer/status bar, this component focuses on
/// real-time operation tracking.
pub struct StatusLine {
    /// Current operation description (e.g. "Reading file", "Running tool").
    operation: Option<String>,
    /// When the current operation started.
    operation_start: Option<Instant>,
    /// Whether a processing task is active.
    processing: bool,
    /// Ellipsis animation.
    animation: EllipsisAnimation,
    /// Current mode.
    mode: AppMode,
    /// Input token count.
    input_tokens: u64,
    /// Output token count.
    output_tokens: u64,
    /// Cumulative cost in USD.
    cost_usd: f64,
    /// Custom right-side message (transient notifications).
    notification: Option<(String, Instant)>,
    /// Notification timeout in seconds.
    notification_timeout_secs: u64,
}

impl StatusLine {
    /// Create a new status line with default values.
    pub fn new() -> Self {
        Self {
            operation: None,
            operation_start: None,
            processing: false,
            animation: EllipsisAnimation::new(),
            mode: AppMode::Normal,
            input_tokens: 0,
            output_tokens: 0,
            cost_usd: 0.0,
            notification: None,
            notification_timeout_secs: 5,
        }
    }

    /// Set the current operation. Pass `None` to clear.
    pub fn set_operation(&mut self, op: Option<String>) {
        if op.is_some() {
            self.operation_start = Some(Instant::now());
            self.processing = true;
        } else {
            self.operation_start = None;
            self.processing = false;
            self.animation.reset();
        }
        self.operation = op;
    }

    /// Get the current operation description.
    pub fn operation(&self) -> Option<&str> {
        self.operation.as_deref()
    }

    /// Set processing state without changing the operation text.
    pub fn set_processing(&mut self, active: bool) {
        self.processing = active;
        if active && self.operation_start.is_none() {
            self.operation_start = Some(Instant::now());
        }
        if !active {
            self.animation.reset();
        }
    }

    /// Whether processing is active.
    pub fn is_processing(&self) -> bool {
        self.processing
    }

    /// Set the mode indicator.
    pub fn set_mode(&mut self, mode: AppMode) {
        self.mode = mode;
    }

    /// Current mode.
    pub fn mode(&self) -> AppMode {
        self.mode
    }

    /// Update token counts.
    pub fn set_tokens(&mut self, input: u64, output: u64) {
        self.input_tokens = input;
        self.output_tokens = output;
    }

    /// Set cumulative cost.
    pub fn set_cost(&mut self, cost: f64) {
        self.cost_usd = cost;
    }

    /// Push a transient notification message.
    pub fn notify(&mut self, message: String) {
        self.notification = Some((message, Instant::now()));
    }

    /// Format the elapsed time since the current operation started.
    pub fn elapsed_display(&self) -> Option<String> {
        self.operation_start.map(|start| {
            let secs = start.elapsed().as_secs();
            if secs < 60 {
                format!("{}s", secs)
            } else {
                format!("{}m{}s", secs / 60, secs % 60)
            }
        })
    }

    /// Format tokens for display (compact form).
    fn format_tokens(n: u64) -> String {
        if n >= 100_000 {
            format!("{:.0}K", n as f64 / 1000.0)
        } else if n >= 1_000 {
            format!("{:.1}K", n as f64 / 1000.0)
        } else {
            n.to_string()
        }
    }

    /// Build the full status line string for rendering.
    ///
    /// Layout: `[MODE] | operation... (elapsed) | tokens | cost | notification`
    pub fn render_text(&mut self) -> String {
        let mut parts: Vec<String> = Vec::new();

        // Mode indicator.
        parts.push(format!("[{}]", self.mode.label()));

        // Current operation with ellipsis.
        if let Some(ref op) = self.operation {
            let ellipsis = if self.processing {
                self.animation.tick()
            } else {
                ""
            };
            let mut op_str = format!("{}{}", op, ellipsis);
            if let Some(elapsed) = self.elapsed_display() {
                op_str.push_str(&format!(" ({})", elapsed));
            }
            parts.push(op_str);
        }

        // Token counts.
        if self.input_tokens > 0 || self.output_tokens > 0 {
            parts.push(format!(
                "{}in/{}out",
                Self::format_tokens(self.input_tokens),
                Self::format_tokens(self.output_tokens),
            ));
        }

        // Notification (with timeout).
        if let Some((ref msg, when)) = self.notification {
            if when.elapsed().as_secs() < self.notification_timeout_secs {
                parts.push(msg.clone());
            } else {
                self.notification = None;
            }
        }

        parts.join(" | ")
    }

    /// Check if the notification has expired and clear it.
    pub fn tick(&mut self) {
        if let Some((_, when)) = &self.notification {
            if when.elapsed().as_secs() >= self.notification_timeout_secs {
                self.notification = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_defaults() {
        let sl = StatusLine::new();
        assert_eq!(sl.mode(), AppMode::Normal);
        assert!(!sl.is_processing());
        assert!(sl.operation().is_none());
        assert!(sl.elapsed_display().is_none());
    }

    #[test]
    fn test_set_operation() {
        let mut sl = StatusLine::new();
        sl.set_operation(Some("Reading file".to_string()));
        assert_eq!(sl.operation(), Some("Reading file"));
        assert!(sl.is_processing());
        assert!(sl.elapsed_display().is_some());

        sl.set_operation(None);
        assert!(sl.operation().is_none());
        assert!(!sl.is_processing());
    }

    #[test]
    fn test_mode_labels() {
        assert_eq!(AppMode::Normal.label(), "NORMAL");
        assert_eq!(AppMode::Plan.label(), "PLAN");
        assert_eq!(AppMode::Agent.label(), "AGENT");
    }

    #[test]
    fn test_set_mode() {
        let mut sl = StatusLine::new();
        sl.set_mode(AppMode::Agent);
        assert_eq!(sl.mode(), AppMode::Agent);
    }

    #[test]
    fn test_format_tokens() {
        assert_eq!(StatusLine::format_tokens(0), "0");
        assert_eq!(StatusLine::format_tokens(999), "999");
        assert_eq!(StatusLine::format_tokens(1500), "1.5K");
        assert_eq!(StatusLine::format_tokens(100_000), "100K");
    }

    #[test]
    fn test_render_text_basic() {
        let mut sl = StatusLine::new();
        let text = sl.render_text();
        assert!(text.contains("[NORMAL]"));
    }

    #[test]
    fn test_render_text_with_tokens_and_cost() {
        let mut sl = StatusLine::new();
        sl.set_tokens(5000, 1200);
        sl.set_cost(0.0123);
        let text = sl.render_text();
        assert!(text.contains("5.0Kin"));
        assert!(text.contains("1.2Kout"));
        // Cost display has been removed from status line
    }

    #[test]
    fn test_render_text_with_operation() {
        let mut sl = StatusLine::new();
        sl.set_operation(Some("Running tool".to_string()));
        let text = sl.render_text();
        assert!(text.contains("Running tool"));
    }

    #[test]
    fn test_notification() {
        let mut sl = StatusLine::new();
        sl.notify("Copied to clipboard".to_string());
        let text = sl.render_text();
        assert!(text.contains("Copied to clipboard"));
    }

    #[test]
    fn test_elapsed_display_format() {
        let mut sl = StatusLine::new();
        sl.set_operation(Some("test".to_string()));
        // Elapsed should be 0s (just started).
        let elapsed = sl.elapsed_display().unwrap();
        assert_eq!(elapsed, "0s");
    }

    #[test]
    fn test_processing_toggle() {
        let mut sl = StatusLine::new();
        sl.set_processing(true);
        assert!(sl.is_processing());
        sl.set_processing(false);
        assert!(!sl.is_processing());
    }

    #[test]
    fn test_ellipsis_animation_reset() {
        let mut anim = EllipsisAnimation::new();
        // Just created, should show empty.
        let s = anim.tick();
        // On a fresh animation with < 400ms elapsed, dots == 0 -> ""
        assert_eq!(s, "");
        anim.reset();
        assert_eq!(anim.dots, 0);
    }
}
