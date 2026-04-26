//! Model routing: select provider based on model name, with fallback chains,
//! load balancing, provider health tracking, automatic failover, and model
//! alias resolution.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::config::{ProviderType, get_model_info};

/// A resolved route: which provider to use and the concrete model ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    pub provider: ProviderType,
    pub model: String,
    pub base_url: Option<String>,
}

/// Configuration for a single provider endpoint.
#[derive(Debug, Clone)]
pub struct ProviderEndpoint {
    pub provider: ProviderType,
    pub base_url: Option<String>,
    /// Weight for load balancing (higher = more traffic). 0 means disabled.
    pub weight: u32,
    /// Whether this endpoint is currently healthy.
    pub healthy: bool,
}

/// Tracks the health and performance metrics of a provider endpoint.
#[derive(Debug, Clone)]
pub struct ProviderHealthRecord {
    /// Total number of requests made.
    pub total_requests: u64,
    /// Number of failed requests.
    pub failed_requests: u64,
    /// Average latency in milliseconds (rolling window).
    pub avg_latency_ms: f64,
    /// Last recorded latency in milliseconds.
    pub last_latency_ms: u64,
    /// When the provider was last marked unhealthy.
    pub last_failure_time: Option<Instant>,
    /// Consecutive failure count (resets on success).
    pub consecutive_failures: u32,
    /// Whether the provider is currently in a cooldown period.
    pub in_cooldown: bool,
    /// Cooldown expiry time.
    pub cooldown_until: Option<Instant>,
}

impl ProviderHealthRecord {
    pub fn new() -> Self {
        Self {
            total_requests: 0,
            failed_requests: 0,
            avg_latency_ms: 0.0,
            last_latency_ms: 0,
            last_failure_time: None,
            consecutive_failures: 0,
            in_cooldown: false,
            cooldown_until: None,
        }
    }

    /// Record a successful request with its latency.
    pub fn record_success(&mut self, latency_ms: u64) {
        self.total_requests += 1;
        self.last_latency_ms = latency_ms;
        self.consecutive_failures = 0;
        self.in_cooldown = false;
        self.cooldown_until = None;
        // Exponential moving average (alpha = 0.3)
        if self.avg_latency_ms == 0.0 {
            self.avg_latency_ms = latency_ms as f64;
        } else {
            self.avg_latency_ms = 0.7 * self.avg_latency_ms + 0.3 * latency_ms as f64;
        }
    }

    /// Record a failed request.
    pub fn record_failure(&mut self) {
        self.total_requests += 1;
        self.failed_requests += 1;
        self.consecutive_failures += 1;
        self.last_failure_time = Some(Instant::now());

        // Enter cooldown after 3 consecutive failures
        if self.consecutive_failures >= 3 {
            self.in_cooldown = true;
            // Exponential backoff cooldown: 10s * 2^(failures-3), capped at 5 min
            let backoff_secs = (10u64).saturating_mul(
                1u64.checked_shl(self.consecutive_failures.saturating_sub(3))
                    .unwrap_or(u64::MAX)
            ).min(300);
            self.cooldown_until = Some(Instant::now() + Duration::from_secs(backoff_secs));
        }
    }

    /// Success rate as a fraction [0.0, 1.0].
    pub fn success_rate(&self) -> f64 {
        if self.total_requests == 0 {
            1.0 // No data yet, assume healthy
        } else {
            (self.total_requests - self.failed_requests) as f64 / self.total_requests as f64
        }
    }

    /// Whether the provider is currently available (not in cooldown).
    pub fn is_available(&self) -> bool {
        if !self.in_cooldown {
            return true;
        }
        // Check if cooldown has expired
        match self.cooldown_until {
            Some(until) => Instant::now() >= until,
            None => true,
        }
    }
}

impl Default for ProviderHealthRecord {
    fn default() -> Self {
        Self::new()
    }
}

/// Model alias entry: maps a short name to a concrete model ID.
#[derive(Debug, Clone)]
pub struct ModelAlias {
    /// The short alias name (e.g., "sonnet", "fast", "cheap").
    pub alias: String,
    /// The concrete model ID this alias resolves to.
    pub model_id: String,
    /// Optional description.
    pub description: Option<String>,
}

