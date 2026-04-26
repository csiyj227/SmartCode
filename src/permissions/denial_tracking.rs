//! Permission denial tracking.
//!
//! Tracks user permission denials including consecutive denial detection,
//! tool-level statistics, time window analysis, configurable thresholds,
//! pattern detection, and session rule suggestions.

use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Configurable thresholds for denial tracking behavior.
#[derive(Debug, Clone)]
pub struct DenialThresholds {
    /// Maximum consecutive denials before suggesting mode change.
    pub max_consecutive: usize,
    /// Maximum denials per tool before warning.
    pub max_per_tool: usize,
    /// Time window for rate-based analysis.
    pub rate_window: Duration,
    /// Maximum denials within the rate window.
    pub max_in_window: usize,
    /// Number of same-tool denials to trigger a session rule suggestion.
    pub session_rule_threshold: usize,
}

impl Default for DenialThresholds {
    fn default() -> Self {
        Self {
            max_consecutive: 5,
            max_per_tool: 10,
            rate_window: Duration::from_secs(300), // 5 minutes
            max_in_window: 8,
            session_rule_threshold: 3,
        }
    }
}

/// A single denial event record with full context.
#[derive(Debug, Clone)]
pub struct DenialEvent {
    pub tool_name: String,
    pub timestamp: Instant,
    pub reason: String,
    pub user_message: String,
    /// Monotonic sequence number for ordering.
    pub sequence: u64,
}

/// Suggested action based on denial patterns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DenialSuggestion {
    /// Suggest creating a session rule to auto-deny this tool.
    SessionRule { tool_name: String, denial_count: usize },
    /// Suggest switching permission mode entirely.
    ModeChange { consecutive: usize },
    /// Suggest switching due to high rate.
    RateWarning { count: usize, window_secs: u64 },
    /// Suggest reviewing tool permissions (specific tool threshold exceeded).
    ReviewTool { tool_name: String, denial_count: usize },
}

impl std::fmt::Display for DenialSuggestion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SessionRule { tool_name, denial_count } => write!(
                f, "Tool '{}' has been denied {} times. Consider adding a session rule to auto-deny it.",
                tool_name, denial_count
            ),
            Self::ModeChange { consecutive } => write!(
                f, "You have denied {} consecutive permission requests. Consider switching to approved mode with /permissions approved.",
                consecutive
            ),
            Self::RateWarning { count, window_secs } => write!(
                f, "You have denied {} requests in the last {} seconds. Consider switching to a less restrictive mode.",
                count, window_secs
            ),
            Self::ReviewTool { tool_name, denial_count } => write!(
                f, "Tool '{}' has been denied {} times total. Consider reviewing its permissions.",
                tool_name, denial_count
            ),
        }
    }
}

/// Per-tool denial statistics.
#[derive(Debug, Clone, Default)]
pub struct ToolDenialStats {
    pub total_denials: usize,
    pub consecutive_denials: usize,
    pub last_denial_sequence: u64,
    pub reasons: Vec<String>,
}

/// Denial tracker with comprehensive pattern detection.
#[derive(Debug, Clone)]
pub struct DenialTracker {
    consecutive: usize,
    total: usize,
    /// Per-tool denial statistics.
    tool_stats: HashMap<String, ToolDenialStats>,
    /// Configurable thresholds.
    thresholds: DenialThresholds,
    /// Recent denial events for rate-based analysis.
    recent_events: Vec<DenialEvent>,
    /// Total approvals tracked.
    total_approvals: usize,
    /// Monotonic sequence counter.
    next_sequence: u64,
    /// Auto-approved tool count (for tools with session rules).
    auto_approved_count: usize,
}

impl DenialTracker {
    pub fn new() -> Self {
        Self {
            consecutive: 0,
            total: 0,
            tool_stats: HashMap::new(),
            thresholds: DenialThresholds::default(),
            recent_events: Vec::new(),
            total_approvals: 0,
            next_sequence: 1,
            auto_approved_count: 0,
        }
    }

