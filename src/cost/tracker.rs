use std::collections::HashMap;
use serde::{Serialize, Deserialize};

/// Token 使用量（单次请求）
///
/// 记录一次 LLM 请求的输入、输出、缓存读取和缓存创建 token 数。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Usage {
    /// 输入 token 数
    pub input_tokens: u64,
    /// 输出 token 数
    pub output_tokens: u64,
    /// 缓存读取 token 数
    pub cache_read_tokens: u64,
    /// 缓存创建 token 数
    pub cache_creation_tokens: u64,
}

/// 按模型累计的使用量
///
/// 记录某个模型自会话开始以来的所有 token 使用和费用。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ModelCost {
    /// 累计输入 token 数
    pub input_tokens: u64,
    /// 累计输出 token 数
    pub output_tokens: u64,
    /// 累计缓存读取 token 数
    pub cache_read_tokens: u64,
    /// 累计缓存创建 token 数
    pub cache_creation_tokens: u64,
    /// 累计费用（USD）
    pub cost_usd: f64,
    /// 累计请求次数
    pub request_count: u64,
}

/// 模型定价（每百万 token 的 USD 价格）
struct ModelPricing {
    /// 输入 token 单价 ($/Mtok)
    input_per_mtok: f64,
    /// 输出 token 单价 ($/Mtok)
    output_per_mtok: f64,
}

impl ModelPricing {
    const fn new(input_per_mtok: f64, output_per_mtok: f64) -> Self {
        Self {
            input_per_mtok,
            output_per_mtok,
        }
    }

    /// 缓存读取单价 = 输入单价 * 10%
    fn cache_read_per_mtok(&self) -> f64 {
        self.input_per_mtok * 0.10
    }

    /// 缓存创建单价 = 输入单价 * 125%
    fn cache_creation_per_mtok(&self) -> f64 {
        self.input_per_mtok * 1.25
    }
}

/// 费用追踪器
///
/// 追踪所有模型的 token 使用量和 USD 费用。
/// 支持可选的预算上限，超出时可触发告警。
///
/// # 使用示例
///
/// ```rust
/// use smart_code::cost::tracker::{CostTracker, Usage};
///
/// let mut tracker = CostTracker::with_budget(5.0);
///
/// let usage = Usage {
///     input_tokens: 1000,
///     output_tokens: 500,
///     cache_read_tokens: 200,
///     cache_creation_tokens: 0,
/// };
///
/// let cost = tracker.add_usage("smartcode-sonnet-4-6", &usage);
/// println!("本次花费: ${:.4}", cost);
/// ```
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CostTracker {
    /// 按模型名累计的费用
    model_costs: HashMap<String, ModelCost>,
    /// 总费用（USD）
    total_cost_usd: f64,
    /// 预算上限（USD），None 表示无限制
    budget_usd: Option<f64>,
}

impl CostTracker {
    /// 创建一个无预算限制的费用追踪器
    pub fn new() -> Self {
        Self {
            model_costs: HashMap::new(),
            total_cost_usd: 0.0,
            budget_usd: None,
        }
    }

    /// 创建一个带预算上限的费用追踪器
    ///
    /// # 参数
    /// - `budget_usd`: 预算上限（USD）
    pub fn with_budget(budget_usd: f64) -> Self {
        Self {
            model_costs: HashMap::new(),
            total_cost_usd: 0.0,
            budget_usd: Some(budget_usd),
        }
    }

    /// 添加一次使用量，返回本次费用
    ///
    /// 计算本次请求的费用并累加到对应模型和总费用中。
    ///
    /// # 参数
    /// - `model`: 模型名称（如 "smartcode-sonnet-4-6"）
    /// - `usage`: 本次请求的 token 使用量
    ///
    /// # 返回
    /// 本次请求的费用（USD）
    pub fn add_usage(&mut self, model: &str, usage: &Usage) -> f64 {
        let cost = Self::calculate_cost(model, usage);

        let model_cost = self.model_costs
            .entry(model.to_string())
            .or_default();

        model_cost.input_tokens += usage.input_tokens;
        model_cost.output_tokens += usage.output_tokens;
        model_cost.cache_read_tokens += usage.cache_read_tokens;
        model_cost.cache_creation_tokens += usage.cache_creation_tokens;
        model_cost.cost_usd += cost;
        model_cost.request_count += 1;

        self.total_cost_usd += cost;

        cost
    }