/// Cost-optimized scoring for selecting the cheapest provider.
#[derive(Debug, Clone)]
pub struct CostScore {
    /// Provider type.
    pub provider: ProviderType,
    /// Estimated cost per million tokens (input + output average).
    pub cost_per_million: f64,
}

/// Provider health tracker that maintains health records for all known endpoints.
#[derive(Debug, Clone)]
pub struct HealthTracker {
    /// Health records keyed by a provider identifier string.
    records: HashMap<String, ProviderHealthRecord>,
    /// Circuit breaker threshold: if success rate drops below this, mark unhealthy.
    pub circuit_breaker_threshold: f64,
}

impl HealthTracker {
    pub fn new() -> Self {
        Self {
            records: HashMap::new(),
            circuit_breaker_threshold: 0.5,
        }
    }

    /// Get or create a health record for a provider key.
    pub fn get_or_create(&mut self, key: &str) -> &mut ProviderHealthRecord {
        self.records.entry(key.to_string()).or_insert_with(ProviderHealthRecord::new)
    }

    /// Record a successful request.
    pub fn record_success(&mut self, key: &str, latency_ms: u64) {
        self.get_or_create(key).record_success(latency_ms);
    }

    /// Record a failed request.
    pub fn record_failure(&mut self, key: &str) {
        self.get_or_create(key).record_failure();
    }

    /// Check if a provider is healthy and available.
    pub fn is_healthy(&self, key: &str) -> bool {
        match self.records.get(key) {
            None => true, // Unknown providers are assumed healthy
            Some(record) => {
                record.is_available() && record.success_rate() >= self.circuit_breaker_threshold
            }
        }
    }

    /// Get the average latency for a provider. Returns None if no data.
    pub fn avg_latency(&self, key: &str) -> Option<f64> {
        self.records.get(key).and_then(|r| {
            if r.total_requests > 0 {
                Some(r.avg_latency_ms)
            } else {
                None
            }
        })
    }

    /// Get all provider keys sorted by latency (lowest first).
    pub fn sorted_by_latency(&self) -> Vec<String> {
        let mut entries: Vec<_> = self.records.iter()
            .filter(|(_, r)| r.is_available() && r.total_requests > 0)
            .map(|(k, r)| (k.clone(), r.avg_latency_ms))
            .collect();
        entries.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
        entries.into_iter().map(|(k, _)| k).collect()
    }

    /// Get the total number of tracked providers.
    pub fn provider_count(&self) -> usize {
        self.records.len()
    }

    /// Reset all health records.
    pub fn reset(&mut self) {
        self.records.clear();
    }
}

impl ProviderEndpoint {
    pub fn new(provider: ProviderType) -> Self {
        Self {
            provider,
            base_url: None,
            weight: 1,
            healthy: true,
        }
    }

    pub fn with_base_url(mut self, url: String) -> Self {
        self.base_url = Some(url);
        self
    }

    pub fn with_weight(mut self, weight: u32) -> Self {
        self.weight = weight;
        self
    }
}

/// Strategy for selecting among multiple endpoints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadBalanceStrategy {
    /// Always pick the first healthy endpoint.
    First,
    /// Round-robin across healthy endpoints.
    RoundRobin,
    /// Pick the endpoint with the lowest average latency.
    LeastLatency,
    /// Pick the cheapest endpoint based on model pricing.
    CostOptimized,
}

/// Model router that resolves provider based on model name, supports fallback
/// chains, per-model overrides, model aliases, health tracking, and multiple
/// load balancing strategies.
pub struct ModelRouter {
    /// Explicit model -> provider overrides.
    overrides: HashMap<String, ProviderEndpoint>,
    /// Prefix-based routing rules (e.g. "smartcode" -> Anthropic).
    prefix_rules: Vec<(String, ProviderType)>,
    /// Fallback chain: tried in order when routing fails.
    fallback_chain: Vec<ProviderEndpoint>,
    /// Load balancing strategy.
    strategy: LoadBalanceStrategy,
    /// Counter for round-robin.
    round_robin_counter: std::cell::Cell<usize>,
    /// Model aliases (short name -> concrete model ID).
    aliases: HashMap<String, String>,
    /// Provider health tracker.
    health_tracker: HealthTracker,
    /// Cost scores for providers (keyed by provider identifier).
    cost_scores: HashMap<String, f64>,
}

