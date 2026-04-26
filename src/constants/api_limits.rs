//! 模型定价与限制
//!
//! 各个 LLM 模型的上下文窗口、输出 token 限制及定价信息。

/// 模型定价（单位：美元/百万 token）
#[derive(Debug, Clone)]
pub struct ModelPricing {
    /// 输入 token 价格（$/Mtok）
    pub input_per_mtok: f64,
    /// 输出 token 价格（$/Mtok）
    pub output_per_mtok: f64,
    /// 缓存读取价格（$/Mtok）
    pub cache_read_per_mtok: f64,
    /// 缓存写入价格（$/Mtok）
    pub cache_write_per_mtok: f64,
}

/// 模型 token 限制
#[derive(Debug, Clone)]
pub struct ModelLimits {
    /// 上下文窗口大小（token 数）
    pub context_window: usize,
    /// 最大输出 token 数
    pub max_output_tokens: u32,
    /// 默认输出 token 数
    pub default_max_output: u32,
}

/// 默认上下文窗口大小
const DEFAULT_CONTEXT_WINDOW: usize = 128_000;
/// 默认最大输出 token
const DEFAULT_MAX_OUTPUT_TOKENS: u32 = 8_192;
/// 默认输出 token
const DEFAULT_MAX_OUTPUT: u32 = 4_096;

/// 获取模型的 token 限制，未知模型返回默认值
pub fn get_model_limits(model: &str) -> ModelLimits {
    match model {
        // SmartCode Opus 系列
        "smartcode-opus-4-6" | "smartcode-opus-4-0" => ModelLimits {
            context_window: 200_000,
            max_output_tokens: 32_000,
            default_max_output: 16_000,
        },
        // SmartCode Sonnet 系列
        "smartcode-sonnet-4-6" | "smartcode-sonnet-4-5-20250514" => ModelLimits {
            context_window: 200_000,
            max_output_tokens: 16_000,
            default_max_output: 8_000,
        },
        // SmartCode Haiku 系列
        "smartcode-haiku-4-5" => ModelLimits {
            context_window: 200_000,
            max_output_tokens: 8_000,
            default_max_output: 4_096,
        },
        // OpenAI GPT-4o
        "gpt-4o" => ModelLimits {
            context_window: 128_000,
            max_output_tokens: 16_000,
            default_max_output: 8_000,
        },
        // OpenAI GPT-4o-mini
        "gpt-4o-mini" => ModelLimits {
            context_window: 128_000,
            max_output_tokens: 16_000,
            default_max_output: 8_000,
        },
        // 未知模型使用默认值
        _ => ModelLimits {
            context_window: DEFAULT_CONTEXT_WINDOW,
            max_output_tokens: DEFAULT_MAX_OUTPUT_TOKENS,
            default_max_output: DEFAULT_MAX_OUTPUT,
        },
    }
}

/// 获取模型定价，未知模型返回 None
pub fn get_model_pricing(model: &str) -> Option<ModelPricing> {
    match model {
        // SmartCode Opus: $15 输入 / $75 输出
        "smartcode-opus-4-6" | "smartcode-opus-4-0" => Some(ModelPricing {
            input_per_mtok: 15.0,
            output_per_mtok: 75.0,
            cache_read_per_mtok: 1.50,
            cache_write_per_mtok: 18.75,
        }),
        // SmartCode Sonnet: $3 输入 / $15 输出
        "smartcode-sonnet-4-6" | "smartcode-sonnet-4-5-20250514" => Some(ModelPricing {
            input_per_mtok: 3.0,
            output_per_mtok: 15.0,
            cache_read_per_mtok: 0.30,
            cache_write_per_mtok: 3.75,
        }),
        // SmartCode Haiku: $0.80 输入 / $4 输出
        "smartcode-haiku-4-5" => Some(ModelPricing {
            input_per_mtok: 0.80,
            output_per_mtok: 4.0,
            cache_read_per_mtok: 0.08,
            cache_write_per_mtok: 1.0,
        }),
        // GPT-4o: $2.50 输入 / $10 输出
        "gpt-4o" => Some(ModelPricing {
            input_per_mtok: 2.50,
            output_per_mtok: 10.0,
            cache_read_per_mtok: 1.25,
            cache_write_per_mtok: 2.50,
        }),
        // GPT-4o-mini: $0.15 输入 / $0.60 输出
        "gpt-4o-mini" => Some(ModelPricing {
            input_per_mtok: 0.15,
            output_per_mtok: 0.60,
            cache_read_per_mtok: 0.075,
            cache_write_per_mtok: 0.15,
        }),
        // 未知模型无定价
        _ => None,
    }
}

/// 根据 token 数量和定价计算费用（美元）
pub fn calculate_cost(
    input_tokens: u64,
    output_tokens: u64,
    cache_read_tokens: u64,
    cache_write_tokens: u64,
    pricing: &ModelPricing,
) -> f64 {
    let mtok = 1_000_000.0_f64;
    (input_tokens as f64 / mtok) * pricing.input_per_mtok
        + (output_tokens as f64 / mtok) * pricing.output_per_mtok
        + (cache_read_tokens as f64 / mtok) * pricing.cache_read_per_mtok
        + (cache_write_tokens as f64 / mtok) * pricing.cache_write_per_mtok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_opus_limits() {
        let limits = get_model_limits("smartcode-opus-4-6");
        assert_eq!(limits.context_window, 200_000);
        assert_eq!(limits.max_output_tokens, 32_000);
    }

    #[test]
    fn test_sonnet_limits() {
        let limits = get_model_limits("smartcode-sonnet-4-6");
        assert_eq!(limits.context_window, 200_000);
        assert_eq!(limits.max_output_tokens, 16_000);
    }

    #[test]
    fn test_unknown_model_fallback() {
        let limits = get_model_limits("some-future-model");
        assert_eq!(limits.context_window, DEFAULT_CONTEXT_WINDOW);
        assert_eq!(limits.max_output_tokens, DEFAULT_MAX_OUTPUT_TOKENS);
    }

    #[test]
    fn test_known_model_pricing() {
        let pricing = get_model_pricing("smartcode-opus-4-0");
        assert!(pricing.is_some());
        let p = pricing.unwrap();
        assert!((p.input_per_mtok - 15.0).abs() < f64::EPSILON);
        assert!((p.output_per_mtok - 75.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_unknown_model_pricing_none() {
        assert!(get_model_pricing("unknown-model-xyz").is_none());
    }

    #[test]
    fn test_gpt4o_mini_pricing() {
        let pricing = get_model_pricing("gpt-4o-mini").unwrap();
        assert!((pricing.input_per_mtok - 0.15).abs() < f64::EPSILON);
    }

    #[test]
    fn test_calculate_cost() {
        let pricing = get_model_pricing("smartcode-sonnet-4-6").unwrap();
        // 1M 输入 + 1M 输出 = $3 + $15 = $18 (不计缓存)
        let cost = calculate_cost(1_000_000, 1_000_000, 0, 0, &pricing);
        assert!((cost - 18.0).abs() < 0.01);
    }
}
