//! Retry utilities with exponential backoff and jitter.

use std::future::Future;
use std::time::Duration;

/// Configuration for retry behavior.
#[derive(Debug, Clone)]
pub struct RetryConfig {
    pub max_attempts: u32,
    pub base_delay: Duration,
    pub max_delay: Duration,
    pub backoff_factor: f64,
}

impl Default for RetryConfig {
    fn default() -> Self {
        Self {
            max_attempts: 3,
            base_delay: Duration::from_millis(500),
            max_delay: Duration::from_secs(30),
            backoff_factor: 2.0,
        }
    }
}

/// Result of a retry operation.
#[derive(Debug)]
pub enum RetryResult<T> {
    Success(T),
    Failed {
        attempts: u32,
        last_error: String,
    },
}

/// Calculate the delay for a given attempt using exponential backoff with jitter.
pub fn calculate_delay(attempt: u32, config: &RetryConfig) -> Duration {
    let base_ms = config.base_delay.as_millis() as f64;
    let delay_ms = base_ms * config.backoff_factor.powi(attempt as i32);
    let max_ms = config.max_delay.as_millis() as f64;
    let capped = delay_ms.min(max_ms);

    // Add simple jitter: +-25%
    // Use a deterministic-ish jitter based on attempt number to avoid
    // needing a random number generator dependency.
    let jitter_factor = 1.0 + ((attempt as f64 * 0.37).sin() * 0.25);
    let final_ms = (capped * jitter_factor).max(0.0);

    Duration::from_millis(final_ms as u64)
}

/// Retry an async operation with exponential backoff.
///
/// The function `f` is called up to `config.max_attempts` times. If it
/// returns `Ok`, the value is returned immediately. If it returns `Err`,
/// the operation is retried after a delay.
pub async fn retry_async<F, Fut, T, E>(
    config: &RetryConfig,
    f: F,
) -> Result<T, E>
where
    F: Fn() -> Fut,
    Fut: Future<Output = Result<T, E>>,
    E: std::fmt::Display,
{
    let mut last_error: Option<E> = None;

    for attempt in 0..config.max_attempts {
        match f().await {
            Ok(value) => return Ok(value),
            Err(e) => {
                if attempt + 1 < config.max_attempts {
                    let delay = calculate_delay(attempt, config);
                    tokio::time::sleep(delay).await;
                }
                last_error = Some(e);
            }
        }
    }

    Err(last_error.unwrap())
}

/// Synchronous retry (for non-async contexts).
pub fn retry_sync<F, T, E>(config: &RetryConfig, f: F) -> Result<T, E>
where
    F: Fn() -> Result<T, E>,
    E: std::fmt::Display,
{
    let mut last_error: Option<E> = None;

    for attempt in 0..config.max_attempts {
        match f() {
            Ok(value) => return Ok(value),
            Err(e) => {
                if attempt + 1 < config.max_attempts {
                    let delay = calculate_delay(attempt, config);
                    std::thread::sleep(delay);
                }
                last_error = Some(e);
            }
        }
    }

    Err(last_error.unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Arc;

    #[test]
    fn test_default_config() {
        let config = RetryConfig::default();
        assert_eq!(config.max_attempts, 3);
        assert_eq!(config.backoff_factor, 2.0);
    }

    #[test]
    fn test_calculate_delay_increases() {
        let config = RetryConfig::default();
        let d0 = calculate_delay(0, &config);
        let d1 = calculate_delay(1, &config);
        let d2 = calculate_delay(2, &config);
        // Delays should generally increase (with jitter)
        assert!(d1.as_millis() > d0.as_millis() / 2);
        assert!(d2.as_millis() > d1.as_millis() / 2);
    }

    #[test]
    fn test_calculate_delay_capped() {
        let config = RetryConfig {
            max_delay: Duration::from_secs(1),
            ..Default::default()
        };
        let delay = calculate_delay(100, &config);
        // Should be capped at roughly max_delay (plus jitter)
        assert!(delay.as_millis() <= 1500); // max + 25% jitter
    }

    #[test]
    fn test_retry_sync_success_first_try() {
        let config = RetryConfig::default();
        let result: Result<i32, String> = retry_sync(&config, || Ok(42));
        assert_eq!(result.unwrap(), 42);
    }

    #[test]
    fn test_retry_sync_eventual_success() {
        let counter = Arc::new(AtomicU32::new(0));
        let config = RetryConfig {
            max_attempts: 3,
            base_delay: Duration::from_millis(1),
            max_delay: Duration::from_millis(10),
            backoff_factor: 1.0,
        };
        let c = counter.clone();
        let result: Result<i32, String> = retry_sync(&config, move || {
            let n = c.fetch_add(1, Ordering::SeqCst);
            if n < 2 {
                Err("not yet".to_string())
            } else {
                Ok(42)
            }
        });
        assert_eq!(result.unwrap(), 42);
        assert_eq!(counter.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn test_retry_sync_all_fail() {
        let config = RetryConfig {
            max_attempts: 2,
            base_delay: Duration::from_millis(1),
            max_delay: Duration::from_millis(10),
            backoff_factor: 1.0,
        };
        let result: Result<i32, String> = retry_sync(&config, || Err("fail".to_string()));
        assert!(result.is_err());
    }
}
