use serde::{Deserialize, Serialize};
use std::env;
use std::collections::HashMap;
use std::sync::LazyLock;

use super::r#trait::LlmProvider;
use super::anthropic::AnthropicProvider;
use super::openai::OpenAiProvider;
use super::keychain::KeychainStore;

// ─── 模型信息数据库 ───

/// 模型的元信息：token 限制、定价、能力
#[derive(Debug, Clone)]
pub struct ModelInfo {
    /// 模型 ID（API 使用的名称）
    pub model_id: &'static str,
    /// 显示名称
    pub display_name: &'static str,
    /// 所属提供者
    pub provider: ProviderType,
    /// 上下文窗口大小（input tokens）
    pub context_window: u64,
    /// 最大输出 tokens
    pub max_output_tokens: u32,
    /// 输入价格（美元 / 百万 token）
    pub input_price_per_m: f64,
    /// 输出价格（美元 / 百万 token）
    pub output_price_per_m: f64,
    /// 缓存输入价格（美元 / 百万 token，0 表示不支持）
    pub cache_input_price_per_m: f64,
    /// 是否支持工具调用
    pub supports_tools: bool,
    /// 是否支持视觉（图片输入）
    pub supports_vision: bool,
    /// 是否支持流式输出
    pub supports_streaming: bool,
}

impl ModelInfo {
    /// 根据 usage 估算费用（美元）
    pub fn estimate_cost(&self, input_tokens: u64, output_tokens: u64, cache_read_tokens: u64) -> f64 {
        let input_cost = (input_tokens as f64) * self.input_price_per_m / 1_000_000.0;
        let output_cost = (output_tokens as f64) * self.output_price_per_m / 1_000_000.0;
        let cache_cost = (cache_read_tokens as f64) * self.cache_input_price_per_m / 1_000_000.0;
        input_cost + output_cost + cache_cost
    }
}

