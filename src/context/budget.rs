/// Token budget allocation for different parts of the context window.
#[derive(Debug, Clone)]
pub struct TokenBudget {
    /// Total context window size.
    pub context_window: usize,
    /// Reserved for system prompt.
    pub system_prompt_reserve: usize,
    /// Reserved for output generation.
    pub output_reserve: usize,
    /// Available for conversation history.
    pub conversation_budget: usize,
    /// Reserved for tool definitions.
    pub tool_reserve: usize,
}

impl TokenBudget {
    pub fn new(context_window: usize) -> Self {
        let system_prompt_reserve = context_window / 4;
        let output_reserve = 8192;
        let tool_reserve = 0;
        let conversation_budget = context_window
            .saturating_sub(system_prompt_reserve)
            .saturating_sub(output_reserve)
            .saturating_sub(tool_reserve);
        Self {
            context_window,
            system_prompt_reserve,
            output_reserve,
            conversation_budget,
            tool_reserve,
        }
    }

    /// Create a budget with explicit reserves.
    pub fn with_reserves(
        context_window: usize,
        system_prompt_reserve: usize,
        output_reserve: usize,
        tool_reserve: usize,
    ) -> Self {
        let conversation_budget = context_window
            .saturating_sub(system_prompt_reserve)
            .saturating_sub(output_reserve)
            .saturating_sub(tool_reserve);
        Self {
            context_window,
            system_prompt_reserve,
            output_reserve,
            conversation_budget,
            tool_reserve,
        }
    }

    /// Create a budget tailored for a specific model.
    pub fn for_model(model: &str) -> Self {
        let m = model.to_lowercase();
        if m.contains("opus") || m.contains("sonnet") {
            Self::with_reserves(200_000, 50_000, 32_000, 5_000)
        } else if m.contains("haiku") {
            Self::with_reserves(200_000, 40_000, 8_192, 4_000)
        } else if m.contains("gpt-4o") || m.contains("o4") {
            Self::with_reserves(128_000, 32_000, 16_384, 4_000)
        } else if m.contains("gpt-4") {
            Self::with_reserves(128_000, 32_000, 8_192, 4_000)
        } else {
            Self::new(32_000)
        }
    }

    /// Dynamically reallocate budget based on actual usage.
    ///
    /// If the system prompt uses less than reserved, give the surplus
    /// to conversation budget. If tools use less, likewise.
    pub fn reallocate(
        &mut self,
        actual_system_tokens: usize,
        actual_tool_tokens: usize,
    ) {
        // Reclaim unused system prompt reserve
        let system_surplus = self.system_prompt_reserve.saturating_sub(actual_system_tokens);
        // Reclaim unused tool reserve
        let tool_surplus = self.tool_reserve.saturating_sub(actual_tool_tokens);

        // Update reserves to actual usage (with small buffer)
        let system_buffer = 500;
        let tool_buffer = 200;
        self.system_prompt_reserve = actual_system_tokens + system_buffer;
        self.tool_reserve = actual_tool_tokens + tool_buffer;

        // Give surplus to conversation
        self.conversation_budget += system_surplus + tool_surplus;
        // Subtract the buffers we added
        self.conversation_budget = self.conversation_budget
            .saturating_sub(system_buffer.min(system_surplus))
            .saturating_sub(tool_buffer.min(tool_surplus));
    }

    /// Check if the current conversation usage is within budget.
    pub fn check_usage(&self, current_conversation_tokens: usize) -> BudgetCheckResult {
        let usage_pct = if self.conversation_budget > 0 {
            current_conversation_tokens as f64 / self.conversation_budget as f64
        } else {
            1.0
        };

        if current_conversation_tokens >= self.conversation_budget {
            BudgetCheckResult::Exceeded {
                over_by: current_conversation_tokens - self.conversation_budget,
            }
        } else if usage_pct >= 0.95 {
            BudgetCheckResult::Critical {
                remaining: self.conversation_budget - current_conversation_tokens,
                usage_pct,
            }
        } else if usage_pct >= 0.80 {
            BudgetCheckResult::Warning {
                remaining: self.conversation_budget - current_conversation_tokens,
                usage_pct,
            }
        } else {
            BudgetCheckResult::Ok {
                remaining: self.conversation_budget - current_conversation_tokens,
                usage_pct,
            }
        }
    }

    /// Total reserved tokens (system + output + tools).
    pub fn total_reserved(&self) -> usize {
        self.system_prompt_reserve + self.output_reserve + self.tool_reserve
    }

    /// Summary string for display.
    pub fn summary(&self) -> String {
        format!(
            "Context: {} | System: {} | Output: {} | Tools: {} | Conversation: {}",
            self.context_window,
            self.system_prompt_reserve,
            self.output_reserve,
            self.tool_reserve,
            self.conversation_budget,
        )
    }
}

