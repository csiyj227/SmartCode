use std::collections::HashMap;
use std::time::{Duration, Instant};

use anyhow::{bail, Context};

use super::types::{TaskEvent, TaskId, TaskInfo, TaskKind, TaskStatus};

/// Central registry for all background tasks.
///
/// Tracks task lifecycle, output, and events. Modeled after SmartCode's
/// task registry in AppState, but as a dedicated struct with explicit methods
/// for state transitions and queries.
pub struct TaskManager {
    tasks: HashMap<TaskId, TaskInfo>,
    task_output: HashMap<TaskId, Vec<String>>,
    event_log: Vec<TaskEvent>,
    max_concurrent: usize,
    max_history: usize,
}

impl TaskManager {
    /// Create a new task manager with the given concurrency limit.
    pub fn new(max_concurrent: usize) -> Self {
        Self {
            tasks: HashMap::new(),
            task_output: HashMap::new(),
            event_log: Vec::new(),
            max_concurrent,
            max_history: 1000,
        }
    }

    /// Create a new task in Pending status and return its ID.
    pub fn create_task(&mut self, kind: TaskKind, name: &str) -> TaskId {
        let info = TaskInfo::new(kind, name);
        let id = info.id.clone();
        self.task_output.insert(id.clone(), Vec::new());
        self.tasks.insert(id.clone(), info);
        id
    }

    /// Transition a task to Running status.
    pub fn start_task(&mut self, id: &TaskId) -> anyhow::Result<()> {
        let task = self
            .tasks
            .get_mut(id)
            .context(format!("Task not found: {}", id))?;
        if task.status != TaskStatus::Pending && task.status != TaskStatus::Paused {
            bail!(
                "Cannot start task {} in status {}",
                id,
                task.status
            );
        }
        task.status = TaskStatus::Running;
        task.started_at = Some(Instant::now());
        self.emit_event(TaskEvent::Started(id.clone()));
        self.emit_event(TaskEvent::StatusChanged(
            id.clone(),
            TaskStatus::Running,
        ));
        Ok(())
    }

    /// Mark a task as successfully completed.
    pub fn complete_task(&mut self, id: &TaskId, exit_code: Option<i32>) -> anyhow::Result<()> {
        let task = self
            .tasks
            .get_mut(id)
            .context(format!("Task not found: {}", id))?;
        if task.is_done() {
            bail!("Task {} is already in terminal state: {}", id, task.status);
        }
        let status = TaskStatus::Completed { exit_code };
        task.status = status.clone();
        task.completed_at = Some(Instant::now());
        self.emit_event(TaskEvent::StatusChanged(id.clone(), status.clone()));
        self.emit_event(TaskEvent::Completed(id.clone(), status));
        Ok(())
    }

    /// Mark a task as failed with an error message.
    pub fn fail_task(&mut self, id: &TaskId, error: &str) -> anyhow::Result<()> {
        let task = self
            .tasks
            .get_mut(id)
            .context(format!("Task not found: {}", id))?;
        if task.is_done() {
            bail!("Task {} is already in terminal state: {}", id, task.status);
        }
        let status = TaskStatus::Failed {
            error: error.to_string(),
        };
        task.status = status.clone();
        task.completed_at = Some(Instant::now());
        self.emit_event(TaskEvent::Error(id.clone(), error.to_string()));
        self.emit_event(TaskEvent::StatusChanged(id.clone(), status.clone()));
        self.emit_event(TaskEvent::Completed(id.clone(), status));
        Ok(())
    }

    /// Cancel a running or pending task.
    pub fn cancel_task(&mut self, id: &TaskId) -> anyhow::Result<()> {
        let task = self
            .tasks
            .get_mut(id)
            .context(format!("Task not found: {}", id))?;
        if task.is_done() {
            bail!("Task {} is already in terminal state: {}", id, task.status);
        }
        task.status = TaskStatus::Cancelled;
        task.completed_at = Some(Instant::now());
        self.emit_event(TaskEvent::StatusChanged(
            id.clone(),
            TaskStatus::Cancelled,
        ));
        self.emit_event(TaskEvent::Completed(
            id.clone(),
            TaskStatus::Cancelled,
        ));
        Ok(())
    }

