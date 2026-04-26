//! 消息批量刷新门控
//!
//! 控制消息何时批量发送，避免频繁网络请求。
//! 支持基于时间和数量的刷新策略。
//!
//! 对标 CC: `bridge/flushGate.ts`

use std::time::{Duration, Instant};

/// 刷新策略配置
#[derive(Debug, Clone)]
pub struct FlushConfig {
    /// 最大批量大小
    pub max_batch_size: usize,
    /// 最大等待时间
    pub max_wait: Duration,
    /// 最小等待时间（防止过于频繁）
    pub min_wait: Duration,
    /// 是否启用自适应
    pub adaptive: bool,
}

impl Default for FlushConfig {
    fn default() -> Self {
        Self {
            max_batch_size: 50,
            max_wait: Duration::from_millis(100),
            min_wait: Duration::from_millis(10),
            adaptive: true,
        }
    }
}

/// 刷新门控状态
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlushDecision {
    /// 立即刷新
    FlushNow,
    /// 等待更多消息
    Wait,
    /// 强制刷新（超时）
    ForceFlush,
}

/// 刷新门控器
pub struct FlushGate {
    config: FlushConfig,
    /// 当前批次中的消息数
    pending_count: usize,
    /// 批次开始时间
    batch_start: Option<Instant>,
    /// 最后一次刷新时间
    last_flush: Instant,
    /// 平均批次大小（用于自适应）
    avg_batch_size: f64,
    /// 刷新次数
    flush_count: u64,
}

impl FlushGate {
    pub fn new(config: FlushConfig) -> Self {
        Self {
            config,
            pending_count: 0,
            batch_start: None,
            last_flush: Instant::now(),
            avg_batch_size: 0.0,
            flush_count: 0,
        }
    }

    /// 通知有新消息
    pub fn on_message(&mut self) -> FlushDecision {
        self.pending_count += 1;
        if self.batch_start.is_none() {
            self.batch_start = Some(Instant::now());
        }

        // 达到最大批量大小
        if self.pending_count >= self.config.max_batch_size {
            return FlushDecision::FlushNow;
        }

        // 检查超时
        if let Some(start) = self.batch_start {
            if start.elapsed() >= self.config.max_wait {
                return FlushDecision::ForceFlush;
            }
        }

        FlushDecision::Wait
    }

    /// 检查是否应该刷新（基于时间）
    pub fn should_flush(&self) -> FlushDecision {
        if self.pending_count == 0 {
            return FlushDecision::Wait;
        }

        if self.pending_count >= self.config.max_batch_size {
            return FlushDecision::FlushNow;
        }

        if let Some(start) = self.batch_start {
            if start.elapsed() >= self.config.max_wait {
                return FlushDecision::ForceFlush;
            }
        }

        FlushDecision::Wait
    }

    /// 执行刷新后重置状态
    pub fn on_flush(&mut self) {
        // 更新自适应指标
        if self.config.adaptive && self.pending_count > 0 {
            let alpha = 0.3; // 指数移动平均系数
            self.avg_batch_size =
                self.avg_batch_size * (1.0 - alpha) + self.pending_count as f64 * alpha;
        }

        self.pending_count = 0;
        self.batch_start = None;
        self.last_flush = Instant::now();
        self.flush_count += 1;
    }

    /// 获取当前待处理数量
    pub fn pending_count(&self) -> usize {
        self.pending_count
    }

    /// 获取统计信息
    pub fn stats(&self) -> FlushStats {
        FlushStats {
            flush_count: self.flush_count,
            avg_batch_size: self.avg_batch_size,
            pending: self.pending_count,
            time_since_last_flush: self.last_flush.elapsed(),
        }
    }

    /// 获取建议的等待时间
    pub fn suggested_wait(&self) -> Duration {
        if self.pending_count == 0 {
            return self.config.max_wait;
        }

        let elapsed = self
            .batch_start
            .map(|s| s.elapsed())
            .unwrap_or(Duration::ZERO);

        if elapsed >= self.config.max_wait {
            return Duration::ZERO;
        }

        self.config.max_wait - elapsed
    }
}

/// 刷新统计
#[derive(Debug, Clone)]
pub struct FlushStats {
    pub flush_count: u64,
    pub avg_batch_size: f64,
    pub pending: usize,
    pub time_since_last_flush: Duration,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config() {
        let config = FlushConfig::default();
        assert_eq!(config.max_batch_size, 50);
        assert!(config.adaptive);
    }

    #[test]
    fn test_flush_on_max_batch() {
        let config = FlushConfig {
            max_batch_size: 3,
            ..Default::default()
        };
        let mut gate = FlushGate::new(config);

        assert_eq!(gate.on_message(), FlushDecision::Wait);
        assert_eq!(gate.on_message(), FlushDecision::Wait);
        assert_eq!(gate.on_message(), FlushDecision::FlushNow);
    }

    #[test]
    fn test_flush_resets() {
        let config = FlushConfig {
            max_batch_size: 2,
            ..Default::default()
        };
        let mut gate = FlushGate::new(config);

        gate.on_message();
        gate.on_message();
        gate.on_flush();

        assert_eq!(gate.pending_count(), 0);
        assert_eq!(gate.flush_count, 1);
    }

    #[test]
    fn test_should_flush_empty() {
        let gate = FlushGate::new(FlushConfig::default());
        assert_eq!(gate.should_flush(), FlushDecision::Wait);
    }

    #[test]
    fn test_stats() {
        let mut gate = FlushGate::new(FlushConfig::default());
        gate.on_message();
        gate.on_message();

        let stats = gate.stats();
        assert_eq!(stats.pending, 2);
        assert_eq!(stats.flush_count, 0);
    }
}
