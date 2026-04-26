//! Retry logic for LLM API calls.
//!
//! Provides configurable retry policies with exponential backoff and jitter,
//! error classification for determining retryability, and an async retry executor.

use std::time::Duration;

/// Classification of an error for retry purposes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorClass {
    /// Transient error that should be retried (network, 429, 5xx).
    Transient,
    /// Permanent error that should NOT be retried (auth, invalid request).
    Permanent,
}

/// Classify an error string into transient or permanent.
pub fn classify_error(error: &str) -> ErrorClass {
    let lower = error.to_lowercase();
    let transient_patterns = [
        "timeout",
        "connection",
        "429",
        "rate limit",
        "overloaded",
        "500",
        "502",
        "503",
        "504",
        "reset by peer",
        "broken pipe",
        "temporarily unavailable",
    ];
    for pattern in &transient_patterns {
        if lower.contains(pattern) {
            return ErrorClass::Transient;
        }
    }
    ErrorClass::Permanent
}

/// Configurable retry policy.
#[derive(Debug, Clone)]
pub struct RetryPolicy {
    /// Maximum number of retry attempts (0 means no retries).
    pub max_retries: u32,
    /// Base delay between retries.
    pub base_delay: Duration,
    /// Maximum delay cap.
    pub max_delay: Duration,
    /// Backoff multiplier applied each attempt.
    pub backoff_factor: f64,
    /// Whether to add random jitter to delays.
    pub jitter: bool,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_retries: 3,
            base_delay: Duration::from_secs(1),
            max_delay: Duration::from_secs(30),
            backoff_factor: 2.0,
            jitter: true,
        }
    }
}

impl RetryPolicy {
    /// Create a policy that never retries.
    pub fn no_retry() -> Self {
        Self {
            max_retries: 0,
            ..Default::default()
        }
    }

    /// Create a policy with custom max retries and defaults for the rest.
    pub fn with_max_retries(max_retries: u32) -> Self {
        Self {
            max_retries,
            ..Default::default()
        }
    }

    /// Builder: set backoff factor.
    pub fn with_backoff_factor(mut self, factor: f64) -> Self {
        self.backoff_factor = factor;
        self
    }

    /// Builder: set base delay.
    pub fn with_base_delay(mut self, delay: Duration) -> Self {
        self.base_delay = delay;
        self
    }

    /// Builder: set max delay.
    pub fn with_max_delay(mut self, delay: Duration) -> Self {
        self.max_delay = delay;
        self
    }

    /// Builder: disable jitter.
    pub fn without_jitter(mut self) -> Self {
        self.jitter = false;
        self
    }
}

/// Tracks the state of an ongoing retry sequence.
#[derive(Debug, Clone)]
pub struct RetryState {
    /// Current attempt number (0 = first attempt, not a retry).
    pub attempt: u32,
    /// The policy governing this retry sequence.
    pub policy: RetryPolicy,
}

impl RetryState {
    /// Create a new retry state from a policy.
    pub fn new(policy: RetryPolicy) -> Self {
        Self { attempt: 0, policy }
    }

    /// Whether the current error should be retried.
    pub fn should_retry(&self, error_class: ErrorClass) -> bool {
        error_class == ErrorClass::Transient && self.attempt < self.policy.max_retries
    }

    /// Compute the next delay using exponential backoff + optional jitter.
    ///
    /// Returns None if no more retries are available.
    pub fn next_delay(&self) -> Option<Duration> {
        if self.attempt >= self.policy.max_retries {
            return None;
        }

        let base_ms = self.policy.base_delay.as_millis() as f64;
        let factor = self.policy.backoff_factor.powi(self.attempt as i32);
        let mut delay_ms = base_ms * factor;

        // Apply jitter: random value in [0.5 * delay, 1.5 * delay]
        if self.policy.jitter {
            // Deterministic pseudo-jitter based on attempt number for reproducibility
            // In production, use rand. Here we use a simple hash.
            let jitter_factor = 0.5 + ((self.attempt as f64 * 0.618033) % 1.0);
            delay_ms *= jitter_factor;
        }

        let max_ms = self.policy.max_delay.as_millis() as f64;
        if delay_ms > max_ms {
            delay_ms = max_ms;
        }

        Some(Duration::from_millis(delay_ms as u64))
    }