/// 全局模型信息注册表
static MODEL_REGISTRY: LazyLock<HashMap<&'static str, ModelInfo>> = LazyLock::new(|| {
    let models = vec![
        // ─── SmartCode Compatible 模型 ───
        ModelInfo {
            model_id: "smartcode-opus-4-20250514",
            display_name: "SmartCode Opus 4",
            provider: ProviderType::Anthropic,
            context_window: 200_000,
            max_output_tokens: 32_768,
            input_price_per_m: 15.0,
            output_price_per_m: 75.0,
            cache_input_price_per_m: 1.875,
            supports_tools: true,
            supports_vision: true,
            supports_streaming: true,
        },
        ModelInfo {
            model_id: "smartcode-sonnet-4-20250514",
            display_name: "SmartCode Sonnet 4",
            provider: ProviderType::Anthropic,
            context_window: 200_000,
            max_output_tokens: 16_384,
            input_price_per_m: 3.0,
            output_price_per_m: 15.0,
            cache_input_price_per_m: 0.30,
            supports_tools: true,
            supports_vision: true,
            supports_streaming: true,
        },
        ModelInfo {
            model_id: "smartcode-haiku-4-20250514",
            display_name: "SmartCode Haiku 4",
            provider: ProviderType::Anthropic,
            context_window: 200_000,
            max_output_tokens: 8_192,
            input_price_per_m: 0.80,
            output_price_per_m: 4.0,
            cache_input_price_per_m: 0.08,
            supports_tools: true,
            supports_vision: true,
            supports_streaming: true,
        },
        ModelInfo {
            model_id: "smartcode-3-5-sonnet-20241022",
            display_name: "SmartCode 3.5 Sonnet",
            provider: ProviderType::Anthropic,
            context_window: 200_000,
            max_output_tokens: 8_192,
            input_price_per_m: 3.0,
            output_price_per_m: 15.0,
            cache_input_price_per_m: 0.30,
            supports_tools: true,
            supports_vision: true,
            supports_streaming: true,
        },
        ModelInfo {
            model_id: "smartcode-3-5-haiku-20241022",
            display_name: "SmartCode 3.5 Haiku",
            provider: ProviderType::Anthropic,
            context_window: 200_000,
            max_output_tokens: 8_192,
            input_price_per_m: 0.80,
            output_price_per_m: 4.0,
            cache_input_price_per_m: 0.08,
            supports_tools: true,
            supports_vision: true,
            supports_streaming: true,
        },
        // ─── OpenAI 模型 ───
        ModelInfo {
            model_id: "gpt-4o",
            display_name: "GPT-4o",
            provider: ProviderType::OpenAi,
            context_window: 128_000,
            max_output_tokens: 16_384,
            input_price_per_m: 2.50,
            output_price_per_m: 10.0,
            cache_input_price_per_m: 1.25,
            supports_tools: true,
            supports_vision: true,
            supports_streaming: true,
        },
        ModelInfo {
            model_id: "gpt-4o-mini",
            display_name: "GPT-4o Mini",
            provider: ProviderType::OpenAi,
            context_window: 128_000,
            max_output_tokens: 16_384,
            input_price_per_m: 0.15,
            output_price_per_m: 0.60,
            cache_input_price_per_m: 0.075,
            supports_tools: true,
            supports_vision: true,
            supports_streaming: true,
        },
        ModelInfo {
            model_id: "o1",
            display_name: "O1",
            provider: ProviderType::OpenAi,
            context_window: 200_000,
            max_output_tokens: 100_000,
            input_price_per_m: 15.0,
            output_price_per_m: 60.0,
            cache_input_price_per_m: 7.50,
            supports_tools: true,
            supports_vision: true,
            supports_streaming: true,
        },
        ModelInfo {
            model_id: "o3-mini",
            display_name: "O3 Mini",
            provider: ProviderType::OpenAi,
            context_window: 200_000,
            max_output_tokens: 100_000,
            input_price_per_m: 1.10,
            output_price_per_m: 4.40,
            cache_input_price_per_m: 0.55,
            supports_tools: true,
            supports_vision: false,
            supports_streaming: true,
        },
        // ─── SmartCode 4.5/4.6 模型（最新） ───
        ModelInfo {
            model_id: "smartcode-opus-4-6",
            display_name: "SmartCode Opus 4.6",
            provider: ProviderType::Anthropic,
            context_window: 200_000,
            max_output_tokens: 32_768,
            input_price_per_m: 15.0,
            output_price_per_m: 75.0,
            cache_input_price_per_m: 1.875,
            supports_tools: true,
            supports_vision: true,
            supports_streaming: true,
        },
        ModelInfo {
            model_id: "smartcode-sonnet-4-6",
            display_name: "SmartCode Sonnet 4.6",
            provider: ProviderType::Anthropic,
            context_window: 200_000,
            max_output_tokens: 16_384,
            input_price_per_m: 3.0,
            output_price_per_m: 15.0,
            cache_input_price_per_m: 0.30,
            supports_tools: true,
            supports_vision: true,
            supports_streaming: true,
        },
        ModelInfo {
            model_id: "smartcode-haiku-4-5-20251001",
            display_name: "SmartCode Haiku 4.5",
            provider: ProviderType::Anthropic,
            context_window: 200_000,
            max_output_tokens: 8_192,
            input_price_per_m: 0.80,
            output_price_per_m: 4.0,
            cache_input_price_per_m: 0.08,
            supports_tools: true,
            supports_vision: true,
            supports_streaming: true,
        },
        // ─── OpenAI GPT-4.1 / O4 模型 ───
        ModelInfo {
            model_id: "gpt-4.1",
            display_name: "GPT-4.1",
            provider: ProviderType::OpenAi,
            context_window: 1_047_576,
            max_output_tokens: 32_768,
            input_price_per_m: 2.0,
            output_price_per_m: 8.0,
            cache_input_price_per_m: 0.50,
            supports_tools: true,
            supports_vision: true,
            supports_streaming: true,
        },
        ModelInfo {
            model_id: "gpt-4.1-mini",
            display_name: "GPT-4.1 Mini",
            provider: ProviderType::OpenAi,
            context_window: 1_047_576,
            max_output_tokens: 32_768,
            input_price_per_m: 0.40,
            output_price_per_m: 1.60,
            cache_input_price_per_m: 0.10,
            supports_tools: true,
            supports_vision: true,
            supports_streaming: true,
        },
        ModelInfo {
            model_id: "o4-mini",
            display_name: "O4 Mini",
            provider: ProviderType::OpenAi,
            context_window: 200_000,
            max_output_tokens: 100_000,
            input_price_per_m: 1.10,
            output_price_per_m: 4.40,
            cache_input_price_per_m: 0.275,
            supports_tools: true,
            supports_vision: true,
            supports_streaming: true,
        },
    ];

    models.into_iter().map(|m| (m.model_id, m)).collect()
});

