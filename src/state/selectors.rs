//! State derived selectors.
//!
//! Computed values from [`AppState`] for UI display and logic decisions.

#[allow(unused_imports)]
use super::app_state::{AppState, ModelUsage};
use std::collections::HashMap;

impl AppState {
    // ── Budget / Cost selectors ──

    /// Whether the total cost exceeds the budget.
    pub fn is_over_budget(&self) -> bool {
        match self.max_budget_usd {
            Some(limit) => self.total_cost_usd > limit,
            None => false,
        }
    }

    /// Formatted cost string: "$X.XXXX".
    pub fn formatted_cost(&self) -> String {
        format!("${:.4}", self.total_cost_usd)
    }

    /// Formatted usage summary with tokens and cost.
    pub fn formatted_usage(&self) -> String {
        let input = self.total_input_tokens();
        let output = self.total_output_tokens();
        format!(
            "Tokens: {}in / {}out | Cost: {}",
            format_token_count(input),
            format_token_count(output),
            self.formatted_cost(),
        )
    }

    /// Total cost by model: model name -> cost USD.
    pub fn cost_by_model(&self) -> HashMap<String, f64> {
        self.model_usage.iter().map(|(k, v)| (k.clone(), v.cost_usd)).collect()
    }

    /// Cost incurred since the last compaction.
    pub fn cost_since_compact(&self) -> f64 {
        (self.total_cost_usd - self.cost_at_last_compact).max(0.0)
    }

    /// Formatted cost since compact.
    pub fn formatted_cost_since_compact(&self) -> String {
        format!("${:.4}", self.cost_since_compact())
    }

    /// Budget usage percentage (0-100), or None if no budget set.
    pub fn budget_usage_pct(&self) -> Option<f64> {
        self.max_budget_usd.map(|max| {
            if max <= 0.0 { 100.0 } else { (self.total_cost_usd / max * 100.0).min(100.0) }
        })
    }

    // ── Token selectors ──

    /// Total input tokens across all models (including cache).
    pub fn total_input_tokens(&self) -> u64 {
        self.model_usage.values()
            .map(|u| u.input_tokens + u.cache_read_tokens + u.cache_creation_tokens)
            .sum()
    }

    /// Total output tokens across all models.
    pub fn total_output_tokens(&self) -> u64 {
        self.model_usage.values().map(|u| u.output_tokens).sum()
    }

    /// Total tokens (input + output).
    pub fn total_tokens(&self) -> u64 {
        self.total_input_tokens() + self.total_output_tokens()
    }

    /// Total request count across all models.
    pub fn total_request_count(&self) -> u64 {
        self.model_usage.values().map(|u| u.request_count).sum()
    }

    /// Token usage by model: model name -> (input, output).
    pub fn tokens_by_model(&self) -> HashMap<String, (u64, u64)> {
        self.model_usage.iter().map(|(k, v)| {
            let input = v.input_tokens + v.cache_read_tokens + v.cache_creation_tokens;
            (k.clone(), (input, v.output_tokens))
        }).collect()
    }

    // ── Context selectors ──

    /// Percentage of context window used (0.0 to 100.0).
    pub fn context_usage_pct(&self) -> f64 {
        if self.context_window_tokens == 0 {
            return 0.0;
        }
        (self.context_tokens_used as f64 / self.context_window_tokens as f64 * 100.0).min(100.0)
    }

    /// Tokens remaining in the context window.
    pub fn context_tokens_remaining(&self) -> u64 {
        self.context_window_tokens.saturating_sub(self.context_tokens_used)
    }

    /// Formatted context usage: "5.0k / 200.0k (2.5%)".
    pub fn formatted_context_usage(&self) -> String {
        format!(
            "{} / {} ({:.1}%)",
            format_token_count(self.context_tokens_used),
            format_token_count(self.context_window_tokens),
            self.context_usage_pct(),
        )
    }

    /// Compression ratio: total tokens generated vs context tokens used.
    /// Higher ratio means more efficient context utilization.
    pub fn compression_ratio(&self) -> f64 {
        if self.context_tokens_used == 0 {
            return 0.0;
        }
        self.total_tokens() as f64 / self.context_tokens_used as f64
    }

    // ── Session selectors ──

    /// Session duration in seconds (based on session_start_ms).
    pub fn session_duration_secs(&self, now_ms: u64) -> u64 {
        now_ms.saturating_sub(self.session_start_ms) / 1000
    }

