//! Budget enforcement for agent execution.
//!
//! Tracks token usage and cost, enforces spending limits,
//! and auto-stops when budget is exceeded. Supports configurable
//! warning thresholds.

use serde::{Deserialize, Serialize};

/// Cost rates per million tokens for different models.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelCostRates {
    /// Cost per million input tokens (USD).
    pub input_per_million: f64,
    /// Cost per million output tokens (USD).
    pub output_per_million: f64,
    /// Cost per million cached input tokens (USD).
    pub cached_input_per_million: f64,
}

impl ModelCostRates {
    /// Default rates for SmartCode models.
    pub fn smartcode_default() -> Self {
        Self {
            input_per_million: 3.0,
            output_per_million: 15.0,
            cached_input_per_million: 0.3,
        }
    }

    /// Rates for a cheaper model tier.
    pub fn smartcode_haiku() -> Self {
        Self {
            input_per_million: 0.25,
            output_per_million: 1.25,
            cached_input_per_million: 0.03,
        }
    }

    /// Lookup rates by model name.
    pub fn for_model(model: &str) -> Self {
        let m = model.to_lowercase();
        if m.contains("haiku") {
            Self::smartcode_haiku()
        } else {
            Self::smartcode_default()
        }
    }

    /// Calculate cost for given token counts.
    pub fn calculate_cost(
        &self,
        input_tokens: u64,
        output_tokens: u64,
        cached_tokens: u64,
    ) -> f64 {
        let input_cost = (input_tokens as f64) * self.input_per_million / 1_000_000.0;
        let output_cost = (output_tokens as f64) * self.output_per_million / 1_000_000.0;
        let cached_cost = (cached_tokens as f64) * self.cached_input_per_million / 1_000_000.0;
        input_cost + output_cost + cached_cost
    }

    /// Calculate how much USD was saved by using cached tokens instead of full-price input tokens.
    ///
    /// Savings = cached_tokens * (input_per_million - cached_input_per_million) / 1_000_000
    pub fn cache_savings_usd(&self, cached_tokens: u64) -> f64 {
        let savings_per_million = self.input_per_million - self.cached_input_per_million;
        (cached_tokens as f64) * savings_per_million / 1_000_000.0
    }
}

/// Budget warning thresholds.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BudgetThresholds {
    /// Percentage at which to warn (0.0 - 1.0). Default 0.8 (80%).
    pub warning_pct: f64,
    /// Percentage at which to send critical warning. Default 0.95 (95%).
    pub critical_pct: f64,
}

impl Default for BudgetThresholds {
    fn default() -> Self {
        Self {
            warning_pct: 0.80,
            critical_pct: 0.95,
        }
    }
}

/// Budget status returned by checks.
#[derive(Debug, Clone, PartialEq)]
pub enum BudgetStatus {
    /// Under budget, no warnings.
    Ok,
    /// Approaching budget limit.
    Warning { used_pct: f64, remaining_usd: f64 },
    /// Critically close to budget limit.
    Critical { used_pct: f64, remaining_usd: f64 },
    /// Budget exceeded, should stop.
    Exceeded { total_cost: f64, limit: f64 },
}

impl BudgetStatus {
    /// Whether execution should be halted.
    pub fn should_stop(&self) -> bool {
        matches!(self, BudgetStatus::Exceeded { .. })
    }

    /// Whether a warning should be displayed to the user.
    pub fn should_warn(&self) -> bool {
        matches!(
            self,
            BudgetStatus::Warning { .. } | BudgetStatus::Critical { .. }
        )
    }
}

/// Tracks cumulative usage and enforces budget limits.
#[derive(Debug, Clone)]
pub struct ExecutionBudget {
    /// Maximum spending limit in USD. None means unlimited.
    pub limit_usd: Option<f64>,
    /// Cost rates for the current model.
    pub rates: ModelCostRates,
    /// Warning thresholds.
    pub thresholds: BudgetThresholds,
    /// Cumulative input tokens.
    pub total_input_tokens: u64,
    /// Cumulative output tokens.
    pub total_output_tokens: u64,
    /// Cumulative cached read input tokens.
    pub total_cached_tokens: u64,
    /// Cumulative cache creation input tokens.
    pub total_cache_creation_tokens: u64,
    /// Number of API calls made.
    pub api_call_count: u32,
}

