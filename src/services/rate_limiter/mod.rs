//! Rate limiter service
//!
//! Token-bucket style rate limiting for API requests,
//! with per-model configuration support.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

/// A sliding-window rate limiter.
#[derive(Debug)]
pub struct RateLimiter {
    /// Maximum requests allowed within the window
    max_requests: u32,
    /// Duration of the sliding window
    window: Duration,
    /// Timestamps of recent requests
    requests: VecDeque<Instant>,
}

impl RateLimiter {
    /// Create a new rate limiter.
    pub fn new(max_requests: u32, window: Duration) -> Self {
        Self {
            max_requests,
            window,
            requests: VecDeque::new(),
        }
    }

    /// Try to acquire a request slot. Returns `true` if allowed.
    pub fn try_acquire(&mut self) -> bool {
        self.prune();
        if (self.requests.len() as u32) < self.max_requests {
            self.requests.push_back(Instant::now());
            true
        } else {
            false
        }
    }

    /// How long to wait before the next request is allowed.
    /// Returns `Duration::ZERO` if a request can be made immediately.
    pub fn wait_time(&self) -> Duration {
        if (self.active_count() as u32) < self.max_requests {
            return Duration::ZERO;
        }
        // The oldest request determines when a slot will open
        if let Some(oldest) = self.requests.front() {
            let elapsed = oldest.elapsed();
            if elapsed < self.window {
                self.window - elapsed
            } else {
                Duration::ZERO
            }
        } else {
            Duration::ZERO
        }
    }

    /// Reset the limiter, clearing all recorded requests.
    pub fn reset(&mut self) {
        self.requests.clear();
    }

    /// Number of remaining requests in the current window.
    pub fn remaining(&self) -> u32 {
        let active = self.active_count() as u32;
        self.max_requests.saturating_sub(active)
    }

    /// Whether the limiter is currently at capacity.
    pub fn is_rate_limited(&self) -> bool {
        self.active_count() as u32 >= self.max_requests
    }

    /// Remove expired request timestamps.
    fn prune(&mut self) {
        let now = Instant::now();
        while let Some(front) = self.requests.front() {
            if now.duration_since(*front) >= self.window {
                self.requests.pop_front();
            } else {
                break;
            }
        }
    }

    /// Count of requests still within the window (without mutating).
    fn active_count(&self) -> usize {
        let now = Instant::now();
        self.requests
            .iter()
            .filter(|t| now.duration_since(**t) < self.window)
            .count()
    }
}

/// Per-model rate limiter that manages separate limits for each model.
pub struct ModelRateLimiter {
    /// Active limiters keyed by model name
    limiters: HashMap<String, RateLimiter>,
    /// Default (max_requests, window) per model name
    default_limits: HashMap<String, (u32, Duration)>,
}

impl ModelRateLimiter {
    /// Create a new model rate limiter with default limits.
    pub fn new(default_limits: HashMap<String, (u32, Duration)>) -> Self {
        Self {
            limiters: HashMap::new(),
            default_limits,
        }
    }

    /// Check whether a request to the given model is allowed.
    pub fn check_model(&mut self, model: &str) -> bool {
        let limiter = self.get_or_create(model);
        !limiter.is_rate_limited()
    }

    /// Record a request for the given model. Returns `true` if allowed.
    pub fn record_request(&mut self, model: &str) -> bool {
        let limiter = self.get_or_create(model);
        limiter.try_acquire()
    }

    /// How long to wait before the given model accepts a new request.
    pub fn wait_for_model(&mut self, model: &str) -> Duration {
        let limiter = self.get_or_create(model);
        limiter.wait_time()
    }

    /// Get or create a limiter for a model.
    fn get_or_create(&mut self, model: &str) -> &mut RateLimiter {
        if !self.limiters.contains_key(model) {
            let (max_req, window) = self
                .default_limits
                .get(model)
                .copied()
                .unwrap_or((60, Duration::from_secs(60)));
            self.limiters
                .insert(model.to_string(), RateLimiter::new(max_req, window));
        }
        self.limiters.get_mut(model).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_try_acquire_within_limit() {
        let mut limiter = RateLimiter::new(3, Duration::from_secs(60));
        assert!(limiter.try_acquire());
        assert!(limiter.try_acquire());
        assert!(limiter.try_acquire());
        assert!(!limiter.try_acquire());
    }

    #[test]
    fn test_remaining() {
        let mut limiter = RateLimiter::new(5, Duration::from_secs(60));
        assert_eq!(limiter.remaining(), 5);
        limiter.try_acquire();
        assert_eq!(limiter.remaining(), 4);
    }

    #[test]
    fn test_is_rate_limited() {
        let mut limiter = RateLimiter::new(1, Duration::from_secs(60));
        assert!(!limiter.is_rate_limited());
        limiter.try_acquire();
        assert!(limiter.is_rate_limited());
    }

    #[test]
    fn test_reset() {
        let mut limiter = RateLimiter::new(2, Duration::from_secs(60));
        limiter.try_acquire();
        limiter.try_acquire();
        assert!(limiter.is_rate_limited());
        limiter.reset();
        assert!(!limiter.is_rate_limited());
        assert_eq!(limiter.remaining(), 2);
    }

    #[test]
    fn test_wait_time_when_available() {
        let limiter = RateLimiter::new(5, Duration::from_secs(60));
        assert_eq!(limiter.wait_time(), Duration::ZERO);
    }

    #[test]
    fn test_wait_time_when_limited() {
        let mut limiter = RateLimiter::new(1, Duration::from_secs(10));
        limiter.try_acquire();
        let wait = limiter.wait_time();
        assert!(wait > Duration::ZERO);
        assert!(wait <= Duration::from_secs(10));
    }

    #[test]
    fn test_model_rate_limiter_record_request() {
        let mut defaults = HashMap::new();
        defaults.insert("gpt-4".to_string(), (2, Duration::from_secs(60)));
        let mut mrl = ModelRateLimiter::new(defaults);

        assert!(mrl.record_request("gpt-4"));
        assert!(mrl.record_request("gpt-4"));
        assert!(!mrl.record_request("gpt-4"));
    }

    #[test]
    fn test_model_rate_limiter_default_limits() {
        let defaults = HashMap::new();
        let mut mrl = ModelRateLimiter::new(defaults);
        // Unknown model gets default 60 requests / 60s
        assert!(mrl.check_model("unknown-model"));
        assert!(mrl.record_request("unknown-model"));
    }
}
