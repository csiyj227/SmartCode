//! Sub-agent spawning and management.
//!
//! Provides `SubagentConfig` for configuring child agents, `SubagentManager`
//! for tracking active sub-agents, depth limit enforcement, and result forwarding.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio_util::sync::CancellationToken;

use super::subagent::SubAgentType;

/// Maximum nesting depth for sub-agents.
pub const MAX_SUBAGENT_DEPTH: u32 = 3;

/// Configuration for spawning a sub-agent.
#[derive(Debug, Clone)]
pub struct SubagentConfig {
    /// Unique identifier for this sub-agent.
    pub id: String,
    /// The model to use for this sub-agent.
    pub model: String,
    /// Tools available to this sub-agent (filtered by type).
    pub agent_type: SubAgentType,
    /// Maximum spending budget in USD for this sub-agent.
    pub budget_usd: Option<f64>,
    /// Maximum turns this sub-agent may execute.
    pub max_turns: u32,
    /// Current nesting depth (0 = root, 1 = first sub-agent, etc.).
    pub depth: u32,
    /// The task prompt / instruction for this sub-agent.
    pub task: String,
    /// Working directory.
    pub cwd: String,
}

impl SubagentConfig {
    /// Create a new config with sensible defaults from agent type.
    pub fn new(id: String, agent_type: SubAgentType, task: String, cwd: String) -> Self {
        let max_turns = agent_type.max_turns();
        Self {
            id,
            model: String::new(), // Inherit from parent
            agent_type,
            budget_usd: None,
            max_turns,
            depth: 0,
            task,
            cwd,
        }
    }

    /// Builder: set model.
    pub fn with_model(mut self, model: String) -> Self {
        self.model = model;
        self
    }

    /// Builder: set budget.
    pub fn with_budget(mut self, budget_usd: f64) -> Self {
        self.budget_usd = Some(budget_usd);
        self
    }

    /// Builder: set depth.
    pub fn with_depth(mut self, depth: u32) -> Self {
        self.depth = depth;
        self
    }

    /// Whether this config exceeds the maximum nesting depth.
    pub fn exceeds_depth_limit(&self) -> bool {
        self.depth >= MAX_SUBAGENT_DEPTH
    }
}

/// Status of a tracked sub-agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubagentStatus {
    /// Sub-agent is currently running.
    Running,
    /// Sub-agent completed successfully.
    Completed,
    /// Sub-agent was cancelled.
    Cancelled,
    /// Sub-agent failed with an error.
    Failed(String),
}

/// Tracked information about an active or completed sub-agent.
#[derive(Debug, Clone)]
pub struct SubagentInfo {
    /// Config used to spawn this sub-agent.
    pub config: SubagentConfig,
    /// Current status.
    pub status: SubagentStatus,
    /// Result text (available after completion).
    pub result: Option<String>,
    /// Cancellation token for this sub-agent.
    cancel_token: CancellationToken,
}

/// Manages the lifecycle of sub-agents.
///
/// Thread-safe via internal `Mutex`.
#[derive(Debug, Clone)]
pub struct SubagentManager {
    /// Active and completed sub-agents, keyed by ID.
    agents: Arc<Mutex<HashMap<String, SubagentInfo>>>,
    /// Parent agent's depth (sub-agents will be depth + 1).
    parent_depth: u32,
}

impl SubagentManager {
    /// Create a new manager for the given parent depth.
    pub fn new(parent_depth: u32) -> Self {
        Self {
            agents: Arc::new(Mutex::new(HashMap::new())),
            parent_depth,
        }
    }

    /// Spawn (register) a new sub-agent.
    ///
    /// Returns `Err` if depth limit is exceeded or ID already exists.
    pub fn spawn(&self, mut config: SubagentConfig) -> Result<CancellationToken, SubagentError> {
        config.depth = self.parent_depth + 1;

        if config.exceeds_depth_limit() {
            return Err(SubagentError::DepthLimitExceeded {
                depth: config.depth,
                max: MAX_SUBAGENT_DEPTH,
            });
        }

        let mut agents = self.agents.lock().map_err(|_| SubagentError::LockPoisoned)?;

        if agents.contains_key(&config.id) {
            return Err(SubagentError::DuplicateId(config.id.clone()));
        }

        let cancel_token = CancellationToken::new();
        let info = SubagentInfo {
            config: config.clone(),
            status: SubagentStatus::Running,
            result: None,
            cancel_token: cancel_token.clone(),
        };

        agents.insert(config.id.clone(), info);
        Ok(cancel_token)
    }

