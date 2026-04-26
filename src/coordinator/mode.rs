use anyhow::{anyhow, bail};

use super::types::{
    AgentAssignment, AgentType, CoordinatorTask, CoordinatorTaskStatus, TaskPriority, TaskResult,
};

/// How the coordinator schedules tasks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoordinatorMode {
    /// Tasks run one at a time in the order they were added.
    Sequential,
    /// Independent tasks run concurrently up to `max_concurrent`.
    Parallel,
    /// Tasks form a pipeline — each stage feeds the next.
    Pipeline,
}

impl std::fmt::Display for CoordinatorMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Sequential => write!(f, "Sequential"),
            Self::Parallel => write!(f, "Parallel"),
            Self::Pipeline => write!(f, "Pipeline"),
        }
    }
}

/// Orchestrates multiple agent tasks with dependency tracking and concurrency control.
#[derive(Debug)]
pub struct Coordinator {
    tasks: Vec<CoordinatorTask>,
    assignments: Vec<AgentAssignment>,
    mode: CoordinatorMode,
    max_concurrent: usize,
    completed_count: usize,
    failed_count: usize,
}

impl Coordinator {
    /// Create a new coordinator with the given scheduling mode and concurrency limit.
    pub fn new(mode: CoordinatorMode, max_concurrent: usize) -> Self {
        Self {
            tasks: Vec::new(),
            assignments: Vec::new(),
            mode,
            max_concurrent: max_concurrent.max(1),
            completed_count: 0,
            failed_count: 0,
        }
    }

    /// Add a single task. Returns `&mut Self` for chaining.
    pub fn add_task(&mut self, task: CoordinatorTask) -> &mut Self {
        self.tasks.push(task);
        self
    }

    /// Add multiple tasks at once. Returns `&mut Self` for chaining.
    pub fn add_tasks(&mut self, tasks: Vec<CoordinatorTask>) -> &mut Self {
        self.tasks.extend(tasks);
        self
    }

    /// Returns tasks that are ready to run: status is `Pending`, all dependencies are
    /// satisfied (completed), and the number of currently running/assigned tasks is below
    /// the concurrency limit.
    pub fn get_next_tasks(&self) -> Vec<&CoordinatorTask> {
        let running_count = self.running_count();
        let available_slots = self.max_concurrent.saturating_sub(running_count);

        if available_slots == 0 {
            return Vec::new();
        }

        let mut ready: Vec<&CoordinatorTask> = self
            .tasks
            .iter()
            .filter(|t| matches!(t.status, CoordinatorTaskStatus::Pending))
            .filter(|t| self.dependencies_met(t))
            .collect();

        // In sequential mode, only yield one task at a time.
        if self.mode == CoordinatorMode::Sequential {
            ready.truncate(1);
        }

        // Sort by priority (highest first) then truncate to available slots.
        ready.sort_by(|a, b| b.priority.cmp(&a.priority));
        ready.truncate(available_slots);
        ready
    }

    /// Assign a task to an agent.
    pub fn assign_task(&mut self, task_id: &str, agent_id: &str) -> anyhow::Result<()> {
        let task = self
            .find_task_mut(task_id)
            .ok_or_else(|| anyhow!("task '{}' not found", task_id))?;

        if !matches!(task.status, CoordinatorTaskStatus::Pending) {
            bail!(
                "task '{}' cannot be assigned: current status is {:?}",
                task_id,
                task.status
            );
        }

        let agent_type = task.agent_type.clone();
        task.status = CoordinatorTaskStatus::Assigned(agent_id.to_string());

        self.assignments.push(AgentAssignment::new(
            agent_id,
            agent_type,
            task_id,
        ));

        Ok(())
    }

    /// Mark a task as running. Typically called after `assign_task` when the agent begins work.
    pub fn start_task(&mut self, task_id: &str) -> anyhow::Result<()> {
        let task = self
            .find_task_mut(task_id)
            .ok_or_else(|| anyhow!("task '{}' not found", task_id))?;

        match &task.status {
            CoordinatorTaskStatus::Assigned(_) => {
                task.status = CoordinatorTaskStatus::Running;
                Ok(())
            }
            other => bail!(
                "task '{}' cannot be started: current status is {:?}",
                task_id,
                other
            ),
        }
    }

    /// Mark a task as completed with the given result.
    pub fn complete_task(&mut self, task_id: &str, result: TaskResult) -> anyhow::Result<()> {
        let task = self
            .find_task_mut(task_id)
            .ok_or_else(|| anyhow!("task '{}' not found", task_id))?;

        match &task.status {
            CoordinatorTaskStatus::Running | CoordinatorTaskStatus::Assigned(_) => {
                task.status = CoordinatorTaskStatus::Completed;
                task.result = Some(result);
                self.completed_count += 1;

                // Remove corresponding assignment.
                self.assignments.retain(|a| a.task_id != task_id);
                Ok(())
            }
            other => bail!(
                "task '{}' cannot be completed: current status is {:?}",
                task_id,
                other
            ),
        }
    }

    /// Mark a task as failed with an error message.
    pub fn fail_task(&mut self, task_id: &str, error: String) -> anyhow::Result<()> {
        let task = self
            .find_task_mut(task_id)
            .ok_or_else(|| anyhow!("task '{}' not found", task_id))?;

        match &task.status {
            CoordinatorTaskStatus::Running
            | CoordinatorTaskStatus::Assigned(_)
            | CoordinatorTaskStatus::Pending => {
                task.status = CoordinatorTaskStatus::Failed(error);
                self.failed_count += 1;
                self.assignments.retain(|a| a.task_id != task_id);
                Ok(())
            }
            other => bail!(
                "task '{}' cannot be failed: current status is {:?}",
                task_id,
                other
            ),
        }
    }

