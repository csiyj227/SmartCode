use std::collections::HashMap;
use std::time::Duration;

use super::types::TaskId;

/// Configuration for spawning a shell task.
#[derive(Debug, Clone)]
pub struct ShellTaskConfig {
    /// The command to execute (e.g., "npm", "cargo", "bash").
    pub command: String,
    /// Arguments to pass to the command.
    pub args: Vec<String>,
    /// Working directory for the command. None uses the current directory.
    pub cwd: Option<String>,
    /// Additional environment variables to set.
    pub env: HashMap<String, String>,
    /// Maximum time the command is allowed to run before being killed.
    pub timeout: Option<Duration>,
    /// Whether to capture stdout/stderr output. Defaults to true.
    pub capture_output: bool,
}

impl ShellTaskConfig {
    /// Create a new config with just a command string and default settings.
    pub fn new(command: impl Into<String>) -> Self {
        Self {
            command: command.into(),
            args: Vec::new(),
            cwd: None,
            env: HashMap::new(),
            timeout: None,
            capture_output: true,
        }
    }

    /// Add an argument.
    pub fn arg(mut self, arg: impl Into<String>) -> Self {
        self.args.push(arg.into());
        self
    }

    /// Set the working directory.
    pub fn cwd(mut self, dir: impl Into<String>) -> Self {
        self.cwd = Some(dir.into());
        self
    }

    /// Set a timeout.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }
}

/// State tracker for a shell task. Does not spawn processes itself;
/// it records lifecycle metadata for display and querying.
///
/// Modeled after SmartCode's `LocalShellTaskState` which tracks command,
/// result (exit code + interrupted flag), and backgrounding state.
#[derive(Debug)]
pub struct ShellTaskState {
    config: ShellTaskConfig,
    task_id: TaskId,
    pid: Option<u32>,
    exit_code: Option<i32>,
}

impl ShellTaskState {
    /// Create a new shell task state from config and an assigned task ID.
    pub fn new(config: ShellTaskConfig, task_id: TaskId) -> Self {
        Self {
            config,
            task_id,
            pid: None,
            exit_code: None,
        }
    }

    /// A shortened representation of the command for display in the status bar.
    /// Truncates at 40 characters.
    pub fn command_display(&self) -> String {
        let full = if self.config.args.is_empty() {
            self.config.command.clone()
        } else {
            format!("{} {}", self.config.command, self.config.args.join(" "))
        };
        if full.len() > 40 {
            format!("{}...", crate::utils::truncate::safe_truncate(&full, 37))
        } else {
            full
        }
    }

    /// Record the OS process ID once the command has been spawned.
    pub fn set_pid(&mut self, pid: u32) {
        self.pid = pid.into();
    }

    /// Record the exit code once the process has terminated.
    pub fn set_exit_code(&mut self, code: i32) {
        self.exit_code = Some(code);
    }

    /// Returns true if the process exited with code 0.
    pub fn is_success(&self) -> bool {
        self.exit_code == Some(0)
    }

    /// The task ID associated with this shell task.
    pub fn task_id(&self) -> &TaskId {
        &self.task_id
    }

    /// The process ID, if the command has been spawned.
    pub fn pid(&self) -> Option<u32> {
        self.pid
    }

    /// The exit code, if the process has terminated.
    pub fn exit_code(&self) -> Option<i32> {
        self.exit_code
    }

    /// The underlying configuration.
    pub fn config(&self) -> &ShellTaskConfig {
        &self.config
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_config() -> ShellTaskConfig {
        ShellTaskConfig::new("cargo")
            .arg("test")
            .arg("--release")
    }

    #[test]
    fn config_builder() {
        let cfg = ShellTaskConfig::new("ls")
            .arg("-la")
            .cwd("/tmp")
            .timeout(Duration::from_secs(30));
        assert_eq!(cfg.command, "ls");
        assert_eq!(cfg.args, vec!["-la"]);
        assert_eq!(cfg.cwd, Some("/tmp".to_string()));
        assert_eq!(cfg.timeout, Some(Duration::from_secs(30)));
        assert!(cfg.capture_output);
    }

    #[test]
    fn command_display_short() {
        let state = ShellTaskState::new(sample_config(), TaskId::new("t1"));
        assert_eq!(state.command_display(), "cargo test --release");
    }

    #[test]
    fn command_display_truncates() {
        let cfg = ShellTaskConfig::new("very-long-command-name-here")
            .arg("--with-lots-of-arguments=true")
            .arg("--and-more-stuff");
        let state = ShellTaskState::new(cfg, TaskId::new("t2"));
        let display = state.command_display();
        assert!(display.len() <= 40);
        assert!(display.ends_with("..."));
    }

    #[test]
    fn pid_and_exit_code() {
        let mut state = ShellTaskState::new(sample_config(), TaskId::new("t3"));
        assert!(state.pid().is_none());
        assert!(state.exit_code().is_none());
        assert!(!state.is_success());

        state.set_pid(12345);
        assert_eq!(state.pid(), Some(12345));

        state.set_exit_code(0);
        assert_eq!(state.exit_code(), Some(0));
        assert!(state.is_success());
    }

    #[test]
    fn is_success_nonzero() {
        let mut state = ShellTaskState::new(sample_config(), TaskId::new("t4"));
        state.set_exit_code(1);
        assert!(!state.is_success());
    }

    #[test]
    fn task_id_accessor() {
        let id = TaskId::new("shell_abc");
        let state = ShellTaskState::new(sample_config(), id.clone());
        assert_eq!(state.task_id(), &id);
    }

    #[test]
    fn config_accessor() {
        let state = ShellTaskState::new(sample_config(), TaskId::new("t5"));
        assert_eq!(state.config().command, "cargo");
        assert_eq!(state.config().args.len(), 2);
    }
}
