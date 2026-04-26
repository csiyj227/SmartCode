//! 模型信息注册表
//!
//! 定义所有已知 LLM 模型的元数据，包括提供者、能力、上下文窗口等。

/// 模型元信息
#[derive(Debug, Clone)]
pub struct ModelInfo {
    /// 模型唯一标识符（如 "smartcode-opus-4-6"）
    pub id: String,
    /// 模型显示名称
    pub name: String,
    /// 模型提供者（如 "anthropic", "openai"）
    pub provider: String,
    /// 上下文窗口大小（token 数）
    pub context_window: usize,
    /// 最大输出 token 数
    pub max_output_tokens: usize,
    /// 是否支持流式输出
    pub supports_streaming: bool,
    /// 是否支持工具调用
    pub supports_tools: bool,
    /// 是否支持视觉（图片输入）
    pub supports_vision: bool,
    /// 是否支持 prompt cache
    pub supports_cache: bool,
    /// 发布日期（可选）
    pub released: Option<String>,
}

/// 默认模型 ID
pub fn default_model() -> &'static str {
    "smartcode-sonnet-4-6"
}

/// 返回所有已知模型的完整列表
pub fn all_models() -> Vec<ModelInfo> {
    vec![
        // ---- Anthropic ----
        ModelInfo {
            id: "smartcode-opus-4-6".into(),
            name: "SmartCode Opus 4.6".into(),
            provider: "anthropic".into(),
            context_window: 200_000,
            max_output_tokens: 32_000,
            supports_streaming: true,
            supports_tools: true,
            supports_vision: true,
            supports_cache: true,
            released: Some("2025-05".into()),
        },
        ModelInfo {
            id: "smartcode-sonnet-4-6".into(),
            name: "SmartCode Sonnet 4.6".into(),
            provider: "anthropic".into(),
            context_window: 200_000,
            max_output_tokens: 16_000,
            supports_streaming: true,
            supports_tools: true,
            supports_vision: true,
            supports_cache: true,
            released: Some("2025-05".into()),
        },
        ModelInfo {
            id: "smartcode-haiku-4-5".into(),
            name: "SmartCode Haiku 4.5".into(),
            provider: "anthropic".into(),
            context_window: 200_000,
            max_output_tokens: 8_000,
            supports_streaming: true,
            supports_tools: true,
            supports_vision: true,
            supports_cache: true,
            released: Some("2025-04".into()),
        },
        // ---- OpenAI ----
        ModelInfo {
            id: "gpt-4o".into(),
            name: "GPT-4o".into(),
            provider: "openai".into(),
            context_window: 128_000,
            max_output_tokens: 16_000,
            supports_streaming: true,
            supports_tools: true,
            supports_vision: true,
            supports_cache: true,
            released: Some("2024-05".into()),
        },
        ModelInfo {
            id: "gpt-4o-mini".into(),
            name: "GPT-4o Mini".into(),
            provider: "openai".into(),
            context_window: 128_000,
            max_output_tokens: 16_000,
            supports_streaming: true,
            supports_tools: true,
            supports_vision: true,
            supports_cache: false,
            released: Some("2024-07".into()),
        },
        ModelInfo {
            id: "gpt-4-turbo".into(),
            name: "GPT-4 Turbo".into(),
            provider: "openai".into(),
            context_window: 128_000,
            max_output_tokens: 4_096,
            supports_streaming: true,
            supports_tools: true,
            supports_vision: true,
            supports_cache: false,
            released: Some("2024-04".into()),
        },
        ModelInfo {
            id: "o1".into(),
            name: "o1".into(),
            provider: "openai".into(),
            context_window: 200_000,
            max_output_tokens: 100_000,
            supports_streaming: false,
            supports_tools: true,
            supports_vision: true,
            supports_cache: false,
            released: Some("2024-12".into()),
        },
        ModelInfo {
            id: "o1-mini".into(),
            name: "o1 Mini".into(),
            provider: "openai".into(),
            context_window: 128_000,
            max_output_tokens: 65_536,
            supports_streaming: false,
            supports_tools: true,
            supports_vision: false,
            supports_cache: false,
            released: Some("2024-09".into()),
        },
        ModelInfo {
            id: "o3".into(),
            name: "o3".into(),
            provider: "openai".into(),
            context_window: 200_000,
            max_output_tokens: 100_000,
            supports_streaming: false,
            supports_tools: true,
            supports_vision: true,
            supports_cache: false,
            released: Some("2025-04".into()),
        },
        ModelInfo {
            id: "o3-mini".into(),
            name: "o3 Mini".into(),
            provider: "openai".into(),
            context_window: 200_000,
            max_output_tokens: 100_000,
            supports_streaming: false,
            supports_tools: true,
            supports_vision: false,
            supports_cache: false,
            released: Some("2025-01".into()),
        },
        // ---- Google ----
        ModelInfo {
            id: "gemini-2.0-flash".into(),
            name: "Gemini 2.0 Flash".into(),
            provider: "google".into(),
            context_window: 1_048_576,
            max_output_tokens: 8_192,
            supports_streaming: true,
            supports_tools: true,
            supports_vision: true,
            supports_cache: false,
            released: Some("2025-02".into()),
        },
        // ---- DeepSeek ----
        ModelInfo {
            id: "deepseek-v3".into(),
            name: "DeepSeek V3".into(),
            provider: "deepseek".into(),
            context_window: 128_000,
            max_output_tokens: 8_192,
            supports_streaming: true,
            supports_tools: true,
            supports_vision: false,
            supports_cache: false,
            released: Some("2024-12".into()),
        },
        // ---- Meta (hosted) ----
        ModelInfo {
            id: "llama-3.3-70b".into(),
            name: "Llama 3.3 70B".into(),
            provider: "meta".into(),
            context_window: 128_000,
            max_output_tokens: 4_096,
            supports_streaming: true,
            supports_tools: true,
            supports_vision: false,
            supports_cache: false,
            released: Some("2024-12".into()),
        },
    ]
}

