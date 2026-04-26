//! API 错误分类与处理
//!
//! 将各种 HTTP 状态码和网络错误统一归类，并提供重试建议。

/// API 错误分类
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiErrorKind {
    /// 速率限制 (429)
    RateLimited { retry_after_ms: Option<u64> },
    /// 服务器过载 (529)
    Overloaded,
    /// 上下文过长
    ContextTooLong { max_tokens: Option<usize> },
    /// 认证失败 (401/403)
    AuthFailed,
    /// 网络错误
    Network(String),
    /// 超时
    Timeout,
    /// 服务器错误 (500/502/503)
    ServerError { status: u16 },
    /// 请求无效 (400)
    BadRequest(String),
    /// 未知错误
    Unknown(String),
}

impl ApiErrorKind {
    /// 从 HTTP 状态码和响应体分类
    pub fn from_response(status: u16, body: &str) -> Self {
        match status {
            401 | 403 => ApiErrorKind::AuthFailed,
            429 => {
                // 尝试从响应体中解析 retry-after
                let retry_after_ms = Self::parse_retry_after(body);
                ApiErrorKind::RateLimited { retry_after_ms }
            }
            400 => {
                if body.contains("context") && body.contains("long") {
                    // 尝试从错误信息中提取 max_tokens
                    let max_tokens = Self::parse_max_tokens(body);
                    ApiErrorKind::ContextTooLong { max_tokens }
                } else {
                    ApiErrorKind::BadRequest(body.to_string())
                }
            }
            500 | 502 | 503 => ApiErrorKind::ServerError { status },
            529 => ApiErrorKind::Overloaded,
            _ => ApiErrorKind::Unknown(format!("HTTP {}: {}", status, body)),
        }
    }

    /// 是否应该重试
    pub fn is_retryable(&self) -> bool {
        matches!(
            self,
            ApiErrorKind::RateLimited { .. }
                | ApiErrorKind::Overloaded
                | ApiErrorKind::ServerError { .. }
                | ApiErrorKind::Network(_)
                | ApiErrorKind::Timeout
        )
    }

    /// 建议的重试延迟（毫秒）
    pub fn suggested_retry_ms(&self) -> Option<u64> {
        match self {
            ApiErrorKind::RateLimited { retry_after_ms } => {
                Some(retry_after_ms.unwrap_or(5000))
            }
            ApiErrorKind::Overloaded => Some(10000),
            ApiErrorKind::ServerError { status } => match status {
                502 => Some(2000),
                503 => Some(5000),
                _ => Some(3000),
            },
            ApiErrorKind::Network(_) => Some(2000),
            ApiErrorKind::Timeout => Some(5000),
            _ => None,
        }
    }

    /// 从响应体中解析 retry-after 毫秒数
    fn parse_retry_after(body: &str) -> Option<u64> {
        let parsed: serde_json::Result<serde_json::Value> = serde_json::from_str(body);
        if let Ok(val) = parsed {
            // Anthropic 风格: { "error": { "retry_after": 5.0 } }
            if let Some(retry) = val
                .get("error")
                .and_then(|e| e.get("retry_after"))
                .and_then(|r| r.as_f64())
            {
                return Some((retry * 1000.0) as u64);
            }
            // 通用风格: { "retry_after_ms": 5000 }
            if let Some(ms) = val.get("retry_after_ms").and_then(|r| r.as_u64()) {
                return Some(ms);
            }
        }
        None
    }

    /// 从响应体中解析 max_tokens
    fn parse_max_tokens(body: &str) -> Option<usize> {
        let parsed: serde_json::Result<serde_json::Value> = serde_json::from_str(body);
        if let Ok(val) = parsed {
            if let Some(max) = val
                .get("error")
                .and_then(|e| e.get("max_tokens"))
                .and_then(|m| m.as_u64())
            {
                return Some(max as usize);
            }
        }
        None
    }
}

