//! 持久化 Shell 会话
//!
//! 启动长生命周期 bash 子进程，通过 stdin/stdout 通信，
//! 命令间保持工作目录和环境变量。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::process::{Child, Command};
use tokio::sync::Mutex;

/// Shell 会话状态快照
#[derive(Debug, Clone)]
pub struct ShellState {
    /// 当前工作目录
    pub cwd: String,
    /// 环境变量
    pub env: HashMap<String, String>,
    /// 是否活跃
    pub alive: bool,
    /// 执行的命令数
    pub command_count: u64,
    /// 总执行时间（毫秒）
    pub total_duration_ms: u64,
    /// 会话 ID
    pub session_id: String,
    /// Shell 类型
    pub shell: String,
}

/// 命令历史条目
#[derive(Debug, Clone)]
pub struct CommandHistoryEntry {
    /// 执行的命令
    pub command: String,
    /// 退出码
    pub exit_code: i32,
    /// 执行耗时（毫秒）
    pub duration_ms: u64,
    /// 执行时的工作目录
    pub cwd: String,
    /// 时间戳
    pub timestamp: std::time::Instant,
}

/// 持久化 Shell 会话
pub struct PersistentShell {
    /// Shell 进程
    child: Arc<Mutex<Option<Child>>>,
    /// 当前工作目录
    cwd: Arc<Mutex<PathBuf>>,
    /// 环境变量
    env: Arc<Mutex<HashMap<String, String>>>,
    /// 会话 ID
    session_id: String,
    /// Shell 类型
    shell: String,
    /// 是否活跃
    alive: Arc<Mutex<bool>>,
    /// 执行的命令计数
    command_count: Arc<Mutex<u64>>,
    /// 总执行时间（毫秒）
    total_duration_ms: Arc<Mutex<u64>>,
    /// 命令历史
    history: Arc<Mutex<Vec<CommandHistoryEntry>>>,
    /// 最大历史条目数
    max_history: usize,
}

/// Shell 命令执行结果
#[derive(Debug, Clone)]
pub struct ShellResult {
    /// 标准输出
    pub stdout: String,
    /// 标准错误
    pub stderr: String,
    /// 退出码
    pub exit_code: i32,
    /// 执行时的工作目录
    pub cwd: String,
    /// 执行耗时（毫秒）
    pub duration_ms: u64,
}

impl PersistentShell {
    /// 创建新的持久化 Shell
    pub fn new(cwd: &str) -> Self {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".to_string());
        Self {
            child: Arc::new(Mutex::new(None)),
            cwd: Arc::new(Mutex::new(PathBuf::from(cwd))),
            env: Arc::new(Mutex::new(HashMap::new())),
            session_id: format!("shell-{}", std::process::id()),
            shell,
            alive: Arc::new(Mutex::new(false)),
            command_count: Arc::new(Mutex::new(0)),
            total_duration_ms: Arc::new(Mutex::new(0)),
            history: Arc::new(Mutex::new(Vec::new())),
            max_history: 100,
        }
    }

    /// 使用自定义 Shell 路径创建
    pub fn with_shell(cwd: &str, shell: &str) -> Self {
        Self {
            child: Arc::new(Mutex::new(None)),
            cwd: Arc::new(Mutex::new(PathBuf::from(cwd))),
            env: Arc::new(Mutex::new(HashMap::new())),
            session_id: format!("shell-{}", std::process::id()),
            shell: shell.to_string(),
            alive: Arc::new(Mutex::new(false)),
            command_count: Arc::new(Mutex::new(0)),
            total_duration_ms: Arc::new(Mutex::new(0)),
            history: Arc::new(Mutex::new(Vec::new())),
            max_history: 100,
        }
    }

    /// 使用自定义历史容量创建
    pub fn with_history_capacity(cwd: &str, max_history: usize) -> Self {
        let mut shell = Self::new(cwd);
        shell.max_history = max_history;
        shell
    }

    /// 启动 Shell 进程
    pub async fn start(&self) -> anyhow::Result<()> {
        let cwd = self.cwd.lock().await.clone();

        if !cwd.exists() {
            anyhow::bail!("工作目录不存在: {}", cwd.display());
        }

        let child = Command::new(&self.shell)
            .arg("-l")
            .current_dir(&cwd)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()?;

        *self.child.lock().await = Some(child);
        *self.alive.lock().await = true;

        tracing::debug!("持久化 Shell 已启动: {}", self.session_id);
        Ok(())
    }

    /// 执行命令
    pub async fn execute(&self, command: &str, timeout_ms: u64) -> anyhow::Result<ShellResult> {
        let start = std::time::Instant::now();

        let cwd = self.cwd.lock().await.clone();
        let env = self.env.lock().await.clone();

        let mut cmd = Command::new(&self.shell);
        cmd.args(["-c", command]).current_dir(&cwd);

        // 注入环境变量
        for (k, v) in &env {
            cmd.env(k, v);
        }

        let output = tokio::time::timeout(
            std::time::Duration::from_millis(timeout_ms),
            cmd.output(),
        )
        .await
        .map_err(|_| anyhow::anyhow!("命令超时 ({}ms): {}", timeout_ms, command))??;

        let result = ShellResult {
            stdout: String::from_utf8_lossy(&output.stdout).to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).to_string(),
            exit_code: output.status.code().unwrap_or(-1),
            cwd: cwd.to_string_lossy().to_string(),
            duration_ms: start.elapsed().as_millis() as u64,
        };

