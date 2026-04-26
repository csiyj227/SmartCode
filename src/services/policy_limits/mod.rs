//! Policy limits and usage enforcement
//!
//! Tracks per-model request counts and token usage within configurable
//! time windows. Enforces rate limits, daily token budgets, and
//! per-session cost caps.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// Configuration for a single policy limit.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyLimitConfig {
    /// Maximum requests allowed in the time window.
    pub max_requests: u32,
    /// Maximum tokens (input + output) allowed in the time window.
    pub max_tokens: u64,
    /// Maximum cost (USD) allowed in the time window.
    pub max_cost_usd: f64,
    /// Duration of the sliding window in seconds.
    pub window_secs: u64,
}

impl Default for PolicyLimitConfig {
    fn default() -> Self {
        Self {
            max_requests: 100,
            max_tokens: 1_000_000,
            max_cost_usd: 10.0,
            window_secs: 3600,
        }
    }
}

/// A record of usage within a time window.
#[derive(Debug, Clone)]
struct UsageRecord {
    timestamp: Instant,
    tokens: u64,
    cost_usd: f64,
}

/// Result of a policy check.
#[derive(Debug, Clone, PartialEq)]
pub enum PolicyDecision {
    /// Request is allowed.
    Allowed,
    /// Request is denied with a reason.
    Denied(DenyReason),
}

/// Reason a request was denied.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DenyReason {
    /// Rate limit exceeded (too many requests).
    RateLimitExceeded {
        current: u32,
        limit: u32,
        retry_after_secs: u64,
    },
    /// Token budget exceeded.
    TokenBudgetExceeded { used: u64, limit: u64 },
    /// Cost cap exceeded.
    CostCapExceeded { used_usd: f64, limit_usd: f64 },
    /// Model is not allowed by policy.
    ModelNotAllowed { model: String },
}

impl std::fmt::Display for DenyReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DenyReason::RateLimitExceeded {
                current,
                limit,
                retry_after_secs,
            } => write!(
                f,
                "Rate limit exceeded: {}/{} requests, retry after {}s",
                current, limit, retry_after_secs
            ),
            DenyReason::TokenBudgetExceeded { used, limit } => {
                write!(f, "Token budget exceeded: {}/{} tokens", used, limit)
            }
            DenyReason::CostCapExceeded { used_usd, limit_usd } => {
                write!(f, "Cost cap exceeded: ${:.4}/${:.4}", used_usd, limit_usd)
            }
            DenyReason::ModelNotAllowed { model } => {
                write!(f, "Model not allowed: {}", model)
            }
        }
    }
}

/// Per-model usage tracker with policy enforcement.
#[derive(Debug)]
pub struct PolicyEnforcer {
    /// Per-model configuration.
    configs: HashMap<String, PolicyLimitConfig>,
    /// Default config for unknown models.
    default_config: PolicyLimitConfig,
    /// Per-model usage history.
    usage: HashMap<String, Vec<UsageRecord>>,
    /// Models explicitly blocked by policy.
    blocked_models: Vec<String>,
}

impl PolicyEnforcer {
    /// Create a new policy enforcer with per-model configs.
    pub fn new(
        configs: HashMap<String, PolicyLimitConfig>,
        default_config: PolicyLimitConfig,
    ) -> Self {
        Self {
            configs,
            default_config,
            usage: HashMap::new(),
            blocked_models: Vec::new(),
        }
    }

    /// Create with default configuration for all models.
    pub fn with_defaults() -> Self {
        Self::new(HashMap::new(), PolicyLimitConfig::default())
    }

    /// Block a specific model from being used.
    pub fn block_model(&mut self, model: impl Into<String>) {
        self.blocked_models.push(model.into());
    }