impl ModelRouter {
    /// Create a router with sensible default prefix rules and built-in aliases.
    pub fn new() -> Self {
        let prefix_rules = vec![
            ("smartcode".to_string(), ProviderType::Anthropic),
            ("gpt".to_string(), ProviderType::OpenAi),
            ("o1".to_string(), ProviderType::OpenAi),
            ("o3".to_string(), ProviderType::OpenAi),
            ("o4".to_string(), ProviderType::OpenAi),
        ];

        // Built-in model aliases
        let mut aliases = HashMap::new();
        aliases.insert("sonnet".to_string(), "smartcode-sonnet-4-20250514".to_string());
        aliases.insert("opus".to_string(), "smartcode-opus-4-20250514".to_string());
        aliases.insert("haiku".to_string(), "smartcode-haiku-4-20250514".to_string());
        aliases.insert("fast".to_string(), "smartcode-haiku-4-20250514".to_string());
        aliases.insert("smart".to_string(), "smartcode-opus-4-20250514".to_string());
        aliases.insert("cheap".to_string(), "gpt-4o-mini".to_string());
        aliases.insert("4o".to_string(), "gpt-4o".to_string());

        // Default cost scores (cost per million tokens, averaged input+output)
        let mut cost_scores = HashMap::new();
        cost_scores.insert("anthropic".to_string(), 9.0);  // (3+15)/2
        cost_scores.insert("openai".to_string(), 6.25);     // (2.5+10)/2

        Self {
            overrides: HashMap::new(),
            prefix_rules,
            fallback_chain: Vec::new(),
            strategy: LoadBalanceStrategy::First,
            round_robin_counter: std::cell::Cell::new(0),
            aliases,
            health_tracker: HealthTracker::new(),
            cost_scores,
        }
    }

    /// Add an explicit model -> endpoint override.
    pub fn add_override(&mut self, model: impl Into<String>, endpoint: ProviderEndpoint) {
        self.overrides.insert(model.into(), endpoint);
    }

    /// Add a prefix routing rule.
    pub fn add_prefix_rule(&mut self, prefix: impl Into<String>, provider: ProviderType) {
        self.prefix_rules.push((prefix.into(), provider));
    }

    /// Set the fallback chain (tried in order when no rule matches).
    pub fn set_fallback_chain(&mut self, chain: Vec<ProviderEndpoint>) {
        self.fallback_chain = chain;
    }

    /// Set the load balancing strategy.
    pub fn set_strategy(&mut self, strategy: LoadBalanceStrategy) {
        self.strategy = strategy;
    }

    /// Route a model name to a provider endpoint.
    ///
    /// Resolution order:
    /// 0. Resolve aliases first
    /// 1. Explicit override for this exact model name
    /// 2. Lookup in the global model registry
    /// 3. Prefix-based matching
    /// 4. Fallback chain (with health-aware selection)
    /// 5. Default to Anthropic
    pub fn route(&self, model: &str) -> Route {
        // 0. Resolve alias
        let resolved_model = self.resolve_alias(model);
        let model = resolved_model.as_str();

        // 1. Explicit override
        if let Some(endpoint) = self.overrides.get(model) {
            if endpoint.healthy {
                let provider_key = self.provider_key(endpoint.provider, endpoint.base_url.as_deref());
                if self.health_tracker.is_healthy(&provider_key) {
                    return Route {
                        provider: endpoint.provider,
                        model: model.to_string(),
                        base_url: endpoint.base_url.clone(),
                    };
                }
            }
        }

        // 2. Global model registry
        if let Some(info) = get_model_info(model) {
            let provider_key = self.provider_key(info.provider, None);
            if self.health_tracker.is_healthy(&provider_key) {
                return Route {
                    provider: info.provider,
                    model: model.to_string(),
                    base_url: None,
                };
            }
            // If primary provider is unhealthy, try failover
            if let Some(failover) = self.find_failover(info.provider) {
                return Route {
                    provider: failover.provider,
                    model: model.to_string(),
                    base_url: failover.base_url.clone(),
                };
            }
            // Fall through to use it anyway (best effort)
            return Route {
                provider: info.provider,
                model: model.to_string(),
                base_url: None,
            };
        }

        // 3. Prefix matching
        let model_lower = model.to_lowercase();
        for (prefix, provider) in &self.prefix_rules {
            if model_lower.starts_with(prefix) {
                return Route {
                    provider: *provider,
                    model: model.to_string(),
                    base_url: None,
                };
            }
        }

        // 4. Fallback chain
        if let Some(endpoint) = self.select_fallback() {
            return Route {
                provider: endpoint.provider,
                model: model.to_string(),
                base_url: endpoint.base_url.clone(),
            };
        }

        // 5. Default
        Route {
            provider: ProviderType::Anthropic,
            model: model.to_string(),
            base_url: None,
        }
    }

