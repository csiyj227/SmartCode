use std::collections::HashMap;
use std::fmt;
use std::time::{Duration, Instant};

/// Unique identifier for a background task.
#[derive(Debug, Clone, Hash, Eq, PartialEq)]
pub struct TaskId(String);

impl TaskId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for TaskId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl From<String> for TaskId {
    fn from(s: String) -> Self {
        Self(s)
    }
}

impl From<&str> for TaskId {
    fn from(s: &str) -> Self {
        Self(s.to_string())
    }
}

/// The kind of background task being tracked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskKind {
    /// A shell/bash command running in the background.
    Shell,
    /// A sub-agent working on a delegated task.
    Agent,
    /// A dream (memory consolidation) background job.
    Dream,
    /// A remote/cloud session task.
    Remote,
    /// A custom task type for plugins or extensions.
    Custom(String),
}

impl fmt::Display for TaskKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TaskKind::Shell => write!(f, "shell"),
            TaskKind::Agent => write!(f, "agent"),
            TaskKind::Dream => write!(f, "dream"),
            TaskKind::Remote => write!(f, "remote"),
            TaskKind::Custom(name) => write!(f, "custom:{}", name),
        }
    }
}

/// The lifecycle status of a task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskStatus {
    /// Task has been created but not yet started.
    Pending,
    /// Task is actively running.
    Running,
    /// Task is paused and can be resumed.
    Paused,
    /// Task finished successfully.
    Completed { exit_code: Option<i32> },
    /// Task failed with an error.
    Failed { error: String },
    /// Task was cancelled by the user or system.
    Cancelled,
}

impl TaskStatus {
    /// Returns true if the task is in a terminal state.
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            TaskStatus::Completed { .. } | TaskStatus::Failed { .. } | TaskStatus::Cancelled
        )
    }
}

impl fmt::Display for TaskStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TaskStatus::Pending => write!(f, "pending"),
            TaskStatus::Running => write!(f, "running"),
            TaskStatus::Paused => write!(f, "paused"),
            TaskStatus::Completed { exit_code: Some(c) } => write!(f, "completed ({})", c),
            TaskStatus::Completed { exit_code: None } => write!(f, "completed"),
            TaskStatus::Failed { error } => write!(f, "failed: {}", error),
            TaskStatus::Cancelled => write!(f, "cancelled"),
        }
    }
}

/// Priority level for task scheduling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TaskPriority {
    /// Lowest priority, runs when nothing else needs resources.
    Background,
    /// Lower than normal priority.
    Low,
    /// Default priority.
    Normal,
    /// Higher than normal, gets resources first.
    High,
}

impl Default for TaskPriority {
    fn default() -> Self {
        TaskPriority::Normal
    }
}

impl fmt::Display for TaskPriority {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TaskPriority::Background => write!(f, "background"),
            TaskPriority::Low => write!(f, "low"),
            TaskPriority::Normal => write!(f, "normal"),
            TaskPriority::High => write!(f, "high"),
        }
    }
}

/// Metadata about a single managed task.
#[derive(Debug, Clone)]
pub struct TaskInfo {
    pub id: TaskId,
    pub kind: TaskKind,
    pub name: String,
    pub description: Option<String>,
    pub status: TaskStatus,
    pub priority: TaskPriority,
    pub created_at: Instant,
    pub started_at: Option<Instant>,
    pub completed_at: Option<Instant>,
    pub output_lines: usize,
    pub metadata: HashMap<String, String>,
}

impl TaskInfo {
    /// Create a new task with the given kind and name. Starts in Pending status.
    pub fn new(kind: TaskKind, name: impl Into<String>) -> Self {
        let name = name.into();
        let id = TaskId::new(format!("{}_{}", kind, uuid::Uuid::new_v4()));
        Self {
            id,
            kind,
            name,
            description: None,
            status: TaskStatus::Pending,
            priority: TaskPriority::default(),
            created_at: Instant::now(),
            started_at: None,
            completed_at: None,
            output_lines: 0,
            metadata: HashMap::new(),
        }
    }

    /// Returns the wall-clock duration from start to completion, if both are known.
    pub fn duration(&self) -> Option<Duration> {
        match (self.started_at, self.completed_at) {
            (Some(start), Some(end)) => Some(end.duration_since(start)),
            _ => None,
        }
    }

    /// Returns true if the task is currently running.
    pub fn is_running(&self) -> bool {
        matches!(self.status, TaskStatus::Running)
    }

    /// Returns true if the task is in a terminal state (completed, failed, or cancelled).
    pub fn is_done(&self) -> bool {
        self.status.is_terminal()
    }

    /// Returns the elapsed time since the task was created.
    pub fn elapsed(&self) -> Duration {
        self.created_at.elapsed()
    }

    /// Produces a short label for display in the footer pill / status bar.
    /// Modeled after SmartCode's `getPillLabel` logic.
    pub fn pill_label(&self) -> String {
        match &self.status {
            TaskStatus::Running => match &self.kind {
                TaskKind::Shell => format!("shell: {}", self.name),
                TaskKind::Agent => format!("agent: {}", self.name),
                TaskKind::Dream => "dreaming".to_string(),
                TaskKind::Remote => format!("cloud: {}", self.name),
                TaskKind::Custom(t) => format!("{}: {}", t, self.name),
            },
            TaskStatus::Pending => format!("{} (pending)", self.name),
            TaskStatus::Paused => format!("{} (paused)", self.name),
            TaskStatus::Completed { .. } => format!("{} (done)", self.name),
            TaskStatus::Failed { .. } => format!("{} (failed)", self.name),
            TaskStatus::Cancelled => format!("{} (cancelled)", self.name),
        }
    }
}

