//! Query engine — orchestrates turns, budget tracking, stop evaluation,
//! compaction, and result collection for a single query run.

use std::time::{Duration, Instant};

use super::config::QueryConfig;
use super::stop_hooks::{StopContext, StopHookChain, StopReason};
use super::token_budget::TokenBudget;

// ---------------------------------------------------------------------------
// QueryState
// ---------------------------------------------------------------------------

/// Current phase of the query loop.
#[derive(Debug, Clone, PartialEq)]
pub enum QueryState {
    /// Engine created but query has not started.
    Idle,
    /// Actively running turns.
    Running,
    /// Waiting for tool execution results.
    WaitingForTool,
    /// Waiting for user input (e.g. permission prompt).
    WaitingForUser,
    /// Context is being compacted.
    Compact,
    /// Query has stopped for the given reason.
    Stopped(StopReason),
}

// ---------------------------------------------------------------------------
// QueryTurn
// ---------------------------------------------------------------------------

/// Record of a single completed turn.
#[derive(Debug, Clone)]
pub struct QueryTurn {
    pub turn_number: usize,
    pub input_tokens: usize,
    pub output_tokens: usize,
    pub tool_uses: Vec<String>,
    pub duration: Duration,
    pub timestamp: Instant,
}

// ---------------------------------------------------------------------------
// QueryResult
// ---------------------------------------------------------------------------

/// Final summary returned when the query loop finishes.
#[derive(Debug, Clone)]
pub struct QueryResult {
    pub turns: Vec<QueryTurn>,
    pub stop_reason: StopReason,
    pub total_input_tokens: usize,
    pub total_output_tokens: usize,
    pub total_duration: Duration,
}

// ---------------------------------------------------------------------------
// QueryEngine
// ---------------------------------------------------------------------------

/// The main query-loop orchestrator.
///
/// Callers drive the loop externally (fetch model response, run tools, etc.)
/// and feed results back through `record_turn` / `set_state`. The engine
/// decides whether to continue, compact, or stop.
pub struct QueryEngine {
    config: QueryConfig,
    budget: TokenBudget,
    stop_chain: StopHookChain,
    state: QueryState,
    history: Vec<QueryTurn>,
    start_time: Instant,
}

impl QueryEngine {
    /// Build a new engine from configuration.
    pub fn new(config: QueryConfig) -> Self {
        let budget = TokenBudget::from_model(&config.model);
        let stop_chain = StopHookChain::default_hooks(config.max_turns);
        Self {
            config,
            budget,
            stop_chain,
            state: QueryState::Idle,
            history: Vec::new(),
            start_time: Instant::now(),
        }
    }

    // -- accessors ----------------------------------------------------------

    /// Current state.
    pub fn state(&self) -> &QueryState {
        &self.state
    }

    /// Whether the engine is in the `Running` state.
    pub fn is_running(&self) -> bool {
        self.state == QueryState::Running
    }

    /// Number of completed turns.
    pub fn turn_count(&self) -> usize {
        self.history.len()
    }

    /// Read-only access to the token budget.
    pub fn budget(&self) -> &TokenBudget {
        &self.budget
    }

    /// Mutable access to the token budget (e.g. for manual adjustments).
    pub fn budget_mut(&mut self) -> &mut TokenBudget {
        &mut self.budget
    }

    /// Read-only access to the config.
    pub fn config(&self) -> &QueryConfig {
        &self.config
    }

    /// Completed turn history.
    pub fn history(&self) -> &[QueryTurn] {
        &self.history
    }

    // -- turn lifecycle -----------------------------------------------------

    /// Record a completed turn and update the budget.
    pub fn record_turn(
        &mut self,
        input_tokens: usize,
        output_tokens: usize,
        tool_uses: Vec<String>,
        duration: Duration,
    ) {
        let turn = QueryTurn {
            turn_number: self.history.len() + 1,
            input_tokens,
            output_tokens,
            tool_uses,
            duration,
            timestamp: Instant::now(),
        };
        self.history.push(turn);
        self.budget.record_usage(input_tokens, output_tokens);
        self.budget.record_turn();
    }