    /// Select a healthy endpoint from the fallback chain based on strategy.
    fn select_fallback(&self) -> Option<&ProviderEndpoint> {
        let healthy: Vec<&ProviderEndpoint> = self
            .fallback_chain
            .iter()
            .filter(|e| e.healthy && e.weight > 0)
            .filter(|e| {
                let key = self.provider_key(e.provider, e.base_url.as_deref());
                self.health_tracker.is_healthy(&key)
            })
            .collect();

        if healthy.is_empty() {
            // Fallback to any healthy endpoint ignoring health tracker
            let any_healthy: Vec<&ProviderEndpoint> = self
                .fallback_chain
                .iter()
                .filter(|e| e.healthy && e.weight > 0)
                .collect();
            if any_healthy.is_empty() {
                return None;
            }
            return Some(any_healthy[0]);
        }

        match self.strategy {
            LoadBalanceStrategy::First => Some(healthy[0]),
            LoadBalanceStrategy::RoundRobin => {
                let idx = self.round_robin_counter.get();
                let selected = healthy[idx % healthy.len()];
                self.round_robin_counter.set(idx.wrapping_add(1));
                Some(selected)
            }
            LoadBalanceStrategy::LeastLatency => {
                // Pick endpoint with lowest average latency
                let mut best: Option<&ProviderEndpoint> = None;
                let mut best_latency = f64::MAX;
                for ep in &healthy {
                    let key = self.provider_key(ep.provider, ep.base_url.as_deref());
                    let latency = self.health_tracker.avg_latency(&key).unwrap_or(0.0);
                    if latency < best_latency {
                        best_latency = latency;
                        best = Some(ep);
                    }
                }
                best.or(Some(healthy[0]))
            }
            LoadBalanceStrategy::CostOptimized => {
                // Pick endpoint with lowest cost score
                let mut best: Option<&ProviderEndpoint> = None;
                let mut best_cost = f64::MAX;
                for ep in &healthy {
                    let key = self.provider_key(ep.provider, ep.base_url.as_deref());
                    let cost = self.cost_scores.get(&key).copied()
                        .unwrap_or(self.default_cost_for_provider(ep.provider));
                    if cost < best_cost {
                        best_cost = cost;
                        best = Some(ep);
                    }
                }
                best.or(Some(healthy[0]))
            }
        }
    }

    /// Find a failover endpoint for a given provider type.
    ///
    /// Searches the fallback chain for a healthy alternative to the
    /// specified provider.
    fn find_failover(&self, failed_provider: ProviderType) -> Option<&ProviderEndpoint> {
        self.fallback_chain
            .iter()
            .filter(|e| e.provider != failed_provider && e.healthy && e.weight > 0)
            .find(|e| {
                let key = self.provider_key(e.provider, e.base_url.as_deref());
                self.health_tracker.is_healthy(&key)
            })
    }

    /// Generate a provider key string for health tracking.
    fn provider_key(&self, provider: ProviderType, base_url: Option<&str>) -> String {
        match base_url {
            Some(url) => format!("{:?}:{}", provider, url),
            None => format!("{:?}", provider),
        }
    }