        // 追踪 cd 命令
        self.track_cwd_change(command).await;

        // 追踪 export 命令
        self.track_env_change(command).await;

        // 追踪 unset 命令
        self.track_unset_change(command).await;

        // 更新统计
        *self.command_count.lock().await += 1;
        *self.total_duration_ms.lock().await += result.duration_ms;

        // 记录历史
        let entry = CommandHistoryEntry {
            command: command.to_string(),
            exit_code: result.exit_code,
            duration_ms: result.duration_ms,
            cwd: result.cwd.clone(),
            timestamp: start,
        };
        let mut history = self.history.lock().await;
        if history.len() >= self.max_history {
            history.remove(0);
        }
        history.push(entry);

        Ok(result)
    }

    /// 执行命令并合并 stdout+stderr
    pub async fn execute_combined(&self, command: &str, timeout_ms: u64) -> anyhow::Result<ShellResult> {
        let result = self.execute(command, timeout_ms).await?;
        let combined = if result.stderr.is_empty() {
            result.stdout.clone()
        } else if result.stdout.is_empty() {
            result.stderr.clone()
        } else {
            format!("{}\n{}", result.stdout, result.stderr)
        };
        Ok(ShellResult {
            stdout: combined,
            stderr: String::new(),
            ..result
        })
    }

    /// 追踪工作目录变更
    async fn track_cwd_change(&self, command: &str) {
        let trimmed = command.trim();

        // 处理简单的 cd 命令
        let cd_arg = if let Some(dir) = trimmed.strip_prefix("cd ") {
            Some(dir.trim().trim_matches('"').trim_matches('\''))
        } else if trimmed == "cd" {
            // 裸 cd 回到 HOME
            if let Ok(home) = std::env::var("HOME") {
                let mut cwd = self.cwd.lock().await;
                *cwd = PathBuf::from(home);
            }
            return;
        } else {
            None
        };

        if let Some(dir) = cd_arg {
            // 处理命令中 && 或 ; 后面的部分
            let dir = dir.split("&&").next().unwrap_or(dir);
            let dir = dir.split(';').next().unwrap_or(dir).trim();

            if dir.is_empty() {
                return;
            }

            let mut cwd = self.cwd.lock().await;

            if dir.starts_with('/') {
                *cwd = PathBuf::from(dir);
            } else if dir == "~" {
                if let Ok(home) = std::env::var("HOME") {
                    *cwd = PathBuf::from(home);
                }
            } else if dir.starts_with("~/") {
                if let Ok(home) = std::env::var("HOME") {
                    *cwd = PathBuf::from(home).join(&dir[2..]);
                }
            } else if dir == ".." {
                if let Some(parent) = cwd.parent() {
                    *cwd = parent.to_path_buf();
                }
            } else if dir.starts_with("../") {
                if let Some(parent) = cwd.parent() {
                    *cwd = parent.join(&dir[3..]);
                }
            } else if dir == "-" {
                // 不处理 cd - ，因为无法追踪 OLDPWD
            } else {
                let new = cwd.join(dir);
                *cwd = new;
            }
        }
    }

    /// 追踪环境变量变更
    async fn track_env_change(&self, command: &str) {
        let trimmed = command.trim();

        if let Some(rest) = trimmed.strip_prefix("export ") {
            // 解析 export KEY=VALUE
            if let Some(eq_pos) = rest.find('=') {
                let key = rest[..eq_pos].trim();
                let value = rest[eq_pos + 1..].trim().trim_matches('"').trim_matches('\'');
                // 过滤掉后续的 && 或 ;
                let value = value.split("&&").next().unwrap_or(value);
                let value = value.split(';').next().unwrap_or(value).trim();
                self.env
                    .lock()
                    .await
                    .insert(key.to_string(), value.to_string());
            }
        }
    }

    /// 追踪 unset 命令移除环境变量
    async fn track_unset_change(&self, command: &str) {
        let trimmed = command.trim();
        if let Some(rest) = trimmed.strip_prefix("unset ") {
            let key = rest.split_whitespace().next().unwrap_or("").trim();
            if !key.is_empty() {
                self.env.lock().await.remove(key);
            }
        }
    }

    /// 获取完整的会话状态快照
    pub async fn state(&self) -> ShellState {
        ShellState {
            cwd: self.cwd().await,
            env: self.env_vars().await,
            alive: self.is_alive().await,
            command_count: *self.command_count.lock().await,
            total_duration_ms: *self.total_duration_ms.lock().await,
            session_id: self.session_id.clone(),
            shell: self.shell.clone(),
        }
    }

    /// 获取命令历史
    pub async fn history(&self) -> Vec<CommandHistoryEntry> {
        self.history.lock().await.clone()
    }

    /// 获取最近 N 条命令历史
    pub async fn recent_history(&self, n: usize) -> Vec<CommandHistoryEntry> {
        let history = self.history.lock().await;
        let start = history.len().saturating_sub(n);
        history[start..].to_vec()
    }

    /// 清空命令历史
    pub async fn clear_history(&self) {
        self.history.lock().await.clear();
    }

    /// 获取已执行命令数
    pub async fn command_count(&self) -> u64 {
        *self.command_count.lock().await
    }

    /// 获取总执行时间（毫秒）
    pub async fn total_duration_ms(&self) -> u64 {
        *self.total_duration_ms.lock().await
    }

    /// 批量设置环境变量
    pub async fn set_env_bulk(&self, vars: &HashMap<String, String>) {
        let mut env = self.env.lock().await;
        for (k, v) in vars {
            env.insert(k.clone(), v.clone());
        }
    }

    /// 清空所有自定义环境变量
    pub async fn clear_env(&self) {
        self.env.lock().await.clear();
    }

    /// 获取当前工作目录
    pub async fn cwd(&self) -> String {
        self.cwd.lock().await.to_string_lossy().to_string()
    }

    /// 设置工作目录
    pub async fn set_cwd(&self, cwd: &str) {
        *self.cwd.lock().await = PathBuf::from(cwd);
    }

    /// 获取环境变量
    pub async fn get_env(&self, key: &str) -> Option<String> {
        self.env.lock().await.get(key).cloned()
    }

    /// 设置环境变量
    pub async fn set_env(&self, key: &str, value: &str) {
        self.env
            .lock()
            .await
            .insert(key.to_string(), value.to_string());
    }

    /// 删除环境变量
    pub async fn remove_env(&self, key: &str) -> Option<String> {
        self.env.lock().await.remove(key)
    }

    /// 获取所有环境变量
    pub async fn env_vars(&self) -> HashMap<String, String> {
        self.env.lock().await.clone()
    }

    /// 是否活跃
    pub async fn is_alive(&self) -> bool {
        *self.alive.lock().await
    }

    /// 关闭 Shell
    pub async fn shutdown(&self) -> anyhow::Result<()> {
        *self.alive.lock().await = false;
        if let Some(mut child) = self.child.lock().await.take() {
            let _ = child.kill().await;
        }
        tracing::debug!("持久化 Shell 已关闭: {}", self.session_id);
        Ok(())
    }

    /// 获取会话 ID
    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// 获取 Shell 类型
    pub fn shell_type(&self) -> &str {
        &self.shell
    }

    /// 重启 Shell 进程
    pub async fn restart(&self) -> anyhow::Result<()> {
        self.shutdown().await?;
        self.start().await?;
        Ok(())
    }

    /// Execute a command with output buffering/truncation
    pub async fn execute_buffered(
        &self,
        command: &str,
        timeout_ms: u64,
        buffer_config: &OutputBufferConfig,
    ) -> anyhow::Result<ShellResult> {
        let mut result = self.execute(command, timeout_ms).await?;
        result.stdout = buffer_config.truncate(&result.stdout);
        result.stderr = buffer_config.truncate(&result.stderr);
        Ok(result)
    }

    /// Execute a command in the background, returning a handle
    pub async fn execute_background(
        &self,
        command: String,
        timeout_ms: u64,
    ) -> BackgroundCommand {
        let completed = Arc::new(Mutex::new(false));
        let result_slot = Arc::new(Mutex::new(None));

        let completed_clone = completed.clone();
        let result_clone = result_slot.clone();
        let shell_path = self.shell.clone();
        let cwd = self.cwd.lock().await.clone();
        let env = self.env.lock().await.clone();
        let cmd_clone = command.clone();

        tokio::spawn(async move {
            let mut cmd = Command::new(&shell_path);
            cmd.args(["-c", &cmd_clone]).current_dir(&cwd);
            for (k, v) in &env {
                cmd.env(k, v);
            }

            let output = tokio::time::timeout(
                std::time::Duration::from_millis(timeout_ms),
                cmd.output(),
            ).await;

            let shell_result = match output {
                Ok(Ok(out)) => ShellResult {
                    stdout: String::from_utf8_lossy(&out.stdout).to_string(),
                    stderr: String::from_utf8_lossy(&out.stderr).to_string(),
                    exit_code: out.status.code().unwrap_or(-1),
                    cwd: cwd.to_string_lossy().to_string(),
                    duration_ms: 0,
                },
                _ => ShellResult {
                    stdout: String::new(),
                    stderr: "Command timed out or failed".to_string(),
                    exit_code: -1,
                    cwd: cwd.to_string_lossy().to_string(),
                    duration_ms: timeout_ms,
                },
            };

            *result_clone.lock().await = Some(shell_result);
            *completed_clone.lock().await = true;
        });

        BackgroundCommand {
            command,
            completed,
            result: result_slot,
            started_at: std::time::Instant::now(),
        }
    }

    /// Get the last N commands with their exit codes
    pub async fn last_commands_summary(&self, n: usize) -> Vec<(String, i32)> {
        let history = self.history.lock().await;
        let start = history.len().saturating_sub(n);
        history[start..]
            .iter()
            .map(|e| (e.command.clone(), e.exit_code))
            .collect()
    }

    /// Get average command execution time in milliseconds
    pub async fn avg_duration_ms(&self) -> f64 {
        let count = *self.command_count.lock().await;
        if count == 0 {
            return 0.0;
        }
        let total = *self.total_duration_ms.lock().await;
        total as f64 / count as f64
    }

    /// Check if the last command was successful (exit code 0)
    pub async fn last_command_succeeded(&self) -> bool {
        let history = self.history.lock().await;
        history.last().map(|e| e.exit_code == 0).unwrap_or(false)
    }

    /// Get failure rate as a percentage (0-100)
    pub async fn failure_rate(&self) -> f64 {
        let history = self.history.lock().await;
        if history.is_empty() {
            return 0.0;
        }
        let failures = history.iter().filter(|e| e.exit_code != 0).count();
        (failures as f64 / history.len() as f64) * 100.0
    }
}

