//! 远程调试工具
//!
//! 提供远程会话的调试和诊断功能。
//!
//! 对标 CC: `bridge/debug.ts`

use std::collections::VecDeque;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// 调试日志级别
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum DebugLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

/// 调试日志条目
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DebugEntry {
    pub level: DebugLevel,
    pub message: String,
    pub timestamp: u64,
    pub module: Option<String>,
    pub metadata: Option<serde_json::Value>,
}

impl DebugEntry {
    pub fn new(level: DebugLevel, message: impl Into<String>) -> Self {
        Self {
            level,
            message: message.into(),
            timestamp: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64,
            module: None,
            metadata: None,
        }
    }

    pub fn with_module(mut self, module: impl Into<String>) -> Self {
        self.module = Some(module.into());
        self
    }

    pub fn with_metadata(mut self, metadata: serde_json::Value) -> Self {
        self.metadata = Some(metadata);
        self
    }
}

/// 延迟跟踪器
#[derive(Debug, Clone)]
pub struct LatencyTracker {
    samples: VecDeque<Duration>,
    max_samples: usize,
}

impl LatencyTracker {
    pub fn new(max_samples: usize) -> Self {
        Self {
            samples: VecDeque::new(),
            max_samples,
        }
    }

    /// 记录一次延迟
    pub fn record(&mut self, latency: Duration) {
        self.samples.push_back(latency);
        if self.samples.len() > self.max_samples {
            self.samples.pop_front();
        }
    }

    /// 平均延迟
    pub fn avg(&self) -> Duration {
        if self.samples.is_empty() {
            return Duration::ZERO;
        }
        let total: Duration = self.samples.iter().sum();
        total / self.samples.len() as u32
    }

    /// P50 延迟
    pub fn p50(&self) -> Duration {
        self.percentile(50)
    }

    /// P95 延迟
    pub fn p95(&self) -> Duration {
        self.percentile(95)
    }

    /// P99 延迟
    pub fn p99(&self) -> Duration {
        self.percentile(99)
    }

    fn percentile(&self, p: usize) -> Duration {
        if self.samples.is_empty() {
            return Duration::ZERO;
        }
        let mut sorted: Vec<Duration> = self.samples.iter().cloned().collect();
        sorted.sort();
        let idx = ((p as f64 / 100.0) * sorted.len() as f64) as usize;
        sorted[idx.min(sorted.len() - 1)]
    }

    /// 样本数
    pub fn count(&self) -> usize {
        self.samples.len()
    }
}

/// Bridge 调试器
pub struct BridgeDebugger {
    /// 日志缓冲
    log_buffer: VecDeque<DebugEntry>,
    max_log_entries: usize,
    /// 延迟跟踪
    pub request_latency: LatencyTracker,
    pub message_latency: LatencyTracker,
    /// 统计
    messages_sent: u64,
    messages_received: u64,
    errors: u64,
    /// 启动时间
    started_at: Instant,
    /// 最小日志级别
    min_level: DebugLevel,
}

impl BridgeDebugger {
    pub fn new() -> Self {
        Self {
            log_buffer: VecDeque::new(),
            max_log_entries: 1000,
            request_latency: LatencyTracker::new(100),
            message_latency: LatencyTracker::new(100),
            messages_sent: 0,
            messages_received: 0,
            errors: 0,
            started_at: Instant::now(),
            min_level: DebugLevel::Info,
        }
    }

    pub fn with_min_level(mut self, level: DebugLevel) -> Self {
        self.min_level = level;
        self
    }

    /// 记录日志
    pub fn log(&mut self, entry: DebugEntry) {
        if entry.level < self.min_level {
            return;
        }
        self.log_buffer.push_back(entry);
        if self.log_buffer.len() > self.max_log_entries {
            self.log_buffer.pop_front();
        }
    }

    /// 快捷日志方法
    pub fn info(&mut self, message: impl Into<String>) {
        self.log(DebugEntry::new(DebugLevel::Info, message));
    }

    pub fn warn(&mut self, message: impl Into<String>) {
        self.log(DebugEntry::new(DebugLevel::Warn, message));
    }

    pub fn error(&mut self, message: impl Into<String>) {
        self.log(DebugEntry::new(DebugLevel::Error, message));
        self.errors += 1;
    }

    /// 记录消息发送
    pub fn on_message_sent(&mut self) {
        self.messages_sent += 1;
    }

    /// 记录消息接收
    pub fn on_message_received(&mut self) {
        self.messages_received += 1;
    }

    /// 获取最近的日志
    pub fn recent_logs(&self, limit: usize) -> Vec<&DebugEntry> {
        self.log_buffer.iter().rev().take(limit).collect()
    }

    /// 获取按级别过滤的日志
    pub fn logs_by_level(&self, level: DebugLevel) -> Vec<&DebugEntry> {
        self.log_buffer.iter().filter(|e| e.level >= level).collect()
    }

    /// 获取诊断摘要
    pub fn summary(&self) -> DebugSummary {
        DebugSummary {
            uptime: self.started_at.elapsed(),
            messages_sent: self.messages_sent,
            messages_received: self.messages_received,
            errors: self.errors,
            avg_request_latency: self.request_latency.avg(),
            p95_request_latency: self.request_latency.p95(),
            log_entries: self.log_buffer.len(),
        }
    }

    /// 清除日志
    pub fn clear_logs(&mut self) {
        self.log_buffer.clear();
    }
}

/// 调试摘要
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DebugSummary {
    #[serde(with = "duration_serde")]
    pub uptime: Duration,
    pub messages_sent: u64,
    pub messages_received: u64,
    pub errors: u64,
    #[serde(with = "duration_serde")]
    pub avg_request_latency: Duration,
    #[serde(with = "duration_serde")]
    pub p95_request_latency: Duration,
    pub log_entries: usize,
}

mod duration_serde {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::time::Duration;

    pub fn serialize<S: Serializer>(d: &Duration, s: S) -> Result<S::Ok, S::Error> {
        d.as_millis().serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Duration, D::Error> {
        let ms = u64::deserialize(d)?;
        Ok(Duration::from_millis(ms))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_debug_entry() {
        let entry = DebugEntry::new(DebugLevel::Info, "test message")
            .with_module("bridge");
        assert_eq!(entry.level, DebugLevel::Info);
        assert_eq!(entry.module, Some("bridge".to_string()));
    }

    #[test]
    fn test_latency_tracker() {
        let mut tracker = LatencyTracker::new(10);
        tracker.record(Duration::from_millis(10));
        tracker.record(Duration::from_millis(20));
        tracker.record(Duration::from_millis(30));

        assert_eq!(tracker.count(), 3);
        assert_eq!(tracker.avg(), Duration::from_millis(20));
    }

    #[test]
    fn test_bridge_debugger() {
        let mut dbg = BridgeDebugger::new();
        dbg.info("connected");
        dbg.warn("slow response");
        dbg.error("connection lost");

        assert_eq!(dbg.recent_logs(10).len(), 3);
        assert_eq!(dbg.errors, 1);
        assert_eq!(dbg.messages_sent, 0);
    }

    #[test]
    fn test_min_level_filter() {
        let mut dbg = BridgeDebugger::new().with_min_level(DebugLevel::Warn);
        dbg.info("should be filtered");
        dbg.warn("should appear");

        assert_eq!(dbg.recent_logs(10).len(), 1);
    }

    #[test]
    fn test_debug_summary() {
        let dbg = BridgeDebugger::new();
        let summary = dbg.summary();
        assert_eq!(summary.messages_sent, 0);
        assert_eq!(summary.errors, 0);
    }
}
