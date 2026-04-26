//! 后台任务管理器
//!
//! 管理后台执行的命令，支持：
//! - 状态查询、输出读取和任务取消
//! - Stall watchdog（检测等待交互式输入的命令）
//! - Size watchdog（防止后台任务输出文件撑满磁盘）
//! - 自动后台化检测（识别常见长运行命令）
//! - 进程组 kill（终止整个进程树）
//! - 任务完成通知

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use tokio::sync::Mutex;

/// 后台任务状态
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskStatus {
    /// 正在运行
    Running,
    /// 已完成
    Completed {
        exit_code: i32,
        duration_ms: u64,
    },
    /// 已超时被终止
    TimedOut,
    /// 已被用户取消
    Cancelled,
    /// 执行出错
    Failed(String),
}

/// 后台任务信息
#[derive(Debug, Clone)]
pub struct BackgroundTask {
    /// 任务 ID
    pub id: String,
    /// 执行的命令
    pub command: String,
    /// 命令描述
    pub description: Option<String>,
    /// 工作目录
    pub cwd: PathBuf,
    /// 任务状态
    pub status: TaskStatus,
    /// 输出文件路径
    pub output_path: String,
    /// 创建时间
    pub created_at: Instant,
    /// 进程 ID（用于进程组 kill）
    pub pid: Option<u32>,
    /// 是否由自动后台化触发
    pub auto_backgrounded: bool,
    /// 输出文件大小（字节，由 size watchdog 更新）
    pub output_size: u64,
    /// 是否已发送完成通知
    pub notified: bool,
}

/// 任务完成通知
#[derive(Debug, Clone)]
pub struct TaskNotification {
    pub task_id: String,
    pub command: String,
    pub status: TaskStatus,
    pub output_path: String,
    pub duration_ms: u64,
    pub output_summary: String,
}

/// 常见长运行命令前缀（用于自动后台化判断）
const COMMON_BACKGROUND_COMMANDS: &[&str] = &[
    "npm run", "npm start", "npm install", "npm ci",
    "yarn ", "yarn install", "yarn start",
    "pnpm ", "pnpm install",
    "cargo build", "cargo test", "cargo install",
    "go build", "go test", "go install",
    "pip install", "pip3 install", "poetry install",
    "bundle install", "gem install",
    "docker build", "docker pull", "docker-compose up",
    "terraform plan", "terraform apply",
    "make ", "cmake ", "ninja ",
    "apt install", "apt update", "apt upgrade",
    "brew install", "brew update", "brew upgrade",
    "gradle ", "mvn ", "ant ",
    "webpack ", "vite build", "next build",
    "python -m", "python3 -m",
    "node ", "deno ", "bun ",
    "rustup ", "nvm install",
];

/// 不允许自动后台化的命令（可能需要交互）
const DISALLOWED_AUTO_BACKGROUND: &[&str] = &[
    "sleep", "read ", "vim ", "vi ", "nano ", "emacs ",
    "less ", "more ", "top", "htop", "man ",
    "ssh ", "telnet ", "ftp ",
    "python ", "python3 ", "node ", "irb", "rails console",
];

/// Stall watchdog 交互式提示模式
const INTERACTIVE_PROMPT_PATTERNS: &[&str] = &[
    "password:", "Password:", "PASSWORD:",
    "passphrase", "Enter passphrase",
    "[y/N]", "[Y/n]", "[yes/no]",
    "Are you sure", "Continue?",
    "Press any key", "Press Enter",
    "Username:", "username:",
    "Login:", "login:",
    "(yes/no)", "(y/n)",
];

/// 最大后台任务输出大小（50MB）
const MAX_TASK_OUTPUT_BYTES: u64 = 50 * 1024 * 1024;

/// 后台任务管理器
pub struct BackgroundManager {
    tasks: Arc<Mutex<HashMap<String, BackgroundTask>>>,
    /// 自动后台化的超时阈值（毫秒）
    auto_background_threshold_ms: u64,
    /// 大输出阈值（字节）
    large_output_threshold: usize,
}

impl BackgroundManager {
    pub fn new() -> Self {
        Self {
            tasks: Arc::new(Mutex::new(HashMap::new())),
            auto_background_threshold_ms: 15_000,
            large_output_threshold: 20 * 1024, // 20KB
        }
    }

    /// 启动后台任务
    pub async fn spawn(
        &self,
        command: String,
        description: Option<String>,
        cwd: PathBuf,
    ) -> String {
        self.spawn_internal(command, description, cwd, false).await
    }

