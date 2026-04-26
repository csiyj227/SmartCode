use std::time::{Duration, Instant};

/// The type of agent to assign a task to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentType {
    General,
    Explore,
    Plan,
    CodeWriter,
    TestRunner,
    Custom(String),
}

impl std::fmt::Display for AgentType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::General => write!(f, "General"),
            Self::Explore => write!(f, "Explore"),
            Self::Plan => write!(f, "Plan"),
            Self::CodeWriter => write!(f, "CodeWriter"),
            Self::TestRunner => write!(f, "TestRunner"),
            Self::Custom(name) => write!(f, "Custom({})", name),
        }
    }
}

/// Priority level for coordinator tasks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TaskPriority {
    Low,
    Normal,
    High,
    Critical,
}

impl Default for TaskPriority {
    fn default() -> Self {
        Self::Normal
    }
}

/// Status of a coordinator task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoordinatorTaskStatus {
    Pending,
    Assigned(String),
    Running,
    Completed,
    Failed(String),
    Cancelled,
}

impl CoordinatorTaskStatus {
    /// Returns true if the task is in a terminal state (Completed, Failed, or Cancelled).
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Failed(_) | Self::Cancelled
        )
    }
}

/// Result produced by a completed task.
#[derive(Debug, Clone)]
pub struct TaskResult {
    pub output: String,
    pub files_changed: Vec<String>,
    pub tokens_used: u64,
    pub duration: Duration,
}

impl TaskResult {
    pub fn new(output: String, files_changed: Vec<String>, tokens_used: u64, duration: Duration) -> Self {
        Self {
            output,
            files_changed,
            tokens_used,
            duration,
        }
    }
}

/// A task managed by the coordinator.
#[derive(Debug, Clone)]
pub struct CoordinatorTask {
    pub id: String,
    pub description: String,
    pub agent_type: AgentType,
    pub priority: TaskPriority,
    pub dependencies: Vec<String>,
    pub status: CoordinatorTaskStatus,
    pub result: Option<TaskResult>,
    pub created_at: Instant,
    pub timeout: Duration,
}

impl CoordinatorTask {
    pub fn new(id: impl Into<String>, description: impl Into<String>, agent_type: AgentType) -> Self {
        Self {
            id: id.into(),
            description: description.into(),
            agent_type,
            priority: TaskPriority::default(),
            dependencies: Vec::new(),
            status: CoordinatorTaskStatus::Pending,
            result: None,
            created_at: Instant::now(),
            timeout: Duration::from_secs(300),
        }
    }

    pub fn with_priority(mut self, priority: TaskPriority) -> Self {
        self.priority = priority;
        self
    }

    pub fn with_dependencies(mut self, deps: Vec<String>) -> Self {
        self.dependencies = deps;
        self
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
}

/// Tracks which agent is assigned to which task.
#[derive(Debug, Clone)]
pub struct AgentAssignment {
    pub agent_id: String,
    pub agent_type: AgentType,
    pub task_id: String,
    pub assigned_at: Instant,
}

impl AgentAssignment {
    pub fn new(agent_id: impl Into<String>, agent_type: AgentType, task_id: impl Into<String>) -> Self {
        Self {
            agent_id: agent_id.into(),
            agent_type,
            task_id: task_id.into(),
            assigned_at: Instant::now(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_task_creation() {
        let task = CoordinatorTask::new("t1", "Do something", AgentType::General);
        assert_eq!(task.id, "t1");
        assert_eq!(task.description, "Do something");
        assert_eq!(task.agent_type, AgentType::General);
        assert_eq!(task.priority, TaskPriority::Normal);
        assert!(task.dependencies.is_empty());
        assert!(matches!(task.status, CoordinatorTaskStatus::Pending));
        assert!(task.result.is_none());
    }

    #[test]
    fn test_task_builder_methods() {
        let task = CoordinatorTask::new("t2", "Plan work", AgentType::Plan)
            .with_priority(TaskPriority::Critical)
            .with_dependencies(vec!["t1".into()])
            .with_timeout(Duration::from_secs(60));

        assert_eq!(task.priority, TaskPriority::Critical);
        assert_eq!(task.dependencies, vec!["t1".to_string()]);
        assert_eq!(task.timeout, Duration::from_secs(60));
    }

    #[test]
    fn test_task_status_is_terminal() {
        assert!(!CoordinatorTaskStatus::Pending.is_terminal());
        assert!(!CoordinatorTaskStatus::Assigned("a1".into()).is_terminal());
        assert!(!CoordinatorTaskStatus::Running.is_terminal());
        assert!(CoordinatorTaskStatus::Completed.is_terminal());
        assert!(CoordinatorTaskStatus::Failed("err".into()).is_terminal());
        assert!(CoordinatorTaskStatus::Cancelled.is_terminal());
    }

    #[test]
    fn test_task_result_creation() {
        let result = TaskResult::new(
            "done".into(),
            vec!["file.rs".into()],
            500,
            Duration::from_millis(1200),
        );
        assert_eq!(result.output, "done");
        assert_eq!(result.files_changed.len(), 1);
        assert_eq!(result.tokens_used, 500);
    }

    #[test]
    fn test_agent_assignment() {
        let assignment = AgentAssignment::new("agent-1", AgentType::CodeWriter, "task-1");
        assert_eq!(assignment.agent_id, "agent-1");
        assert_eq!(assignment.agent_type, AgentType::CodeWriter);
        assert_eq!(assignment.task_id, "task-1");
    }

    #[test]
    fn test_priority_ordering() {
        assert!(TaskPriority::Low < TaskPriority::Normal);
        assert!(TaskPriority::Normal < TaskPriority::High);
        assert!(TaskPriority::High < TaskPriority::Critical);
    }

    #[test]
    fn test_agent_type_display() {
        assert_eq!(AgentType::General.to_string(), "General");
        assert_eq!(AgentType::Custom("lint".into()).to_string(), "Custom(lint)");
    }
}
