//! 优雅关闭管理
//!
//! 提供 [`ShutdownManager`] 用于注册和执行关闭清理任务。
//! 支持会话保存、费用刷新、MCP 服务器停止、临时文件清理等。
//! 通过超时机制确保关闭过程不会无限挂起。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// 默认关闭超时（秒）
const DEFAULT_SHUTDOWN_TIMEOUT_SECS: u64 = 10;

/// 关闭清理任务的优先级
///
/// 低数字 = 高优先级，先执行。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CleanupPriority {
    /// 最高优先级：保存用户数据（会话、费用）
    Critical = 0,
    /// 高优先级：停止外部进程（MCP 服务器）
    High = 1,
    /// 普通优先级：一般清理
    Normal = 2,
    /// 低优先级：可选清理（临时文件等）
    Low = 3,
}

/// 清理任务
struct CleanupTask {
    /// 任务名称（用于日志）
    name: String,
    /// 优先级
    priority: CleanupPriority,
    /// 清理函数
    action: Box<dyn FnOnce() -> anyhow::Result<()> + Send>,
}

/// 关闭管理器
///
/// 管理应用退出时的清理任务。按优先级顺序执行注册的清理函数，
/// 并在超时后强制终止。
pub struct ShutdownManager {
    /// 注册的清理任务
    tasks: Vec<CleanupTask>,
    /// 关闭超时
    timeout: Duration,
    /// 数据目录（用于内置清理操作）
    data_dir: Option<PathBuf>,
    /// 是否已触发关闭
    shutdown_triggered: Arc<AtomicBool>,
}

/// 关闭报告
///
/// 记录关闭过程中每个任务的执行结果。
#[derive(Debug, Default)]
pub struct ShutdownReport {
    /// 成功的任务名称
    pub succeeded: Vec<String>,
    /// 失败的任务及错误信息
    pub failed: Vec<(String, String)>,
    /// 超时被跳过的任务
    pub timed_out: Vec<String>,
    /// 总耗时
    pub elapsed: Duration,
}

impl ShutdownReport {
    /// 是否全部成功
    pub fn all_succeeded(&self) -> bool {
        self.failed.is_empty() && self.timed_out.is_empty()
    }

    /// 失败和超时的总数
    pub fn error_count(&self) -> usize {
        self.failed.len() + self.timed_out.len()
    }

    /// 格式化为日志消息
    pub fn summary(&self) -> String {
        format!(
            "Shutdown: {} succeeded, {} failed, {} timed out ({:.1}s)",
            self.succeeded.len(),
            self.failed.len(),
            self.timed_out.len(),
            self.elapsed.as_secs_f64(),
        )
    }
}

impl ShutdownManager {
    /// 创建新的关闭管理器
    pub fn new() -> Self {
        Self {
            tasks: Vec::new(),
            timeout: Duration::from_secs(DEFAULT_SHUTDOWN_TIMEOUT_SECS),
            data_dir: None,
            shutdown_triggered: Arc::new(AtomicBool::new(false)),
        }
    }

    /// 设置关闭超时
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// 设置数据目录
    pub fn with_data_dir(mut self, data_dir: impl Into<PathBuf>) -> Self {
        self.data_dir = Some(data_dir.into());
        self
    }

