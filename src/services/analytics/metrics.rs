//! 会话指标追踪
//!
//! 收集和汇总会话级别的统计数据。

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// 会话指标
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SessionMetrics {
    /// 会话开始时间 (ISO 8601)
    pub start_time: Option<String>,
    /// 会话持续时间（秒）
    pub duration_secs: u64,
    /// 消息计数
    pub message_count: usize,
    /// 工具调用总次数
    pub tool_use_count: usize,
    /// 各工具使用次数
    pub tool_breakdown: HashMap<String, usize>,
    /// 总输入 token 数
    pub total_input_tokens: u64,
    /// 总输出 token 数
    pub total_output_tokens: u64,
    /// 总费用（美元）
    pub total_cost_usd: f64,
    /// 错误次数
    pub errors_count: usize,
    /// 压缩次数
    pub compacts_count: usize,
}

impl SessionMetrics {
    /// 创建新的会话指标
    pub fn new() -> Self {
        Self {
            start_time: Some(chrono::Utc::now().to_rfc3339()),
            ..Default::default()
        }
    }

    /// 记录工具使用
    pub fn record_tool_use(&mut self, tool_name: &str) {
        self.tool_use_count += 1;
        *self
            .tool_breakdown
            .entry(tool_name.to_string())
            .or_insert(0) += 1;
    }

    /// 记录消息
    pub fn record_message(&mut self) {
        self.message_count += 1;
    }

    /// 记录错误
    pub fn record_error(&mut self) {
        self.errors_count += 1;
    }

    /// 记录压缩
    pub fn record_compact(&mut self) {
        self.compacts_count += 1;
    }

    /// 更新 token 使用量和费用
    pub fn update_tokens(&mut self, input: u64, output: u64, cost: f64) {
        self.total_input_tokens += input;
        self.total_output_tokens += output;
        self.total_cost_usd += cost;
    }

    /// 总 token 数
    pub fn total_tokens(&self) -> u64 {
        self.total_input_tokens + self.total_output_tokens
    }

    /// 最常用的工具
    pub fn most_used_tool(&self) -> Option<(&str, usize)> {
        self.tool_breakdown
            .iter()
            .max_by_key(|(_, count)| *count)
            .map(|(name, count)| (name.as_str(), *count))
    }

    /// 格式化摘要文本
    pub fn format_summary(&self) -> String {
        let mut summary = String::new();

        summary.push_str("=== Session Summary ===\n");

        if let Some(ref start) = self.start_time {
            summary.push_str(&format!("Started: {}\n", start));
        }

        summary.push_str(&format!("Duration: {}s\n", self.duration_secs));
        summary.push_str(&format!("Messages: {}\n", self.message_count));
        summary.push_str(&format!("Tool calls: {}\n", self.tool_use_count));

        if !self.tool_breakdown.is_empty() {
            summary.push_str("Tool breakdown:\n");
            let mut sorted: Vec<_> = self.tool_breakdown.iter().collect();
            sorted.sort_by(|a, b| b.1.cmp(a.1));
            for (name, count) in sorted {
                summary.push_str(&format!("  {}: {}\n", name, count));
            }
        }

        summary.push_str(&format!(
            "Tokens: {} input + {} output = {} total\n",
            self.total_input_tokens,
            self.total_output_tokens,
            self.total_tokens()
        ));
        summary.push_str(&format!("Cost: ${:.4}\n", self.total_cost_usd));
        summary.push_str(&format!("Errors: {}\n", self.errors_count));
        summary.push_str(&format!("Compacts: {}\n", self.compacts_count));

        summary
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_metrics() {
        let metrics = SessionMetrics::new();
        assert!(metrics.start_time.is_some());
        assert_eq!(metrics.message_count, 0);
        assert_eq!(metrics.tool_use_count, 0);
    }

    #[test]
    fn test_record_tool_use() {
        let mut metrics = SessionMetrics::new();
        metrics.record_tool_use("bash");
        metrics.record_tool_use("read");
        metrics.record_tool_use("bash");
        assert_eq!(metrics.tool_use_count, 3);
        assert_eq!(metrics.tool_breakdown["bash"], 2);
        assert_eq!(metrics.tool_breakdown["read"], 1);
    }

    #[test]
    fn test_record_message() {
        let mut metrics = SessionMetrics::new();
        metrics.record_message();
        metrics.record_message();
        assert_eq!(metrics.message_count, 2);
    }

    #[test]
    fn test_update_tokens() {
        let mut metrics = SessionMetrics::new();
        metrics.update_tokens(1000, 500, 0.01);
        metrics.update_tokens(2000, 1000, 0.02);
        assert_eq!(metrics.total_input_tokens, 3000);
        assert_eq!(metrics.total_output_tokens, 1500);
        assert_eq!(metrics.total_tokens(), 4500);
        assert!((metrics.total_cost_usd - 0.03).abs() < 0.001);
    }

    #[test]
    fn test_most_used_tool() {
        let mut metrics = SessionMetrics::new();
        metrics.record_tool_use("bash");
        metrics.record_tool_use("read");
        metrics.record_tool_use("bash");
        metrics.record_tool_use("bash");
        let (name, count) = metrics.most_used_tool().unwrap();
        assert_eq!(name, "bash");
        assert_eq!(count, 3);
    }

    #[test]
    fn test_most_used_tool_empty() {
        let metrics = SessionMetrics::new();
        assert!(metrics.most_used_tool().is_none());
    }

    #[test]
    fn test_format_summary() {
        let mut metrics = SessionMetrics::new();
        metrics.duration_secs = 120;
        metrics.record_message();
        metrics.record_tool_use("bash");
        metrics.update_tokens(1000, 500, 0.015);
        let summary = metrics.format_summary();
        assert!(summary.contains("Session Summary"));
        assert!(summary.contains("Duration: 120s"));
        assert!(summary.contains("Messages: 1"));
        assert!(summary.contains("bash: 1"));
        assert!(summary.contains("$0.0150"));
    }

    #[test]
    fn test_record_error_and_compact() {
        let mut metrics = SessionMetrics::new();
        metrics.record_error();
        metrics.record_error();
        metrics.record_compact();
        assert_eq!(metrics.errors_count, 2);
        assert_eq!(metrics.compacts_count, 1);
    }

    #[test]
    fn test_serialization() {
        let mut metrics = SessionMetrics::new();
        metrics.record_tool_use("read");
        metrics.update_tokens(100, 50, 0.001);
        let json = serde_json::to_string(&metrics).unwrap();
        let deserialized: SessionMetrics = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized.tool_use_count, 1);
        assert_eq!(deserialized.total_input_tokens, 100);
    }
}
