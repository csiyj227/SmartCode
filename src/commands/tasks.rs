//! `/tasks` command -- list background tasks, show output, and cancel tasks.
//!
//! Reads from a TaskStore (in-memory registry), formats a task table,
//! supports status filtering, dependency visualization, and detail views.

use async_trait::async_trait;
use super::types::*;

/// Status of a background task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskStatus {
    Pending,
    Running,
    Completed,
    Failed(String),
    Cancelled,
}

/// A background task entry.
#[derive(Debug, Clone)]
pub struct TaskEntry {
    pub id: usize,
    pub description: String,
    pub status: TaskStatus,
    /// Captured output lines.
    pub output: Vec<String>,
    /// Task kind label (shell, agent, etc.)
    pub kind: String,
    /// IDs of tasks that this task depends on.
    pub depends_on: Vec<usize>,
    /// Creation timestamp (unix seconds).
    pub created_at: u64,
    /// Completion timestamp (unix seconds), if finished.
    pub completed_at: Option<u64>,
}

impl TaskEntry {
    /// Create a new pending task.
    pub fn new(id: usize, description: &str) -> Self {
        Self {
            id,
            description: description.to_string(),
            status: TaskStatus::Pending,
            output: Vec::new(),
            kind: "shell".to_string(),
            depends_on: Vec::new(),
            created_at: current_timestamp(),
            completed_at: None,
        }
    }

    /// Create a task with a specific kind.
    pub fn with_kind(mut self, kind: &str) -> Self {
        self.kind = kind.to_string();
        self
    }

    /// Add a dependency on another task.
    pub fn with_dependency(mut self, dep_id: usize) -> Self {
        self.depends_on.push(dep_id);
        self
    }

    /// Whether this task has finished (completed, failed, or cancelled).
    pub fn is_finished(&self) -> bool {
        matches!(
            self.status,
            TaskStatus::Completed | TaskStatus::Failed(_) | TaskStatus::Cancelled
        )
    }

    /// A single-line status label for display.
    pub fn status_label(&self) -> &str {
        match &self.status {
            TaskStatus::Pending => "pending",
            TaskStatus::Running => "running",
            TaskStatus::Completed => "completed",
            TaskStatus::Failed(_) => "failed",
            TaskStatus::Cancelled => "cancelled",
        }
    }

    /// Status indicator character for compact display.
    pub fn status_icon(&self) -> &str {
        match &self.status {
            TaskStatus::Pending => "-",
            TaskStatus::Running => ">",
            TaskStatus::Completed => "v",
            TaskStatus::Failed(_) => "x",
            TaskStatus::Cancelled => "o",
        }
    }

    /// Duration string if both timestamps are available.
    pub fn duration_str(&self) -> String {
        match self.completed_at {
            Some(end) if end >= self.created_at => {
                let secs = end - self.created_at;
                format_duration(secs)
            }
            _ => "-".to_string(),
        }
    }
}

/// In-memory task store for the commands module.
/// In production, this would be backed by the tasks::TaskManager.
pub struct TaskStore {
    tasks: Vec<TaskEntry>,
    next_id: usize,
}

impl TaskStore {
    /// Create an empty task store.
    pub fn new() -> Self {
        Self {
            tasks: Vec::new(),
            next_id: 1,
        }
    }

