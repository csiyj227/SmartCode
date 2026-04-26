//! HTTP 类型 Hook
//!
//! 通过 HTTP POST 调用外部服务的 hook。
//! 将 HookInput 以 JSON 格式 POST 到指定 URL，
//! 解析响应为 HookOutput。
//! Supports custom headers, bearer token auth, timeout, retry with
//! exponential backoff, TLS configuration, and response validation.

use std::collections::HashMap;
use std::time::Duration;

use super::types::*;

/// HTTP Hook 配置
#[derive(Debug, Clone)]
pub struct HttpHookConfig {
    /// 目标 URL
    pub url: String,
    /// 自定义请求头
    pub headers: HashMap<String, String>,
    /// 超时时间（毫秒）
    pub timeout_ms: u64,
    /// Retry configuration
    pub retry: HttpRetryConfig,
    /// TLS configuration
    pub tls: TlsConfig,
    /// Expected response content type (for validation)
    pub expected_content_type: Option<String>,
}

/// Retry configuration for HTTP hooks
#[derive(Debug, Clone)]
pub struct HttpRetryConfig {
    /// Maximum number of retry attempts (0 means no retries)
    pub max_retries: u32,
    /// Base delay in milliseconds for the first retry
    pub base_delay_ms: u64,
    /// Backoff multiplier (delay doubles each attempt by default)
    pub backoff_multiplier: f64,
    /// Maximum delay cap in milliseconds
    pub max_delay_ms: u64,
    /// HTTP status codes that are eligible for retry
    pub retryable_status_codes: Vec<u16>,
}

impl Default for HttpRetryConfig {
    fn default() -> Self {
        Self {
            max_retries: 2,
            base_delay_ms: 500,
            backoff_multiplier: 2.0,
            max_delay_ms: 10_000,
            retryable_status_codes: vec![429, 500, 502, 503, 504],
        }
    }
}

impl HttpRetryConfig {
    /// No retries
    pub fn none() -> Self {
        Self {
            max_retries: 0,
            ..Default::default()
        }
    }

    /// Calculate the delay for a given attempt (0-indexed)
    pub fn delay_for_attempt(&self, attempt: u32) -> Duration {
        let raw = self.base_delay_ms as f64 * self.backoff_multiplier.powi(attempt as i32);
        let capped = (raw as u64).min(self.max_delay_ms);
        Duration::from_millis(capped)
    }

    /// Check whether a status code should trigger a retry
    pub fn is_retryable_status(&self, status: u16) -> bool {
        self.retryable_status_codes.contains(&status)
    }
}

/// TLS configuration for HTTP hooks
#[derive(Debug, Clone)]
pub struct TlsConfig {
    /// Whether to accept invalid / self-signed certificates
    pub accept_invalid_certs: bool,
    /// Minimum TLS version (as a string: "1.2", "1.3")
    pub min_tls_version: Option<String>,
}

impl Default for TlsConfig {
    fn default() -> Self {
        Self {
            accept_invalid_certs: false,
            min_tls_version: None,
        }
    }
}

/// Detailed response from an HTTP hook execution
#[derive(Debug, Clone)]
pub struct HttpHookResponse {
    /// The parsed hook output
    pub output: HookOutput,
    /// HTTP status code returned by the server
    pub status_code: u16,
    /// Response headers
    pub response_headers: HashMap<String, String>,
    /// Raw response body
    pub raw_body: String,
    /// Number of retry attempts that were made
    pub retry_attempts: u32,
    /// Total duration including retries
    pub total_duration_ms: u64,
}