    /// Cancel a pending or assigned task.
    pub fn cancel_task(&mut self, task_id: &str) -> anyhow::Result<()> {
        let task = self
            .find_task_mut(task_id)
            .ok_or_else(|| anyhow!("task '{}' not found", task_id))?;

        match &task.status {
            CoordinatorTaskStatus::Pending | CoordinatorTaskStatus::Assigned(_) => {
                task.status = CoordinatorTaskStatus::Cancelled;
                self.assignments.retain(|a| a.task_id != task_id);
                Ok(())
            }
            other => bail!(
                "task '{}' cannot be cancelled: current status is {:?}",
                task_id,
                other
            ),
        }
    }

    /// Returns `true` when every task has reached a terminal state.
    pub fn is_complete(&self) -> bool {
        self.tasks.iter().all(|t| t.status.is_terminal())
    }

    /// Returns `(completed_count, total_count)`.
    pub fn progress(&self) -> (usize, usize) {
        (self.completed_count, self.tasks.len())
    }

    /// Human-readable summary of coordinator state.
    pub fn summary(&self) -> String {
        let total = self.tasks.len();
        let pending = self
            .tasks
            .iter()
            .filter(|t| matches!(t.status, CoordinatorTaskStatus::Pending))
            .count();
        let running = self.running_count();
        let completed = self.completed_count;
        let failed = self.failed_count;
        let cancelled = self
            .tasks
            .iter()
            .filter(|t| matches!(t.status, CoordinatorTaskStatus::Cancelled))
            .count();

        format!(
            "Coordinator [{}] — {} total | {} pending | {} running | {} completed | {} failed | {} cancelled",
            self.mode, total, pending, running, completed, failed, cancelled,
        )
    }

    /// Find a task by id (immutable).
    pub fn find_task(&self, id: &str) -> Option<&CoordinatorTask> {
        self.tasks.iter().find(|t| t.id == id)
    }

    /// Find a task by id (mutable).
    pub fn find_task_mut(&mut self, id: &str) -> Option<&mut CoordinatorTask> {
        self.tasks.iter_mut().find(|t| t.id == id)
    }

    /// Returns all collected results for completed tasks.
    pub fn collect_results(&self) -> Vec<(&str, &TaskResult)> {
        self.tasks
            .iter()
            .filter_map(|t| {
                if let Some(ref result) = t.result {
                    Some((t.id.as_str(), result))
                } else {
                    None
                }
            })
            .collect()
    }

    /// Returns a list of task IDs for tasks that have failed, along with error messages.
    pub fn failed_tasks(&self) -> Vec<(&str, &str)> {
        self.tasks
            .iter()
            .filter_map(|t| {
                if let CoordinatorTaskStatus::Failed(ref err) = t.status {
                    Some((t.id.as_str(), err.as_str()))
                } else {
                    None
                }
            })
            .collect()
    }

    /// Get the current mode.
    pub fn mode(&self) -> CoordinatorMode {
        self.mode
    }

    /// Get the max concurrency setting.
    pub fn max_concurrent(&self) -> usize {
        self.max_concurrent
    }

    /// Get current assignment for a given agent.
    pub fn agent_assignment(&self, agent_id: &str) -> Option<&AgentAssignment> {
        self.assignments.iter().find(|a| a.agent_id == agent_id)
    }

    /// Get all current assignments.
    pub fn assignments(&self) -> &[AgentAssignment] {
        &self.assignments
    }

    /// Returns all tasks (immutable).
    pub fn tasks(&self) -> &[CoordinatorTask] {
        &self.tasks
    }

    // --- private helpers ---

    /// Count of tasks that are currently assigned or running.
    fn running_count(&self) -> usize {
        self.tasks
            .iter()
            .filter(|t| {
                matches!(
                    t.status,
                    CoordinatorTaskStatus::Assigned(_) | CoordinatorTaskStatus::Running
                )
            })
            .count()
    }

    /// Check whether all dependencies of a task are completed.
    fn dependencies_met(&self, task: &CoordinatorTask) -> bool {
        task.dependencies.iter().all(|dep_id| {
            self.tasks
                .iter()
                .any(|t| t.id == *dep_id && matches!(t.status, CoordinatorTaskStatus::Completed))
        })
    }
}

// ---------------------------------------------------------------------------
// Task Decomposition
// ---------------------------------------------------------------------------

/// Describes how to split a high-level task into subtasks.
#[derive(Debug, Clone)]
pub struct DecompositionPlan {
    /// Original task description.
    pub original: String,
    /// Ordered list of subtask descriptions with agent type hints.
    pub subtasks: Vec<SubtaskSpec>,
}

/// Specification for a single subtask within a decomposition plan.
#[derive(Debug, Clone)]
pub struct SubtaskSpec {
    pub description: String,
    pub agent_type: AgentType,
    pub priority: TaskPriority,
    /// IDs of subtasks that must complete before this one (indices into the plan).
    pub depends_on_indices: Vec<usize>,
    /// Estimated relative effort (1-10).
    pub effort: u8,
}

impl SubtaskSpec {
    pub fn new(description: impl Into<String>, agent_type: AgentType) -> Self {
        Self {
            description: description.into(),
            agent_type,
            priority: TaskPriority::Normal,
            depends_on_indices: Vec::new(),
            effort: 5,
        }
    }

    pub fn with_priority(mut self, priority: TaskPriority) -> Self {
        self.priority = priority;
        self
    }

    pub fn with_depends_on(mut self, indices: Vec<usize>) -> Self {
        self.depends_on_indices = indices;
        self
    }

    pub fn with_effort(mut self, effort: u8) -> Self {
        self.effort = effort.clamp(1, 10);
        self
    }
}