    /// Whether the loop should keep going.
    ///
    /// Returns `false` if the engine is stopped or the budget says stop.
    pub fn should_continue(&self) -> bool {
        !matches!(self.state, QueryState::Stopped(_)) && !self.budget.should_stop()
    }

    /// Evaluate the stop-hook chain against the current context.
    pub async fn check_stop(&self) -> Option<StopReason> {
        let last_turn = self.history.last();
        let ctx = StopContext {
            turn_count: self.history.len(),
            total_tokens: self.budget.used_input + self.budget.used_output,
            last_response: None, // caller should set if needed
            has_tool_use: last_turn
                .map(|t| !t.tool_uses.is_empty())
                .unwrap_or(false),
            budget_status: self.budget.status(),
            elapsed: self.start_time.elapsed(),
        };
        self.stop_chain.evaluate(&ctx).await
    }

    // -- state transitions --------------------------------------------------

    /// Transition to a new state.
    pub fn set_state(&mut self, state: QueryState) {
        self.state = state;
    }

    /// Request context compaction.
    pub fn request_compact(&mut self) {
        self.state = QueryState::Compact;
    }

    /// Called after compaction completes — resets budget counters and resumes.
    pub fn on_compact_done(&mut self) {
        self.budget.reset_usage();
        self.state = QueryState::Running;
    }

    /// Finalise the query and produce a result summary.
    pub fn finish(&mut self, reason: StopReason) -> QueryResult {
        self.state = QueryState::Stopped(reason.clone());
        let total_input = self.history.iter().map(|t| t.input_tokens).sum();
        let total_output = self.history.iter().map(|t| t.output_tokens).sum();
        QueryResult {
            turns: self.history.clone(),
            stop_reason: reason,
            total_input_tokens: total_input,
            total_output_tokens: total_output,
            total_duration: self.start_time.elapsed(),
        }
    }

    // -- analytics ----------------------------------------------------------

    /// Average (input, output) tokens per turn.
    pub fn average_tokens_per_turn(&self) -> (usize, usize) {
        if self.history.is_empty() {
            return (0, 0);
        }
        let n = self.history.len();
        let avg_in: usize = self.history.iter().map(|t| t.input_tokens).sum::<usize>() / n;
        let avg_out: usize = self.history.iter().map(|t| t.output_tokens).sum::<usize>() / n;
        (avg_in, avg_out)
    }

    /// Human-readable summary of the engine state.
    pub fn summary(&self) -> String {
        let (avg_in, avg_out) = self.average_tokens_per_turn();
        format!(
            "QueryEngine [{}]: state={:?}, turns={}, avg_tokens=({}, {}), {}",
            self.config.model,
            self.state,
            self.history.len(),
            avg_in,
            avg_out,
            self.budget.summary(),
        )
    }
}