    /// Formatted session duration: "Xh Ym Zs".
    pub fn formatted_session_duration(&self, now_ms: u64) -> String {
        let secs = self.session_duration_secs(now_ms);
        let hours = secs / 3600;
        let mins = (secs % 3600) / 60;
        let sec = secs % 60;
        if hours > 0 {
            format!("{}h {}m {}s", hours, mins, sec)
        } else if mins > 0 {
            format!("{}m {}s", mins, sec)
        } else {
            format!("{}s", sec)
        }
    }

    /// Messages per minute rate.
    pub fn messages_per_minute(&self, now_ms: u64) -> f64 {
        let secs = self.session_duration_secs(now_ms);
        if secs == 0 { return 0.0; }
        self.message_count as f64 / (secs as f64 / 60.0)
    }

    // ── Permission selectors ──

    /// Denied count (total).
    pub fn denied_count(&self) -> usize {
        self.total_denials
    }

    /// Auto-approved count.
    pub fn auto_approved_count_selector(&self) -> usize {
        self.auto_approved_count
    }

    /// Denial rate: denials / (denials + approvals approximation).
    /// Note: true approval count is not tracked in AppState; use message_count as proxy.
    pub fn denial_rate(&self) -> f64 {
        let decisions = self.total_denials + self.auto_approved_count + self.tool_call_count;
        if decisions == 0 { return 0.0; }
        self.total_denials as f64 / decisions as f64
    }

    // ── MCP selectors ──

    /// Names of connected MCP servers.
    pub fn connected_servers(&self) -> &[String] {
        &self.mcp_servers
    }

    /// Count of available tools (approximation: active_tool_count tracks executing).
    pub fn active_tool_count_selector(&self) -> usize {
        self.active_tool_count
    }

    /// Formatted MCP status.
    pub fn formatted_mcp_status(&self) -> String {
        if self.mcp_servers.is_empty() {
            "No MCP servers connected".to_string()
        } else {
            format!("{} server(s): {}", self.mcp_servers.len(), self.mcp_servers.join(", "))
        }
    }

    // ── Status line ──

    /// One-line status summary.
    pub fn status_line(&self) -> String {
        let mut parts = vec![self.model.clone()];
        if self.total_cost_usd > 0.0 {
            parts.push(self.formatted_cost());
        }
        if self.message_count > 0 {
            parts.push(format!("{}msgs", self.message_count));
        }
        if self.plan_mode {
            parts.push("plan".to_string());
        }
        if self.fast_mode {
            parts.push("fast".to_string());
        }
        parts.join(" | ")
    }

    /// Extended status line with more details.
    pub fn extended_status_line(&self, now_ms: u64) -> String {
        let mut parts = vec![self.model.clone()];
        parts.push(self.formatted_cost());
        parts.push(format!("{}msgs", self.message_count));
        parts.push(format!("{}tools", self.tool_call_count));
        parts.push(self.formatted_session_duration(now_ms));
        parts.push(format!("ctx:{:.0}%", self.context_usage_pct()));
        if !self.mcp_servers.is_empty() {
            parts.push(format!("mcp:{}", self.mcp_servers.len()));
        }
        if self.plan_mode { parts.push("plan".to_string()); }
        if self.fast_mode { parts.push("fast".to_string()); }
        parts.join(" | ")
    }
}