    /// Default cost estimate for a provider type.
    fn default_cost_for_provider(&self, provider: ProviderType) -> f64 {
        match provider {
            ProviderType::Anthropic => 9.0,
            ProviderType::OpenAi => 6.25,
        }
    }

    /// Mark an endpoint as unhealthy (for circuit-breaking).
    pub fn mark_unhealthy(&mut self, model: &str) {
        if let Some(endpoint) = self.overrides.get_mut(model) {
            endpoint.healthy = false;
        }
    }

    /// Mark an endpoint as healthy again.
    pub fn mark_healthy(&mut self, model: &str) {
        if let Some(endpoint) = self.overrides.get_mut(model) {
            endpoint.healthy = true;
        }
    }

    /// Record a successful request to a provider for health tracking.
    pub fn record_success(&mut self, provider: ProviderType, base_url: Option<&str>, latency_ms: u64) {
        let key = self.provider_key(provider, base_url);
        self.health_tracker.record_success(&key, latency_ms);
    }

    /// Record a failed request to a provider for health tracking.
    pub fn record_failure(&mut self, provider: ProviderType, base_url: Option<&str>) {
        let key = self.provider_key(provider, base_url);
        self.health_tracker.record_failure(&key);
    }

    /// Check if the router has any explicit overrides for a model.
    pub fn has_override(&self, model: &str) -> bool {
        self.overrides.contains_key(model)
    }

    /// Return all registered prefix rules.
    pub fn prefix_rules(&self) -> &[(String, ProviderType)] {
        &self.prefix_rules
    }

    // ── Model Alias Management ──

    /// Register a model alias.
    pub fn add_alias(&mut self, alias: impl Into<String>, model_id: impl Into<String>) {
        self.aliases.insert(alias.into(), model_id.into());
    }

    /// Remove a model alias.
    pub fn remove_alias(&mut self, alias: &str) -> Option<String> {
        self.aliases.remove(alias)
    }

    /// Resolve a model name through the alias system.
    ///
    /// If the model name is a known alias, returns the concrete model ID.
    /// Otherwise returns the model name unchanged.
    pub fn resolve_alias(&self, model: &str) -> String {
        // Check direct alias
        if let Some(resolved) = self.aliases.get(model) {
            return resolved.clone();
        }
        // Check case-insensitive alias
        let lower = model.to_lowercase();
        for (alias, target) in &self.aliases {
            if alias.to_lowercase() == lower {
                return target.clone();
            }
        }
        model.to_string()
    }

    /// Get all registered aliases.
    pub fn aliases(&self) -> &HashMap<String, String> {
        &self.aliases
    }

    /// Check if a name is a registered alias.
    pub fn is_alias(&self, name: &str) -> bool {
        self.aliases.contains_key(name) ||
            self.aliases.keys().any(|k| k.to_lowercase() == name.to_lowercase())
    }

    // ── Cost Management ──

    /// Set the cost score for a provider.
    pub fn set_cost_score(&mut self, provider_key: impl Into<String>, cost_per_million: f64) {
        self.cost_scores.insert(provider_key.into(), cost_per_million);
    }

    // ── Health Tracking ──

    /// Get a reference to the health tracker.
    pub fn health_tracker(&self) -> &HealthTracker {
        &self.health_tracker
    }

    /// Get a mutable reference to the health tracker.
    pub fn health_tracker_mut(&mut self) -> &mut HealthTracker {
        &mut self.health_tracker
    }

    /// Reset all health tracking data.
    pub fn reset_health(&mut self) {
        self.health_tracker.reset();
    }

    /// Route with automatic failover: if the primary route's provider is
    /// unhealthy, automatically try alternatives.
    pub fn route_with_failover(&self, model: &str) -> (Route, bool) {
        let primary = self.route(model);
        let provider_key = self.provider_key(primary.provider, primary.base_url.as_deref());

        if self.health_tracker.is_healthy(&provider_key) {
            return (primary, false);
        }

        // Try failover
        if let Some(failover) = self.find_failover(primary.provider) {
            let route = Route {
                provider: failover.provider,
                model: primary.model,
                base_url: failover.base_url.clone(),
            };
            return (route, true);
        }

        // No failover available, use primary anyway
        (primary, false)
    }
}

