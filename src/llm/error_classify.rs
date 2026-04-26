use std::time::Duration;

// ─── Error Types ───

/// Classification of LLM API errors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LlmErrorType {
    /// Rate limit / 429 error.
    RateLimit,
    /// Server-side error (5xx).
    ServerError,
    /// Request timed out.
    Timeout,
    /// Authentication or authorization failure.
    AuthError,
    /// Malformed request (4xx excluding rate limit and auth).
    InvalidRequest,
    /// Network-level failure (DNS, connection reset, etc.).
    NetworkError,
    /// The prompt exceeds the model's context window.
    ContextTooLong,
    /// Content was blocked by safety filters.
    ContentFiltered,
    /// Unrecognised error.
    Unknown,
}

/// A structured LLM error with classification metadata.
#[derive(Debug, Clone)]
pub struct LlmError {
    /// HTTP status code, if available.
    pub code: Option<u32>,
    /// Human-readable error message.
    pub message: String,
    /// Classified error type.
    pub error_type: LlmErrorType,
    /// Whether this error is safe to retry.
    pub is_retryable: bool,
}

impl std::fmt::Display for LlmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(code) = self.code {
            write!(f, "[{}] {}", code, self.message)
        } else {
            write!(f, "{}", self.message)
        }
    }
}

// ─── Retry Policy ───

/// Policy governing how LLM requests are retried on failure.
#[derive(Debug, Clone)]
pub struct LlmRetryPolicy {
    /// Maximum number of retries.
    pub max_retries: u32,
    /// Base delay before the first retry.
    pub base_delay: Duration,
    /// Maximum delay between retries.
    pub max_delay: Duration,
    /// Error message substrings that are considered retryable.
    pub retryable_errors: Vec<String>,
}

impl Default for LlmRetryPolicy {
    fn default() -> Self {
        Self {
            max_retries: 3,
            base_delay: Duration::from_secs(1),
            max_delay: Duration::from_secs(30),
            retryable_errors: vec![
                "overloaded".to_string(),
                "rate limit".to_string(),
                "timeout".to_string(),
                "connection".to_string(),
                "503".to_string(),
                "502".to_string(),
                "529".to_string(),
            ],
        }
    }
}

impl LlmRetryPolicy {
    /// Create a new retry policy with default settings.
    pub fn new() -> Self {
        Self::default()
    }

    /// Classify a raw error string into an `LlmError`.
    pub fn classify_error(&self, message: &str) -> LlmError {
        let lower = message.to_lowercase();
        let (error_type, is_retryable) = if lower.contains("rate limit") || lower.contains("429") {
            (LlmErrorType::RateLimit, true)
        } else if lower.contains("context") && (lower.contains("too long") || lower.contains("exceed")) {
            (LlmErrorType::ContextTooLong, false)
        } else if lower.contains("content filter") || lower.contains("safety") || lower.contains("blocked") {
            (LlmErrorType::ContentFiltered, false)
        } else if lower.contains("auth") || lower.contains("api key") || lower.contains("401") || lower.contains("403") {
            (LlmErrorType::AuthError, false)
        } else if lower.contains("timeout") {
            (LlmErrorType::Timeout, true)
        } else if lower.contains("connection") || lower.contains("network") || lower.contains("dns") {
            (LlmErrorType::NetworkError, true)
        } else if lower.contains("500") || lower.contains("502") || lower.contains("503") || lower.contains("529") {
            (LlmErrorType::ServerError, true)
        } else if lower.contains("invalid") || lower.contains("400") {
            (LlmErrorType::InvalidRequest, false)
        } else {
            (LlmErrorType::Unknown, false)
        };

        LlmError {
            code: None,
            message: message.to_string(),
            error_type,
            is_retryable,
        }
    }

    /// Whether a given error should be retried according to this policy.
    pub fn should_retry(&self, error: &LlmError, attempt: u32) -> bool {
        if attempt >= self.max_retries {
            return false;
        }
        if error.is_retryable {
            return true;
        }
        let lower = error.message.to_lowercase();
        self.retryable_errors.iter().any(|pat| lower.contains(pat))
    }

    /// Compute the delay for a given retry attempt using exponential backoff.
    pub fn delay_for_attempt(&self, attempt: u32) -> Duration {
        let millis = self.base_delay.as_millis() as f64 * 2.0f64.powi(attempt as i32);
        let capped = millis.min(self.max_delay.as_millis() as f64) as u64;
        Duration::from_millis(capped)
    }

    /// Convenience: check if an error is a rate-limit error.
    pub fn is_rate_limit(error: &LlmError) -> bool {
        error.error_type == LlmErrorType::RateLimit
    }

    /// Convenience: check if an error is a context-too-long error.
    pub fn is_context_too_long(error: &LlmError) -> bool {
        error.error_type == LlmErrorType::ContextTooLong
    }
}