    /// Check whether a request to a model is allowed.
    pub fn check(&self, model: &str) -> PolicyDecision {
        // Check if model is blocked
        if self.blocked_models.iter().any(|m| m == model) {
            return PolicyDecision::Denied(DenyReason::ModelNotAllowed {
                model: model.to_string(),
            });
        }

        let config = self.config_for(model);
        let window = Duration::from_secs(config.window_secs);
        let records = self.active_records(model, window);

        // Check request count
        let request_count = records.len() as u32;
        if request_count >= config.max_requests {
            let retry_after = self.earliest_expiry_secs(model, window);
            return PolicyDecision::Denied(DenyReason::RateLimitExceeded {
                current: request_count,
                limit: config.max_requests,
                retry_after_secs: retry_after,
            });
        }

        // Check token usage
        let total_tokens: u64 = records.iter().map(|r| r.tokens).sum();
        if total_tokens >= config.max_tokens {
            return PolicyDecision::Denied(DenyReason::TokenBudgetExceeded {
                used: total_tokens,
                limit: config.max_tokens,
            });
        }

        // Check cost
        let total_cost: f64 = records.iter().map(|r| r.cost_usd).sum();
        if total_cost >= config.max_cost_usd {
            return PolicyDecision::Denied(DenyReason::CostCapExceeded {
                used_usd: total_cost,
                limit_usd: config.max_cost_usd,
            });
        }

        PolicyDecision::Allowed
    }

    /// Record a completed request with its token usage and cost.
    pub fn record(
        &mut self,
        model: &str,
        tokens: u64,
        cost_usd: f64,
    ) {
        let records = self.usage.entry(model.to_string()).or_default();
        records.push(UsageRecord {
            timestamp: Instant::now(),
            tokens,
            cost_usd,
        });
    }

    /// Get current usage statistics for a model.
    pub fn usage_stats(&self, model: &str) -> UsageStats {
        let config = self.config_for(model);
        let window = Duration::from_secs(config.window_secs);
        let records = self.active_records(model, window);

        let request_count = records.len() as u32;
        let total_tokens: u64 = records.iter().map(|r| r.tokens).sum();
        let total_cost: f64 = records.iter().map(|r| r.cost_usd).sum();

        UsageStats {
            request_count,
            max_requests: config.max_requests,
            total_tokens,
            max_tokens: config.max_tokens,
            total_cost_usd: total_cost,
            max_cost_usd: config.max_cost_usd,
        }
    }

    /// Reset all usage records for a model.
    pub fn reset_model(&mut self, model: &str) {
        self.usage.remove(model);
    }

    /// Reset all usage records.
    pub fn reset_all(&mut self) {
        self.usage.clear();
    }

    /// Set a per-model config.
    pub fn set_config(&mut self, model: impl Into<String>, config: PolicyLimitConfig) {
        self.configs.insert(model.into(), config);
    }

    /// Get the config for a specific model, or the default.
    fn config_for(&self, model: &str) -> &PolicyLimitConfig {
        self.configs.get(model).unwrap_or(&self.default_config)
    }

    /// Get usage records still within the time window.
    fn active_records(&self, model: &str, window: Duration) -> Vec<&UsageRecord> {
        let now = Instant::now();
        match self.usage.get(model) {
            Some(records) => records
                .iter()
                .filter(|r| now.duration_since(r.timestamp) < window)
                .collect(),
            None => Vec::new(),
        }
    }

    /// Seconds until the earliest record in the window expires.
    fn earliest_expiry_secs(&self, model: &str, window: Duration) -> u64 {
        let now = Instant::now();
        match self.usage.get(model) {
            Some(records) => records
                .iter()
                .filter(|r| now.duration_since(r.timestamp) < window)
                .map(|r| {
                    let elapsed = now.duration_since(r.timestamp);
                    if elapsed < window {
                        (window - elapsed).as_secs()
                    } else {
                        0
                    }
                })
                .min()
                .unwrap_or(0),
            None => 0,
        }
    }
}

/// Summary of usage for a model.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageStats {
    pub request_count: u32,
    pub max_requests: u32,
    pub total_tokens: u64,
    pub max_tokens: u64,
    pub total_cost_usd: f64,
    pub max_cost_usd: f64,
}

impl UsageStats {
    /// Utilization as a percentage (0.0 to 1.0+) based on whichever
    /// dimension is closest to its limit.
    pub fn utilization(&self) -> f64 {
        let req_util = if self.max_requests > 0 {
            self.request_count as f64 / self.max_requests as f64
        } else {
            0.0
        };
        let tok_util = if self.max_tokens > 0 {
            self.total_tokens as f64 / self.max_tokens as f64
        } else {
            0.0
        };
        let cost_util = if self.max_cost_usd > 0.0 {
            self.total_cost_usd / self.max_cost_usd
        } else {
            0.0
        };
        req_util.max(tok_util).max(cost_util)
    }

