//! Multi-Agent Spawning
//!
//! Allows spawning multiple agents concurrently, then waiting for all
//! or any to complete. Built on top of the existing AgentTool pattern.

use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::Mutex;

/// Specification for an agent to spawn.
#[derive(Debug, Clone)]
pub struct AgentSpec {
    /// Human-readable name for this agent.
    pub name: String,
    /// Agent type (e.g., "general-purpose", "Explore", "Plan").
    pub agent_type: String,
    /// The prompt / task description for the agent.
    pub prompt: String,
    /// Optional model override (e.g., "sonnet", "opus", "haiku").
    pub model: Option<String>,
}

/// Status of a spawned agent.
#[derive(Debug, Clone, PartialEq)]
pub enum AgentStatus {
    /// Agent is waiting to start.
    Pending,
    /// Agent is currently running.
    Running,
    /// Agent completed successfully with the given output.
    Completed(String),
    /// Agent failed with the given error message.
    Failed(String),
}

/// Handle to a spawned agent for tracking progress.
#[derive(Debug, Clone)]
pub struct AgentHandle {
    /// Unique identifier for this agent instance.
    pub id: String,
    /// Human-readable name.
    pub name: String,
    /// Current status.
    pub status: AgentStatus,
}

/// Result of a completed (or failed) agent.
#[derive(Debug, Clone)]
pub struct AgentResult {
    /// The agent's unique identifier.
    pub id: String,
    /// The agent's name.
    pub name: String,
    /// `true` if the agent completed successfully.
    pub success: bool,
    /// Output text (on success) or error message (on failure).
    pub output: String,
}

/// Shared state for tracking multiple agent handles.
type SharedHandles = Arc<Mutex<HashMap<String, AgentHandle>>>;

/// Spawn multiple agents according to the given specs.
///
/// Each agent receives a unique ID and is initialized with `Pending` status.
/// In a full implementation, each spec would launch an actual sub-agent task;
/// here we provide the orchestration skeleton.
pub fn spawn_agents(specs: Vec<AgentSpec>) -> Vec<AgentHandle> {
    specs
        .into_iter()
        .enumerate()
        .map(|(i, spec)| AgentHandle {
            id: format!("agent_{}_{}", i, short_id()),
            name: spec.name,
            status: AgentStatus::Pending,
        })
        .collect()
}

/// Wait for all agents to reach a terminal state (Completed or Failed).
///
/// Skeleton implementation: since we don't have real async agent execution
/// wired up here, this returns results derived from the current handle
/// statuses. In production, this would poll or await the shared state.
pub fn wait_all(handles: &[AgentHandle]) -> Vec<AgentResult> {
    handles.iter().map(handle_to_result).collect()
}

/// Wait for any single agent to reach a terminal state.
///
/// Returns the index into `handles` and the corresponding result.
/// Skeleton: returns the first handle that is `Completed` or `Failed`,
/// or falls back to the first handle.
pub fn wait_any(handles: &[AgentHandle]) -> (usize, AgentResult) {
    for (i, h) in handles.iter().enumerate() {
        if matches!(h.status, AgentStatus::Completed(_) | AgentStatus::Failed(_)) {
            return (i, handle_to_result(h));
        }
    }
    // Fallback: return the first handle.
    (0, handle_to_result(&handles[0]))
}

/// Create shared handles for async tracking.
pub fn create_shared_handles(handles: &[AgentHandle]) -> SharedHandles {
    let map: HashMap<String, AgentHandle> = handles
        .iter()
        .map(|h| (h.id.clone(), h.clone()))
        .collect();
    Arc::new(Mutex::new(map))
}

/// Update a handle's status in the shared state.
pub async fn update_handle_status(
    shared: &SharedHandles,
    id: &str,
    status: AgentStatus,
) {
    let mut map = shared.lock().await;
    if let Some(handle) = map.get_mut(id) {
        handle.status = status;
    }
}

/// Convert a handle to a result based on its current status.
fn handle_to_result(handle: &AgentHandle) -> AgentResult {
    match &handle.status {
        AgentStatus::Completed(output) => AgentResult {
            id: handle.id.clone(),
            name: handle.name.clone(),
            success: true,
            output: output.clone(),
        },
        AgentStatus::Failed(err) => AgentResult {
            id: handle.id.clone(),
            name: handle.name.clone(),
            success: false,
            output: err.clone(),
        },
        _ => AgentResult {
            id: handle.id.clone(),
            name: handle.name.clone(),
            success: false,
            output: format!("agent '{}' has not completed (status: {:?})", handle.name, handle.status),
        },
    }
}

