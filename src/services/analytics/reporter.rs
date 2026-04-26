//! 后台事件上报器
//!
//! 将分析事件异步批量上报到远程服务。
//!
//! 对标 CC: `services/analytics/reporter.ts`

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use super::events::AnalyticsEvent;

/// 上报配置
#[derive(Debug, Clone)]
pub struct ReporterConfig {
    /// 上报端点 URL
    pub endpoint: String,
    /// 批次大小
    pub batch_size: usize,
    /// 最大等待时间
    pub flush_interval: Duration,
    /// 重试次数
    pub max_retries: u32,
    /// 是否启用
    pub enabled: bool,
}

impl Default for ReporterConfig {
    fn default() -> Self {
        Self {
            endpoint: String::new(),
            batch_size: 50,
            flush_interval: Duration::from_secs(60),
            max_retries: 3,
            enabled: false,
        }
    }
}

/// 上报状态
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReporterStatus {
    Idle,
    Sending,
    Error,
    Disabled,
}

/// 分析事件上报器
pub struct AnalyticsReporter {
    config: ReporterConfig,
    /// 待发送队列
    queue: VecDeque<AnalyticsEvent>,
    /// 上次刷新时间
    last_flush: Instant,
    /// 状态
    status: ReporterStatus,
    /// 已发送计数
    sent_count: u64,
    /// 丢弃计数
    dropped_count: u64,
}

impl AnalyticsReporter {
    pub fn new(config: ReporterConfig) -> Self {
        let status = if config.enabled {
            ReporterStatus::Idle
        } else {
            ReporterStatus::Disabled
        };
        Self {
            config,
            queue: VecDeque::new(),
            last_flush: Instant::now(),
            status,
            sent_count: 0,
            dropped_count: 0,
        }
    }

    /// 入队事件
    pub fn enqueue(&mut self, event: AnalyticsEvent) {
        if self.status == ReporterStatus::Disabled {
            return;
        }
        // 最多保留 1000 条
        if self.queue.len() >= 1000 {
            self.queue.pop_front();
            self.dropped_count += 1;
        }
        self.queue.push_back(event);
    }

    /// 检查是否应该刷新
    pub fn should_flush(&self) -> bool {
        if self.status == ReporterStatus::Disabled || self.queue.is_empty() {
            return false;
        }
        self.queue.len() >= self.config.batch_size
            || self.last_flush.elapsed() >= self.config.flush_interval
    }

    /// 取出一批待发送事件
    pub fn drain_batch(&mut self) -> Vec<AnalyticsEvent> {
        let count = self.queue.len().min(self.config.batch_size);
        let batch: Vec<_> = self.queue.drain(..count).collect();
        if !batch.is_empty() {
            self.last_flush = Instant::now();
            self.sent_count += batch.len() as u64;
        }
        batch
    }

    /// 发送失败时回退事件到队列头部
    pub fn retry_batch(&mut self, batch: Vec<AnalyticsEvent>) {
        for event in batch.into_iter().rev() {
            self.queue.push_front(event);
        }
        self.status = ReporterStatus::Error;
    }

    /// 获取状态
    pub fn status(&self) -> ReporterStatus {
        self.status
    }

    /// 获取统计
    pub fn stats(&self) -> ReporterStats {
        ReporterStats {
            queued: self.queue.len(),
            sent: self.sent_count,
            dropped: self.dropped_count,
            status: self.status,
        }
    }
}

/// 上报统计
#[derive(Debug, Clone)]
pub struct ReporterStats {
    pub queued: usize,
    pub sent: u64,
    pub dropped: u64,
    pub status: ReporterStatus,
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::events::AnalyticsEvent;

    fn make_event(_name: &str) -> AnalyticsEvent {
        AnalyticsEvent {
            event_type: super::super::events::EventType::SessionStart,
            timestamp: "2026-01-01T00:00:00Z".to_string(),
            session_id: "test-session".to_string(),
            data: serde_json::json!({}),
        }
    }

    #[test]
    fn test_disabled_reporter() {
        let mut reporter = AnalyticsReporter::new(ReporterConfig::default());
        reporter.enqueue(make_event("test"));
        assert_eq!(reporter.stats().queued, 0);
    }

    #[test]
    fn test_enqueue_and_drain() {
        let mut reporter = AnalyticsReporter::new(ReporterConfig {
            enabled: true,
            batch_size: 2,
            ..Default::default()
        });
        reporter.enqueue(make_event("e1"));
        reporter.enqueue(make_event("e2"));
        reporter.enqueue(make_event("e3"));

        assert_eq!(reporter.stats().queued, 3);
        assert!(reporter.should_flush());

        let batch = reporter.drain_batch();
        assert_eq!(batch.len(), 2);
        assert_eq!(reporter.stats().queued, 1);
        assert_eq!(reporter.stats().sent, 2);
    }

    #[test]
    fn test_retry_batch() {
        let mut reporter = AnalyticsReporter::new(ReporterConfig {
            enabled: true,
            batch_size: 10,
            ..Default::default()
        });
        reporter.enqueue(make_event("e1"));
        let batch = reporter.drain_batch();
        assert_eq!(reporter.stats().queued, 0);

        reporter.retry_batch(batch);
        assert_eq!(reporter.stats().queued, 1);
        assert_eq!(reporter.status(), ReporterStatus::Error);
    }

    #[test]
    fn test_overflow_drops() {
        let mut reporter = AnalyticsReporter::new(ReporterConfig {
            enabled: true,
            ..Default::default()
        });
        for i in 0..1005 {
            reporter.enqueue(make_event(&format!("e{}", i)));
        }
        assert_eq!(reporter.stats().queued, 1000);
        assert_eq!(reporter.stats().dropped, 5);
    }
}