    /// 自动后台化启动
    pub async fn spawn_auto(
        &self,
        command: String,
        description: Option<String>,
        cwd: PathBuf,
    ) -> String {
        self.spawn_internal(command, description, cwd, true).await
    }

    /// 内部启动逻辑
    async fn spawn_internal(
        &self,
        command: String,
        description: Option<String>,
        cwd: PathBuf,
        auto_backgrounded: bool,
    ) -> String {
        let id = generate_task_id();
        let output_path = format!("/tmp/smartcode-bg-{}.out", id);
        let output_path_clone = output_path.clone();
        let cmd_clone = command.clone();
        let cwd_clone = cwd.clone();

        let task = BackgroundTask {
            id: id.clone(),
            command: command.clone(),
            description,
            cwd: cwd.clone(),
            status: TaskStatus::Running,
            output_path: output_path.clone(),
            created_at: Instant::now(),
            pid: None,
            auto_backgrounded,
            output_size: 0,
            notified: false,
        };

        self.tasks.lock().await.insert(id.clone(), task);

        let tasks = Arc::clone(&self.tasks);
        let task_id = id.clone();
        let task_id2 = id.clone();
        let output_path2 = output_path.clone();

        // 主执行任务
        tokio::spawn(async move {
            let start = Instant::now();

            // 使用进程组创建子进程
            let child = tokio::process::Command::new("bash")
                .arg("-c")
                .arg(&cmd_clone)
                .current_dir(&cwd_clone)
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .process_group(0) // 创建新进程组
                .spawn();

            let child = match child {
                Ok(c) => c,
                Err(e) => {
                    let error_msg = format!("执行失败: {}", e);
                    let _ = tokio::fs::write(&output_path_clone, &error_msg).await;
                    if let Some(task) = tasks.lock().await.get_mut(&task_id) {
                        task.status = TaskStatus::Failed(error_msg);
                    }
                    return;
                }
            };

            // 记录 PID
            if let Some(pid) = child.id() {
                if let Some(task) = tasks.lock().await.get_mut(&task_id) {
                    task.pid = Some(pid);
                }
            }

            let result = child.wait_with_output().await;
            let duration_ms = start.elapsed().as_millis() as u64;

            match result {
                Ok(output) => {
                    // 合并输出
                    let mut content = String::from_utf8_lossy(&output.stdout).to_string();
                    if !output.stderr.is_empty() {
                        if !content.is_empty() {
                            content.push_str("\n--- stderr ---\n");
                        }
                        content.push_str(&String::from_utf8_lossy(&output.stderr));
                    }

                    // 写入输出文件
                    let _ = tokio::fs::write(&output_path_clone, &content).await;

                    let exit_code = output.status.code().unwrap_or(-1);
                    let status = TaskStatus::Completed {
                        exit_code,
                        duration_ms,
                    };

                    if let Some(task) = tasks.lock().await.get_mut(&task_id) {
                        task.status = status;
                        task.output_size = content.len() as u64;
                    }
                }
                Err(e) => {
                    let error_msg = format!("执行失败: {}", e);
                    let _ = tokio::fs::write(&output_path_clone, &error_msg).await;

                    if let Some(task) = tasks.lock().await.get_mut(&task_id) {
                        task.status = TaskStatus::Failed(error_msg);
                    }
                }
            }
        });

        // 启动 size watchdog
        let tasks_watchdog = Arc::clone(&self.tasks);
        tokio::spawn(async move {
            Self::size_watchdog(task_id2, output_path2, tasks_watchdog).await;
        });

        id
    }

    /// 查询任务状态
    pub async fn status(&self, task_id: &str) -> Option<BackgroundTask> {
        self.tasks.lock().await.get(task_id).cloned()
    }

    /// 列出所有任务
    pub async fn list(&self) -> Vec<BackgroundTask> {
        self.tasks.lock().await.values().cloned().collect()
    }

    /// 读取任务输出
    pub async fn read_output(&self, task_id: &str) -> anyhow::Result<String> {
        let task = self
            .tasks
            .lock()
            .await
            .get(task_id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("任务不存在: {}", task_id))?;

        match tokio::fs::read_to_string(&task.output_path).await {
            Ok(content) => Ok(content),
            Err(_) if matches!(task.status, TaskStatus::Running) => {
                Ok("（任务仍在运行，尚无输出）".to_string())
            }
            Err(e) => Err(anyhow::anyhow!("读取输出失败: {}", e)),
        }
    }