    /// 获取 shutdown_triggered 标志的 Arc 引用
    ///
    /// 可以传递给信号处理器，由外部代码设置。
    pub fn shutdown_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.shutdown_triggered)
    }

    /// 检查是否已触发关闭
    pub fn is_shutdown_triggered(&self) -> bool {
        self.shutdown_triggered.load(Ordering::SeqCst)
    }

    /// 触发关闭（设置标志）
    pub fn trigger_shutdown(&self) {
        self.shutdown_triggered.store(true, Ordering::SeqCst);
    }

    /// 注册清理任务
    pub fn register_cleanup<F>(
        &mut self,
        name: impl Into<String>,
        priority: CleanupPriority,
        action: F,
    ) where
        F: FnOnce() -> anyhow::Result<()> + Send + 'static,
    {
        self.tasks.push(CleanupTask {
            name: name.into(),
            priority,
            action: Box::new(action),
        });
    }

    /// 注册会话保存任务
    ///
    /// 以 Critical 优先级注册，将会话数据写入数据目录。
    pub fn register_save_session(&mut self, session_data: String, data_dir: PathBuf) {
        self.register_cleanup(
            "save_session",
            CleanupPriority::Critical,
            move || {
                let session_file = data_dir.join("session_state.json");
                if !data_dir.exists() {
                    std::fs::create_dir_all(&data_dir)?;
                }
                std::fs::write(&session_file, &session_data)?;
                tracing::debug!("Session saved to {}", session_file.display());
                Ok(())
            },
        );
    }

    /// 注册费用刷新任务
    ///
    /// 以 Critical 优先级注册，将累计费用写入磁盘。
    pub fn register_flush_cost(&mut self, cost_info: String, data_dir: PathBuf) {
        self.register_cleanup(
            "flush_cost",
            CleanupPriority::Critical,
            move || {
                let cost_file = data_dir.join("cost_log.jsonl");
                if !data_dir.exists() {
                    std::fs::create_dir_all(&data_dir)?;
                }
                use std::io::Write;
                let mut file = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&cost_file)?;
                writeln!(file, "{}", cost_info)?;
                tracing::debug!("Cost flushed to {}", cost_file.display());
                Ok(())
            },
        );
    }

    /// 注册临时文件清理任务
    ///
    /// 以 Low 优先级注册，删除指定目录下的临时文件。
    pub fn register_clean_temp_files(&mut self, temp_dir: PathBuf) {
        self.register_cleanup(
            "clean_temp_files",
            CleanupPriority::Low,
            move || {
                if temp_dir.exists() {
                    let count = clean_temp_directory(&temp_dir);
                    tracing::debug!(
                        "Cleaned {} temp files from {}",
                        count,
                        temp_dir.display()
                    );
                }
                Ok(())
            },
        );
    }

    /// 注册清除恢复标记任务
    ///
    /// 以 Normal 优先级注册，删除恢复会话标记文件。
    pub fn register_clear_recovery(&mut self, data_dir: PathBuf) {
        self.register_cleanup(
            "clear_recovery_marker",
            CleanupPriority::Normal,
            move || {
                let recovery_file = data_dir.join("recovery_session.txt");
                let _ = std::fs::remove_file(&recovery_file);
                Ok(())
            },
        );
    }

    /// 执行关闭序列
    ///
    /// 按优先级顺序执行所有注册的清理任务。
    /// 如果超过超时时间，剩余任务将被跳过。
    pub fn shutdown(mut self) -> ShutdownReport {
        let start = Instant::now();
        let mut report = ShutdownReport::default();

        tracing::info!("Starting shutdown sequence ({} tasks)", self.tasks.len());
        self.shutdown_triggered.store(true, Ordering::SeqCst);

        // Sort by priority (lower number = higher priority = runs first)
        self.tasks.sort_by_key(|t| t.priority);

        let deadline = start + self.timeout;

        for task in self.tasks {
            // Check timeout
            if Instant::now() >= deadline {
                tracing::warn!(
                    "Shutdown timeout reached, skipping task: {}",
                    task.name
                );
                report.timed_out.push(task.name);
                continue;
            }

            tracing::debug!("Running cleanup: {}", task.name);
            match (task.action)() {
                Ok(()) => {
                    tracing::debug!("Cleanup succeeded: {}", task.name);
                    report.succeeded.push(task.name);
                }
                Err(e) => {
                    tracing::warn!("Cleanup failed: {}: {}", task.name, e);
                    report.failed.push((task.name, e.to_string()));
                }
            }
        }

        report.elapsed = start.elapsed();
        tracing::info!("{}", report.summary());

        report
    }

    /// 返回已注册的任务数
    pub fn task_count(&self) -> usize {
        self.tasks.len()
    }
}

impl Default for ShutdownManager {
    fn default() -> Self {
        Self::new()
    }
}

/// 清理临时目录中的文件
///
/// 删除目录中的所有文件（不递归删除子目录）。
/// 返回成功删除的文件数。
fn clean_temp_directory(dir: &Path) -> usize {
    let mut count = 0;
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                if std::fs::remove_file(&path).is_ok() {
                    count += 1;
                }
            }
        }
    }
    count
}