    /// 根据模型名称获取定价
    ///
    /// 通过模型名称中的关键字匹配定价：
    /// - 包含 "opus" -> $15/$75 per Mtok
    /// - 包含 "sonnet" -> $3/$15 per Mtok
    /// - 包含 "haiku" -> $0.80/$4 per Mtok
    /// - 包含 "gpt-4o-mini" -> $0.15/$0.60 per Mtok
    /// - 包含 "gpt-4o" -> $2.50/$10 per Mtok
    /// - 未知模型 -> sonnet 级别默认定价 $3/$15
    fn get_pricing(model: &str) -> ModelPricing {
        let model_lower = model.to_lowercase();

        if model_lower.contains("opus") {
            ModelPricing::new(15.0, 75.0)
        } else if model_lower.contains("haiku") {
            ModelPricing::new(0.80, 4.0)
        } else if model_lower.contains("sonnet") {
            ModelPricing::new(3.0, 15.0)
        } else if model_lower.contains("gpt-4o-mini") {
            ModelPricing::new(0.15, 0.60)
        } else if model_lower.contains("gpt-4o") {
            ModelPricing::new(2.50, 10.0)
        } else {
            // 未知模型使用 sonnet 级别默认定价
            ModelPricing::new(3.0, 15.0)
        }
    }

    /// 计算单次使用的费用
    ///
    /// 根据模型定价计算费用，包括输入、输出、缓存读取和缓存创建。
    fn calculate_cost(model: &str, usage: &Usage) -> f64 {
        let pricing = Self::get_pricing(model);

        let input_cost = usage.input_tokens as f64 * pricing.input_per_mtok / 1_000_000.0;
        let output_cost = usage.output_tokens as f64 * pricing.output_per_mtok / 1_000_000.0;
        let cache_read_cost =
            usage.cache_read_tokens as f64 * pricing.cache_read_per_mtok() / 1_000_000.0;
        let cache_creation_cost =
            usage.cache_creation_tokens as f64 * pricing.cache_creation_per_mtok() / 1_000_000.0;

        input_cost + output_cost + cache_read_cost + cache_creation_cost
    }

    /// 获取总费用（USD）
    pub fn total_cost(&self) -> f64 {
        self.total_cost_usd
    }

    /// 是否超出预算
    ///
    /// 如果未设置预算，始终返回 `false`。
    pub fn is_over_budget(&self) -> bool {
        match self.budget_usd {
            Some(budget) => self.total_cost_usd > budget,
            None => false,
        }
    }

    /// 获取剩余预算
    ///
    /// 返回 `None` 表示无预算限制。
    /// 返回负数表示已超出预算。
    pub fn remaining_budget(&self) -> Option<f64> {
        self.budget_usd.map(|budget| budget - self.total_cost_usd)
    }

    /// 获取所有模型费用的引用
    pub fn model_costs(&self) -> &HashMap<String, ModelCost> {
        &self.model_costs
    }

    /// 获取特定模型费用
    ///
    /// 如果该模型没有使用记录，返回 `None`。
    pub fn get_model_cost(&self, model: &str) -> Option<&ModelCost> {
        self.model_costs.get(model)
    }

    /// 获取总请求次数（所有模型）
    pub fn total_requests(&self) -> u64 {
        self.model_costs.values().map(|c| c.request_count).sum()
    }

    /// 重置追踪器（清空所有费用和使用记录）
    pub fn reset(&mut self) {
        self.model_costs.clear();
        self.total_cost_usd = 0.0;
        // 注意：预算设置不会被重置
    }

    /// 设置预算上限
    ///
    /// 传入 `None` 表示取消预算限制。
    pub fn set_budget(&mut self, budget_usd: Option<f64>) {
        self.budget_usd = budget_usd;
    }