impl Drop for PersistentShell {
    fn drop(&mut self) {
        // 尝试同步清理（尽力而为）
        // 实际的异步清理应在 shutdown() 中完成
        tracing::debug!("PersistentShell 被丢弃: {}", self.session_id);
    }
}

/// Output buffer configuration
#[derive(Debug, Clone)]
pub struct OutputBufferConfig {
    /// Maximum total output size in bytes
    pub max_size: usize,
    /// Whether to keep head or tail when truncating
    pub keep_tail: bool,
    /// Truncation message
    pub truncation_msg: String,
}

impl Default for OutputBufferConfig {
    fn default() -> Self {
        Self {
            max_size: 512 * 1024, // 512KB
            keep_tail: true,
            truncation_msg: "[... output truncated ...]".to_string(),
        }
    }
}

impl OutputBufferConfig {
    /// Create a new config with a custom size limit
    pub fn with_max_size(max_size: usize) -> Self {
        Self {
            max_size,
            ..Default::default()
        }
    }

    /// Apply truncation to output if it exceeds the limit
    pub fn truncate(&self, output: &str) -> String {
        if output.len() <= self.max_size {
            return output.to_string();
        }

        if self.keep_tail {
            let start = output.len() - self.max_size;
            // Find a newline boundary to avoid cutting mid-line
            let actual_start = output[start..].find('\n').map(|p| start + p + 1).unwrap_or(start);
            format!("{}\n{}", self.truncation_msg, &output[actual_start..])
        } else {
            let end = self.max_size;
            let actual_end = output[..end].rfind('\n').unwrap_or(end);
            format!("{}\n{}", &output[..actual_end], self.truncation_msg)
        }
    }
}