/// Result of checking conversation token usage against budget.
#[derive(Debug, Clone, PartialEq)]
pub enum BudgetCheckResult {
    /// Under budget, plenty of room.
    Ok { remaining: usize, usage_pct: f64 },
    /// Approaching budget limit (>= 80%).
    Warning { remaining: usize, usage_pct: f64 },
    /// Critically close to budget limit (>= 95%).
    Critical { remaining: usize, usage_pct: f64 },
    /// Budget exceeded.
    Exceeded { over_by: usize },
}

impl BudgetCheckResult {
    /// Whether compaction should be triggered.
    pub fn should_compact(&self) -> bool {
        matches!(
            self,
            BudgetCheckResult::Critical { .. } | BudgetCheckResult::Exceeded { .. }
        )
    }

    /// Whether a warning should be displayed.
    pub fn should_warn(&self) -> bool {
        !matches!(self, BudgetCheckResult::Ok { .. })
    }

    /// Whether the budget is exceeded.
    pub fn is_exceeded(&self) -> bool {
        matches!(self, BudgetCheckResult::Exceeded { .. })
    }
}

/// Dynamic budget manager that tracks actual usage and adjusts allocations.
#[derive(Debug, Clone)]
pub struct DynamicBudgetManager {
    /// Current budget allocation.
    pub budget: TokenBudget,
    /// Actual system prompt tokens observed.
    pub actual_system_tokens: usize,
    /// Actual tool definition tokens observed.
    pub actual_tool_tokens: usize,
    /// Last measured conversation tokens.
    pub last_conversation_tokens: usize,
    /// Whether reallocation has been performed.
    pub has_reallocated: bool,
}

impl DynamicBudgetManager {
    /// Create a new dynamic budget manager for a model.
    pub fn new(model: &str) -> Self {
        Self {
            budget: TokenBudget::for_model(model),
            actual_system_tokens: 0,
            actual_tool_tokens: 0,
            last_conversation_tokens: 0,
            has_reallocated: false,
        }
    }

    /// Update with actual observed token counts.
    pub fn update_actual(
        &mut self,
        system_tokens: usize,
        tool_tokens: usize,
        conversation_tokens: usize,
    ) {
        self.actual_system_tokens = system_tokens;
        self.actual_tool_tokens = tool_tokens;
        self.last_conversation_tokens = conversation_tokens;

        // Reallocate on first observation
        if !self.has_reallocated {
            self.budget.reallocate(system_tokens, tool_tokens);
            self.has_reallocated = true;
        }
    }

    /// Check current budget status.
    pub fn check(&self) -> BudgetCheckResult {
        self.budget.check_usage(self.last_conversation_tokens)
    }

    /// Remaining conversation tokens.
    pub fn remaining_conversation_tokens(&self) -> usize {
        self.budget
            .conversation_budget
            .saturating_sub(self.last_conversation_tokens)
    }