impl HttpHookConfig {
    /// 创建新的 HTTP Hook 配置
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            headers: HashMap::new(),
            timeout_ms: DEFAULT_HOOK_TIMEOUT_MS,
            retry: HttpRetryConfig::none(),
            tls: TlsConfig::default(),
            expected_content_type: None,
        }
    }

    /// 添加请求头
    pub fn with_header(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.insert(key.into(), value.into());
        self
    }

    /// 设置超时时间
    pub fn with_timeout_ms(mut self, timeout_ms: u64) -> Self {
        self.timeout_ms = validate_timeout(timeout_ms);
        self
    }

    /// 添加认证 token
    pub fn with_bearer_token(self, token: impl Into<String>) -> Self {
        self.with_header("Authorization", format!("Bearer {}", token.into()))
    }

    /// Set retry configuration
    pub fn with_retry(mut self, retry: HttpRetryConfig) -> Self {
        self.retry = retry;
        self
    }

    /// Set TLS configuration
    pub fn with_tls(mut self, tls: TlsConfig) -> Self {
        self.tls = tls;
        self
    }

    /// Set expected response content type
    pub fn with_expected_content_type(mut self, ct: impl Into<String>) -> Self {
        self.expected_content_type = Some(ct.into());
        self
    }

    /// Build a reqwest client from this configuration
    fn build_client(&self) -> anyhow::Result<reqwest::Client> {
        let timeout = Duration::from_millis(self.timeout_ms);
        let mut builder = reqwest::Client::builder()
            .timeout(timeout)
            .danger_accept_invalid_certs(self.tls.accept_invalid_certs);

        if let Some(ref min_ver) = self.tls.min_tls_version {
            match min_ver.as_str() {
                "1.2" => {
                    builder = builder.min_tls_version(reqwest::tls::Version::TLS_1_2);
                }
                "1.3" => {
                    builder = builder.min_tls_version(reqwest::tls::Version::TLS_1_3);
                }
                _ => {
                    tracing::warn!("Unknown TLS version '{}', using default", min_ver);
                }
            }
        }

        Ok(builder.build()?)
    }

    /// Build request headers from configuration
    fn apply_headers(
        &self,
        mut request: reqwest::RequestBuilder,
    ) -> reqwest::RequestBuilder {
        for (key, value) in &self.headers {
            request = request.header(key.as_str(), value.as_str());
        }
        request
    }
}

/// HTTP Hook 执行器
pub struct HttpHookExecutor;

impl HttpHookExecutor {
    /// 执行 HTTP hook
    ///
    /// 将 HookInput 序列化为 JSON，POST 到配置的 URL。
    /// 解析响应为 HookOutput。网络错误时默认允许操作。
    pub async fn execute(
        config: &HttpHookConfig,
        input: &HookInput,
    ) -> anyhow::Result<HookOutput> {
        let detailed = Self::execute_detailed(config, input).await?;
        Ok(detailed.output)
    }