    /// Add a task and return its assigned id.
    pub fn add(&mut self, description: &str) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        self.tasks.push(TaskEntry::new(id, description));
        id
    }

    /// Add a pre-built task entry.
    pub fn add_entry(&mut self, mut entry: TaskEntry) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        entry.id = id;
        self.tasks.push(entry);
        id
    }

    /// Get a task by id.
    pub fn get(&self, id: usize) -> Option<&TaskEntry> {
        self.tasks.iter().find(|t| t.id == id)
    }

    /// Get a mutable task by id.
    pub fn get_mut(&mut self, id: usize) -> Option<&mut TaskEntry> {
        self.tasks.iter_mut().find(|t| t.id == id)
    }

    /// List all tasks.
    pub fn list_all(&self) -> &[TaskEntry] {
        &self.tasks
    }

    /// List tasks filtered by status label.
    pub fn list_filtered(&self, status_filter: &str) -> Vec<&TaskEntry> {
        self.tasks
            .iter()
            .filter(|t| t.status_label() == status_filter)
            .collect()
    }

    /// List tasks that are not yet finished.
    pub fn list_active(&self) -> Vec<&TaskEntry> {
        self.tasks.iter().filter(|t| !t.is_finished()).collect()
    }

    /// Count tasks by each status.
    pub fn status_counts(&self) -> StatusCounts {
        let mut counts = StatusCounts::default();
        for task in &self.tasks {
            match &task.status {
                TaskStatus::Pending => counts.pending += 1,
                TaskStatus::Running => counts.running += 1,
                TaskStatus::Completed => counts.completed += 1,
                TaskStatus::Failed(_) => counts.failed += 1,
                TaskStatus::Cancelled => counts.cancelled += 1,
            }
        }
        counts
    }

    /// Total number of tasks.
    pub fn count(&self) -> usize {
        self.tasks.len()
    }

    /// Cancel a task by id. Returns true if the task was found and cancelable.
    pub fn cancel(&mut self, id: usize) -> bool {
        if let Some(task) = self.get_mut(id) {
            if !task.is_finished() {
                task.status = TaskStatus::Cancelled;
                task.completed_at = Some(current_timestamp());
                return true;
            }
        }
        false
    }
}

impl Default for TaskStore {
    fn default() -> Self {
        Self::new()
    }
}

/// Counts of tasks by status.
#[derive(Debug, Clone, Default)]
pub struct StatusCounts {
    pub pending: usize,
    pub running: usize,
    pub completed: usize,
    pub failed: usize,
    pub cancelled: usize,
}

impl StatusCounts {
    /// Total number of tasks.
    pub fn total(&self) -> usize {
        self.pending + self.running + self.completed + self.failed + self.cancelled
    }

    /// Format as a summary string.
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if self.running > 0 {
            parts.push(format!("{} running", self.running));
        }
        if self.pending > 0 {
            parts.push(format!("{} pending", self.pending));
        }
        if self.completed > 0 {
            parts.push(format!("{} completed", self.completed));
        }
        if self.failed > 0 {
            parts.push(format!("{} failed", self.failed));
        }
        if self.cancelled > 0 {
            parts.push(format!("{} cancelled", self.cancelled));
        }
        if parts.is_empty() {
            "no tasks".to_string()
        } else {
            parts.join(", ")
        }
    }
}

fn current_timestamp() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn format_duration(secs: u64) -> String {
    if secs < 60 {
        format!("{}s", secs)
    } else if secs < 3600 {
        format!("{}m {}s", secs / 60, secs % 60)
    } else {
        format!("{}h {}m", secs / 3600, (secs % 3600) / 60)
    }
}

/// Parse the sub-command from `/tasks` arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskSubcommand {
    /// List all tasks.
    List,
    /// List tasks with a status filter.
    ListFiltered(String),
    /// Show output of a specific task.
    Show(usize),
    /// Cancel a running task.
    Cancel(usize),
    /// Show dependency graph.
    Deps,
    /// Show summary counts.
    Summary,
}

/// Parse the argument string into a `TaskSubcommand`.
pub fn parse_tasks_args(args: &str) -> TaskSubcommand {
    let parts: Vec<&str> = args.split_whitespace().collect();
    match parts.as_slice() {
        ["show", id] | ["output", id] => {
            if let Ok(n) = id.parse::<usize>() {
                TaskSubcommand::Show(n)
            } else {
                TaskSubcommand::List
            }
        }
        ["cancel", id] | ["kill", id] => {
            if let Ok(n) = id.parse::<usize>() {
                TaskSubcommand::Cancel(n)
            } else {
                TaskSubcommand::List
            }
        }
        ["filter", status] | ["status", status] => {
            TaskSubcommand::ListFiltered(status.to_string())
        }
        ["deps"] | ["dependencies"] | ["graph"] => TaskSubcommand::Deps,
        ["summary"] | ["count"] | ["counts"] => TaskSubcommand::Summary,
        _ => TaskSubcommand::List,
    }
}

