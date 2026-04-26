use std::time::Duration;
use std::sync::atomic::{AtomicU64, Ordering};

/// 简单的伪随机数生成（避免引入 rand crate）
/// 使用 xorshift64 + 原子计数器
fn rand_fraction() -> f64 {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let seed = COUNTER.fetch_add(1, Ordering::Relaxed)
        .wrapping_add(std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as u64);
    let mut x = seed | 1; // 避免 0
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    (x % 1000) as f64 / 1000.0
}

/// 重试策略配置
///
/// 使用指数退避算法处理 API 暂时性错误（429/500/502/503）。
#[derive(Debug, Clone)]
pub struct RetryConfig {
    /// 最大重试次数
    pub max_retries: u32,
    /// 初始退避时间（毫秒）
    pub initial_backoff_ms: u64,
    /// 最大退避时间（毫秒）
    pub max_backoff_ms: u64,
    /// 退避倍数
    pub backoff_multiplier: f64,
}

impl Default for RetryConfig {
    fn default() -> Self {
        Self {
            max_retries: 3,
            initial_backoff_ms: 1000,
            max_backoff_ms: 30_000,
            backoff_multiplier: 2.0,
        }
    }
}

impl RetryConfig {
    /// 计算第 n 次重试的等待时间
    pub fn delay_for_attempt(&self, attempt: u32) -> Duration {
        let delay_ms = (self.initial_backoff_ms as f64)
            * self.backoff_multiplier.powi(attempt as i32);
        let delay_ms = delay_ms.min(self.max_backoff_ms as f64) as u64;
        Duration::from_millis(delay_ms)
    }

    /// 计算带抖动(jitter)的等待时间，避免雷群效应
    ///
    /// 使用 full jitter 策略：delay = random(0, base_delay)
    pub fn delay_with_jitter(&self, attempt: u32) -> Duration {
        let base = self.delay_for_attempt(attempt);
        let jitter_ms = (base.as_millis() as f64 * rand_fraction()) as u64;
        Duration::from_millis(jitter_ms.max(100)) // 最少 100ms
    }

    /// 判断 HTTP 状态码是否值得重试
    pub fn is_retryable_status(status: u16) -> bool {
        matches!(status, 429 | 500 | 502 | 503 | 529)
    }

    /// 判断错误字符串是否表示可重试的错误
    pub fn is_retryable_error(err: &str) -> bool {
        let lower = err.to_lowercase();
        lower.contains("timeout")
            || lower.contains("connection")
            || lower.contains("429")
            || lower.contains("rate limit")
            || lower.contains("overloaded")
            || lower.contains("500")
            || lower.contains("502")
            || lower.contains("503")
            || lower.contains("504")
            || lower.contains("529")
    }

    /// 从 HTTP 响应头中提取 Retry-After 值（秒）
    pub fn parse_retry_after(headers: &reqwest::header::HeaderMap) -> Option<Duration> {
        headers
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok())
            .map(Duration::from_secs)
    }
}

