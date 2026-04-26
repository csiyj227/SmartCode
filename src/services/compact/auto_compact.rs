//! 自动压缩状态管理
//!
//! 监控 token 使用量，在接近上下文窗口限制时自动触发压缩。

/// 自动压缩状态机
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompactState {
    /// 正常运行
    Normal,
    /// 接近限制，已发出警告
    Warning {
        token_count: usize,
        threshold: usize,
    },
    /// 需要立即压缩
    NeedsCompact,
    /// 已触发压缩，等待完成
    Compacting,
}

impl std::fmt::Display for CompactState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CompactState::Normal => write!(f, "Normal"),
            CompactState::Warning {
                token_count,
                threshold,
            } => write!(
                f,
                "Warning ({}/{} tokens)",
                token_count, threshold
            ),
            CompactState::NeedsCompact => write!(f, "NeedsCompact"),
            CompactState::Compacting => write!(f, "Compacting"),
        }
    }
}

/// 自动压缩管理器
///
/// 根据当前 token 使用量和上下文窗口大小，管理压缩状态转换。
pub struct AutoCompactManager {
    /// 当前状态
    state: CompactState,
    /// 上下文窗口大小（token）
    context_window: usize,
    /// 警告阈值比例（如 0.8 = 80%）
    warning_threshold: f64,
    /// 压缩阈值比例（如 0.95 = 95%）
    compact_threshold: f64,
}

impl AutoCompactManager {
    /// 创建新的自动压缩管理器
    ///
    /// # 参数
    /// - `context_window`: 上下文窗口大小（token 数）
    pub fn new(context_window: usize) -> Self {
        Self {
            state: CompactState::Normal,
            context_window,
            warning_threshold: 0.8,
            compact_threshold: 0.95,
        }
    }

    /// 自定义阈值
    pub fn with_thresholds(mut self, warning: f64, compact: f64) -> Self {
        assert!(
            warning < compact,
            "警告阈值必须小于压缩阈值"
        );
        assert!(
            compact <= 1.0,
            "压缩阈值不能超过 1.0"
        );
        self.warning_threshold = warning;
        self.compact_threshold = compact;
        self
    }

    /// 更新当前 token 数并返回新状态
    ///
    /// 状态转换规则：
    /// - Normal -> Warning: 超过警告阈值
    /// - Warning -> NeedsCompact: 超过压缩阈值
    /// - Normal/Warning -> Normal: 低于警告阈值
    /// - Compacting 状态不受 update 影响
    pub fn update(&mut self, current_tokens: usize) -> CompactState {
        // Compacting 状态下不自动转换
        if self.state == CompactState::Compacting {
            return self.state.clone();
        }

        let ratio = current_tokens as f64 / self.context_window as f64;

        self.state = if ratio >= self.compact_threshold {
            CompactState::NeedsCompact
        } else if ratio >= self.warning_threshold {
            let threshold = (self.context_window as f64 * self.warning_threshold) as usize;
            CompactState::Warning {
                token_count: current_tokens,
                threshold,
            }
        } else {
            CompactState::Normal
        };

        self.state.clone()
    }

    /// 获取当前状态
    pub fn state(&self) -> &CompactState {
        &self.state
    }

    /// 重置为正常状态
    pub fn reset(&mut self) {
        self.state = CompactState::Normal;
    }

    /// 设置为压缩中状态
    pub fn set_compacting(&mut self) {
        self.state = CompactState::Compacting;
    }

    /// 设置为正常状态（压缩完成后调用）
    pub fn set_normal(&mut self) {
        self.state = CompactState::Normal;
    }

    /// 获取上下文窗口大小
    pub fn context_window(&self) -> usize {
        self.context_window
    }

    /// 获取剩余可用 token 数
    pub fn remaining_tokens(&self, current: usize) -> usize {
        self.context_window.saturating_sub(current)
    }

    /// 获取使用率
    pub fn usage_ratio(&self, current: usize) -> f64 {
        current as f64 / self.context_window as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_manager() {
        let manager = AutoCompactManager::new(200000);
        assert_eq!(*manager.state(), CompactState::Normal);
        assert_eq!(manager.context_window(), 200000);
    }

    #[test]
    fn test_normal_state() {
        let mut manager = AutoCompactManager::new(100000);
        let state = manager.update(50000); // 50%
        assert_eq!(state, CompactState::Normal);
    }

    #[test]
    fn test_warning_state() {
        let mut manager = AutoCompactManager::new(100000);
        let state = manager.update(85000); // 85%
        match state {
            CompactState::Warning {
                token_count,
                threshold,
            } => {
                assert_eq!(token_count, 85000);
                assert_eq!(threshold, 80000);
            }
            _ => panic!("Expected Warning state, got {:?}", state),
        }
    }

    #[test]
    fn test_needs_compact_state() {
        let mut manager = AutoCompactManager::new(100000);
        let state = manager.update(96000); // 96%
        assert_eq!(state, CompactState::NeedsCompact);
    }

    #[test]
    fn test_compacting_state_not_changed_by_update() {
        let mut manager = AutoCompactManager::new(100000);
        manager.set_compacting();
        let state = manager.update(50000);
        assert_eq!(state, CompactState::Compacting);
    }

    #[test]
    fn test_reset() {
        let mut manager = AutoCompactManager::new(100000);
        manager.update(96000);
        assert_eq!(*manager.state(), CompactState::NeedsCompact);
        manager.reset();
        assert_eq!(*manager.state(), CompactState::Normal);
    }

    #[test]
    fn test_set_normal_after_compacting() {
        let mut manager = AutoCompactManager::new(100000);
        manager.set_compacting();
        assert_eq!(*manager.state(), CompactState::Compacting);
        manager.set_normal();
        assert_eq!(*manager.state(), CompactState::Normal);
    }

    #[test]
    fn test_custom_thresholds() {
        let mut manager = AutoCompactManager::new(100000)
            .with_thresholds(0.7, 0.9);
        let state = manager.update(75000); // 75% > 70%
        assert!(matches!(state, CompactState::Warning { .. }));
    }

    #[test]
    fn test_remaining_tokens() {
        let manager = AutoCompactManager::new(100000);
        assert_eq!(manager.remaining_tokens(80000), 20000);
        assert_eq!(manager.remaining_tokens(100000), 0);
        assert_eq!(manager.remaining_tokens(110000), 0);
    }

    #[test]
    fn test_usage_ratio() {
        let manager = AutoCompactManager::new(100000);
        assert!((manager.usage_ratio(50000) - 0.5).abs() < f64::EPSILON);
    }

    #[test]
    fn test_display() {
        assert_eq!(CompactState::Normal.to_string(), "Normal");
        assert_eq!(CompactState::NeedsCompact.to_string(), "NeedsCompact");
    }

    #[test]
    #[should_panic(expected = "警告阈值必须小于压缩阈值")]
    fn test_invalid_thresholds() {
        AutoCompactManager::new(100000).with_thresholds(0.95, 0.80);
    }
}