/// Background command handle
#[derive(Debug)]
pub struct BackgroundCommand {
    /// Command string
    pub command: String,
    /// Whether the command has completed
    pub completed: Arc<Mutex<bool>>,
    /// Result (populated on completion)
    pub result: Arc<Mutex<Option<ShellResult>>>,
    /// Start time
    pub started_at: std::time::Instant,
}

impl BackgroundCommand {
    /// Check if the command has completed
    pub async fn is_completed(&self) -> bool {
        *self.completed.lock().await
    }

    /// Get the result if completed
    pub async fn get_result(&self) -> Option<ShellResult> {
        self.result.lock().await.clone()
    }

    /// Get elapsed time since start
    pub fn elapsed(&self) -> std::time::Duration {
        self.started_at.elapsed()
    }
}

/// Signal type for forwarding to child processes
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellSignal {
    /// SIGINT (Ctrl+C)
    Interrupt,
    /// SIGTERM
    Terminate,
    /// SIGHUP
    Hangup,
}

impl ShellSignal {
    /// Get the signal name
    pub fn name(&self) -> &'static str {
        match self {
            ShellSignal::Interrupt => "SIGINT",
            ShellSignal::Terminate => "SIGTERM",
            ShellSignal::Hangup => "SIGHUP",
        }
    }

    /// Get the numeric signal value (unix)
    #[cfg(unix)]
    pub fn as_i32(&self) -> i32 {
        match self {
            ShellSignal::Interrupt => 2,
            ShellSignal::Terminate => 15,
            ShellSignal::Hangup => 1,
        }
    }
}

/// Session timeout configuration
#[derive(Debug, Clone)]
pub struct SessionTimeout {
    /// Maximum idle time before cleanup (in seconds)
    pub idle_timeout_secs: u64,
    /// Maximum total session lifetime (in seconds, 0 = unlimited)
    pub max_lifetime_secs: u64,
}

impl Default for SessionTimeout {
    fn default() -> Self {
        Self {
            idle_timeout_secs: 3600, // 1 hour
            max_lifetime_secs: 0,    // unlimited
        }
    }
}

impl SessionTimeout {
    /// Create a timeout with custom idle period
    pub fn with_idle(secs: u64) -> Self {
        Self {
            idle_timeout_secs: secs,
            ..Default::default()
        }
    }

    /// Check if a session should be considered timed out
    pub fn is_timed_out(&self, last_activity: std::time::Instant, created_at: std::time::Instant) -> bool {
        let idle = last_activity.elapsed().as_secs();
        if idle > self.idle_timeout_secs {
            return true;
        }
        if self.max_lifetime_secs > 0 {
            let lifetime = created_at.elapsed().as_secs();
            if lifetime > self.max_lifetime_secs {
                return true;
            }
        }
        false
    }
}

