use super::types::TaskId;

/// Configuration for spawning an agent sub-task.
///
/// Modeled after SmartCode's `LocalAgentTask` and `InProcessTeammateTask`,
/// which track agent type, prompt, model, tool permissions, and parent linkage.
#[derive(Debug, Clone)]
pub struct AgentTaskConfig {
    /// The type of agent (e.g., "code_review", "refactor", "teammate").
    pub agent_type: String,
    /// The prompt or instructions given to the agent.
    pub prompt: String,
    /// Which model the agent should use. None means use the default.
    pub model: Option<String>,
    /// Maximum number of conversational turns the agent is allowed.
    pub max_turns: Option<usize>,
    /// List of tool names the agent is permitted to use.
    pub tools: Vec<String>,
    /// If this is a sub-agent, the ID of the parent task that spawned it.
    pub parent_task_id: Option<TaskId>,
}

impl AgentTaskConfig {
    /// Create a minimal agent config with just a type and prompt.
    pub fn new(agent_type: impl Into<String>, prompt: impl Into<String>) -> Self {
        Self {
            agent_type: agent_type.into(),
            prompt: prompt.into(),
            model: None,
            max_turns: None,
            tools: Vec::new(),
            parent_task_id: None,
        }
    }
}

/// State tracker for an agent task. Records progress (turns, tokens, file changes)
/// without actually running the agent. The execution layer updates this state
/// as the agent progresses.
#[derive(Debug)]
pub struct AgentTaskState {
    config: AgentTaskConfig,
    task_id: TaskId,
    agent_id: Option<String>,
    turns_completed: usize,
    tokens_used: u64,
    files_changed: Vec<String>,
}

impl AgentTaskState {
    /// Create a new agent task state from config and an assigned task ID.
    pub fn new(config: AgentTaskConfig, task_id: TaskId) -> Self {
        Self {
            config,
            task_id,
            agent_id: None,
            turns_completed: 0,
            tokens_used: 0,
            files_changed: Vec::new(),
        }
    }

    /// Record that the agent completed one turn and used some tokens.
    pub fn record_turn(&mut self, tokens: u64) {
        self.turns_completed += 1;
        self.tokens_used += tokens;
    }

    /// Record that the agent modified or created a file.
    pub fn record_file_change(&mut self, path: String) {
        if !self.files_changed.contains(&path) {
            self.files_changed.push(path);
        }
    }

    /// Returns true if this agent was spawned by another task (sub-agent).
    pub fn is_sub_agent(&self) -> bool {
        self.config.parent_task_id.is_some()
    }

    /// Produce a human-readable summary of the agent's progress.
    pub fn summary(&self) -> String {
        let mut parts = vec![format!(
            "{} agent: {} turns, {} tokens",
            self.config.agent_type, self.turns_completed, self.tokens_used
        )];
        if !self.files_changed.is_empty() {
            parts.push(format!("{} files changed", self.files_changed.len()));
        }
        if self.is_sub_agent() {
            parts.push("(sub-agent)".to_string());
        }
        parts.join(", ")
    }

    /// The task ID associated with this agent task.
    pub fn task_id(&self) -> &TaskId {
        &self.task_id
    }

    /// Set the agent instance ID once the agent has been initialized.
    pub fn set_agent_id(&mut self, id: impl Into<String>) {
        self.agent_id = Some(id.into());
    }

    /// The agent instance ID, if assigned.
    pub fn agent_id(&self) -> Option<&str> {
        self.agent_id.as_deref()
    }

    /// Number of turns completed so far.
    pub fn turns_completed(&self) -> usize {
        self.turns_completed
    }

    /// Total tokens consumed.
    pub fn tokens_used(&self) -> u64 {
        self.tokens_used
    }

    /// Files that the agent has modified.
    pub fn files_changed(&self) -> &[String] {
        &self.files_changed
    }

    /// The underlying configuration.
    pub fn config(&self) -> &AgentTaskConfig {
        &self.config
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_config() -> AgentTaskConfig {
        AgentTaskConfig::new("code_review", "Review the latest PR changes")
    }

    #[test]
    fn new_agent_state() {
        let state = AgentTaskState::new(sample_config(), TaskId::new("a1"));
        assert_eq!(state.turns_completed(), 0);
        assert_eq!(state.tokens_used(), 0);
        assert!(state.files_changed().is_empty());
        assert!(!state.is_sub_agent());
        assert!(state.agent_id().is_none());
    }

    #[test]
    fn record_turns_and_tokens() {
        let mut state = AgentTaskState::new(sample_config(), TaskId::new("a2"));
        state.record_turn(150);
        state.record_turn(200);
        assert_eq!(state.turns_completed(), 2);
        assert_eq!(state.tokens_used(), 350);
    }

    #[test]
    fn record_file_changes_dedup() {
        let mut state = AgentTaskState::new(sample_config(), TaskId::new("a3"));
        state.record_file_change("src/main.rs".into());
        state.record_file_change("src/lib.rs".into());
        state.record_file_change("src/main.rs".into()); // duplicate
        assert_eq!(state.files_changed().len(), 2);
    }

    #[test]
    fn sub_agent_detection() {
        let mut cfg = sample_config();
        cfg.parent_task_id = Some(TaskId::new("parent_1"));
        let state = AgentTaskState::new(cfg, TaskId::new("a4"));
        assert!(state.is_sub_agent());
    }

    #[test]
    fn summary_output() {
        let mut state = AgentTaskState::new(sample_config(), TaskId::new("a5"));
        state.record_turn(100);
        state.record_turn(200);
        state.record_file_change("README.md".into());
        let s = state.summary();
        assert!(s.contains("code_review agent"));
        assert!(s.contains("2 turns"));
        assert!(s.contains("300 tokens"));
        assert!(s.contains("1 files changed"));
    }

    #[test]
    fn agent_id_lifecycle() {
        let mut state = AgentTaskState::new(sample_config(), TaskId::new("a6"));
        assert!(state.agent_id().is_none());
        state.set_agent_id("agent-uuid-123");
        assert_eq!(state.agent_id(), Some("agent-uuid-123"));
    }
}
