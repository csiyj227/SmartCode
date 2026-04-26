//! Swarm 后端环境检测
//!
//! 检测当前运行环境（tmux / iTerm2 / 进程内），选择合适的后端。
//!
//! 对标 CC: `utils/swarm/backends/detection.ts`

use std::sync::OnceLock;

use super::types::BackendType;

/// 启动时捕获的 TMUX 环境变量（Shell 可能后续覆盖）
static ORIGINAL_TMUX: OnceLock<Option<String>> = OnceLock::new();

/// 启动时捕获的 TMUX_PANE 环境变量
static ORIGINAL_TMUX_PANE: OnceLock<Option<String>> = OnceLock::new();

/// 初始化检测缓存（应在进程启动早期调用一次）
pub fn init_detection_cache() {
    ORIGINAL_TMUX.get_or_init(|| std::env::var("TMUX").ok());
    ORIGINAL_TMUX_PANE.get_or_init(|| std::env::var("TMUX_PANE").ok());
}

/// 是否在 tmux session 内运行
pub fn is_inside_tmux() -> bool {
    ORIGINAL_TMUX
        .get_or_init(|| std::env::var("TMUX").ok())
        .is_some()
}

/// 获取 leader 的 tmux pane ID（如 "%0"）
pub fn get_leader_pane_id() -> Option<&'static str> {
    ORIGINAL_TMUX_PANE
        .get_or_init(|| std::env::var("TMUX_PANE").ok())
        .as_deref()
}

/// 检查 tmux 是否可用（已安装且在 PATH 中）
pub fn is_tmux_available() -> bool {
    std::process::Command::new("tmux")
        .arg("-V")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// 异步版本
pub async fn is_tmux_available_async() -> bool {
    tokio::process::Command::new("tmux")
        .arg("-V")
        .output()
        .await
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// 是否在 iTerm2 中运行
pub fn is_in_iterm2() -> bool {
    std::env::var("TERM_PROGRAM")
        .map(|v| v == "iTerm.app")
        .unwrap_or(false)
        || std::env::var("ITERM_SESSION_ID").is_ok()
}

/// 检查 it2 CLI 是否可用
pub fn is_it2_cli_available() -> bool {
    std::process::Command::new("it2")
        .args(["session", "list"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// 后端检测结果
#[derive(Debug, Clone)]
pub struct BackendDetectionResult {
    /// 推荐使用的后端类型
    pub backend_type: BackendType,
    /// 是否在该后端的原生环境中运行
    pub is_native: bool,
    /// 是否需要 iTerm2 设置（检测到 iTerm2 但 it2 CLI 未安装）
    pub needs_it2_setup: bool,
}

/// 检测并选择最佳后端
///
/// 优先级：
/// 1. iTerm2（如果在 iTerm2 中且 it2 CLI 可用）
/// 2. tmux（如果在 tmux 中或 tmux 可用）
/// 3. in-process（兜底）
pub fn detect_backend() -> BackendDetectionResult {
    // 1. 检查 iTerm2
    if is_in_iterm2() {
        if is_it2_cli_available() {
            return BackendDetectionResult {
                backend_type: BackendType::Iterm2,
                is_native: true,
                needs_it2_setup: false,
            };
        } else {
            // iTerm2 环境但 it2 CLI 未安装
            // 检查是否有 tmux 可用作回退
            if is_tmux_available() {
                return BackendDetectionResult {
                    backend_type: BackendType::Tmux,
                    is_native: false,
                    needs_it2_setup: true,
                };
            }
            return BackendDetectionResult {
                backend_type: BackendType::InProcess,
                is_native: false,
                needs_it2_setup: true,
            };
        }
    }

    // 2. 检查 tmux
    if is_inside_tmux() {
        return BackendDetectionResult {
            backend_type: BackendType::Tmux,
            is_native: true,
            needs_it2_setup: false,
        };
    }

    if is_tmux_available() {
        return BackendDetectionResult {
            backend_type: BackendType::Tmux,
            is_native: false,
            needs_it2_setup: false,
        };
    }

    // 3. 兜底 in-process
    BackendDetectionResult {
        backend_type: BackendType::InProcess,
        is_native: true,
        needs_it2_setup: false,
    }
}

/// 检查后端类型是否是 pane 类型（tmux / iTerm2）
pub fn is_pane_backend(backend_type: BackendType) -> bool {
    matches!(backend_type, BackendType::Tmux | BackendType::Iterm2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_pane_backend() {
        assert!(is_pane_backend(BackendType::Tmux));
        assert!(is_pane_backend(BackendType::Iterm2));
        assert!(!is_pane_backend(BackendType::InProcess));
    }

    #[test]
    fn test_detect_backend_returns_something() {
        let result = detect_backend();
        // 至少应返回一个有效的后端类型
        let _ = result.backend_type;
    }
}
