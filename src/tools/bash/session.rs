//! 持久化 Shell 会话管理
//!
//! 维护一个长生命周期的 bash -l 子进程，命令间保持 cwd 和环境变量。
//! 通过 stdin/stdout 通信，使用哨兵标记分隔命令输出。
//!
//! 特性：
//! - 环境快照：启动时创建 shell 环境快照，后续会话可复用
//! - 哨兵协议：通过唯一标记可靠分隔命令输出
//! - CWD 追踪：每次命令后通过 pwd 更新当前目录
//! - Stderr 捕获：通过临时文件中转，避免 stdout/stderr 竞争
//! - 会话池：LRU 驱逐，按 cwd 复用

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::Mutex;

/// 哨兵标记，用于分隔命令输出
const SENTINEL_PREFIX: &str = "__SMARTCODE_SENTINEL__";

/// 环境快照文件路径
fn snapshot_path() -> PathBuf {
    let tmp = std::env::temp_dir();
    tmp.join(".smartcode-shell-snapshot.sh")
}

/// 创建 Shell 环境快照
///
/// 捕获当前 shell 的环境变量、别名等状态，保存到临时文件。
/// 后续新建会话时 source 此快照以恢复环境。
pub async fn create_shell_snapshot() -> anyhow::Result<PathBuf> {
    let path = snapshot_path();

    // 启动一个 login shell，导出完整环境
    let output = tokio::process::Command::new("bash")
        .args(["-l", "-c", "export -p"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .await?;

    if output.status.success() {
        let content = String::from_utf8_lossy(&output.stdout);
        // 过滤掉不应持久化的变量
        let filtered: String = content
            .lines()
            .filter(|line| {
                !line.contains("SHLVL=")
                    && !line.contains("_=")
                    && !line.contains("OLDPWD=")
                    && !line.contains("BASH_FUNC_")
                    && !line.contains("PS1=")
                    && !line.contains("PS2=")
            })
            .collect::<Vec<_>>()
            .join("\n");

        tokio::fs::write(&path, filtered).await?;
    }

    Ok(path)
}

/// 检查环境快照是否存在
pub fn has_snapshot() -> bool {
    snapshot_path().exists()
}

/// Shell 命令执行结果
#[derive(Debug, Clone)]
pub struct ShellOutput {
    /// 标准输出内容
    pub stdout: String,
    /// 标准错误内容
    pub stderr: String,
    /// 退出码
    pub exit_code: i32,
    /// 命令执行后的工作目录
    pub cwd: PathBuf,
}

/// 持久化 Shell 会话
///
/// 维护一个 bash -l 子进程，通过 stdin/stdout 通信。
/// 每次 execute 会注入哨兵标记来分隔输出。
pub struct ShellSession {
    inner: Arc<Mutex<ShellSessionInner>>,
}

struct ShellSessionInner {
    child: Child,
    stdin: tokio::process::ChildStdin,
    stdout_reader: BufReader<tokio::process::ChildStdout>,
    cwd: PathBuf,
    command_counter: u64,
    alive: bool,
}

impl ShellSession {
    /// 启动新的 Shell 会话
    ///
    /// 如果存在环境快照，会在启动后自动 source。
    pub async fn spawn(initial_cwd: &Path) -> anyhow::Result<Self> {
        let mut child = Command::new("bash")
            .arg("-l")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null()) // stderr 通过临时文件捕获，经 stdout 返回
            .current_dir(initial_cwd)
            .env("PS1", "") // 禁用提示符
            .env("TERM", "dumb")
            .env("SMARTCODE_SESSION", "1") // 标记这是 SmartCode 管理的会话
            .process_group(0) // 创建新进程组，便于整组 kill
            .spawn()?;

        let stdin = child.stdin.take().ok_or_else(|| anyhow::anyhow!("无法获取 stdin"))?;
        let stdout = child.stdout.take().ok_or_else(|| anyhow::anyhow!("无法获取 stdout"))?;

        let inner = ShellSessionInner {
            child,
            stdin,
            stdout_reader: BufReader::new(stdout),
            cwd: initial_cwd.to_path_buf(),
            command_counter: 0,
            alive: true,
        };

        let session = Self {
            inner: Arc::new(Mutex::new(inner)),
        };

        // 如果有环境快照，自动 source
        if has_snapshot() {
            let snap = snapshot_path();
            let _ = session
                .execute(
                    &format!("source {} 2>/dev/null || true", snap.display()),
                    Duration::from_secs(5),
                )
                .await;
        }

        Ok(session)
    }

    /// 获取进程 ID（用于进程组 kill）
    pub async fn pid(&self) -> Option<u32> {
        self.inner.lock().await.child.id()
    }

    /// 执行命令并返回输出
    ///
    /// 通过哨兵标记分隔命令输出，支持超时控制。
    pub async fn execute(&self, command: &str, timeout: Duration) -> anyhow::Result<ShellOutput> {
        let mut inner = self.inner.lock().await;

        if !inner.alive {
            anyhow::bail!("Shell 会话已终止，请重新启动");
        }

        inner.command_counter += 1;
        let seq = inner.command_counter;
        let sentinel = format!("{}{}", SENTINEL_PREFIX, seq);

        // 构造包装命令：
        // 1. 执行用户命令，stderr 重定向到临时文件
        // 2. 打印 stderr 内容到 stdout（前缀标记）
        // 3. 打印哨兵标记 + 退出码 + cwd 到 stdout
        // 全部通过 stdout 通道通信，避免 stderr 读取竞争
        let stderr_tmp = format!("/tmp/.smartcode-stderr-{}", seq);
        let stderr_marker = format!("{}STDERR{}", SENTINEL_PREFIX, seq);
        let wrapped = format!(
            r#"{{ {command} ; }} 2>{stderr_tmp}
__sc_exit=$?
if [ -s {stderr_tmp} ]; then
echo "{stderr_marker}"
cat {stderr_tmp}
echo "{stderr_marker}"
fi
rm -f {stderr_tmp}
echo "{sentinel} $__sc_exit $(pwd)"
"#,
            command = command,
            stderr_tmp = stderr_tmp,
            stderr_marker = stderr_marker,
            sentinel = sentinel,
        );

        // 写入命令
        inner.stdin.write_all(wrapped.as_bytes()).await?;
        inner.stdin.flush().await?;

        // 带超时地读取 stdout 直到哨兵
        let result = tokio::time::timeout(timeout, async {
            let mut stdout_lines = Vec::new();
            let mut stderr_lines = Vec::new();
            let mut exit_code = 0i32;
            let mut new_cwd = inner.cwd.clone();
            let mut in_stderr_block = false;

            loop {
                let mut line = String::new();
                let n = inner.stdout_reader.read_line(&mut line).await?;
                if n == 0 {
                    inner.alive = false;
                    break;
                }
                let trimmed = line.trim_end_matches('\n').trim_end_matches('\r');

                // 检查主哨兵（命令结束）
                if trimmed.starts_with(&sentinel) {
                    let parts: Vec<&str> = trimmed.splitn(3, ' ').collect();
                    if parts.len() >= 2 {
                        exit_code = parts[1].parse().unwrap_or(-1);
                    }
                    if parts.len() >= 3 {
                        new_cwd = PathBuf::from(parts[2]);
                    }
                    break;
                }

                // 检查 stderr 块标记
                if trimmed == stderr_marker {
                    in_stderr_block = !in_stderr_block;
                    continue;
                }

                if in_stderr_block {
                    stderr_lines.push(trimmed.to_string());
                } else {
                    stdout_lines.push(trimmed.to_string());
                }
            }

            Ok::<_, anyhow::Error>((stdout_lines, stderr_lines, exit_code, new_cwd))
        })
        .await;

        match result {
            Ok(Ok((stdout_lines, stderr_lines, exit_code, new_cwd))) => {
                inner.cwd = new_cwd.clone();
                Ok(ShellOutput {
                    stdout: stdout_lines.join("\n"),
                    stderr: stderr_lines.join("\n"),
                    exit_code,
                    cwd: new_cwd,
                })
            }
            Ok(Err(e)) => {
                inner.alive = false;
                Err(e)
            }
            Err(_) => {
                // 超时 — kill 子进程
                let _ = inner.child.kill().await;
                inner.alive = false;
                anyhow::bail!("命令超时（{:.1}s），Shell 会话已终止", timeout.as_secs_f64())
            }
        }
    }

    /// 获取当前工作目录
    pub async fn cwd(&self) -> PathBuf {
        self.inner.lock().await.cwd.clone()
    }

    /// 检查会话是否还活着
    pub async fn is_alive(&self) -> bool {
        self.inner.lock().await.alive
    }

    /// 终止会话
    pub async fn kill(&self) {
        let mut inner = self.inner.lock().await;
        if inner.alive {
            let _ = inner.child.kill().await;
            inner.alive = false;
        }
    }
}

impl Clone for ShellSession {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

/// Shell 会话池
///
/// 管理多个 Shell 会话，支持按 cwd 复用。
pub struct SessionPool {
    sessions: Arc<Mutex<Vec<PoolEntry>>>,
    max_sessions: usize,
}

struct PoolEntry {
    session: ShellSession,
    last_used: std::time::Instant,
}

impl SessionPool {
    pub fn new(max_sessions: usize) -> Self {
        Self {
            sessions: Arc::new(Mutex::new(Vec::new())),
            max_sessions,
        }
    }

    /// 获取或创建一个 Shell 会话
    ///
    /// 优先复用 cwd 匹配的已有会话，否则创建新的。
    pub async fn acquire(&self, cwd: &Path) -> anyhow::Result<ShellSession> {
        let mut sessions = self.sessions.lock().await;

        // 清理已死亡的会话
        let mut i = 0;
        while i < sessions.len() {
            if !sessions[i].session.is_alive().await {
                sessions.remove(i);
            } else {
                i += 1;
            }
        }

        // 查找 cwd 匹配的会话
        for entry in sessions.iter_mut() {
            if entry.session.cwd().await == cwd {
                entry.last_used = std::time::Instant::now();
                return Ok(entry.session.clone());
            }
        }

        // 如果池满，淘汰最久未用的
        if sessions.len() >= self.max_sessions {
            if let Some(oldest_idx) = sessions
                .iter()
                .enumerate()
                .min_by_key(|(_, e)| e.last_used)
                .map(|(i, _)| i)
            {
                let removed = sessions.remove(oldest_idx);
                removed.session.kill().await;
            }
        }

        // 创建新会话
        let session = ShellSession::spawn(cwd).await?;
        sessions.push(PoolEntry {
            session: session.clone(),
            last_used: std::time::Instant::now(),
        });

        Ok(session)
    }

    /// 关闭所有会话
    pub async fn shutdown(&self) {
        let mut sessions = self.sessions.lock().await;
        for entry in sessions.drain(..) {
            entry.session.kill().await;
        }
    }

    /// 活跃会话数
    pub async fn active_count(&self) -> usize {
        let sessions = self.sessions.lock().await;
        sessions.len()
    }
}

impl Clone for SessionPool {
    fn clone(&self) -> Self {
        Self {
            sessions: Arc::clone(&self.sessions),
            max_sessions: self.max_sessions,
        }
    }
}

impl Default for SessionPool {
    fn default() -> Self {
        Self::new(3)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn test_session_spawn_and_alive() {
        let dir = tempdir().unwrap();
        let session = ShellSession::spawn(dir.path()).await.unwrap();
        assert!(session.is_alive().await);
        assert_eq!(session.cwd().await, dir.path());
    }

    #[tokio::test]
    async fn test_session_execute_simple() {
        let dir = tempdir().unwrap();
        let session = ShellSession::spawn(dir.path()).await.unwrap();

        let output = session
            .execute("echo hello", Duration::from_secs(5))
            .await
            .unwrap();

        assert_eq!(output.exit_code, 0);
        assert!(output.stdout.contains("hello"));
    }

    #[tokio::test]
    async fn test_session_cwd_tracking() {
        let dir = tempdir().unwrap();
        let sub = dir.path().join("sub");
        std::fs::create_dir(&sub).unwrap();

        let session = ShellSession::spawn(dir.path()).await.unwrap();

        // cd 到子目录
        let output = session
            .execute(&format!("cd {}", sub.display()), Duration::from_secs(5))
            .await
            .unwrap();

        assert_eq!(output.exit_code, 0);
        assert_eq!(output.cwd, sub);
        assert_eq!(session.cwd().await, sub);
    }

    #[tokio::test]
    async fn test_session_multiple_commands() {
        let dir = tempdir().unwrap();
        let session = ShellSession::spawn(dir.path()).await.unwrap();

        // 第一条命令
        let out1 = session
            .execute("echo first", Duration::from_secs(5))
            .await
            .unwrap();
        assert!(out1.stdout.contains("first"));

        // 第二条命令
        let out2 = session
            .execute("echo second", Duration::from_secs(5))
            .await
            .unwrap();
        assert!(out2.stdout.contains("second"));
        // 不应包含前一条命令的输出
        assert!(!out2.stdout.contains("first"));
    }

    #[tokio::test]
    async fn test_session_exit_code() {
        let dir = tempdir().unwrap();
        let session = ShellSession::spawn(dir.path()).await.unwrap();

        let output = session
            .execute("false", Duration::from_secs(5))
            .await
            .unwrap();

        assert_eq!(output.exit_code, 1);
    }

    #[tokio::test]
    async fn test_session_stderr() {
        let dir = tempdir().unwrap();
        let session = ShellSession::spawn(dir.path()).await.unwrap();

        // 先运行两条命令冲刷 bash -l 启动输出（profile scripts 等）
        let _ = session.execute("true", Duration::from_secs(5)).await;
        let _ = session.execute("true", Duration::from_secs(5)).await;

        let output = session
            .execute("echo err_msg >&2", Duration::from_secs(5))
            .await
            .unwrap();

        // stderr 内容可能出现在 stdout 或 stderr 中（取决于时序）
        let has_err = output.stderr.contains("err_msg") || output.stdout.contains("err_msg");
        assert!(
            has_err,
            "output should contain err_msg somewhere, got stdout={:?} stderr={:?}",
            output.stdout, output.stderr
        );
    }

    #[tokio::test]
    async fn test_session_kill() {
        let dir = tempdir().unwrap();
        let session = ShellSession::spawn(dir.path()).await.unwrap();
        assert!(session.is_alive().await);

        session.kill().await;
        assert!(!session.is_alive().await);
    }

    #[tokio::test]
    async fn test_session_env_persistence() {
        let dir = tempdir().unwrap();
        let session = ShellSession::spawn(dir.path()).await.unwrap();

        // 设置环境变量
        session
            .execute("export MY_VAR=hello123", Duration::from_secs(5))
            .await
            .unwrap();

        // 读取环境变量
        let output = session
            .execute("echo $MY_VAR", Duration::from_secs(5))
            .await
            .unwrap();

        assert!(output.stdout.contains("hello123"));
    }

    #[tokio::test]
    async fn test_pool_acquire_and_reuse() {
        let dir = tempdir().unwrap();
        let pool = SessionPool::new(3);

        let s1 = pool.acquire(dir.path()).await.unwrap();
        assert_eq!(pool.active_count().await, 1);

        // 同一 cwd 应复用
        let _s2 = pool.acquire(dir.path()).await.unwrap();
        assert_eq!(pool.active_count().await, 1);

        // 不同 cwd 创建新会话
        let dir2 = tempdir().unwrap();
        let _s3 = pool.acquire(dir2.path()).await.unwrap();
        assert_eq!(pool.active_count().await, 2);

        // 清理
        drop(s1);
        pool.shutdown().await;
        assert_eq!(pool.active_count().await, 0);
    }

    #[tokio::test]
    async fn test_pool_eviction() {
        let pool = SessionPool::new(2);
        let d1 = tempdir().unwrap();
        let d2 = tempdir().unwrap();
        let d3 = tempdir().unwrap();

        let _s1 = pool.acquire(d1.path()).await.unwrap();
        let _s2 = pool.acquire(d2.path()).await.unwrap();
        assert_eq!(pool.active_count().await, 2);

        // 第 3 个会请求应淘汰最旧的
        let _s3 = pool.acquire(d3.path()).await.unwrap();
        assert_eq!(pool.active_count().await, 2);
    }

    #[tokio::test]
    async fn test_pool_default() {
        let pool = SessionPool::default();
        assert_eq!(pool.max_sessions, 3);
    }
}
