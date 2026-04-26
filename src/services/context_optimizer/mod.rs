//! Context window optimizer
//!
//! Analyzes and optimizes context window usage by calculating token
//! budgets, suggesting compaction points, and tracking utilization
//! over time. Helps prevent hitting model context limits.

use serde::{Deserialize, Serialize};

/// Token budget configuration for a model.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenBudget {
    /// Maximum context window size in tokens.
    pub max_context_tokens: u64,
    /// Reserved tokens for the system prompt.
    pub system_prompt_tokens: u64,
    /// Reserved tokens for the expected output.
    pub output_reserve_tokens: u64,
    /// Threshold (0.0..1.0) at which to suggest compaction.
    pub compaction_threshold: f64,
}

impl TokenBudget {
    /// Create a budget for a specific model context size.
    pub fn for_model(max_context_tokens: u64) -> Self {
        Self {
            max_context_tokens,
            system_prompt_tokens: 2000,
            output_reserve_tokens: 4096,
            compaction_threshold: 0.8,
        }
    }

    /// Tokens available for conversation history.
    pub fn available_for_history(&self) -> u64 {
        self.max_context_tokens
            .saturating_sub(self.system_prompt_tokens)
            .saturating_sub(self.output_reserve_tokens)
    }

    /// Whether the given token count exceeds the compaction threshold.
    pub fn should_compact(&self, current_tokens: u64) -> bool {
        let available = self.available_for_history();
        if available == 0 {
            return false;
        }
        (current_tokens as f64 / available as f64) >= self.compaction_threshold
    }

    /// Remaining tokens before hitting the limit.
    pub fn remaining(&self, current_tokens: u64) -> u64 {
        self.available_for_history().saturating_sub(current_tokens)
    }

    /// Current utilization as a fraction (0.0..1.0+).
    pub fn utilization(&self, current_tokens: u64) -> f64 {
        let available = self.available_for_history();
        if available == 0 {
            return 0.0;
        }
        current_tokens as f64 / available as f64
    }
}

impl Default for TokenBudget {
    fn default() -> Self {
        Self::for_model(200_000) // SmartCode 3 default
    }
}

/// A snapshot of context utilization at a point in time.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UtilizationSnapshot {
    /// Monotonic index of the snapshot (e.g., message turn number).
    pub turn: u64,
    /// Tokens used at this point.
    pub tokens_used: u64,
    /// Total tokens available.
    pub tokens_available: u64,
    /// Number of messages in the context.
    pub message_count: u32,
}

impl UtilizationSnapshot {
    /// Utilization percentage (0.0..100.0+).
    pub fn utilization_pct(&self) -> f64 {
        if self.tokens_available == 0 {
            return 0.0;
        }
        (self.tokens_used as f64 / self.tokens_available as f64) * 100.0
    }
}

/// Suggestion for how to compact the context.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CompactionSuggestion {
    /// No compaction needed.
    None,
    /// Summarize older messages, keeping the last N turns.
    SummarizeOlderTurns { keep_recent: u32 },
    /// Remove tool results older than N turns.
    PruneOldToolResults { older_than_turns: u32 },
    /// Truncate long tool outputs to a max length.
    TruncateToolOutputs { max_chars: usize },
    /// Full context compaction is needed urgently.
    UrgentCompaction,
}

/// Tracks context window usage over a session and suggests optimizations.
#[derive(Debug)]
pub struct ContextOptimizer {
    budget: TokenBudget,
    history: Vec<UtilizationSnapshot>,
    current_tokens: u64,
    current_message_count: u32,
    turn_counter: u64,
    compaction_count: u32,
}

impl ContextOptimizer {
    /// Create a new optimizer with the given budget.
    pub fn new(budget: TokenBudget) -> Self {
        Self {
            budget,
            history: Vec::new(),
            current_tokens: 0,
            current_message_count: 0,
            turn_counter: 0,
            compaction_count: 0,
        }
    }

    /// Create with default budget (200k context).
    pub fn with_defaults() -> Self {
        Self::new(TokenBudget::default())
    }

    /// Record a new turn with its token count.
    pub fn record_turn(&mut self, tokens_in_turn: u64, messages_added: u32) {
        self.current_tokens += tokens_in_turn;
        self.current_message_count += messages_added;
        self.turn_counter += 1;

        self.history.push(UtilizationSnapshot {
            turn: self.turn_counter,
            tokens_used: self.current_tokens,
            tokens_available: self.budget.available_for_history(),
            message_count: self.current_message_count,
        });
    }