/// Format the task list as a table for display.
pub fn format_task_list(tasks: &[TaskEntry]) -> String {
    if tasks.is_empty() {
        return "No background tasks.\n\nTasks are created automatically during agent execution."
            .to_string();
    }

    let mut lines = Vec::new();
    lines.push("Background tasks:".to_string());
    lines.push(String::new());

    // Table header
    lines.push(format!(
        "  {:<4} {:<3} {:<10} {:<8} {:<8} {}",
        "ID", "", "STATUS", "KIND", "DURATION", "DESCRIPTION"
    ));
    lines.push(format!("  {}", "-".repeat(60)));

    for task in tasks {
        let duration = task.duration_str();
        let desc = if task.description.len() > 40 {
            format!("{}...", &task.description[..37])
        } else {
            task.description.clone()
        };
        lines.push(format!(
            "  {:<4} [{}] {:<10} {:<8} {:<8} {}",
            task.id,
            task.status_icon(),
            task.status_label(),
            task.kind,
            duration,
            desc,
        ));
    }

    lines.push(String::new());
    lines.push(
        "Use /tasks show <id> to view output, /tasks cancel <id> to cancel.".to_string(),
    );
    lines.push(
        "Use /tasks filter <status> to filter, /tasks deps to show dependencies.".to_string(),
    );
    lines.join("\n")
}

/// Format a filtered task list.
pub fn format_filtered_task_list(tasks: &[&TaskEntry], status: &str) -> String {
    if tasks.is_empty() {
        return format!("No tasks with status '{}'.", status);
    }

    let mut lines = Vec::new();
    lines.push(format!("Tasks with status '{}':", status));
    lines.push(String::new());

    for task in tasks {
        lines.push(format!(
            "  [{}] {} -- {}",
            task.id,
            task.status_label(),
            task.description
        ));
    }

    lines.join("\n")
}

/// Format the output of a single task (detail view).
pub fn format_task_output(task: &TaskEntry) -> String {
    let mut lines = Vec::new();

    lines.push(format!(
        "Task #{} ({}) -- {}",
        task.id,
        task.status_label(),
        task.description
    ));
    lines.push(format!("  Kind: {}", task.kind));
    lines.push(format!("  Duration: {}", task.duration_str()));

    if !task.depends_on.is_empty() {
        let deps: Vec<String> = task.depends_on.iter().map(|d| format!("#{}", d)).collect();
        lines.push(format!("  Depends on: {}", deps.join(", ")));
    }

    if let TaskStatus::Failed(ref err) = task.status {
        lines.push(format!("  Error: {}", err));
    }

    lines.push(String::new());

    if task.output.is_empty() {
        lines.push("  (no output yet)".to_string());
    } else {
        lines.push("  Output:".to_string());
        for line in &task.output {
            lines.push(format!("    {}", line));
        }
    }
    lines.join("\n")
}

/// Format a dependency visualization (simple text-based graph).
pub fn format_dependency_graph(tasks: &[TaskEntry]) -> String {
    let has_deps: Vec<&TaskEntry> = tasks.iter().filter(|t| !t.depends_on.is_empty()).collect();

    if has_deps.is_empty() {
        return "No task dependencies found.".to_string();
    }

    let mut lines = Vec::new();
    lines.push("Task Dependencies:".to_string());
    lines.push(String::new());

    for task in &has_deps {
        let deps: Vec<String> = task
            .depends_on
            .iter()
            .map(|dep_id| {
                let dep_name = tasks
                    .iter()
                    .find(|t| t.id == *dep_id)
                    .map(|t| t.description.as_str())
                    .unwrap_or("?");
                format!("#{} ({})", dep_id, dep_name)
            })
            .collect();
        lines.push(format!(
            "  #{} {} <- [{}]",
            task.id,
            task.description,
            deps.join(", ")
        ));
    }

    lines.join("\n")
}

/// Format a status summary.
pub fn format_task_summary(counts: &StatusCounts) -> String {
    let mut lines = Vec::new();
    lines.push("Task Summary:".to_string());
    lines.push(format!("  Total: {}", counts.total()));
    lines.push(format!("  Running: {}", counts.running));
    lines.push(format!("  Pending: {}", counts.pending));
    lines.push(format!("  Completed: {}", counts.completed));
    lines.push(format!("  Failed: {}", counts.failed));
    lines.push(format!("  Cancelled: {}", counts.cancelled));
    lines.join("\n")
}

/// The `/tasks` slash command.
pub struct TasksCommand;