/// Events emitted during a task's lifecycle for logging and UI updates.
#[derive(Debug, Clone)]
pub enum TaskEvent {
    /// Task has started running.
    Started(TaskId),
    /// Task produced a line of output.
    Output(TaskId, String),
    /// Task status changed.
    StatusChanged(TaskId, TaskStatus),
    /// Task reached a terminal state.
    Completed(TaskId, TaskStatus),
    /// Task encountered an error.
    Error(TaskId, String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_id_display() {
        let id = TaskId::new("test-123");
        assert_eq!(id.to_string(), "test-123");
        assert_eq!(id.as_str(), "test-123");
    }

    #[test]
    fn task_id_from_string() {
        let id: TaskId = "hello".into();
        assert_eq!(id.as_str(), "hello");
        let id2: TaskId = String::from("world").into();
        assert_eq!(id2.as_str(), "world");
    }

    #[test]
    fn task_id_equality_and_hash() {
        use std::collections::HashSet;
        let a = TaskId::new("abc");
        let b = TaskId::new("abc");
        let c = TaskId::new("xyz");
        assert_eq!(a, b);
        assert_ne!(a, c);
        let mut set = HashSet::new();
        set.insert(a.clone());
        assert!(set.contains(&b));
        assert!(!set.contains(&c));
    }

    #[test]
    fn task_kind_display() {
        assert_eq!(TaskKind::Shell.to_string(), "shell");
        assert_eq!(TaskKind::Agent.to_string(), "agent");
        assert_eq!(TaskKind::Dream.to_string(), "dream");
        assert_eq!(TaskKind::Remote.to_string(), "remote");
        assert_eq!(TaskKind::Custom("workflow".into()).to_string(), "custom:workflow");
    }

    #[test]
    fn task_status_terminal() {
        assert!(!TaskStatus::Pending.is_terminal());
        assert!(!TaskStatus::Running.is_terminal());
        assert!(!TaskStatus::Paused.is_terminal());
        assert!(TaskStatus::Completed { exit_code: None }.is_terminal());
        assert!(TaskStatus::Completed { exit_code: Some(0) }.is_terminal());
        assert!(TaskStatus::Failed { error: "boom".into() }.is_terminal());
        assert!(TaskStatus::Cancelled.is_terminal());
    }

    #[test]
    fn task_status_display() {
        assert_eq!(TaskStatus::Running.to_string(), "running");
        assert_eq!(
            TaskStatus::Completed { exit_code: Some(0) }.to_string(),
            "completed (0)"
        );
        assert_eq!(
            TaskStatus::Failed { error: "oom".into() }.to_string(),
            "failed: oom"
        );
    }

    #[test]
    fn task_priority_ordering() {
        assert!(TaskPriority::Background < TaskPriority::Low);
        assert!(TaskPriority::Low < TaskPriority::Normal);
        assert!(TaskPriority::Normal < TaskPriority::High);
    }

    #[test]
    fn task_info_new_defaults() {
        let info = TaskInfo::new(TaskKind::Shell, "ls -la");
        assert!(info.id.as_str().starts_with("shell_"));
        assert_eq!(info.kind, TaskKind::Shell);
        assert_eq!(info.name, "ls -la");
        assert!(info.description.is_none());
        assert_eq!(info.status, TaskStatus::Pending);
        assert_eq!(info.priority, TaskPriority::Normal);
        assert!(info.started_at.is_none());
        assert!(info.completed_at.is_none());
        assert_eq!(info.output_lines, 0);
        assert!(info.metadata.is_empty());
    }

    #[test]
    fn task_info_running_and_done() {
        let mut info = TaskInfo::new(TaskKind::Agent, "code review");
        assert!(!info.is_running());
        assert!(!info.is_done());

        info.status = TaskStatus::Running;
        assert!(info.is_running());
        assert!(!info.is_done());

        info.status = TaskStatus::Completed { exit_code: Some(0) };
        assert!(!info.is_running());
        assert!(info.is_done());
    }

    #[test]
    fn task_info_duration() {
        let mut info = TaskInfo::new(TaskKind::Shell, "sleep 1");
        assert!(info.duration().is_none());

        let start = Instant::now();
        info.started_at = Some(start);
        assert!(info.duration().is_none());

        info.completed_at = Some(start + Duration::from_millis(500));
        let dur = info.duration().unwrap();
        assert!(dur >= Duration::from_millis(499) && dur <= Duration::from_millis(501));
    }

    #[test]
    fn task_info_pill_label() {
        let mut info = TaskInfo::new(TaskKind::Shell, "npm test");
        info.status = TaskStatus::Running;
        assert_eq!(info.pill_label(), "shell: npm test");

        info.status = TaskStatus::Pending;
        assert_eq!(info.pill_label(), "npm test (pending)");

        let mut dream = TaskInfo::new(TaskKind::Dream, "consolidation");
        dream.status = TaskStatus::Running;
        assert_eq!(dream.pill_label(), "dreaming");
    }

    #[test]
    fn task_info_elapsed() {
        let info = TaskInfo::new(TaskKind::Shell, "test");
        // elapsed should be very small since we just created it
        assert!(info.elapsed() < Duration::from_secs(1));
    }
}