/// Decomposes a high-level task description into subtasks using keyword analysis.
///
/// The algorithm scans the description for action keywords and maps them to
/// appropriate agent types:
/// - "explore", "search", "find", "analyze" -> Explore agent
/// - "plan", "design", "architect" -> Plan agent
/// - "write", "implement", "code", "create", "build" -> CodeWriter agent
/// - "test", "verify", "validate", "check" -> TestRunner agent
///
/// Dependencies are inferred: Explore before Plan, Plan before CodeWriter,
/// CodeWriter before TestRunner.
pub fn decompose_task(description: &str) -> DecompositionPlan {
    let lower = description.to_lowercase();
    let mut subtasks: Vec<SubtaskSpec> = Vec::new();

    // Phase detection based on keywords
    let needs_explore = lower.contains("explore")
        || lower.contains("search")
        || lower.contains("find")
        || lower.contains("analyze")
        || lower.contains("understand");

    let needs_plan = lower.contains("plan")
        || lower.contains("design")
        || lower.contains("architect")
        || lower.contains("refactor");

    let needs_code = lower.contains("write")
        || lower.contains("implement")
        || lower.contains("code")
        || lower.contains("create")
        || lower.contains("build")
        || lower.contains("add")
        || lower.contains("fix");

    let needs_test = lower.contains("test")
        || lower.contains("verify")
        || lower.contains("validate")
        || lower.contains("check");

    // If no keywords match, default to a general task
    if !needs_explore && !needs_plan && !needs_code && !needs_test {
        subtasks.push(SubtaskSpec::new(
            description.to_string(),
            AgentType::General,
        ));
        return DecompositionPlan {
            original: description.to_string(),
            subtasks,
        };
    }

    let mut idx = 0usize;
    let mut explore_idx: Option<usize> = None;
    let mut plan_idx: Option<usize> = None;
    let mut code_idx: Option<usize> = None;

    if needs_explore {
        subtasks.push(
            SubtaskSpec::new(
                format!("Explore/analyze: {}", description),
                AgentType::Explore,
            )
            .with_priority(TaskPriority::High)
            .with_effort(3),
        );
        explore_idx = Some(idx);
        idx += 1;
    }

    if needs_plan {
        let mut spec = SubtaskSpec::new(
            format!("Plan/design: {}", description),
            AgentType::Plan,
        )
        .with_priority(TaskPriority::High)
        .with_effort(4);
        if let Some(ei) = explore_idx {
            spec = spec.with_depends_on(vec![ei]);
        }
        subtasks.push(spec);
        plan_idx = Some(idx);
        idx += 1;
    }

    if needs_code {
        let mut deps = Vec::new();
        if let Some(pi) = plan_idx {
            deps.push(pi);
        } else if let Some(ei) = explore_idx {
            deps.push(ei);
        }
        let mut spec = SubtaskSpec::new(
            format!("Implement: {}", description),
            AgentType::CodeWriter,
        )
        .with_effort(7);
        if !deps.is_empty() {
            spec = spec.with_depends_on(deps);
        }
        subtasks.push(spec);
        code_idx = Some(idx);
        idx += 1;
    }

    if needs_test {
        let mut deps = Vec::new();
        if let Some(ci) = code_idx {
            deps.push(ci);
        }
        let mut spec = SubtaskSpec::new(
            format!("Test/verify: {}", description),
            AgentType::TestRunner,
        )
        .with_effort(4);
        if !deps.is_empty() {
            spec = spec.with_depends_on(deps);
        }
        subtasks.push(spec);
        let _ = idx; // suppress unused warning
    }

    DecompositionPlan {
        original: description.to_string(),
        subtasks,
    }
}

/// Materializes a decomposition plan into concrete CoordinatorTasks with proper
/// dependency IDs and adds them to the coordinator. Returns the list of task IDs created.
pub fn apply_decomposition(
    coordinator: &mut Coordinator,
    plan: &DecompositionPlan,
    id_prefix: &str,
) -> Vec<String> {
    let task_ids: Vec<String> = plan
        .subtasks
        .iter()
        .enumerate()
        .map(|(i, _)| format!("{}-{}", id_prefix, i))
        .collect();

    for (i, spec) in plan.subtasks.iter().enumerate() {
        let deps: Vec<String> = spec
            .depends_on_indices
            .iter()
            .filter_map(|&idx| task_ids.get(idx).cloned())
            .collect();

        let task = CoordinatorTask::new(&task_ids[i], &spec.description, spec.agent_type.clone())
            .with_priority(spec.priority)
            .with_dependencies(deps);

        coordinator.add_task(task);
    }

    task_ids
}

// ---------------------------------------------------------------------------
// Agent Capability Matching
// ---------------------------------------------------------------------------

/// Describes an agent's capabilities for task matching.
#[derive(Debug, Clone)]
pub struct AgentCapability {
    pub agent_id: String,
    pub supported_types: Vec<AgentType>,
    /// Current load factor 0.0 (idle) to 1.0 (fully loaded).
    pub load: f64,
    /// Maximum number of concurrent tasks this agent can handle.
    pub max_tasks: usize,
    /// Number of tasks currently assigned.
    pub current_tasks: usize,
}

impl AgentCapability {
    pub fn new(agent_id: impl Into<String>, supported_types: Vec<AgentType>) -> Self {
        Self {
            agent_id: agent_id.into(),
            supported_types,
            load: 0.0,
            max_tasks: 1,
            current_tasks: 0,
        }
    }

    pub fn with_max_tasks(mut self, max: usize) -> Self {
        self.max_tasks = max.max(1);
        self
    }

    /// Returns true if this agent can accept more work.
    pub fn has_capacity(&self) -> bool {
        self.current_tasks < self.max_tasks
    }

    /// Returns true if this agent supports the given agent type.
    pub fn supports(&self, agent_type: &AgentType) -> bool {
        self.supported_types.contains(agent_type)
            || self.supported_types.contains(&AgentType::General)
    }
}