impl ExecutionBudget {
    /// Create a new budget tracker.
    pub fn new(limit_usd: Option<f64>, model: &str) -> Self {
        Self {
            limit_usd,
            rates: ModelCostRates::for_model(model),
            thresholds: BudgetThresholds::default(),
            total_input_tokens: 0,
            total_output_tokens: 0,
            total_cached_tokens: 0,
            total_cache_creation_tokens: 0,
            api_call_count: 0,
        }
    }

    /// Create an unlimited budget tracker.
    pub fn unlimited(model: &str) -> Self {
        Self::new(None, model)
    }

    /// Set custom warning thresholds.
    pub fn with_thresholds(mut self, thresholds: BudgetThresholds) -> Self {
        self.thresholds = thresholds;
        self
    }

    /// Record token usage from an API call.
    pub fn record_usage(
        &mut self,
        input_tokens: u64,
        output_tokens: u64,
        cached_tokens: u64,
    ) {
        self.total_input_tokens += input_tokens;
        self.total_output_tokens += output_tokens;
        self.total_cached_tokens += cached_tokens;
        self.api_call_count += 1;
    }

    /// Record token usage including cache creation tokens.
    pub fn record_usage_full(
        &mut self,
        input_tokens: u64,
        output_tokens: u64,
        cache_read_tokens: u64,
        cache_creation_tokens: u64,
    ) {
        self.total_input_tokens += input_tokens;
        self.total_output_tokens += output_tokens;
        self.total_cached_tokens += cache_read_tokens;
        self.total_cache_creation_tokens += cache_creation_tokens;
        self.api_call_count += 1;
    }

    /// Get the total cost so far.
    pub fn total_cost(&self) -> f64 {
        self.rates.calculate_cost(
            self.total_input_tokens,
            self.total_output_tokens,
            self.total_cached_tokens,
        )
    }

    /// Calculate how much USD was saved by prompt caching.
    pub fn cache_savings_usd(&self) -> f64 {
        self.rates.cache_savings_usd(self.total_cached_tokens)
    }

    /// Get the remaining budget in USD. Returns None if unlimited.
    pub fn remaining(&self) -> Option<f64> {
        self.limit_usd.map(|limit| limit - self.total_cost())
    }

    /// Check the current budget status.
    pub fn check_status(&self) -> BudgetStatus {
        let cost = self.total_cost();

        match self.limit_usd {
            None => BudgetStatus::Ok,
            Some(limit) if limit <= 0.0 => BudgetStatus::Ok,
            Some(limit) => {
                let used_pct = cost / limit;
                let remaining = limit - cost;

                if cost >= limit {
                    BudgetStatus::Exceeded {
                        total_cost: cost,
                        limit,
                    }
                } else if used_pct >= self.thresholds.critical_pct {
                    BudgetStatus::Critical {
                        used_pct,
                        remaining_usd: remaining,
                    }
                } else if used_pct >= self.thresholds.warning_pct {
                    BudgetStatus::Warning {
                        used_pct,
                        remaining_usd: remaining,
                    }
                } else {
                    BudgetStatus::Ok
                }
            }
        }
    }

    /// Human-readable summary of current budget usage.
    pub fn summary(&self) -> String {
        let cost = self.total_cost();
        let savings = self.cache_savings_usd();
        let savings_str = if savings > 0.001 {
            format!(" (saved ${:.4} via cache)", savings)
        } else {
            String::new()
        };
        match self.limit_usd {
            Some(limit) => {
                let pct = if limit > 0.0 {
                    (cost / limit * 100.0) as u32
                } else {
                    0
                };
                format!(
                    "${:.4} / ${:.2} ({}%){} | {} calls | {}in + {}out + {}cache_read + {}cache_write tokens",
                    cost, limit, pct, savings_str,
                    self.api_call_count,
                    self.total_input_tokens, self.total_output_tokens,
                    self.total_cached_tokens, self.total_cache_creation_tokens,
                )
            }
            None => format!(
                "${:.4} (unlimited){} | {} calls | {}in + {}out + {}cache_read + {}cache_write tokens",
                cost, savings_str, self.api_call_count,
                self.total_input_tokens, self.total_output_tokens,
                self.total_cached_tokens, self.total_cache_creation_tokens,
            ),
        }
    }

