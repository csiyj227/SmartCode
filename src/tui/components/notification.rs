//! Toast notification system
//!
//! Timed auto-dismiss notifications with severity levels, queue management,
//! configurable display settings, action buttons, animation state, and
//! position/stacking support.

use std::time::{Duration, Instant};

/// Notification severity level
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationLevel {
    Info,
    Success,
    Warning,
    Error,
}

impl NotificationLevel {
    /// Get the icon for this level
    pub fn icon(&self) -> &str {
        match self {
            NotificationLevel::Info => "\u{2139}",
            NotificationLevel::Success => "\u{2713}",
            NotificationLevel::Warning => "\u{26A0}",
            NotificationLevel::Error => "\u{2717}",
        }
    }

    /// Get the default duration for this level
    pub fn default_duration(&self) -> Duration {
        match self {
            NotificationLevel::Info => Duration::from_millis(3000),
            NotificationLevel::Success => Duration::from_millis(2000),
            NotificationLevel::Warning => Duration::from_millis(5000),
            NotificationLevel::Error => Duration::from_millis(8000),
        }
    }

    /// Get a label for this level
    pub fn label(&self) -> &str {
        match self {
            NotificationLevel::Info => "INFO",
            NotificationLevel::Success => "OK",
            NotificationLevel::Warning => "WARN",
            NotificationLevel::Error => "ERROR",
        }
    }

    /// Color hint for the renderer
    pub fn color_hint(&self) -> &str {
        match self {
            NotificationLevel::Info => "blue",
            NotificationLevel::Success => "green",
            NotificationLevel::Warning => "yellow",
            NotificationLevel::Error => "red",
        }
    }
}

/// Position for the notification overlay
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationPosition {
    TopRight,
    TopLeft,
    BottomRight,
    BottomLeft,
    TopCenter,
    BottomCenter,
}

impl Default for NotificationPosition {
    fn default() -> Self {
        NotificationPosition::TopRight
    }
}

/// Animation phase for a notification
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimationPhase {
    /// Sliding in from the side
    SlideIn,
    /// Fully visible and stationary
    Visible,
    /// Fading/sliding out
    SlideOut,
}

/// An action button on a notification (e.g. "Undo")
#[derive(Debug, Clone)]
pub struct NotificationAction {
    pub label: String,
    pub action_id: String,
}

impl NotificationAction {
    pub fn new(label: impl Into<String>, action_id: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            action_id: action_id.into(),
        }
    }

    pub fn undo() -> Self {
        Self::new("Undo", "undo")
    }

    pub fn retry() -> Self {
        Self::new("Retry", "retry")
    }

    pub fn dismiss() -> Self {
        Self::new("Dismiss", "dismiss")
    }
}

/// A single toast notification
#[derive(Debug, Clone)]
pub struct Notification {
    pub message: String,
    pub level: NotificationLevel,
    pub duration: Duration,
    pub created_at: Instant,
    /// Optional detail text shown below the message
    pub detail: Option<String>,
    /// Whether the notification has been dismissed manually
    pub dismissed: bool,
    /// Unique ID for tracking
    pub id: u64,
    /// Action buttons on this notification
    pub actions: Vec<NotificationAction>,
    /// Animation slide-in duration
    pub slide_in_ms: u64,
    /// Animation slide-out duration
    pub slide_out_ms: u64,
    /// Source of the notification (e.g. tool name)
    pub source: Option<String>,
}

impl Notification {
    /// Create a notification with a specific level
    fn with_level(level: NotificationLevel, message: impl Into<String>, id: u64) -> Self {
        Self {
            message: message.into(),
            level,
            duration: level.default_duration(),
            created_at: Instant::now(),
            detail: None,
            dismissed: false,
            id,
            actions: Vec::new(),
            slide_in_ms: 200,
            slide_out_ms: 300,
            source: None,
        }
    }