    /// Pause a running task.
    pub fn pause_task(&mut self, id: &TaskId) -> anyhow::Result<()> {
        let task = self
            .tasks
            .get_mut(id)
            .context(format!("Task not found: {}", id))?;
        if task.status != TaskStatus::Running {
            bail!(
                "Cannot pause task {} in status {}",
                id,
                task.status
            );
        }
        task.status = TaskStatus::Paused;
        self.emit_event(TaskEvent::StatusChanged(id.clone(), TaskStatus::Paused));
        Ok(())
    }

    /// Look up a task by ID.
    pub fn get_task(&self, id: &TaskId) -> Option<&TaskInfo> {
        self.tasks.get(id)
    }

    /// Return all tasks that are currently running.
    pub fn list_running(&self) -> Vec<&TaskInfo> {
        self.tasks.values().filter(|t| t.is_running()).collect()
    }

    /// Return all tracked tasks.
    pub fn list_all(&self) -> Vec<&TaskInfo> {
        self.tasks.values().collect()
    }

    /// Return all tasks of a given kind.
    pub fn list_by_kind(&self, kind: &TaskKind) -> Vec<&TaskInfo> {
        self.tasks
            .values()
            .filter(|t| &t.kind == kind)
            .collect()
    }

    /// Number of currently running tasks.
    pub fn running_count(&self) -> usize {
        self.tasks.values().filter(|t| t.is_running()).count()
    }

    /// Returns true if more tasks can be started without exceeding the concurrency limit.
    pub fn can_start_more(&self) -> bool {
        self.running_count() < self.max_concurrent
    }