    /// Execute an HTTP hook and return detailed response information,
    /// including status code, response headers, retry attempts, etc.
    pub async fn execute_detailed(
        config: &HttpHookConfig,
        input: &HookInput,
    ) -> anyhow::Result<HttpHookResponse> {
        tracing::debug!("执行 HTTP Hook: {}", config.url);
        let start = std::time::Instant::now();

        let client = config.build_client()?;
        let mut last_err: Option<HttpAttemptError> = None;

        for attempt in 0..=config.retry.max_retries {
            if attempt > 0 {
                let delay = config.retry.delay_for_attempt(attempt - 1);
                tracing::debug!(
                    "HTTP hook retry attempt {}/{} for {} (delay {}ms)",
                    attempt,
                    config.retry.max_retries,
                    config.url,
                    delay.as_millis()
                );
                tokio::time::sleep(delay).await;
            }

            let request = client.post(&config.url).json(input);
            let request = config.apply_headers(request);

            match request.send().await {
                Ok(response) => {
                    let status = response.status();
                    let status_code = status.as_u16();

                    // Collect response headers
                    let response_headers: HashMap<String, String> = response
                        .headers()
                        .iter()
                        .map(|(k, v)| {
                            (k.to_string(), v.to_str().unwrap_or("").to_string())
                        })
                        .collect();

                    let raw_body = response.text().await.unwrap_or_default();

                    // Check content type if expected
                    if let Some(ref expected_ct) = config.expected_content_type {
                        if let Some(actual_ct) = response_headers.get("content-type") {
                            if !actual_ct.contains(expected_ct.as_str()) {
                                tracing::warn!(
                                    "HTTP hook content-type mismatch: expected '{}', got '{}'",
                                    expected_ct,
                                    actual_ct
                                );
                            }
                        }
                    }

                    // Should we retry this status code?
                    if !status.is_success()
                        && attempt < config.retry.max_retries
                        && config.retry.is_retryable_status(status_code)
                    {
                        last_err = Some(HttpAttemptError::StatusCode(status_code, raw_body));
                        continue;
                    }

                    let total_duration_ms = start.elapsed().as_millis() as u64;

                    if status.is_success() {
                        let output: HookOutput =
                            serde_json::from_str(&raw_body).unwrap_or(HookOutput {
                                action: HookAction::Allow,
                                message: None,
                                modified_input: None,
                            });
                        tracing::debug!("HTTP Hook 返回: {:?}", output.action);
                        return Ok(HttpHookResponse {
                            output,
                            status_code,
                            response_headers,
                            raw_body,
                            retry_attempts: attempt,
                            total_duration_ms,
                        });
                    } else {
                        tracing::warn!("HTTP Hook 返回非成功状态: {}", status);
                        return Ok(HttpHookResponse {
                            output: HookOutput {
                                action: HookAction::Allow,
                                message: Some(format!("HTTP Hook 返回 {}", status)),
                                modified_input: None,
                            },
                            status_code,
                            response_headers,
                            raw_body,
                            retry_attempts: attempt,
                            total_duration_ms,
                        });
                    }
                }
                Err(e) => {
                    let is_retryable = e.is_timeout()
                        || e.is_connect()
                        || e.is_request();

                    if attempt < config.retry.max_retries && is_retryable {
                        tracing::warn!(
                            "HTTP Hook 请求失败 (attempt {}/{}): {}",
                            attempt + 1,
                            config.retry.max_retries + 1,
                            e
                        );
                        last_err = Some(HttpAttemptError::Network(e.to_string()));
                        continue;
                    }

                    tracing::warn!("HTTP Hook 请求失败: {}", e);
                    let total_duration_ms = start.elapsed().as_millis() as u64;
                    return Ok(HttpHookResponse {
                        output: HookOutput {
                            action: HookAction::Allow,
                            message: Some(format!("HTTP Hook 请求失败: {}", e)),
                            modified_input: None,
                        },
                        status_code: 0,
                        response_headers: HashMap::new(),
                        raw_body: String::new(),
                        retry_attempts: attempt,
                        total_duration_ms,
                    });
                }
            }
        }

        // All retries exhausted
        let total_duration_ms = start.elapsed().as_millis() as u64;
        let message = match last_err {
            Some(HttpAttemptError::StatusCode(code, body)) => {
                format!("HTTP Hook failed after {} retries (last status {}): {}", config.retry.max_retries, code, body)
            }
            Some(HttpAttemptError::Network(msg)) => {
                format!("HTTP Hook failed after {} retries: {}", config.retry.max_retries, msg)
            }
            None => {
                "HTTP Hook failed (unknown error)".to_string()
            }
        };

        Ok(HttpHookResponse {
            output: HookOutput {
                action: HookAction::Allow,
                message: Some(message),
                modified_input: None,
            },
            status_code: 0,
            response_headers: HashMap::new(),
            raw_body: String::new(),
            retry_attempts: config.retry.max_retries,
            total_duration_ms,
        })
    }