    /// Create an info notification
    pub fn info(message: impl Into<String>) -> Self {
        Self::with_level(NotificationLevel::Info, message, 0)
    }

    /// Create a success notification
    pub fn success(message: impl Into<String>) -> Self {
        Self::with_level(NotificationLevel::Success, message, 0)
    }

    /// Create a warning notification
    pub fn warning(message: impl Into<String>) -> Self {
        Self::with_level(NotificationLevel::Warning, message, 0)
    }

    /// Create an error notification
    pub fn error(message: impl Into<String>) -> Self {
        Self::with_level(NotificationLevel::Error, message, 0)
    }

    /// Set a custom duration
    pub fn with_duration(mut self, duration: Duration) -> Self {
        self.duration = duration;
        self
    }

    /// Set custom duration in milliseconds
    pub fn with_duration_ms(mut self, ms: u64) -> Self {
        self.duration = Duration::from_millis(ms);
        self
    }

    /// Add detail text
    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// Add an action button
    pub fn with_action(mut self, action: NotificationAction) -> Self {
        self.actions.push(action);
        self
    }

    /// Add an undo action button
    pub fn with_undo(self) -> Self {
        self.with_action(NotificationAction::undo())
    }

    /// Add a retry action button
    pub fn with_retry(self) -> Self {
        self.with_action(NotificationAction::retry())
    }

    /// Set the source of this notification
    pub fn with_source(mut self, source: impl Into<String>) -> Self {
        self.source = Some(source.into());
        self
    }

    /// Set custom slide-in duration
    pub fn with_slide_in_ms(mut self, ms: u64) -> Self {
        self.slide_in_ms = ms;
        self
    }

    /// Set custom slide-out duration
    pub fn with_slide_out_ms(mut self, ms: u64) -> Self {
        self.slide_out_ms = ms;
        self
    }

    /// Check if the notification has expired
    pub fn is_expired(&self) -> bool {
        self.dismissed || self.created_at.elapsed() >= self.duration
    }

    /// Total lifetime including slide-out time
    fn total_lifetime(&self) -> Duration {
        self.duration + Duration::from_millis(self.slide_out_ms)
    }

    /// Check if fully gone (past slide-out)
    pub fn is_fully_gone(&self) -> bool {
        self.dismissed || self.created_at.elapsed() >= self.total_lifetime()
    }

    /// Get the current animation phase
    pub fn animation_phase(&self) -> AnimationPhase {
        if self.dismissed {
            return AnimationPhase::SlideOut;
        }
        let elapsed = self.created_at.elapsed();
        let slide_in = Duration::from_millis(self.slide_in_ms);
        if elapsed < slide_in {
            AnimationPhase::SlideIn
        } else if elapsed < self.duration {
            AnimationPhase::Visible
        } else {
            AnimationPhase::SlideOut
        }
    }

    /// Get animation progress as a fraction (0.0 to 1.0)
    /// During slide-in: 0.0 (hidden) -> 1.0 (fully visible)
    /// During visible: always 1.0
    /// During slide-out: 1.0 (visible) -> 0.0 (hidden)
    pub fn animation_progress(&self) -> f64 {
        if self.dismissed {
            return 0.0;
        }
        let elapsed = self.created_at.elapsed();
        let slide_in = Duration::from_millis(self.slide_in_ms);
        let slide_out = Duration::from_millis(self.slide_out_ms);

        if elapsed < slide_in {
            // Sliding in
            if self.slide_in_ms == 0 {
                1.0
            } else {
                elapsed.as_millis() as f64 / slide_in.as_millis() as f64
            }
        } else if elapsed < self.duration {
            // Fully visible
            1.0
        } else {
            // Sliding out
            let out_elapsed = elapsed - self.duration;
            if self.slide_out_ms == 0 {
                0.0
            } else {
                let t = out_elapsed.as_millis() as f64 / slide_out.as_millis() as f64;
                (1.0 - t).max(0.0)
            }
        }
    }

