//! 隐私合规过滤
//!
//! 在上报前过滤敏感信息，确保合规。
//!
//! 对标 CC: `services/analytics/privacy.ts`

use serde_json::Value;

/// 隐私过滤级别
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrivacyLevel {
    /// 不过滤
    None,
    /// 基础过滤（PII）
    Basic,
    /// 严格过滤（所有元数据）
    Strict,
    /// 完全禁用分析
    OptOut,
}

/// 隐私过滤器
pub struct PrivacyFilter {
    level: PrivacyLevel,
    /// 需要过滤的字段名
    sensitive_fields: Vec<String>,
    /// 允许的事件名（严格模式下）
    allowed_events: Vec<String>,
}

impl PrivacyFilter {
    pub fn new(level: PrivacyLevel) -> Self {
        Self {
            level,
            sensitive_fields: vec![
                "email".to_string(),
                "username".to_string(),
                "password".to_string(),
                "token".to_string(),
                "api_key".to_string(),
                "secret".to_string(),
                "ip_address".to_string(),
                "file_path".to_string(),
                "home_dir".to_string(),
            ],
            allowed_events: vec![
                "session_start".to_string(),
                "session_end".to_string(),
                "tool_use".to_string(),
                "command_use".to_string(),
                "error".to_string(),
            ],
        }
    }

    /// 检查事件是否应该被过滤掉
    pub fn should_filter_event(&self, event_name: &str) -> bool {
        match self.level {
            PrivacyLevel::OptOut => true,
            PrivacyLevel::Strict => !self.allowed_events.contains(&event_name.to_string()),
            _ => false,
        }
    }

    /// 过滤事件属性中的敏感信息
    pub fn filter_properties(&self, properties: &Value) -> Value {
        match self.level {
            PrivacyLevel::None => properties.clone(),
            PrivacyLevel::OptOut => Value::Object(serde_json::Map::new()),
            PrivacyLevel::Basic | PrivacyLevel::Strict => {
                if let Value::Object(map) = properties {
                    let mut filtered = serde_json::Map::new();
                    for (key, value) in map {
                        if self.is_sensitive(key) {
                            filtered.insert(key.clone(), Value::String("[REDACTED]".to_string()));
                        } else {
                            filtered.insert(key.clone(), self.redact_nested(value));
                        }
                    }
                    Value::Object(filtered)
                } else {
                    properties.clone()
                }
            }
        }
    }

    fn is_sensitive(&self, field: &str) -> bool {
        let lower = field.to_lowercase();
        self.sensitive_fields.iter().any(|s| lower.contains(s))
    }

    fn redact_nested(&self, value: &Value) -> Value {
        match value {
            Value::Object(map) => {
                let mut filtered = serde_json::Map::new();
                for (k, v) in map {
                    if self.is_sensitive(k) {
                        filtered.insert(k.clone(), Value::String("[REDACTED]".to_string()));
                    } else {
                        filtered.insert(k.clone(), self.redact_nested(v));
                    }
                }
                Value::Object(filtered)
            }
            Value::String(s) if self.level == PrivacyLevel::Strict && s.len() > 100 => {
                Value::String(format!("{}...", &s[..50]))
            }
            other => other.clone(),
        }
    }

    pub fn level(&self) -> PrivacyLevel {
        self.level
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_none_level() {
        let filter = PrivacyFilter::new(PrivacyLevel::None);
        let props = json!({"email": "test@example.com", "count": 5});
        let filtered = filter.filter_properties(&props);
        assert_eq!(filtered, props);
    }

    #[test]
    fn test_basic_redaction() {
        let filter = PrivacyFilter::new(PrivacyLevel::Basic);
        let props = json!({"email": "test@example.com", "count": 5, "api_key": "sk-123"});
        let filtered = filter.filter_properties(&props);
        assert_eq!(filtered["email"], "[REDACTED]");
        assert_eq!(filtered["count"], 5);
        assert_eq!(filtered["api_key"], "[REDACTED]");
    }

    #[test]
    fn test_strict_event_filter() {
        let filter = PrivacyFilter::new(PrivacyLevel::Strict);
        assert!(!filter.should_filter_event("session_start"));
        assert!(filter.should_filter_event("custom_event"));
    }

    #[test]
    fn test_opt_out() {
        let filter = PrivacyFilter::new(PrivacyLevel::OptOut);
        assert!(filter.should_filter_event("session_start"));
        let props = json!({"count": 5});
        let filtered = filter.filter_properties(&props);
        assert_eq!(filtered, json!({}));
    }

    #[test]
    fn test_nested_redaction() {
        let filter = PrivacyFilter::new(PrivacyLevel::Basic);
        let props = json!({"user": {"email": "test@example.com", "name": "Alice"}});
        let filtered = filter.filter_properties(&props);
        assert_eq!(filtered["user"]["email"], "[REDACTED]");
        assert_eq!(filtered["user"]["name"], "Alice");
    }
}