/// 查询模型信息
pub fn get_model_info(model_id: &str) -> Option<&'static ModelInfo> {
    MODEL_REGISTRY.get(model_id)
}

/// 获取所有已注册的模型
pub fn all_models() -> Vec<&'static ModelInfo> {
    MODEL_REGISTRY.values().collect()
}

/// 获取指定提供者的所有模型
pub fn models_for_provider(provider: ProviderType) -> Vec<&'static ModelInfo> {
    MODEL_REGISTRY
        .values()
        .filter(|m| m.provider == provider)
        .collect()
}

/// 获取模型的上下文窗口大小，未知模型返回默认值
pub fn context_window_for_model(model_id: &str) -> u64 {
    get_model_info(model_id)
        .map(|m| m.context_window)
        .unwrap_or(128_000) // 默认 128K
}

/// 获取模型的最大输出 tokens，未知模型返回默认值
pub fn max_output_for_model(model_id: &str) -> u32 {
    get_model_info(model_id)
        .map(|m| m.max_output_tokens)
        .unwrap_or(8_192)
}

/// LLM 配置
///
/// 控制使用哪个后端提供者、模型、API Key 以及请求参数。
/// API Key 优先级：配置字段 > 环境变量 > 报错提示
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmConfig {
    pub provider: ProviderType,
    pub model: Option<String>,
    pub api_key: Option<String>,
    pub base_url: Option<String>,
    pub max_tokens: u32,
    pub temperature: Option<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderType {
    Anthropic,
    OpenAi,
}

impl Default for LlmConfig {
    fn default() -> Self {
        Self {
            provider: ProviderType::Anthropic,
            model: None,
            api_key: None,
            base_url: None,
            max_tokens: 8192,
            temperature: None,
        }
    }
}

impl ProviderType {
    /// 从字符串解析提供者类型（不区分大小写）
    pub fn from_str_loose(s: &str) -> anyhow::Result<Self> {
        match s.to_lowercase().as_str() {
            "anthropic" | "smartcode" => Ok(ProviderType::Anthropic),
            "openai" | "gpt" | "ollama" | "vllm" => Ok(ProviderType::OpenAi),
            _ => anyhow::bail!(
                "不支持的 LLM 提供者: '{}'（支持: anthropic, openai, ollama, vllm）",
                s
            ),
        }
    }

    /// 对应的环境变量名
    fn env_key_name(&self) -> &'static str {
        match self {
            ProviderType::Anthropic => "ANTHROPIC_API_KEY",
            ProviderType::OpenAi => "OPENAI_API_KEY",
        }
    }
}

impl LlmConfig {
    /// 从配置构建 LLM 提供者实例
    ///
    /// 自动按优先级解析 API Key：
    /// 1. 配置中显式指定的 api_key
    /// 2. 对应的环境变量（ANTHROPIC_API_KEY / OPENAI_API_KEY）
    /// 3. 如果都没有，报错提示用户设置
    pub fn build_provider(&self) -> anyhow::Result<Box<dyn LlmProvider>> {
        let api_key = self.resolve_api_key()?;

        match self.provider {
            ProviderType::Anthropic => {
                let mut provider = AnthropicProvider::new(api_key);
                if let Some(url) = &self.base_url {
                    provider = provider.with_base_url(url.clone());
                }
                Ok(Box::new(provider))
            }
            ProviderType::OpenAi => {
                let mut provider = OpenAiProvider::new(api_key);
                if let Some(url) = &self.base_url {
                    provider = provider.with_base_url(url.clone());
                }
                Ok(Box::new(provider))
            }
        }
    }