/// Classify an HTTP error given the status code and response body.
pub fn classify_http_error(status: u16, body: &str) -> LlmError {
    let error_type = match status {
        429 => LlmErrorType::RateLimit,
        401 | 403 => LlmErrorType::AuthError,
        400 => {
            let lower = body.to_lowercase();
            if lower.contains("context") && (lower.contains("too long") || lower.contains("exceed")) {
                LlmErrorType::ContextTooLong
            } else if lower.contains("content filter") || lower.contains("safety") {
                LlmErrorType::ContentFiltered
            } else {
                LlmErrorType::InvalidRequest
            }
        }
        500 | 502 | 503 | 529 => LlmErrorType::ServerError,
        408 => LlmErrorType::Timeout,
        _ => LlmErrorType::Unknown,
    };

    let is_retryable = matches!(
        error_type,
        LlmErrorType::RateLimit | LlmErrorType::ServerError | LlmErrorType::Timeout
    );

    LlmError {
        code: Some(status as u32),
        message: body.to_string(),
        error_type,
        is_retryable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_classify_rate_limit() {
        let policy = LlmRetryPolicy::new();
        let err = policy.classify_error("429 rate limit exceeded");
        assert_eq!(err.error_type, LlmErrorType::RateLimit);
        assert!(err.is_retryable);
    }

    #[test]
    fn test_classify_auth_error() {
        let policy = LlmRetryPolicy::new();
        let err = policy.classify_error("Invalid API key");
        assert_eq!(err.error_type, LlmErrorType::AuthError);
        assert!(!err.is_retryable);
    }

    #[test]
    fn test_classify_context_too_long() {
        let policy = LlmRetryPolicy::new();
        let err = policy.classify_error("Context length exceeds maximum");
        assert_eq!(err.error_type, LlmErrorType::ContextTooLong);
        assert!(!err.is_retryable);
    }

    #[test]
    fn test_classify_content_filtered() {
        let policy = LlmRetryPolicy::new();
        let err = policy.classify_error("Content blocked by safety filter");
        assert_eq!(err.error_type, LlmErrorType::ContentFiltered);
        assert!(!err.is_retryable);
    }

    #[test]
    fn test_classify_http_429() {
        let err = classify_http_error(429, "Too many requests");
        assert_eq!(err.error_type, LlmErrorType::RateLimit);
        assert_eq!(err.code, Some(429));
        assert!(err.is_retryable);
    }

    #[test]
    fn test_classify_http_500() {
        let err = classify_http_error(500, "Internal server error");
        assert_eq!(err.error_type, LlmErrorType::ServerError);
        assert!(err.is_retryable);
    }

    #[test]
    fn test_classify_http_400_context() {
        let err = classify_http_error(400, "prompt context length exceeds limit");
        assert_eq!(err.error_type, LlmErrorType::ContextTooLong);
        assert!(!err.is_retryable);
    }

    #[test]
    fn test_should_retry_within_limit() {
        let policy = LlmRetryPolicy::new();
        let err = LlmError {
            code: Some(429),
            message: "rate limited".to_string(),
            error_type: LlmErrorType::RateLimit,
            is_retryable: true,
        };
        assert!(policy.should_retry(&err, 0));
        assert!(policy.should_retry(&err, 2));
        assert!(!policy.should_retry(&err, 3)); // max_retries=3
    }

    #[test]
    fn test_delay_for_attempt() {
        let policy = LlmRetryPolicy::new();
        let d0 = policy.delay_for_attempt(0);
        let d1 = policy.delay_for_attempt(1);
        let d2 = policy.delay_for_attempt(2);
        assert_eq!(d0, Duration::from_secs(1));
        assert_eq!(d1, Duration::from_secs(2));
        assert_eq!(d2, Duration::from_secs(4));
    }

    #[test]
    fn test_delay_capped() {
        let policy = LlmRetryPolicy {
            max_delay: Duration::from_secs(5),
            ..LlmRetryPolicy::default()
        };
        let d10 = policy.delay_for_attempt(10);
        assert_eq!(d10, Duration::from_secs(5));
    }

    #[test]
    fn test_is_rate_limit_helper() {
        let err = classify_http_error(429, "slow down");
        assert!(LlmRetryPolicy::is_rate_limit(&err));
        let err2 = classify_http_error(500, "oops");
        assert!(!LlmRetryPolicy::is_rate_limit(&err2));
    }

    #[test]
    fn test_is_context_too_long_helper() {
        let err = classify_http_error(400, "context too long");
        assert!(LlmRetryPolicy::is_context_too_long(&err));
    }

    #[test]
    fn test_llm_error_display() {
        let err = LlmError {
            code: Some(503),
            message: "Service unavailable".to_string(),
            error_type: LlmErrorType::ServerError,
            is_retryable: true,
        };
        let display = format!("{}", err);
        assert!(display.contains("503"));
        assert!(display.contains("Service unavailable"));
    }
}