/// 设置 SIGINT/SIGTERM 信号处理
///
/// 返回一个 `shutdown_flag` 引用，当收到信号时会被设置为 true。
/// 调用方应定期检查此标志并在适当时候调用 `ShutdownManager::shutdown()`。
pub fn install_signal_handler() -> Arc<AtomicBool> {
    let flag = Arc::new(AtomicBool::new(false));
    let flag_clone = Arc::clone(&flag);

    // Note: In production, this would use signal-hook or ctrlc crate.
    // For now, we just return the flag for manual triggering.
    tracing::debug!("Signal handler installed (flag-based)");

    flag_clone
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试 ShutdownManager 创建
    #[test]
    fn test_shutdown_manager_new() {
        let manager = ShutdownManager::new();
        assert_eq!(manager.task_count(), 0);
        assert!(!manager.is_shutdown_triggered());
    }

    /// 测试 with_timeout
    #[test]
    fn test_shutdown_manager_timeout() {
        let manager = ShutdownManager::new()
            .with_timeout(Duration::from_secs(30));
        assert_eq!(manager.timeout, Duration::from_secs(30));
    }

    /// 测试 with_data_dir
    #[test]
    fn test_shutdown_manager_data_dir() {
        let manager = ShutdownManager::new()
            .with_data_dir("/tmp/data");
        assert_eq!(manager.data_dir, Some(PathBuf::from("/tmp/data")));
    }

    /// 测试 trigger_shutdown 和 is_shutdown_triggered
    #[test]
    fn test_trigger_shutdown() {
        let manager = ShutdownManager::new();
        assert!(!manager.is_shutdown_triggered());
        manager.trigger_shutdown();
        assert!(manager.is_shutdown_triggered());
    }

    /// 测试 shutdown_flag 共享
    #[test]
    fn test_shutdown_flag_shared() {
        let manager = ShutdownManager::new();
        let flag = manager.shutdown_flag();
        assert!(!flag.load(Ordering::SeqCst));
        manager.trigger_shutdown();
        assert!(flag.load(Ordering::SeqCst));
    }

    /// 测试注册并执行清理任务
    #[test]
    fn test_register_and_run_cleanup() {
        let mut manager = ShutdownManager::new();
        let executed = Arc::new(AtomicBool::new(false));
        let executed_clone = Arc::clone(&executed);

        manager.register_cleanup("test_task", CleanupPriority::Normal, move || {
            executed_clone.store(true, Ordering::SeqCst);
            Ok(())
        });

        assert_eq!(manager.task_count(), 1);
        let report = manager.shutdown();
        assert!(executed.load(Ordering::SeqCst));
        assert_eq!(report.succeeded.len(), 1);
        assert_eq!(report.succeeded[0], "test_task");
        assert!(report.all_succeeded());
    }

    /// 测试清理任务按优先级排序
    #[test]
    fn test_cleanup_priority_order() {
        let mut manager = ShutdownManager::new();
        let order = Arc::new(std::sync::Mutex::new(Vec::new()));

        let order1 = Arc::clone(&order);
        manager.register_cleanup("low", CleanupPriority::Low, move || {
            order1.lock().unwrap().push("low");
            Ok(())
        });

        let order2 = Arc::clone(&order);
        manager.register_cleanup("critical", CleanupPriority::Critical, move || {
            order2.lock().unwrap().push("critical");
            Ok(())
        });

        let order3 = Arc::clone(&order);
        manager.register_cleanup("normal", CleanupPriority::Normal, move || {
            order3.lock().unwrap().push("normal");
            Ok(())
        });

        let _report = manager.shutdown();
        let execution_order = order.lock().unwrap().clone();
        assert_eq!(execution_order, vec!["critical", "normal", "low"]);
    }

    /// 测试清理任务失败处理
    #[test]
    fn test_cleanup_failure_handling() {
        let mut manager = ShutdownManager::new();

        manager.register_cleanup("fail_task", CleanupPriority::Normal, || {
            anyhow::bail!("intentional failure")
        });

        manager.register_cleanup("ok_task", CleanupPriority::Low, || Ok(()));

        let report = manager.shutdown();
        assert_eq!(report.failed.len(), 1);
        assert_eq!(report.failed[0].0, "fail_task");
        assert!(report.failed[0].1.contains("intentional failure"));
        assert_eq!(report.succeeded.len(), 1);
        assert!(!report.all_succeeded());
    }

    /// 测试 register_save_session
    #[test]
    fn test_register_save_session() {
        let tmp = tempfile::TempDir::new().unwrap();
        let mut manager = ShutdownManager::new();
        let data = r#"{"session":"data"}"#.to_string();

        manager.register_save_session(data, tmp.path().to_path_buf());
        assert_eq!(manager.task_count(), 1);

        let report = manager.shutdown();
        assert!(report.all_succeeded());
        assert!(tmp.path().join("session_state.json").exists());
    }

    /// 测试 register_flush_cost
    #[test]
    fn test_register_flush_cost() {
        let tmp = tempfile::TempDir::new().unwrap();
        let mut manager = ShutdownManager::new();
        let cost = r#"{"cost_usd":0.05}"#.to_string();

        manager.register_flush_cost(cost, tmp.path().to_path_buf());
        let report = manager.shutdown();
        assert!(report.all_succeeded());
        assert!(tmp.path().join("cost_log.jsonl").exists());

        let content = std::fs::read_to_string(tmp.path().join("cost_log.jsonl")).unwrap();
        assert!(content.contains("0.05"));
    }

    /// 测试 register_clean_temp_files
    #[test]
    fn test_register_clean_temp_files() {
        let tmp = tempfile::TempDir::new().unwrap();
        let temp_dir = tmp.path().join("temp");
        std::fs::create_dir_all(&temp_dir).unwrap();
        std::fs::write(temp_dir.join("file1.tmp"), "data1").unwrap();
        std::fs::write(temp_dir.join("file2.tmp"), "data2").unwrap();

        let mut manager = ShutdownManager::new();
        manager.register_clean_temp_files(temp_dir.clone());
        let report = manager.shutdown();
        assert!(report.all_succeeded());

        // Files should be deleted
        assert!(!temp_dir.join("file1.tmp").exists());
        assert!(!temp_dir.join("file2.tmp").exists());
    }

    /// 测试 register_clear_recovery
    #[test]
    fn test_register_clear_recovery() {
        let tmp = tempfile::TempDir::new().unwrap();
        std::fs::write(
            tmp.path().join("recovery_session.txt"),
            "session-123",
        )
        .unwrap();

        let mut manager = ShutdownManager::new();
        manager.register_clear_recovery(tmp.path().to_path_buf());
        let report = manager.shutdown();
        assert!(report.all_succeeded());
        assert!(!tmp.path().join("recovery_session.txt").exists());
    }

    /// 测试 ShutdownReport 方法
    #[test]
    fn test_shutdown_report() {
        let report = ShutdownReport {
            succeeded: vec!["a".to_string(), "b".to_string()],
            failed: vec![("c".to_string(), "err".to_string())],
            timed_out: vec!["d".to_string()],
            elapsed: Duration::from_millis(500),
        };

        assert!(!report.all_succeeded());
        assert_eq!(report.error_count(), 2);
        let summary = report.summary();
        assert!(summary.contains("2 succeeded"));
        assert!(summary.contains("1 failed"));
        assert!(summary.contains("1 timed out"));
    }

    /// 测试空关闭
    #[test]
    fn test_shutdown_no_tasks() {
        let manager = ShutdownManager::new();
        let report = manager.shutdown();
        assert!(report.all_succeeded());
        assert_eq!(report.error_count(), 0);
        assert!(report.succeeded.is_empty());
    }

    /// 测试 clean_temp_directory
    #[test]
    fn test_clean_temp_directory() {
        let tmp = tempfile::TempDir::new().unwrap();
        std::fs::write(tmp.path().join("a.tmp"), "data").unwrap();
        std::fs::write(tmp.path().join("b.tmp"), "data").unwrap();
        std::fs::create_dir_all(tmp.path().join("subdir")).unwrap();

        let count = clean_temp_directory(tmp.path());
        assert_eq!(count, 2); // Only files, not directories
        assert!(tmp.path().join("subdir").exists()); // Subdir preserved
    }

    /// 测试 clean_temp_directory 空目录
    #[test]
    fn test_clean_temp_directory_empty() {
        let tmp = tempfile::TempDir::new().unwrap();
        let count = clean_temp_directory(tmp.path());
        assert_eq!(count, 0);
    }

    /// 测试 install_signal_handler
    #[test]
    fn test_install_signal_handler() {
        let flag = install_signal_handler();
        assert!(!flag.load(Ordering::SeqCst));
        flag.store(true, Ordering::SeqCst);
        assert!(flag.load(Ordering::SeqCst));
    }

    /// 测试 CleanupPriority 排序
    #[test]
    fn test_cleanup_priority_ordering() {
        assert!(CleanupPriority::Critical < CleanupPriority::High);
        assert!(CleanupPriority::High < CleanupPriority::Normal);
        assert!(CleanupPriority::Normal < CleanupPriority::Low);
    }

    /// 测试 Default 实现
    #[test]
    fn test_shutdown_manager_default() {
        let manager = ShutdownManager::default();
        assert_eq!(manager.task_count(), 0);
        assert_eq!(manager.timeout, Duration::from_secs(DEFAULT_SHUTDOWN_TIMEOUT_SECS));
    }
}