/// 持久化 Shell 池
///
/// 管理多个命名的持久化 Shell 会话
pub struct ShellPool {
    /// Shell 会话映射
    shells: Arc<Mutex<HashMap<String, Arc<PersistentShell>>>>,
    /// 默认工作目录
    default_cwd: String,
}

impl ShellPool {
    /// 创建新的 Shell 池
    pub fn new(default_cwd: &str) -> Self {
        Self {
            shells: Arc::new(Mutex::new(HashMap::new())),
            default_cwd: default_cwd.to_string(),
        }
    }

    /// 获取或创建 Shell 会话
    pub async fn get_or_create(&self, name: &str) -> Arc<PersistentShell> {
        let mut shells = self.shells.lock().await;
        if let Some(shell) = shells.get(name) {
            return shell.clone();
        }

        let shell = Arc::new(PersistentShell::new(&self.default_cwd));
        shells.insert(name.to_string(), shell.clone());
        shell
    }

    /// 移除 Shell 会话
    pub async fn remove(&self, name: &str) -> Option<Arc<PersistentShell>> {
        let mut shells = self.shells.lock().await;
        if let Some(shell) = shells.remove(name) {
            let _ = shell.shutdown().await;
            Some(shell)
        } else {
            None
        }
    }

    /// 列出所有会话名称
    pub async fn list(&self) -> Vec<String> {
        self.shells.lock().await.keys().cloned().collect()
    }

    /// 关闭所有会话
    pub async fn shutdown_all(&self) {
        let mut shells = self.shells.lock().await;
        for (_, shell) in shells.drain() {
            let _ = shell.shutdown().await;
        }
    }

    /// 活跃会话数
    pub async fn active_count(&self) -> usize {
        let shells = self.shells.lock().await;
        let mut count = 0;
        for shell in shells.values() {
            if shell.is_alive().await {
                count += 1;
            }
        }
        count
    }

    /// 总会话数（含非活跃）
    pub async fn total_count(&self) -> usize {
        self.shells.lock().await.len()
    }

    /// 获取所有会话的状态快照
    pub async fn all_states(&self) -> Vec<(String, ShellState)> {
        let shells = self.shells.lock().await;
        let mut states = Vec::new();
        for (name, shell) in shells.iter() {
            states.push((name.clone(), shell.state().await));
        }
        states
    }

    /// 检查会话是否存在
    pub async fn contains(&self, name: &str) -> bool {
        self.shells.lock().await.contains_key(name)
    }