    /// Format a human-readable status line.
    pub fn status_line(&self) -> String {
        format!(
            "Requests: {}/{}, Tokens: {}/{}, Cost: ${:.4}/${:.4} ({:.0}% utilized)",
            self.request_count,
            self.max_requests,
            self.total_tokens,
            self.max_tokens,
            self.total_cost_usd,
            self.max_cost_usd,
            self.utilization() * 100.0,
        )
    }
}

// ── Per-tool rate limiting ──

/// Configuration for per-tool rate limits.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolRateLimitConfig {
    /// Maximum calls per window for this tool.
    pub max_calls: u32,
    /// Window duration in seconds.
    pub window_secs: u64,
}

impl Default for ToolRateLimitConfig {
    fn default() -> Self {
        Self {
            max_calls: 50,
            window_secs: 60,
        }
    }
}

/// Per-tool rate limiter.
#[derive(Debug)]
pub struct ToolRateLimiter {
    /// Per-tool configs.
    configs: HashMap<String, ToolRateLimitConfig>,
    /// Default config for unconfigured tools.
    default_config: ToolRateLimitConfig,
    /// Per-tool invocation timestamps.
    invocations: HashMap<String, Vec<Instant>>,
}

impl ToolRateLimiter {
    pub fn new(default_config: ToolRateLimitConfig) -> Self {
        Self {
            configs: HashMap::new(),
            default_config,
            invocations: HashMap::new(),
        }
    }

    pub fn with_defaults() -> Self {
        Self::new(ToolRateLimitConfig::default())
    }

    /// Set a rate limit for a specific tool.
    pub fn set_tool_limit(&mut self, tool: impl Into<String>, config: ToolRateLimitConfig) {
        self.configs.insert(tool.into(), config);
    }

    /// Check if a tool invocation is allowed.
    pub fn check(&self, tool: &str) -> PolicyDecision {
        let config = self.configs.get(tool).unwrap_or(&self.default_config);
        let window = Duration::from_secs(config.window_secs);
        let now = Instant::now();

        let count = match self.invocations.get(tool) {
            Some(timestamps) => timestamps
                .iter()
                .filter(|t| now.duration_since(**t) < window)
                .count() as u32,
            None => 0,
        };

        if count >= config.max_calls {
            PolicyDecision::Denied(DenyReason::RateLimitExceeded {
                current: count,
                limit: config.max_calls,
                retry_after_secs: config.window_secs,
            })
        } else {
            PolicyDecision::Allowed
        }
    }

    /// Record a tool invocation.
    pub fn record(&mut self, tool: &str) {
        self.invocations
            .entry(tool.to_string())
            .or_default()
            .push(Instant::now());
    }

    /// Get current call count within the window for a tool.
    pub fn current_count(&self, tool: &str) -> u32 {
        let config = self.configs.get(tool).unwrap_or(&self.default_config);
        let window = Duration::from_secs(config.window_secs);
        let now = Instant::now();
        match self.invocations.get(tool) {
            Some(timestamps) => timestamps
                .iter()
                .filter(|t| now.duration_since(**t) < window)
                .count() as u32,
            None => 0,
        }
    }

    /// Prune expired entries to free memory.
    pub fn prune_expired(&mut self) {
        for (tool, timestamps) in &mut self.invocations {
            let config = self.configs.get(tool.as_str()).unwrap_or(&self.default_config);
            let window = Duration::from_secs(config.window_secs);
            let now = Instant::now();
            timestamps.retain(|t| now.duration_since(*t) < window);
        }
        self.invocations.retain(|_, v| !v.is_empty());
    }
}

// ── Budget allocation per session ──

/// Budget allocated to a session.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionBudget {
    pub session_id: String,
    /// Maximum tokens for this session.
    pub max_tokens: u64,
    /// Maximum cost for this session in USD.
    pub max_cost_usd: f64,
    /// Tokens consumed so far.
    pub tokens_used: u64,
    /// Cost consumed so far.
    pub cost_used_usd: f64,
}

