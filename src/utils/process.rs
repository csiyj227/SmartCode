//! Process execution utilities
//!
//! Run external commands with optional timeout, check process existence,
//! and manage PIDs.

use std::process::Command;
use std::time::{Duration, Instant};

/// Output from a command execution.
#[derive(Debug, Clone)]
pub struct CommandOutput {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: i32,
    pub duration: Duration,
}

/// Run a command with optional working directory.
pub fn run_command(cmd: &str, args: &[&str], cwd: Option<&str>) -> anyhow::Result<CommandOutput> {
    let start = Instant::now();
    let mut command = Command::new(cmd);
    command.args(args);
    if let Some(dir) = cwd {
        command.current_dir(dir);
    }

    let output = command.output().map_err(|e| {
        anyhow::anyhow!("Failed to execute '{}': {}", cmd, e)
    })?;

    Ok(CommandOutput {
        stdout: String::from_utf8_lossy(&output.stdout).to_string(),
        stderr: String::from_utf8_lossy(&output.stderr).to_string(),
        exit_code: output.status.code().unwrap_or(-1),
        duration: start.elapsed(),
    })
}

/// Run a command with a timeout. Returns an error if the timeout is exceeded.
pub fn run_command_with_timeout(
    cmd: &str,
    args: &[&str],
    timeout: Duration,
) -> anyhow::Result<CommandOutput> {
    let start = Instant::now();
    let mut child = Command::new(cmd)
        .args(args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| anyhow::anyhow!("Failed to spawn '{}': {}", cmd, e))?;

    // Poll until done or timeout
    loop {
        match child.try_wait()? {
            Some(status) => {
                let output = child.wait_with_output()?;
                return Ok(CommandOutput {
                    stdout: String::from_utf8_lossy(&output.stdout).to_string(),
                    stderr: String::from_utf8_lossy(&output.stderr).to_string(),
                    exit_code: status.code().unwrap_or(-1),
                    duration: start.elapsed(),
                });
            }
            None => {
                if start.elapsed() > timeout {
                    let _ = child.kill();
                    anyhow::bail!(
                        "Command '{}' timed out after {:?}",
                        cmd,
                        timeout
                    );
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

/// Check whether a command is available on the system PATH.
pub fn is_command_available(cmd: &str) -> bool {
    Command::new("which")
        .arg(cmd)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Send SIGKILL to a process by PID.
pub fn kill_process(pid: u32) -> anyhow::Result<()> {
    let status = Command::new("kill")
        .args(["-9", &pid.to_string()])
        .status()?;
    if status.success() {
        Ok(())
    } else {
        anyhow::bail!("Failed to kill process {}", pid)
    }
}

/// Get the current process PID.
pub fn current_pid() -> u32 {
    std::process::id()
}

/// Check whether a process with the given PID exists.
pub fn process_exists(pid: u32) -> bool {
    // kill -0 checks existence without actually sending a signal
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_run_command_echo() {
        let output = run_command("echo", &["hello"], None).unwrap();
        assert_eq!(output.exit_code, 0);
        assert_eq!(output.stdout.trim(), "hello");
    }

    #[test]
    fn test_run_command_with_cwd() {
        let output = run_command("pwd", &[], Some("/tmp")).unwrap();
        assert_eq!(output.exit_code, 0);
        // On macOS /tmp may resolve to /private/tmp
        assert!(output.stdout.contains("tmp"));
    }

    #[test]
    fn test_run_command_failure() {
        let result = run_command("nonexistent-command-xyz", &[], None);
        assert!(result.is_err());
    }

    #[test]
    fn test_is_command_available() {
        assert!(is_command_available("echo"));
        assert!(!is_command_available("nonexistent-command-xyz"));
    }

    #[test]
    fn test_current_pid() {
        let pid = current_pid();
        assert!(pid > 0);
    }

    #[test]
    fn test_process_exists_self() {
        assert!(process_exists(current_pid()));
    }

    #[test]
    fn test_process_exists_nonexistent() {
        // PID 999999 is very unlikely to exist
        assert!(!process_exists(999999));
    }

    #[test]
    fn test_run_command_with_timeout() {
        let output =
            run_command_with_timeout("echo", &["timeout-test"], Duration::from_secs(5)).unwrap();
        assert_eq!(output.exit_code, 0);
        assert!(output.stdout.contains("timeout-test"));
    }
}