impl Default for ModelRouter {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_route_known_anthropic_model() {
        let router = ModelRouter::new();
        let route = router.route("smartcode-sonnet-4-20250514");
        assert_eq!(route.provider, ProviderType::Anthropic);
        assert_eq!(route.model, "smartcode-sonnet-4-20250514");
        assert!(route.base_url.is_none());
    }

    #[test]
    fn test_route_known_openai_model() {
        let router = ModelRouter::new();
        let route = router.route("gpt-4o");
        assert_eq!(route.provider, ProviderType::OpenAi);
        assert_eq!(route.model, "gpt-4o");
    }

    #[test]
    fn test_route_prefix_matching_unknown_model() {
        let router = ModelRouter::new();
        // Unknown model but starts with "smartcode"
        let route = router.route("smartcode-future-model");
        assert_eq!(route.provider, ProviderType::Anthropic);

        let route = router.route("gpt-5-turbo");
        assert_eq!(route.provider, ProviderType::OpenAi);
    }

    #[test]
    fn test_route_explicit_override() {
        let mut router = ModelRouter::new();
        let endpoint = ProviderEndpoint::new(ProviderType::OpenAi)
            .with_base_url("http://localhost:11434/v1".into());
        router.add_override("my-local-model", endpoint);

        let route = router.route("my-local-model");
        assert_eq!(route.provider, ProviderType::OpenAi);
        assert_eq!(route.base_url, Some("http://localhost:11434/v1".to_string()));
    }

    #[test]
    fn test_route_fallback_chain() {
        let mut router = ModelRouter::new();
        // Clear prefix rules so we actually reach the fallback
        router.prefix_rules.clear();
        router.set_fallback_chain(vec![
            ProviderEndpoint::new(ProviderType::OpenAi).with_weight(1),
            ProviderEndpoint::new(ProviderType::Anthropic).with_weight(1),
        ]);

        let route = router.route("totally-unknown-model");
        assert_eq!(route.provider, ProviderType::OpenAi);
    }

    #[test]
    fn test_route_fallback_skips_unhealthy() {
        let mut router = ModelRouter::new();
        router.prefix_rules.clear();
        let mut unhealthy = ProviderEndpoint::new(ProviderType::OpenAi);
        unhealthy.healthy = false;
        router.set_fallback_chain(vec![
            unhealthy,
            ProviderEndpoint::new(ProviderType::Anthropic),
        ]);

        let route = router.route("unknown-model");
        assert_eq!(route.provider, ProviderType::Anthropic);
    }

    #[test]
    fn test_route_default_when_nothing_matches() {
        let mut router = ModelRouter::new();
        router.prefix_rules.clear();
        // No fallback chain either
        let route = router.route("completely-unknown");
        assert_eq!(route.provider, ProviderType::Anthropic);
    }

    #[test]
    fn test_mark_unhealthy_override() {
        let mut router = ModelRouter::new();
        router.add_override("model-x", ProviderEndpoint::new(ProviderType::OpenAi));
        assert!(router.has_override("model-x"));

        router.mark_unhealthy("model-x");
        // Unhealthy override is skipped, falls through to registry/prefix/default
        let route = router.route("model-x");
        // "model-x" doesn't match any prefix, so falls to default Anthropic
        assert_eq!(route.provider, ProviderType::Anthropic);

        router.mark_healthy("model-x");
        let route = router.route("model-x");
        assert_eq!(route.provider, ProviderType::OpenAi);
    }

    #[test]
    fn test_round_robin_strategy() {
        let mut router = ModelRouter::new();
        router.prefix_rules.clear();
        router.set_strategy(LoadBalanceStrategy::RoundRobin);
        router.set_fallback_chain(vec![
            ProviderEndpoint::new(ProviderType::OpenAi),
            ProviderEndpoint::new(ProviderType::Anthropic),
        ]);

        let r1 = router.route("unknown");
        let r2 = router.route("unknown");
        let r3 = router.route("unknown");
        // Should alternate
        assert_eq!(r1.provider, ProviderType::OpenAi);
        assert_eq!(r2.provider, ProviderType::Anthropic);
        assert_eq!(r3.provider, ProviderType::OpenAi);
    }