    /// Remaining time as a fraction (1.0 = full, 0.0 = expired)
    pub fn remaining_fraction(&self) -> f64 {
        if self.dismissed {
            return 0.0;
        }
        let elapsed = self.created_at.elapsed().as_secs_f64();
        let total = self.duration.as_secs_f64();
        if total <= 0.0 {
            return 0.0;
        }
        (1.0 - elapsed / total).max(0.0)
    }

    /// Dismiss this notification manually
    pub fn dismiss(&mut self) {
        self.dismissed = true;
    }

    /// Check whether this notification has any action buttons
    pub fn has_actions(&self) -> bool {
        !self.actions.is_empty()
    }

    /// Render the notification as a string
    pub fn render(&self) -> String {
        let icon = self.level.icon();
        let mut output = format!("{} {}", icon, self.message);
        if let Some(ref source) = self.source {
            output = format!("{} [{}] {}", icon, source, self.message);
        }
        if let Some(ref detail) = self.detail {
            output.push_str(&format!("\n  {}", detail));
        }
        if !self.actions.is_empty() {
            let action_strs: Vec<_> = self.actions.iter().map(|a| format!("[{}]", a.label)).collect();
            output.push_str(&format!("\n  {}", action_strs.join("  ")));
        }
        output
    }

    /// Render with level label
    pub fn render_labeled(&self) -> String {
        let label = self.level.label();
        let icon = self.level.icon();
        let mut output = format!("{} [{}] {}", icon, label, self.message);
        if let Some(ref detail) = self.detail {
            output.push_str(&format!("\n  {}", detail));
        }
        if !self.actions.is_empty() {
            let action_strs: Vec<_> = self.actions.iter().map(|a| format!("[{}]", a.label)).collect();
            output.push_str(&format!("\n  {}", action_strs.join("  ")));
        }
        output
    }

    /// Get the width needed to render this notification (for layout)
    pub fn render_width(&self) -> usize {
        let lines = self.render();
        lines.lines().map(|l| l.len()).max().unwrap_or(0)
    }

    /// Get the height needed to render this notification (in lines)
    pub fn render_height(&self) -> usize {
        self.render().lines().count()
    }
}

/// Notification queue manager
pub struct NotificationManager {
    notifications: Vec<Notification>,
    next_id: u64,
    /// Maximum number of visible notifications at once
    max_visible: usize,
    /// Display position
    position: NotificationPosition,
    /// Whether to stack notifications (newest on top)
    newest_first: bool,
    /// Global default duration override (None = use per-level defaults)
    default_duration_override: Option<Duration>,
    /// Counter of total notifications ever pushed (for stats)
    total_pushed: u64,
}

impl NotificationManager {
    /// Create a new notification manager
    pub fn new() -> Self {
        Self {
            notifications: Vec::new(),
            next_id: 1,
            max_visible: 5,
            position: NotificationPosition::TopRight,
            newest_first: true,
            default_duration_override: None,
            total_pushed: 0,
        }
    }

    /// Set the maximum number of visible notifications
    pub fn with_max_visible(mut self, max: usize) -> Self {
        self.max_visible = max;
        self
    }

    /// Set display position
    pub fn with_position(mut self, pos: NotificationPosition) -> Self {
        self.position = pos;
        self
    }

    /// Set newest-first stacking
    pub fn with_newest_first(mut self, newest_first: bool) -> Self {
        self.newest_first = newest_first;
        self
    }

    /// Set a global duration override
    pub fn with_default_duration(mut self, duration: Duration) -> Self {
        self.default_duration_override = Some(duration);
        self
    }

    /// Get the display position
    pub fn position(&self) -> NotificationPosition {
        self.position
    }