    /// Set the absolute current token count (e.g., after compaction).
    pub fn set_current_tokens(&mut self, tokens: u64, message_count: u32) {
        self.current_tokens = tokens;
        self.current_message_count = message_count;
    }

    /// Record that a compaction was performed.
    pub fn record_compaction(&mut self, new_token_count: u64, new_message_count: u32) {
        self.compaction_count += 1;
        self.current_tokens = new_token_count;
        self.current_message_count = new_message_count;
    }

    /// Current utilization fraction.
    pub fn utilization(&self) -> f64 {
        self.budget.utilization(self.current_tokens)
    }

    /// Whether compaction is recommended.
    pub fn should_compact(&self) -> bool {
        self.budget.should_compact(self.current_tokens)
    }

    /// Remaining tokens before the limit.
    pub fn remaining_tokens(&self) -> u64 {
        self.budget.remaining(self.current_tokens)
    }

    /// Get a compaction suggestion based on current state.
    pub fn suggest_compaction(&self) -> CompactionSuggestion {
        let util = self.utilization();

        if util < self.budget.compaction_threshold {
            return CompactionSuggestion::None;
        }

        if util >= 0.95 {
            return CompactionSuggestion::UrgentCompaction;
        }

        if util >= 0.9 {
            // Keep fewer recent turns for aggressive compaction
            return CompactionSuggestion::SummarizeOlderTurns { keep_recent: 4 };
        }

        if self.current_message_count > 20 {
            return CompactionSuggestion::PruneOldToolResults {
                older_than_turns: 10,
            };
        }

        CompactionSuggestion::TruncateToolOutputs { max_chars: 2000 }
    }

    /// Get the utilization history.
    pub fn history(&self) -> &[UtilizationSnapshot] {
        &self.history
    }

    /// Number of compactions performed so far.
    pub fn compaction_count(&self) -> u32 {
        self.compaction_count
    }

    /// Average tokens per turn (based on history).
    pub fn avg_tokens_per_turn(&self) -> f64 {
        if self.turn_counter == 0 {
            return 0.0;
        }
        self.current_tokens as f64 / self.turn_counter as f64
    }

    /// Estimate how many more turns fit before compaction is needed.
    pub fn estimated_turns_remaining(&self) -> u64 {
        let avg = self.avg_tokens_per_turn();
        if avg <= 0.0 {
            return u64::MAX;
        }
        let remaining = self.remaining_tokens() as f64;
        (remaining / avg) as u64
    }

    /// Generate a status string for display.
    pub fn status_line(&self) -> String {
        let util_pct = self.utilization() * 100.0;
        let remaining = self.remaining_tokens();
        let est_turns = self.estimated_turns_remaining();

        if est_turns == u64::MAX {
            format!(
                "Context: {:.0}% used, {} tokens remaining",
                util_pct, remaining,
            )
        } else {
            format!(
                "Context: {:.0}% used, {} tokens remaining (~{} turns)",
                util_pct, remaining, est_turns,
            )
        }
    }

    /// Access the budget configuration.
    pub fn budget(&self) -> &TokenBudget {
        &self.budget
    }
}

// ── Message priority scoring ──

/// Role weight used in priority scoring.
fn role_weight(role: &str) -> f64 {
    match role {
        "system" => 1.0,
        "user" => 0.8,
        "assistant" => 0.7,
        "tool" => 0.5,
        _ => 0.3,
    }
}

/// A scored message for pruning decisions.
#[derive(Debug, Clone)]
pub struct ScoredMessage {
    /// Index in the original message list.
    pub index: usize,
    /// Priority score (higher = more important to keep).
    pub score: f64,
    /// Role of the message.
    pub role: String,
    /// Approximate token count.
    pub token_estimate: u64,
}