impl SessionBudget {
    pub fn new(session_id: impl Into<String>, max_tokens: u64, max_cost_usd: f64) -> Self {
        Self {
            session_id: session_id.into(),
            max_tokens,
            max_cost_usd,
            tokens_used: 0,
            cost_used_usd: 0.0,
        }
    }

    /// Record usage against this session's budget.
    pub fn record(&mut self, tokens: u64, cost_usd: f64) {
        self.tokens_used += tokens;
        self.cost_used_usd += cost_usd;
    }

    /// Check if a request with the given token estimate fits the budget.
    pub fn check(&self, estimated_tokens: u64, estimated_cost: f64) -> PolicyDecision {
        if self.tokens_used + estimated_tokens > self.max_tokens {
            return PolicyDecision::Denied(DenyReason::TokenBudgetExceeded {
                used: self.tokens_used + estimated_tokens,
                limit: self.max_tokens,
            });
        }
        if self.cost_used_usd + estimated_cost > self.max_cost_usd {
            return PolicyDecision::Denied(DenyReason::CostCapExceeded {
                used_usd: self.cost_used_usd + estimated_cost,
                limit_usd: self.max_cost_usd,
            });
        }
        PolicyDecision::Allowed
    }

    /// Remaining token budget.
    pub fn remaining_tokens(&self) -> u64 {
        self.max_tokens.saturating_sub(self.tokens_used)
    }

    /// Remaining cost budget.
    pub fn remaining_cost(&self) -> f64 {
        (self.max_cost_usd - self.cost_used_usd).max(0.0)
    }

    /// Utilization as fraction (0.0..1.0+).
    pub fn utilization(&self) -> f64 {
        let tok_util = if self.max_tokens > 0 {
            self.tokens_used as f64 / self.max_tokens as f64
        } else {
            0.0
        };
        let cost_util = if self.max_cost_usd > 0.0 {
            self.cost_used_usd / self.max_cost_usd
        } else {
            0.0
        };
        tok_util.max(cost_util)
    }
}

// ── Policy violation tracking ──

/// A recorded policy violation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyViolation {
    /// Timestamp as epoch seconds.
    pub timestamp: u64,
    /// The model or tool that caused the violation.
    pub subject: String,
    /// The deny reason.
    pub reason: String,
}

/// Tracks policy violations for reporting.
#[derive(Debug, Default)]
pub struct ViolationTracker {
    violations: Vec<PolicyViolation>,
}

impl ViolationTracker {
    pub fn new() -> Self {
        Self { violations: Vec::new() }
    }

    /// Record a violation.
    pub fn record(&mut self, subject: impl Into<String>, reason: &DenyReason) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        self.violations.push(PolicyViolation {
            timestamp: now,
            subject: subject.into(),
            reason: format!("{}", reason),
        });
    }

    /// Get all violations.
    pub fn violations(&self) -> &[PolicyViolation] {
        &self.violations
    }

    /// Number of violations.
    pub fn count(&self) -> usize {
        self.violations.len()
    }

    /// Violations for a specific subject.
    pub fn violations_for(&self, subject: &str) -> Vec<&PolicyViolation> {
        self.violations.iter().filter(|v| v.subject == subject).collect()
    }

    /// Generate a summary report.
    pub fn report(&self) -> String {
        if self.violations.is_empty() {
            return "No policy violations recorded.".to_string();
        }
        let mut lines = vec![format!("Policy Violations: {} total", self.violations.len())];

        // Group by subject
        let mut by_subject: HashMap<&str, u32> = HashMap::new();
        for v in &self.violations {
            *by_subject.entry(&v.subject).or_insert(0) += 1;
        }
        let mut subjects: Vec<_> = by_subject.into_iter().collect();
        subjects.sort_by(|a, b| b.1.cmp(&a.1));
        for (subject, count) in subjects {
            lines.push(format!("  {}: {} violations", subject, count));
        }
        lines.join("\n")
    }

    /// Clear all recorded violations.
    pub fn clear(&mut self) {
        self.violations.clear();
    }
}

// ── Configurable policy profiles ──