    /// Push a notification into the queue
    pub fn push(&mut self, mut notification: Notification) {
        notification.id = self.next_id;
        self.next_id += 1;
        self.total_pushed += 1;

        // Apply global duration override if set
        if let Some(dur) = self.default_duration_override {
            notification.duration = dur;
        }

        self.notifications.push(notification);

        // Trim older notifications if way over the max
        while self.notifications.len() > self.max_visible * 3 {
            self.notifications.remove(0);
        }
    }

    /// Convenience: push an info notification with a message
    pub fn info(&mut self, message: impl Into<String>) {
        self.push(Notification::info(message));
    }

    /// Convenience: push a success notification
    pub fn success(&mut self, message: impl Into<String>) {
        self.push(Notification::success(message));
    }

    /// Convenience: push a warning notification
    pub fn warn(&mut self, message: impl Into<String>) {
        self.push(Notification::warning(message));
    }

    /// Convenience: push an error notification
    pub fn error(&mut self, message: impl Into<String>) {
        self.push(Notification::error(message));
    }

    /// Remove expired notifications from the queue
    pub fn cleanup_expired(&mut self) {
        self.notifications.retain(|n| !n.is_fully_gone());
    }

    /// Get currently active (non-expired) notifications, limited to max_visible.
    /// Ordering depends on newest_first setting.
    pub fn active(&self) -> Vec<&Notification> {
        let mut active: Vec<&Notification> = self.notifications
            .iter()
            .filter(|n| !n.is_expired())
            .collect();

        if self.newest_first {
            active.reverse();
        }

        active.truncate(self.max_visible);

        if self.newest_first {
            active.reverse();
        }

        active
    }

    /// Get the number of active notifications
    pub fn active_count(&self) -> usize {
        self.notifications.iter().filter(|n| !n.is_expired()).count()
    }

    /// Get the number of hidden active notifications (active but beyond max_visible)
    pub fn hidden_count(&self) -> usize {
        let active = self.active_count();
        if active > self.max_visible {
            active - self.max_visible
        } else {
            0
        }
    }

    /// Dismiss a notification by ID
    pub fn dismiss(&mut self, id: u64) {
        if let Some(n) = self.notifications.iter_mut().find(|n| n.id == id) {
            n.dismiss();
        }
    }

    /// Dismiss the most recent active notification
    pub fn dismiss_latest(&mut self) {
        if let Some(n) = self.notifications.iter_mut().rev().find(|n| !n.is_expired()) {
            n.dismiss();
        }
    }

    /// Dismiss all active notifications
    pub fn dismiss_all(&mut self) {
        for n in &mut self.notifications {
            n.dismiss();
        }
    }

    /// Clear all notifications (expired and active)
    pub fn clear(&mut self) {
        self.notifications.clear();
    }

    /// Total notifications (including expired still in queue)
    pub fn total_count(&self) -> usize {
        self.notifications.len()
    }

    /// Total notifications ever pushed
    pub fn total_pushed(&self) -> u64 {
        self.total_pushed
    }

    /// Get notification by ID
    pub fn get(&self, id: u64) -> Option<&Notification> {
        self.notifications.iter().find(|n| n.id == id)
    }

    /// Get mutable notification by ID
    pub fn get_mut(&mut self, id: u64) -> Option<&mut Notification> {
        self.notifications.iter_mut().find(|n| n.id == id)
    }

    /// Find an action on an active notification by action_id
    /// Returns the notification ID if found
    pub fn find_action(&self, action_id: &str) -> Option<u64> {
        self.notifications
            .iter()
            .filter(|n| !n.is_expired())
            .find(|n| n.actions.iter().any(|a| a.action_id == action_id))
            .map(|n| n.id)
    }

    /// Trigger an action by action_id on a specific notification,
    /// dismissing the notification after triggering
    pub fn trigger_action(&mut self, notification_id: u64, action_id: &str) -> bool {
        if let Some(n) = self.notifications.iter().find(|n| n.id == notification_id) {
            let found = n.actions.iter().any(|a| a.action_id == action_id);
            if found {
                // Dismiss after triggering
                self.dismiss(notification_id);
                return true;
            }
        }
        false
    }