/// Scores messages in a conversation for pruning priority.
///
/// Scoring factors:
/// - Recency: recent messages score higher (exponential decay).
/// - Role weight: system > user > assistant > tool.
/// - Tool result proximity: tool results within `tool_recency_window` of the
///   latest turn get a bonus.
/// - Content length: very short messages get a small penalty (less information).
pub fn score_messages(
    messages: &[(String, String, u64)], // (role, content, token_estimate)
    tool_recency_window: usize,
) -> Vec<ScoredMessage> {
    let n = messages.len();
    if n == 0 {
        return Vec::new();
    }

    let mut scored = Vec::with_capacity(n);
    for (i, (role, content, token_est)) in messages.iter().enumerate() {
        // Recency: exponential decay from 1.0 (newest) to near 0 (oldest).
        let recency = if n <= 1 {
            1.0
        } else {
            let pos = i as f64 / (n - 1) as f64; // 0.0 = oldest, 1.0 = newest
            pos.powi(2) * 0.6 + 0.4 // range [0.4, 1.0]
        };

        let rw = role_weight(role);

        // Tool result proximity bonus
        let tool_bonus = if role == "tool" && i + tool_recency_window >= n {
            0.3
        } else {
            0.0
        };

        // Content length factor: very short content is less valuable
        let len_factor = if content.len() < 20 {
            0.8
        } else if content.len() > 2000 {
            0.9 // long tool outputs are slightly penalized
        } else {
            1.0
        };

        let score = recency * rw * len_factor + tool_bonus;

        scored.push(ScoredMessage {
            index: i,
            score,
            role: role.clone(),
            token_estimate: *token_est,
        });
    }

    scored
}

/// Select messages to keep to fit within a token budget, preserving the
/// highest-scored messages. Always keeps the system prompt (index 0 if role == "system")
/// and the most recent `min_recent` messages.
pub fn select_messages_for_budget(
    scored: &[ScoredMessage],
    token_budget: u64,
    min_recent: usize,
) -> Vec<usize> {
    if scored.is_empty() {
        return Vec::new();
    }

    let n = scored.len();
    let mut must_keep: Vec<usize> = Vec::new();

    // Always keep system prompt
    if scored[0].role == "system" {
        must_keep.push(0);
    }

    // Always keep the most recent messages
    let recent_start = n.saturating_sub(min_recent);
    for i in recent_start..n {
        if !must_keep.contains(&scored[i].index) {
            must_keep.push(scored[i].index);
        }
    }

    let mut tokens_used: u64 = must_keep
        .iter()
        .map(|&idx| scored[idx].token_estimate)
        .sum();

    // Sort remaining by score descending and greedily add
    let mut candidates: Vec<&ScoredMessage> = scored
        .iter()
        .filter(|s| !must_keep.contains(&s.index))
        .collect();
    candidates.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));

    for candidate in candidates {
        if tokens_used + candidate.token_estimate <= token_budget {
            must_keep.push(candidate.index);
            tokens_used += candidate.token_estimate;
        }
    }

    must_keep.sort();
    must_keep
}

// ── System prompt optimization ──

/// Deduplicate repeated lines in a system prompt.
pub fn dedup_system_prompt(prompt: &str) -> String {
    let mut seen = std::collections::HashSet::new();
    let mut result = Vec::new();
    for line in prompt.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            // Keep blank lines for readability but limit consecutive blanks
            if result.last().map(|l: &String| l.trim().is_empty()).unwrap_or(false) {
                continue;
            }
            result.push(String::new());
        } else if seen.insert(trimmed.to_string()) {
            result.push(line.to_string());
        }
    }
    // Trim trailing blank lines
    while result.last().map(|l| l.trim().is_empty()).unwrap_or(false) {
        result.pop();
    }
    result.join("\n")
}

/// Compress a system prompt by removing excessive whitespace and shortening
/// common boilerplate patterns.
pub fn compress_system_prompt(prompt: &str) -> String {
    let mut result = String::with_capacity(prompt.len());
    let mut prev_blank = false;

    for line in prompt.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if !prev_blank {
                result.push('\n');
                prev_blank = true;
            }
            continue;
        }
        prev_blank = false;

        // Collapse multiple spaces within lines
        let compressed: String = trimmed
            .split_whitespace()
            .collect::<Vec<&str>>()
            .join(" ");
        result.push_str(&compressed);
        result.push('\n');
    }

    // Trim final newline
    if result.ends_with('\n') {
        result.pop();
    }
    result
}

// ── Context window utilization metrics ──

/// Detailed metrics about context window utilization.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContextMetrics {
    /// Current utilization percentage (0.0..100.0).
    pub utilization_pct: f64,
    /// Tokens used by system prompt.
    pub system_tokens: u64,
    /// Tokens used by user messages.
    pub user_tokens: u64,
    /// Tokens used by assistant messages.
    pub assistant_tokens: u64,
    /// Tokens used by tool results.
    pub tool_tokens: u64,
    /// Average tokens per turn.
    pub avg_tokens_per_turn: f64,
    /// Estimated turns remaining before hitting limit.
    pub estimated_turns_remaining: u64,
    /// Number of compactions performed.
    pub compaction_count: u32,
    /// Growth rate: tokens per turn trend (positive = growing).
    pub growth_rate: f64,
}

