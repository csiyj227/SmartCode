//! Parallel tool execution engine.
//!
//! Executes multiple tool calls concurrently with dependency resolution,
//! result aggregation, and per-tool timeout handling.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

/// A single tool call request to be executed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCall {
    /// Unique ID for this tool call (matches the LLM-generated tool_use id).
    pub id: String,
    /// Tool name (e.g., "Read", "Bash", "Edit").
    pub name: String,
    /// Tool input as JSON.
    pub input: serde_json::Value,
    /// IDs of tool calls this one depends on (must complete first).
    pub depends_on: Vec<String>,
}

/// Result of a single tool call execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCallResult {
    /// The tool call ID this result corresponds to.
    pub tool_use_id: String,
    /// Output content from the tool.
    pub content: String,
    /// Whether the tool execution resulted in an error.
    pub is_error: bool,
    /// Execution duration in milliseconds.
    pub duration_ms: u64,
}

/// Configuration for tool execution.
#[derive(Debug, Clone)]
pub struct ExecutionConfig {
    /// Default timeout per tool call.
    pub default_timeout: Duration,
    /// Per-tool timeout overrides.
    pub tool_timeouts: HashMap<String, Duration>,
    /// Maximum number of concurrent tool executions.
    pub max_concurrency: usize,
}

impl Default for ExecutionConfig {
    fn default() -> Self {
        Self {
            default_timeout: Duration::from_secs(120),
            tool_timeouts: HashMap::new(),
            max_concurrency: 8,
        }
    }
}

impl ExecutionConfig {
    /// Get the timeout for a specific tool.
    pub fn timeout_for(&self, tool_name: &str) -> Duration {
        self.tool_timeouts
            .get(tool_name)
            .copied()
            .unwrap_or(self.default_timeout)
    }

    /// Set a custom timeout for a specific tool.
    pub fn set_tool_timeout(&mut self, tool_name: impl Into<String>, timeout: Duration) {
        self.tool_timeouts.insert(tool_name.into(), timeout);
    }
}

/// Dependency graph for tool calls.
#[derive(Debug, Clone)]
pub struct DependencyGraph {
    /// All tool call IDs.
    nodes: HashSet<String>,
    /// Edges: key depends on values.
    edges: HashMap<String, Vec<String>>,
}

impl DependencyGraph {
    /// Build a dependency graph from a list of tool calls.
    pub fn from_tool_calls(calls: &[ToolCall]) -> Self {
        let mut nodes = HashSet::new();
        let mut edges = HashMap::new();
        for call in calls {
            nodes.insert(call.id.clone());
            if !call.depends_on.is_empty() {
                edges.insert(call.id.clone(), call.depends_on.clone());
            }
        }
        Self { nodes, edges }
    }

    /// Get tool calls that have no unresolved dependencies.
    /// `completed` is the set of already-completed tool call IDs.
    pub fn ready_calls(&self, completed: &HashSet<String>) -> Vec<String> {
        self.nodes
            .iter()
            .filter(|id| !completed.contains(*id))
            .filter(|id| {
                self.edges
                    .get(*id)
                    .map_or(true, |deps| deps.iter().all(|d| completed.contains(d)))
            })
            .cloned()
            .collect()
    }

    /// Check if all nodes have been completed.
    pub fn all_completed(&self, completed: &HashSet<String>) -> bool {
        self.nodes.iter().all(|n| completed.contains(n))
    }

    /// Detect cycles in the dependency graph using DFS.
    pub fn has_cycle(&self) -> bool {
        let mut visited = HashSet::new();
        let mut rec_stack = HashSet::new();

        for node in &self.nodes {
            if !visited.contains(node) && self.dfs_has_cycle(node, &mut visited, &mut rec_stack) {
                return true;
            }
        }
        false
    }

    fn dfs_has_cycle(
        &self,
        node: &str,
        visited: &mut HashSet<String>,
        rec_stack: &mut HashSet<String>,
    ) -> bool {
        visited.insert(node.to_string());
        rec_stack.insert(node.to_string());

        if let Some(deps) = self.edges.get(node) {
            for dep in deps {
                if !visited.contains(dep.as_str()) {
                    if self.dfs_has_cycle(dep, visited, rec_stack) {
                        return true;
                    }
                } else if rec_stack.contains(dep.as_str()) {
                    return true;
                }
            }
        }

        rec_stack.remove(node);
        false
    }