/// A named policy profile grouping model configs, tool limits, and budgets.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyProfile {
    pub name: String,
    pub description: String,
    /// Per-model limits.
    pub model_limits: HashMap<String, PolicyLimitConfig>,
    /// Default model limit.
    pub default_model_limit: PolicyLimitConfig,
    /// Per-tool rate limits.
    pub tool_rate_limits: HashMap<String, ToolRateLimitConfig>,
    /// Default tool rate limit.
    pub default_tool_rate_limit: ToolRateLimitConfig,
    /// Blocked models.
    pub blocked_models: Vec<String>,
}

impl PolicyProfile {
    /// Create a permissive profile suitable for development.
    pub fn development() -> Self {
        Self {
            name: "development".to_string(),
            description: "Permissive limits for development use".to_string(),
            model_limits: HashMap::new(),
            default_model_limit: PolicyLimitConfig {
                max_requests: 500,
                max_tokens: 10_000_000,
                max_cost_usd: 100.0,
                window_secs: 3600,
            },
            tool_rate_limits: HashMap::new(),
            default_tool_rate_limit: ToolRateLimitConfig {
                max_calls: 200,
                window_secs: 60,
            },
            blocked_models: Vec::new(),
        }
    }

    /// Create a restrictive profile suitable for production/shared environments.
    pub fn production() -> Self {
        Self {
            name: "production".to_string(),
            description: "Conservative limits for production use".to_string(),
            model_limits: HashMap::new(),
            default_model_limit: PolicyLimitConfig {
                max_requests: 50,
                max_tokens: 500_000,
                max_cost_usd: 5.0,
                window_secs: 3600,
            },
            tool_rate_limits: HashMap::new(),
            default_tool_rate_limit: ToolRateLimitConfig {
                max_calls: 30,
                window_secs: 60,
            },
            blocked_models: Vec::new(),
        }
    }

