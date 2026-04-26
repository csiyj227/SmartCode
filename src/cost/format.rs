//! 费用格式化工具
//!
//! 提供美元费用、token 数量和费用摘要的格式化函数。

use super::tracker::CostTracker;

/// 格式化美元费用
///
/// 根据费用大小选择合适的精度：
/// - 0 -> "$0.00"
/// - 极小值 -> "$0.0001"（保留4位小数）
/// - 正常值 -> "$1.23"（保留2位小数）
///
/// # 示例
/// ```
/// use smart_code::cost::format::format_cost;
/// assert_eq!(format_cost(0.0), "$0.00");
/// assert_eq!(format_cost(1.234), "$1.23");
/// assert_eq!(format_cost(0.00012), "$0.0001");
/// ```
pub fn format_cost(cost_usd: f64) -> String {
    if cost_usd == 0.0 {
        return "$0.00".to_string();
    }

    let abs_cost = cost_usd.abs();

    if abs_cost < 0.005 {
        // 极小值：保留 4 位小数
        format!("${:.4}", cost_usd)
    } else if abs_cost < 100.0 {
        // 正常值：保留 2 位小数
        format!("${:.2}", cost_usd)
    } else {
        // 较大值：保留 2 位小数
        format!("${:.2}", cost_usd)
    }
}

/// 格式化 token 数量（带 K/M 后缀）
///
/// - 0 -> "0"
/// - < 10,000 -> "1,234"（带千位分隔符）
/// - >= 10,000 -> "12.3K"
/// - >= 1,000,000 -> "1.2M"
///
/// # 示例
/// ```
/// use smart_code::cost::format::format_tokens;
/// assert_eq!(format_tokens(0), "0");
/// assert_eq!(format_tokens(1234), "1,234");
/// assert_eq!(format_tokens(12345), "12.3K");
/// assert_eq!(format_tokens(1234567), "1.2M");
/// ```
pub fn format_tokens(count: u64) -> String {
    if count == 0 {
        return "0".to_string();
    }

    if count >= 1_000_000 {
        let millions = count as f64 / 1_000_000.0;
        format!("{:.1}M", millions)
    } else if count >= 10_000 {
        let thousands = count as f64 / 1_000.0;
        format!("{:.1}K", thousands)
    } else {
        // 带千位分隔符
        format_with_commas(count)
    }
}

/// 为数字添加千位分隔符
fn format_with_commas(n: u64) -> String {
    let s = n.to_string();
    let len = s.len();
    if len <= 3 {
        return s;
    }

    let mut result = String::with_capacity(len + len / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            result.push(',');
        }
        result.push(ch);
    }
    result
}

/// 格式化费用摘要（多行）
///
/// 返回一个多行字符串，包含总费用和每个模型的明细。
///
/// # 输出格式
/// ```text
/// 总费用: $1.23 (3 次请求)
///  ├ smartcode-sonnet-4-6: $0.89 (2 次)
///  └ smartcode-haiku-4-5: $0.34 (1 次)
/// ```
pub fn format_cost_summary(tracker: &CostTracker) -> String {
    let total = format_cost(tracker.total_cost());
    let total_requests = tracker.total_requests();

    if total_requests == 0 {
        return format!("总费用: {} (0 次请求)", total);
    }

    let mut lines = vec![format!("总费用: {} ({} 次请求)", total, total_requests)];

    // 按费用从高到低排序
    let mut models: Vec<_> = tracker.model_costs().iter().collect();
    models.sort_by(|a, b| b.1.cost_usd.partial_cmp(&a.1.cost_usd).unwrap());

    let model_count = models.len();
    for (i, (model, cost)) in models.iter().enumerate() {
        let prefix = if i == model_count - 1 {
            " \u{2514}" // └
        } else {
            " \u{251c}" // ├
        };
        lines.push(format!(
            "{} {}: {} ({} 次)",
            prefix,
            model,
            format_cost(cost.cost_usd),
            cost.request_count,
        ));
    }

    lines.join("\n")
}

/// 格式化状态栏费用显示
///
/// 如果有预算限制，显示为 "$0.12 / $5.00"；
/// 否则只显示费用 "$0.12"。
pub fn format_status_cost(cost_usd: f64, budget: Option<f64>) -> String {
    match budget {
        Some(b) => format!("{} / {}", format_cost(cost_usd), format_cost(b)),
        None => format_cost(cost_usd),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cost::tracker::Usage;

    #[test]
    fn test_format_cost_zero() {
        assert_eq!(format_cost(0.0), "$0.00");
    }

    #[test]
    fn test_format_cost_tiny() {
        assert_eq!(format_cost(0.0001), "$0.0001");
        assert_eq!(format_cost(0.0042), "$0.0042");
    }

    #[test]
    fn test_format_cost_normal() {
        assert_eq!(format_cost(1.23), "$1.23");
        assert_eq!(format_cost(0.50), "$0.50");
        assert_eq!(format_cost(99.99), "$99.99");
    }

    #[test]
    fn test_format_cost_large() {
        assert_eq!(format_cost(123.45), "$123.45");
        assert_eq!(format_cost(1000.00), "$1000.00");
    }

    #[test]
    fn test_format_tokens_zero() {
        assert_eq!(format_tokens(0), "0");
    }

    #[test]
    fn test_format_tokens_small() {
        assert_eq!(format_tokens(1), "1");
        assert_eq!(format_tokens(999), "999");
        assert_eq!(format_tokens(1234), "1,234");
        assert_eq!(format_tokens(9999), "9,999");
    }

    #[test]
    fn test_format_tokens_thousands() {
        assert_eq!(format_tokens(10000), "10.0K");
        assert_eq!(format_tokens(12345), "12.3K");
        assert_eq!(format_tokens(999999), "1000.0K");
    }

    #[test]
    fn test_format_tokens_millions() {
        assert_eq!(format_tokens(1_000_000), "1.0M");
        assert_eq!(format_tokens(1_234_567), "1.2M");
        assert_eq!(format_tokens(10_000_000), "10.0M");
    }

    #[test]
    fn test_format_with_commas() {
        assert_eq!(format_with_commas(0), "0");
        assert_eq!(format_with_commas(123), "123");
        assert_eq!(format_with_commas(1234), "1,234");
        assert_eq!(format_with_commas(1234567), "1,234,567");
    }

    #[test]
    fn test_format_cost_summary_empty() {
        let tracker = CostTracker::new();
        let summary = format_cost_summary(&tracker);
        assert!(summary.contains("$0.00"));
        assert!(summary.contains("0 次请求"));
    }

    #[test]
    fn test_format_cost_summary_with_data() {
        let mut tracker = CostTracker::new();
        let usage = Usage {
            input_tokens: 1000,
            output_tokens: 500,
            cache_read_tokens: 0,
            cache_creation_tokens: 0,
        };
        tracker.add_usage("smartcode-sonnet-4-6", &usage);
        tracker.add_usage("smartcode-haiku-4-5", &usage);

        let summary = format_cost_summary(&tracker);
        assert!(summary.contains("2 次请求"));
        assert!(summary.contains("smartcode-sonnet-4-6"));
        assert!(summary.contains("smartcode-haiku-4-5"));
        assert!(summary.contains("\u{251c}") || summary.contains("\u{2514}"));
    }

    #[test]
    fn test_format_status_cost_no_budget() {
        assert_eq!(format_status_cost(0.12, None), "$0.12");
    }

    #[test]
    fn test_format_status_cost_with_budget() {
        let result = format_status_cost(0.12, Some(5.0));
        assert_eq!(result, "$0.12 / $5.00");
    }
}