    #[test]
    fn test_add_prefix_rule() {
        let mut router = ModelRouter::new();
        router.add_prefix_rule("llama", ProviderType::OpenAi);
        let route = router.route("llama-3-70b");
        assert_eq!(route.provider, ProviderType::OpenAi);
    }

    // ── New tests: Model alias resolution ──

    #[test]
    fn test_alias_resolution_sonnet() {
        let router = ModelRouter::new();
        let route = router.route("sonnet");
        assert_eq!(route.provider, ProviderType::Anthropic);
        assert_eq!(route.model, "smartcode-sonnet-4-20250514");
    }

    #[test]
    fn test_alias_resolution_opus() {
        let router = ModelRouter::new();
        let route = router.route("opus");
        assert_eq!(route.provider, ProviderType::Anthropic);
        assert_eq!(route.model, "smartcode-opus-4-20250514");
    }

    #[test]
    fn test_alias_resolution_cheap() {
        let router = ModelRouter::new();
        let route = router.route("cheap");
        assert_eq!(route.provider, ProviderType::OpenAi);
        assert_eq!(route.model, "gpt-4o-mini");
    }

    #[test]
    fn test_custom_alias() {
        let mut router = ModelRouter::new();
        router.add_alias("local", "my-local-model");
        let resolved = router.resolve_alias("local");
        assert_eq!(resolved, "my-local-model");
    }

    #[test]
    fn test_is_alias() {
        let router = ModelRouter::new();
        assert!(router.is_alias("sonnet"));
        assert!(router.is_alias("Sonnet")); // case-insensitive
        assert!(!router.is_alias("nonexistent-alias"));
    }

    #[test]
    fn test_remove_alias() {
        let mut router = ModelRouter::new();
        assert!(router.is_alias("sonnet"));
        let removed = router.remove_alias("sonnet");
        assert!(removed.is_some());
        assert!(!router.is_alias("sonnet"));
    }

    #[test]
    fn test_resolve_alias_passthrough() {
        let router = ModelRouter::new();
        let resolved = router.resolve_alias("gpt-4o");
        assert_eq!(resolved, "gpt-4o"); // Not an alias, passthrough
    }

    // ── New tests: Provider health tracking ──

    #[test]
    fn test_health_record_success() {
        let mut record = ProviderHealthRecord::new();
        record.record_success(100);
        assert_eq!(record.total_requests, 1);
        assert_eq!(record.failed_requests, 0);
        assert_eq!(record.consecutive_failures, 0);
        assert!(record.is_available());
        assert!((record.avg_latency_ms - 100.0).abs() < 0.01);
    }

    #[test]
    fn test_health_record_failure() {
        let mut record = ProviderHealthRecord::new();
        record.record_failure();
        assert_eq!(record.total_requests, 1);
        assert_eq!(record.failed_requests, 1);
        assert_eq!(record.consecutive_failures, 1);
        assert!(record.is_available()); // Not in cooldown yet (needs 3 failures)
    }

    #[test]
    fn test_health_record_cooldown_after_3_failures() {
        let mut record = ProviderHealthRecord::new();
        record.record_failure();
        record.record_failure();
        record.record_failure();
        assert_eq!(record.consecutive_failures, 3);
        assert!(record.in_cooldown);
        assert!(!record.is_available()); // In cooldown
    }

    #[test]
    fn test_health_record_success_clears_cooldown() {
        let mut record = ProviderHealthRecord::new();
        record.record_failure();
        record.record_failure();
        record.record_failure();
        assert!(record.in_cooldown);
        record.record_success(50);
        assert!(!record.in_cooldown);
        assert!(record.is_available());
    }