impl TasksCommand {
    /// Return command metadata.
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "tasks",
            aliases: &["todo"],
            description: "List, inspect, or cancel background tasks",
            usage: "/tasks [show <id> | cancel <id> | filter <status> | deps | summary]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for TasksCommand {
    async fn execute(
        &self,
        args: &str,
        _ctx: &mut CommandContext,
    ) -> Result<CommandResult, String> {
        let subcmd = parse_tasks_args(args);

        // In a real implementation we would read from a shared TaskStore
        // or TaskManager. Here we use an empty store as the default.
        let tasks: Vec<TaskEntry> = Vec::new();
        let store = TaskStore::new();

        match subcmd {
            TaskSubcommand::List => {
                Ok(CommandResult::Message(format_task_list(&tasks)))
            }
            TaskSubcommand::ListFiltered(status) => {
                let filtered = store.list_filtered(&status);
                Ok(CommandResult::Message(format_filtered_task_list(
                    &filtered, &status,
                )))
            }
            TaskSubcommand::Show(id) => match tasks.iter().find(|t| t.id == id) {
                Some(task) => Ok(CommandResult::Message(format_task_output(task))),
                None => Ok(CommandResult::Message(format!("No task with id {}.", id))),
            },
            TaskSubcommand::Cancel(id) => Ok(CommandResult::Message(format!(
                "No running task with id {} to cancel.",
                id
            ))),
            TaskSubcommand::Deps => {
                Ok(CommandResult::Message(format_dependency_graph(&tasks)))
            }
            TaskSubcommand::Summary => {
                let counts = store.status_counts();
                Ok(CommandResult::Message(format_task_summary(&counts)))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_tasks_args_list() {
        assert_eq!(parse_tasks_args(""), TaskSubcommand::List);
        assert_eq!(parse_tasks_args("  "), TaskSubcommand::List);
    }

    #[test]
    fn test_parse_tasks_args_show() {
        assert_eq!(parse_tasks_args("show 3"), TaskSubcommand::Show(3));
        assert_eq!(parse_tasks_args("output 7"), TaskSubcommand::Show(7));
    }

    #[test]
    fn test_parse_tasks_args_cancel() {
        assert_eq!(parse_tasks_args("cancel 1"), TaskSubcommand::Cancel(1));
        assert_eq!(parse_tasks_args("kill 2"), TaskSubcommand::Cancel(2));
    }

    #[test]
    fn test_parse_tasks_args_invalid_id() {
        assert_eq!(parse_tasks_args("show abc"), TaskSubcommand::List);
    }

    #[test]
    fn test_parse_tasks_args_filter() {
        assert_eq!(
            parse_tasks_args("filter running"),
            TaskSubcommand::ListFiltered("running".to_string())
        );
        assert_eq!(
            parse_tasks_args("status pending"),
            TaskSubcommand::ListFiltered("pending".to_string())
        );
    }

    #[test]
    fn test_parse_tasks_args_deps() {
        assert_eq!(parse_tasks_args("deps"), TaskSubcommand::Deps);
        assert_eq!(parse_tasks_args("dependencies"), TaskSubcommand::Deps);
        assert_eq!(parse_tasks_args("graph"), TaskSubcommand::Deps);
    }

    #[test]
    fn test_parse_tasks_args_summary() {
        assert_eq!(parse_tasks_args("summary"), TaskSubcommand::Summary);
        assert_eq!(parse_tasks_args("count"), TaskSubcommand::Summary);
    }

    #[test]
    fn test_task_entry_new() {
        let t = TaskEntry::new(1, "compile project");
        assert_eq!(t.id, 1);
        assert_eq!(t.status, TaskStatus::Pending);
        assert!(!t.is_finished());
        assert_eq!(t.kind, "shell");
        assert!(t.depends_on.is_empty());
    }

    #[test]
    fn test_task_entry_is_finished() {
        let mut t = TaskEntry::new(2, "test");
        assert!(!t.is_finished());
        t.status = TaskStatus::Completed;
        assert!(t.is_finished());
        t.status = TaskStatus::Failed("oops".into());
        assert!(t.is_finished());
        t.status = TaskStatus::Cancelled;
        assert!(t.is_finished());
    }

    #[test]
    fn test_task_entry_with_kind() {
        let t = TaskEntry::new(1, "review").with_kind("agent");
        assert_eq!(t.kind, "agent");
    }

    #[test]
    fn test_task_entry_with_dependency() {
        let t = TaskEntry::new(2, "deploy").with_dependency(1);
        assert_eq!(t.depends_on, vec![1]);
    }

    #[test]
    fn test_task_entry_status_icon() {
        let mut t = TaskEntry::new(1, "test");
        assert_eq!(t.status_icon(), "-");
        t.status = TaskStatus::Running;
        assert_eq!(t.status_icon(), ">");
        t.status = TaskStatus::Completed;
        assert_eq!(t.status_icon(), "v");
        t.status = TaskStatus::Failed("err".into());
        assert_eq!(t.status_icon(), "x");
        t.status = TaskStatus::Cancelled;
        assert_eq!(t.status_icon(), "o");
    }

    #[test]
    fn test_task_entry_duration_str() {
        let mut t = TaskEntry::new(1, "test");
        t.created_at = 1000;
        assert_eq!(t.duration_str(), "-");
        t.completed_at = Some(1030);
        assert_eq!(t.duration_str(), "30s");
        t.completed_at = Some(1090);
        assert_eq!(t.duration_str(), "1m 30s");
        t.completed_at = Some(4600);
        assert_eq!(t.duration_str(), "1h 0m");
    }

    #[test]
    fn test_format_task_list_empty() {
        let s = format_task_list(&[]);
        assert!(s.contains("No background tasks"));
    }

    #[test]
    fn test_format_task_list_with_entries() {
        let tasks = vec![
            TaskEntry::new(1, "build"),
            TaskEntry {
                id: 2,
                description: "test".into(),
                status: TaskStatus::Running,
                output: vec![],
                kind: "shell".into(),
                depends_on: vec![],
                created_at: 0,
                completed_at: None,
            },
        ];
        let s = format_task_list(&tasks);
        assert!(s.contains("1"));
        assert!(s.contains("2"));
        assert!(s.contains("running"));
        assert!(s.contains("pending"));
        assert!(s.contains("ID"));
        assert!(s.contains("STATUS"));
    }

    #[test]
    fn test_format_task_output_with_lines() {
        let t = TaskEntry {
            id: 1,
            description: "build".into(),
            status: TaskStatus::Completed,
            output: vec!["line 1".into(), "line 2".into()],
            kind: "shell".into(),
            depends_on: vec![],
            created_at: 0,
            completed_at: Some(10),
        };
        let s = format_task_output(&t);
        assert!(s.contains("Task #1"));
        assert!(s.contains("line 1"));
        assert!(s.contains("line 2"));
        assert!(s.contains("Kind: shell"));
    }

    #[test]
    fn test_format_task_output_empty() {
        let t = TaskEntry::new(5, "idle");
        let s = format_task_output(&t);
        assert!(s.contains("no output yet"));
    }

    #[test]
    fn test_format_task_output_with_error() {
        let t = TaskEntry {
            id: 3,
            description: "broken".into(),
            status: TaskStatus::Failed("segfault".into()),
            output: vec![],
            kind: "shell".into(),
            depends_on: vec![],
            created_at: 0,
            completed_at: None,
        };
        let s = format_task_output(&t);
        assert!(s.contains("Error: segfault"));
    }

    #[test]
    fn test_format_task_output_with_deps() {
        let t = TaskEntry::new(3, "deploy").with_dependency(1).with_dependency(2);
        let s = format_task_output(&t);
        assert!(s.contains("Depends on: #1, #2"));
    }

    // --- TaskStore tests ---

    #[test]
    fn test_task_store_new() {
        let store = TaskStore::new();
        assert_eq!(store.count(), 0);
        assert!(store.list_all().is_empty());
    }

    #[test]
    fn test_task_store_add_and_get() {
        let mut store = TaskStore::new();
        let id = store.add("compile");
        assert_eq!(id, 1);
        assert_eq!(store.count(), 1);
        let task = store.get(id).unwrap();
        assert_eq!(task.description, "compile");
    }

    #[test]
    fn test_task_store_add_entry() {
        let mut store = TaskStore::new();
        let entry = TaskEntry::new(0, "review").with_kind("agent");
        let id = store.add_entry(entry);
        let task = store.get(id).unwrap();
        assert_eq!(task.kind, "agent");
    }

    #[test]
    fn test_task_store_cancel() {
        let mut store = TaskStore::new();
        let id = store.add("long task");
        store.get_mut(id).unwrap().status = TaskStatus::Running;
        assert!(store.cancel(id));
        assert_eq!(store.get(id).unwrap().status, TaskStatus::Cancelled);
    }

    #[test]
    fn test_task_store_cancel_finished_fails() {
        let mut store = TaskStore::new();
        let id = store.add("done task");
        store.get_mut(id).unwrap().status = TaskStatus::Completed;
        assert!(!store.cancel(id));
    }

    #[test]
    fn test_task_store_cancel_nonexistent_fails() {
        let mut store = TaskStore::new();
        assert!(!store.cancel(999));
    }

    #[test]
    fn test_task_store_list_filtered() {
        let mut store = TaskStore::new();
        store.add("a");
        store.add("b");
        let id3 = store.add("c");
        store.get_mut(id3).unwrap().status = TaskStatus::Running;
        let pending = store.list_filtered("pending");
        assert_eq!(pending.len(), 2);
        let running = store.list_filtered("running");
        assert_eq!(running.len(), 1);
    }

    #[test]
    fn test_task_store_list_active() {
        let mut store = TaskStore::new();
        let id1 = store.add("a");
        store.add("b");
        store.get_mut(id1).unwrap().status = TaskStatus::Completed;
        let active = store.list_active();
        assert_eq!(active.len(), 1);
    }

    #[test]
    fn test_task_store_status_counts() {
        let mut store = TaskStore::new();
        store.add("a");
        let id2 = store.add("b");
        let id3 = store.add("c");
        store.get_mut(id2).unwrap().status = TaskStatus::Running;
        store.get_mut(id3).unwrap().status = TaskStatus::Completed;
        let counts = store.status_counts();
        assert_eq!(counts.pending, 1);
        assert_eq!(counts.running, 1);
        assert_eq!(counts.completed, 1);
        assert_eq!(counts.total(), 3);
    }

    #[test]
    fn test_status_counts_summary() {
        let counts = StatusCounts {
            pending: 1,
            running: 2,
            completed: 3,
            failed: 0,
            cancelled: 0,
        };
        let s = counts.summary();
        assert!(s.contains("2 running"));
        assert!(s.contains("1 pending"));
        assert!(s.contains("3 completed"));
        assert!(!s.contains("failed"));
    }

    #[test]
    fn test_status_counts_empty() {
        let counts = StatusCounts::default();
        assert_eq!(counts.summary(), "no tasks");
    }

    #[test]
    fn test_format_filtered_task_list() {
        let tasks = vec![
            TaskEntry::new(1, "a"),
            TaskEntry::new(2, "b"),
        ];
        let refs: Vec<&TaskEntry> = tasks.iter().collect();
        let s = format_filtered_task_list(&refs, "pending");
        assert!(s.contains("pending"));
        assert!(s.contains("[1]"));
        assert!(s.contains("[2]"));
    }

    #[test]
    fn test_format_filtered_task_list_empty() {
        let s = format_filtered_task_list(&[], "running");
        assert!(s.contains("No tasks with status 'running'"));
    }

    #[test]
    fn test_format_dependency_graph_no_deps() {
        let tasks = vec![TaskEntry::new(1, "a"), TaskEntry::new(2, "b")];
        let s = format_dependency_graph(&tasks);
        assert!(s.contains("No task dependencies"));
    }

    #[test]
    fn test_format_dependency_graph_with_deps() {
        let tasks = vec![
            TaskEntry::new(1, "build"),
            TaskEntry::new(2, "test").with_dependency(1),
            TaskEntry::new(3, "deploy").with_dependency(1).with_dependency(2),
        ];
        let s = format_dependency_graph(&tasks);
        assert!(s.contains("Task Dependencies"));
        assert!(s.contains("#2 test"));
        assert!(s.contains("#1 (build)"));
    }

    #[test]
    fn test_format_task_summary() {
        let counts = StatusCounts {
            pending: 1,
            running: 2,
            completed: 5,
            failed: 1,
            cancelled: 0,
        };
        let s = format_task_summary(&counts);
        assert!(s.contains("Total: 9"));
        assert!(s.contains("Running: 2"));
        assert!(s.contains("Failed: 1"));
    }

    #[test]
    fn test_format_duration() {
        assert_eq!(format_duration(5), "5s");
        assert_eq!(format_duration(90), "1m 30s");
        assert_eq!(format_duration(3661), "1h 1m");
    }

    #[tokio::test]
    async fn test_execute_list() {
        let cmd = TasksCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("No background tasks"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_summary() {
        let cmd = TasksCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("summary", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Task Summary"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_deps() {
        let cmd = TasksCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("deps", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("No task dependencies"));
            }
            _ => panic!("Expected Message"),
        }
    }
}