    /// Apply this profile to a PolicyEnforcer and ToolRateLimiter.
    pub fn apply(&self) -> (PolicyEnforcer, ToolRateLimiter) {
        let mut enforcer = PolicyEnforcer::new(
            self.model_limits.clone(),
            self.default_model_limit.clone(),
        );
        for model in &self.blocked_models {
            enforcer.block_model(model.clone());
        }
        let mut rate_limiter = ToolRateLimiter::new(self.default_tool_rate_limit.clone());
        for (tool, config) in &self.tool_rate_limits {
            rate_limiter.set_tool_limit(tool.clone(), config.clone());
        }
        (enforcer, rate_limiter)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_policy_decision_allowed() {
        let enforcer = PolicyEnforcer::with_defaults();
        assert_eq!(enforcer.check("smartcode-3"), PolicyDecision::Allowed);
    }

    #[test]
    fn test_blocked_model_denied() {
        let mut enforcer = PolicyEnforcer::with_defaults();
        enforcer.block_model("restricted-model");
        match enforcer.check("restricted-model") {
            PolicyDecision::Denied(DenyReason::ModelNotAllowed { model }) => {
                assert_eq!(model, "restricted-model");
            }
            other => panic!("Expected ModelNotAllowed, got {:?}", other),
        }
    }

    #[test]
    fn test_rate_limit_exceeded() {
        let config = PolicyLimitConfig {
            max_requests: 2,
            max_tokens: 1_000_000,
            max_cost_usd: 100.0,
            window_secs: 3600,
        };
        let mut configs = HashMap::new();
        configs.insert("test-model".to_string(), config);
        let mut enforcer = PolicyEnforcer::new(configs, PolicyLimitConfig::default());

        enforcer.record("test-model", 100, 0.01);
        enforcer.record("test-model", 100, 0.01);

        match enforcer.check("test-model") {
            PolicyDecision::Denied(DenyReason::RateLimitExceeded { current, limit, .. }) => {
                assert_eq!(current, 2);
                assert_eq!(limit, 2);
            }
            other => panic!("Expected RateLimitExceeded, got {:?}", other),
        }
    }

    #[test]
    fn test_token_budget_exceeded() {
        let config = PolicyLimitConfig {
            max_requests: 100,
            max_tokens: 500,
            max_cost_usd: 100.0,
            window_secs: 3600,
        };
        let mut configs = HashMap::new();
        configs.insert("test-model".to_string(), config);
        let mut enforcer = PolicyEnforcer::new(configs, PolicyLimitConfig::default());

        enforcer.record("test-model", 300, 0.01);
        enforcer.record("test-model", 300, 0.01);

        match enforcer.check("test-model") {
            PolicyDecision::Denied(DenyReason::TokenBudgetExceeded { used, limit }) => {
                assert_eq!(used, 600);
                assert_eq!(limit, 500);
            }
            other => panic!("Expected TokenBudgetExceeded, got {:?}", other),
        }
    }

    #[test]
    fn test_cost_cap_exceeded() {
        let config = PolicyLimitConfig {
            max_requests: 100,
            max_tokens: 1_000_000,
            max_cost_usd: 0.05,
            window_secs: 3600,
        };
        let mut configs = HashMap::new();
        configs.insert("test-model".to_string(), config);
        let mut enforcer = PolicyEnforcer::new(configs, PolicyLimitConfig::default());

        enforcer.record("test-model", 100, 0.03);
        enforcer.record("test-model", 100, 0.03);

        match enforcer.check("test-model") {
            PolicyDecision::Denied(DenyReason::CostCapExceeded { used_usd, limit_usd }) => {
                assert!((used_usd - 0.06).abs() < 0.001);
                assert!((limit_usd - 0.05).abs() < 0.001);
            }
            other => panic!("Expected CostCapExceeded, got {:?}", other),
        }
    }

    #[test]
    fn test_usage_stats() {
        let mut enforcer = PolicyEnforcer::with_defaults();
        enforcer.record("model-a", 500, 0.01);
        enforcer.record("model-a", 300, 0.02);

        let stats = enforcer.usage_stats("model-a");
        assert_eq!(stats.request_count, 2);
        assert_eq!(stats.total_tokens, 800);
        assert!((stats.total_cost_usd - 0.03).abs() < 0.001);
    }

    #[test]
    fn test_usage_stats_utilization() {
        let stats = UsageStats {
            request_count: 50,
            max_requests: 100,
            total_tokens: 500_000,
            max_tokens: 1_000_000,
            total_cost_usd: 5.0,
            max_cost_usd: 10.0,
        };
        assert!((stats.utilization() - 0.5).abs() < 0.001);
    }

    #[test]
    fn test_reset_model() {
        let mut enforcer = PolicyEnforcer::with_defaults();
        enforcer.record("model-x", 100, 0.01);
        assert_eq!(enforcer.usage_stats("model-x").request_count, 1);
        enforcer.reset_model("model-x");
        assert_eq!(enforcer.usage_stats("model-x").request_count, 0);
    }

    #[test]
    fn test_reset_all() {
        let mut enforcer = PolicyEnforcer::with_defaults();
        enforcer.record("model-a", 100, 0.01);
        enforcer.record("model-b", 200, 0.02);
        enforcer.reset_all();
        assert_eq!(enforcer.usage_stats("model-a").request_count, 0);
        assert_eq!(enforcer.usage_stats("model-b").request_count, 0);
    }

    #[test]
    fn test_deny_reason_display() {
        let reason = DenyReason::RateLimitExceeded {
            current: 10,
            limit: 10,
            retry_after_secs: 30,
        };
        let msg = format!("{}", reason);
        assert!(msg.contains("10/10"));
        assert!(msg.contains("30s"));
    }

    #[test]
    fn test_default_config_values() {
        let config = PolicyLimitConfig::default();
        assert_eq!(config.max_requests, 100);
        assert_eq!(config.max_tokens, 1_000_000);
        assert!((config.max_cost_usd - 10.0).abs() < 0.001);
        assert_eq!(config.window_secs, 3600);
    }

    // --- New tests ---

    #[test]
    fn test_tool_rate_limiter_allowed() {
        let mut limiter = ToolRateLimiter::with_defaults();
        assert_eq!(limiter.check("bash"), PolicyDecision::Allowed);
        limiter.record("bash");
        assert_eq!(limiter.current_count("bash"), 1);
    }

    #[test]
    fn test_tool_rate_limiter_exceeded() {
        let config = ToolRateLimitConfig { max_calls: 2, window_secs: 60 };
        let mut limiter = ToolRateLimiter::new(config);
        limiter.record("bash");
        limiter.record("bash");
        match limiter.check("bash") {
            PolicyDecision::Denied(DenyReason::RateLimitExceeded { current, limit, .. }) => {
                assert_eq!(current, 2);
                assert_eq!(limit, 2);
            }
            other => panic!("Expected RateLimitExceeded, got {:?}", other),
        }
    }

    #[test]
    fn test_tool_rate_limiter_per_tool_config() {
        let mut limiter = ToolRateLimiter::with_defaults();
        limiter.set_tool_limit("bash", ToolRateLimitConfig { max_calls: 1, window_secs: 60 });
        limiter.record("bash");
        assert!(matches!(limiter.check("bash"), PolicyDecision::Denied(_)));
        // "read" still uses default (50 calls)
        assert_eq!(limiter.check("read"), PolicyDecision::Allowed);
    }

    #[test]
    fn test_session_budget_within_limits() {
        let mut budget = SessionBudget::new("s1", 10000, 1.0);
        assert_eq!(budget.check(5000, 0.5), PolicyDecision::Allowed);
        budget.record(5000, 0.5);
        assert_eq!(budget.remaining_tokens(), 5000);
        assert!((budget.remaining_cost() - 0.5).abs() < 0.001);
    }

    #[test]
    fn test_session_budget_exceeded() {
        let mut budget = SessionBudget::new("s1", 1000, 0.1);
        budget.record(800, 0.08);
        match budget.check(300, 0.01) {
            PolicyDecision::Denied(DenyReason::TokenBudgetExceeded { used, limit }) => {
                assert_eq!(used, 1100);
                assert_eq!(limit, 1000);
            }
            other => panic!("Expected TokenBudgetExceeded, got {:?}", other),
        }
    }

    #[test]
    fn test_session_budget_cost_exceeded() {
        let mut budget = SessionBudget::new("s2", 1_000_000, 0.05);
        budget.record(100, 0.04);
        match budget.check(100, 0.02) {
            PolicyDecision::Denied(DenyReason::CostCapExceeded { .. }) => {}
            other => panic!("Expected CostCapExceeded, got {:?}", other),
        }
    }

    #[test]
    fn test_violation_tracker() {
        let mut tracker = ViolationTracker::new();
        let reason = DenyReason::RateLimitExceeded { current: 10, limit: 10, retry_after_secs: 30 };
        tracker.record("smartcode-3", &reason);
        tracker.record("smartcode-3", &reason);

        assert_eq!(tracker.count(), 2);
        assert_eq!(tracker.violations_for("smartcode-3").len(), 2);
        assert_eq!(tracker.violations_for("other-model").len(), 0);

        let report = tracker.report();
        assert!(report.contains("2 total"));
        assert!(report.contains("smartcode-3"));
    }

    #[test]
    fn test_violation_tracker_clear() {
        let mut tracker = ViolationTracker::new();
        let reason = DenyReason::ModelNotAllowed { model: "x".to_string() };
        tracker.record("x", &reason);
        assert_eq!(tracker.count(), 1);
        tracker.clear();
        assert_eq!(tracker.count(), 0);
    }

    #[test]
    fn test_policy_profile_development() {
        let profile = PolicyProfile::development();
        assert_eq!(profile.name, "development");
        assert_eq!(profile.default_model_limit.max_requests, 500);
        let (enforcer, limiter) = profile.apply();
        assert_eq!(enforcer.check("smartcode-3"), PolicyDecision::Allowed);
        assert_eq!(limiter.check("bash"), PolicyDecision::Allowed);
    }

    #[test]
    fn test_policy_profile_production() {
        let profile = PolicyProfile::production();
        assert_eq!(profile.name, "production");
        assert_eq!(profile.default_model_limit.max_requests, 50);
    }

    #[test]
    fn test_usage_stats_status_line() {
        let stats = UsageStats {
            request_count: 25,
            max_requests: 100,
            total_tokens: 250_000,
            max_tokens: 1_000_000,
            total_cost_usd: 2.5,
            max_cost_usd: 10.0,
        };
        let line = stats.status_line();
        assert!(line.contains("25/100"));
        assert!(line.contains("250000/1000000"));
        assert!(line.contains("25%"));
    }
}
