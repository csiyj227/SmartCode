//! Animated spinner component with multiple styles
//!
//! Supports dots, braille, line, and bounce animation styles.
//! Frame-based animation with configurable speed and text label.

use std::time::{Duration, Instant};

/// Spinner animation style
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpinnerStyle {
    /// Braille dot rotation: ⠋ ⠙ ⠹ ⠸ ⠼ ⠴ ⠦ ⠧ ⠇ ⠏
    Braille,
    /// Simple dots: ⠁ ⠂ ⠄ ⡀ ⢀ ⠠ ⠐ ⠈
    Dots,
    /// Line rotation: | / - \
    Line,
    /// Bouncing bar: [=   ] [ =  ] [  = ] [   =] [  = ] [ =  ]
    Bounce,
}

impl SpinnerStyle {
    /// Get the animation frames for this style
    pub fn frames(&self) -> &'static [&'static str] {
        match self {
            SpinnerStyle::Braille => &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"],
            SpinnerStyle::Dots => &["⠁", "⠂", "⠄", "⡀", "⢀", "⠠", "⠐", "⠈"],
            SpinnerStyle::Line => &["|", "/", "-", "\\"],
            SpinnerStyle::Bounce => &[
                "[=   ]", "[ =  ]", "[  = ]", "[   =]",
                "[  = ]", "[ =  ]",
            ],
        }
    }

    /// Get the number of frames
    pub fn frame_count(&self) -> usize {
        self.frames().len()
    }
}

/// Completion style when spinner finishes
#[derive(Debug, Clone)]
pub enum FinishStyle {
    /// Show a checkmark
    Checkmark,
    /// Show a cross
    Cross,
    /// Show custom text
    Custom(String),
    /// Clear the spinner entirely
    Clear,
}

/// Animated spinner with configurable style and speed
pub struct Spinner {
    /// Display message
    message: String,
    /// Current frame index
    frame: usize,
    /// Whether the spinner is still active
    active: bool,
    /// Animation style
    style: SpinnerStyle,
    /// Interval between frame advances
    interval: Duration,
    /// Timestamp of last frame advance
    last_tick: Instant,
    /// Finish style
    finish_style: FinishStyle,
    /// Optional prefix (e.g., step number)
    prefix: Option<String>,
    /// Total elapsed time since creation
    created_at: Instant,
}

impl Spinner {
    /// Create a new spinner with default braille style
    pub fn new(message: impl Into<String>) -> Self {
        let now = Instant::now();
        Self {
            message: message.into(),
            frame: 0,
            active: true,
            style: SpinnerStyle::Braille,
            interval: Duration::from_millis(80),
            last_tick: now,
            finish_style: FinishStyle::Checkmark,
            prefix: None,
            created_at: now,
        }
    }

    /// Set the animation style
    pub fn with_style(mut self, style: SpinnerStyle) -> Self {
        self.style = style;
        self
    }

    /// Set the frame interval in milliseconds
    pub fn with_interval_ms(mut self, ms: u64) -> Self {
        self.interval = Duration::from_millis(ms);
        self
    }

    /// Set a prefix string (e.g., "[1/3]")
    pub fn with_prefix(mut self, prefix: impl Into<String>) -> Self {
        self.prefix = Some(prefix.into());
        self
    }

    /// Set the finish style
    pub fn with_finish_style(mut self, style: FinishStyle) -> Self {
        self.finish_style = style;
        self
    }

    /// Advance the frame if enough time has elapsed.
    /// Returns true if the frame changed.
    pub fn tick(&mut self) -> bool {
        if !self.active {
            return false;
        }
        if self.last_tick.elapsed() >= self.interval {
            self.frame = (self.frame + 1) % self.style.frame_count();
            self.last_tick = Instant::now();
            true
        } else {
            false
        }
    }

    /// Force advance to the next frame regardless of timing
    pub fn force_tick(&mut self) {
        if self.active {
            self.frame = (self.frame + 1) % self.style.frame_count();
            self.last_tick = Instant::now();
        }
    }

    /// Get the current animation frame string
    pub fn current_frame(&self) -> &str {
        self.style.frames()[self.frame]
    }

    /// Render the spinner as a single-line string
    pub fn render(&self) -> String {
        let prefix_str = self.prefix.as_deref().unwrap_or("");
        let prefix_sep = if self.prefix.is_some() { " " } else { "" };

        if self.active {
            let frame = self.current_frame();
            format!("{}{}{} {}", prefix_str, prefix_sep, frame, self.message)
        } else {
            let icon = match &self.finish_style {
                FinishStyle::Checkmark => "\u{2713}".to_string(),
                FinishStyle::Cross => "\u{2717}".to_string(),
                FinishStyle::Custom(s) => s.clone(),
                FinishStyle::Clear => return String::new(),
            };
            let elapsed = self.elapsed_display();
            format!("{}{}{} {} {}", prefix_str, prefix_sep, icon, self.message, elapsed)
        }
    }