/// Finds the best agent for a given task based on capability matching and load.
///
/// Scoring algorithm:
/// - Exact type match: +10 points
/// - General (fallback) agent: +3 points
/// - Capacity available: required (skip agents at capacity)
/// - Lower load: +5 * (1.0 - load) points
///
/// Returns the agent_id of the best match, or None if no agent can handle the task.
pub fn match_agent_for_task<'a>(
    task: &CoordinatorTask,
    agents: &'a [AgentCapability],
) -> Option<&'a str> {
    let mut best_score: f64 = -1.0;
    let mut best_agent: Option<&str> = None;

    for agent in agents {
        if !agent.has_capacity() {
            continue;
        }

        let mut score: f64 = 0.0;

        // Exact type match
        if agent.supported_types.contains(&task.agent_type) {
            score += 10.0;
        } else if agent.supported_types.contains(&AgentType::General) {
            score += 3.0;
        } else {
            // Agent doesn't support this type at all
            continue;
        }

        // Load bonus: prefer less loaded agents
        score += 5.0 * (1.0 - agent.load);

        // Priority bonus: higher priority tasks prefer less loaded agents more
        let priority_multiplier = match task.priority {
            TaskPriority::Critical => 1.5,
            TaskPriority::High => 1.2,
            TaskPriority::Normal => 1.0,
            TaskPriority::Low => 0.8,
        };
        score *= priority_multiplier;

        if score > best_score {
            best_score = score;
            best_agent = Some(agent.agent_id.as_str());
        }
    }

    best_agent
}

// ---------------------------------------------------------------------------
// Result Merging Strategies
// ---------------------------------------------------------------------------

/// Strategy for merging results from multiple tasks/agents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeStrategy {
    /// Use the first successful result.
    FirstSuccess,
    /// Require consensus: all results must agree (output equality).
    Consensus,
    /// Aggregate all results into a combined output.
    Aggregation,
    /// Pick the result with the highest token efficiency (output length / tokens used).
    MostEfficient,
}

/// Outcome of a merge operation.
#[derive(Debug, Clone)]
pub struct MergeOutcome {
    pub strategy: MergeStrategy,
    pub merged_output: String,
    pub total_tokens: u64,
    pub total_files_changed: Vec<String>,
    pub contributing_task_ids: Vec<String>,
    pub consensus_reached: bool,
}

/// Merges multiple task results according to the specified strategy.
pub fn merge_results(
    results: &[(&str, &TaskResult)],
    strategy: MergeStrategy,
) -> Option<MergeOutcome> {
    if results.is_empty() {
        return None;
    }

    match strategy {
        MergeStrategy::FirstSuccess => {
            let (id, first) = results[0];
            Some(MergeOutcome {
                strategy,
                merged_output: first.output.clone(),
                total_tokens: first.tokens_used,
                total_files_changed: first.files_changed.clone(),
                contributing_task_ids: vec![id.to_string()],
                consensus_reached: true,
            })
        }

        MergeStrategy::Consensus => {
            let first_output = &results[0].1.output;
            let all_agree = results.iter().all(|(_, r)| &r.output == first_output);

            let total_tokens: u64 = results.iter().map(|(_, r)| r.tokens_used).sum();
            let all_ids: Vec<String> = results.iter().map(|(id, _)| id.to_string()).collect();

            let mut all_files: Vec<String> = results
                .iter()
                .flat_map(|(_, r)| r.files_changed.iter().cloned())
                .collect();
            all_files.sort();
            all_files.dedup();

            if all_agree {
                Some(MergeOutcome {
                    strategy,
                    merged_output: first_output.clone(),
                    total_tokens,
                    total_files_changed: all_files,
                    contributing_task_ids: all_ids,
                    consensus_reached: true,
                })
            } else {
                // No consensus: return aggregated with a flag
                let combined: Vec<String> = results
                    .iter()
                    .map(|(id, r)| format!("[{}]: {}", id, r.output))
                    .collect();
                Some(MergeOutcome {
                    strategy,
                    merged_output: combined.join("\n---\n"),
                    total_tokens,
                    total_files_changed: all_files,
                    contributing_task_ids: all_ids,
                    consensus_reached: false,
                })
            }
        }

        MergeStrategy::Aggregation => {
            let combined: Vec<String> = results
                .iter()
                .map(|(id, r)| format!("[{}]: {}", id, r.output))
                .collect();
            let total_tokens: u64 = results.iter().map(|(_, r)| r.tokens_used).sum();
            let all_ids: Vec<String> = results.iter().map(|(id, _)| id.to_string()).collect();
            let mut all_files: Vec<String> = results
                .iter()
                .flat_map(|(_, r)| r.files_changed.iter().cloned())
                .collect();
            all_files.sort();
            all_files.dedup();

            Some(MergeOutcome {
                strategy,
                merged_output: combined.join("\n"),
                total_tokens,
                total_files_changed: all_files,
                contributing_task_ids: all_ids,
                consensus_reached: true,
            })
        }

        MergeStrategy::MostEfficient => {
            // Pick the result with the best output-length-to-tokens ratio
            let best = results.iter().max_by(|(_, a), (_, b)| {
                let eff_a = if a.tokens_used > 0 {
                    a.output.len() as f64 / a.tokens_used as f64
                } else {
                    0.0
                };
                let eff_b = if b.tokens_used > 0 {
                    b.output.len() as f64 / b.tokens_used as f64
                } else {
                    0.0
                };
                eff_a
                    .partial_cmp(&eff_b)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });

            best.map(|(id, r)| MergeOutcome {
                strategy,
                merged_output: r.output.clone(),
                total_tokens: r.tokens_used,
                total_files_changed: r.files_changed.clone(),
                contributing_task_ids: vec![id.to_string()],
                consensus_reached: true,
            })
        }
    }
}

// ---------------------------------------------------------------------------
// Progress Tracking
// ---------------------------------------------------------------------------

/// Detailed progress information across all tasks and agents.
#[derive(Debug, Clone)]
pub struct CoordinatorProgress {
    pub total_tasks: usize,
    pub pending: usize,
    pub assigned: usize,
    pub running: usize,
    pub completed: usize,
    pub failed: usize,
    pub cancelled: usize,
    pub total_tokens_used: u64,
    pub active_agents: Vec<String>,
    /// Completion percentage (0.0 to 100.0).
    pub percent_complete: f64,
}

