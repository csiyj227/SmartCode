//! Query configuration — immutable snapshots of settings for a single query run.
//!
//! `QueryConfig` carries mutable builder-style setup; `QueryConfigSnapshot`
//! freezes it into a `Clone`-able value that stays constant for the entire
//! query duration.

use std::collections::HashMap;

/// Mutable configuration built up before a query starts.
#[derive(Debug, Clone)]
pub struct QueryConfig {
    /// Unique identifier for this session.
    pub session_id: String,
    /// Model identifier (e.g. "smartcode-opus-4-6").
    pub model: String,
    /// Maximum number of agentic turns before stopping.
    pub max_turns: usize,
    /// Maximum tokens the model may emit per turn.
    pub max_tokens_per_turn: usize,
    /// Whether to auto-compact when the context budget runs low.
    pub auto_compact: bool,
    /// If true, the model plans but does not execute tool calls.
    pub plan_mode: bool,
    /// Whether to stream the response.
    pub stream: bool,
    /// Optional override for the system prompt.
    pub system_prompt: Option<String>,
    /// Sampling temperature override.
    pub temperature: Option<f64>,
    /// Custom stop sequences sent to the model.
    pub stop_sequences: Vec<String>,
    /// Arbitrary feature flags consulted at runtime.
    pub feature_flags: HashMap<String, bool>,
}

impl QueryConfig {
    /// Create a new config with sensible defaults.
    pub fn new(session_id: &str, model: &str) -> Self {
        Self {
            session_id: session_id.to_string(),
            model: model.to_string(),
            max_turns: 50,
            max_tokens_per_turn: 16_000,
            auto_compact: true,
            plan_mode: false,
            stream: true,
            system_prompt: None,
            temperature: None,
            stop_sequences: Vec::new(),
            feature_flags: HashMap::new(),
        }
    }

    /// Toggle plan mode (model reasons but does not act).
    pub fn with_plan_mode(mut self, enabled: bool) -> Self {
        self.plan_mode = enabled;
        self
    }

    /// Override the maximum number of turns.
    pub fn with_max_turns(mut self, n: usize) -> Self {
        self.max_turns = n;
        self
    }

    /// Override the sampling temperature.
    pub fn with_temperature(mut self, t: f64) -> Self {
        self.temperature = Some(t);
        self
    }

    /// Check whether a given feature flag is enabled (defaults to false).
    pub fn is_feature_enabled(&self, flag: &str) -> bool {
        self.feature_flags.get(flag).copied().unwrap_or(false)
    }

    /// Freeze the current configuration into an immutable snapshot.
    pub fn snapshot(&self) -> QueryConfigSnapshot {
        QueryConfigSnapshot {
            session_id: self.session_id.clone(),
            model: self.model.clone(),
            max_turns: self.max_turns,
            max_tokens_per_turn: self.max_tokens_per_turn,
            auto_compact: self.auto_compact,
            plan_mode: self.plan_mode,
            stream: self.stream,
            system_prompt: self.system_prompt.clone(),
            temperature: self.temperature,
            stop_sequences: self.stop_sequences.clone(),
            feature_flags: self.feature_flags.clone(),
        }
    }
}

impl Default for QueryConfig {
    fn default() -> Self {
        Self::new("default-session", "smartcode-sonnet-4-6")
    }
}

/// Immutable snapshot of a [`QueryConfig`] taken at query start.
///
/// This is passed around during the query loop so that no component can
/// accidentally mutate configuration mid-run.
#[derive(Debug, Clone)]
pub struct QueryConfigSnapshot {
    pub session_id: String,
    pub model: String,
    pub max_turns: usize,
    pub max_tokens_per_turn: usize,
    pub auto_compact: bool,
    pub plan_mode: bool,
    pub stream: bool,
    pub system_prompt: Option<String>,
    pub temperature: Option<f64>,
    pub stop_sequences: Vec<String>,
    pub feature_flags: HashMap<String, bool>,
}

impl QueryConfigSnapshot {
    /// Check whether a given feature flag is enabled (defaults to false).
    pub fn is_feature_enabled(&self, flag: &str) -> bool {
        self.feature_flags.get(flag).copied().unwrap_or(false)
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_defaults() {
        let cfg = QueryConfig::new("sess-1", "smartcode-opus-4-6");
        assert_eq!(cfg.session_id, "sess-1");
        assert_eq!(cfg.model, "smartcode-opus-4-6");
        assert_eq!(cfg.max_turns, 50);
        assert!(cfg.auto_compact);
        assert!(cfg.stream);
        assert!(!cfg.plan_mode);
        assert!(cfg.temperature.is_none());
    }

    #[test]
    fn test_builder_chain() {
        let cfg = QueryConfig::new("s", "m")
            .with_plan_mode(true)
            .with_max_turns(10)
            .with_temperature(0.7);
        assert!(cfg.plan_mode);
        assert_eq!(cfg.max_turns, 10);
        assert_eq!(cfg.temperature, Some(0.7));
    }

    #[test]
    fn test_feature_flag_default_false() {
        let cfg = QueryConfig::new("s", "m");
        assert!(!cfg.is_feature_enabled("nonexistent"));
    }

    #[test]
    fn test_feature_flag_enabled() {
        let mut cfg = QueryConfig::new("s", "m");
        cfg.feature_flags.insert("streaming_tools".into(), true);
        assert!(cfg.is_feature_enabled("streaming_tools"));
    }

    #[test]
    fn test_snapshot_preserves_values() {
        let cfg = QueryConfig::new("sess", "smartcode-opus-4-6")
            .with_plan_mode(true)
            .with_temperature(0.5);
        let snap = cfg.snapshot();
        assert_eq!(snap.session_id, "sess");
        assert_eq!(snap.model, "smartcode-opus-4-6");
        assert!(snap.plan_mode);
        assert_eq!(snap.temperature, Some(0.5));
    }

    #[test]
    fn test_snapshot_is_independent() {
        let mut cfg = QueryConfig::new("sess", "m");
        let snap = cfg.snapshot();
        cfg.max_turns = 999;
        assert_eq!(snap.max_turns, 50);
    }

    #[test]
    fn test_default_impl() {
        let cfg = QueryConfig::default();
        assert_eq!(cfg.session_id, "default-session");
        assert_eq!(cfg.model, "smartcode-sonnet-4-6");
        assert_eq!(cfg.max_turns, 50);
    }

    #[test]
    fn test_snapshot_feature_flag() {
        let mut cfg = QueryConfig::new("s", "m");
        cfg.feature_flags.insert("fast_mode".into(), true);
        let snap = cfg.snapshot();
        assert!(snap.is_feature_enabled("fast_mode"));
        assert!(!snap.is_feature_enabled("missing"));
    }
}