/// 根据模型 ID 查找模型信息
pub fn model_info(model_id: &str) -> Option<ModelInfo> {
    all_models().into_iter().find(|m| m.id == model_id)
}

/// 根据提供者筛选模型
pub fn models_by_provider(provider: &str) -> Vec<ModelInfo> {
    all_models()
        .into_iter()
        .filter(|m| m.provider == provider)
        .collect()
}

/// 判断模型 ID 是否有效（已知模型）
pub fn is_valid_model(id: &str) -> bool {
    all_models().iter().any(|m| m.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_model() {
        assert_eq!(default_model(), "smartcode-sonnet-4-6");
        assert!(is_valid_model(default_model()));
    }

    #[test]
    fn test_all_models_not_empty() {
        let models = all_models();
        assert!(models.len() >= 13);
    }

    #[test]
    fn test_model_info_found() {
        let info = model_info("smartcode-opus-4-6").unwrap();
        assert_eq!(info.provider, "anthropic");
        assert_eq!(info.context_window, 200_000);
        assert!(info.supports_vision);
        assert!(info.supports_cache);
    }

    #[test]
    fn test_model_info_not_found() {
        assert!(model_info("nonexistent-model").is_none());
    }

    #[test]
    fn test_models_by_provider_anthropic() {
        let anthropic = models_by_provider("anthropic");
        assert_eq!(anthropic.len(), 3);
        assert!(anthropic.iter().all(|m| m.provider == "anthropic"));
    }

    #[test]
    fn test_models_by_provider_openai() {
        let openai = models_by_provider("openai");
        assert!(openai.len() >= 6);
        assert!(openai.iter().all(|m| m.provider == "openai"));
    }

    #[test]
    fn test_models_by_provider_empty() {
        let unknown = models_by_provider("unknown-provider");
        assert!(unknown.is_empty());
    }

    #[test]
    fn test_is_valid_model() {
        assert!(is_valid_model("gpt-4o"));
        assert!(is_valid_model("smartcode-haiku-4-5"));
        assert!(is_valid_model("gemini-2.0-flash"));
        assert!(is_valid_model("deepseek-v3"));
        assert!(is_valid_model("llama-3.3-70b"));
        assert!(!is_valid_model("totally-fake"));
    }

    #[test]
    fn test_all_models_have_required_fields() {
        for m in all_models() {
            assert!(!m.id.is_empty(), "model id must not be empty");
            assert!(!m.name.is_empty(), "model name must not be empty");
            assert!(!m.provider.is_empty(), "model provider must not be empty");
            assert!(m.context_window > 0, "context_window must be positive");
            assert!(m.max_output_tokens > 0, "max_output_tokens must be positive");
        }
    }

    #[test]
    fn test_unique_model_ids() {
        let models = all_models();
        let mut ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
        let total = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), total, "model IDs must be unique");
    }
}