    /// Create a tracker with custom thresholds.
    pub fn with_thresholds(thresholds: DenialThresholds) -> Self {
        Self {
            consecutive: 0,
            total: 0,
            tool_stats: HashMap::new(),
            thresholds,
            recent_events: Vec::new(),
            total_approvals: 0,
            next_sequence: 1,
            auto_approved_count: 0,
        }
    }

    /// Get the current thresholds.
    pub fn thresholds(&self) -> &DenialThresholds {
        &self.thresholds
    }

    /// Update the thresholds.
    pub fn set_thresholds(&mut self, thresholds: DenialThresholds) {
        self.thresholds = thresholds;
    }

    /// Record a denial with full context.
    pub fn record_denial_with_context(
        &mut self,
        tool_name: &str,
        reason: &str,
        user_message: &str,
    ) {
        let seq = self.next_sequence;
        self.next_sequence += 1;
        self.consecutive += 1;
        self.total += 1;

        // Update per-tool stats
        let stats = self.tool_stats.entry(tool_name.to_string()).or_default();
        stats.total_denials += 1;
        stats.consecutive_denials += 1;
        stats.last_denial_sequence = seq;
        if !reason.is_empty() {
            stats.reasons.push(reason.to_string());
        }

        self.recent_events.push(DenialEvent {
            tool_name: tool_name.to_string(),
            timestamp: Instant::now(),
            reason: reason.to_string(),
            user_message: user_message.to_string(),
            sequence: seq,
        });
    }

    /// Record a simple denial (backward compatible).
    pub fn record_denial(&mut self, tool_name: &str) {
        self.record_denial_with_context(tool_name, "", "");
    }

    /// Record an approval (resets consecutive count).
    pub fn record_approval(&mut self) {
        self.consecutive = 0;
        self.total_approvals += 1;
        // Reset consecutive per-tool counts
        for stats in self.tool_stats.values_mut() {
            stats.consecutive_denials = 0;
        }
    }

    /// Record an auto-approved action.
    pub fn record_auto_approval(&mut self) {
        self.auto_approved_count += 1;
    }

    /// Consecutive denials count.
    pub fn consecutive_denials(&self) -> usize {
        self.consecutive
    }

    /// Total denials count.
    pub fn total_denials(&self) -> usize {
        self.total
    }

    /// Total approvals count.
    pub fn total_approvals(&self) -> usize {
        self.total_approvals
    }

    /// Auto-approved count.
    pub fn auto_approved_count(&self) -> usize {
        self.auto_approved_count
    }

    /// Get denials count for a specific tool.
    pub fn tool_denial_count(&self, tool_name: &str) -> usize {
        self.tool_stats.get(tool_name).map(|s| s.total_denials).unwrap_or(0)
    }

    /// Get consecutive denials for a specific tool.
    pub fn tool_consecutive_denials(&self, tool_name: &str) -> usize {
        self.tool_stats.get(tool_name).map(|s| s.consecutive_denials).unwrap_or(0)
    }

    /// Get all tool denial counts.
    pub fn all_tool_denials(&self) -> &HashMap<String, ToolDenialStats> {
        &self.tool_stats
    }

    /// Get denial count map (tool -> count) for simpler access.
    pub fn tool_denial_counts(&self) -> HashMap<String, usize> {
        self.tool_stats.iter().map(|(k, v)| (k.clone(), v.total_denials)).collect()
    }

    /// Count denials within the configured time window.
    pub fn denials_in_window(&self) -> usize {
        let cutoff = Instant::now() - self.thresholds.rate_window;
        self.recent_events
            .iter()
            .filter(|e| e.timestamp >= cutoff)
            .count()
    }

    /// Count denials for a specific tool within the time window.
    pub fn tool_denials_in_window(&self, tool_name: &str) -> usize {
        let cutoff = Instant::now() - self.thresholds.rate_window;
        self.recent_events
            .iter()
            .filter(|e| e.timestamp >= cutoff && e.tool_name == tool_name)
            .count()
    }