    /// 解析 API Key
    ///
    /// 优先级：配置字段 > 环境变量 > 系统密钥库
    /// 如果都没有设置，返回错误提示。
    fn resolve_api_key(&self) -> anyhow::Result<String> {
        // 1. 配置中显式指定
        if let Some(key) = &self.api_key {
            if !key.is_empty() {
                return Ok(key.clone());
            }
        }

        // 2. 环境变量
        let env_name = self.provider.env_key_name();
        if let Ok(key) = env::var(env_name) {
            if !key.is_empty() {
                return Ok(key);
            }
        }

        // 3. 系统密钥库（Keychain / SecretService / 文件）
        let keychain = KeychainStore::new();
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            // We're inside an async runtime — use block_in_place to avoid
            // the "cannot block from within a runtime" panic.
            let result = tokio::task::block_in_place(|| {
                handle.block_on(keychain.get(env_name))
            });
            if let Ok(key) = result {
                if !key.is_empty() {
                    tracing::debug!("从系统密钥库加载 API Key: {}", env_name);
                    return Ok(key);
                }
            }
        }

        // 4. 对于本地模型（ollama 等），API Key 可能不需要
        if self.base_url.is_some() {
            // 自定义端点可能不需要 API Key（如本地 ollama）
            return Ok(String::new());
        }

