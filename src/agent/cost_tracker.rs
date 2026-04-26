//! Per-agent cost tracking.
//!
//! `AgentCostTracker` wraps budget enforcement scoped to a single agent,
//! tracking token usage, computing costs, and providing auto-stop hooks
//! when the budget is exceeded.

use super::budget::{BudgetStatus, ExecutionBudget, ModelCostRates};

/// Per-agent cost tracker that wraps an `ExecutionBudget`
/// and provides higher-level convenience methods.
#[derive(Debug, Clone)]
pub struct AgentCostTracker {
    /// The underlying budget tracker.
    budget: ExecutionBudget,
    /// Agent identifier (for logging and debugging).
    agent_id: String,
    /// Whether auto-stop has been triggered.
    auto_stopped: bool,
}

impl AgentCostTracker {
    /// Create a new tracker for an agent with a given budget.
    pub fn new(agent_id: String, budget_usd: Option<f64>, model: &str) -> Self {
        Self {
            budget: ExecutionBudget::new(budget_usd, model),
            agent_id,
            auto_stopped: false,
        }
    }

    /// Create an unlimited tracker (no budget cap).
    pub fn unlimited(agent_id: String, model: &str) -> Self {
        Self::new(agent_id, None, model)
    }

    /// Get the agent ID.
    pub fn agent_id(&self) -> &str {
        &self.agent_id
    }

    /// Record token usage from an API call.
    ///
    /// Returns the `BudgetStatus` after recording.
    pub fn record_usage(
        &mut self,
        input_tokens: u64,
        output_tokens: u64,
        cached_tokens: u64,
    ) -> BudgetStatus {
        self.budget
            .record_usage(input_tokens, output_tokens, cached_tokens);
        let status = self.budget.check_status();

        if status.should_stop() && !self.auto_stopped {
            self.auto_stopped = true;
            tracing::warn!(
                "Agent '{}' budget exceeded: {}",
                self.agent_id,
                self.budget.summary()
            );
        }

        status
    }

    /// Get the total cost incurred so far (USD).
    pub fn total_cost(&self) -> f64 {
        self.budget.total_cost()
    }

    /// Whether the agent has exceeded its budget.
    pub fn is_over_budget(&self) -> bool {
        self.budget.check_status().should_stop()
    }

    /// Get the remaining budget in USD. Returns `None` if unlimited.
    pub fn remaining_budget(&self) -> Option<f64> {
        self.budget.remaining()
    }

    /// Get the current budget status.
    pub fn status(&self) -> BudgetStatus {
        self.budget.check_status()
    }

    /// Whether auto-stop has been triggered.
    pub fn was_auto_stopped(&self) -> bool {
        self.auto_stopped
    }

    /// Get total input tokens.
    pub fn input_tokens(&self) -> u64 {
        self.budget.total_input_tokens
    }

    /// Get total output tokens.
    pub fn output_tokens(&self) -> u64 {
        self.budget.total_output_tokens
    }

    /// Get total tokens (input + output).
    pub fn total_tokens(&self) -> u64 {
        self.budget.total_tokens()
    }

    /// Get number of API calls made.
    pub fn api_call_count(&self) -> u32 {
        self.budget.api_call_count
    }

    /// Get the budget limit in USD.
    pub fn budget_limit(&self) -> Option<f64> {
        self.budget.limit_usd
    }

    /// Get the cost rates being used.
    pub fn rates(&self) -> &ModelCostRates {
        &self.budget.rates
    }

    /// Human-readable summary string.
    pub fn summary(&self) -> String {
        format!("[{}] {}", self.agent_id, self.budget.summary())
    }

    /// Get a reference to the underlying ExecutionBudget.
    pub fn inner_budget(&self) -> &ExecutionBudget {
        &self.budget
    }

