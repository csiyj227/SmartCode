//! 远程配置拉取器
//!
//! 定期从远程端点拉取配置。
//!
//! 对标 CC: `services/remoteManagedSettings/fetcher.ts`

use std::time::Duration;

use super::RemoteSetting;

/// 拉取配置
#[derive(Debug, Clone)]
pub struct FetcherConfig {
    pub endpoint: String,
    pub timeout: Duration,
    pub auth_token: Option<String>,
    pub etag: Option<String>,
}

impl Default for FetcherConfig {
    fn default() -> Self {
        Self {
            endpoint: String::new(),
            timeout: Duration::from_secs(10),
            auth_token: None,
            etag: None,
        }
    }
}

/// 拉取结果
#[derive(Debug)]
pub enum FetchResult {
    /// 有更新
    Updated {
        settings: Vec<RemoteSetting>,
        etag: Option<String>,
    },
    /// 无变化 (304)
    NotModified,
    /// 错误
    Error(String),
}

/// 远程配置拉取器
pub struct SettingsFetcher {
    config: FetcherConfig,
    /// 连续错误次数
    consecutive_errors: u32,
    /// 最大连续错误（超过后暂停拉取）
    max_consecutive_errors: u32,
}

impl SettingsFetcher {
    pub fn new(config: FetcherConfig) -> Self {
        Self {
            config,
            consecutive_errors: 0,
            max_consecutive_errors: 5,
        }
    }

    /// 执行一次拉取
    pub async fn fetch(&mut self) -> FetchResult {
        if self.consecutive_errors >= self.max_consecutive_errors {
            return FetchResult::Error(format!(
                "Paused after {} consecutive errors",
                self.consecutive_errors
            ));
        }

        if self.config.endpoint.is_empty() {
            return FetchResult::Error("No endpoint configured".to_string());
        }

        // In production: HTTP GET with ETag/If-None-Match
        // For now, simulate
        self.consecutive_errors = 0;
        FetchResult::NotModified
    }

    /// 重置错误计数
    pub fn reset_errors(&mut self) {
        self.consecutive_errors = 0;
    }

    /// 是否暂停
    pub fn is_paused(&self) -> bool {
        self.consecutive_errors >= self.max_consecutive_errors
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_fetch_no_endpoint() {
        let mut fetcher = SettingsFetcher::new(FetcherConfig::default());
        let result = fetcher.fetch().await;
        assert!(matches!(result, FetchResult::Error(_)));
    }

    #[tokio::test]
    async fn test_fetch_with_endpoint() {
        let mut fetcher = SettingsFetcher::new(FetcherConfig {
            endpoint: "https://api.example.com/settings".to_string(),
            ..Default::default()
        });
        let result = fetcher.fetch().await;
        assert!(matches!(result, FetchResult::NotModified));
    }

    #[test]
    fn test_pause_after_errors() {
        let mut fetcher = SettingsFetcher::new(FetcherConfig::default());
        fetcher.consecutive_errors = 5;
        assert!(fetcher.is_paused());
    }
}