        anyhow::bail!(
            "未找到 API Key。请设置环境变量 {} 或使用 `smart-code --store-key` 存储到系统密钥库。\n\
             例如: export {}=sk-...",
            env_name,
            env_name
        )
    }

    /// 获取实际使用的模型名称
    ///
    /// 如果用户未指定模型，则使用提供者的默认模型。
    pub fn effective_model(&self, provider: &dyn LlmProvider) -> String {
        self.model
            .clone()
            .unwrap_or_else(|| provider.default_model().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── ModelInfo tests ──

    #[test]
    fn test_estimate_cost_basic() {
        let info = get_model_info("smartcode-sonnet-4-20250514").unwrap();
        // 1M input tokens at $3/M + 1M output tokens at $15/M = $18
        let cost = info.estimate_cost(1_000_000, 1_000_000, 0);
        assert!((cost - 18.0).abs() < 0.001);
    }

    #[test]
    fn test_estimate_cost_with_cache() {
        let info = get_model_info("smartcode-sonnet-4-20250514").unwrap();
        // 1M cache reads at $0.30/M = $0.30
        let cost = info.estimate_cost(0, 0, 1_000_000);
        assert!((cost - 0.30).abs() < 0.001);
    }

    #[test]
    fn test_estimate_cost_zero() {
        let info = get_model_info("smartcode-sonnet-4-20250514").unwrap();
        assert_eq!(info.estimate_cost(0, 0, 0), 0.0);
    }

    #[test]
    fn test_get_model_info_known() {
        let info = get_model_info("smartcode-opus-4-20250514");
        assert!(info.is_some());
        let info = info.unwrap();
        assert_eq!(info.display_name, "SmartCode Opus 4");
        assert_eq!(info.context_window, 200_000);
        assert!(info.supports_tools);
        assert!(info.supports_vision);
    }

    #[test]
    fn test_get_model_info_unknown() {
        assert!(get_model_info("nonexistent-model").is_none());
    }

    #[test]
    fn test_all_models_not_empty() {
        let models = all_models();
        assert!(models.len() >= 9); // At least 9 models in registry
    }

    #[test]
    fn test_models_for_provider() {
        let anthropic = models_for_provider(ProviderType::Anthropic);
        assert!(anthropic.len() >= 4);
        for m in &anthropic {
            assert_eq!(m.provider, ProviderType::Anthropic);
        }

        let openai = models_for_provider(ProviderType::OpenAi);
        assert!(openai.len() >= 4);
        for m in &openai {
            assert_eq!(m.provider, ProviderType::OpenAi);
        }
    }

    #[test]
    fn test_context_window_known_model() {
        assert_eq!(context_window_for_model("smartcode-opus-4-20250514"), 200_000);
        assert_eq!(context_window_for_model("gpt-4o"), 128_000);
    }

    #[test]
    fn test_context_window_unknown_model() {
        assert_eq!(context_window_for_model("unknown-model"), 128_000); // default
    }

    #[test]
    fn test_max_output_known_model() {
        assert_eq!(max_output_for_model("smartcode-opus-4-20250514"), 32_768);
        assert_eq!(max_output_for_model("gpt-4o"), 16_384);
    }

    #[test]
    fn test_max_output_unknown_model() {
        assert_eq!(max_output_for_model("unknown"), 8_192); // default
    }

    // ── ProviderType tests ──

    #[test]
    fn test_provider_from_str_valid() {
        assert_eq!(ProviderType::from_str_loose("anthropic").unwrap(), ProviderType::Anthropic);
        assert_eq!(ProviderType::from_str_loose("smartcode").unwrap(), ProviderType::Anthropic);
        assert_eq!(ProviderType::from_str_loose("openai").unwrap(), ProviderType::OpenAi);
        assert_eq!(ProviderType::from_str_loose("gpt").unwrap(), ProviderType::OpenAi);
        assert_eq!(ProviderType::from_str_loose("ollama").unwrap(), ProviderType::OpenAi);
        assert_eq!(ProviderType::from_str_loose("vllm").unwrap(), ProviderType::OpenAi);
    }

    #[test]
    fn test_provider_from_str_case_insensitive() {
        assert_eq!(ProviderType::from_str_loose("ANTHROPIC").unwrap(), ProviderType::Anthropic);
        assert_eq!(ProviderType::from_str_loose("OpenAI").unwrap(), ProviderType::OpenAi);
    }

    #[test]
    fn test_provider_from_str_invalid() {
        assert!(ProviderType::from_str_loose("unknown").is_err());
        assert!(ProviderType::from_str_loose("").is_err());
    }

    #[test]
    fn test_provider_env_key_name() {
        assert_eq!(ProviderType::Anthropic.env_key_name(), "ANTHROPIC_API_KEY");
        assert_eq!(ProviderType::OpenAi.env_key_name(), "OPENAI_API_KEY");
    }

    // ── LlmConfig tests ──

    #[test]
    fn test_default_config() {
        let config = LlmConfig::default();
        assert_eq!(config.provider, ProviderType::Anthropic);
        assert!(config.model.is_none());
        assert!(config.api_key.is_none());
        assert!(config.base_url.is_none());
        assert_eq!(config.max_tokens, 8192);
        assert!(config.temperature.is_none());
    }

    #[test]
    fn test_config_serialization() {
        let config = LlmConfig {
            provider: ProviderType::OpenAi,
            model: Some("gpt-4o".to_string()),
            api_key: None,
            base_url: Some("http://localhost:11434/v1".to_string()),
            max_tokens: 4096,
            temperature: Some(0.7),
        };
        let json = serde_json::to_value(&config).unwrap();
        assert_eq!(json["provider"], "openai");
        assert_eq!(json["model"], "gpt-4o");
        assert_eq!(json["max_tokens"], 4096);
    }

    #[test]
    fn test_config_deserialization() {
        let json = serde_json::json!({
            "provider": "anthropic",
            "max_tokens": 16384
        });
        let config: LlmConfig = serde_json::from_value(json).unwrap();
        assert_eq!(config.provider, ProviderType::Anthropic);
        assert_eq!(config.max_tokens, 16384);
    }
}