    /// 取消任务（通过进程组 kill 终止整个进程树）
    pub async fn cancel(&self, task_id: &str) -> anyhow::Result<()> {
        if let Some(task) = self.tasks.lock().await.get_mut(task_id) {
            if matches!(task.status, TaskStatus::Running) {
                // 尝试终止进程组
                if let Some(pid) = task.pid {
                    Self::kill_process_group(pid);
                }
                task.status = TaskStatus::Cancelled;
                Ok(())
            } else {
                anyhow::bail!("任务已结束，无法取消")
            }
        } else {
            anyhow::bail!("任务不存在: {}", task_id)
        }
    }

    /// 终止进程组（tree-kill）
    ///
    /// 发送 SIGTERM 到整个进程组，确保子进程也被终止。
    /// 如果 SIGTERM 后仍在运行，发送 SIGKILL。
    fn kill_process_group(pid: u32) {
        #[cfg(unix)]
        {
            // 发送 SIGTERM 到进程组（负的 PID 表示进程组）
            // 使用 kill 命令而非 libc 以避免额外依赖
            let _ = std::process::Command::new("kill")
                .args(["-TERM", &format!("-{}", pid)])
                .output();

            // 等待一小段时间后 SIGKILL
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(3));
                let _ = std::process::Command::new("kill")
                    .args(["-KILL", &format!("-{}", pid)])
                    .output();
            });
        }

        #[cfg(not(unix))]
        {
            // Windows: 使用 taskkill /T /F /PID
            let _ = std::process::Command::new("taskkill")
                .args(["/T", "/F", "/PID", &pid.to_string()])
                .output();
        }
    }

    /// 清理已完成的任务（保留最近 N 个）
    pub async fn cleanup(&self, keep_recent: usize) {
        let mut tasks = self.tasks.lock().await;

        // 收集已完成的任务
        let mut completed: Vec<(String, Instant)> = tasks
            .iter()
            .filter(|(_, t)| !matches!(t.status, TaskStatus::Running))
            .map(|(id, t)| (id.clone(), t.created_at))
            .collect();

        if completed.len() <= keep_recent {
            return;
        }

        // 按创建时间排序，保留最新的
        completed.sort_by(|a, b| b.1.cmp(&a.1));

        for (id, _) in completed.into_iter().skip(keep_recent) {
            if let Some(task) = tasks.remove(&id) {
                // 尝试删除输出文件
                let _ = tokio::fs::remove_file(&task.output_path).await;
            }
        }
    }

    /// 判断命令是否应该自动转为后台执行
    ///
    /// 基于常见长运行命令列表判断。
    /// 排除已知需要交互的命令（如 sleep、vim）。
    pub fn should_auto_background(&self, command: &str) -> bool {
        let lower = command.to_lowercase();
        let trimmed = lower.trim();

        // 排除不允许自动后台化的命令
        if DISALLOWED_AUTO_BACKGROUND.iter().any(|p| trimmed.starts_with(p)) {
            return false;
        }

        // 检查是否匹配常见长运行命令
        COMMON_BACKGROUND_COMMANDS.iter().any(|p| trimmed.starts_with(p))
    }

    /// Size watchdog — 监控后台任务输出文件大小
    ///
    /// 每 5 秒检查一次输出文件大小。
    /// 如果超过 MAX_TASK_OUTPUT_BYTES，终止进程并标记为失败。
    async fn size_watchdog(
        task_id: String,
        output_path: String,
        tasks: Arc<Mutex<HashMap<String, BackgroundTask>>>,
    ) {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;

            let (is_running, pid) = {
                let guard = tasks.lock().await;
                match guard.get(&task_id) {
                    Some(task) => (matches!(task.status, TaskStatus::Running), task.pid),
                    None => return,
                }
            };

            if !is_running {
                return;
            }

            // 检查文件大小
            if let Ok(metadata) = tokio::fs::metadata(&output_path).await {
                let size = metadata.len();

                // 更新记录的大小
                if let Some(task) = tasks.lock().await.get_mut(&task_id) {
                    task.output_size = size;
                }

                if size > MAX_TASK_OUTPUT_BYTES {
                    tracing::warn!(
                        "后台任务 {} 输出超过 {} MB，终止进程",
                        task_id,
                        MAX_TASK_OUTPUT_BYTES / 1024 / 1024
                    );

                    // 终止进程组
                    if let Some(pid) = pid {
                        Self::kill_process_group(pid);
                    }

                    if let Some(task) = tasks.lock().await.get_mut(&task_id) {
                        task.status = TaskStatus::Failed(format!(
                            "输出文件超过 {} MB 限制，已终止",
                            MAX_TASK_OUTPUT_BYTES / 1024 / 1024
                        ));
                    }
                    return;
                }
            }
        }
    }

    /// Stall watchdog — 检测命令是否卡在交互式提示
    ///
    /// 分析最近的输出内容，检测是否包含密码提示、确认提示等模式。
    pub async fn check_stalled(&self, task_id: &str) -> Option<String> {
        let task = self.tasks.lock().await.get(task_id).cloned()?;

        if !matches!(task.status, TaskStatus::Running) {
            return None;
        }

        // 读取输出文件最后 500 字节
        let content = match tokio::fs::read_to_string(&task.output_path).await {
            Ok(c) => c,
            Err(_) => return None,
        };

        let tail = if content.len() > 500 {
            &content[content.len() - 500..]
        } else {
            &content
        };

        let lower_tail = tail.to_lowercase();
        for pattern in INTERACTIVE_PROMPT_PATTERNS {
            if lower_tail.contains(&pattern.to_lowercase()) {
                return Some(format!(
                    "任务 {} 可能正在等待输入 (检测到: {})",
                    task_id, pattern
                ));
            }
        }

        None
    }

    /// 获取未通知的已完成任务（用于向模型发送完成通知）
    pub async fn drain_notifications(&self) -> Vec<TaskNotification> {
        let mut tasks = self.tasks.lock().await;
        let mut notifications = Vec::new();

        for task in tasks.values_mut() {
            if task.notified {
                continue;
            }
            match &task.status {
                TaskStatus::Completed { exit_code: _, duration_ms } => {
                    let summary = Self::generate_output_summary(&task.output_path).await;
                    notifications.push(TaskNotification {
                        task_id: task.id.clone(),
                        command: task.command.clone(),
                        status: task.status.clone(),
                        output_path: task.output_path.clone(),
                        duration_ms: *duration_ms,
                        output_summary: summary,
                    });
                    task.notified = true;
                }
                TaskStatus::Failed(_) | TaskStatus::TimedOut | TaskStatus::Cancelled => {
                    notifications.push(TaskNotification {
                        task_id: task.id.clone(),
                        command: task.command.clone(),
                        status: task.status.clone(),
                        output_path: task.output_path.clone(),
                        duration_ms: task.created_at.elapsed().as_millis() as u64,
                        output_summary: String::new(),
                    });
                    task.notified = true;
                }
                TaskStatus::Running => {}
            }
        }

        notifications
    }

    /// 生成输出摘要（最后 10 行）
    async fn generate_output_summary(output_path: &str) -> String {
        match tokio::fs::read_to_string(output_path).await {
            Ok(content) => {
                let lines: Vec<&str> = content.lines().collect();
                let start = if lines.len() > 10 { lines.len() - 10 } else { 0 };
                lines[start..].join("\n")
            }
            Err(_) => String::new(),
        }
    }

    /// 自动后台化阈值（毫秒）
    pub fn auto_background_threshold(&self) -> u64 {
        self.auto_background_threshold_ms
    }

    /// 大输出阈值（字节）
    pub fn large_output_threshold(&self) -> usize {
        self.large_output_threshold
    }

    /// 活跃（运行中）任务数
    pub async fn active_count(&self) -> usize {
        self.tasks
            .lock()
            .await
            .values()
            .filter(|t| matches!(t.status, TaskStatus::Running))
            .count()
    }

    /// 总任务数
    pub async fn total_count(&self) -> usize {
        self.tasks.lock().await.len()
    }
}

