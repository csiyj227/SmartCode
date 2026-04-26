//! Token budget tracking and compaction decision logic.
//!
//! Tracks cumulative input/output token usage across turns and decides when
//! to warn, compact, or stop based on configurable thresholds.

use crate::constants::api_limits::get_model_limits;

/// Thresholds (fraction of max budget).
const WARNING_THRESHOLD: f64 = 0.70;
const NEAR_LIMIT_THRESHOLD: f64 = 0.85;
const EXCEEDED_THRESHOLD: f64 = 0.95;
const COMPACT_THRESHOLD: f64 = 0.90;

/// Reserved tokens for the system prompt by default.
const DEFAULT_SYSTEM_RESERVE: usize = 4_000;
/// Reserved tokens for tool definitions/schemas.
const DEFAULT_TOOLS_RESERVE: usize = 2_000;

/// Tracks token usage against a budget for one query run.
#[derive(Debug, Clone)]
pub struct TokenBudget {
    /// Maximum input tokens allowed (context window minus reserves).
    pub max_input_tokens: usize,
    /// Maximum output tokens the model may produce per turn.
    pub max_output_tokens: usize,
    /// Tokens reserved for the system prompt.
    pub reserved_for_system: usize,
    /// Tokens reserved for tool definitions.
    pub reserved_for_tools: usize,
    /// Cumulative input tokens consumed so far.
    pub used_input: usize,
    /// Cumulative output tokens consumed so far.
    pub used_output: usize,
    /// Number of completed turns.
    pub turn_count: usize,
}

/// High-level status of the budget.
#[derive(Debug, Clone, PartialEq)]
pub enum BudgetStatus {
    /// Under 70 % utilisation.
    OK,
    /// Between 70 % and 85 % utilisation (carries percent used).
    Warning(f64),
    /// Between 85 % and 95 % utilisation.
    NearLimit,
    /// Over 95 % utilisation.
    Exceeded,
    /// Input context specifically needs compaction (>90 % input used).
    NeedsCompact,
}

impl TokenBudget {
    /// Create a budget with explicit limits.
    pub fn new(max_input: usize, max_output: usize) -> Self {
        Self {
            max_input_tokens: max_input,
            max_output_tokens: max_output,
            reserved_for_system: DEFAULT_SYSTEM_RESERVE,
            reserved_for_tools: DEFAULT_TOOLS_RESERVE,
            used_input: 0,
            used_output: 0,
            turn_count: 0,
        }
    }

    /// Derive limits from the model name using [`get_model_limits`].
    pub fn from_model(model: &str) -> Self {
        let limits = get_model_limits(model);
        let effective_input = limits
            .context_window
            .saturating_sub(DEFAULT_SYSTEM_RESERVE + DEFAULT_TOOLS_RESERVE);
        Self::new(effective_input, limits.max_output_tokens as usize)
    }

    /// Record token usage for the latest turn.
    pub fn record_usage(&mut self, input_tokens: usize, output_tokens: usize) {
        self.used_input = self.used_input.saturating_add(input_tokens);
        self.used_output = self.used_output.saturating_add(output_tokens);
    }

    /// Record that a turn has completed.
    pub fn record_turn(&mut self) {
        self.turn_count += 1;
    }

    /// Remaining input budget (saturating subtraction).
    pub fn available_input(&self) -> usize {
        self.max_input_tokens.saturating_sub(self.used_input)
    }

    /// Remaining output budget.
    pub fn available_output(&self) -> usize {
        self.max_output_tokens.saturating_sub(self.used_output)
    }

    /// Input utilisation as a fraction (0.0 .. 1.0+).
    pub fn input_utilization(&self) -> f64 {
        if self.max_input_tokens == 0 {
            return 0.0;
        }
        self.used_input as f64 / self.max_input_tokens as f64
    }

    /// Output utilisation as a fraction.
    pub fn output_utilization(&self) -> f64 {
        if self.max_output_tokens == 0 {
            return 0.0;
        }
        self.used_output as f64 / self.max_output_tokens as f64
    }

    /// Determine the overall budget status based on the higher of
    /// input and output utilisation.
    pub fn status(&self) -> BudgetStatus {
        // Input-specific compaction check takes priority.
        if self.input_utilization() > COMPACT_THRESHOLD {
            return BudgetStatus::NeedsCompact;
        }

        let util = self.input_utilization().max(self.output_utilization());
        if util > EXCEEDED_THRESHOLD {
            BudgetStatus::Exceeded
        } else if util > NEAR_LIMIT_THRESHOLD {
            BudgetStatus::NearLimit
        } else if util > WARNING_THRESHOLD {
            BudgetStatus::Warning(util * 100.0)
        } else {
            BudgetStatus::OK
        }
    }

    /// Whether the input context is over the compaction threshold.
    pub fn should_compact(&self) -> bool {
        self.input_utilization() > COMPACT_THRESHOLD
    }

    /// Whether the query should stop (budget exceeded).
    pub fn should_stop(&self) -> bool {
        let util = self.input_utilization().max(self.output_utilization());
        util > EXCEEDED_THRESHOLD
    }

