use std::collections::{HashMap, HashSet, VecDeque};

#[allow(unused_imports)]
use super::types::{CoordinatorTask, CoordinatorTaskStatus, TaskPriority, TaskResult};

/// Resource constraint for scheduling. A task may require a named resource;
/// the scheduler ensures no two running tasks hold the same resource.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ResourceConstraint {
    pub name: String,
}

impl ResourceConstraint {
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into() }
    }
}

/// Entry in the scheduler that augments a `CoordinatorTask` with resource info.
#[derive(Debug)]
struct SchedulerEntry {
    task: CoordinatorTask,
    resources: Vec<ResourceConstraint>,
}

/// Task scheduler with priority queue, dependency resolution, and resource constraints.
///
/// Tasks are ordered by priority (highest first). A task is *ready* when:
/// 1. Its status is `Pending`.
/// 2. All of its dependencies have status `Completed`.
/// 3. None of the resources it requires are held by a currently running task.
#[derive(Debug)]
pub struct TaskScheduler {
    entries: Vec<SchedulerEntry>,
    /// Resources currently held by running tasks: resource -> task_id.
    held_resources: HashMap<String, String>,
    completed_ids: HashSet<String>,
    failed_ids: HashSet<String>,
}

impl TaskScheduler {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            held_resources: HashMap::new(),
            completed_ids: HashSet::new(),
            failed_ids: HashSet::new(),
        }
    }

    /// Add a task with optional resource constraints.
    pub fn add_task(&mut self, task: CoordinatorTask, resources: Vec<ResourceConstraint>) {
        self.entries.push(SchedulerEntry { task, resources });
    }

    /// Return the next task(s) that are ready to run, sorted by descending priority.
    /// `max` limits how many tasks to return.
    pub fn schedule_next(&self, max: usize) -> Vec<&CoordinatorTask> {
        let mut ready: Vec<&SchedulerEntry> = self
            .entries
            .iter()
            .filter(|e| matches!(e.task.status, CoordinatorTaskStatus::Pending))
            .filter(|e| self.dependencies_met(&e.task))
            .filter(|e| self.resources_available(&e.resources, &e.task.id))
            .collect();

        // Sort by priority descending.
        ready.sort_by(|a, b| b.task.priority.cmp(&a.task.priority));
        ready.truncate(max);
        ready.into_iter().map(|e| &e.task).collect()
    }

    /// Mark a task as running and acquire its resources.
    pub fn start_task(&mut self, task_id: &str) -> Result<(), String> {
        let entry = self
            .entries
            .iter_mut()
            .find(|e| e.task.id == task_id)
            .ok_or_else(|| format!("Task '{}' not found", task_id))?;

        if !matches!(entry.task.status, CoordinatorTaskStatus::Pending) {
            return Err(format!(
                "Task '{}' is not Pending (status: {:?})",
                task_id, entry.task.status
            ));
        }

        entry.task.status = CoordinatorTaskStatus::Running;

        // Acquire resources.
        let resources: Vec<ResourceConstraint> = entry.resources.clone();
        for rc in &resources {
            self.held_resources
                .insert(rc.name.clone(), task_id.to_string());
        }

        Ok(())
    }

    /// Mark a task as completed and release its resources.
    pub fn mark_complete(&mut self, task_id: &str, result: TaskResult) -> Result<(), String> {
        let entry = self
            .entries
            .iter_mut()
            .find(|e| e.task.id == task_id)
            .ok_or_else(|| format!("Task '{}' not found", task_id))?;

        if !matches!(entry.task.status, CoordinatorTaskStatus::Running) {
            return Err(format!(
                "Task '{}' is not Running (status: {:?})",
                task_id, entry.task.status
            ));
        }

        entry.task.status = CoordinatorTaskStatus::Completed;
        entry.task.result = Some(result);
        self.completed_ids.insert(task_id.to_string());
        self.release_resources(task_id);
        Ok(())
    }

    /// Mark a task as failed and release its resources.
    pub fn mark_failed(&mut self, task_id: &str, error: String) -> Result<(), String> {
        let entry = self
            .entries
            .iter_mut()
            .find(|e| e.task.id == task_id)
            .ok_or_else(|| format!("Task '{}' not found", task_id))?;

        if !matches!(
            entry.task.status,
            CoordinatorTaskStatus::Running | CoordinatorTaskStatus::Pending
        ) {
            return Err(format!(
                "Task '{}' cannot be failed (status: {:?})",
                task_id, entry.task.status
            ));
        }

        entry.task.status = CoordinatorTaskStatus::Failed(error);
        self.failed_ids.insert(task_id.to_string());
        self.release_resources(task_id);
        Ok(())
    }

    /// Detect cycles (deadlocks) in the dependency graph.
    ///
    /// Returns a list of task IDs involved in a cycle, or an empty vec if none found.
    pub fn detect_deadlocks(&self) -> Vec<String> {
        // Build adjacency list: task -> dependencies.
        let id_to_deps: HashMap<&str, &Vec<String>> = self
            .entries
            .iter()
            .map(|e| (e.task.id.as_str(), &e.task.dependencies))
            .collect();

        let ids: Vec<&str> = self.entries.iter().map(|e| e.task.id.as_str()).collect();

        // Kahn's algorithm to detect cycles.
        let mut in_degree: HashMap<&str, usize> = HashMap::new();
        for &id in &ids {
            in_degree.entry(id).or_insert(0);
        }
        for entry in &self.entries {
            for dep in &entry.task.dependencies {
                if id_to_deps.contains_key(dep.as_str()) {
                    *in_degree.entry(entry.task.id.as_str()).or_insert(0) += 1;
                }
            }
        }

        // Incorrect in_degree computation above counts dependencies that are known tasks.
        // Recompute properly: in_degree[t] = number of t's dependencies that are in the graph.
        let mut in_deg: HashMap<&str, usize> = ids.iter().map(|&id| (id, 0usize)).collect();
        for entry in &self.entries {
            let count = entry
                .task
                .dependencies
                .iter()
                .filter(|d| id_to_deps.contains_key(d.as_str()))
                .count();
            *in_deg.entry(entry.task.id.as_str()).or_insert(0) = count;
        }

        let mut queue: VecDeque<&str> = VecDeque::new();
        for (&id, &deg) in &in_deg {
            if deg == 0 {
                queue.push_back(id);
            }
        }

        let mut visited = 0usize;
        while let Some(id) = queue.pop_front() {
            visited += 1;
            // For each task that depends on `id`, reduce its in_degree.
            for entry in &self.entries {
                if entry.task.dependencies.iter().any(|d| d == id) {
                    if let Some(deg) = in_deg.get_mut(entry.task.id.as_str()) {
                        *deg -= 1;
                        if *deg == 0 {
                            queue.push_back(entry.task.id.as_str());
                        }
                    }
                }
            }
        }

        if visited == ids.len() {
            Vec::new() // No cycle.
        } else {
            // Return all tasks still with in_degree > 0.
            in_deg
                .into_iter()
                .filter(|(_, deg)| *deg > 0)
                .map(|(id, _)| id.to_string())
                .collect()
        }
    }

    /// Total number of tasks in the scheduler.
    pub fn task_count(&self) -> usize {
        self.entries.len()
    }

    /// Number of currently running tasks.
    pub fn running_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|e| matches!(e.task.status, CoordinatorTaskStatus::Running))
            .count()
    }

    /// Number of completed tasks.
    pub fn completed_count(&self) -> usize {
        self.completed_ids.len()
    }

    /// Number of failed tasks.
    pub fn failed_count(&self) -> usize {
        self.failed_ids.len()
    }

    // -- private helpers --

    fn dependencies_met(&self, task: &CoordinatorTask) -> bool {
        task.dependencies
            .iter()
            .all(|dep| self.completed_ids.contains(dep))
    }

    fn resources_available(&self, resources: &[ResourceConstraint], _task_id: &str) -> bool {
        resources.iter().all(|rc| !self.held_resources.contains_key(&rc.name))
    }

    fn release_resources(&mut self, task_id: &str) {
        self.held_resources.retain(|_, tid| tid != task_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coordinator::types::AgentType;
    use std::time::Duration;

    fn task(id: &str) -> CoordinatorTask {
        CoordinatorTask::new(id, format!("Task {}", id), AgentType::General)
    }

    fn result() -> TaskResult {
        TaskResult::new("done".into(), vec![], 0, Duration::from_millis(1))
    }

    #[test]
    fn test_schedule_next_by_priority() {
        let mut sched = TaskScheduler::new();
        sched.add_task(task("lo").with_priority(TaskPriority::Low), vec![]);
        sched.add_task(task("hi").with_priority(TaskPriority::Critical), vec![]);
        sched.add_task(task("mid").with_priority(TaskPriority::Normal), vec![]);

        let next = sched.schedule_next(2);
        assert_eq!(next.len(), 2);
        assert_eq!(next[0].id, "hi");
        assert_eq!(next[1].id, "mid");
    }

    #[test]
    fn test_dependency_blocks_task() {
        let mut sched = TaskScheduler::new();
        sched.add_task(task("a"), vec![]);
        let mut b = task("b");
        b.dependencies = vec!["a".into()];
        sched.add_task(b, vec![]);

        let next = sched.schedule_next(10);
        assert_eq!(next.len(), 1);
        assert_eq!(next[0].id, "a");
    }

    #[test]
    fn test_dependency_resolved_after_complete() {
        let mut sched = TaskScheduler::new();
        sched.add_task(task("a"), vec![]);
        let mut b = task("b");
        b.dependencies = vec!["a".into()];
        sched.add_task(b, vec![]);

        sched.start_task("a").unwrap();
        sched.mark_complete("a", result()).unwrap();

        let next = sched.schedule_next(10);
        assert_eq!(next.len(), 1);
        assert_eq!(next[0].id, "b");
    }

    #[test]
    fn test_resource_constraint_blocks() {
        let mut sched = TaskScheduler::new();
        let rc = ResourceConstraint::new("gpu");
        sched.add_task(task("a"), vec![rc.clone()]);
        sched.add_task(task("b"), vec![rc]);

        sched.start_task("a").unwrap();
        // b needs gpu which is held by a
        let next = sched.schedule_next(10);
        assert!(next.is_empty());
    }

    #[test]
    fn test_resource_released_on_complete() {
        let mut sched = TaskScheduler::new();
        let rc = ResourceConstraint::new("gpu");
        sched.add_task(task("a"), vec![rc.clone()]);
        sched.add_task(task("b"), vec![rc]);

        sched.start_task("a").unwrap();
        sched.mark_complete("a", result()).unwrap();

        let next = sched.schedule_next(10);
        assert_eq!(next.len(), 1);
        assert_eq!(next[0].id, "b");
    }

    #[test]
    fn test_resource_released_on_failure() {
        let mut sched = TaskScheduler::new();
        let rc = ResourceConstraint::new("lock");
        sched.add_task(task("a"), vec![rc.clone()]);
        sched.add_task(task("b"), vec![rc]);

        sched.start_task("a").unwrap();
        sched.mark_failed("a", "crash".into()).unwrap();

        let next = sched.schedule_next(10);
        assert_eq!(next.len(), 1);
        assert_eq!(next[0].id, "b");
    }

    #[test]
    fn test_detect_deadlock_cycle() {
        let mut sched = TaskScheduler::new();
        let mut a = task("a");
        a.dependencies = vec!["b".into()];
        let mut b = task("b");
        b.dependencies = vec!["a".into()];
        sched.add_task(a, vec![]);
        sched.add_task(b, vec![]);

        let deadlocked = sched.detect_deadlocks();
        assert!(!deadlocked.is_empty());
        assert!(deadlocked.contains(&"a".to_string()));
        assert!(deadlocked.contains(&"b".to_string()));
    }

    #[test]
    fn test_detect_no_deadlock() {
        let mut sched = TaskScheduler::new();
        sched.add_task(task("a"), vec![]);
        let mut b = task("b");
        b.dependencies = vec!["a".into()];
        sched.add_task(b, vec![]);

        let deadlocked = sched.detect_deadlocks();
        assert!(deadlocked.is_empty());
    }

    #[test]
    fn test_mark_complete_wrong_state() {
        let mut sched = TaskScheduler::new();
        sched.add_task(task("a"), vec![]);
        // Trying to complete a Pending task should fail.
        let err = sched.mark_complete("a", result());
        assert!(err.is_err());
    }

    #[test]
    fn test_start_task_not_found() {
        let mut sched = TaskScheduler::new();
        assert!(sched.start_task("ghost").is_err());
    }

    #[test]
    fn test_counters() {
        let mut sched = TaskScheduler::new();
        sched.add_task(task("a"), vec![]);
        sched.add_task(task("b"), vec![]);
        assert_eq!(sched.task_count(), 2);
        assert_eq!(sched.running_count(), 0);

        sched.start_task("a").unwrap();
        assert_eq!(sched.running_count(), 1);

        sched.mark_complete("a", result()).unwrap();
        assert_eq!(sched.completed_count(), 1);
        assert_eq!(sched.running_count(), 0);

        sched.start_task("b").unwrap();
        sched.mark_failed("b", "err".into()).unwrap();
        assert_eq!(sched.failed_count(), 1);
    }
}