/// Compute detailed context metrics from per-role token counts.
pub fn compute_context_metrics(
    system_tokens: u64,
    user_tokens: u64,
    assistant_tokens: u64,
    tool_tokens: u64,
    budget: &TokenBudget,
    turn_count: u64,
    compaction_count: u32,
    history: &[UtilizationSnapshot],
) -> ContextMetrics {
    let total_used = system_tokens + user_tokens + assistant_tokens + tool_tokens;
    let available = budget.available_for_history();
    let utilization_pct = if available > 0 {
        (total_used as f64 / available as f64) * 100.0
    } else {
        0.0
    };

    let avg_tokens_per_turn = if turn_count > 0 {
        total_used as f64 / turn_count as f64
    } else {
        0.0
    };

    let estimated_turns_remaining = if avg_tokens_per_turn > 0.0 {
        let remaining = available.saturating_sub(total_used) as f64;
        (remaining / avg_tokens_per_turn) as u64
    } else {
        u64::MAX
    };

    // Compute growth rate from history (linear regression slope on tokens_used)
    let growth_rate = if history.len() >= 2 {
        let n = history.len() as f64;
        let sum_x: f64 = history.iter().map(|s| s.turn as f64).sum();
        let sum_y: f64 = history.iter().map(|s| s.tokens_used as f64).sum();
        let sum_xy: f64 = history.iter().map(|s| s.turn as f64 * s.tokens_used as f64).sum();
        let sum_x2: f64 = history.iter().map(|s| (s.turn as f64).powi(2)).sum();
        let denom = n * sum_x2 - sum_x * sum_x;
        if denom.abs() > 0.001 {
            (n * sum_xy - sum_x * sum_y) / denom
        } else {
            0.0
        }
    } else {
        0.0
    };

    ContextMetrics {
        utilization_pct,
        system_tokens,
        user_tokens,
        assistant_tokens,
        tool_tokens,
        avg_tokens_per_turn,
        estimated_turns_remaining,
        compaction_count,
        growth_rate,
    }
}

// ── Adaptive strategy selection ──

/// Strategy the optimizer recommends based on conversation patterns.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum OptimizationStrategy {
    /// No optimization needed.
    None,
    /// Summarize older turns, keeping recent context.
    Summarize { keep_recent_turns: u32 },
    /// Prune tool results from older turns.
    PruneToolResults { older_than_turns: u32 },
    /// Truncate long outputs (e.g., large file reads).
    TruncateLongOutputs { max_chars: usize },
    /// Compress system prompt.
    CompressSystemPrompt,
    /// Drop all tool results and keep only assistant summaries.
    DropAllToolResults,
    /// Emergency: keep only system prompt and last N messages.
    Emergency { keep_last: u32 },
}