    /// Total tokens consumed.
    pub fn total_tokens(&self) -> u64 {
        self.total_input_tokens + self.total_output_tokens
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_model_cost_rates_smartcode_default() {
        let rates = ModelCostRates::smartcode_default();
        assert!(rates.input_per_million > 0.0);
        assert!(rates.output_per_million > rates.input_per_million);
        assert!(rates.cached_input_per_million < rates.input_per_million);
    }

    #[test]
    fn test_model_cost_rates_haiku() {
        let rates = ModelCostRates::smartcode_haiku();
        let default = ModelCostRates::smartcode_default();
        assert!(rates.input_per_million < default.input_per_million);
        assert!(rates.output_per_million < default.output_per_million);
    }

    #[test]
    fn test_for_model_lookup() {
        let haiku = ModelCostRates::for_model("smartcode-3-haiku");
        assert!(haiku.input_per_million < 1.0);

        let opus = ModelCostRates::for_model("smartcode-3-opus");
        assert!(opus.input_per_million >= 1.0);
    }

    #[test]
    fn test_calculate_cost() {
        let rates = ModelCostRates {
            input_per_million: 3.0,
            output_per_million: 15.0,
            cached_input_per_million: 0.3,
        };
        // 1M input = $3, 1M output = $15, 1M cached = $0.30
        let cost = rates.calculate_cost(1_000_000, 1_000_000, 1_000_000);
        let expected = 3.0 + 15.0 + 0.3;
        assert!((cost - expected).abs() < 0.001);
    }

    #[test]
    fn test_calculate_cost_zero() {
        let rates = ModelCostRates::smartcode_default();
        assert_eq!(rates.calculate_cost(0, 0, 0), 0.0);
    }

    #[test]
    fn test_budget_thresholds_default() {
        let t = BudgetThresholds::default();
        assert!((t.warning_pct - 0.8).abs() < 0.001);
        assert!((t.critical_pct - 0.95).abs() < 0.001);
    }

    #[test]
    fn test_budget_status_should_stop() {
        assert!(!BudgetStatus::Ok.should_stop());
        assert!(!BudgetStatus::Warning {
            used_pct: 0.85,
            remaining_usd: 0.15,
        }
        .should_stop());
        assert!(!BudgetStatus::Critical {
            used_pct: 0.96,
            remaining_usd: 0.04,
        }
        .should_stop());
        assert!(BudgetStatus::Exceeded {
            total_cost: 1.1,
            limit: 1.0,
        }
        .should_stop());
    }

    #[test]
    fn test_budget_status_should_warn() {
        assert!(!BudgetStatus::Ok.should_warn());
        assert!(BudgetStatus::Warning {
            used_pct: 0.85,
            remaining_usd: 0.15,
        }
        .should_warn());
        assert!(BudgetStatus::Critical {
            used_pct: 0.96,
            remaining_usd: 0.04,
        }
        .should_warn());
        assert!(!BudgetStatus::Exceeded {
            total_cost: 1.1,
            limit: 1.0,
        }
        .should_warn());
    }

    #[test]
    fn test_execution_budget_new() {
        let budget = ExecutionBudget::new(Some(5.0), "smartcode-3-opus");
        assert_eq!(budget.limit_usd, Some(5.0));
        assert_eq!(budget.total_input_tokens, 0);
        assert_eq!(budget.total_output_tokens, 0);
        assert_eq!(budget.api_call_count, 0);
        assert_eq!(budget.total_cost(), 0.0);
    }

    #[test]
    fn test_execution_budget_unlimited() {
        let budget = ExecutionBudget::unlimited("smartcode-3-opus");
        assert!(budget.limit_usd.is_none());
        assert!(budget.remaining().is_none());
        assert_eq!(budget.check_status(), BudgetStatus::Ok);
    }

    #[test]
    fn test_record_usage() {
        let mut budget = ExecutionBudget::new(Some(10.0), "smartcode-3-opus");
        budget.record_usage(1000, 500, 200);
        assert_eq!(budget.total_input_tokens, 1000);
        assert_eq!(budget.total_output_tokens, 500);
        assert_eq!(budget.total_cached_tokens, 200);
        assert_eq!(budget.api_call_count, 1);
        assert!(budget.total_cost() > 0.0);

        budget.record_usage(2000, 1000, 0);
        assert_eq!(budget.total_input_tokens, 3000);
        assert_eq!(budget.total_output_tokens, 1500);
        assert_eq!(budget.api_call_count, 2);
    }

    #[test]
    fn test_check_status_ok() {
        let budget = ExecutionBudget::new(Some(100.0), "smartcode-3-opus");
        assert_eq!(budget.check_status(), BudgetStatus::Ok);
    }

    #[test]
    fn test_check_status_warning() {
        let mut budget = ExecutionBudget::new(Some(0.001), "smartcode-3-opus");
        // Spend ~85% of budget
        // $0.001 budget, need ~$0.00085 spent
        // output tokens cost $15/M, so ~57 output tokens = ~$0.000855
        budget.record_usage(0, 57, 0);
        let status = budget.check_status();
        assert!(
            matches!(status, BudgetStatus::Warning { .. }),
            "Expected Warning, got {:?}, cost={}",
            status,
            budget.total_cost()
        );
    }

    #[test]
    fn test_check_status_exceeded() {
        let mut budget = ExecutionBudget::new(Some(0.0001), "smartcode-3-opus");
        // Spend way more than budget
        budget.record_usage(10000, 10000, 0);
        let status = budget.check_status();
        assert!(
            matches!(status, BudgetStatus::Exceeded { .. }),
            "Expected Exceeded, got {:?}",
            status
        );
        assert!(status.should_stop());
    }

    #[test]
    fn test_remaining() {
        let mut budget = ExecutionBudget::new(Some(1.0), "smartcode-3-opus");
        let remaining = budget.remaining().unwrap();
        assert!((remaining - 1.0).abs() < 0.001);

        budget.record_usage(100_000, 10_000, 0);
        let remaining = budget.remaining().unwrap();
        assert!(remaining < 1.0);
        assert!(remaining > 0.0);
    }

    #[test]
    fn test_summary_with_limit() {
        let mut budget = ExecutionBudget::new(Some(5.0), "smartcode-3-opus");
        budget.record_usage(1000, 500, 0);
        let summary = budget.summary();
        assert!(summary.contains("$"));
        assert!(summary.contains("5.00"));
        assert!(summary.contains("1 calls"));
        assert!(summary.contains("1000in"));
        assert!(summary.contains("500out"));
        assert!(summary.contains("cache_read"));
        assert!(summary.contains("cache_write"));
    }

    #[test]
    fn test_summary_unlimited() {
        let budget = ExecutionBudget::unlimited("smartcode-3-opus");
        let summary = budget.summary();
        assert!(summary.contains("unlimited"));
    }

    #[test]
    fn test_total_tokens() {
        let mut budget = ExecutionBudget::new(None, "test");
        budget.record_usage(100, 50, 0);
        assert_eq!(budget.total_tokens(), 150);
    }

    #[test]
    fn test_custom_thresholds() {
        let thresholds = BudgetThresholds {
            warning_pct: 0.5,
            critical_pct: 0.7,
        };
        let mut budget = ExecutionBudget::new(Some(0.001), "smartcode-3-opus").with_thresholds(thresholds);
        // Spend ~55% -- output at $15/M, need ~$0.00055, so ~37 output tokens
        budget.record_usage(0, 37, 0);
        let status = budget.check_status();
        assert!(
            matches!(status, BudgetStatus::Warning { .. }),
            "Expected Warning with custom 50% threshold, got {:?}, cost={}",
            status,
            budget.total_cost()
        );
    }

    #[test]
    fn test_cache_savings_usd() {
        let rates = ModelCostRates::smartcode_default();
        // 1M cached tokens: savings = 1M * (3.0 - 0.3) / 1M = $2.70
        let savings = rates.cache_savings_usd(1_000_000);
        assert!((savings - 2.7).abs() < 0.001);
    }

    #[test]
    fn test_cache_savings_zero_when_no_cache() {
        let rates = ModelCostRates::smartcode_default();
        assert_eq!(rates.cache_savings_usd(0), 0.0);
    }

    #[test]
    fn test_budget_cache_savings() {
        let mut budget = ExecutionBudget::new(None, "smartcode-3-opus");
        budget.record_usage(1000, 500, 100_000);
        // 100K cached tokens: savings = 100K * (3.0 - 0.3) / 1M = $0.27
        let savings = budget.cache_savings_usd();
        assert!((savings - 0.27).abs() < 0.001);
    }

    #[test]
    fn test_record_usage_full() {
        let mut budget = ExecutionBudget::new(None, "smartcode-3-opus");
        budget.record_usage_full(1000, 500, 200, 300);
        assert_eq!(budget.total_input_tokens, 1000);
        assert_eq!(budget.total_output_tokens, 500);
        assert_eq!(budget.total_cached_tokens, 200);
        assert_eq!(budget.total_cache_creation_tokens, 300);
        assert_eq!(budget.api_call_count, 1);
    }

    #[test]
    fn test_summary_shows_savings() {
        let mut budget = ExecutionBudget::new(None, "smartcode-3-opus");
        budget.record_usage(0, 0, 1_000_000); // 1M cached tokens
        let summary = budget.summary();
        assert!(summary.contains("saved $"));
    }
}