/// Generate a short unique-ish identifier suffix.
fn short_id() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{:x}", ts % 0xFFFF_FFFF)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_specs() -> Vec<AgentSpec> {
        vec![
            AgentSpec {
                name: "researcher".to_string(),
                agent_type: "Explore".to_string(),
                prompt: "Find all TODO comments".to_string(),
                model: None,
            },
            AgentSpec {
                name: "planner".to_string(),
                agent_type: "Plan".to_string(),
                prompt: "Design the migration plan".to_string(),
                model: Some("opus".to_string()),
            },
        ]
    }

    #[test]
    fn test_spawn_agents_creates_handles() {
        let handles = spawn_agents(sample_specs());
        assert_eq!(handles.len(), 2);
        assert_eq!(handles[0].name, "researcher");
        assert_eq!(handles[1].name, "planner");
        assert!(handles[0].id.starts_with("agent_0_"));
        assert!(handles[1].id.starts_with("agent_1_"));
    }

    #[test]
    fn test_spawn_agents_initial_status_pending() {
        let handles = spawn_agents(sample_specs());
        for h in &handles {
            assert_eq!(h.status, AgentStatus::Pending);
        }
    }

    #[test]
    fn test_spawn_agents_empty() {
        let handles = spawn_agents(vec![]);
        assert!(handles.is_empty());
    }

    #[test]
    fn test_wait_all_pending() {
        let handles = spawn_agents(sample_specs());
        let results = wait_all(&handles);
        assert_eq!(results.len(), 2);
        for r in &results {
            assert!(!r.success);
            assert!(r.output.contains("has not completed"));
        }
    }

    #[test]
    fn test_wait_all_completed() {
        let handles = vec![
            AgentHandle {
                id: "a1".to_string(),
                name: "done_agent".to_string(),
                status: AgentStatus::Completed("result text".to_string()),
            },
        ];
        let results = wait_all(&handles);
        assert_eq!(results.len(), 1);
        assert!(results[0].success);
        assert_eq!(results[0].output, "result text");
    }

    #[test]
    fn test_wait_all_failed() {
        let handles = vec![
            AgentHandle {
                id: "a2".to_string(),
                name: "bad_agent".to_string(),
                status: AgentStatus::Failed("timeout".to_string()),
            },
        ];
        let results = wait_all(&handles);
        assert!(!results[0].success);
        assert_eq!(results[0].output, "timeout");
    }

    #[test]
    fn test_wait_any_picks_terminal() {
        let handles = vec![
            AgentHandle {
                id: "a1".to_string(),
                name: "pending_one".to_string(),
                status: AgentStatus::Running,
            },
            AgentHandle {
                id: "a2".to_string(),
                name: "done_one".to_string(),
                status: AgentStatus::Completed("found it".to_string()),
            },
        ];
        let (idx, result) = wait_any(&handles);
        assert_eq!(idx, 1);
        assert!(result.success);
        assert_eq!(result.output, "found it");
    }

    #[test]
    fn test_wait_any_fallback_to_first() {
        let handles = vec![
            AgentHandle {
                id: "a1".to_string(),
                name: "running1".to_string(),
                status: AgentStatus::Running,
            },
            AgentHandle {
                id: "a2".to_string(),
                name: "running2".to_string(),
                status: AgentStatus::Pending,
            },
        ];
        let (idx, result) = wait_any(&handles);
        assert_eq!(idx, 0);
        assert!(!result.success);
    }

    #[tokio::test]
    async fn test_shared_handles_update_status() {
        let handles = spawn_agents(sample_specs());
        let shared = create_shared_handles(&handles);
        let id = handles[0].id.clone();

        update_handle_status(&shared, &id, AgentStatus::Running).await;
        {
            let map = shared.lock().await;
            assert_eq!(map[&id].status, AgentStatus::Running);
        }

        update_handle_status(&shared, &id, AgentStatus::Completed("done".to_string())).await;
        {
            let map = shared.lock().await;
            assert_eq!(map[&id].status, AgentStatus::Completed("done".to_string()));
        }
    }

    #[tokio::test]
    async fn test_shared_handles_update_nonexistent() {
        let handles = spawn_agents(sample_specs());
        let shared = create_shared_handles(&handles);
        // Should not panic.
        update_handle_status(&shared, "nonexistent_id", AgentStatus::Running).await;
    }

    #[test]
    fn test_agent_status_equality() {
        assert_eq!(AgentStatus::Pending, AgentStatus::Pending);
        assert_eq!(AgentStatus::Running, AgentStatus::Running);
        assert_ne!(AgentStatus::Pending, AgentStatus::Running);
        assert_eq!(
            AgentStatus::Completed("x".to_string()),
            AgentStatus::Completed("x".to_string()),
        );
        assert_ne!(
            AgentStatus::Completed("x".to_string()),
            AgentStatus::Completed("y".to_string()),
        );
    }
}