    /// Rough estimate of how many more turns fit based on average usage.
    pub fn remaining_turns_estimate(&self) -> usize {
        if self.turn_count == 0 {
            return 0;
        }
        let avg_input = self.used_input / self.turn_count;
        let avg_output = self.used_output / self.turn_count;

        let remaining_by_input = if avg_input > 0 {
            self.available_input() / avg_input
        } else {
            usize::MAX
        };
        let remaining_by_output = if avg_output > 0 {
            self.available_output() / avg_output
        } else {
            usize::MAX
        };
        remaining_by_input.min(remaining_by_output)
    }

    /// Reset counters after compaction.
    pub fn reset_usage(&mut self) {
        self.used_input = 0;
        self.used_output = 0;
        // Intentionally keep turn_count — it tracks logical turns.
    }

    /// Human-readable summary.
    pub fn summary(&self) -> String {
        format!(
            "Budget: input {}/{} ({:.0}%), output {}/{} ({:.0}%), turns {}, status {:?}",
            self.used_input,
            self.max_input_tokens,
            self.input_utilization() * 100.0,
            self.used_output,
            self.max_output_tokens,
            self.output_utilization() * 100.0,
            self.turn_count,
            self.status(),
        )
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_budget() {
        let b = TokenBudget::new(100_000, 16_000);
        assert_eq!(b.max_input_tokens, 100_000);
        assert_eq!(b.max_output_tokens, 16_000);
        assert_eq!(b.used_input, 0);
        assert_eq!(b.used_output, 0);
        assert_eq!(b.turn_count, 0);
    }

    #[test]
    fn test_from_model_opus() {
        let b = TokenBudget::from_model("smartcode-opus-4-6");
        // 200_000 - 4_000 - 2_000 = 194_000
        assert_eq!(b.max_input_tokens, 194_000);
        assert_eq!(b.max_output_tokens, 32_000);
    }

    #[test]
    fn test_from_model_unknown() {
        let b = TokenBudget::from_model("future-model");
        // 128_000 - 6_000 = 122_000
        assert_eq!(b.max_input_tokens, 122_000);
    }

    #[test]
    fn test_record_usage_and_available() {
        let mut b = TokenBudget::new(100_000, 16_000);
        b.record_usage(30_000, 4_000);
        assert_eq!(b.available_input(), 70_000);
        assert_eq!(b.available_output(), 12_000);
    }

    #[test]
    fn test_utilization() {
        let mut b = TokenBudget::new(100_000, 10_000);
        b.record_usage(50_000, 5_000);
        assert!((b.input_utilization() - 0.5).abs() < f64::EPSILON);
        assert!((b.output_utilization() - 0.5).abs() < f64::EPSILON);
    }

    #[test]
    fn test_status_ok() {
        let b = TokenBudget::new(100_000, 10_000);
        assert_eq!(b.status(), BudgetStatus::OK);
    }

    #[test]
    fn test_status_warning() {
        let mut b = TokenBudget::new(100_000, 10_000);
        b.record_usage(75_000, 0);
        match b.status() {
            BudgetStatus::Warning(pct) => assert!(pct > 70.0),
            other => panic!("Expected Warning, got {:?}", other),
        }
    }

    #[test]
    fn test_status_exceeded() {
        let mut b = TokenBudget::new(100_000, 10_000);
        b.record_usage(50_000, 9_600);
        assert_eq!(b.status(), BudgetStatus::Exceeded);
    }

    #[test]
    fn test_should_compact() {
        let mut b = TokenBudget::new(100_000, 10_000);
        b.record_usage(91_000, 0);
        assert!(b.should_compact());
        assert_eq!(b.status(), BudgetStatus::NeedsCompact);
    }

    #[test]
    fn test_remaining_turns_estimate() {
        let mut b = TokenBudget::new(100_000, 16_000);
        // Simulate 2 turns averaging 10k input, 2k output each
        b.record_usage(20_000, 4_000);
        b.turn_count = 2;
        // remaining input: 80_000 / 10_000 = 8
        // remaining output: 12_000 / 2_000 = 6
        assert_eq!(b.remaining_turns_estimate(), 6);
    }

    #[test]
    fn test_remaining_turns_zero_turns() {
        let b = TokenBudget::new(100_000, 16_000);
        assert_eq!(b.remaining_turns_estimate(), 0);
    }

    #[test]
    fn test_reset_usage() {
        let mut b = TokenBudget::new(100_000, 16_000);
        b.record_usage(50_000, 8_000);
        b.turn_count = 3;
        b.reset_usage();
        assert_eq!(b.used_input, 0);
        assert_eq!(b.used_output, 0);
        assert_eq!(b.turn_count, 3); // preserved
    }

    #[test]
    fn test_summary_contains_info() {
        let mut b = TokenBudget::new(100_000, 16_000);
        b.record_usage(10_000, 1_000);
        b.turn_count = 1;
        let s = b.summary();
        assert!(s.contains("10000"));
        assert!(s.contains("100000"));
        assert!(s.contains("turns 1"));
    }

    #[test]
    fn test_saturating_available() {
        let mut b = TokenBudget::new(100, 100);
        b.record_usage(200, 200);
        assert_eq!(b.available_input(), 0);
        assert_eq!(b.available_output(), 0);
    }
}