    /// Usage percentage of conversation budget.
    pub fn usage_pct(&self) -> f64 {
        if self.budget.conversation_budget == 0 {
            return 1.0;
        }
        self.last_conversation_tokens as f64 / self.budget.conversation_budget as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_token_budget_new() {
        let budget = TokenBudget::new(200_000);
        assert_eq!(budget.context_window, 200_000);
        assert_eq!(budget.system_prompt_reserve, 50_000);
        assert_eq!(budget.output_reserve, 8192);
        assert_eq!(budget.tool_reserve, 0);
        assert_eq!(budget.conversation_budget, 200_000 - 50_000 - 8192);
    }

    #[test]
    fn test_token_budget_with_reserves() {
        let budget = TokenBudget::with_reserves(100_000, 20_000, 10_000, 5_000);
        assert_eq!(budget.context_window, 100_000);
        assert_eq!(budget.system_prompt_reserve, 20_000);
        assert_eq!(budget.output_reserve, 10_000);
        assert_eq!(budget.tool_reserve, 5_000);
        assert_eq!(budget.conversation_budget, 65_000);
    }

    #[test]
    fn test_token_budget_for_model_opus() {
        let budget = TokenBudget::for_model("smartcode-3-opus");
        assert_eq!(budget.context_window, 200_000);
        assert_eq!(budget.output_reserve, 32_000);
    }

    #[test]
    fn test_token_budget_for_model_haiku() {
        let budget = TokenBudget::for_model("smartcode-3-haiku");
        assert_eq!(budget.output_reserve, 8_192);
    }

    #[test]
    fn test_token_budget_for_model_gpt4o() {
        let budget = TokenBudget::for_model("gpt-4o");
        assert_eq!(budget.context_window, 128_000);
    }

    #[test]
    fn test_token_budget_for_model_generic() {
        let budget = TokenBudget::for_model("llama-70b");
        assert_eq!(budget.context_window, 32_000);
    }

    #[test]
    fn test_reallocate_gives_surplus_to_conversation() {
        let mut budget = TokenBudget::with_reserves(100_000, 20_000, 10_000, 5_000);
        let original_conv = budget.conversation_budget;

        // Actual usage is much less than reserved
        budget.reallocate(10_000, 2_000);

        // Conversation budget should have increased
        assert!(
            budget.conversation_budget > original_conv,
            "conversation budget should increase: {} > {}",
            budget.conversation_budget,
            original_conv
        );
    }

    #[test]
    fn test_check_usage_ok() {
        let budget = TokenBudget::new(200_000);
        let result = budget.check_usage(10_000);
        assert!(matches!(result, BudgetCheckResult::Ok { .. }));
        assert!(!result.should_compact());
        assert!(!result.should_warn());
    }

    #[test]
    fn test_check_usage_warning() {
        let budget = TokenBudget::with_reserves(1000, 100, 100, 0);
        // conversation_budget = 800, 85% = 680
        let result = budget.check_usage(680);
        assert!(matches!(result, BudgetCheckResult::Warning { .. }));
        assert!(result.should_warn());
        assert!(!result.should_compact());
    }

    #[test]
    fn test_check_usage_critical() {
        let budget = TokenBudget::with_reserves(1000, 100, 100, 0);
        // conversation_budget = 800, 96% = 768
        let result = budget.check_usage(768);
        assert!(matches!(result, BudgetCheckResult::Critical { .. }));
        assert!(result.should_compact());
    }

    #[test]
    fn test_check_usage_exceeded() {
        let budget = TokenBudget::with_reserves(1000, 100, 100, 0);
        let result = budget.check_usage(900);
        assert!(matches!(result, BudgetCheckResult::Exceeded { .. }));
        assert!(result.is_exceeded());
        assert!(result.should_compact());
    }

    #[test]
    fn test_total_reserved() {
        let budget = TokenBudget::with_reserves(100_000, 20_000, 10_000, 5_000);
        assert_eq!(budget.total_reserved(), 35_000);
    }

    #[test]
    fn test_budget_summary() {
        let budget = TokenBudget::new(100_000);
        let summary = budget.summary();
        assert!(summary.contains("100000"));
        assert!(summary.contains("Context"));
        assert!(summary.contains("Conversation"));
    }

    // ─── BudgetCheckResult tests ───

    #[test]
    fn test_budget_check_result_should_compact() {
        assert!(!BudgetCheckResult::Ok { remaining: 1000, usage_pct: 0.5 }.should_compact());
        assert!(!BudgetCheckResult::Warning { remaining: 100, usage_pct: 0.85 }.should_compact());
        assert!(BudgetCheckResult::Critical { remaining: 10, usage_pct: 0.96 }.should_compact());
        assert!(BudgetCheckResult::Exceeded { over_by: 100 }.should_compact());
    }

    #[test]
    fn test_budget_check_result_is_exceeded() {
        assert!(!BudgetCheckResult::Ok { remaining: 1000, usage_pct: 0.5 }.is_exceeded());
        assert!(BudgetCheckResult::Exceeded { over_by: 1 }.is_exceeded());
    }

    // ─── DynamicBudgetManager tests ───

    #[test]
    fn test_dynamic_budget_manager_new() {
        let mgr = DynamicBudgetManager::new("smartcode-3-opus");
        assert_eq!(mgr.actual_system_tokens, 0);
        assert_eq!(mgr.actual_tool_tokens, 0);
        assert!(!mgr.has_reallocated);
    }

    #[test]
    fn test_dynamic_budget_manager_update() {
        let mut mgr = DynamicBudgetManager::new("smartcode-3-opus");
        mgr.update_actual(10_000, 3_000, 50_000);

        assert!(mgr.has_reallocated);
        assert_eq!(mgr.actual_system_tokens, 10_000);
        assert_eq!(mgr.last_conversation_tokens, 50_000);
    }

    #[test]
    fn test_dynamic_budget_manager_check() {
        let mut mgr = DynamicBudgetManager::new("smartcode-3-opus");
        mgr.update_actual(10_000, 3_000, 1_000);
        let result = mgr.check();
        assert!(matches!(result, BudgetCheckResult::Ok { .. }));
    }

    #[test]
    fn test_dynamic_budget_manager_remaining() {
        let mut mgr = DynamicBudgetManager::new("smartcode-3-opus");
        mgr.update_actual(10_000, 3_000, 50_000);
        let remaining = mgr.remaining_conversation_tokens();
        assert!(remaining > 0);
    }

    #[test]
    fn test_dynamic_budget_manager_usage_pct() {
        let mut mgr = DynamicBudgetManager::new("smartcode-3-opus");
        mgr.update_actual(10_000, 3_000, 0);
        assert!((mgr.usage_pct() - 0.0).abs() < 0.001);

        mgr.update_actual(10_000, 3_000, mgr.budget.conversation_budget);
        assert!((mgr.usage_pct() - 1.0).abs() < 0.01);
    }

    #[test]
    fn test_saturating_reserves() {
        // Reserves larger than context window should not panic
        let budget = TokenBudget::with_reserves(100, 200, 200, 200);
        assert_eq!(budget.conversation_budget, 0);
    }
}