    /// Check if the denial rate is excessive.
    pub fn is_rate_exceeded(&self) -> bool {
        self.denials_in_window() >= self.thresholds.max_in_window
    }

    /// Check if a specific tool has been denied too many times.
    pub fn is_tool_threshold_exceeded(&self, tool_name: &str) -> bool {
        self.tool_denial_count(tool_name) >= self.thresholds.max_per_tool
    }

    /// Whether we should suggest a mode change.
    pub fn should_suggest_mode_change(&self) -> bool {
        self.consecutive >= self.thresholds.max_consecutive || self.is_rate_exceeded()
    }

    /// Detect patterns and return suggestions.
    pub fn detect_patterns(&self) -> Vec<DenialSuggestion> {
        let mut suggestions = Vec::new();

        // Check for mode change suggestion
        if self.consecutive >= self.thresholds.max_consecutive {
            suggestions.push(DenialSuggestion::ModeChange {
                consecutive: self.consecutive,
            });
        }

        // Check for rate warning
        if self.is_rate_exceeded() {
            suggestions.push(DenialSuggestion::RateWarning {
                count: self.denials_in_window(),
                window_secs: self.thresholds.rate_window.as_secs(),
            });
        }

        // Check for session rule suggestions (same tool denied N times consecutively)
        for (tool_name, stats) in &self.tool_stats {
            if stats.consecutive_denials >= self.thresholds.session_rule_threshold {
                suggestions.push(DenialSuggestion::SessionRule {
                    tool_name: tool_name.clone(),
                    denial_count: stats.consecutive_denials,
                });
            }
            if stats.total_denials >= self.thresholds.max_per_tool {
                suggestions.push(DenialSuggestion::ReviewTool {
                    tool_name: tool_name.clone(),
                    denial_count: stats.total_denials,
                });
            }
        }

        suggestions
    }

    /// Get the most denied tool.
    pub fn most_denied_tool(&self) -> Option<(&str, usize)> {
        self.tool_stats.iter()
            .max_by_key(|(_, stats)| stats.total_denials)
            .map(|(name, stats)| (name.as_str(), stats.total_denials))
    }

    /// Get the top N most denied tools.
    pub fn top_denied_tools(&self, n: usize) -> Vec<(String, usize)> {
        let mut tools: Vec<(String, usize)> = self.tool_stats.iter()
            .map(|(name, stats)| (name.clone(), stats.total_denials))
            .collect();
        tools.sort_by(|a, b| b.1.cmp(&a.1));
        tools.truncate(n);
        tools
    }

    /// Compute the denial rate (denials / (denials + approvals)).
    pub fn denial_rate(&self) -> f64 {
        let total_decisions = self.total + self.total_approvals;
        if total_decisions == 0 {
            return 0.0;
        }
        self.total as f64 / total_decisions as f64
    }

    /// Reset all state.
    pub fn reset(&mut self) {
        self.consecutive = 0;
        self.total = 0;
        self.tool_stats.clear();
        self.recent_events.clear();
        self.total_approvals = 0;
        self.auto_approved_count = 0;
        // Keep sequence counter monotonic; do not reset
    }

    /// Prune old events outside the rate window.
    pub fn prune_old_events(&mut self) {
        let cutoff = Instant::now() - self.thresholds.rate_window;
        self.recent_events.retain(|e| e.timestamp >= cutoff);
    }

    /// Get the most recent denial events (up to n).
    pub fn recent_denials(&self, n: usize) -> Vec<&DenialEvent> {
        let start = self.recent_events.len().saturating_sub(n);
        self.recent_events[start..].iter().collect()
    }

    /// Get reasons for a specific tool's denials.
    pub fn tool_denial_reasons(&self, tool_name: &str) -> Vec<&str> {
        self.tool_stats.get(tool_name)
            .map(|s| s.reasons.iter().map(|r| r.as_str()).collect())
            .unwrap_or_default()
    }