    /// Execute an HTTP hook with a raw JSON value body instead of HookInput
    pub async fn execute_raw(
        config: &HttpHookConfig,
        body: &serde_json::Value,
    ) -> anyhow::Result<HttpHookResponse> {
        tracing::debug!("执行 raw HTTP Hook: {}", config.url);
        let start = std::time::Instant::now();
        let client = config.build_client()?;

        let request = client.post(&config.url).json(body);
        let request = config.apply_headers(request);

        match request.send().await {
            Ok(response) => {
                let status_code = response.status().as_u16();
                let response_headers: HashMap<String, String> = response
                    .headers()
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_str().unwrap_or("").to_string()))
                    .collect();
                let raw_body = response.text().await.unwrap_or_default();
                let total_duration_ms = start.elapsed().as_millis() as u64;

                let output = if status_code >= 200 && status_code < 300 {
                    serde_json::from_str(&raw_body).unwrap_or(HookOutput::allow())
                } else {
                    HookOutput {
                        action: HookAction::Allow,
                        message: Some(format!("HTTP {} returned", status_code)),
                        modified_input: None,
                    }
                };

                Ok(HttpHookResponse {
                    output,
                    status_code,
                    response_headers,
                    raw_body,
                    retry_attempts: 0,
                    total_duration_ms,
                })
            }
            Err(e) => {
                let total_duration_ms = start.elapsed().as_millis() as u64;
                Ok(HttpHookResponse {
                    output: HookOutput {
                        action: HookAction::Allow,
                        message: Some(format!("HTTP Hook error: {}", e)),
                        modified_input: None,
                    },
                    status_code: 0,
                    response_headers: HashMap::new(),
                    raw_body: String::new(),
                    retry_attempts: 0,
                    total_duration_ms,
                })
            }
        }
    }
}