impl Coordinator {
    /// Returns detailed progress information.
    pub fn detailed_progress(&self) -> CoordinatorProgress {
        let mut pending = 0usize;
        let mut assigned = 0usize;
        let mut running = 0usize;
        let mut completed = 0usize;
        let mut failed = 0usize;
        let mut cancelled = 0usize;
        let mut total_tokens = 0u64;

        for task in &self.tasks {
            match &task.status {
                CoordinatorTaskStatus::Pending => pending += 1,
                CoordinatorTaskStatus::Assigned(_) => assigned += 1,
                CoordinatorTaskStatus::Running => running += 1,
                CoordinatorTaskStatus::Completed => {
                    completed += 1;
                    if let Some(ref r) = task.result {
                        total_tokens += r.tokens_used;
                    }
                }
                CoordinatorTaskStatus::Failed(_) => failed += 1,
                CoordinatorTaskStatus::Cancelled => cancelled += 1,
            }
        }

        let total = self.tasks.len();
        let terminal = completed + failed + cancelled;
        let percent = if total > 0 {
            (terminal as f64 / total as f64) * 100.0
        } else {
            100.0
        };

        let active_agents: Vec<String> = self
            .assignments
            .iter()
            .map(|a| a.agent_id.clone())
            .collect();

        CoordinatorProgress {
            total_tasks: total,
            pending,
            assigned,
            running,
            completed,
            failed,
            cancelled,
            total_tokens_used: total_tokens,
            active_agents,
            percent_complete: percent,
        }
    }

    /// Returns a formatted progress bar string.
    pub fn progress_bar(&self, width: usize) -> String {
        let prog = self.detailed_progress();
        let filled = if prog.total_tasks > 0 {
            (width as f64 * prog.percent_complete / 100.0).round() as usize
        } else {
            width
        };
        let empty = width.saturating_sub(filled);
        format!(
            "[{}{}] {:.1}% ({}/{})",
            "#".repeat(filled),
            "-".repeat(empty),
            prog.percent_complete,
            prog.completed,
            prog.total_tasks,
        )
    }
}

// ---------------------------------------------------------------------------
// Error Isolation
// ---------------------------------------------------------------------------

/// Per-agent error record for isolation tracking.
#[derive(Debug, Clone)]
pub struct AgentError {
    pub agent_id: String,
    pub task_id: String,
    pub error_message: String,
    pub is_fatal: bool,
}

/// Tracks errors per agent, supporting isolation decisions.
#[derive(Debug, Default)]
pub struct ErrorIsolation {
    errors: Vec<AgentError>,
    /// Maximum errors per agent before the agent is considered unreliable.
    max_errors_per_agent: usize,
}

impl ErrorIsolation {
    pub fn new(max_errors_per_agent: usize) -> Self {
        Self {
            errors: Vec::new(),
            max_errors_per_agent: max_errors_per_agent.max(1),
        }
    }

    /// Record an error for a specific agent and task.
    pub fn record_error(
        &mut self,
        agent_id: &str,
        task_id: &str,
        error_message: &str,
        is_fatal: bool,
    ) {
        self.errors.push(AgentError {
            agent_id: agent_id.to_string(),
            task_id: task_id.to_string(),
            error_message: error_message.to_string(),
            is_fatal,
        });
    }

    /// Returns the number of errors recorded for a given agent.
    pub fn error_count_for_agent(&self, agent_id: &str) -> usize {
        self.errors.iter().filter(|e| e.agent_id == agent_id).count()
    }

    /// Returns true if the agent has exceeded the maximum error threshold.
    pub fn is_agent_unreliable(&self, agent_id: &str) -> bool {
        let count = self.error_count_for_agent(agent_id);
        count >= self.max_errors_per_agent
    }

    /// Returns true if the agent has had any fatal error.
    pub fn has_fatal_error(&self, agent_id: &str) -> bool {
        self.errors
            .iter()
            .any(|e| e.agent_id == agent_id && e.is_fatal)
    }

    /// Returns all errors for a given agent.
    pub fn errors_for_agent(&self, agent_id: &str) -> Vec<&AgentError> {
        self.errors
            .iter()
            .filter(|e| e.agent_id == agent_id)
            .collect()
    }

    /// Returns all errors for a given task.
    pub fn errors_for_task(&self, task_id: &str) -> Vec<&AgentError> {
        self.errors
            .iter()
            .filter(|e| e.task_id == task_id)
            .collect()
    }

    /// Returns all recorded errors.
    pub fn all_errors(&self) -> &[AgentError] {
        &self.errors
    }

    /// Returns agent IDs that are considered unreliable.
    pub fn unreliable_agents(&self) -> Vec<&str> {
        let mut seen = std::collections::HashSet::new();
        let mut result = Vec::new();
        for err in &self.errors {
            if seen.insert(&err.agent_id) && self.is_agent_unreliable(&err.agent_id) {
                result.push(err.agent_id.as_str());
            }
        }
        result
    }