    /// Record an attempt (increment the counter).
    pub fn record_attempt(&mut self) {
        self.attempt += 1;
    }

    /// Reset the state for reuse.
    pub fn reset(&mut self) {
        self.attempt = 0;
    }

    /// How many retries remain.
    pub fn remaining_retries(&self) -> u32 {
        self.policy.max_retries.saturating_sub(self.attempt)
    }
}

/// Execute an async operation with retry logic.
///
/// `operation` is called repeatedly until it succeeds or retries are exhausted.
/// `classify` maps the error to an `ErrorClass`.
///
/// Returns the first successful result or the last error.
pub async fn execute_with_retry<F, Fut, T, E, C>(
    policy: RetryPolicy,
    mut operation: F,
    classify: C,
) -> Result<T, E>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, E>>,
    E: std::fmt::Display,
    C: Fn(&E) -> ErrorClass,
{
    let mut state = RetryState::new(policy);

    loop {
        match operation().await {
            Ok(value) => return Ok(value),
            Err(e) => {
                let error_class = classify(&e);
                if !state.should_retry(error_class) {
                    return Err(e);
                }

                if let Some(delay) = state.next_delay() {
                    tracing::warn!(
                        "Retry attempt {}/{}: {} (waiting {:?})",
                        state.attempt + 1,
                        state.policy.max_retries,
                        e,
                        delay
                    );
                    tokio::time::sleep(delay).await;
                }

                state.record_attempt();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_classify_error_transient() {
        assert_eq!(classify_error("connection refused"), ErrorClass::Transient);
        assert_eq!(classify_error("request timeout"), ErrorClass::Transient);
        assert_eq!(classify_error("429 Too Many Requests"), ErrorClass::Transient);
        assert_eq!(classify_error("rate limit exceeded"), ErrorClass::Transient);
        assert_eq!(classify_error("503 Service Unavailable"), ErrorClass::Transient);
        assert_eq!(classify_error("server is overloaded"), ErrorClass::Transient);
        assert_eq!(classify_error("502 Bad Gateway"), ErrorClass::Transient);
        assert_eq!(classify_error("504 Gateway Timeout"), ErrorClass::Transient);
        assert_eq!(classify_error("500 Internal Server Error"), ErrorClass::Transient);
    }

    #[test]
    fn test_classify_error_permanent() {
        assert_eq!(classify_error("invalid api key"), ErrorClass::Permanent);
        assert_eq!(classify_error("authentication failed"), ErrorClass::Permanent);
        assert_eq!(classify_error("model not found"), ErrorClass::Permanent);
        assert_eq!(classify_error("bad request"), ErrorClass::Permanent);
        assert_eq!(classify_error(""), ErrorClass::Permanent);
    }

    #[test]
    fn test_retry_policy_default() {
        let policy = RetryPolicy::default();
        assert_eq!(policy.max_retries, 3);
        assert_eq!(policy.base_delay, Duration::from_secs(1));
        assert_eq!(policy.max_delay, Duration::from_secs(30));
        assert!((policy.backoff_factor - 2.0).abs() < f64::EPSILON);
        assert!(policy.jitter);
    }

    #[test]
    fn test_retry_policy_no_retry() {
        let policy = RetryPolicy::no_retry();
        assert_eq!(policy.max_retries, 0);
    }

    #[test]
    fn test_retry_policy_builders() {
        let policy = RetryPolicy::with_max_retries(5)
            .with_backoff_factor(3.0)
            .with_base_delay(Duration::from_millis(500))
            .with_max_delay(Duration::from_secs(60))
            .without_jitter();
        assert_eq!(policy.max_retries, 5);
        assert!((policy.backoff_factor - 3.0).abs() < f64::EPSILON);
        assert_eq!(policy.base_delay, Duration::from_millis(500));
        assert_eq!(policy.max_delay, Duration::from_secs(60));
        assert!(!policy.jitter);
    }

    #[test]
    fn test_retry_state_should_retry() {
        let policy = RetryPolicy::with_max_retries(3);
        let state = RetryState::new(policy);
        assert!(state.should_retry(ErrorClass::Transient));
        assert!(!state.should_retry(ErrorClass::Permanent));
    }

    #[test]
    fn test_retry_state_exhausted() {
        let policy = RetryPolicy::with_max_retries(2);
        let mut state = RetryState::new(policy);
        state.record_attempt();
        state.record_attempt();
        assert!(!state.should_retry(ErrorClass::Transient));
        assert_eq!(state.remaining_retries(), 0);
    }

    #[test]
    fn test_next_delay_exponential_no_jitter() {
        let policy = RetryPolicy::with_max_retries(4)
            .with_base_delay(Duration::from_secs(1))
            .with_backoff_factor(2.0)
            .without_jitter();

        let mut state = RetryState::new(policy);

        // attempt 0: 1 * 2^0 = 1s
        let d0 = state.next_delay().unwrap();
        assert_eq!(d0, Duration::from_secs(1));

        state.record_attempt();
        // attempt 1: 1 * 2^1 = 2s
        let d1 = state.next_delay().unwrap();
        assert_eq!(d1, Duration::from_secs(2));

        state.record_attempt();
        // attempt 2: 1 * 2^2 = 4s
        let d2 = state.next_delay().unwrap();
        assert_eq!(d2, Duration::from_secs(4));

        state.record_attempt();
        // attempt 3: 1 * 2^3 = 8s
        let d3 = state.next_delay().unwrap();
        assert_eq!(d3, Duration::from_secs(8));

        state.record_attempt();
        // attempt 4: exhausted
        assert!(state.next_delay().is_none());
    }

    #[test]
    fn test_next_delay_respects_max() {
        let policy = RetryPolicy::with_max_retries(10)
            .with_base_delay(Duration::from_secs(10))
            .with_backoff_factor(10.0)
            .with_max_delay(Duration::from_secs(30))
            .without_jitter();

        let mut state = RetryState::new(policy);
        state.record_attempt(); // attempt 1: 10*10 = 100s, capped to 30s
        let d = state.next_delay().unwrap();
        assert_eq!(d, Duration::from_secs(30));
    }

    #[test]
    fn test_retry_state_reset() {
        let policy = RetryPolicy::with_max_retries(3);
        let mut state = RetryState::new(policy);
        state.record_attempt();
        state.record_attempt();
        assert_eq!(state.remaining_retries(), 1);
        state.reset();
        assert_eq!(state.attempt, 0);
        assert_eq!(state.remaining_retries(), 3);
    }

    #[test]
    fn test_remaining_retries() {
        let policy = RetryPolicy::with_max_retries(5);
        let mut state = RetryState::new(policy);
        assert_eq!(state.remaining_retries(), 5);
        state.record_attempt();
        assert_eq!(state.remaining_retries(), 4);
        state.record_attempt();
        state.record_attempt();
        assert_eq!(state.remaining_retries(), 2);
    }

    #[tokio::test]
    async fn test_execute_with_retry_immediate_success() {
        let mut call_count = 0u32;
        let result = execute_with_retry(
            RetryPolicy::with_max_retries(3),
            || {
                call_count += 1;
                async { Ok::<&str, String>("ok") }
            },
            |_e| ErrorClass::Transient,
        )
        .await;
        assert_eq!(result.unwrap(), "ok");
        assert_eq!(call_count, 1);
    }

    #[tokio::test]
    async fn test_execute_with_retry_permanent_error_no_retry() {
        let mut call_count = 0u32;
        let result = execute_with_retry(
            RetryPolicy::with_max_retries(3),
            || {
                call_count += 1;
                async { Err::<(), String>("invalid api key".into()) }
            },
            |e| classify_error(e),
        )
        .await;
        assert!(result.is_err());
        assert_eq!(call_count, 1);
    }

    #[test]
    fn test_next_delay_with_jitter_is_bounded() {
        let policy = RetryPolicy::with_max_retries(5)
            .with_base_delay(Duration::from_secs(1))
            .with_backoff_factor(2.0);
        // jitter is on by default

        for attempt in 0..5 {
            let mut state = RetryState::new(policy.clone());
            state.attempt = attempt;
            let delay = state.next_delay().unwrap();
            // With jitter factor in [0.5, 1.5], delay should be between
            // 0 and max_delay
            assert!(delay <= policy.max_delay);
        }
    }
}
