//! 容量唤醒机制
//!
//! 当远程会话的消费者有更多容量处理消息时，唤醒生产者继续发送。
//! 实现背压（backpressure）控制。
//!
//! 对标 CC: `bridge/capacityWake.ts`

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{Notify, Semaphore};

/// 容量配置
#[derive(Debug, Clone)]
pub struct CapacityConfig {
    /// 最大并发请求数
    pub max_concurrent: usize,
    /// 等待超时
    pub acquire_timeout: Duration,
    /// 低水位线（可用容量低于此值时减速）
    pub low_watermark: usize,
    /// 高水位线（可用容量高于此值时恢复全速）
    pub high_watermark: usize,
}

impl Default for CapacityConfig {
    fn default() -> Self {
        Self {
            max_concurrent: 10,
            acquire_timeout: Duration::from_secs(30),
            low_watermark: 2,
            high_watermark: 8,
        }
    }
}

/// 容量控制器
pub struct CapacityController {
    /// 信号量控制并发
    semaphore: Arc<Semaphore>,
    /// 唤醒通知
    wake_notify: Arc<Notify>,
    /// 配置
    config: CapacityConfig,
    /// 当前正在处理的数量
    in_flight: Arc<std::sync::atomic::AtomicUsize>,
}

impl CapacityController {
    pub fn new(config: CapacityConfig) -> Self {
        let max = config.max_concurrent;
        Self {
            semaphore: Arc::new(Semaphore::new(max)),
            wake_notify: Arc::new(Notify::new()),
            config,
            in_flight: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        }
    }

    /// 获取一个许可（阻塞直到有容量）
    pub async fn acquire(&self) -> Result<CapacityPermit, String> {
        let permit = tokio::time::timeout(
            self.config.acquire_timeout,
            self.semaphore.clone().acquire_owned(),
        )
        .await
        .map_err(|_| "Capacity acquire timed out".to_string())?
        .map_err(|_| "Semaphore closed".to_string())?;

        self.in_flight
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);

        Ok(CapacityPermit {
            _permit: permit,
            in_flight: self.in_flight.clone(),
            wake_notify: self.wake_notify.clone(),
        })
    }

    /// 尝试获取许可（非阻塞）
    pub fn try_acquire(&self) -> Option<CapacityPermit> {
        let permit = self.semaphore.clone().try_acquire_owned().ok()?;
        self.in_flight
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);

        Some(CapacityPermit {
            _permit: permit,
            in_flight: self.in_flight.clone(),
            wake_notify: self.wake_notify.clone(),
        })
    }

    /// 等待有容量可用
    pub async fn wait_for_capacity(&self) {
        if self.available_capacity() > 0 {
            return;
        }
        self.wake_notify.notified().await;
    }

    /// 当前可用容量
    pub fn available_capacity(&self) -> usize {
        self.semaphore.available_permits()
    }

    /// 当前正在处理的数量
    pub fn in_flight(&self) -> usize {
        self.in_flight.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// 是否处于低水位
    pub fn is_low(&self) -> bool {
        self.available_capacity() <= self.config.low_watermark
    }

    /// 是否处于高水位
    pub fn is_high(&self) -> bool {
        self.available_capacity() >= self.config.high_watermark
    }

    /// 获取状态
    pub fn status(&self) -> CapacityStatus {
        let available = self.available_capacity();
        CapacityStatus {
            max_concurrent: self.config.max_concurrent,
            available,
            in_flight: self.in_flight(),
            pressure: if available == 0 {
                BackpressureLevel::Full
            } else if self.is_low() {
                BackpressureLevel::High
            } else if self.is_high() {
                BackpressureLevel::Low
            } else {
                BackpressureLevel::Normal
            },
        }
    }
}

/// 容量许可
/// 持有期间占用一个容量槽位，Drop 时自动释放
pub struct CapacityPermit {
    _permit: tokio::sync::OwnedSemaphorePermit,
    in_flight: Arc<std::sync::atomic::AtomicUsize>,
    wake_notify: Arc<Notify>,
}

impl Drop for CapacityPermit {
    fn drop(&mut self) {
        self.in_flight
            .fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
        self.wake_notify.notify_waiters();
    }
}

/// 容量状态
#[derive(Debug, Clone)]
pub struct CapacityStatus {
    pub max_concurrent: usize,
    pub available: usize,
    pub in_flight: usize,
    pub pressure: BackpressureLevel,
}

/// 背压级别
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackpressureLevel {
    /// 无压力
    Low,
    /// 正常
    Normal,
    /// 高压力
    High,
    /// 满载
    Full,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_acquire_release() {
        let ctrl = CapacityController::new(CapacityConfig {
            max_concurrent: 2,
            ..Default::default()
        });

        assert_eq!(ctrl.available_capacity(), 2);

        let permit1 = ctrl.acquire().await.unwrap();
        assert_eq!(ctrl.available_capacity(), 1);
        assert_eq!(ctrl.in_flight(), 1);

        let permit2 = ctrl.acquire().await.unwrap();
        assert_eq!(ctrl.available_capacity(), 0);
        assert_eq!(ctrl.in_flight(), 2);

        drop(permit1);
        assert_eq!(ctrl.available_capacity(), 1);

        drop(permit2);
        assert_eq!(ctrl.available_capacity(), 2);
        assert_eq!(ctrl.in_flight(), 0);
    }

    #[tokio::test]
    async fn test_try_acquire() {
        let ctrl = CapacityController::new(CapacityConfig {
            max_concurrent: 1,
            ..Default::default()
        });

        let permit = ctrl.try_acquire();
        assert!(permit.is_some());

        let permit2 = ctrl.try_acquire();
        assert!(permit2.is_none());

        drop(permit);
        let permit3 = ctrl.try_acquire();
        assert!(permit3.is_some());
    }

    #[test]
    fn test_status() {
        let ctrl = CapacityController::new(CapacityConfig::default());
        let status = ctrl.status();
        assert_eq!(status.max_concurrent, 10);
        assert_eq!(status.available, 10);
        assert_eq!(status.in_flight, 0);
        assert_eq!(status.pressure, BackpressureLevel::Low);
    }
}