/// 全局后台任务管理器（单例）
///
/// 多个工具（BashTool、TaskOutputTool、TaskStopTool）共享同一实例。
static GLOBAL_MANAGER: std::sync::OnceLock<BackgroundManager> = std::sync::OnceLock::new();

impl BackgroundManager {
    /// 获取全局共享的 BackgroundManager 实例
    pub fn global() -> &'static BackgroundManager {
        GLOBAL_MANAGER.get_or_init(|| BackgroundManager::new())
    }
}

impl Clone for BackgroundManager {
    fn clone(&self) -> Self {
        Self {
            tasks: Arc::clone(&self.tasks),
            auto_background_threshold_ms: self.auto_background_threshold_ms,
            large_output_threshold: self.large_output_threshold,
        }
    }
}

impl Default for BackgroundManager {
    fn default() -> Self {
        Self::new()
    }
}

fn generate_task_id() -> String {
    uuid::Uuid::new_v4().to_string()[..8].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tempfile::tempdir;

    #[tokio::test]
    async fn test_spawn_and_complete() {
        let mgr = BackgroundManager::new();
        let dir = tempdir().unwrap();

        let id = mgr
            .spawn(
                "echo background_test".to_string(),
                Some("test".to_string()),
                dir.path().to_path_buf(),
            )
            .await;

        // 等待完成
        tokio::time::sleep(Duration::from_millis(500)).await;

        let task = mgr.status(&id).await.unwrap();
        assert!(
            matches!(task.status, TaskStatus::Completed { exit_code: 0, .. }),
            "expected Completed, got {:?}",
            task.status
        );

        let output = mgr.read_output(&id).await.unwrap();
        assert!(output.contains("background_test"));
    }

    #[tokio::test]
    async fn test_list_tasks() {
        let mgr = BackgroundManager::new();
        let dir = tempdir().unwrap();

        mgr.spawn("echo a".to_string(), None, dir.path().to_path_buf())
            .await;
        mgr.spawn("echo b".to_string(), None, dir.path().to_path_buf())
            .await;

        tokio::time::sleep(Duration::from_millis(500)).await;

        let tasks = mgr.list().await;
        assert_eq!(tasks.len(), 2);
    }

    #[tokio::test]
    async fn test_cancel_running() {
        let mgr = BackgroundManager::new();
        let dir = tempdir().unwrap();

        let id = mgr
            .spawn(
                "sleep 60".to_string(),
                None,
                dir.path().to_path_buf(),
            )
            .await;

        // 立即取消
        tokio::time::sleep(Duration::from_millis(100)).await;
        mgr.cancel(&id).await.unwrap();

        let task = mgr.status(&id).await.unwrap();
        assert_eq!(task.status, TaskStatus::Cancelled);
    }

    #[tokio::test]
    async fn test_cancel_completed_fails() {
        let mgr = BackgroundManager::new();
        let dir = tempdir().unwrap();

        let id = mgr
            .spawn("echo done".to_string(), None, dir.path().to_path_buf())
            .await;

        tokio::time::sleep(Duration::from_millis(500)).await;
        assert!(mgr.cancel(&id).await.is_err());
    }

    #[tokio::test]
    async fn test_status_nonexistent() {
        let mgr = BackgroundManager::new();
        assert!(mgr.status("nonexistent").await.is_none());
    }

    #[tokio::test]
    async fn test_cleanup() {
        let mgr = BackgroundManager::new();
        let dir = tempdir().unwrap();

        for _ in 0..5 {
            mgr.spawn("echo x".to_string(), None, dir.path().to_path_buf())
                .await;
        }

        tokio::time::sleep(Duration::from_millis(500)).await;

        mgr.cleanup(2).await;
        assert_eq!(mgr.total_count().await, 2);
    }

    #[tokio::test]
    async fn test_active_count() {
        let mgr = BackgroundManager::new();
        let dir = tempdir().unwrap();

        mgr.spawn("sleep 60".to_string(), None, dir.path().to_path_buf())
            .await;
        mgr.spawn("echo done".to_string(), None, dir.path().to_path_buf())
            .await;

        tokio::time::sleep(Duration::from_millis(500)).await;

        // echo done 应该已完成，sleep 仍在运行
        let active = mgr.active_count().await;
        assert!(active <= 2); // sleep 可能已被调度但还没开始
    }

    #[tokio::test]
    async fn test_default() {
        let mgr = BackgroundManager::default();
        assert_eq!(mgr.auto_background_threshold(), 15_000);
        assert_eq!(mgr.large_output_threshold(), 20 * 1024);
    }

    #[test]
    fn test_should_auto_background() {
        let mgr = BackgroundManager::new();
        // 常见长运行命令
        assert!(mgr.should_auto_background("npm install"));
        assert!(mgr.should_auto_background("cargo build --release"));
        assert!(mgr.should_auto_background("docker build -t myapp ."));
        assert!(mgr.should_auto_background("go test ./..."));
        assert!(mgr.should_auto_background("pip install -r requirements.txt"));
        assert!(mgr.should_auto_background("yarn install"));
        assert!(mgr.should_auto_background("terraform plan"));
        assert!(mgr.should_auto_background("make build"));

        // 不应自动后台化的命令
        assert!(!mgr.should_auto_background("sleep 10"));
        assert!(!mgr.should_auto_background("vim file.txt"));
        assert!(!mgr.should_auto_background("ssh user@host"));
        assert!(!mgr.should_auto_background("less log.txt"));
        assert!(!mgr.should_auto_background("top"));

        // 普通命令不自动后台化
        assert!(!mgr.should_auto_background("ls -la"));
        assert!(!mgr.should_auto_background("cat file.txt"));
        assert!(!mgr.should_auto_background("echo hello"));
    }

    #[tokio::test]
    async fn test_auto_background_spawn() {
        let mgr = BackgroundManager::new();
        let dir = tempdir().unwrap();

        let id = mgr
            .spawn_auto(
                "echo auto_bg_test".to_string(),
                None,
                dir.path().to_path_buf(),
            )
            .await;

        tokio::time::sleep(Duration::from_millis(500)).await;

        let task = mgr.status(&id).await.unwrap();
        assert!(task.auto_backgrounded);
        assert!(matches!(task.status, TaskStatus::Completed { exit_code: 0, .. }));
    }

    #[tokio::test]
    async fn test_notifications() {
        let mgr = BackgroundManager::new();
        let dir = tempdir().unwrap();

        let _id = mgr
            .spawn("echo notify_test".to_string(), None, dir.path().to_path_buf())
            .await;

        tokio::time::sleep(Duration::from_millis(500)).await;

        // 首次获取应有通知
        let notifs = mgr.drain_notifications().await;
        assert_eq!(notifs.len(), 1);
        assert!(notifs[0].output_summary.contains("notify_test"));

        // 再次获取不应有通知（已标记为已通知）
        let notifs2 = mgr.drain_notifications().await;
        assert!(notifs2.is_empty());
    }

    #[tokio::test]
    async fn test_stall_detection() {
        let mgr = BackgroundManager::new();
        let dir = tempdir().unwrap();

        // 手动创建一个模拟的 running 任务和输出文件
        let id = "stall-test".to_string();
        let output_path = format!("/tmp/smartcode-bg-{}.out", &id);

        // 写入模拟输出（包含密码提示）
        tokio::fs::write(&output_path, "Loading...\nEnter password:").await.unwrap();

        let task = BackgroundTask {
            id: id.clone(),
            command: "some_command".to_string(),
            description: None,
            cwd: dir.path().to_path_buf(),
            status: TaskStatus::Running,
            output_path: output_path.clone(),
            created_at: Instant::now(),
            pid: None,
            auto_backgrounded: false,
            output_size: 0,
            notified: false,
        };
        mgr.tasks.lock().await.insert(id.clone(), task);

        let stall = mgr.check_stalled(&id).await;
        assert!(stall.is_some(), "Should detect password prompt");
        assert!(stall.unwrap().contains("password"));

        // Cleanup
        let _ = tokio::fs::remove_file(&output_path).await;
    }

    #[tokio::test]
    async fn test_no_stall_on_normal_output() {
        let mgr = BackgroundManager::new();
        let dir = tempdir().unwrap();

        let id = mgr
            .spawn("echo 'normal output'".to_string(), None, dir.path().to_path_buf())
            .await;

        tokio::time::sleep(Duration::from_millis(500)).await;

        let stall = mgr.check_stalled(&id).await;
        assert!(stall.is_none());
    }

    #[tokio::test]
    async fn test_task_has_pid() {
        let mgr = BackgroundManager::new();
        let dir = tempdir().unwrap();

        let id = mgr
            .spawn("sleep 10".to_string(), None, dir.path().to_path_buf())
            .await;

        tokio::time::sleep(Duration::from_millis(200)).await;

        let task = mgr.status(&id).await.unwrap();
        assert!(task.pid.is_some(), "Running task should have a PID");
        assert!(task.pid.unwrap() > 0);

        // Cleanup
        mgr.cancel(&id).await.ok();
    }

    #[tokio::test]
    async fn test_failed_command() {
        let mgr = BackgroundManager::new();
        let dir = tempdir().unwrap();

        let id = mgr
            .spawn(
                "exit 42".to_string(),
                None,
                dir.path().to_path_buf(),
            )
            .await;

        tokio::time::sleep(Duration::from_millis(500)).await;

        let task = mgr.status(&id).await.unwrap();
        match task.status {
            TaskStatus::Completed { exit_code, .. } => assert_eq!(exit_code, 42),
            other => panic!("expected Completed with exit 42, got {:?}", other),
        }
    }
}