    /// Mark a sub-agent as completed with a result.
    pub fn complete(&self, id: &str, result: String) -> Result<(), SubagentError> {
        let mut agents = self.agents.lock().map_err(|_| SubagentError::LockPoisoned)?;
        let info = agents
            .get_mut(id)
            .ok_or_else(|| SubagentError::NotFound(id.to_string()))?;
        info.status = SubagentStatus::Completed;
        info.result = Some(result);
        Ok(())
    }

    /// Mark a sub-agent as failed.
    pub fn fail(&self, id: &str, error: String) -> Result<(), SubagentError> {
        let mut agents = self.agents.lock().map_err(|_| SubagentError::LockPoisoned)?;
        let info = agents
            .get_mut(id)
            .ok_or_else(|| SubagentError::NotFound(id.to_string()))?;
        info.status = SubagentStatus::Failed(error);
        Ok(())
    }

    /// Cancel a running sub-agent.
    pub fn cancel(&self, id: &str) -> Result<(), SubagentError> {
        let mut agents = self.agents.lock().map_err(|_| SubagentError::LockPoisoned)?;
        let info = agents
            .get_mut(id)
            .ok_or_else(|| SubagentError::NotFound(id.to_string()))?;

        if info.status == SubagentStatus::Running {
            info.cancel_token.cancel();
            info.status = SubagentStatus::Cancelled;
        }
        Ok(())
    }

    /// Cancel all running sub-agents.
    pub fn cancel_all(&self) {
        if let Ok(mut agents) = self.agents.lock() {
            for info in agents.values_mut() {
                if info.status == SubagentStatus::Running {
                    info.cancel_token.cancel();
                    info.status = SubagentStatus::Cancelled;
                }
            }
        }
    }

    /// Get the status of a sub-agent.
    pub fn status(&self, id: &str) -> Option<SubagentStatus> {
        self.agents
            .lock()
            .ok()
            .and_then(|agents| agents.get(id).map(|i| i.status.clone()))
    }

    /// Get the result of a completed sub-agent.
    pub fn result(&self, id: &str) -> Option<String> {
        self.agents
            .lock()
            .ok()
            .and_then(|agents| agents.get(id).and_then(|i| i.result.clone()))
    }

    /// Number of currently running sub-agents.
    pub fn active_count(&self) -> usize {
        self.agents
            .lock()
            .ok()
            .map(|agents| {
                agents
                    .values()
                    .filter(|i| i.status == SubagentStatus::Running)
                    .count()
            })
            .unwrap_or(0)
    }

    /// Total number of tracked sub-agents (all statuses).
    pub fn total_count(&self) -> usize {
        self.agents.lock().ok().map(|a| a.len()).unwrap_or(0)
    }

    /// List IDs of all tracked sub-agents.
    pub fn list_ids(&self) -> Vec<String> {
        self.agents
            .lock()
            .ok()
            .map(|agents| agents.keys().cloned().collect())
            .unwrap_or_default()
    }

    /// Get the effective depth for a child sub-agent.
    pub fn child_depth(&self) -> u32 {
        self.parent_depth + 1
    }

    /// Whether spawning another sub-agent would exceed the depth limit.
    pub fn would_exceed_depth(&self) -> bool {
        self.child_depth() >= MAX_SUBAGENT_DEPTH
    }
}

/// Errors from sub-agent management operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubagentError {
    /// Nesting depth limit exceeded.
    DepthLimitExceeded { depth: u32, max: u32 },
    /// A sub-agent with this ID already exists.
    DuplicateId(String),
    /// Sub-agent not found.
    NotFound(String),
    /// Internal lock error.
    LockPoisoned,
}

impl std::fmt::Display for SubagentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DepthLimitExceeded { depth, max } => {
                write!(f, "Sub-agent depth {} exceeds maximum {}", depth, max)
            }
            Self::DuplicateId(id) => write!(f, "Sub-agent ID already exists: {}", id),
            Self::NotFound(id) => write!(f, "Sub-agent not found: {}", id),
            Self::LockPoisoned => write!(f, "Internal lock error"),
        }
    }
}