    /// Clear all recorded errors.
    pub fn clear(&mut self) {
        self.errors.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coordinator::types::{AgentType, TaskPriority};
    use std::time::Duration;

    fn make_task(id: &str) -> CoordinatorTask {
        CoordinatorTask::new(id, format!("Task {}", id), AgentType::General)
    }

    fn make_result() -> TaskResult {
        TaskResult::new("ok".into(), vec![], 100, Duration::from_millis(50))
    }

    #[test]
    fn test_add_single_task() {
        let mut coord = Coordinator::new(CoordinatorMode::Parallel, 4);
        coord.add_task(make_task("a"));
        assert_eq!(coord.tasks.len(), 1);
    }

    #[test]
    fn test_add_multiple_tasks() {
        let mut coord = Coordinator::new(CoordinatorMode::Parallel, 4);
        coord.add_tasks(vec![make_task("a"), make_task("b"), make_task("c")]);
        assert_eq!(coord.tasks.len(), 3);
    }

    #[test]
    fn test_chaining() {
        let mut coord = Coordinator::new(CoordinatorMode::Parallel, 4);
        coord
            .add_task(make_task("a"))
            .add_task(make_task("b"));
        assert_eq!(coord.tasks.len(), 2);
    }

    #[test]
    fn test_get_next_tasks_no_dependencies() {
        let mut coord = Coordinator::new(CoordinatorMode::Parallel, 2);
        coord.add_tasks(vec![make_task("a"), make_task("b"), make_task("c")]);

        let next = coord.get_next_tasks();
        // Limited by max_concurrent = 2
        assert_eq!(next.len(), 2);
    }

    #[test]
    fn test_get_next_tasks_with_dependencies() {
        let mut coord = Coordinator::new(CoordinatorMode::Parallel, 4);
        let t1 = make_task("t1");
        let t2 = CoordinatorTask::new("t2", "depends on t1", AgentType::General)
            .with_dependencies(vec!["t1".into()]);
        coord.add_tasks(vec![t1, t2]);

        let next = coord.get_next_tasks();
        // Only t1 should be ready (t2 depends on t1)
        assert_eq!(next.len(), 1);
        assert_eq!(next[0].id, "t1");
    }

    #[test]
    fn test_dependency_resolved_after_completion() {
        let mut coord = Coordinator::new(CoordinatorMode::Parallel, 4);
        let t1 = make_task("t1");
        let t2 = CoordinatorTask::new("t2", "depends on t1", AgentType::General)
            .with_dependencies(vec!["t1".into()]);
        coord.add_tasks(vec![t1, t2]);

        // Assign and complete t1
        coord.assign_task("t1", "agent-1").unwrap();
        coord.complete_task("t1", make_result()).unwrap();

        let next = coord.get_next_tasks();
        assert_eq!(next.len(), 1);
        assert_eq!(next[0].id, "t2");
    }

    #[test]
    fn test_assign_complete_flow() {
        let mut coord = Coordinator::new(CoordinatorMode::Sequential, 1);
        coord.add_task(make_task("t1"));

        coord.assign_task("t1", "agent-1").unwrap();
        assert!(matches!(
            coord.find_task("t1").unwrap().status,
            CoordinatorTaskStatus::Assigned(_)
        ));

        coord.start_task("t1").unwrap();
        assert!(matches!(
            coord.find_task("t1").unwrap().status,
            CoordinatorTaskStatus::Running
        ));

        coord.complete_task("t1", make_result()).unwrap();
        assert!(matches!(
            coord.find_task("t1").unwrap().status,
            CoordinatorTaskStatus::Completed
        ));
        assert!(coord.find_task("t1").unwrap().result.is_some());
    }

    #[test]
    fn test_fail_task() {
        let mut coord = Coordinator::new(CoordinatorMode::Parallel, 4);
        coord.add_task(make_task("t1"));

        coord.assign_task("t1", "agent-1").unwrap();
        coord.fail_task("t1", "boom".into()).unwrap();

        assert!(matches!(
            coord.find_task("t1").unwrap().status,
            CoordinatorTaskStatus::Failed(_)
        ));
        assert_eq!(coord.failed_count, 1);
    }

    #[test]
    fn test_cancel_task() {
        let mut coord = Coordinator::new(CoordinatorMode::Parallel, 4);
        coord.add_task(make_task("t1"));

        coord.cancel_task("t1").unwrap();
        assert!(matches!(
            coord.find_task("t1").unwrap().status,
            CoordinatorTaskStatus::Cancelled
        ));
    }

    #[test]
    fn test_is_complete() {
        let mut coord = Coordinator::new(CoordinatorMode::Parallel, 4);
        coord.add_tasks(vec![make_task("t1"), make_task("t2")]);
        assert!(!coord.is_complete());

        coord.assign_task("t1", "a1").unwrap();
        coord.complete_task("t1", make_result()).unwrap();
        assert!(!coord.is_complete());

        coord.fail_task("t2", "err".into()).unwrap();
        assert!(coord.is_complete());
    }

    #[test]
    fn test_progress() {
        let mut coord = Coordinator::new(CoordinatorMode::Parallel, 4);
        coord.add_tasks(vec![make_task("t1"), make_task("t2"), make_task("t3")]);

        assert_eq!(coord.progress(), (0, 3));

        coord.assign_task("t1", "a1").unwrap();
        coord.complete_task("t1", make_result()).unwrap();
        assert_eq!(coord.progress(), (1, 3));
    }

    #[test]
    fn test_summary_contains_mode() {
        let coord = Coordinator::new(CoordinatorMode::Pipeline, 2);
        let summary = coord.summary();
        assert!(summary.contains("Pipeline"));
        assert!(summary.contains("0 total"));
    }

    #[test]
    fn test_concurrency_limit() {
        let mut coord = Coordinator::new(CoordinatorMode::Parallel, 1);
        coord.add_tasks(vec![make_task("t1"), make_task("t2")]);

        // Only 1 slot available
        let next = coord.get_next_tasks();
        assert_eq!(next.len(), 1);

        // Assign t1 — now 0 slots available
        coord.assign_task("t1", "a1").unwrap();
        let next = coord.get_next_tasks();
        assert_eq!(next.len(), 0);

        // Complete t1 — slot freed
        coord.complete_task("t1", make_result()).unwrap();
        let next = coord.get_next_tasks();
        assert_eq!(next.len(), 1);
        assert_eq!(next[0].id, "t2");
    }

    #[test]
    fn test_sequential_mode_one_at_a_time() {
        let mut coord = Coordinator::new(CoordinatorMode::Sequential, 10);
        coord.add_tasks(vec![make_task("t1"), make_task("t2"), make_task("t3")]);

        // Even with high max_concurrent, sequential yields one at a time
        let next = coord.get_next_tasks();
        assert_eq!(next.len(), 1);
    }

    #[test]
    fn test_priority_ordering_in_get_next() {
        let mut coord = Coordinator::new(CoordinatorMode::Parallel, 1);
        let low = make_task("low").with_priority(TaskPriority::Low);
        let high = make_task("high").with_priority(TaskPriority::High);
        coord.add_tasks(vec![low, high]);

        let next = coord.get_next_tasks();
        assert_eq!(next.len(), 1);
        assert_eq!(next[0].id, "high");
    }

    #[test]
    fn test_assign_nonexistent_task_errors() {
        let mut coord = Coordinator::new(CoordinatorMode::Parallel, 4);
        let result = coord.assign_task("nope", "a1");
        assert!(result.is_err());
    }

    #[test]
    fn test_double_assign_errors() {
        let mut coord = Coordinator::new(CoordinatorMode::Parallel, 4);
        coord.add_task(make_task("t1"));
        coord.assign_task("t1", "a1").unwrap();

        let result = coord.assign_task("t1", "a2");
        assert!(result.is_err());
    }

    #[test]
    fn test_find_task() {
        let mut coord = Coordinator::new(CoordinatorMode::Parallel, 4);
        coord.add_task(make_task("t1"));

        assert!(coord.find_task("t1").is_some());
        assert!(coord.find_task("missing").is_none());
    }

    // --- New tests for expanded functionality ---

    #[test]
    fn test_collect_results() {
        let mut coord = Coordinator::new(CoordinatorMode::Parallel, 4);
        coord.add_tasks(vec![make_task("t1"), make_task("t2")]);
        coord.assign_task("t1", "a1").unwrap();
        coord.complete_task("t1", make_result()).unwrap();

        let results = coord.collect_results();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].0, "t1");
        assert_eq!(results[0].1.output, "ok");
    }

    #[test]
    fn test_failed_tasks() {
        let mut coord = Coordinator::new(CoordinatorMode::Parallel, 4);
        coord.add_tasks(vec![make_task("t1"), make_task("t2")]);
        coord.fail_task("t1", "boom".into()).unwrap();

        let failed = coord.failed_tasks();
        assert_eq!(failed.len(), 1);
        assert_eq!(failed[0].0, "t1");
        assert_eq!(failed[0].1, "boom");
    }

    #[test]
    fn test_decompose_task_general() {
        let plan = decompose_task("do something");
        assert_eq!(plan.subtasks.len(), 1);
        assert_eq!(plan.subtasks[0].agent_type, AgentType::General);
    }

    #[test]
    fn test_decompose_task_with_keywords() {
        let plan = decompose_task("explore the codebase, plan a refactor, implement changes, and test");
        assert!(plan.subtasks.len() >= 3);
        let types: Vec<&AgentType> = plan.subtasks.iter().map(|s| &s.agent_type).collect();
        assert!(types.contains(&&AgentType::Explore));
        assert!(types.contains(&&AgentType::Plan));
        assert!(types.contains(&&AgentType::CodeWriter));
        assert!(types.contains(&&AgentType::TestRunner));
    }

    #[test]
    fn test_decompose_task_dependency_chain() {
        let plan = decompose_task("explore and implement");
        assert!(plan.subtasks.len() >= 2);
        // The implement subtask should depend on the explore subtask
        let impl_subtask = plan.subtasks.iter().find(|s| s.agent_type == AgentType::CodeWriter).unwrap();
        assert!(!impl_subtask.depends_on_indices.is_empty());
    }

    #[test]
    fn test_apply_decomposition() {
        let mut coord = Coordinator::new(CoordinatorMode::Parallel, 4);
        let plan = decompose_task("explore and write code");
        let ids = apply_decomposition(&mut coord, &plan, "job");
        assert!(ids.len() >= 2);
        assert!(coord.find_task(&ids[0]).is_some());
        assert!(coord.find_task(&ids[1]).is_some());
    }

    #[test]
    fn test_agent_capability_matching() {
        let agents = vec![
            AgentCapability::new("agent-explore", vec![AgentType::Explore]),
            AgentCapability::new("agent-code", vec![AgentType::CodeWriter]).with_max_tasks(2),
            AgentCapability::new("agent-general", vec![AgentType::General]),
        ];

        let explore_task = CoordinatorTask::new("t1", "explore", AgentType::Explore);
        let matched = match_agent_for_task(&explore_task, &agents);
        assert_eq!(matched, Some("agent-explore"));

        let code_task = CoordinatorTask::new("t2", "code", AgentType::CodeWriter);
        let matched = match_agent_for_task(&code_task, &agents);
        assert_eq!(matched, Some("agent-code"));
    }

    #[test]
    fn test_agent_capability_fallback_to_general() {
        let agents = vec![
            AgentCapability::new("agent-general", vec![AgentType::General]),
        ];

        let task = CoordinatorTask::new("t1", "plan", AgentType::Plan);
        let matched = match_agent_for_task(&task, &agents);
        assert_eq!(matched, Some("agent-general"));
    }

    #[test]
    fn test_agent_capability_no_match() {
        let agents = vec![
            AgentCapability::new("agent-code", vec![AgentType::CodeWriter]),
        ];

        let task = CoordinatorTask::new("t1", "explore", AgentType::Explore);
        let matched = match_agent_for_task(&task, &agents);
        assert_eq!(matched, None);
    }

    #[test]
    fn test_agent_at_capacity_skipped() {
        let mut agent = AgentCapability::new("agent-1", vec![AgentType::General]).with_max_tasks(1);
        agent.current_tasks = 1;
        let agents = vec![agent];

        let task = CoordinatorTask::new("t1", "work", AgentType::General);
        let matched = match_agent_for_task(&task, &agents);
        assert_eq!(matched, None);
    }

    #[test]
    fn test_merge_first_success() {
        let r1 = make_result();
        let r2 = TaskResult::new("other".into(), vec![], 200, Duration::from_millis(100));
        let results = vec![("t1", &r1), ("t2", &r2)];

        let outcome = merge_results(&results, MergeStrategy::FirstSuccess).unwrap();
        assert_eq!(outcome.merged_output, "ok");
        assert_eq!(outcome.contributing_task_ids, vec!["t1"]);
    }

    #[test]
    fn test_merge_consensus_agree() {
        let r1 = make_result();
        let r2 = TaskResult::new("ok".into(), vec![], 200, Duration::from_millis(100));
        let results = vec![("t1", &r1), ("t2", &r2)];

        let outcome = merge_results(&results, MergeStrategy::Consensus).unwrap();
        assert!(outcome.consensus_reached);
        assert_eq!(outcome.merged_output, "ok");
    }

    #[test]
    fn test_merge_consensus_disagree() {
        let r1 = make_result();
        let r2 = TaskResult::new("different".into(), vec![], 200, Duration::from_millis(100));
        let results = vec![("t1", &r1), ("t2", &r2)];

        let outcome = merge_results(&results, MergeStrategy::Consensus).unwrap();
        assert!(!outcome.consensus_reached);
        assert!(outcome.merged_output.contains("[t1]"));
        assert!(outcome.merged_output.contains("[t2]"));
    }

    #[test]
    fn test_merge_aggregation() {
        let r1 = make_result();
        let r2 = TaskResult::new("more".into(), vec!["file.rs".into()], 200, Duration::from_millis(100));
        let results = vec![("t1", &r1), ("t2", &r2)];

        let outcome = merge_results(&results, MergeStrategy::Aggregation).unwrap();
        assert!(outcome.merged_output.contains("[t1]"));
        assert!(outcome.merged_output.contains("[t2]"));
        assert!(outcome.total_files_changed.contains(&"file.rs".to_string()));
    }

    #[test]
    fn test_merge_most_efficient() {
        let r1 = TaskResult::new("short".into(), vec![], 1000, Duration::from_millis(100));
        let r2 = TaskResult::new("a very long output string".into(), vec![], 100, Duration::from_millis(100));
        let results = vec![("t1", &r1), ("t2", &r2)];

        let outcome = merge_results(&results, MergeStrategy::MostEfficient).unwrap();
        // r2 has better efficiency (longer output / fewer tokens)
        assert_eq!(outcome.contributing_task_ids, vec!["t2"]);
    }

    #[test]
    fn test_merge_empty() {
        let results: Vec<(&str, &TaskResult)> = vec![];
        let outcome = merge_results(&results, MergeStrategy::FirstSuccess);
        assert!(outcome.is_none());
    }

    #[test]
    fn test_detailed_progress() {
        let mut coord = Coordinator::new(CoordinatorMode::Parallel, 4);
        coord.add_tasks(vec![make_task("t1"), make_task("t2"), make_task("t3")]);
        coord.assign_task("t1", "a1").unwrap();
        coord.complete_task("t1", make_result()).unwrap();
        coord.fail_task("t2", "err".into()).unwrap();

        let prog = coord.detailed_progress();
        assert_eq!(prog.total_tasks, 3);
        assert_eq!(prog.completed, 1);
        assert_eq!(prog.failed, 1);
        assert_eq!(prog.pending, 1);
        assert!(prog.percent_complete > 60.0);
        assert_eq!(prog.total_tokens_used, 100);
    }

    #[test]
    fn test_progress_bar() {
        let mut coord = Coordinator::new(CoordinatorMode::Parallel, 4);
        coord.add_tasks(vec![make_task("t1"), make_task("t2")]);
        coord.assign_task("t1", "a1").unwrap();
        coord.complete_task("t1", make_result()).unwrap();

        let bar = coord.progress_bar(20);
        assert!(bar.contains("#"));
        assert!(bar.contains("-"));
        assert!(bar.contains("1/2"));
    }

    #[test]
    fn test_error_isolation() {
        let mut isolation = ErrorIsolation::new(3);
        isolation.record_error("agent-1", "t1", "timeout", false);
        isolation.record_error("agent-1", "t2", "crash", false);

        assert_eq!(isolation.error_count_for_agent("agent-1"), 2);
        assert!(!isolation.is_agent_unreliable("agent-1"));

        isolation.record_error("agent-1", "t3", "oom", false);
        assert!(isolation.is_agent_unreliable("agent-1"));
        assert_eq!(isolation.unreliable_agents(), vec!["agent-1"]);
    }

    #[test]
    fn test_error_isolation_fatal() {
        let mut isolation = ErrorIsolation::new(10);
        isolation.record_error("agent-1", "t1", "segfault", true);
        assert!(isolation.has_fatal_error("agent-1"));
        assert!(!isolation.has_fatal_error("agent-2"));
    }

    #[test]
    fn test_error_isolation_per_task() {
        let mut isolation = ErrorIsolation::new(5);
        isolation.record_error("a1", "t1", "err1", false);
        isolation.record_error("a2", "t1", "err2", false);

        let task_errors = isolation.errors_for_task("t1");
        assert_eq!(task_errors.len(), 2);
    }

    #[test]
    fn test_error_isolation_clear() {
        let mut isolation = ErrorIsolation::new(2);
        isolation.record_error("a1", "t1", "err", false);
        isolation.record_error("a1", "t2", "err", false);
        assert!(isolation.is_agent_unreliable("a1"));

        isolation.clear();
        assert!(!isolation.is_agent_unreliable("a1"));
        assert_eq!(isolation.all_errors().len(), 0);
    }

    #[test]
    fn test_subtask_spec_builder() {
        let spec = SubtaskSpec::new("test", AgentType::Explore)
            .with_priority(TaskPriority::High)
            .with_depends_on(vec![0, 1])
            .with_effort(8);

        assert_eq!(spec.priority, TaskPriority::High);
        assert_eq!(spec.depends_on_indices, vec![0, 1]);
        assert_eq!(spec.effort, 8);
    }

    #[test]
    fn test_subtask_spec_effort_clamped() {
        let spec = SubtaskSpec::new("test", AgentType::General).with_effort(0);
        assert_eq!(spec.effort, 1);
        let spec2 = SubtaskSpec::new("test", AgentType::General).with_effort(20);
        assert_eq!(spec2.effort, 10);
    }

    #[test]
    fn test_coordinator_accessors() {
        let coord = Coordinator::new(CoordinatorMode::Pipeline, 5);
        assert_eq!(coord.mode(), CoordinatorMode::Pipeline);
        assert_eq!(coord.max_concurrent(), 5);
        assert!(coord.tasks().is_empty());
        assert!(coord.assignments().is_empty());
    }
}