/// Format a token count for display (e.g. 1000 -> "1.0k", 1500000 -> "1.5M").
fn format_token_count(count: u64) -> String {
    if count >= 1_000_000 {
        format!("{:.1}M", count as f64 / 1_000_000.0)
    } else if count >= 1_000 {
        format!("{:.1}k", count as f64 / 1_000.0)
    } else {
        format!("{}", count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state_with_usage() -> AppState {
        let mut state = AppState::default();
        state.model_usage.insert("model-a".to_string(), ModelUsage {
            input_tokens: 100, output_tokens: 50, cache_read_tokens: 20,
            cache_creation_tokens: 10, cost_usd: 0.01, request_count: 1,
        });
        state.model_usage.insert("model-b".to_string(), ModelUsage {
            input_tokens: 200, output_tokens: 80, cache_read_tokens: 30,
            cache_creation_tokens: 0, cost_usd: 0.02, request_count: 2,
        });
        state.total_cost_usd = 0.03;
        state
    }

    #[test]
    fn test_is_over_budget() {
        let mut state = AppState::default();
        state.max_budget_usd = Some(1.0);
        state.total_cost_usd = 0.5;
        assert!(!state.is_over_budget());
        state.total_cost_usd = 1.0;
        assert!(!state.is_over_budget());
        state.total_cost_usd = 1.01;
        assert!(state.is_over_budget());
    }

    #[test]
    fn test_is_over_budget_no_limit() {
        let mut state = AppState::default();
        state.total_cost_usd = 999999.0;
        assert!(!state.is_over_budget());
    }

    #[test]
    fn test_formatted_cost() {
        let mut state = AppState::default();
        state.total_cost_usd = 0.0123;
        assert_eq!(state.formatted_cost(), "$0.0123");
        state.total_cost_usd = 1.5;
        assert_eq!(state.formatted_cost(), "$1.5000");
    }

    #[test]
    fn test_total_tokens() {
        let state = state_with_usage();
        // input: (100+20+10) + (200+30+0) = 360
        assert_eq!(state.total_input_tokens(), 360);
        // output: 50 + 80 = 130
        assert_eq!(state.total_output_tokens(), 130);
        // total: 490
        assert_eq!(state.total_tokens(), 490);
    }

    #[test]
    fn test_total_request_count() {
        let state = state_with_usage();
        assert_eq!(state.total_request_count(), 3);
    }

    #[test]
    fn test_cost_by_model() {
        let state = state_with_usage();
        let costs = state.cost_by_model();
        assert!((costs["model-a"] - 0.01).abs() < f64::EPSILON);
        assert!((costs["model-b"] - 0.02).abs() < f64::EPSILON);
    }

    #[test]
    fn test_cost_since_compact() {
        let mut state = AppState::default();
        state.total_cost_usd = 5.0;
        state.cost_at_last_compact = 3.0;
        assert!((state.cost_since_compact() - 2.0).abs() < f64::EPSILON);
        assert_eq!(state.formatted_cost_since_compact(), "$2.0000");
    }

    #[test]
    fn test_budget_usage_pct() {
        let mut state = AppState::default();
        assert!(state.budget_usage_pct().is_none());
        state.max_budget_usd = Some(10.0);
        state.total_cost_usd = 5.0;
        assert!((state.budget_usage_pct().unwrap() - 50.0).abs() < f64::EPSILON);
        state.total_cost_usd = 15.0;
        assert!((state.budget_usage_pct().unwrap() - 100.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_tokens_by_model() {
        let state = state_with_usage();
        let by_model = state.tokens_by_model();
        assert_eq!(by_model["model-a"], (130, 50));
        assert_eq!(by_model["model-b"], (230, 80));
    }

    #[test]
    fn test_context_usage_pct() {
        let mut state = AppState::default();
        state.context_window_tokens = 100_000;
        state.context_tokens_used = 25_000;
        assert!((state.context_usage_pct() - 25.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_context_usage_pct_zero_window() {
        let mut state = AppState::default();
        state.context_window_tokens = 0;
        assert!((state.context_usage_pct() - 0.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_context_tokens_remaining() {
        let mut state = AppState::default();
        state.context_window_tokens = 200_000;
        state.context_tokens_used = 50_000;
        assert_eq!(state.context_tokens_remaining(), 150_000);
    }

    #[test]
    fn test_formatted_context_usage() {
        let mut state = AppState::default();
        state.context_window_tokens = 200_000;
        state.context_tokens_used = 5_000;
        let formatted = state.formatted_context_usage();
        assert!(formatted.contains("5.0k"));
        assert!(formatted.contains("200.0k"));
        assert!(formatted.contains("2.5%"));
    }

    #[test]
    fn test_compression_ratio() {
        let mut state = state_with_usage();
        state.context_tokens_used = 490; // same as total_tokens
        assert!((state.compression_ratio() - 1.0).abs() < f64::EPSILON);
        state.context_tokens_used = 245;
        assert!((state.compression_ratio() - 2.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_compression_ratio_zero() {
        let state = AppState::default();
        assert!((state.compression_ratio() - 0.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_session_duration() {
        let mut state = AppState::default();
        state.session_start_ms = 1000;
        assert_eq!(state.session_duration_secs(61000), 60);
    }

    #[test]
    fn test_formatted_session_duration() {
        let mut state = AppState::default();
        state.session_start_ms = 0;
        assert_eq!(state.formatted_session_duration(30_000), "30s");
        assert_eq!(state.formatted_session_duration(90_000), "1m 30s");
        assert_eq!(state.formatted_session_duration(3_661_000), "1h 1m 1s");
    }

    #[test]
    fn test_messages_per_minute() {
        let mut state = AppState::default();
        state.session_start_ms = 0;
        state.message_count = 60;
        // 60 messages in 60 seconds = 60 per minute
        let rate = state.messages_per_minute(60_000);
        assert!((rate - 60.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_messages_per_minute_zero() {
        let mut state = AppState::default();
        state.session_start_ms = 1000;
        assert!((state.messages_per_minute(1000) - 0.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_denied_count() {
        let mut state = AppState::default();
        state.total_denials = 5;
        assert_eq!(state.denied_count(), 5);
    }

    #[test]
    fn test_auto_approved_count_selector() {
        let mut state = AppState::default();
        state.auto_approved_count = 10;
        assert_eq!(state.auto_approved_count_selector(), 10);
    }

    #[test]
    fn test_denial_rate() {
        let mut state = AppState::default();
        state.total_denials = 2;
        state.tool_call_count = 8;
        state.auto_approved_count = 0;
        // 2 / (2 + 0 + 8) = 0.2
        assert!((state.denial_rate() - 0.2).abs() < f64::EPSILON);
    }

    #[test]
    fn test_denial_rate_zero() {
        let state = AppState::default();
        assert!((state.denial_rate() - 0.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_connected_servers() {
        let mut state = AppState::default();
        state.mcp_servers = vec!["s1".to_string(), "s2".to_string()];
        assert_eq!(state.connected_servers(), &["s1", "s2"]);
    }

    #[test]
    fn test_formatted_mcp_status_empty() {
        let state = AppState::default();
        assert_eq!(state.formatted_mcp_status(), "No MCP servers connected");
    }

    #[test]
    fn test_formatted_mcp_status_with_servers() {
        let mut state = AppState::default();
        state.mcp_servers = vec!["alpha".to_string(), "beta".to_string()];
        let status = state.formatted_mcp_status();
        assert!(status.contains("2 server(s)"));
        assert!(status.contains("alpha"));
        assert!(status.contains("beta"));
    }

    #[test]
    fn test_status_line() {
        let mut state = AppState::new("smartcode-opus-4".into(), "anthropic".into(), "/tmp".into());
        let line = state.status_line();
        assert!(line.contains("smartcode-opus-4"));
        state.total_cost_usd = 0.05;
        state.message_count = 10;
        state.plan_mode = true;
        let line = state.status_line();
        assert!(line.contains("$0.0500"));
        assert!(line.contains("10msgs"));
        assert!(line.contains("plan"));
    }

    #[test]
    fn test_extended_status_line() {
        let mut state = AppState::new("smartcode-opus-4".into(), "p".into(), "/".into());
        state.total_cost_usd = 0.01;
        state.message_count = 5;
        state.tool_call_count = 3;
        state.session_start_ms = 0;
        state.context_tokens_used = 10_000;
        state.context_window_tokens = 200_000;
        state.mcp_servers = vec!["s1".to_string()];
        let line = state.extended_status_line(60_000);
        assert!(line.contains("smartcode-opus-4"));
        assert!(line.contains("5msgs"));
        assert!(line.contains("3tools"));
        assert!(line.contains("1m 0s"));
        assert!(line.contains("ctx:"));
        assert!(line.contains("mcp:1"));
    }

    #[test]
    fn test_format_token_count() {
        assert_eq!(format_token_count(500), "500");
        assert_eq!(format_token_count(1500), "1.5k");
        assert_eq!(format_token_count(1_500_000), "1.5M");
    }

    #[test]
    fn test_active_tool_count_selector() {
        let mut state = AppState::default();
        state.active_tool_count = 3;
        assert_eq!(state.active_tool_count_selector(), 3);
    }

    #[test]
    fn test_formatted_usage() {
        let state = state_with_usage();
        let usage = state.formatted_usage();
        assert!(usage.contains("Tokens:"));
        assert!(usage.contains("Cost:"));
    }

    #[test]
    fn test_budget_usage_pct_zero_budget() {
        let mut state = AppState::default();
        state.max_budget_usd = Some(0.0);
        assert!((state.budget_usage_pct().unwrap() - 100.0).abs() < f64::EPSILON);
    }
}