    /// 获取已有 Shell 会话（不自动创建）
    pub async fn get(&self, name: &str) -> Option<Arc<PersistentShell>> {
        self.shells.lock().await.get(name).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_new_shell() {
        let shell = PersistentShell::new("/tmp");
        assert_eq!(shell.cwd().await, "/tmp");
        assert!(!shell.is_alive().await);
    }

    #[tokio::test]
    async fn test_execute_simple_command() {
        let shell = PersistentShell::new("/tmp");
        let result = shell.execute("echo hello", 5000).await.unwrap();
        assert_eq!(result.stdout.trim(), "hello");
        assert_eq!(result.exit_code, 0);
    }

    #[tokio::test]
    async fn test_execute_with_error() {
        let shell = PersistentShell::new("/tmp");
        let result = shell.execute("false", 5000).await.unwrap();
        assert_ne!(result.exit_code, 0);
    }

    #[tokio::test]
    async fn test_track_cd_absolute() {
        let shell = PersistentShell::new("/tmp");
        shell.track_cwd_change("cd /usr").await;
        assert_eq!(shell.cwd().await, "/usr");
    }

    #[tokio::test]
    async fn test_track_cd_parent() {
        let shell = PersistentShell::new("/usr/local");
        shell.track_cwd_change("cd ..").await;
        assert_eq!(shell.cwd().await, "/usr");
    }

    #[tokio::test]
    async fn test_track_cd_relative() {
        let shell = PersistentShell::new("/usr");
        shell.track_cwd_change("cd local").await;
        assert_eq!(shell.cwd().await, "/usr/local");
    }

    #[tokio::test]
    async fn test_track_cd_home() {
        let shell = PersistentShell::new("/tmp");
        shell.track_cwd_change("cd ~").await;
        if let Ok(home) = std::env::var("HOME") {
            assert_eq!(shell.cwd().await, home);
        }
    }

    #[tokio::test]
    async fn test_track_cd_with_chain() {
        let shell = PersistentShell::new("/tmp");
        shell.track_cwd_change("cd /usr && ls").await;
        assert_eq!(shell.cwd().await, "/usr");
    }

    #[tokio::test]
    async fn test_execute_timeout() {
        let shell = PersistentShell::new("/tmp");
        let result = shell.execute("sleep 10", 100).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_session_id() {
        let shell = PersistentShell::new("/tmp");
        assert!(shell.session_id().starts_with("shell-"));
    }

    #[tokio::test]
    async fn test_duration_tracked() {
        let shell = PersistentShell::new("/tmp");
        let result = shell.execute("echo fast", 5000).await.unwrap();
        assert!(result.duration_ms < 5000);
    }

    #[tokio::test]
    async fn test_env_tracking() {
        let shell = PersistentShell::new("/tmp");
        shell.track_env_change("export FOO=bar").await;
        assert_eq!(shell.get_env("FOO").await, Some("bar".to_string()));
    }

    #[tokio::test]
    async fn test_set_env() {
        let shell = PersistentShell::new("/tmp");
        shell.set_env("KEY", "value").await;
        assert_eq!(shell.get_env("KEY").await, Some("value".to_string()));
    }

    #[tokio::test]
    async fn test_remove_env() {
        let shell = PersistentShell::new("/tmp");
        shell.set_env("KEY", "value").await;
        let removed = shell.remove_env("KEY").await;
        assert_eq!(removed, Some("value".to_string()));
        assert_eq!(shell.get_env("KEY").await, None);
    }

    #[tokio::test]
    async fn test_set_cwd() {
        let shell = PersistentShell::new("/tmp");
        shell.set_cwd("/usr").await;
        assert_eq!(shell.cwd().await, "/usr");
    }

    #[tokio::test]
    async fn test_shell_type() {
        let shell = PersistentShell::with_shell("/tmp", "/bin/sh");
        assert_eq!(shell.shell_type(), "/bin/sh");
    }

    #[tokio::test]
    async fn test_shell_pool_create() {
        let pool = ShellPool::new("/tmp");
        let shell = pool.get_or_create("test").await;
        assert_eq!(shell.cwd().await, "/tmp");
    }

    #[tokio::test]
    async fn test_shell_pool_list() {
        let pool = ShellPool::new("/tmp");
        let _ = pool.get_or_create("a").await;
        let _ = pool.get_or_create("b").await;
        let names = pool.list().await;
        assert_eq!(names.len(), 2);
    }

    #[tokio::test]
    async fn test_shell_pool_remove() {
        let pool = ShellPool::new("/tmp");
        let _ = pool.get_or_create("test").await;
        let removed = pool.remove("test").await;
        assert!(removed.is_some());
        let names = pool.list().await;
        assert!(names.is_empty());
    }

    #[tokio::test]
    async fn test_shell_pool_shutdown_all() {
        let pool = ShellPool::new("/tmp");
        let _ = pool.get_or_create("a").await;
        let _ = pool.get_or_create("b").await;
        pool.shutdown_all().await;
        assert!(pool.list().await.is_empty());
    }

    #[tokio::test]
    async fn test_command_count_tracking() {
        let shell = PersistentShell::new("/tmp");
        assert_eq!(shell.command_count().await, 0);
        let _ = shell.execute("echo a", 5000).await.unwrap();
        assert_eq!(shell.command_count().await, 1);
        let _ = shell.execute("echo b", 5000).await.unwrap();
        assert_eq!(shell.command_count().await, 2);
    }

    #[tokio::test]
    async fn test_total_duration_tracking() {
        let shell = PersistentShell::new("/tmp");
        let _ = shell.execute("echo fast", 5000).await.unwrap();
        assert!(shell.total_duration_ms().await > 0);
    }

    #[tokio::test]
    async fn test_history_tracking() {
        let shell = PersistentShell::new("/tmp");
        let _ = shell.execute("echo one", 5000).await.unwrap();
        let _ = shell.execute("echo two", 5000).await.unwrap();
        let hist = shell.history().await;
        assert_eq!(hist.len(), 2);
        assert_eq!(hist[0].command, "echo one");
        assert_eq!(hist[1].command, "echo two");
    }

    #[tokio::test]
    async fn test_recent_history() {
        let shell = PersistentShell::new("/tmp");
        let _ = shell.execute("echo a", 5000).await.unwrap();
        let _ = shell.execute("echo b", 5000).await.unwrap();
        let _ = shell.execute("echo c", 5000).await.unwrap();
        let recent = shell.recent_history(2).await;
        assert_eq!(recent.len(), 2);
        assert_eq!(recent[0].command, "echo b");
        assert_eq!(recent[1].command, "echo c");
    }

    #[tokio::test]
    async fn test_clear_history() {
        let shell = PersistentShell::new("/tmp");
        let _ = shell.execute("echo a", 5000).await.unwrap();
        shell.clear_history().await;
        assert!(shell.history().await.is_empty());
    }

    #[tokio::test]
    async fn test_history_capacity_limit() {
        let shell = PersistentShell::with_history_capacity("/tmp", 3);
        for i in 0..5 {
            let _ = shell.execute(&format!("echo {}", i), 5000).await.unwrap();
        }
        let hist = shell.history().await;
        assert_eq!(hist.len(), 3);
        // Should contain the last 3 commands
        assert_eq!(hist[0].command, "echo 2");
        assert_eq!(hist[2].command, "echo 4");
    }

    #[tokio::test]
    async fn test_state_snapshot() {
        let shell = PersistentShell::new("/tmp");
        shell.set_env("FOO", "bar").await;
        let _ = shell.execute("echo x", 5000).await.unwrap();
        let state = shell.state().await;
        assert_eq!(state.cwd, "/tmp");
        assert_eq!(state.env.get("FOO"), Some(&"bar".to_string()));
        assert_eq!(state.command_count, 1);
        assert!(state.session_id.starts_with("shell-"));
    }

    #[tokio::test]
    async fn test_execute_combined() {
        let shell = PersistentShell::new("/tmp");
        let result = shell.execute_combined("echo hello", 5000).await.unwrap();
        assert!(result.stdout.contains("hello"));
        assert!(result.stderr.is_empty());
    }

    #[tokio::test]
    async fn test_track_unset() {
        let shell = PersistentShell::new("/tmp");
        shell.set_env("FOO", "bar").await;
        shell.track_unset_change("unset FOO").await;
        assert_eq!(shell.get_env("FOO").await, None);
    }

    #[tokio::test]
    async fn test_set_env_bulk() {
        let shell = PersistentShell::new("/tmp");
        let mut vars = HashMap::new();
        vars.insert("A".to_string(), "1".to_string());
        vars.insert("B".to_string(), "2".to_string());
        shell.set_env_bulk(&vars).await;
        assert_eq!(shell.get_env("A").await, Some("1".to_string()));
        assert_eq!(shell.get_env("B").await, Some("2".to_string()));
    }

    #[tokio::test]
    async fn test_clear_env() {
        let shell = PersistentShell::new("/tmp");
        shell.set_env("FOO", "bar").await;
        shell.clear_env().await;
        assert!(shell.env_vars().await.is_empty());
    }

    #[tokio::test]
    async fn test_shell_pool_contains() {
        let pool = ShellPool::new("/tmp");
        let _ = pool.get_or_create("test").await;
        assert!(pool.contains("test").await);
        assert!(!pool.contains("missing").await);
    }

    #[tokio::test]
    async fn test_shell_pool_get() {
        let pool = ShellPool::new("/tmp");
        assert!(pool.get("missing").await.is_none());
        let _ = pool.get_or_create("test").await;
        assert!(pool.get("test").await.is_some());
    }

    #[tokio::test]
    async fn test_shell_pool_total_count() {
        let pool = ShellPool::new("/tmp");
        let _ = pool.get_or_create("a").await;
        let _ = pool.get_or_create("b").await;
        assert_eq!(pool.total_count().await, 2);
    }

    #[tokio::test]
    async fn test_shell_pool_all_states() {
        let pool = ShellPool::new("/tmp");
        let _ = pool.get_or_create("s1").await;
        let states = pool.all_states().await;
        assert_eq!(states.len(), 1);
        assert_eq!(states[0].0, "s1");
    }

    #[tokio::test]
    async fn test_cd_with_semicolon() {
        let shell = PersistentShell::new("/tmp");
        shell.track_cwd_change("cd /var; echo done").await;
        assert_eq!(shell.cwd().await, "/var");
    }

    #[tokio::test]
    async fn test_track_cd_home_subpath() {
        let shell = PersistentShell::new("/tmp");
        shell.track_cwd_change("cd ~/Documents").await;
        if let Ok(home) = std::env::var("HOME") {
            let expected = format!("{}/Documents", home);
            assert_eq!(shell.cwd().await, expected);
        }
    }

    #[tokio::test]
    async fn test_track_cd_parent_subpath() {
        let shell = PersistentShell::new("/usr/local/bin");
        shell.track_cwd_change("cd ../lib").await;
        assert_eq!(shell.cwd().await, "/usr/local/lib");
    }

    #[tokio::test]
    async fn test_track_export_with_quotes() {
        let shell = PersistentShell::new("/tmp");
        shell.track_env_change("export PATH=\"/usr/bin\"").await;
        assert_eq!(shell.get_env("PATH").await, Some("/usr/bin".to_string()));
    }

    #[tokio::test]
    async fn test_track_export_with_chain() {
        let shell = PersistentShell::new("/tmp");
        shell.track_env_change("export FOO=bar && echo done").await;
        assert_eq!(shell.get_env("FOO").await, Some("bar".to_string()));
    }

    // ── Output buffer config ──

    #[test]
    fn test_output_buffer_config_default() {
        let config = OutputBufferConfig::default();
        assert_eq!(config.max_size, 512 * 1024);
        assert!(config.keep_tail);
    }

    #[test]
    fn test_output_buffer_config_with_max_size() {
        let config = OutputBufferConfig::with_max_size(1024);
        assert_eq!(config.max_size, 1024);
    }

    #[test]
    fn test_output_buffer_truncate_no_truncation() {
        let config = OutputBufferConfig::with_max_size(100);
        let output = "short";
        assert_eq!(config.truncate(output), "short");
    }

    #[test]
    fn test_output_buffer_truncate_keep_tail() {
        let config = OutputBufferConfig {
            max_size: 20,
            keep_tail: true,
            truncation_msg: "[truncated]".to_string(),
        };
        let output = "line1\nline2\nline3\nline4\nline5\nline6\nline7\nline8\nline9\nline10";
        let truncated = config.truncate(output);
        assert!(truncated.starts_with("[truncated]"));
        assert!(truncated.contains("line10"));
    }

    #[test]
    fn test_output_buffer_truncate_keep_head() {
        let config = OutputBufferConfig {
            max_size: 20,
            keep_tail: false,
            truncation_msg: "[truncated]".to_string(),
        };
        let output = "line1\nline2\nline3\nline4\nline5\nline6\nline7";
        let truncated = config.truncate(output);
        assert!(truncated.contains("line1"));
        assert!(truncated.ends_with("[truncated]"));
    }

    // ── Shell signal ──

    #[test]
    fn test_shell_signal_name() {
        assert_eq!(ShellSignal::Interrupt.name(), "SIGINT");
        assert_eq!(ShellSignal::Terminate.name(), "SIGTERM");
        assert_eq!(ShellSignal::Hangup.name(), "SIGHUP");
    }

    #[cfg(unix)]
    #[test]
    fn test_shell_signal_as_i32() {
        assert_eq!(ShellSignal::Interrupt.as_i32(), 2);
        assert_eq!(ShellSignal::Terminate.as_i32(), 15);
        assert_eq!(ShellSignal::Hangup.as_i32(), 1);
    }

    // ── Session timeout ──

    #[test]
    fn test_session_timeout_default() {
        let timeout = SessionTimeout::default();
        assert_eq!(timeout.idle_timeout_secs, 3600);
        assert_eq!(timeout.max_lifetime_secs, 0);
    }

    #[test]
    fn test_session_timeout_with_idle() {
        let timeout = SessionTimeout::with_idle(300);
        assert_eq!(timeout.idle_timeout_secs, 300);
    }

    #[test]
    fn test_session_timeout_not_timed_out() {
        let timeout = SessionTimeout::with_idle(3600);
        let now = std::time::Instant::now();
        assert!(!timeout.is_timed_out(now, now));
    }

    #[test]
    fn test_session_timeout_max_lifetime() {
        let timeout = SessionTimeout {
            idle_timeout_secs: 3600,
            max_lifetime_secs: 1, // 1 second
        };
        // Created a long time ago
        let created = std::time::Instant::now() - std::time::Duration::from_secs(10);
        let last_activity = std::time::Instant::now();
        assert!(timeout.is_timed_out(last_activity, created));
    }

    // ── Background command ──

    #[tokio::test]
    async fn test_background_command_completion() {
        let shell = PersistentShell::new("/tmp");
        let bg = shell.execute_background("echo bg_test".to_string(), 5000).await;
        // Wait a moment for completion
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        assert!(bg.is_completed().await);
        let result = bg.get_result().await.unwrap();
        assert!(result.stdout.contains("bg_test"));
    }

    #[tokio::test]
    async fn test_background_command_elapsed() {
        let shell = PersistentShell::new("/tmp");
        let bg = shell.execute_background("echo fast".to_string(), 5000).await;
        assert!(bg.elapsed().as_millis() < 5000);
    }

    // ── Buffered execution ──

    #[tokio::test]
    async fn test_execute_buffered() {
        let shell = PersistentShell::new("/tmp");
        let config = OutputBufferConfig::with_max_size(1024 * 1024);
        let result = shell.execute_buffered("echo buffered", 5000, &config).await.unwrap();
        assert!(result.stdout.contains("buffered"));
    }

    // ── Statistics methods ──

    #[tokio::test]
    async fn test_last_commands_summary() {
        let shell = PersistentShell::new("/tmp");
        let _ = shell.execute("echo a", 5000).await.unwrap();
        let _ = shell.execute("false", 5000).await.unwrap();
        let summary = shell.last_commands_summary(2).await;
        assert_eq!(summary.len(), 2);
        assert_eq!(summary[0].0, "echo a");
        assert_eq!(summary[0].1, 0);
        assert_ne!(summary[1].1, 0);
    }

    #[tokio::test]
    async fn test_avg_duration_ms() {
        let shell = PersistentShell::new("/tmp");
        assert_eq!(shell.avg_duration_ms().await, 0.0);
        let _ = shell.execute("echo x", 5000).await.unwrap();
        assert!(shell.avg_duration_ms().await > 0.0);
    }

    #[tokio::test]
    async fn test_last_command_succeeded() {
        let shell = PersistentShell::new("/tmp");
        assert!(!shell.last_command_succeeded().await); // no commands
        let _ = shell.execute("echo ok", 5000).await.unwrap();
        assert!(shell.last_command_succeeded().await);
        let _ = shell.execute("false", 5000).await.unwrap();
        assert!(!shell.last_command_succeeded().await);
    }

    #[tokio::test]
    async fn test_failure_rate() {
        let shell = PersistentShell::new("/tmp");
        assert_eq!(shell.failure_rate().await, 0.0);
        let _ = shell.execute("echo ok", 5000).await.unwrap();
        let _ = shell.execute("false", 5000).await.unwrap();
        let rate = shell.failure_rate().await;
        assert!((rate - 50.0).abs() < 0.1);
    }

    #[tokio::test]
    async fn test_last_commands_summary_empty() {
        let shell = PersistentShell::new("/tmp");
        let summary = shell.last_commands_summary(5).await;
        assert!(summary.is_empty());
    }
}
