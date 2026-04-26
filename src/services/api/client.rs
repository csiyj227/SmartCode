//! 统一 API 客户端
//!
//! 封装 HTTP 请求发送、重试、超时和健康检查逻辑。

use std::time::Duration;
use tracing;

/// API 客户端配置
#[derive(Debug, Clone)]
pub struct ApiClientConfig {
    /// API 基础 URL
    pub base_url: String,
    /// API 密钥
    pub api_key: String,
    /// 重试策略
    pub retry_policy: super::retry::RetryPolicy,
    /// 请求超时时间
    pub timeout: Duration,
}

impl ApiClientConfig {
    /// 使用默认重试策略创建配置
    pub fn with_defaults(base_url: String, api_key: String) -> Self {
        Self {
            base_url,
            api_key,
            retry_policy: super::retry::RetryPolicy::default(),
            timeout: Duration::from_secs(120),
        }
    }
}

/// 统一 API 客户端
pub struct ApiClient {
    config: ApiClientConfig,
    http: reqwest::Client,
}

impl ApiClient {
    /// 使用指定配置创建客户端
    pub fn new(config: ApiClientConfig) -> Self {
        let http = reqwest::Client::builder()
            .timeout(config.timeout)
            .build()
            .unwrap_or_default();
        Self { config, http }
    }

    /// 使用默认重试策略创建客户端
    pub fn with_default_retry(base_url: String, api_key: String) -> Self {
        Self::new(ApiClientConfig::with_defaults(base_url, api_key))
    }

    /// 获取配置引用
    pub fn config(&self) -> &ApiClientConfig {
        &self.config
    }

    /// 发送请求（带重试）
    pub async fn send_request(
        &self,
        request: &serde_json::Value,
    ) -> Result<serde_json::Value, super::errors::ApiErrorKind> {
        let url = format!("{}/v1/messages", self.config.base_url);
        let policy = self.config.retry_policy.clone();

        super::retry::with_retry(&policy, || async {
            let response = self
                .http
                .post(&url)
                .header("x-api-key", &self.config.api_key)
                .header("anthropic-version", "2023-06-01")
                .header("content-type", "application/json")
                .json(request)
                .send()
                .await
                .map_err(|e| {
                    if e.is_timeout() {
                        super::errors::ApiErrorKind::Timeout
                    } else if e.is_connect() {
                        super::errors::ApiErrorKind::Network(format!(
                            "Connection failed: {}",
                            e
                        ))
                    } else {
                        super::errors::ApiErrorKind::Network(e.to_string())
                    }
                })?;

            let status = response.status().as_u16();
            let body = response.text().await.map_err(|e| {
                super::errors::ApiErrorKind::Network(format!("Failed to read body: {}", e))
            })?;

            if status >= 200 && status < 300 {
                serde_json::from_str(&body).map_err(|e| {
                    super::errors::ApiErrorKind::Unknown(format!(
                        "Failed to parse response: {}",
                        e
                    ))
                })
            } else {
                Err(super::errors::ApiErrorKind::from_response(status, &body))
            }
        })
        .await
    }

    /// 发送流式请求
    pub async fn send_streaming(
        &self,
        request: &serde_json::Value,
    ) -> Result<reqwest::Response, super::errors::ApiErrorKind> {
        let url = format!("{}/v1/messages", self.config.base_url);

        // 流式请求不适用自动重试（状态难以回退），仅发送一次
        let response = self
            .http
            .post(&url)
            .header("x-api-key", &self.config.api_key)
            .header("anthropic-version", "2023-06-01")
            .header("content-type", "application/json")
            .json(request)
            .send()
            .await
            .map_err(|e| {
                if e.is_timeout() {
                    super::errors::ApiErrorKind::Timeout
                } else if e.is_connect() {
                    super::errors::ApiErrorKind::Network(format!("Connection failed: {}", e))
                } else {
                    super::errors::ApiErrorKind::Network(e.to_string())
                }
            })?;

        let status = response.status().as_u16();
        if status >= 200 && status < 300 {
            Ok(response)
        } else {
            let body = response.text().await.unwrap_or_default();
            Err(super::errors::ApiErrorKind::from_response(status, &body))
        }
    }

    /// 健康检查
    ///
    /// 发送一个轻量请求检测 API 是否可达。
    pub async fn health_check(&self) -> bool {
        let url = format!("{}/v1/messages", self.config.base_url);
        tracing::debug!(url = %url, "执行 API 健康检查");

        // 发送一个空的 OPTIONS 或 HEAD 请求来检测连通性
        // 如果端点不支持，我们也只需检查网络可达性
        match self
            .http
            .head(&url)
            .header("x-api-key", &self.config.api_key)
            .timeout(Duration::from_secs(10))
            .send()
            .await
        {
            Ok(resp) => {
                let status = resp.status().as_u16();
                // 4xx 说明 API 可达（只是请求无效）
                // 5xx 可能是暂时问题但服务在线
                tracing::debug!(status = status, "健康检查完成");
                status < 500
            }
            Err(e) => {
                tracing::warn!(error = %e, "健康检查失败");
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_with_defaults() {
        let config =
            ApiClientConfig::with_defaults("https://api.example.com".into(), "sk-test".into());
        assert_eq!(config.base_url, "https://api.example.com");
        assert_eq!(config.api_key, "sk-test");
        assert_eq!(config.timeout, Duration::from_secs(120));
        assert_eq!(config.retry_policy.max_retries, 3);
    }

    #[test]
    fn test_client_creation() {
        let client =
            ApiClient::with_default_retry("https://api.example.com".into(), "sk-test".into());
        assert_eq!(client.config().base_url, "https://api.example.com");
        assert_eq!(client.config().api_key, "sk-test");
    }

    #[test]
    fn test_client_custom_config() {
        let config = ApiClientConfig {
            base_url: "https://custom.api.com".into(),
            api_key: "sk-custom".into(),
            retry_policy: super::super::retry::RetryPolicy::no_jitter(5, 500),
            timeout: Duration::from_secs(60),
        };
        let client = ApiClient::new(config);
        assert_eq!(client.config().retry_policy.max_retries, 5);
        assert_eq!(client.config().timeout, Duration::from_secs(60));
    }

    #[tokio::test]
    async fn test_health_check_unreachable() {
        // 连接到不存在的地址应返回 false
        let client =
            ApiClient::with_default_retry("http://127.0.0.1:1".into(), "sk-test".into());
        let result = client.health_check().await;
        assert!(!result);
    }

    #[tokio::test]
    async fn test_send_request_network_error() {
        let mut config =
            ApiClientConfig::with_defaults("http://127.0.0.1:1".into(), "sk-test".into());
        config.retry_policy = super::super::retry::RetryPolicy::no_jitter(0, 10);
        let client = ApiClient::new(config);
        let result = client
            .send_request(&serde_json::json!({"model": "test"}))
            .await;
        assert!(result.is_err());
    }
}