    /// Get the total number of nodes.
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// Compute a valid execution order (topological sort).
    /// Returns None if there is a cycle.
    pub fn topological_order(&self) -> Option<Vec<String>> {
        if self.has_cycle() {
            return None;
        }

        let mut result = Vec::new();
        let mut completed = HashSet::new();

        while !self.all_completed(&completed) {
            let ready = self.ready_calls(&completed);
            if ready.is_empty() {
                return None; // Should not happen if no cycle
            }
            for id in &ready {
                result.push(id.clone());
                completed.insert(id.clone());
            }
        }

        Some(result)
    }
}

/// Execution plan: the ordered batches of tool calls to execute.
#[derive(Debug, Clone)]
pub struct ExecutionPlan {
    /// Batches of tool calls. Within each batch, calls can run in parallel.
    pub batches: Vec<Vec<String>>,
    /// Lookup from tool call ID to the call itself.
    pub calls: HashMap<String, ToolCall>,
}

impl ExecutionPlan {
    /// Build an execution plan from tool calls.
    /// Returns error if there are dependency cycles.
    pub fn build(calls: Vec<ToolCall>) -> anyhow::Result<Self> {
        let graph = DependencyGraph::from_tool_calls(&calls);
        if graph.has_cycle() {
            anyhow::bail!("Dependency cycle detected in tool calls");
        }

        let mut batches = Vec::new();
        let mut completed = HashSet::new();

        while !graph.all_completed(&completed) {
            let ready = graph.ready_calls(&completed);
            if ready.is_empty() {
                break;
            }
            for id in &ready {
                completed.insert(id.clone());
            }
            batches.push(ready);
        }

        let calls_map: HashMap<String, ToolCall> =
            calls.into_iter().map(|c| (c.id.clone(), c)).collect();

        Ok(Self {
            batches,
            calls: calls_map,
        })
    }

    /// Total number of tool calls in the plan.
    pub fn total_calls(&self) -> usize {
        self.calls.len()
    }

    /// Number of execution batches.
    pub fn batch_count(&self) -> usize {
        self.batches.len()
    }

    /// Get a tool call by ID.
    pub fn get_call(&self, id: &str) -> Option<&ToolCall> {
        self.calls.get(id)
    }
}

/// Aggregated results from executing a plan.
#[derive(Debug, Clone, Default)]
pub struct ExecutionResults {
    /// Results indexed by tool call ID.
    pub results: HashMap<String, ToolCallResult>,
    /// Total execution duration.
    pub total_duration_ms: u64,
}

impl ExecutionResults {
    /// Add a result.
    pub fn add(&mut self, result: ToolCallResult) {
        self.results.insert(result.tool_use_id.clone(), result);
    }

    /// Get a result by tool call ID.
    pub fn get(&self, tool_use_id: &str) -> Option<&ToolCallResult> {
        self.results.get(tool_use_id)
    }

    /// Check if all results were successful (no errors).
    pub fn all_ok(&self) -> bool {
        self.results.values().all(|r| !r.is_error)
    }