    /// Render the notification overlay as a string (for testing/debug)
    pub fn render_overlay(&self) -> String {
        let active = self.active();
        if active.is_empty() {
            return String::new();
        }

        let mut lines = Vec::new();
        for n in &active {
            lines.push(n.render());
        }

        let hidden = self.hidden_count();
        if hidden > 0 {
            lines.push(format!("  ... and {} more", hidden));
        }

        lines.join("\n---\n")
    }

    /// Calculate the total height (in lines) needed for the overlay
    pub fn overlay_height(&self) -> usize {
        let active = self.active();
        let base: usize = active.iter().map(|n| n.render_height()).sum();
        let separators = if active.len() > 1 { active.len() - 1 } else { 0 };
        base + separators
    }

    /// Calculate the maximum width needed for the overlay
    pub fn overlay_width(&self) -> usize {
        self.active()
            .iter()
            .map(|n| n.render_width())
            .max()
            .unwrap_or(0)
    }
}

impl Default for NotificationManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_notification_info_defaults() {
        let n = Notification::info("Test message");
        assert_eq!(n.level, NotificationLevel::Info);
        assert!(!n.is_expired());
        assert!(n.render().contains("Test message"));
    }

    #[test]
    fn test_notification_levels_have_icons() {
        assert_eq!(NotificationLevel::Info.icon(), "\u{2139}");
        assert_eq!(NotificationLevel::Success.icon(), "\u{2713}");
        assert_eq!(NotificationLevel::Warning.icon(), "\u{26A0}");
        assert_eq!(NotificationLevel::Error.icon(), "\u{2717}");
    }

    #[test]
    fn test_notification_levels_have_labels() {
        assert_eq!(NotificationLevel::Info.label(), "INFO");
        assert_eq!(NotificationLevel::Success.label(), "OK");
        assert_eq!(NotificationLevel::Warning.label(), "WARN");
        assert_eq!(NotificationLevel::Error.label(), "ERROR");
    }

    #[test]
    fn test_notification_levels_have_colors() {
        assert_eq!(NotificationLevel::Info.color_hint(), "blue");
        assert_eq!(NotificationLevel::Error.color_hint(), "red");
    }

    #[test]
    fn test_notification_with_detail() {
        let n = Notification::error("Failed").with_detail("Connection refused");
        let r = n.render();
        assert!(r.contains("Failed"));
        assert!(r.contains("Connection refused"));
    }

    #[test]
    fn test_notification_dismiss() {
        let mut n = Notification::info("msg");
        assert!(!n.is_expired());
        n.dismiss();
        assert!(n.is_expired());
        assert!(n.is_fully_gone());
    }

    #[test]
    fn test_notification_with_action() {
        let n = Notification::error("File deleted").with_undo();
        assert!(n.has_actions());
        assert_eq!(n.actions.len(), 1);
        assert_eq!(n.actions[0].label, "Undo");
        assert_eq!(n.actions[0].action_id, "undo");
        let rendered = n.render();
        assert!(rendered.contains("[Undo]"));
    }

    #[test]
    fn test_notification_with_retry() {
        let n = Notification::error("Timeout").with_retry();
        assert!(n.has_actions());
        assert_eq!(n.actions[0].action_id, "retry");
    }

    #[test]
    fn test_notification_with_source() {
        let n = Notification::info("Done").with_source("Bash");
        let rendered = n.render();
        assert!(rendered.contains("[Bash]"));
    }

    #[test]
    fn test_notification_animation_phase_starts_slide_in() {
        let n = Notification::info("test").with_slide_in_ms(500);
        // Just created, should be in slide-in phase
        assert_eq!(n.animation_phase(), AnimationPhase::SlideIn);
    }

    #[test]
    fn test_notification_animation_progress_initial() {
        let n = Notification::info("test").with_slide_in_ms(1000);
        let progress = n.animation_progress();
        // Should be near 0 at creation
        assert!(progress < 0.1);
    }

    #[test]
    fn test_notification_animation_dismissed() {
        let mut n = Notification::info("test");
        n.dismiss();
        assert_eq!(n.animation_phase(), AnimationPhase::SlideOut);
        assert_eq!(n.animation_progress(), 0.0);
    }

    #[test]
    fn test_notification_render_width_height() {
        let n = Notification::info("Hello world");
        assert!(n.render_width() > 5);
        assert_eq!(n.render_height(), 1);

        let n2 = Notification::info("Hello").with_detail("More info");
        assert_eq!(n2.render_height(), 2);
    }

    #[test]
    fn test_notification_custom_duration() {
        let n = Notification::info("fast").with_duration_ms(100);
        assert_eq!(n.duration, Duration::from_millis(100));
    }

    #[test]
    fn test_notification_remaining_fraction() {
        let n = Notification::info("test").with_duration(Duration::from_secs(10));
        assert!(n.remaining_fraction() > 0.9);
    }

    #[test]
    fn test_notification_render_labeled() {
        let n = Notification::warning("careful");
        let r = n.render_labeled();
        assert!(r.contains("[WARN]"));
        assert!(r.contains("careful"));
    }

    // ── Manager tests ──

    #[test]
    fn test_manager_push_and_active() {
        let mut mgr = NotificationManager::new();
        mgr.push(Notification::info("one"));
        mgr.push(Notification::success("two"));
        assert_eq!(mgr.active_count(), 2);
        assert_eq!(mgr.total_count(), 2);
        assert_eq!(mgr.total_pushed(), 2);
    }

    #[test]
    fn test_manager_dismiss_by_id() {
        let mut mgr = NotificationManager::new();
        mgr.push(Notification::info("one"));
        mgr.push(Notification::info("two"));
        mgr.dismiss(1);
        assert_eq!(mgr.active_count(), 1);
    }

    #[test]
    fn test_manager_dismiss_latest() {
        let mut mgr = NotificationManager::new();
        mgr.push(Notification::info("one"));
        mgr.push(Notification::info("two"));
        mgr.dismiss_latest();
        assert_eq!(mgr.active_count(), 1);
        // The first one should still be active
        let active = mgr.active();
        assert_eq!(active.len(), 1);
    }

    #[test]
    fn test_manager_dismiss_all() {
        let mut mgr = NotificationManager::new();
        mgr.push(Notification::info("a"));
        mgr.push(Notification::info("b"));
        mgr.dismiss_all();
        assert_eq!(mgr.active_count(), 0);
    }

    #[test]
    fn test_manager_clear() {
        let mut mgr = NotificationManager::new();
        mgr.push(Notification::info("a"));
        mgr.push(Notification::info("b"));
        mgr.clear();
        assert_eq!(mgr.total_count(), 0);
    }

    #[test]
    fn test_manager_max_visible() {
        let mut mgr = NotificationManager::new().with_max_visible(2);
        mgr.push(Notification::info("1"));
        mgr.push(Notification::info("2"));
        mgr.push(Notification::info("3"));
        assert_eq!(mgr.active().len(), 2);
        assert_eq!(mgr.hidden_count(), 1);
    }

    #[test]
    fn test_manager_convenience_methods() {
        let mut mgr = NotificationManager::new();
        mgr.info("i");
        mgr.success("s");
        mgr.warn("w");
        mgr.error("e");
        assert_eq!(mgr.active_count(), 4);
    }

    #[test]
    fn test_manager_position() {
        let mgr = NotificationManager::new().with_position(NotificationPosition::BottomRight);
        assert_eq!(mgr.position(), NotificationPosition::BottomRight);
    }

    #[test]
    fn test_manager_get() {
        let mut mgr = NotificationManager::new();
        mgr.push(Notification::info("test"));
        assert!(mgr.get(1).is_some());
        assert!(mgr.get(999).is_none());
    }

    #[test]
    fn test_manager_get_mut() {
        let mut mgr = NotificationManager::new();
        mgr.push(Notification::info("original"));
        if let Some(n) = mgr.get_mut(1) {
            n.message = "modified".into();
        }
        assert_eq!(mgr.get(1).unwrap().message, "modified");
    }

    #[test]
    fn test_manager_find_action() {
        let mut mgr = NotificationManager::new();
        mgr.push(Notification::error("Deleted file").with_undo());
        let found = mgr.find_action("undo");
        assert_eq!(found, Some(1));
        assert!(mgr.find_action("nonexistent").is_none());
    }

    #[test]
    fn test_manager_trigger_action() {
        let mut mgr = NotificationManager::new();
        mgr.push(Notification::error("Deleted").with_undo());
        let result = mgr.trigger_action(1, "undo");
        assert!(result);
        // Should be dismissed after triggering
        assert_eq!(mgr.active_count(), 0);
    }

    #[test]
    fn test_manager_trigger_action_nonexistent() {
        let mut mgr = NotificationManager::new();
        mgr.push(Notification::info("no actions"));
        assert!(!mgr.trigger_action(1, "undo"));
    }

    #[test]
    fn test_manager_render_overlay() {
        let mut mgr = NotificationManager::new();
        mgr.push(Notification::info("Hello"));
        mgr.push(Notification::success("World"));
        let overlay = mgr.render_overlay();
        assert!(overlay.contains("Hello"));
        assert!(overlay.contains("World"));
    }

    #[test]
    fn test_manager_render_overlay_empty() {
        let mgr = NotificationManager::new();
        assert_eq!(mgr.render_overlay(), "");
    }

    #[test]
    fn test_manager_overlay_dimensions() {
        let mut mgr = NotificationManager::new();
        mgr.push(Notification::info("Short"));
        mgr.push(Notification::info("A longer notification message"));
        assert!(mgr.overlay_width() > 10);
        assert!(mgr.overlay_height() >= 2);
    }

    #[test]
    fn test_manager_with_default_duration() {
        let mut mgr = NotificationManager::new()
            .with_default_duration(Duration::from_millis(999));
        mgr.push(Notification::info("test"));
        assert_eq!(mgr.get(1).unwrap().duration, Duration::from_millis(999));
    }

    #[test]
    fn test_manager_hidden_count_no_overflow() {
        let mgr = NotificationManager::new().with_max_visible(5);
        assert_eq!(mgr.hidden_count(), 0);
    }

    #[test]
    fn test_notification_default_position() {
        let pos = NotificationPosition::default();
        assert_eq!(pos, NotificationPosition::TopRight);
    }

    #[test]
    fn test_notification_action_constructors() {
        let a = NotificationAction::new("Custom", "custom_id");
        assert_eq!(a.label, "Custom");
        assert_eq!(a.action_id, "custom_id");

        let d = NotificationAction::dismiss();
        assert_eq!(d.label, "Dismiss");
        assert_eq!(d.action_id, "dismiss");
    }

    #[test]
    fn test_notification_multiple_actions() {
        let n = Notification::error("Problem")
            .with_undo()
            .with_retry();
        assert_eq!(n.actions.len(), 2);
        let rendered = n.render();
        assert!(rendered.contains("[Undo]"));
        assert!(rendered.contains("[Retry]"));
    }

    #[test]
    fn test_manager_newest_first() {
        let mut mgr = NotificationManager::new().with_newest_first(true).with_max_visible(2);
        mgr.push(Notification::info("first"));
        mgr.push(Notification::info("second"));
        mgr.push(Notification::info("third"));
        let active = mgr.active();
        // With newest_first and max_visible=2, we should see the 2 most recent
        assert_eq!(active.len(), 2);
    }
}