impl std::fmt::Display for ApiErrorKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApiErrorKind::RateLimited { retry_after_ms } => {
                write!(f, "Rate limited")?;
                if let Some(ms) = retry_after_ms {
                    write!(f, " (retry after {}ms)", ms)?;
                }
                Ok(())
            }
            ApiErrorKind::Overloaded => write!(f, "Server overloaded (529)"),
            ApiErrorKind::ContextTooLong { max_tokens } => {
                write!(f, "Context too long")?;
                if let Some(max) = max_tokens {
                    write!(f, " (max {} tokens)", max)?;
                }
                Ok(())
            }
            ApiErrorKind::AuthFailed => write!(f, "Authentication failed"),
            ApiErrorKind::Network(msg) => write!(f, "Network error: {}", msg),
            ApiErrorKind::Timeout => write!(f, "Request timed out"),
            ApiErrorKind::ServerError { status } => {
                write!(f, "Server error (HTTP {})", status)
            }
            ApiErrorKind::BadRequest(msg) => write!(f, "Bad request: {}", msg),
            ApiErrorKind::Unknown(msg) => write!(f, "Unknown error: {}", msg),
        }
    }
}

impl std::error::Error for ApiErrorKind {}

impl AsRef<ApiErrorKind> for ApiErrorKind {
    fn as_ref(&self) -> &ApiErrorKind {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_from_response_rate_limited() {
        let err = ApiErrorKind::from_response(429, r#"{"retry_after_ms": 3000}"#);
        assert_eq!(
            err,
            ApiErrorKind::RateLimited {
                retry_after_ms: Some(3000)
            }
        );
    }

    #[test]
    fn test_from_response_auth_failed() {
        let err = ApiErrorKind::from_response(401, "unauthorized");
        assert_eq!(err, ApiErrorKind::AuthFailed);
        let err = ApiErrorKind::from_response(403, "forbidden");
        assert_eq!(err, ApiErrorKind::AuthFailed);
    }

    #[test]
    fn test_from_response_context_too_long() {
        let body = r#"{"error": {"message": "context too long", "max_tokens": 200000}}"#;
        let err = ApiErrorKind::from_response(400, body);
        assert_eq!(
            err,
            ApiErrorKind::ContextTooLong {
                max_tokens: Some(200000)
            }
        );
    }

    #[test]
    fn test_from_response_server_error() {
        let err = ApiErrorKind::from_response(500, "internal server error");
        assert_eq!(err, ApiErrorKind::ServerError { status: 500 });
    }

    #[test]
    fn test_from_response_overloaded() {
        let err = ApiErrorKind::from_response(529, "overloaded");
        assert_eq!(err, ApiErrorKind::Overloaded);
    }

    #[test]
    fn test_is_retryable() {
        assert!(ApiErrorKind::RateLimited {
            retry_after_ms: None
        }
        .is_retryable());
        assert!(ApiErrorKind::Overloaded.is_retryable());
        assert!(ApiErrorKind::ServerError { status: 500 }.is_retryable());
        assert!(ApiErrorKind::Network("conn reset".into()).is_retryable());
        assert!(ApiErrorKind::Timeout.is_retryable());
        assert!(!ApiErrorKind::AuthFailed.is_retryable());
        assert!(!ApiErrorKind::BadRequest("bad".into()).is_retryable());
    }

    #[test]
    fn test_suggested_retry_ms() {
        assert_eq!(
            ApiErrorKind::RateLimited {
                retry_after_ms: Some(2000)
            }
            .suggested_retry_ms(),
            Some(2000)
        );
        assert_eq!(
            ApiErrorKind::RateLimited {
                retry_after_ms: None
            }
            .suggested_retry_ms(),
            Some(5000)
        );
        assert_eq!(ApiErrorKind::Overloaded.suggested_retry_ms(), Some(10000));
        assert_eq!(ApiErrorKind::AuthFailed.suggested_retry_ms(), None);
    }

    #[test]
    fn test_display() {
        let err = ApiErrorKind::RateLimited {
            retry_after_ms: Some(1000),
        };
        assert!(err.to_string().contains("1000"));

        let err = ApiErrorKind::ServerError { status: 503 };
        assert!(err.to_string().contains("503"));
    }
}