    /// 获取当前预算设置
    pub fn budget(&self) -> Option<f64> {
        self.budget_usd
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 创建一个测试用的 Usage
    fn test_usage() -> Usage {
        Usage {
            input_tokens: 1000,
            output_tokens: 500,
            cache_read_tokens: 200,
            cache_creation_tokens: 100,
        }
    }

    #[test]
    fn test_new_tracker_is_empty() {
        let tracker = CostTracker::new();
        assert_eq!(tracker.total_cost(), 0.0);
        assert_eq!(tracker.total_requests(), 0);
        assert!(tracker.model_costs().is_empty());
        assert!(!tracker.is_over_budget());
        assert!(tracker.remaining_budget().is_none());
    }

    #[test]
    fn test_with_budget() {
        let tracker = CostTracker::with_budget(10.0);
        assert_eq!(tracker.remaining_budget(), Some(10.0));
        assert!(!tracker.is_over_budget());
    }

    #[test]
    fn test_add_usage_sonnet() {
        let mut tracker = CostTracker::new();
        let usage = Usage {
            input_tokens: 1_000_000,
            output_tokens: 0,
            cache_read_tokens: 0,
            cache_creation_tokens: 0,
        };
        let cost = tracker.add_usage("smartcode-sonnet-4-6", &usage);
        // sonnet: $3/Mtok 输入
        assert!((cost - 3.0).abs() < 0.001);
        assert_eq!(tracker.total_requests(), 1);
    }

    #[test]
    fn test_add_usage_opus() {
        let mut tracker = CostTracker::new();
        let usage = Usage {
            input_tokens: 1_000_000,
            output_tokens: 1_000_000,
            cache_read_tokens: 0,
            cache_creation_tokens: 0,
        };
        let cost = tracker.add_usage("smartcode-opus-4-6", &usage);
        // opus: $15 输入 + $75 输出 = $90
        assert!((cost - 90.0).abs() < 0.001);
    }

    #[test]
    fn test_add_usage_haiku() {
        let mut tracker = CostTracker::new();
        let usage = Usage {
            input_tokens: 1_000_000,
            output_tokens: 1_000_000,
            cache_read_tokens: 0,
            cache_creation_tokens: 0,
        };
        let cost = tracker.add_usage("smartcode-haiku-4-5", &usage);
        // haiku: $0.80 输入 + $4 输出 = $4.80
        assert!((cost - 4.80).abs() < 0.001);
    }

    #[test]
    fn test_add_usage_gpt4o() {
        let mut tracker = CostTracker::new();
        let usage = Usage {
            input_tokens: 1_000_000,
            output_tokens: 1_000_000,
            cache_read_tokens: 0,
            cache_creation_tokens: 0,
        };
        let cost = tracker.add_usage("gpt-4o", &usage);
        // gpt-4o: $2.50 输入 + $10 输出 = $12.50
        assert!((cost - 12.50).abs() < 0.001);
    }

    #[test]
    fn test_add_usage_gpt4o_mini() {
        let mut tracker = CostTracker::new();
        let usage = Usage {
            input_tokens: 1_000_000,
            output_tokens: 1_000_000,
            cache_read_tokens: 0,
            cache_creation_tokens: 0,
        };
        let cost = tracker.add_usage("gpt-4o-mini", &usage);
        // gpt-4o-mini: $0.15 输入 + $0.60 输出 = $0.75
        assert!((cost - 0.75).abs() < 0.001);
    }

    #[test]
    fn test_unknown_model_uses_sonnet_defaults() {
        let mut tracker = CostTracker::new();
        let usage = Usage {
            input_tokens: 1_000_000,
            output_tokens: 0,
            cache_read_tokens: 0,
            cache_creation_tokens: 0,
        };
        let cost = tracker.add_usage("some-unknown-model", &usage);
        // 默认 sonnet: $3/Mtok 输入
        assert!((cost - 3.0).abs() < 0.001);
    }

    #[test]
    fn test_cache_pricing() {
        let mut tracker = CostTracker::new();
        let usage = Usage {
            input_tokens: 0,
            output_tokens: 0,
            cache_read_tokens: 1_000_000,
            cache_creation_tokens: 1_000_000,
        };
        let cost = tracker.add_usage("smartcode-sonnet-4-6", &usage);
        // sonnet 缓存读取: $3 * 10% = $0.30/Mtok
        // sonnet 缓存创建: $3 * 125% = $3.75/Mtok
        // 总计: $0.30 + $3.75 = $4.05
        assert!((cost - 4.05).abs() < 0.001);
    }

    #[test]
    fn test_multiple_usages_accumulate() {
        let mut tracker = CostTracker::new();
        let usage = test_usage();

        tracker.add_usage("smartcode-sonnet-4-6", &usage);
        tracker.add_usage("smartcode-sonnet-4-6", &usage);
        tracker.add_usage("smartcode-haiku-4-5", &usage);

        assert_eq!(tracker.total_requests(), 3);

        let sonnet_cost = tracker.get_model_cost("smartcode-sonnet-4-6").unwrap();
        assert_eq!(sonnet_cost.request_count, 2);
        assert_eq!(sonnet_cost.input_tokens, 2000);

        let haiku_cost = tracker.get_model_cost("smartcode-haiku-4-5").unwrap();
        assert_eq!(haiku_cost.request_count, 1);
    }

    #[test]
    fn test_budget_exceeded() {
        let mut tracker = CostTracker::with_budget(0.001);
        let usage = Usage {
            input_tokens: 1_000_000,
            output_tokens: 0,
            cache_read_tokens: 0,
            cache_creation_tokens: 0,
        };
        tracker.add_usage("smartcode-sonnet-4-6", &usage);
        assert!(tracker.is_over_budget());
        assert!(tracker.remaining_budget().unwrap() < 0.0);
    }

    #[test]
    fn test_no_budget_never_exceeded() {
        let mut tracker = CostTracker::new();
        let usage = Usage {
            input_tokens: 100_000_000,
            output_tokens: 100_000_000,
            cache_read_tokens: 0,
            cache_creation_tokens: 0,
        };
        tracker.add_usage("smartcode-opus-4-6", &usage);
        assert!(!tracker.is_over_budget());
        assert!(tracker.remaining_budget().is_none());
    }

    #[test]
    fn test_reset() {
        let mut tracker = CostTracker::with_budget(10.0);
        let usage = test_usage();
        tracker.add_usage("smartcode-sonnet-4-6", &usage);
        assert!(tracker.total_cost() > 0.0);

        tracker.reset();
        assert_eq!(tracker.total_cost(), 0.0);
        assert_eq!(tracker.total_requests(), 0);
        assert!(tracker.model_costs().is_empty());
        // 预算不应被重置
        assert_eq!(tracker.budget(), Some(10.0));
    }

    #[test]
    fn test_set_budget() {
        let mut tracker = CostTracker::new();
        assert!(tracker.budget().is_none());

        tracker.set_budget(Some(5.0));
        assert_eq!(tracker.budget(), Some(5.0));
        assert_eq!(tracker.remaining_budget(), Some(5.0));

        tracker.set_budget(None);
        assert!(tracker.budget().is_none());
        assert!(tracker.remaining_budget().is_none());
    }

    #[test]
    fn test_get_nonexistent_model() {
        let tracker = CostTracker::new();
        assert!(tracker.get_model_cost("nonexistent").is_none());
    }

    #[test]
    fn test_serialization_roundtrip() {
        let mut tracker = CostTracker::with_budget(10.0);
        let usage = test_usage();
        tracker.add_usage("smartcode-sonnet-4-6", &usage);

        let json = serde_json::to_string(&tracker).unwrap();
        let deserialized: CostTracker = serde_json::from_str(&json).unwrap();

        assert!((deserialized.total_cost() - tracker.total_cost()).abs() < 0.0001);
        assert_eq!(deserialized.total_requests(), tracker.total_requests());
        assert_eq!(deserialized.budget(), tracker.budget());
    }
}