/// Internal enum to track the kind of error during retry attempts
enum HttpAttemptError {
    StatusCode(u16, String),
    Network(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试 HTTP Hook 配置创建
    #[test]
    fn test_http_hook_config() {
        let config = HttpHookConfig::new("https://example.com/hook")
            .with_header("X-Custom", "value")
            .with_timeout_ms(5000);

        assert_eq!(config.url, "https://example.com/hook");
        assert_eq!(config.headers.get("X-Custom").unwrap(), "value");
        assert_eq!(config.timeout_ms, 5000);
    }

    /// 测试 Bearer Token 配置
    #[test]
    fn test_http_hook_bearer_token() {
        let config = HttpHookConfig::new("https://example.com")
            .with_bearer_token("my-token");

        assert_eq!(
            config.headers.get("Authorization").unwrap(),
            "Bearer my-token"
        );
    }

    /// 测试超时校验
    #[test]
    fn test_timeout_validation() {
        let config = HttpHookConfig::new("https://example.com")
            .with_timeout_ms(100_000);

        assert_eq!(config.timeout_ms, MAX_HOOK_TIMEOUT_MS);
    }

    /// 测试零超时使用默认值
    #[test]
    fn test_zero_timeout_uses_default() {
        let config = HttpHookConfig::new("https://example.com")
            .with_timeout_ms(0);

        assert_eq!(config.timeout_ms, DEFAULT_HOOK_TIMEOUT_MS);
    }

    /// 测试默认超时值
    #[test]
    fn test_default_timeout() {
        let config = HttpHookConfig::new("https://example.com");
        assert_eq!(config.timeout_ms, DEFAULT_HOOK_TIMEOUT_MS);
    }

    // ── New tests ──

    #[test]
    fn test_retry_config_default() {
        let cfg = HttpRetryConfig::default();
        assert_eq!(cfg.max_retries, 2);
        assert_eq!(cfg.base_delay_ms, 500);
        assert!((cfg.backoff_multiplier - 2.0).abs() < f64::EPSILON);
        assert!(cfg.retryable_status_codes.contains(&429));
        assert!(cfg.retryable_status_codes.contains(&503));
    }

    #[test]
    fn test_retry_config_none() {
        let cfg = HttpRetryConfig::none();
        assert_eq!(cfg.max_retries, 0);
    }

    #[test]
    fn test_retry_delay_calculation() {
        let cfg = HttpRetryConfig {
            max_retries: 5,
            base_delay_ms: 100,
            backoff_multiplier: 2.0,
            max_delay_ms: 1000,
            retryable_status_codes: vec![],
        };
        assert_eq!(cfg.delay_for_attempt(0), Duration::from_millis(100));
        assert_eq!(cfg.delay_for_attempt(1), Duration::from_millis(200));
        assert_eq!(cfg.delay_for_attempt(2), Duration::from_millis(400));
        assert_eq!(cfg.delay_for_attempt(3), Duration::from_millis(800));
        // Capped
        assert_eq!(cfg.delay_for_attempt(4), Duration::from_millis(1000));
    }

    #[test]
    fn test_retry_is_retryable_status() {
        let cfg = HttpRetryConfig::default();
        assert!(cfg.is_retryable_status(429));
        assert!(cfg.is_retryable_status(503));
        assert!(!cfg.is_retryable_status(200));
        assert!(!cfg.is_retryable_status(404));
    }

    #[test]
    fn test_tls_config_default() {
        let tls = TlsConfig::default();
        assert!(!tls.accept_invalid_certs);
        assert!(tls.min_tls_version.is_none());
    }

    #[test]
    fn test_config_with_tls() {
        let config = HttpHookConfig::new("https://example.com").with_tls(TlsConfig {
            accept_invalid_certs: true,
            min_tls_version: Some("1.2".into()),
        });
        assert!(config.tls.accept_invalid_certs);
        assert_eq!(config.tls.min_tls_version.as_deref(), Some("1.2"));
    }

    #[test]
    fn test_config_with_retry() {
        let config = HttpHookConfig::new("https://example.com")
            .with_retry(HttpRetryConfig::default());
        assert_eq!(config.retry.max_retries, 2);
    }

    #[test]
    fn test_config_with_expected_content_type() {
        let config = HttpHookConfig::new("https://example.com")
            .with_expected_content_type("application/json");
        assert_eq!(
            config.expected_content_type.as_deref(),
            Some("application/json")
        );
    }

    #[test]
    fn test_config_build_client() {
        let config = HttpHookConfig::new("https://example.com");
        let client = config.build_client();
        assert!(client.is_ok());
    }

    #[test]
    fn test_config_build_client_with_tls() {
        let config = HttpHookConfig::new("https://example.com").with_tls(TlsConfig {
            accept_invalid_certs: true,
            min_tls_version: Some("1.2".into()),
        });
        let client = config.build_client();
        assert!(client.is_ok());
    }

    #[test]
    fn test_http_hook_response_struct() {
        let resp = HttpHookResponse {
            output: HookOutput::allow(),
            status_code: 200,
            response_headers: HashMap::new(),
            raw_body: "{}".into(),
            retry_attempts: 0,
            total_duration_ms: 42,
        };
        assert_eq!(resp.status_code, 200);
        assert!(resp.output.is_allowed());
        assert_eq!(resp.retry_attempts, 0);
    }

    #[test]
    fn test_multiple_headers() {
        let config = HttpHookConfig::new("https://example.com")
            .with_header("X-First", "1")
            .with_header("X-Second", "2")
            .with_header("X-Third", "3");
        assert_eq!(config.headers.len(), 3);
        assert_eq!(config.headers.get("X-Second").unwrap(), "2");
    }

    #[tokio::test]
    async fn test_execute_raw_network_error() {
        // Connect to a port that is not listening
        let config = HttpHookConfig::new("http://127.0.0.1:1/nonexistent")
            .with_timeout_ms(1000);
        let body = serde_json::json!({"test": true});
        let result = HttpHookExecutor::execute_raw(&config, &body).await;
        assert!(result.is_ok());
        let resp = result.unwrap();
        // Should default to Allow on network error
        assert!(resp.output.is_allowed());
        assert!(resp.output.message.is_some());
        assert_eq!(resp.status_code, 0);
    }

    #[tokio::test]
    async fn test_execute_detailed_network_error() {
        let config = HttpHookConfig::new("http://127.0.0.1:1/nonexistent")
            .with_timeout_ms(1000);
        let input = HookInput::for_tool("pre_tool_use", "bash");
        let result = HttpHookExecutor::execute_detailed(&config, &input).await;
        assert!(result.is_ok());
        let resp = result.unwrap();
        assert!(resp.output.is_allowed());
        assert_eq!(resp.status_code, 0);
    }
}