    #[test]
    fn test_health_record_success_rate() {
        let mut record = ProviderHealthRecord::new();
        assert_eq!(record.success_rate(), 1.0); // No data = assume healthy
        record.record_success(10);
        record.record_success(20);
        record.record_failure();
        // 2 successes, 1 failure out of 3 total
        assert!((record.success_rate() - 2.0 / 3.0).abs() < 0.01);
    }

    #[test]
    fn test_health_tracker_basic() {
        let mut tracker = HealthTracker::new();
        assert!(tracker.is_healthy("provider-a"));
        tracker.record_success("provider-a", 50);
        assert!(tracker.is_healthy("provider-a"));
        assert_eq!(tracker.provider_count(), 1);
    }

    #[test]
    fn test_health_tracker_sorted_by_latency() {
        let mut tracker = HealthTracker::new();
        tracker.record_success("slow", 200);
        tracker.record_success("fast", 50);
        tracker.record_success("medium", 100);
        let sorted = tracker.sorted_by_latency();
        assert_eq!(sorted, vec!["fast", "medium", "slow"]);
    }

    #[test]
    fn test_health_tracker_reset() {
        let mut tracker = HealthTracker::new();
        tracker.record_success("a", 10);
        tracker.record_success("b", 20);
        assert_eq!(tracker.provider_count(), 2);
        tracker.reset();
        assert_eq!(tracker.provider_count(), 0);
    }

    // ── New tests: Load balancing strategies ──

    #[test]
    fn test_least_latency_strategy() {
        let mut router = ModelRouter::new();
        router.prefix_rules.clear();
        router.set_strategy(LoadBalanceStrategy::LeastLatency);

        let ep1 = ProviderEndpoint::new(ProviderType::OpenAi)
            .with_base_url("http://fast:8080".into());
        let ep2 = ProviderEndpoint::new(ProviderType::Anthropic)
            .with_base_url("http://slow:8080".into());

        router.set_fallback_chain(vec![ep1, ep2]);

        // Record latency data
        router.record_success(ProviderType::OpenAi, Some("http://fast:8080"), 50);
        router.record_success(ProviderType::Anthropic, Some("http://slow:8080"), 200);

        let route = router.route("unknown-model");
        assert_eq!(route.provider, ProviderType::OpenAi);
    }

    #[test]
    fn test_cost_optimized_strategy() {
        let mut router = ModelRouter::new();
        router.prefix_rules.clear();
        router.set_strategy(LoadBalanceStrategy::CostOptimized);

        let ep1 = ProviderEndpoint::new(ProviderType::Anthropic);
        let ep2 = ProviderEndpoint::new(ProviderType::OpenAi);
        router.set_fallback_chain(vec![ep1, ep2]);

        // OpenAI has lower default cost
        let route = router.route("unknown-model");
        assert_eq!(route.provider, ProviderType::OpenAi);
    }

    // ── New tests: Automatic failover ──

    #[test]
    fn test_route_with_failover_healthy() {
        let router = ModelRouter::new();
        let (route, was_failover) = router.route_with_failover("smartcode-sonnet-4-20250514");
        assert_eq!(route.provider, ProviderType::Anthropic);
        assert!(!was_failover);
    }

    #[test]
    fn test_record_success_and_failure() {
        let mut router = ModelRouter::new();
        router.record_success(ProviderType::Anthropic, None, 100);
        assert!(router.health_tracker().is_healthy("Anthropic"));

        // 3 failures to trigger cooldown
        router.record_failure(ProviderType::OpenAi, None);
        router.record_failure(ProviderType::OpenAi, None);
        router.record_failure(ProviderType::OpenAi, None);
        assert!(!router.health_tracker().is_healthy("OpenAi"));
    }

    // ── New tests: Cost scoring ──

    #[test]
    fn test_set_cost_score() {
        let mut router = ModelRouter::new();
        router.set_cost_score("custom-provider", 0.5);
        assert!(router.cost_scores.contains_key("custom-provider"));
    }

    #[test]
    fn test_aliases_accessor() {
        let router = ModelRouter::new();
        let aliases = router.aliases();
        assert!(aliases.contains_key("sonnet"));
        assert!(aliases.contains_key("opus"));
        assert!(aliases.contains_key("haiku"));
    }
}
