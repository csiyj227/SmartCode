//! Stop-hook evaluation for the query loop.
//!
//! Each turn, the engine runs a chain of [`StopHook`] implementations.
//! The first hook that returns `Some(StopReason)` terminates the loop.

use std::time::Duration;

use async_trait::async_trait;

use super::token_budget::BudgetStatus;

// ---------------------------------------------------------------------------
// StopReason
// ---------------------------------------------------------------------------

/// Why the query loop stopped.
#[derive(Debug, Clone, PartialEq)]
pub enum StopReason {
    /// The user explicitly cancelled.
    UserCancel,
    /// Token budget was exceeded.
    BudgetExceeded,
    /// Maximum turns reached.
    MaxTurnsReached,
    /// The model emitted a stop sequence.
    ModelStopSequence,
    /// A tool produced an unrecoverable error.
    ToolError(String),
    /// The model decided it has nothing more to do.
    NoMoreActions,
    /// Task completed automatically (no more tool use).
    AutoComplete,
    /// The model used the end_turn tool.
    EndTurnTool,
    /// Wall-clock timeout.
    Timeout,
}

impl std::fmt::Display for StopReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UserCancel => write!(f, "user cancelled"),
            Self::BudgetExceeded => write!(f, "budget exceeded"),
            Self::MaxTurnsReached => write!(f, "max turns reached"),
            Self::ModelStopSequence => write!(f, "model stop sequence"),
            Self::ToolError(e) => write!(f, "tool error: {}", e),
            Self::NoMoreActions => write!(f, "no more actions"),
            Self::AutoComplete => write!(f, "auto complete"),
            Self::EndTurnTool => write!(f, "end_turn tool"),
            Self::Timeout => write!(f, "timeout"),
        }
    }
}

// ---------------------------------------------------------------------------
// StopContext
// ---------------------------------------------------------------------------

/// Contextual information passed to each stop hook.
#[derive(Debug, Clone)]
pub struct StopContext {
    /// How many turns have been completed.
    pub turn_count: usize,
    /// Total tokens consumed so far (input + output).
    pub total_tokens: usize,
    /// Text of the most recent assistant response (if any).
    pub last_response: Option<String>,
    /// Whether the latest turn included a tool use.
    pub has_tool_use: bool,
    /// Current budget status.
    pub budget_status: BudgetStatus,
    /// Wall-clock time elapsed since query start.
    pub elapsed: Duration,
}

// ---------------------------------------------------------------------------
// StopHook trait
// ---------------------------------------------------------------------------

/// A single predicate evaluated at the end of each turn.
#[async_trait]
pub trait StopHook: Send + Sync {
    /// Return `Some(reason)` to stop, `None` to continue.
    async fn should_stop(&self, ctx: &StopContext) -> Option<StopReason>;
}

// ---------------------------------------------------------------------------
// Built-in hooks
// ---------------------------------------------------------------------------

/// Stops when the token budget is exceeded.
#[derive(Debug)]
pub struct BudgetStopHook;

#[async_trait]
impl StopHook for BudgetStopHook {
    async fn should_stop(&self, ctx: &StopContext) -> Option<StopReason> {
        if ctx.budget_status == BudgetStatus::Exceeded {
            Some(StopReason::BudgetExceeded)
        } else {
            None
        }
    }
}

/// Stops when the turn count reaches the configured maximum.
#[derive(Debug)]
pub struct MaxTurnsStopHook {
    pub max: usize,
}

#[async_trait]
impl StopHook for MaxTurnsStopHook {
    async fn should_stop(&self, ctx: &StopContext) -> Option<StopReason> {
        if ctx.turn_count >= self.max {
            Some(StopReason::MaxTurnsReached)
        } else {
            None
        }
    }
}

/// Stops when the model signals end-of-turn (no tool use in the response).
#[derive(Debug)]
pub struct EndTurnStopHook;

#[async_trait]
impl StopHook for EndTurnStopHook {
    async fn should_stop(&self, ctx: &StopContext) -> Option<StopReason> {
        // If the model produced a response but did NOT request any tool use,
        // it has decided the task is complete.
        if ctx.last_response.is_some() && !ctx.has_tool_use {
            Some(StopReason::EndTurnTool)
        } else {
            None
        }
    }
}

/// Stops after a wall-clock timeout.
#[derive(Debug)]
pub struct TimeoutStopHook {
    pub timeout: Duration,
}

#[async_trait]
impl StopHook for TimeoutStopHook {
    async fn should_stop(&self, ctx: &StopContext) -> Option<StopReason> {
        if ctx.elapsed >= self.timeout {
            Some(StopReason::Timeout)
        } else {
            None
        }
    }
}

// ---------------------------------------------------------------------------
// StopHookChain
// ---------------------------------------------------------------------------

/// Ordered list of stop hooks evaluated sequentially.
pub struct StopHookChain {
    hooks: Vec<Box<dyn StopHook>>,
}

impl StopHookChain {
    /// Create an empty chain.
    pub fn new() -> Self {
        Self { hooks: Vec::new() }
    }

