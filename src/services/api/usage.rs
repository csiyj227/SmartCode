//! 标准化的使用量追踪
//!
//! 统一不同 API 提供商的 token 使用量格式。

use serde::{Deserialize, Serialize};

/// 标准化的使用量
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct NormalizedUsage {
    /// 输入 token 数
    pub input_tokens: u64,
    /// 输出 token 数
    pub output_tokens: u64,
    /// 缓存读取 token 数
    pub cache_read_tokens: u64,
    /// 缓存创建 token 数
    pub cache_creation_tokens: u64,
}

impl NormalizedUsage {
    /// 总 token 数
    pub fn total_tokens(&self) -> u64 {
        self.input_tokens + self.output_tokens + self.cache_read_tokens + self.cache_creation_tokens
    }

    /// 合并另一个使用量
    pub fn merge(&mut self, other: &NormalizedUsage) {
        self.input_tokens += other.input_tokens;
        self.output_tokens += other.output_tokens;
        self.cache_read_tokens += other.cache_read_tokens;
        self.cache_creation_tokens += other.cache_creation_tokens;
    }

    /// 从 Anthropic API 响应解析
    ///
    /// Anthropic 格式:
    /// ```json
    /// { "usage": { "input_tokens": 100, "output_tokens": 50,
    ///   "cache_read_input_tokens": 10, "cache_creation_input_tokens": 5 } }
    /// ```
    pub fn from_anthropic(value: &serde_json::Value) -> Self {
        let usage = value.get("usage").unwrap_or(value);
        Self {
            input_tokens: usage
                .get("input_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0),
            output_tokens: usage
                .get("output_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0),
            cache_read_tokens: usage
                .get("cache_read_input_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0),
            cache_creation_tokens: usage
                .get("cache_creation_input_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0),
        }
    }

    /// 从 OpenAI API 响应解析
    ///
    /// OpenAI 格式:
    /// ```json
    /// { "usage": { "prompt_tokens": 100, "completion_tokens": 50,
    ///   "prompt_tokens_details": { "cached_tokens": 10 } } }
    /// ```
    pub fn from_openai(value: &serde_json::Value) -> Self {
        let usage = value.get("usage").unwrap_or(value);
        let cached = usage
            .get("prompt_tokens_details")
            .and_then(|d| d.get("cached_tokens"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);

        Self {
            input_tokens: usage
                .get("prompt_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0),
            output_tokens: usage
                .get("completion_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0),
            cache_read_tokens: cached,
            cache_creation_tokens: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_total_tokens() {
        let usage = NormalizedUsage {
            input_tokens: 100,
            output_tokens: 50,
            cache_read_tokens: 10,
            cache_creation_tokens: 5,
        };
        assert_eq!(usage.total_tokens(), 165);
    }

    #[test]
    fn test_merge() {
        let mut a = NormalizedUsage {
            input_tokens: 100,
            output_tokens: 50,
            cache_read_tokens: 0,
            cache_creation_tokens: 0,
        };
        let b = NormalizedUsage {
            input_tokens: 200,
            output_tokens: 100,
            cache_read_tokens: 10,
            cache_creation_tokens: 5,
        };
        a.merge(&b);
        assert_eq!(a.input_tokens, 300);
        assert_eq!(a.output_tokens, 150);
        assert_eq!(a.cache_read_tokens, 10);
        assert_eq!(a.cache_creation_tokens, 5);
    }

    #[test]
    fn test_from_anthropic() {
        let response = json!({
            "usage": {
                "input_tokens": 1000,
                "output_tokens": 500,
                "cache_read_input_tokens": 200,
                "cache_creation_input_tokens": 50
            }
        });
        let usage = NormalizedUsage::from_anthropic(&response);
        assert_eq!(usage.input_tokens, 1000);
        assert_eq!(usage.output_tokens, 500);
        assert_eq!(usage.cache_read_tokens, 200);
        assert_eq!(usage.cache_creation_tokens, 50);
    }

    #[test]
    fn test_from_anthropic_missing_fields() {
        let response = json!({
            "usage": {
                "input_tokens": 100,
                "output_tokens": 50
            }
        });
        let usage = NormalizedUsage::from_anthropic(&response);
        assert_eq!(usage.input_tokens, 100);
        assert_eq!(usage.output_tokens, 50);
        assert_eq!(usage.cache_read_tokens, 0);
        assert_eq!(usage.cache_creation_tokens, 0);
    }

    #[test]
    fn test_from_openai() {
        let response = json!({
            "usage": {
                "prompt_tokens": 800,
                "completion_tokens": 400,
                "prompt_tokens_details": {
                    "cached_tokens": 100
                }
            }
        });
        let usage = NormalizedUsage::from_openai(&response);
        assert_eq!(usage.input_tokens, 800);
        assert_eq!(usage.output_tokens, 400);
        assert_eq!(usage.cache_read_tokens, 100);
        assert_eq!(usage.cache_creation_tokens, 0);
    }

    #[test]
    fn test_default() {
        let usage = NormalizedUsage::default();
        assert_eq!(usage.total_tokens(), 0);
    }

    #[test]
    fn test_serialization_roundtrip() {
        let usage = NormalizedUsage {
            input_tokens: 100,
            output_tokens: 50,
            cache_read_tokens: 10,
            cache_creation_tokens: 5,
        };
        let json = serde_json::to_string(&usage).unwrap();
        let deserialized: NormalizedUsage = serde_json::from_str(&json).unwrap();
        assert_eq!(usage, deserialized);
    }
}