    /// Remove completed tasks older than `max_age`.
    pub fn cleanup_completed(&mut self, max_age: Duration) {
        let cutoff = Instant::now() - max_age;
        let to_remove: Vec<TaskId> = self
            .tasks
            .iter()
            .filter(|(_, t)| {
                t.is_done() && t.completed_at.map_or(false, |c| c < cutoff)
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in to_remove {
            self.tasks.remove(&id);
            self.task_output.remove(&id);
        }
    }

    /// Append a line of output to a task's output buffer.
    pub fn append_output(&mut self, id: &TaskId, line: &str) {
        if let Some(task) = self.tasks.get_mut(id) {
            task.output_lines += 1;
        }
        self.task_output
            .entry(id.clone())
            .or_default()
            .push(line.to_string());
        self.emit_event(TaskEvent::Output(id.clone(), line.to_string()));
    }

    /// Get all output lines for a task.
    pub fn get_output(&self, id: &TaskId) -> Option<Vec<&str>> {
        self.task_output
            .get(id)
            .map(|lines| lines.iter().map(|s| s.as_str()).collect())
    }

    /// Return the last `n` events from the event log.
    pub fn recent_events(&self, n: usize) -> &[TaskEvent] {
        let len = self.event_log.len();
        if n >= len {
            &self.event_log
        } else {
            &self.event_log[len - n..]
        }
    }

    /// Produce a human-readable summary of task counts by status.
    pub fn summary(&self) -> String {
        let mut running = 0usize;
        let mut pending = 0usize;
        let mut completed = 0usize;
        let mut failed = 0usize;
        let mut cancelled = 0usize;
        let mut paused = 0usize;

        for task in self.tasks.values() {
            match &task.status {
                TaskStatus::Running => running += 1,
                TaskStatus::Pending => pending += 1,
                TaskStatus::Completed { .. } => completed += 1,
                TaskStatus::Failed { .. } => failed += 1,
                TaskStatus::Cancelled => cancelled += 1,
                TaskStatus::Paused => paused += 1,
            }
        }

        let mut parts = Vec::new();
        if running > 0 {
            parts.push(format!("{} running", running));
        }
        if pending > 0 {
            parts.push(format!("{} pending", pending));
        }
        if paused > 0 {
            parts.push(format!("{} paused", paused));
        }
        if completed > 0 {
            parts.push(format!("{} completed", completed));
        }
        if failed > 0 {
            parts.push(format!("{} failed", failed));
        }
        if cancelled > 0 {
            parts.push(format!("{} cancelled", cancelled));
        }
        if parts.is_empty() {
            "no tasks".to_string()
        } else {
            parts.join(", ")
        }
    }

    /// Find a task by its name (first match).
    pub fn find_by_name(&self, name: &str) -> Option<&TaskInfo> {
        self.tasks.values().find(|t| t.name == name)
    }

    fn emit_event(&mut self, event: TaskEvent) {
        self.event_log.push(event);
        // Trim old events if we exceed max_history
        if self.event_log.len() > self.max_history * 2 {
            self.event_log.drain(..self.max_history);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_manager() -> TaskManager {
        TaskManager::new(4)
    }

    #[test]
    fn create_and_get_task() {
        let mut mgr = make_manager();
        let id = mgr.create_task(TaskKind::Shell, "ls -la");
        let task = mgr.get_task(&id).unwrap();
        assert_eq!(task.name, "ls -la");
        assert_eq!(task.kind, TaskKind::Shell);
        assert_eq!(task.status, TaskStatus::Pending);
    }

    #[test]
    fn start_task_transitions_to_running() {
        let mut mgr = make_manager();
        let id = mgr.create_task(TaskKind::Shell, "npm test");
        mgr.start_task(&id).unwrap();
        let task = mgr.get_task(&id).unwrap();
        assert!(task.is_running());
        assert!(task.started_at.is_some());
    }

    #[test]
    fn complete_task_sets_exit_code() {
        let mut mgr = make_manager();
        let id = mgr.create_task(TaskKind::Shell, "build");
        mgr.start_task(&id).unwrap();
        mgr.complete_task(&id, Some(0)).unwrap();
        let task = mgr.get_task(&id).unwrap();
        assert!(task.is_done());
        assert_eq!(task.status, TaskStatus::Completed { exit_code: Some(0) });
        assert!(task.completed_at.is_some());
    }

    #[test]
    fn fail_task_records_error() {
        let mut mgr = make_manager();
        let id = mgr.create_task(TaskKind::Agent, "review");
        mgr.start_task(&id).unwrap();
        mgr.fail_task(&id, "timeout").unwrap();
        let task = mgr.get_task(&id).unwrap();
        assert_eq!(
            task.status,
            TaskStatus::Failed {
                error: "timeout".into()
            }
        );
    }

    #[test]
    fn cancel_task() {
        let mut mgr = make_manager();
        let id = mgr.create_task(TaskKind::Shell, "long-running");
        mgr.start_task(&id).unwrap();
        mgr.cancel_task(&id).unwrap();
        let task = mgr.get_task(&id).unwrap();
        assert_eq!(task.status, TaskStatus::Cancelled);
        assert!(task.is_done());
    }

    #[test]
    fn pause_and_resume_task() {
        let mut mgr = make_manager();
        let id = mgr.create_task(TaskKind::Shell, "server");
        mgr.start_task(&id).unwrap();
        mgr.pause_task(&id).unwrap();
        assert_eq!(mgr.get_task(&id).unwrap().status, TaskStatus::Paused);
        // Resume by starting again
        mgr.start_task(&id).unwrap();
        assert!(mgr.get_task(&id).unwrap().is_running());
    }

    #[test]
    fn cannot_start_completed_task() {
        let mut mgr = make_manager();
        let id = mgr.create_task(TaskKind::Shell, "done");
        mgr.start_task(&id).unwrap();
        mgr.complete_task(&id, Some(0)).unwrap();
        assert!(mgr.start_task(&id).is_err());
    }

    #[test]
    fn cannot_complete_twice() {
        let mut mgr = make_manager();
        let id = mgr.create_task(TaskKind::Shell, "x");
        mgr.start_task(&id).unwrap();
        mgr.complete_task(&id, None).unwrap();
        assert!(mgr.complete_task(&id, None).is_err());
    }

    #[test]
    fn list_running_tasks() {
        let mut mgr = make_manager();
        let id1 = mgr.create_task(TaskKind::Shell, "a");
        let id2 = mgr.create_task(TaskKind::Shell, "b");
        let _id3 = mgr.create_task(TaskKind::Agent, "c");
        mgr.start_task(&id1).unwrap();
        mgr.start_task(&id2).unwrap();
        assert_eq!(mgr.list_running().len(), 2);
        assert_eq!(mgr.running_count(), 2);
    }

    #[test]
    fn list_by_kind() {
        let mut mgr = make_manager();
        mgr.create_task(TaskKind::Shell, "a");
        mgr.create_task(TaskKind::Shell, "b");
        mgr.create_task(TaskKind::Agent, "c");
        assert_eq!(mgr.list_by_kind(&TaskKind::Shell).len(), 2);
        assert_eq!(mgr.list_by_kind(&TaskKind::Agent).len(), 1);
        assert_eq!(mgr.list_by_kind(&TaskKind::Dream).len(), 0);
    }

    #[test]
    fn can_start_more_respects_limit() {
        let mut mgr = TaskManager::new(2);
        assert!(mgr.can_start_more());
        let id1 = mgr.create_task(TaskKind::Shell, "a");
        mgr.start_task(&id1).unwrap();
        assert!(mgr.can_start_more());
        let id2 = mgr.create_task(TaskKind::Shell, "b");
        mgr.start_task(&id2).unwrap();
        assert!(!mgr.can_start_more());
        // Completing one frees a slot
        mgr.complete_task(&id1, Some(0)).unwrap();
        assert!(mgr.can_start_more());
    }

    #[test]
    fn append_and_get_output() {
        let mut mgr = make_manager();
        let id = mgr.create_task(TaskKind::Shell, "echo");
        mgr.append_output(&id, "hello");
        mgr.append_output(&id, "world");
        let output = mgr.get_output(&id).unwrap();
        assert_eq!(output, vec!["hello", "world"]);
        assert_eq!(mgr.get_task(&id).unwrap().output_lines, 2);
    }

    #[test]
    fn get_output_missing_task() {
        let mgr = make_manager();
        let missing = TaskId::new("nonexistent");
        assert!(mgr.get_output(&missing).is_none());
    }

    #[test]
    fn summary_format() {
        let mut mgr = make_manager();
        assert_eq!(mgr.summary(), "no tasks");

        let id1 = mgr.create_task(TaskKind::Shell, "a");
        let id2 = mgr.create_task(TaskKind::Shell, "b");
        let id3 = mgr.create_task(TaskKind::Agent, "c");
        mgr.start_task(&id1).unwrap();
        mgr.start_task(&id2).unwrap();
        mgr.start_task(&id3).unwrap();
        mgr.complete_task(&id2, Some(0)).unwrap();
        mgr.fail_task(&id3, "err").unwrap();

        let s = mgr.summary();
        assert!(s.contains("1 running"));
        assert!(s.contains("1 completed"));
        assert!(s.contains("1 failed"));
    }

    #[test]
    fn find_by_name() {
        let mut mgr = make_manager();
        mgr.create_task(TaskKind::Shell, "deploy");
        mgr.create_task(TaskKind::Agent, "review");
        let found = mgr.find_by_name("deploy").unwrap();
        assert_eq!(found.name, "deploy");
        assert!(mgr.find_by_name("nonexistent").is_none());
    }

    #[test]
    fn recent_events() {
        let mut mgr = make_manager();
        let id = mgr.create_task(TaskKind::Shell, "test");
        mgr.start_task(&id).unwrap();
        mgr.complete_task(&id, Some(0)).unwrap();
        let events = mgr.recent_events(2);
        assert_eq!(events.len(), 2);
        // Last events should be StatusChanged(Completed) and Completed
        assert!(matches!(&events[0], TaskEvent::StatusChanged(_, TaskStatus::Completed { .. })));
        assert!(matches!(&events[1], TaskEvent::Completed(_, TaskStatus::Completed { .. })));
    }

    #[test]
    fn list_all_returns_everything() {
        let mut mgr = make_manager();
        mgr.create_task(TaskKind::Shell, "a");
        mgr.create_task(TaskKind::Agent, "b");
        mgr.create_task(TaskKind::Dream, "c");
        assert_eq!(mgr.list_all().len(), 3);
    }

    #[test]
    fn task_not_found_errors() {
        let mut mgr = make_manager();
        let missing = TaskId::new("ghost");
        assert!(mgr.start_task(&missing).is_err());
        assert!(mgr.complete_task(&missing, None).is_err());
        assert!(mgr.fail_task(&missing, "x").is_err());
        assert!(mgr.cancel_task(&missing).is_err());
        assert!(mgr.pause_task(&missing).is_err());
    }
}