    /// Get the IDs of failed tool calls.
    pub fn failed_ids(&self) -> Vec<String> {
        self.results
            .iter()
            .filter(|(_, r)| r.is_error)
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// Number of results collected.
    pub fn count(&self) -> usize {
        self.results.len()
    }

    /// Convert results to a list of (tool_use_id, content, is_error) tuples,
    /// ordered by tool_use_id for deterministic output.
    pub fn to_ordered_tuples(&self) -> Vec<(String, String, bool)> {
        let mut tuples: Vec<_> = self
            .results
            .values()
            .map(|r| (r.tool_use_id.clone(), r.content.clone(), r.is_error))
            .collect();
        tuples.sort_by(|a, b| a.0.cmp(&b.0));
        tuples
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_call(id: &str, name: &str, deps: Vec<&str>) -> ToolCall {
        ToolCall {
            id: id.to_string(),
            name: name.to_string(),
            input: serde_json::json!({}),
            depends_on: deps.into_iter().map(String::from).collect(),
        }
    }

    #[test]
    fn test_execution_config_default() {
        let config = ExecutionConfig::default();
        assert_eq!(config.default_timeout, Duration::from_secs(120));
        assert_eq!(config.max_concurrency, 8);
        assert!(config.tool_timeouts.is_empty());
    }

    #[test]
    fn test_execution_config_timeout_for() {
        let mut config = ExecutionConfig::default();
        config.set_tool_timeout("Bash", Duration::from_secs(300));

        assert_eq!(config.timeout_for("Bash"), Duration::from_secs(300));
        assert_eq!(config.timeout_for("Read"), Duration::from_secs(120));
    }

    #[test]
    fn test_dependency_graph_no_deps() {
        let calls = vec![
            make_call("t1", "Read", vec![]),
            make_call("t2", "Grep", vec![]),
            make_call("t3", "Glob", vec![]),
        ];
        let graph = DependencyGraph::from_tool_calls(&calls);

        assert_eq!(graph.node_count(), 3);
        assert!(!graph.has_cycle());

        let ready = graph.ready_calls(&HashSet::new());
        assert_eq!(ready.len(), 3);
    }

    #[test]
    fn test_dependency_graph_with_deps() {
        let calls = vec![
            make_call("t1", "Read", vec![]),
            make_call("t2", "Edit", vec!["t1"]),
            make_call("t3", "Bash", vec!["t2"]),
        ];
        let graph = DependencyGraph::from_tool_calls(&calls);

        assert!(!graph.has_cycle());

        // Only t1 is ready initially
        let ready = graph.ready_calls(&HashSet::new());
        assert_eq!(ready, vec!["t1"]);

        // After t1 completes, t2 is ready
        let mut completed = HashSet::new();
        completed.insert("t1".to_string());
        let ready = graph.ready_calls(&completed);
        assert_eq!(ready, vec!["t2"]);
    }

    #[test]
    fn test_dependency_graph_cycle_detection() {
        let calls = vec![
            make_call("t1", "A", vec!["t2"]),
            make_call("t2", "B", vec!["t1"]),
        ];
        let graph = DependencyGraph::from_tool_calls(&calls);
        assert!(graph.has_cycle());
    }

    #[test]
    fn test_dependency_graph_no_cycle() {
        let calls = vec![
            make_call("t1", "A", vec![]),
            make_call("t2", "B", vec!["t1"]),
            make_call("t3", "C", vec!["t1"]),
            make_call("t4", "D", vec!["t2", "t3"]),
        ];
        let graph = DependencyGraph::from_tool_calls(&calls);
        assert!(!graph.has_cycle());
    }

    #[test]
    fn test_topological_order() {
        let calls = vec![
            make_call("t1", "A", vec![]),
            make_call("t2", "B", vec!["t1"]),
            make_call("t3", "C", vec!["t1"]),
            make_call("t4", "D", vec!["t2", "t3"]),
        ];
        let graph = DependencyGraph::from_tool_calls(&calls);
        let order = graph.topological_order().unwrap();

        // t1 must come before t2, t3; t2, t3 before t4
        let pos = |id: &str| order.iter().position(|x| x == id).unwrap();
        assert!(pos("t1") < pos("t2"));
        assert!(pos("t1") < pos("t3"));
        assert!(pos("t2") < pos("t4"));
        assert!(pos("t3") < pos("t4"));
    }

    #[test]
    fn test_topological_order_cycle() {
        let calls = vec![
            make_call("t1", "A", vec!["t2"]),
            make_call("t2", "B", vec!["t1"]),
        ];
        let graph = DependencyGraph::from_tool_calls(&calls);
        assert!(graph.topological_order().is_none());
    }

    #[test]
    fn test_execution_plan_build() {
        let calls = vec![
            make_call("t1", "Read", vec![]),
            make_call("t2", "Read", vec![]),
            make_call("t3", "Edit", vec!["t1"]),
        ];
        let plan = ExecutionPlan::build(calls).unwrap();

        assert_eq!(plan.total_calls(), 3);
        assert_eq!(plan.batch_count(), 2);
        // First batch: t1 and t2 (no deps)
        assert!(plan.batches[0].contains(&"t1".to_string()));
        assert!(plan.batches[0].contains(&"t2".to_string()));
        // Second batch: t3
        assert!(plan.batches[1].contains(&"t3".to_string()));
    }

    #[test]
    fn test_execution_plan_build_cycle_error() {
        let calls = vec![
            make_call("t1", "A", vec!["t2"]),
            make_call("t2", "B", vec!["t1"]),
        ];
        let result = ExecutionPlan::build(calls);
        assert!(result.is_err());
    }

    #[test]
    fn test_execution_plan_get_call() {
        let calls = vec![make_call("t1", "Read", vec![])];
        let plan = ExecutionPlan::build(calls).unwrap();
        let call = plan.get_call("t1").unwrap();
        assert_eq!(call.name, "Read");
        assert!(plan.get_call("nonexistent").is_none());
    }

    #[test]
    fn test_execution_results_add_and_get() {
        let mut results = ExecutionResults::default();
        results.add(ToolCallResult {
            tool_use_id: "t1".to_string(),
            content: "file content".to_string(),
            is_error: false,
            duration_ms: 50,
        });

        assert_eq!(results.count(), 1);
        assert!(results.get("t1").is_some());
        assert_eq!(results.get("t1").unwrap().content, "file content");
        assert!(results.get("t2").is_none());
    }

    #[test]
    fn test_execution_results_all_ok() {
        let mut results = ExecutionResults::default();
        results.add(ToolCallResult {
            tool_use_id: "t1".into(),
            content: "ok".into(),
            is_error: false,
            duration_ms: 10,
        });
        results.add(ToolCallResult {
            tool_use_id: "t2".into(),
            content: "ok".into(),
            is_error: false,
            duration_ms: 20,
        });
        assert!(results.all_ok());
    }

    #[test]
    fn test_execution_results_with_errors() {
        let mut results = ExecutionResults::default();
        results.add(ToolCallResult {
            tool_use_id: "t1".into(),
            content: "ok".into(),
            is_error: false,
            duration_ms: 10,
        });
        results.add(ToolCallResult {
            tool_use_id: "t2".into(),
            content: "error occurred".into(),
            is_error: true,
            duration_ms: 5,
        });
        assert!(!results.all_ok());
        assert_eq!(results.failed_ids(), vec!["t2"]);
    }

    #[test]
    fn test_execution_results_to_ordered_tuples() {
        let mut results = ExecutionResults::default();
        results.add(ToolCallResult {
            tool_use_id: "t2".into(),
            content: "second".into(),
            is_error: false,
            duration_ms: 10,
        });
        results.add(ToolCallResult {
            tool_use_id: "t1".into(),
            content: "first".into(),
            is_error: false,
            duration_ms: 5,
        });

        let tuples = results.to_ordered_tuples();
        assert_eq!(tuples[0].0, "t1");
        assert_eq!(tuples[1].0, "t2");
    }

    #[test]
    fn test_tool_call_serde_roundtrip() {
        let call = make_call("t1", "Bash", vec!["t0"]);
        let json = serde_json::to_string(&call).unwrap();
        let parsed: ToolCall = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.id, "t1");
        assert_eq!(parsed.name, "Bash");
        assert_eq!(parsed.depends_on, vec!["t0"]);
    }

    #[test]
    fn test_tool_call_result_serde_roundtrip() {
        let result = ToolCallResult {
            tool_use_id: "t1".into(),
            content: "output data".into(),
            is_error: false,
            duration_ms: 42,
        };
        let json = serde_json::to_string(&result).unwrap();
        let parsed: ToolCallResult = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.tool_use_id, "t1");
        assert_eq!(parsed.duration_ms, 42);
    }