    /// Reset the tracker (clear usage, keep budget limit).
    pub fn reset(&mut self) {
        let limit = self.budget.limit_usd;
        let model_rates = self.budget.rates.clone();
        self.budget = ExecutionBudget::new(limit, "");
        self.budget.rates = model_rates;
        self.auto_stopped = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_tracker() {
        let tracker = AgentCostTracker::new("test-agent".into(), Some(1.0), "smartcode-3-opus");
        assert_eq!(tracker.agent_id(), "test-agent");
        assert_eq!(tracker.total_cost(), 0.0);
        assert!(!tracker.is_over_budget());
        assert!(!tracker.was_auto_stopped());
        assert_eq!(tracker.budget_limit(), Some(1.0));
        assert_eq!(tracker.api_call_count(), 0);
        assert_eq!(tracker.total_tokens(), 0);
    }

    #[test]
    fn test_unlimited_tracker() {
        let tracker = AgentCostTracker::unlimited("agent-u".into(), "smartcode-3-haiku");
        assert!(tracker.budget_limit().is_none());
        assert!(tracker.remaining_budget().is_none());
        assert!(!tracker.is_over_budget());
        assert_eq!(tracker.status(), BudgetStatus::Ok);
    }

    #[test]
    fn test_record_usage() {
        let mut tracker = AgentCostTracker::new("a".into(), Some(10.0), "smartcode-3-opus");
        let status = tracker.record_usage(1000, 500, 0);
        assert_eq!(status, BudgetStatus::Ok);
        assert!(tracker.total_cost() > 0.0);
        assert_eq!(tracker.input_tokens(), 1000);
        assert_eq!(tracker.output_tokens(), 500);
        assert_eq!(tracker.total_tokens(), 1500);
        assert_eq!(tracker.api_call_count(), 1);
    }

    #[test]
    fn test_record_usage_accumulates() {
        let mut tracker = AgentCostTracker::new("a".into(), Some(10.0), "smartcode-3-opus");
        tracker.record_usage(100, 50, 0);
        tracker.record_usage(200, 100, 0);
        assert_eq!(tracker.input_tokens(), 300);
        assert_eq!(tracker.output_tokens(), 150);
        assert_eq!(tracker.api_call_count(), 2);
    }

    #[test]
    fn test_is_over_budget() {
        let mut tracker = AgentCostTracker::new("a".into(), Some(0.0001), "smartcode-3-opus");
        // Spend way more than budget
        tracker.record_usage(100_000, 100_000, 0);
        assert!(tracker.is_over_budget());
        assert!(tracker.was_auto_stopped());
    }

    #[test]
    fn test_remaining_budget() {
        let mut tracker = AgentCostTracker::new("a".into(), Some(1.0), "smartcode-3-opus");
        let r1 = tracker.remaining_budget().unwrap();
        assert!((r1 - 1.0).abs() < 0.001);

        tracker.record_usage(100_000, 10_000, 0);
        let r2 = tracker.remaining_budget().unwrap();
        assert!(r2 < r1);
        assert!(r2 > 0.0);
    }

    #[test]
    fn test_summary_contains_agent_id() {
        let tracker = AgentCostTracker::new("my-agent".into(), Some(5.0), "smartcode-3-opus");
        let summary = tracker.summary();
        assert!(summary.contains("my-agent"));
        assert!(summary.contains("$"));
    }

    #[test]
    fn test_reset() {
        let mut tracker = AgentCostTracker::new("a".into(), Some(0.0001), "smartcode-3-opus");
        tracker.record_usage(100_000, 100_000, 0);
        assert!(tracker.is_over_budget());
        assert!(tracker.was_auto_stopped());

        tracker.reset();
        assert_eq!(tracker.total_cost(), 0.0);
        assert!(!tracker.is_over_budget());
        assert!(!tracker.was_auto_stopped());
        assert_eq!(tracker.api_call_count(), 0);
    }

    #[test]
    fn test_rates_accessor() {
        let tracker = AgentCostTracker::new("a".into(), None, "smartcode-3-haiku");
        let rates = tracker.rates();
        assert!(rates.input_per_million < 1.0); // haiku is cheaper
    }

    #[test]
    fn test_inner_budget() {
        let tracker = AgentCostTracker::new("a".into(), Some(5.0), "test");
        let budget = tracker.inner_budget();
        assert_eq!(budget.limit_usd, Some(5.0));
    }

    #[test]
    fn test_auto_stop_only_fires_once() {
        let mut tracker = AgentCostTracker::new("a".into(), Some(0.0001), "smartcode-3-opus");
        tracker.record_usage(100_000, 100_000, 0);
        assert!(tracker.was_auto_stopped());

        // Second call should not change auto_stopped (it's already true)
        tracker.record_usage(100_000, 100_000, 0);
        assert!(tracker.was_auto_stopped());
    }

    #[test]
    fn test_budget_status_warning() {
        let mut tracker = AgentCostTracker::new("a".into(), Some(0.001), "smartcode-3-opus");
        // output tokens at $15/M: ~57 tokens = ~$0.000855 → ~85.5% of $0.001
        tracker.record_usage(0, 57, 0);
        let status = tracker.status();
        assert!(
            matches!(status, BudgetStatus::Warning { .. }),
            "Expected Warning, got {:?}",
            status
        );
    }
}
