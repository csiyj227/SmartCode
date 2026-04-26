//! 重试策略与执行器
//!
//! 提供可配置的指数退避重试策略，支持抖动和最大延迟上限。

use std::time::Duration;
use tracing;

/// 重试策略
#[derive(Debug, Clone)]
pub struct RetryPolicy {
    /// 最大重试次数
    pub max_retries: usize,
    /// 基础延迟（毫秒）
    pub base_delay_ms: u64,
    /// 最大延迟（毫秒）
    pub max_delay_ms: u64,
    /// 是否添加随机抖动
    pub jitter: bool,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_retries: 3,
            base_delay_ms: 1000,
            max_delay_ms: 30000,
            jitter: true,
        }
    }
}

impl RetryPolicy {
    /// 创建无抖动策略（适合测试）
    pub fn no_jitter(max_retries: usize, base_delay_ms: u64) -> Self {
        Self {
            max_retries,
            base_delay_ms,
            max_delay_ms: base_delay_ms * 32,
            jitter: false,
        }
    }

    /// 计算第 n 次重试的延迟（指数退避 + 可选抖动）
    pub fn delay_for_attempt(&self, attempt: usize) -> Duration {
        // 指数退避: base * 2^attempt
        let shift = (attempt as u32).min(63);
        let exp_delay = self
            .base_delay_ms
            .saturating_mul(1u64 << shift);
        let capped = exp_delay.min(self.max_delay_ms);

        let final_delay = if self.jitter {
            // 简单抖动：取 [capped/2, capped] 范围
            let jitter_range = capped / 2;
            let jitter_offset = simple_pseudo_random(attempt) % (jitter_range.max(1));
            capped / 2 + jitter_offset
        } else {
            capped
        };

        Duration::from_millis(final_delay.max(1))
    }

    /// 是否应该重试
    pub fn should_retry(&self, attempt: usize, error: &super::errors::ApiErrorKind) -> bool {
        if attempt >= self.max_retries {
            return false;
        }
        error.is_retryable()
    }
}

/// 简单伪随机数（基于 attempt 序号，避免引入 rand 依赖）
fn simple_pseudo_random(seed: usize) -> u64 {
    let mut x = seed as u64;
    x = x.wrapping_mul(6364136223846793005);
    x = x.wrapping_add(1442695040888963407);
    x ^= x >> 16;
    x
}

/// 带重试的异步执行器
///
/// 根据 `RetryPolicy` 自动重试可恢复的错误。
///
/// # 参数
/// - `policy`: 重试策略
/// - `f`: 产生异步操作的闭包，每次重试调用一次
///
/// # 返回
/// 第一次成功的结果，或最后一次失败的错误
pub async fn with_retry<F, Fut, T, E>(policy: &RetryPolicy, mut f: F) -> Result<T, E>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, E>>,
    E: AsRef<super::errors::ApiErrorKind>,
{
    let mut attempt = 0;
    loop {
        match f().await {
            Ok(val) => return Ok(val),
            Err(err) => {
                let error_kind = err.as_ref();
                if !policy.should_retry(attempt, error_kind) {
                    tracing::warn!(
                        attempt = attempt,
                        error = %error_kind,
                        "不再重试，返回错误"
                    );
                    return Err(err);
                }

                let delay = if let Some(suggested) = error_kind.suggested_retry_ms() {
                    Duration::from_millis(suggested)
                        .max(policy.delay_for_attempt(attempt))
                } else {
                    policy.delay_for_attempt(attempt)
                };

                tracing::info!(
                    attempt = attempt,
                    delay_ms = delay.as_millis() as u64,
                    error = %error_kind,
                    "重试中..."
                );

                tokio::time::sleep(delay).await;
                attempt += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::api::errors::ApiErrorKind;

    #[test]
    fn test_default_policy() {
        let policy = RetryPolicy::default();
        assert_eq!(policy.max_retries, 3);
        assert_eq!(policy.base_delay_ms, 1000);
        assert_eq!(policy.max_delay_ms, 30000);
        assert!(policy.jitter);
    }

    #[test]
    fn test_delay_exponential_backoff_no_jitter() {
        let policy = RetryPolicy::no_jitter(5, 100);
        assert_eq!(policy.delay_for_attempt(0), Duration::from_millis(100));
        assert_eq!(policy.delay_for_attempt(1), Duration::from_millis(200));
        assert_eq!(policy.delay_for_attempt(2), Duration::from_millis(400));
        assert_eq!(policy.delay_for_attempt(3), Duration::from_millis(800));
    }

    #[test]
    fn test_delay_capped_at_max() {
        let policy = RetryPolicy {
            max_retries: 10,
            base_delay_ms: 1000,
            max_delay_ms: 5000,
            jitter: false,
        };
        // 2^4 * 1000 = 16000, capped to 5000
        assert_eq!(policy.delay_for_attempt(4), Duration::from_millis(5000));
        assert_eq!(policy.delay_for_attempt(10), Duration::from_millis(5000));
    }

    #[test]
    fn test_delay_with_jitter_within_range() {
        let policy = RetryPolicy {
            max_retries: 3,
            base_delay_ms: 1000,
            max_delay_ms: 30000,
            jitter: true,
        };
        for attempt in 0..5 {
            let delay = policy.delay_for_attempt(attempt);
            let max_no_jitter = (1000u64 * (1u64 << attempt)).min(30000);
            // 抖动后应在 [max/2, max] 范围内
            assert!(delay.as_millis() as u64 >= max_no_jitter / 2);
            assert!(delay.as_millis() as u64 <= max_no_jitter);
        }
    }

    #[test]
    fn test_should_retry() {
        let policy = RetryPolicy::default();
        assert!(policy.should_retry(0, &ApiErrorKind::Timeout));
        assert!(policy.should_retry(2, &ApiErrorKind::Overloaded));
        assert!(!policy.should_retry(3, &ApiErrorKind::Timeout)); // 超过 max_retries
        assert!(!policy.should_retry(0, &ApiErrorKind::AuthFailed)); // 不可重试
    }

    #[tokio::test]
    async fn test_with_retry_success_first_try() {
        let policy = RetryPolicy::no_jitter(3, 10);
        let result: Result<i32, ApiErrorKind> =
            with_retry(&policy, || async { Ok(42) }).await;
        assert_eq!(result.unwrap(), 42);
    }

    #[tokio::test]
    async fn test_with_retry_non_retryable_error() {
        let policy = RetryPolicy::no_jitter(3, 10);
        let result: Result<i32, ApiErrorKind> =
            with_retry(&policy, || async { Err(ApiErrorKind::AuthFailed) }).await;
        assert_eq!(result.unwrap_err(), ApiErrorKind::AuthFailed);
    }
}