impl std::fmt::Debug for QueryEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QueryEngine")
            .field("model", &self.config.model)
            .field("state", &self.state)
            .field("turns", &self.history.len())
            .finish()
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn test_config() -> QueryConfig {
        QueryConfig::new("test-sess", "smartcode-sonnet-4-6").with_max_turns(10)
    }

    #[test]
    fn test_new_engine_idle() {
        let engine = QueryEngine::new(test_config());
        assert_eq!(*engine.state(), QueryState::Idle);
        assert_eq!(engine.turn_count(), 0);
        assert!(!engine.is_running());
    }

    #[test]
    fn test_set_state_running() {
        let mut engine = QueryEngine::new(test_config());
        engine.set_state(QueryState::Running);
        assert!(engine.is_running());
    }

    #[test]
    fn test_record_turn() {
        let mut engine = QueryEngine::new(test_config());
        engine.set_state(QueryState::Running);
        engine.record_turn(5_000, 1_000, vec!["Read".into()], Duration::from_secs(2));
        assert_eq!(engine.turn_count(), 1);
        assert_eq!(engine.budget().used_input, 5_000);
        assert_eq!(engine.budget().used_output, 1_000);
        assert_eq!(engine.budget().turn_count, 1);
    }

    #[test]
    fn test_should_continue_when_running() {
        let mut engine = QueryEngine::new(test_config());
        engine.set_state(QueryState::Running);
        assert!(engine.should_continue());
    }

    #[test]
    fn test_should_continue_false_when_stopped() {
        let mut engine = QueryEngine::new(test_config());
        engine.set_state(QueryState::Stopped(StopReason::UserCancel));
        assert!(!engine.should_continue());
    }

    #[test]
    fn test_request_compact() {
        let mut engine = QueryEngine::new(test_config());
        engine.set_state(QueryState::Running);
        engine.request_compact();
        assert_eq!(*engine.state(), QueryState::Compact);
    }

    #[test]
    fn test_on_compact_done_resets_budget() {
        let mut engine = QueryEngine::new(test_config());
        engine.set_state(QueryState::Running);
        engine.record_turn(50_000, 5_000, vec![], Duration::from_secs(1));
        engine.request_compact();
        engine.on_compact_done();
        assert!(engine.is_running());
        assert_eq!(engine.budget().used_input, 0);
        assert_eq!(engine.budget().used_output, 0);
        // turn_count preserved in budget
        assert_eq!(engine.budget().turn_count, 1);
    }

    #[test]
    fn test_finish_produces_result() {
        let mut engine = QueryEngine::new(test_config());
        engine.set_state(QueryState::Running);
        engine.record_turn(3_000, 500, vec!["Bash".into()], Duration::from_millis(800));
        engine.record_turn(4_000, 600, vec![], Duration::from_millis(500));

        let result = engine.finish(StopReason::EndTurnTool);
        assert_eq!(result.turns.len(), 2);
        assert_eq!(result.stop_reason, StopReason::EndTurnTool);
        assert_eq!(result.total_input_tokens, 7_000);
        assert_eq!(result.total_output_tokens, 1_100);
        assert!(matches!(engine.state(), QueryState::Stopped(_)));
    }

    #[test]
    fn test_average_tokens_per_turn() {
        let mut engine = QueryEngine::new(test_config());
        engine.record_turn(4_000, 1_000, vec![], Duration::from_secs(1));
        engine.record_turn(6_000, 3_000, vec![], Duration::from_secs(1));
        let (avg_in, avg_out) = engine.average_tokens_per_turn();
        assert_eq!(avg_in, 5_000);
        assert_eq!(avg_out, 2_000);
    }

    #[test]
    fn test_average_tokens_no_turns() {
        let engine = QueryEngine::new(test_config());
        assert_eq!(engine.average_tokens_per_turn(), (0, 0));
    }

    #[test]
    fn test_summary_contains_model() {
        let engine = QueryEngine::new(test_config());
        let s = engine.summary();
        assert!(s.contains("smartcode-sonnet-4-6"));
    }

    #[test]
    fn test_history_access() {
        let mut engine = QueryEngine::new(test_config());
        engine.record_turn(1_000, 200, vec!["Glob".into()], Duration::from_millis(100));
        let history = engine.history();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].tool_uses, vec!["Glob".to_string()]);
    }

    #[tokio::test]
    async fn test_check_stop_idle_no_stop() {
        let engine = QueryEngine::new(test_config());
        assert!(engine.check_stop().await.is_none());
    }

    #[tokio::test]
    async fn test_check_stop_budget_exceeded() {
        let mut engine = QueryEngine::new(test_config());
        engine.set_state(QueryState::Running);
        // Blow the output budget past the exceeded threshold (>95%)
        let max_out = engine.budget().max_output_tokens;
        engine.budget_mut().record_usage(0, max_out);
        let reason = engine.check_stop().await;
        assert!(reason.is_some());
    }
}