impl std::error::Error for SubagentError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_config(id: &str) -> SubagentConfig {
        SubagentConfig::new(
            id.to_string(),
            SubAgentType::Explore,
            "test task".into(),
            "/tmp".into(),
        )
    }

    #[test]
    fn test_subagent_config_new() {
        let cfg = make_config("agent-1");
        assert_eq!(cfg.id, "agent-1");
        assert_eq!(cfg.agent_type, SubAgentType::Explore);
        assert_eq!(cfg.max_turns, SubAgentType::Explore.max_turns());
        assert_eq!(cfg.depth, 0);
        assert!(cfg.budget_usd.is_none());
        assert!(!cfg.exceeds_depth_limit());
    }

    #[test]
    fn test_subagent_config_builders() {
        let cfg = make_config("a")
            .with_model("smartcode-3-opus".into())
            .with_budget(5.0)
            .with_depth(2);
        assert_eq!(cfg.model, "smartcode-3-opus");
        assert_eq!(cfg.budget_usd, Some(5.0));
        assert_eq!(cfg.depth, 2);
    }

    #[test]
    fn test_exceeds_depth_limit() {
        let cfg = make_config("a").with_depth(MAX_SUBAGENT_DEPTH);
        assert!(cfg.exceeds_depth_limit());
        let cfg = make_config("b").with_depth(MAX_SUBAGENT_DEPTH - 1);
        assert!(!cfg.exceeds_depth_limit());
    }

    #[test]
    fn test_manager_spawn_and_status() {
        let mgr = SubagentManager::new(0);
        let token = mgr.spawn(make_config("s1")).unwrap();
        assert_eq!(mgr.active_count(), 1);
        assert_eq!(mgr.total_count(), 1);
        assert_eq!(mgr.status("s1"), Some(SubagentStatus::Running));
        assert!(!token.is_cancelled());
    }

    #[test]
    fn test_manager_spawn_duplicate_id() {
        let mgr = SubagentManager::new(0);
        mgr.spawn(make_config("s1")).unwrap();
        let err = mgr.spawn(make_config("s1")).unwrap_err();
        assert_eq!(err, SubagentError::DuplicateId("s1".into()));
    }

    #[test]
    fn test_manager_spawn_depth_limit() {
        let mgr = SubagentManager::new(MAX_SUBAGENT_DEPTH - 1);
        let err = mgr.spawn(make_config("deep")).unwrap_err();
        assert!(matches!(err, SubagentError::DepthLimitExceeded { .. }));
    }

    #[test]
    fn test_manager_complete() {
        let mgr = SubagentManager::new(0);
        mgr.spawn(make_config("s1")).unwrap();
        mgr.complete("s1", "result data".into()).unwrap();
        assert_eq!(mgr.status("s1"), Some(SubagentStatus::Completed));
        assert_eq!(mgr.result("s1"), Some("result data".into()));
        assert_eq!(mgr.active_count(), 0);
    }

    #[test]
    fn test_manager_fail() {
        let mgr = SubagentManager::new(0);
        mgr.spawn(make_config("s1")).unwrap();
        mgr.fail("s1", "some error".into()).unwrap();
        assert_eq!(
            mgr.status("s1"),
            Some(SubagentStatus::Failed("some error".into()))
        );
    }

    #[test]
    fn test_manager_cancel() {
        let mgr = SubagentManager::new(0);
        let token = mgr.spawn(make_config("s1")).unwrap();
        assert!(!token.is_cancelled());
        mgr.cancel("s1").unwrap();
        assert!(token.is_cancelled());
        assert_eq!(mgr.status("s1"), Some(SubagentStatus::Cancelled));
    }

    #[test]
    fn test_manager_cancel_all() {
        let mgr = SubagentManager::new(0);
        let t1 = mgr.spawn(make_config("a")).unwrap();
        let t2 = mgr.spawn(make_config("b")).unwrap();
        mgr.cancel_all();
        assert!(t1.is_cancelled());
        assert!(t2.is_cancelled());
        assert_eq!(mgr.active_count(), 0);
    }

    #[test]
    fn test_manager_not_found() {
        let mgr = SubagentManager::new(0);
        assert_eq!(
            mgr.complete("missing", "x".into()).unwrap_err(),
            SubagentError::NotFound("missing".into())
        );
    }

    #[test]
    fn test_manager_list_ids() {
        let mgr = SubagentManager::new(0);
        mgr.spawn(make_config("x")).unwrap();
        mgr.spawn(make_config("y")).unwrap();
        let mut ids = mgr.list_ids();
        ids.sort();
        assert_eq!(ids, vec!["x", "y"]);
    }

    #[test]
    fn test_would_exceed_depth() {
        let mgr = SubagentManager::new(MAX_SUBAGENT_DEPTH - 1);
        assert!(mgr.would_exceed_depth());
        let mgr2 = SubagentManager::new(0);
        assert!(!mgr2.would_exceed_depth());
    }

    #[test]
    fn test_child_depth() {
        let mgr = SubagentManager::new(1);
        assert_eq!(mgr.child_depth(), 2);
    }

    #[test]
    fn test_subagent_error_display() {
        let e = SubagentError::DepthLimitExceeded { depth: 4, max: 3 };
        assert!(e.to_string().contains("4"));
        assert!(e.to_string().contains("3"));

        let e = SubagentError::DuplicateId("abc".into());
        assert!(e.to_string().contains("abc"));
    }
}
