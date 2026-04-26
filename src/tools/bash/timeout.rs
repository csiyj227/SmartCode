//! 命令超时处理
//!
//! SIGTERM -> SIGKILL 升级处理。

use std::time::Duration;
use tokio::process::Child;

/// 超时策略
#[derive(Debug, Clone)]
pub struct TimeoutPolicy {
    /// 初始超时
    pub timeout: Duration,
    /// SIGTERM 后等待 SIGKILL 的时间
    pub grace_period: Duration,
    /// 默认超时
    pub default_timeout: Duration,
    /// 最大超时
    pub max_timeout: Duration,
}

impl Default for TimeoutPolicy {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(120),
            grace_period: Duration::from_secs(5),
            default_timeout: Duration::from_secs(120),
            max_timeout: Duration::from_secs(600),
        }
    }
}

impl TimeoutPolicy {
    /// 从毫秒创建
    pub fn from_ms(timeout_ms: u64) -> Self {
        let timeout = Duration::from_millis(timeout_ms.min(600_000));
        Self {
            timeout,
            ..Default::default()
        }
    }

    /// 使用自定义 grace period 创建
    pub fn with_grace(timeout_ms: u64, grace_ms: u64) -> Self {
        Self {
            timeout: Duration::from_millis(timeout_ms.min(600_000)),
            grace_period: Duration::from_millis(grace_ms.min(30_000)),
            ..Default::default()
        }
    }

    /// 验证超时值（毫秒），返回 clamp 后的值
    pub fn validate_timeout_ms(timeout_ms: u64) -> u64 {
        timeout_ms.clamp(100, 600_000)
    }

    /// 是否超过最大允许超时
    pub fn exceeds_max(&self) -> bool {
        self.timeout > self.max_timeout
    }

    /// 获取总超时（包含 grace period）
    pub fn total_timeout(&self) -> Duration {
        self.timeout + self.grace_period
    }
}

/// 超时执行结果
#[derive(Debug)]
pub enum TimeoutResult<T> {
    /// 正常完成
    Completed(T),
    /// 超时（SIGTERM 生效）
    TimedOut,
    /// 超时（需要 SIGKILL）
    ForceKilled,
}

impl<T> TimeoutResult<T> {
    /// 是否正常完成
    pub fn is_completed(&self) -> bool {
        matches!(self, TimeoutResult::Completed(_))
    }

    /// 是否超时
    pub fn is_timed_out(&self) -> bool {
        matches!(self, TimeoutResult::TimedOut | TimeoutResult::ForceKilled)
    }

    /// 提取完成结果
    pub fn into_completed(self) -> Option<T> {
        match self {
            TimeoutResult::Completed(v) => Some(v),
            _ => None,
        }
    }
}

/// 带超时执行 Future
pub async fn with_timeout<F, T>(timeout: Duration, grace: Duration, future: F) -> TimeoutResult<T>
where
    F: std::future::Future<Output = T>,
{
    match tokio::time::timeout(timeout, future).await {
        Ok(result) => TimeoutResult::Completed(result),
        Err(_) => {
            tracing::warn!("命令超时 ({:?})，等待优雅退出...", timeout);
            // 在实际实现中，这里会发送 SIGTERM 并等待
            tokio::time::sleep(grace).await;
            TimeoutResult::TimedOut
        }
    }
}

/// 终止进程（SIGTERM -> SIGKILL 升级）
///
/// 在 Unix 系统上先发送 SIGTERM，等待 grace_period 后发送 SIGKILL。
/// 返回 true 表示进程在 SIGTERM 后自行退出，false 表示需要 SIGKILL。
#[cfg(unix)]
pub async fn graceful_kill(child: &mut Child, grace_period: Duration) -> bool {
    if let Some(pid) = child.id() {
        // 发送 SIGTERM（使用 kill 命令，避免依赖 libc/nix crate）
        let _ = std::process::Command::new("kill")
            .args(["-s", "TERM", &pid.to_string()])
            .output();

        // 等待 grace period
        match tokio::time::timeout(grace_period, child.wait()).await {
            Ok(Ok(_status)) => {
                tracing::debug!("进程 {} 在 SIGTERM 后退出", pid);
                return true; // 进程已退出
            }
            Ok(Err(e)) => {
                tracing::warn!("等待进程 {} 时出错: {}", pid, e);
            }
            Err(_) => {
                tracing::warn!(
                    "进程 {} 在 {:?} 后未退出，发送 SIGKILL",
                    pid,
                    grace_period
                );
            }
        }

        // 发送 SIGKILL
        let _ = child.kill().await;
        return false;
    }

    // 无 PID 时直接 kill
    let _ = child.kill().await;
    false
}

/// 终止进程（非 Unix 平台直接 kill）
#[cfg(not(unix))]
pub async fn graceful_kill(child: &mut Child, _grace_period: Duration) -> bool {
    let _ = child.kill().await;
    false
}

/// 判断命令是否可能是长时间运行
pub fn is_likely_long_running(command: &str) -> bool {
    let patterns = [
        "sleep",
        "watch",
        "tail -f",
        "top",
        "htop",
        "npm start",
        "npm run dev",
        "npm run serve",
        "yarn dev",
        "yarn start",
        "pnpm dev",
        "cargo run",
        "python -m http",
        "python manage.py runserver",
        "docker compose up",
        "docker-compose up",
        "serve",
        "nodemon",
        "ts-node-dev",
        "next dev",
        "vite",
    ];

    let lower = command.to_lowercase();
    patterns.iter().any(|p| lower.contains(p))
}