/// 带重试逻辑的 HTTP 请求执行器
///
/// 传入一个构建请求的闭包，自动处理重试。
/// 闭包需要每次调用都能构建一个新的请求（因为 reqwest::RequestBuilder 不可复用）。
pub async fn execute_with_retry<F, Fut>(
    config: &RetryConfig,
    build_request: F,
) -> anyhow::Result<reqwest::Response>
where
    F: Fn() -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<reqwest::Response>>,
{
    let mut last_error = None;

    for attempt in 0..=config.max_retries {
        match build_request().await {
            Ok(response) => {
                let status = response.status().as_u16();

                if !RetryConfig::is_retryable_status(status) {
                    // 成功或不可重试的错误，直接返回
                    return Ok(response);
                }

                // 可重试的错误
                if attempt >= config.max_retries {
                    let body = response.text().await.unwrap_or_default();
                    return Err(anyhow::anyhow!(
                        "API 请求失败，状态码 {}，已重试 {} 次: {}",
                        status,
                        config.max_retries,
                        body
                    ));
                }

                // 优先使用 Retry-After 头，其次使用带抖动的退避
                let delay = RetryConfig::parse_retry_after(response.headers())
                    .unwrap_or_else(|| config.delay_with_jitter(attempt));

                tracing::warn!(
                    "API 返回 {}，第 {}/{} 次重试，等待 {:?}",
                    status,
                    attempt + 1,
                    config.max_retries,
                    delay
                );

                tokio::time::sleep(delay).await;
            }
            Err(e) => {
                if attempt >= config.max_retries {
                    return Err(anyhow::anyhow!(
                        "API 请求失败，已重试 {} 次: {}",
                        config.max_retries,
                        e
                    ));
                }

                let delay = config.delay_with_jitter(attempt);
                tracing::warn!(
                    "API 请求错误: {}，第 {}/{} 次重试，等待 {:?}",
                    e,
                    attempt + 1,
                    config.max_retries,
                    delay
                );

                last_error = Some(e);
                tokio::time::sleep(delay).await;
            }
        }
    }

    Err(last_error.unwrap_or_else(|| anyhow::anyhow!("重试次数耗尽")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config() {
        let config = RetryConfig::default();
        assert_eq!(config.max_retries, 3);
        assert_eq!(config.initial_backoff_ms, 1000);
        assert_eq!(config.max_backoff_ms, 30_000);
        assert_eq!(config.backoff_multiplier, 2.0);
    }

    #[test]
    fn test_delay_exponential_backoff() {
        let config = RetryConfig::default();

        let d0 = config.delay_for_attempt(0);
        assert_eq!(d0, Duration::from_millis(1000)); // 1000 * 2^0

        let d1 = config.delay_for_attempt(1);
        assert_eq!(d1, Duration::from_millis(2000)); // 1000 * 2^1

        let d2 = config.delay_for_attempt(2);
        assert_eq!(d2, Duration::from_millis(4000)); // 1000 * 2^2

        let d3 = config.delay_for_attempt(3);
        assert_eq!(d3, Duration::from_millis(8000)); // 1000 * 2^3
    }

    #[test]
    fn test_delay_capped_at_max() {
        let config = RetryConfig {
            max_backoff_ms: 5000,
            ..RetryConfig::default()
        };

        // 1000 * 2^3 = 8000 > 5000 → capped at 5000
        let d3 = config.delay_for_attempt(3);
        assert_eq!(d3, Duration::from_millis(5000));
    }

    #[test]
    fn test_retryable_status() {
        // 可重试
        assert!(RetryConfig::is_retryable_status(429));
        assert!(RetryConfig::is_retryable_status(500));
        assert!(RetryConfig::is_retryable_status(502));
        assert!(RetryConfig::is_retryable_status(503));
        assert!(RetryConfig::is_retryable_status(529));

        // 不可重试
        assert!(!RetryConfig::is_retryable_status(200));
        assert!(!RetryConfig::is_retryable_status(400));
        assert!(!RetryConfig::is_retryable_status(401));
        assert!(!RetryConfig::is_retryable_status(403));
        assert!(!RetryConfig::is_retryable_status(404));
    }

    #[test]
    fn test_parse_retry_after() {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert("retry-after", "5".parse().unwrap());

        let delay = RetryConfig::parse_retry_after(&headers);
        assert_eq!(delay, Some(Duration::from_secs(5)));
    }

    #[test]
    fn test_parse_retry_after_missing() {
        let headers = reqwest::header::HeaderMap::new();
        assert!(RetryConfig::parse_retry_after(&headers).is_none());
    }

    #[test]
    fn test_parse_retry_after_invalid() {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert("retry-after", "not-a-number".parse().unwrap());

        assert!(RetryConfig::parse_retry_after(&headers).is_none());
    }

    #[test]
    fn test_delay_with_jitter() {
        let config = RetryConfig::default();
        let d = config.delay_with_jitter(0);
        // Should be between 100ms and base delay (1000ms)
        assert!(d.as_millis() >= 100);
        assert!(d.as_millis() <= 1000);
    }

    #[test]
    fn test_jitter_varies() {
        let config = RetryConfig::default();
        // Call multiple times — should not all be identical (probabilistic)
        let delays: Vec<Duration> = (0..10).map(|_| config.delay_with_jitter(2)).collect();
        // At least 2 different values in 10 calls
        let unique = delays.iter().collect::<std::collections::HashSet<_>>().len();
        assert!(unique >= 2, "Expected varied jitter, got {} unique values", unique);
    }

    #[test]
    fn test_is_retryable_error() {
        assert!(RetryConfig::is_retryable_error("Connection timeout"));
        assert!(RetryConfig::is_retryable_error("429 Too Many Requests"));
        assert!(RetryConfig::is_retryable_error("rate limit exceeded"));
        assert!(RetryConfig::is_retryable_error("server is overloaded"));
        assert!(RetryConfig::is_retryable_error("502 Bad Gateway"));
        assert!(RetryConfig::is_retryable_error("connection reset"));

        assert!(!RetryConfig::is_retryable_error("invalid api key"));
        assert!(!RetryConfig::is_retryable_error("authentication failed"));
        assert!(!RetryConfig::is_retryable_error("model not found"));
        assert!(!RetryConfig::is_retryable_error(""));
    }

    #[test]
    fn test_rand_fraction_range() {
        for _ in 0..100 {
            let f = super::rand_fraction();
            assert!(f >= 0.0 && f < 1.0, "rand_fraction out of range: {}", f);
        }
    }

    #[test]
    fn test_custom_config() {
        let config = RetryConfig {
            max_retries: 5,
            initial_backoff_ms: 500,
            max_backoff_ms: 10_000,
            backoff_multiplier: 1.5,
        };

        let d0 = config.delay_for_attempt(0);
        assert_eq!(d0, Duration::from_millis(500)); // 500 * 1.5^0

        let d1 = config.delay_for_attempt(1);
        assert_eq!(d1, Duration::from_millis(750)); // 500 * 1.5^1
    }
}