    /// Format a suggestion message (backward compatible).
    pub fn suggestion_message(&self) -> Option<String> {
        if self.consecutive >= self.thresholds.max_consecutive {
            Some(format!(
                "You have denied {} consecutive permission requests. Consider switching to approved mode with /permissions approved.",
                self.consecutive
            ))
        } else if self.is_rate_exceeded() {
            Some(format!(
                "You have denied {} requests in the last {} seconds. Consider switching to a less restrictive mode.",
                self.denials_in_window(),
                self.thresholds.rate_window.as_secs()
            ))
        } else {
            None
        }
    }

    /// Get a comprehensive summary of the denial state.
    pub fn summary(&self) -> DenialSummary {
        DenialSummary {
            consecutive: self.consecutive,
            total: self.total,
            total_approvals: self.total_approvals,
            auto_approved: self.auto_approved_count,
            in_window: self.denials_in_window(),
            most_denied: self.most_denied_tool()
                .map(|(name, count)| (name.to_string(), count)),
            denial_rate: self.denial_rate(),
            should_suggest: self.should_suggest_mode_change(),
            suggestions: self.detect_patterns(),
        }
    }
}

/// Comprehensive summary of the denial tracking state.
#[derive(Debug, Clone)]
pub struct DenialSummary {
    pub consecutive: usize,
    pub total: usize,
    pub total_approvals: usize,
    pub auto_approved: usize,
    pub in_window: usize,
    pub most_denied: Option<(String, usize)>,
    pub denial_rate: f64,
    pub should_suggest: bool,
    pub suggestions: Vec<DenialSuggestion>,
}