/// Select an optimization strategy based on current metrics and conversation patterns.
pub fn select_strategy(
    utilization_pct: f64,
    growth_rate: f64,
    tool_token_ratio: f64,
    message_count: u32,
    compaction_count: u32,
) -> OptimizationStrategy {
    // Emergency threshold
    if utilization_pct >= 95.0 {
        return OptimizationStrategy::Emergency { keep_last: 4 };
    }

    // If previously compacted multiple times and still growing fast, be aggressive
    if compaction_count >= 3 && utilization_pct >= 80.0 {
        return OptimizationStrategy::DropAllToolResults;
    }

    // High utilization
    if utilization_pct >= 90.0 {
        return OptimizationStrategy::Summarize { keep_recent_turns: 4 };
    }

    // Moderate utilization with high growth
    if utilization_pct >= 70.0 && growth_rate > 2000.0 {
        // Tool-heavy conversations: prune tool results first
        if tool_token_ratio > 0.4 {
            return OptimizationStrategy::PruneToolResults { older_than_turns: 8 };
        }
        return OptimizationStrategy::TruncateLongOutputs { max_chars: 2000 };
    }

    // Moderate utilization
    if utilization_pct >= 60.0 {
        if tool_token_ratio > 0.5 {
            return OptimizationStrategy::PruneToolResults { older_than_turns: 12 };
        }
        if message_count > 30 {
            return OptimizationStrategy::Summarize { keep_recent_turns: 10 };
        }
        return OptimizationStrategy::CompressSystemPrompt;
    }

    OptimizationStrategy::None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_token_budget_available() {
        let budget = TokenBudget {
            max_context_tokens: 100_000,
            system_prompt_tokens: 2000,
            output_reserve_tokens: 4096,
            compaction_threshold: 0.8,
        };
        assert_eq!(budget.available_for_history(), 93904);
    }

    #[test]
    fn test_should_compact_below_threshold() {
        let budget = TokenBudget::for_model(100_000);
        // Available = 100000 - 2000 - 4096 = 93904
        // 80% of 93904 = 75123
        assert!(!budget.should_compact(50_000));
    }

    #[test]
    fn test_should_compact_above_threshold() {
        let budget = TokenBudget::for_model(100_000);
        assert!(budget.should_compact(80_000));
    }

    #[test]
    fn test_utilization_calculation() {
        let budget = TokenBudget::for_model(100_000);
        let avail = budget.available_for_history();
        let util = budget.utilization(avail / 2);
        assert!((util - 0.5).abs() < 0.01);
    }

    #[test]
    fn test_remaining_tokens() {
        let budget = TokenBudget::for_model(100_000);
        let avail = budget.available_for_history();
        assert_eq!(budget.remaining(avail), 0);
        assert_eq!(budget.remaining(0), avail);
    }

    #[test]
    fn test_optimizer_record_turn() {
        let mut opt = ContextOptimizer::with_defaults();
        opt.record_turn(1000, 2);
        opt.record_turn(2000, 2);
        assert_eq!(opt.history().len(), 2);
        assert!((opt.avg_tokens_per_turn() - 1500.0).abs() < 0.01);
    }

    #[test]
    fn test_optimizer_suggest_none() {
        let opt = ContextOptimizer::with_defaults();
        assert_eq!(opt.suggest_compaction(), CompactionSuggestion::None);
    }

    #[test]
    fn test_optimizer_suggest_urgent() {
        let budget = TokenBudget::for_model(10_000);
        let mut opt = ContextOptimizer::new(budget);
        // Available = 10000 - 2000 - 4096 = 3904
        // 95% of 3904 = 3708
        opt.record_turn(3800, 10);
        assert_eq!(opt.suggest_compaction(), CompactionSuggestion::UrgentCompaction);
    }

    #[test]
    fn test_optimizer_record_compaction() {
        let mut opt = ContextOptimizer::with_defaults();
        opt.record_turn(100_000, 50);
        opt.record_compaction(10_000, 5);
        assert_eq!(opt.compaction_count(), 1);
        assert!(!opt.should_compact());
    }

    #[test]
    fn test_estimated_turns_remaining() {
        let mut opt = ContextOptimizer::with_defaults();
        opt.record_turn(1000, 1);
        opt.record_turn(1000, 1);
        // avg = 1000, remaining = available - 2000
        let remaining = opt.remaining_tokens();
        let est = opt.estimated_turns_remaining();
        assert_eq!(est, remaining / 1000);
    }

    #[test]
    fn test_estimated_turns_no_history() {
        let opt = ContextOptimizer::with_defaults();
        assert_eq!(opt.estimated_turns_remaining(), u64::MAX);
    }

    #[test]
    fn test_status_line() {
        let mut opt = ContextOptimizer::with_defaults();
        opt.record_turn(1000, 1);
        let status = opt.status_line();
        assert!(status.contains("Context:"));
        assert!(status.contains("remaining"));
    }

    #[test]
    fn test_utilization_snapshot_pct() {
        let snap = UtilizationSnapshot {
            turn: 1,
            tokens_used: 5000,
            tokens_available: 10000,
            message_count: 5,
        };
        assert!((snap.utilization_pct() - 50.0).abs() < 0.01);
    }

    #[test]
    fn test_set_current_tokens() {
        let mut opt = ContextOptimizer::with_defaults();
        opt.record_turn(5000, 10);
        opt.set_current_tokens(1000, 2);
        assert!((opt.utilization() * opt.budget().available_for_history() as f64 - 1000.0).abs() < 1.0);
    }

    // --- New tests ---

    #[test]
    fn test_score_messages_recency() {
        let messages = vec![
            ("user".to_string(), "old message".to_string(), 100u64),
            ("assistant".to_string(), "old reply".to_string(), 150),
            ("user".to_string(), "recent question".to_string(), 100),
            ("assistant".to_string(), "recent answer".to_string(), 200),
        ];
        let scored = score_messages(&messages, 3);
        assert_eq!(scored.len(), 4);
        // Most recent should have higher score than oldest
        assert!(scored[3].score > scored[0].score);
    }

    #[test]
    fn test_score_messages_tool_bonus() {
        let messages = vec![
            ("user".to_string(), "read file".to_string(), 50u64),
            ("tool".to_string(), "file contents here...".repeat(10), 500),
            ("assistant".to_string(), "here is the result".to_string(), 100),
        ];
        // window=3 means all tool results within 3 of end get bonus
        let scored = score_messages(&messages, 3);
        let tool_msg = &scored[1];
        assert!(tool_msg.score > 0.5, "Tool near recent turns should get bonus");
    }

    #[test]
    fn test_score_messages_empty() {
        let scored = score_messages(&[], 3);
        assert!(scored.is_empty());
    }

    #[test]
    fn test_select_messages_for_budget() {
        let messages = vec![
            ("system".to_string(), "You are helpful".to_string(), 50u64),
            ("user".to_string(), "old question".to_string(), 100),
            ("assistant".to_string(), "old answer".to_string(), 200),
            ("user".to_string(), "new question".to_string(), 100),
            ("assistant".to_string(), "new answer".to_string(), 200),
        ];
        let scored = score_messages(&messages, 3);
        // Budget of 400 tokens, keep 2 recent
        let selected = select_messages_for_budget(&scored, 400, 2);
        // Must include system (0) and last 2 (3, 4)
        assert!(selected.contains(&0));
        assert!(selected.contains(&3));
        assert!(selected.contains(&4));
    }

    #[test]
    fn test_dedup_system_prompt() {
        let prompt = "You are a helpful assistant.\nBe concise.\nYou are a helpful assistant.\nBe concise.\nProvide code examples.";
        let deduped = dedup_system_prompt(prompt);
        assert_eq!(
            deduped,
            "You are a helpful assistant.\nBe concise.\nProvide code examples."
        );
    }

    #[test]
    fn test_compress_system_prompt() {
        let prompt = "  You   are   helpful.  \n\n\n\nBe   concise.  \n\n  Provide   examples.  ";
        let compressed = compress_system_prompt(prompt);
        assert_eq!(compressed, "You are helpful.\n\nBe concise.\n\nProvide examples.");
    }

    #[test]
    fn test_compute_context_metrics() {
        let budget = TokenBudget::for_model(100_000);
        let history = vec![
            UtilizationSnapshot { turn: 1, tokens_used: 1000, tokens_available: 93904, message_count: 2 },
            UtilizationSnapshot { turn: 2, tokens_used: 2500, tokens_available: 93904, message_count: 4 },
        ];
        let metrics = compute_context_metrics(500, 1000, 800, 200, &budget, 2, 0, &history);
        assert!(metrics.utilization_pct > 0.0);
        assert!(metrics.utilization_pct < 10.0);
        assert!(metrics.growth_rate > 0.0); // tokens are growing
        assert_eq!(metrics.compaction_count, 0);
    }

    #[test]
    fn test_select_strategy_none() {
        let strategy = select_strategy(30.0, 500.0, 0.2, 10, 0);
        assert_eq!(strategy, OptimizationStrategy::None);
    }

    #[test]
    fn test_select_strategy_emergency() {
        let strategy = select_strategy(96.0, 5000.0, 0.5, 50, 0);
        assert_eq!(strategy, OptimizationStrategy::Emergency { keep_last: 4 });
    }

    #[test]
    fn test_select_strategy_prune_tools() {
        let strategy = select_strategy(75.0, 3000.0, 0.6, 20, 0);
        assert_eq!(strategy, OptimizationStrategy::PruneToolResults { older_than_turns: 8 });
    }

    #[test]
    fn test_select_strategy_drop_all_tools_after_many_compactions() {
        let strategy = select_strategy(85.0, 2000.0, 0.3, 40, 3);
        assert_eq!(strategy, OptimizationStrategy::DropAllToolResults);
    }

    #[test]
    fn test_select_strategy_summarize_high_util() {
        let strategy = select_strategy(92.0, 1000.0, 0.2, 25, 1);
        assert_eq!(strategy, OptimizationStrategy::Summarize { keep_recent_turns: 4 });
    }
}
