//! Budget management with threshold-based alerts.
//!
//! Wraps around cost tracking to provide warning / critical alerts when
//! spending approaches or exceeds a configured budget.

/// Alert level returned by budget checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BudgetAlert {
    /// Spending is within normal range.
    Normal,
    /// Spending has crossed the warning threshold (default 80%).
    Warning,
    /// Spending has crossed the critical threshold (default 95%).
    Critical,
    /// Spending has exceeded the budget entirely.
    Exceeded,
}

impl BudgetAlert {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Normal => "normal",
            Self::Warning => "warning",
            Self::Critical => "critical",
            Self::Exceeded => "exceeded",
        }
    }

    pub fn is_actionable(&self) -> bool {
        !matches!(self, Self::Normal)
    }
}

/// Configurable budget thresholds (fractions of the total budget).
#[derive(Debug, Clone)]
pub struct BudgetThresholds {
    /// Fraction at which a warning is raised (default 0.80).
    pub warning: f64,
    /// Fraction at which a critical alert is raised (default 0.95).
    pub critical: f64,
}

impl Default for BudgetThresholds {
    fn default() -> Self {
        Self {
            warning: 0.80,
            critical: 0.95,
        }
    }
}

/// Manages a spending budget and provides alert-based checking.
#[derive(Debug, Clone)]
pub struct BudgetManager {
    /// Total budget in USD.
    budget_usd: f64,
    /// Current total spend in USD.
    spent_usd: f64,
    /// Thresholds for alert levels.
    thresholds: BudgetThresholds,
    /// Number of completed turns / requests (used for projection).
    turn_count: u64,
}

impl BudgetManager {
    /// Create a manager with a given budget and default thresholds.
    pub fn new(budget_usd: f64) -> Self {
        Self {
            budget_usd,
            spent_usd: 0.0,
            thresholds: BudgetThresholds::default(),
            turn_count: 0,
        }
    }

    /// Create a manager with custom thresholds.
    pub fn with_thresholds(budget_usd: f64, thresholds: BudgetThresholds) -> Self {
        Self {
            budget_usd,
            spent_usd: 0.0,
            thresholds,
            turn_count: 0,
        }
    }

    // ── Getters / setters ────────────────────────────────────

    /// Set (or reset) the budget.
    pub fn set_budget(&mut self, budget_usd: f64) {
        self.budget_usd = budget_usd;
    }

    /// Current budget in USD.
    pub fn budget(&self) -> f64 {
        self.budget_usd
    }

    /// Current total spend.
    pub fn spent(&self) -> f64 {
        self.spent_usd
    }

    /// Remaining budget. Can be negative when exceeded.
    pub fn remaining(&self) -> f64 {
        self.budget_usd - self.spent_usd
    }

    /// Fraction of budget consumed (0.0 .. 1.0+).
    pub fn usage_fraction(&self) -> f64 {
        if self.budget_usd <= 0.0 {
            return if self.spent_usd > 0.0 { f64::INFINITY } else { 0.0 };
        }
        self.spent_usd / self.budget_usd
    }

    /// Number of recorded turns.
    pub fn turn_count(&self) -> u64 {
        self.turn_count
    }

    // ── Mutation ─────────────────────────────────────────────

    /// Record spending for one turn.
    pub fn record_spend(&mut self, amount_usd: f64) {
        self.spent_usd += amount_usd;
        self.turn_count += 1;
    }

    // ── Alert checking ───────────────────────────────────────

    /// Check current spending against the budget thresholds.
    pub fn check_budget(&self) -> BudgetAlert {
        let frac = self.usage_fraction();
        if frac >= 1.0 {
            BudgetAlert::Exceeded
        } else if frac >= self.thresholds.critical {
            BudgetAlert::Critical
        } else if frac >= self.thresholds.warning {
            BudgetAlert::Warning
        } else {
            BudgetAlert::Normal
        }
    }

    // ── Projections ──────────────────────────────────────────

    /// Average cost per turn so far.  Returns 0 if no turns recorded.
    pub fn average_cost_per_turn(&self) -> f64 {
        if self.turn_count == 0 {
            return 0.0;
        }
        self.spent_usd / self.turn_count as f64
    }

    /// Projected total cost if spending continues at the current average
    /// rate for `total_turns` turns.
    pub fn projected_total(&self, total_turns: u64) -> f64 {
        self.average_cost_per_turn() * total_turns as f64
    }