impl Default for DenialTracker {
    fn default() -> Self { Self::new() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new() {
        let tracker = DenialTracker::new();
        assert_eq!(tracker.consecutive_denials(), 0);
        assert_eq!(tracker.total_denials(), 0);
        assert_eq!(tracker.total_approvals(), 0);
        assert_eq!(tracker.auto_approved_count(), 0);
    }

    #[test]
    fn test_record_denial() {
        let mut tracker = DenialTracker::new();
        tracker.record_denial("Bash");
        tracker.record_denial("Bash");
        assert_eq!(tracker.consecutive_denials(), 2);
        assert_eq!(tracker.total_denials(), 2);
    }

    #[test]
    fn test_record_denial_with_context() {
        let mut tracker = DenialTracker::new();
        tracker.record_denial_with_context("Bash", "unsafe command", "rm -rf");
        assert_eq!(tracker.total_denials(), 1);
        let reasons = tracker.tool_denial_reasons("Bash");
        assert_eq!(reasons, vec!["unsafe command"]);
    }

    #[test]
    fn test_approval_resets_consecutive() {
        let mut tracker = DenialTracker::new();
        tracker.record_denial("Bash");
        tracker.record_denial("Bash");
        tracker.record_approval();
        assert_eq!(tracker.consecutive_denials(), 0);
        assert_eq!(tracker.total_denials(), 2);
        assert_eq!(tracker.total_approvals(), 1);
    }

    #[test]
    fn test_approval_resets_tool_consecutive() {
        let mut tracker = DenialTracker::new();
        tracker.record_denial("Bash");
        tracker.record_denial("Bash");
        assert_eq!(tracker.tool_consecutive_denials("Bash"), 2);
        tracker.record_approval();
        assert_eq!(tracker.tool_consecutive_denials("Bash"), 0);
    }

    #[test]
    fn test_auto_approval() {
        let mut tracker = DenialTracker::new();
        tracker.record_auto_approval();
        tracker.record_auto_approval();
        assert_eq!(tracker.auto_approved_count(), 2);
    }

    #[test]
    fn test_should_suggest_mode_change() {
        let mut tracker = DenialTracker::new();
        for _ in 0..5 {
            tracker.record_denial("Bash");
        }
        assert!(tracker.should_suggest_mode_change());
    }

    #[test]
    fn test_most_denied_tool() {
        let mut tracker = DenialTracker::new();
        tracker.record_denial("Bash");
        tracker.record_denial("Bash");
        tracker.record_denial("Write");
        assert_eq!(tracker.most_denied_tool(), Some(("Bash", 2)));
    }

    #[test]
    fn test_top_denied_tools() {
        let mut tracker = DenialTracker::new();
        tracker.record_denial("Bash");
        tracker.record_denial("Bash");
        tracker.record_denial("Bash");
        tracker.record_denial("Write");
        tracker.record_denial("Write");
        tracker.record_denial("Read");
        let top = tracker.top_denied_tools(2);
        assert_eq!(top.len(), 2);
        assert_eq!(top[0].0, "Bash");
        assert_eq!(top[0].1, 3);
        assert_eq!(top[1].0, "Write");
        assert_eq!(top[1].1, 2);
    }

    #[test]
    fn test_suggestion_message() {
        let mut tracker = DenialTracker::new();
        assert!(tracker.suggestion_message().is_none());
        for _ in 0..5 {
            tracker.record_denial("Bash");
        }
        assert!(tracker.suggestion_message().is_some());
    }

    #[test]
    fn test_reset() {
        let mut tracker = DenialTracker::new();
        tracker.record_denial("Bash");
        tracker.record_approval();
        tracker.record_auto_approval();
        tracker.reset();
        assert_eq!(tracker.consecutive_denials(), 0);
        assert_eq!(tracker.total_denials(), 0);
        assert_eq!(tracker.total_approvals(), 0);
        assert_eq!(tracker.auto_approved_count(), 0);
    }

    #[test]
    fn test_custom_thresholds() {
        let thresholds = DenialThresholds {
            max_consecutive: 3,
            max_per_tool: 5,
            rate_window: Duration::from_secs(60),
            max_in_window: 4,
            session_rule_threshold: 2,
        };
        let mut tracker = DenialTracker::with_thresholds(thresholds);
        tracker.record_denial("Bash");
        tracker.record_denial("Bash");
        assert!(!tracker.should_suggest_mode_change());
        tracker.record_denial("Bash");
        assert!(tracker.should_suggest_mode_change());
    }

    #[test]
    fn test_set_thresholds() {
        let mut tracker = DenialTracker::new();
        assert_eq!(tracker.thresholds().max_consecutive, 5);
        let new_thresholds = DenialThresholds {
            max_consecutive: 10,
            ..Default::default()
        };
        tracker.set_thresholds(new_thresholds);
        assert_eq!(tracker.thresholds().max_consecutive, 10);
    }

    #[test]
    fn test_tool_denial_count() {
        let mut tracker = DenialTracker::new();
        tracker.record_denial("Bash");
        tracker.record_denial("Bash");
        tracker.record_denial("Write");
        assert_eq!(tracker.tool_denial_count("Bash"), 2);
        assert_eq!(tracker.tool_denial_count("Write"), 1);
        assert_eq!(tracker.tool_denial_count("Read"), 0);
    }

    #[test]
    fn test_is_tool_threshold_exceeded() {
        let thresholds = DenialThresholds {
            max_per_tool: 3,
            ..Default::default()
        };
        let mut tracker = DenialTracker::with_thresholds(thresholds);
        tracker.record_denial("Bash");
        tracker.record_denial("Bash");
        assert!(!tracker.is_tool_threshold_exceeded("Bash"));
        tracker.record_denial("Bash");
        assert!(tracker.is_tool_threshold_exceeded("Bash"));
        assert!(!tracker.is_tool_threshold_exceeded("Write"));
    }

    #[test]
    fn test_tool_denial_counts() {
        let mut tracker = DenialTracker::new();
        tracker.record_denial("Bash");
        tracker.record_denial("Write");
        tracker.record_denial("Bash");
        let counts = tracker.tool_denial_counts();
        assert_eq!(counts.len(), 2);
        assert_eq!(counts["Bash"], 2);
        assert_eq!(counts["Write"], 1);
    }

    #[test]
    fn test_denials_in_window() {
        let mut tracker = DenialTracker::new();
        tracker.record_denial("Bash");
        tracker.record_denial("Bash");
        assert_eq!(tracker.denials_in_window(), 2);
    }

    #[test]
    fn test_tool_denials_in_window() {
        let mut tracker = DenialTracker::new();
        tracker.record_denial("Bash");
        tracker.record_denial("Write");
        tracker.record_denial("Bash");
        assert_eq!(tracker.tool_denials_in_window("Bash"), 2);
        assert_eq!(tracker.tool_denials_in_window("Write"), 1);
    }

    #[test]
    fn test_rate_exceeded() {
        let thresholds = DenialThresholds {
            max_in_window: 3,
            rate_window: Duration::from_secs(300),
            ..Default::default()
        };
        let mut tracker = DenialTracker::with_thresholds(thresholds);
        tracker.record_denial("Bash");
        tracker.record_denial("Write");
        assert!(!tracker.is_rate_exceeded());
        tracker.record_denial("Bash");
        assert!(tracker.is_rate_exceeded());
    }

    #[test]
    fn test_rate_triggers_suggestion() {
        let thresholds = DenialThresholds {
            max_consecutive: 100,
            max_in_window: 2,
            rate_window: Duration::from_secs(300),
            ..Default::default()
        };
        let mut tracker = DenialTracker::with_thresholds(thresholds);
        tracker.record_denial("Bash");
        assert!(!tracker.should_suggest_mode_change());
        tracker.record_denial("Bash");
        assert!(tracker.should_suggest_mode_change());
        let msg = tracker.suggestion_message().unwrap();
        assert!(msg.contains("300 seconds"));
    }

    #[test]
    fn test_denial_rate() {
        let mut tracker = DenialTracker::new();
        tracker.record_denial("Bash");
        tracker.record_denial("Bash");
        tracker.record_approval();
        tracker.record_approval();
        // 2 denials, 2 approvals -> rate = 0.5
        assert!((tracker.denial_rate() - 0.5).abs() < f64::EPSILON);
    }

    #[test]
    fn test_denial_rate_no_decisions() {
        let tracker = DenialTracker::new();
        assert!((tracker.denial_rate() - 0.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_detect_patterns_session_rule() {
        let thresholds = DenialThresholds {
            session_rule_threshold: 3,
            max_consecutive: 100,
            max_per_tool: 100,
            ..Default::default()
        };
        let mut tracker = DenialTracker::with_thresholds(thresholds);
        tracker.record_denial("Bash");
        tracker.record_denial("Bash");
        tracker.record_denial("Bash");
        let suggestions = tracker.detect_patterns();
        assert!(suggestions.iter().any(|s| matches!(s, DenialSuggestion::SessionRule { tool_name, .. } if tool_name == "Bash")));
    }

    #[test]
    fn test_detect_patterns_mode_change() {
        let mut tracker = DenialTracker::new();
        for _ in 0..5 {
            tracker.record_denial("Bash");
        }
        let suggestions = tracker.detect_patterns();
        assert!(suggestions.iter().any(|s| matches!(s, DenialSuggestion::ModeChange { .. })));
    }

    #[test]
    fn test_detect_patterns_review_tool() {
        let thresholds = DenialThresholds {
            max_per_tool: 3,
            max_consecutive: 100,
            session_rule_threshold: 100,
            ..Default::default()
        };
        let mut tracker = DenialTracker::with_thresholds(thresholds);
        tracker.record_denial("Bash");
        tracker.record_denial("Bash");
        tracker.record_denial("Bash");
        let suggestions = tracker.detect_patterns();
        assert!(suggestions.iter().any(|s| matches!(s, DenialSuggestion::ReviewTool { tool_name, .. } if tool_name == "Bash")));
    }

    #[test]
    fn test_summary() {
        let mut tracker = DenialTracker::new();
        tracker.record_denial("Bash");
        tracker.record_denial("Bash");
        tracker.record_denial("Write");
        tracker.record_approval();
        let summary = tracker.summary();
        assert_eq!(summary.consecutive, 0); // reset by approval
        assert_eq!(summary.total, 3);
        assert_eq!(summary.total_approvals, 1);
        assert_eq!(summary.in_window, 3);
        assert!((summary.denial_rate - 0.75).abs() < f64::EPSILON);
    }

    #[test]
    fn test_prune_old_events() {
        let mut tracker = DenialTracker::new();
        tracker.record_denial("Bash");
        tracker.record_denial("Write");
        tracker.prune_old_events();
        assert_eq!(tracker.denials_in_window(), 2);
    }

    #[test]
    fn test_recent_denials() {
        let mut tracker = DenialTracker::new();
        tracker.record_denial("Bash");
        tracker.record_denial("Write");
        tracker.record_denial("Read");
        let recent = tracker.recent_denials(2);
        assert_eq!(recent.len(), 2);
        assert_eq!(recent[0].tool_name, "Write");
        assert_eq!(recent[1].tool_name, "Read");
    }

    #[test]
    fn test_default_thresholds() {
        let thresholds = DenialThresholds::default();
        assert_eq!(thresholds.max_consecutive, 5);
        assert_eq!(thresholds.max_per_tool, 10);
        assert_eq!(thresholds.rate_window, Duration::from_secs(300));
        assert_eq!(thresholds.max_in_window, 8);
        assert_eq!(thresholds.session_rule_threshold, 3);
    }

    #[test]
    fn test_denial_suggestion_display() {
        let s = DenialSuggestion::SessionRule {
            tool_name: "Bash".to_string(),
            denial_count: 3,
        };
        let display = s.to_string();
        assert!(display.contains("Bash"));
        assert!(display.contains("3 times"));

        let s = DenialSuggestion::ModeChange { consecutive: 5 };
        assert!(s.to_string().contains("5 consecutive"));

        let s = DenialSuggestion::RateWarning { count: 8, window_secs: 300 };
        assert!(s.to_string().contains("300 seconds"));

        let s = DenialSuggestion::ReviewTool { tool_name: "Write".to_string(), denial_count: 10 };
        assert!(s.to_string().contains("Write"));
    }

    #[test]
    fn test_tool_denial_reasons() {
        let mut tracker = DenialTracker::new();
        tracker.record_denial_with_context("Bash", "unsafe", "rm -rf /");
        tracker.record_denial_with_context("Bash", "risky", "sudo something");
        let reasons = tracker.tool_denial_reasons("Bash");
        assert_eq!(reasons, vec!["unsafe", "risky"]);
        assert!(tracker.tool_denial_reasons("Write").is_empty());
    }

    #[test]
    fn test_sequence_numbers_monotonic() {
        let mut tracker = DenialTracker::new();
        tracker.record_denial("A");
        tracker.record_denial("B");
        tracker.record_denial("C");
        let events: Vec<u64> = tracker.recent_events.iter().map(|e| e.sequence).collect();
        assert_eq!(events, vec![1, 2, 3]);
    }

    #[test]
    fn test_reset_preserves_sequence() {
        let mut tracker = DenialTracker::new();
        tracker.record_denial("A");
        tracker.record_denial("B");
        tracker.reset();
        tracker.record_denial("C");
        // Sequence should not reset
        assert_eq!(tracker.recent_events[0].sequence, 3);
    }

    #[test]
    fn test_denial_suggestion_equality() {
        let a = DenialSuggestion::ModeChange { consecutive: 5 };
        let b = DenialSuggestion::ModeChange { consecutive: 5 };
        let c = DenialSuggestion::ModeChange { consecutive: 3 };
        assert_eq!(a, b);
        assert_ne!(a, c);
    }
}