    /// Append a hook to the chain.
    pub fn add(&mut self, hook: Box<dyn StopHook>) -> &mut Self {
        self.hooks.push(hook);
        self
    }

    /// Evaluate hooks in order; return the first `Some(StopReason)`.
    pub async fn evaluate(&self, ctx: &StopContext) -> Option<StopReason> {
        for hook in &self.hooks {
            if let Some(reason) = hook.should_stop(ctx).await {
                return Some(reason);
            }
        }
        None
    }

    /// Build a chain with the standard built-in hooks.
    pub fn default_hooks(max_turns: usize) -> Self {
        let mut chain = Self::new();
        chain.add(Box::new(BudgetStopHook));
        chain.add(Box::new(MaxTurnsStopHook { max: max_turns }));
        chain.add(Box::new(EndTurnStopHook));
        chain
    }
}

impl Default for StopHookChain {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for StopHookChain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StopHookChain")
            .field("hooks_count", &self.hooks.len())
            .finish()
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn base_ctx() -> StopContext {
        StopContext {
            turn_count: 0,
            total_tokens: 0,
            last_response: None,
            has_tool_use: false,
            budget_status: BudgetStatus::OK,
            elapsed: Duration::ZERO,
        }
    }

    #[tokio::test]
    async fn test_budget_hook_ok() {
        let hook = BudgetStopHook;
        let ctx = base_ctx();
        assert!(hook.should_stop(&ctx).await.is_none());
    }

    #[tokio::test]
    async fn test_budget_hook_exceeded() {
        let hook = BudgetStopHook;
        let mut ctx = base_ctx();
        ctx.budget_status = BudgetStatus::Exceeded;
        assert_eq!(
            hook.should_stop(&ctx).await,
            Some(StopReason::BudgetExceeded)
        );
    }

    #[tokio::test]
    async fn test_max_turns_hook_below() {
        let hook = MaxTurnsStopHook { max: 10 };
        let mut ctx = base_ctx();
        ctx.turn_count = 5;
        assert!(hook.should_stop(&ctx).await.is_none());
    }

    #[tokio::test]
    async fn test_max_turns_hook_reached() {
        let hook = MaxTurnsStopHook { max: 10 };
        let mut ctx = base_ctx();
        ctx.turn_count = 10;
        assert_eq!(
            hook.should_stop(&ctx).await,
            Some(StopReason::MaxTurnsReached)
        );
    }

    #[tokio::test]
    async fn test_end_turn_hook_with_tool_use() {
        let hook = EndTurnStopHook;
        let mut ctx = base_ctx();
        ctx.last_response = Some("thinking...".into());
        ctx.has_tool_use = true;
        assert!(hook.should_stop(&ctx).await.is_none());
    }

    #[tokio::test]
    async fn test_end_turn_hook_no_tool_use() {
        let hook = EndTurnStopHook;
        let mut ctx = base_ctx();
        ctx.last_response = Some("Done.".into());
        ctx.has_tool_use = false;
        assert_eq!(
            hook.should_stop(&ctx).await,
            Some(StopReason::EndTurnTool)
        );
    }

    #[tokio::test]
    async fn test_timeout_hook_not_expired() {
        let hook = TimeoutStopHook {
            timeout: Duration::from_secs(60),
        };
        let mut ctx = base_ctx();
        ctx.elapsed = Duration::from_secs(30);
        assert!(hook.should_stop(&ctx).await.is_none());
    }

    #[tokio::test]
    async fn test_timeout_hook_expired() {
        let hook = TimeoutStopHook {
            timeout: Duration::from_secs(60),
        };
        let mut ctx = base_ctx();
        ctx.elapsed = Duration::from_secs(61);
        assert_eq!(hook.should_stop(&ctx).await, Some(StopReason::Timeout));
    }

    #[tokio::test]
    async fn test_chain_returns_first_match() {
        let mut chain = StopHookChain::new();
        chain.add(Box::new(MaxTurnsStopHook { max: 5 }));
        chain.add(Box::new(BudgetStopHook));

        let mut ctx = base_ctx();
        ctx.turn_count = 6;
        ctx.budget_status = BudgetStatus::Exceeded;

        // MaxTurns fires first.
        assert_eq!(
            chain.evaluate(&ctx).await,
            Some(StopReason::MaxTurnsReached)
        );
    }

    #[tokio::test]
    async fn test_chain_none_when_all_pass() {
        let chain = StopHookChain::default_hooks(50);
        let ctx = base_ctx();
        assert!(chain.evaluate(&ctx).await.is_none());
    }

    #[tokio::test]
    async fn test_default_hooks_has_budget_and_turns() {
        let chain = StopHookChain::default_hooks(10);
        // 3 built-in hooks
        assert_eq!(chain.hooks.len(), 3);
    }

    #[test]
    fn test_stop_reason_display() {
        assert_eq!(StopReason::UserCancel.to_string(), "user cancelled");
        assert_eq!(
            StopReason::ToolError("oops".into()).to_string(),
            "tool error: oops"
        );
    }
}