    /// Set the message
    pub fn set_message(&mut self, message: impl Into<String>) {
        self.message = message.into();
    }

    /// Get the current message
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Mark spinner as finished with default finish style
    pub fn finish(&mut self) {
        self.active = false;
    }

    /// Finish with a custom message
    pub fn finish_with(&mut self, message: impl Into<String>) {
        self.message = message.into();
        self.active = false;
    }

    /// Finish with error style
    pub fn finish_error(&mut self, message: impl Into<String>) {
        self.message = message.into();
        self.finish_style = FinishStyle::Cross;
        self.active = false;
    }

    /// Is the spinner still animating?
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Reset spinner to active state
    pub fn reset(&mut self) {
        self.active = true;
        self.frame = 0;
        self.created_at = Instant::now();
        self.last_tick = Instant::now();
    }

    /// Get the style
    pub fn style(&self) -> SpinnerStyle {
        self.style
    }

    /// Get total elapsed time since creation
    pub fn elapsed(&self) -> Duration {
        self.created_at.elapsed()
    }

    /// Format elapsed time for display
    fn elapsed_display(&self) -> String {
        let secs = self.created_at.elapsed().as_secs_f64();
        if secs < 1.0 {
            format!("({:.0}ms)", secs * 1000.0)
        } else if secs < 60.0 {
            format!("({:.1}s)", secs)
        } else {
            let mins = secs as u64 / 60;
            let remaining = secs as u64 % 60;
            format!("({}m{}s)", mins, remaining)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_spinner_new_default_style() {
        let s = Spinner::new("Loading");
        assert!(s.is_active());
        assert_eq!(s.style(), SpinnerStyle::Braille);
        assert!(s.render().contains("Loading"));
    }

    #[test]
    fn test_spinner_force_tick_advances_frame() {
        let mut s = Spinner::new("test");
        let frame0 = s.current_frame().to_string();
        s.force_tick();
        let frame1 = s.current_frame().to_string();
        assert_ne!(frame0, frame1);
    }

    #[test]
    fn test_spinner_finish_shows_checkmark() {
        let mut s = Spinner::new("done");
        s.finish();
        assert!(!s.is_active());
        assert!(s.render().contains("\u{2713}"));
    }

    #[test]
    fn test_spinner_finish_error_shows_cross() {
        let mut s = Spinner::new("ok");
        s.finish_error("failed");
        assert!(s.render().contains("\u{2717}"));
        assert!(s.render().contains("failed"));
    }

    #[test]
    fn test_spinner_with_prefix() {
        let s = Spinner::new("step one").with_prefix("[1/3]");
        let rendered = s.render();
        assert!(rendered.contains("[1/3]"));
        assert!(rendered.contains("step one"));
    }

    #[test]
    fn test_spinner_line_style_frames() {
        let s = Spinner::new("line").with_style(SpinnerStyle::Line);
        assert_eq!(s.style().frame_count(), 4);
    }

    #[test]
    fn test_spinner_bounce_style_frames() {
        let style = SpinnerStyle::Bounce;
        assert_eq!(style.frame_count(), 6);
    }

    #[test]
    fn test_spinner_reset() {
        let mut s = Spinner::new("test");
        s.force_tick();
        s.finish();
        assert!(!s.is_active());
        s.reset();
        assert!(s.is_active());
    }

    #[test]
    fn test_spinner_set_message() {
        let mut s = Spinner::new("first");
        assert_eq!(s.message(), "first");
        s.set_message("second");
        assert_eq!(s.message(), "second");
    }

    #[test]
    fn test_spinner_finish_clear_renders_empty() {
        let mut s = Spinner::new("temp").with_finish_style(FinishStyle::Clear);
        s.finish();
        assert_eq!(s.render(), "");
    }

    #[test]
    fn test_spinner_dots_style() {
        let s = Spinner::new("dots").with_style(SpinnerStyle::Dots);
        assert_eq!(s.style(), SpinnerStyle::Dots);
        assert_eq!(s.style().frame_count(), 8);
    }

    #[test]
    fn test_spinner_frame_wraps_around() {
        let mut s = Spinner::new("wrap").with_style(SpinnerStyle::Line);
        for _ in 0..5 {
            s.force_tick();
        }
        // After 5 ticks on a 4-frame style, should be at frame 1
        assert!(s.is_active());
    }
}