    #[test]
    fn test_all_completed() {
        let calls = vec![make_call("t1", "A", vec![]), make_call("t2", "B", vec![])];
        let graph = DependencyGraph::from_tool_calls(&calls);

        let mut completed = HashSet::new();
        assert!(!graph.all_completed(&completed));

        completed.insert("t1".to_string());
        assert!(!graph.all_completed(&completed));

        completed.insert("t2".to_string());
        assert!(graph.all_completed(&completed));
    }

    #[test]
    fn test_diamond_dependency() {
        // Diamond: t1 -> t2, t1 -> t3, t2 -> t4, t3 -> t4
        let calls = vec![
            make_call("t1", "A", vec![]),
            make_call("t2", "B", vec!["t1"]),
            make_call("t3", "C", vec!["t1"]),
            make_call("t4", "D", vec!["t2", "t3"]),
        ];
        let plan = ExecutionPlan::build(calls).unwrap();

        assert_eq!(plan.batch_count(), 3);
        // Batch 0: t1
        assert_eq!(plan.batches[0].len(), 1);
        assert!(plan.batches[0].contains(&"t1".to_string()));
        // Batch 1: t2, t3
        assert_eq!(plan.batches[1].len(), 2);
        // Batch 2: t4
        assert_eq!(plan.batches[2].len(), 1);
        assert!(plan.batches[2].contains(&"t4".to_string()));
    }
}