    /// Estimated number of turns remaining within budget, based on
    /// the current average cost per turn.  Returns `None` if average
    /// is zero (no data yet).
    pub fn estimated_remaining_turns(&self) -> Option<u64> {
        let avg = self.average_cost_per_turn();
        if avg <= 0.0 {
            return None;
        }
        let remaining = self.remaining();
        if remaining <= 0.0 {
            return Some(0);
        }
        Some((remaining / avg).floor() as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_manager_defaults() {
        let mgr = BudgetManager::new(10.0);
        assert_eq!(mgr.budget(), 10.0);
        assert_eq!(mgr.spent(), 0.0);
        assert_eq!(mgr.remaining(), 10.0);
        assert_eq!(mgr.turn_count(), 0);
        assert_eq!(mgr.check_budget(), BudgetAlert::Normal);
    }

    #[test]
    fn test_record_spend() {
        let mut mgr = BudgetManager::new(10.0);
        mgr.record_spend(2.0);
        assert_eq!(mgr.spent(), 2.0);
        assert_eq!(mgr.remaining(), 8.0);
        assert_eq!(mgr.turn_count(), 1);
    }

    #[test]
    fn test_alert_normal() {
        let mut mgr = BudgetManager::new(10.0);
        mgr.record_spend(7.0); // 70%
        assert_eq!(mgr.check_budget(), BudgetAlert::Normal);
    }

    #[test]
    fn test_alert_warning() {
        let mut mgr = BudgetManager::new(10.0);
        mgr.record_spend(8.5); // 85%
        assert_eq!(mgr.check_budget(), BudgetAlert::Warning);
    }

    #[test]
    fn test_alert_critical() {
        let mut mgr = BudgetManager::new(10.0);
        mgr.record_spend(9.6); // 96%
        assert_eq!(mgr.check_budget(), BudgetAlert::Critical);
    }

    #[test]
    fn test_alert_exceeded() {
        let mut mgr = BudgetManager::new(10.0);
        mgr.record_spend(11.0); // 110%
        assert_eq!(mgr.check_budget(), BudgetAlert::Exceeded);
        assert!(mgr.remaining() < 0.0);
    }

    #[test]
    fn test_usage_fraction() {
        let mut mgr = BudgetManager::new(10.0);
        mgr.record_spend(5.0);
        assert!((mgr.usage_fraction() - 0.5).abs() < f64::EPSILON);
    }

    #[test]
    fn test_average_cost_per_turn() {
        let mut mgr = BudgetManager::new(100.0);
        mgr.record_spend(1.0);
        mgr.record_spend(3.0);
        // total = 4.0, turns = 2 -> avg = 2.0
        assert!((mgr.average_cost_per_turn() - 2.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_average_cost_no_turns() {
        let mgr = BudgetManager::new(10.0);
        assert_eq!(mgr.average_cost_per_turn(), 0.0);
    }

    #[test]
    fn test_projected_total() {
        let mut mgr = BudgetManager::new(100.0);
        mgr.record_spend(2.0);
        mgr.record_spend(2.0);
        // avg = 2.0; projected for 50 turns = 100.0
        assert!((mgr.projected_total(50) - 100.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_estimated_remaining_turns() {
        let mut mgr = BudgetManager::new(10.0);
        mgr.record_spend(1.0); // avg = 1.0, remaining = 9.0
        assert_eq!(mgr.estimated_remaining_turns(), Some(9));
    }

    #[test]
    fn test_estimated_remaining_turns_no_data() {
        let mgr = BudgetManager::new(10.0);
        assert_eq!(mgr.estimated_remaining_turns(), None);
    }

    #[test]
    fn test_estimated_remaining_turns_exceeded() {
        let mut mgr = BudgetManager::new(5.0);
        mgr.record_spend(6.0);
        assert_eq!(mgr.estimated_remaining_turns(), Some(0));
    }

    #[test]
    fn test_set_budget() {
        let mut mgr = BudgetManager::new(10.0);
        mgr.record_spend(3.0);
        mgr.set_budget(20.0);
        assert_eq!(mgr.budget(), 20.0);
        assert_eq!(mgr.remaining(), 17.0);
    }

    #[test]
    fn test_custom_thresholds() {
        let thresholds = BudgetThresholds {
            warning: 0.50,
            critical: 0.75,
        };
        let mut mgr = BudgetManager::with_thresholds(10.0, thresholds);
        mgr.record_spend(6.0); // 60% -> warning at 50%
        assert_eq!(mgr.check_budget(), BudgetAlert::Warning);
        mgr.record_spend(2.0); // 80% -> critical at 75%
        assert_eq!(mgr.check_budget(), BudgetAlert::Critical);
    }

    #[test]
    fn test_alert_is_actionable() {
        assert!(!BudgetAlert::Normal.is_actionable());
        assert!(BudgetAlert::Warning.is_actionable());
        assert!(BudgetAlert::Critical.is_actionable());
        assert!(BudgetAlert::Exceeded.is_actionable());
    }

    #[test]
    fn test_alert_as_str() {
        assert_eq!(BudgetAlert::Normal.as_str(), "normal");
        assert_eq!(BudgetAlert::Warning.as_str(), "warning");
        assert_eq!(BudgetAlert::Critical.as_str(), "critical");
        assert_eq!(BudgetAlert::Exceeded.as_str(), "exceeded");
    }
}