/// 获取建议超时（基于命令特征）
pub fn suggested_timeout(command: &str) -> Duration {
    if is_likely_long_running(command) {
        Duration::from_secs(600) // 10 分钟
    } else if command.contains("build")
        || command.contains("compile")
        || command.contains("install")
    {
        Duration::from_secs(300) // 5 分钟
    } else if command.contains("test") {
        Duration::from_secs(180) // 3 分钟
    } else {
        Duration::from_secs(120) // 2 分钟默认值
    }
}

/// 获取建议超时（毫秒）
pub fn suggested_timeout_ms(command: &str) -> u64 {
    suggested_timeout(command).as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_timeout_policy_default() {
        let p = TimeoutPolicy::default();
        assert_eq!(p.timeout, Duration::from_secs(120));
        assert_eq!(p.grace_period, Duration::from_secs(5));
        assert_eq!(p.default_timeout, Duration::from_secs(120));
        assert_eq!(p.max_timeout, Duration::from_secs(600));
    }

    #[test]
    fn test_timeout_policy_from_ms() {
        let p = TimeoutPolicy::from_ms(5000);
        assert_eq!(p.timeout, Duration::from_millis(5000));
    }

    #[test]
    fn test_timeout_policy_clamp_max() {
        let p = TimeoutPolicy::from_ms(1_000_000);
        assert_eq!(p.timeout, Duration::from_millis(600_000));
    }

    #[test]
    fn test_timeout_policy_with_grace() {
        let p = TimeoutPolicy::with_grace(10_000, 2_000);
        assert_eq!(p.timeout, Duration::from_millis(10_000));
        assert_eq!(p.grace_period, Duration::from_millis(2_000));
    }

    #[test]
    fn test_validate_timeout_ms() {
        assert_eq!(TimeoutPolicy::validate_timeout_ms(50), 100);
        assert_eq!(TimeoutPolicy::validate_timeout_ms(5000), 5000);
        assert_eq!(TimeoutPolicy::validate_timeout_ms(999_999), 600_000);
    }

    #[test]
    fn test_exceeds_max() {
        let p = TimeoutPolicy::from_ms(700_000); // 会被 clamp 到 600_000
        assert!(!p.exceeds_max());

        let mut p2 = TimeoutPolicy::default();
        p2.timeout = Duration::from_secs(700);
        assert!(p2.exceeds_max());
    }

    #[test]
    fn test_total_timeout() {
        let p = TimeoutPolicy::default();
        assert_eq!(p.total_timeout(), Duration::from_secs(125));
    }

    #[test]
    fn test_is_long_running() {
        assert!(is_likely_long_running("sleep 10"));
        assert!(is_likely_long_running("npm start"));
        assert!(is_likely_long_running("tail -f /var/log/syslog"));
        assert!(is_likely_long_running("yarn dev"));
        assert!(is_likely_long_running("next dev"));
        assert!(!is_likely_long_running("echo hello"));
        assert!(!is_likely_long_running("ls -la"));
        assert!(!is_likely_long_running("cat file.txt"));
    }

    #[test]
    fn test_suggested_timeout() {
        assert_eq!(suggested_timeout("npm start"), Duration::from_secs(600));
        assert_eq!(suggested_timeout("cargo build"), Duration::from_secs(300));
        assert_eq!(suggested_timeout("npm install"), Duration::from_secs(300));
        assert_eq!(suggested_timeout("cargo test"), Duration::from_secs(180));
        assert_eq!(suggested_timeout("echo hello"), Duration::from_secs(120));
    }

    #[test]
    fn test_suggested_timeout_ms() {
        assert_eq!(suggested_timeout_ms("npm start"), 600_000);
        assert_eq!(suggested_timeout_ms("echo hello"), 120_000);
    }

    #[tokio::test]
    async fn test_with_timeout_completes() {
        let result = with_timeout(
            Duration::from_secs(5),
            Duration::from_millis(100),
            async { 42 },
        )
        .await;
        match result {
            TimeoutResult::Completed(v) => assert_eq!(v, 42),
            _ => panic!("Expected Completed"),
        }
    }

    #[tokio::test]
    async fn test_with_timeout_times_out() {
        let result = with_timeout(
            Duration::from_millis(10),
            Duration::from_millis(10),
            async {
                tokio::time::sleep(Duration::from_secs(10)).await;
                42
            },
        )
        .await;
        assert!(matches!(result, TimeoutResult::TimedOut));
    }

    #[test]
    fn test_timeout_result_is_completed() {
        let r: TimeoutResult<i32> = TimeoutResult::Completed(42);
        assert!(r.is_completed());
        assert!(!r.is_timed_out());
    }

    #[test]
    fn test_timeout_result_is_timed_out() {
        let r: TimeoutResult<i32> = TimeoutResult::TimedOut;
        assert!(!r.is_completed());
        assert!(r.is_timed_out());
    }

    #[test]
    fn test_timeout_result_force_killed() {
        let r: TimeoutResult<i32> = TimeoutResult::ForceKilled;
        assert!(!r.is_completed());
        assert!(r.is_timed_out());
    }

    #[test]
    fn test_timeout_result_into_completed() {
        let r: TimeoutResult<i32> = TimeoutResult::Completed(42);
        assert_eq!(r.into_completed(), Some(42));

        let r2: TimeoutResult<i32> = TimeoutResult::TimedOut;
        assert_eq!(r2.into_completed(), None);
    }
}
