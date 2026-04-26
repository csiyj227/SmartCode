//! Agent summary service
//!
//! Generates structured summaries of agent work sessions,
//! tracking files changed, tools used, and overall outcome.

use std::time::{Duration, Instant};

/// Outcome of an agent task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SummaryOutcome {
    /// Task completed successfully
    Success,
    /// Task partially completed
    PartialSuccess,
    /// Task failed with reason
    Failed(String),
    /// Task was cancelled by user
    Cancelled,
}

impl std::fmt::Display for SummaryOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SummaryOutcome::Success => write!(f, "success"),
            SummaryOutcome::PartialSuccess => write!(f, "partial_success"),
            SummaryOutcome::Failed(reason) => write!(f, "failed: {}", reason),
            SummaryOutcome::Cancelled => write!(f, "cancelled"),
        }
    }
}

/// Structured summary of an agent work session.
#[derive(Debug, Clone)]
pub struct AgentSummary {
    /// Unique identifier for the agent run
    pub agent_id: String,
    /// Human-readable description of the task
    pub task_description: String,
    /// Files that were modified during the session
    pub files_changed: Vec<String>,
    /// Tools that were invoked
    pub tools_used: Vec<String>,
    /// Number of conversation turns
    pub turns: usize,
    /// Total tokens consumed
    pub tokens_used: u64,
    /// Wall-clock duration of the session
    pub duration: Duration,
    /// Final outcome
    pub outcome: SummaryOutcome,
}

/// Service that builds agent summaries incrementally.
pub struct AgentSummaryService {
    agent_id: String,
    task_description: String,
    files_changed: Vec<String>,
    tools_used: Vec<String>,
    turns: usize,
    tokens_used: u64,
    start_time: Instant,
    outcome: SummaryOutcome,
}

impl AgentSummaryService {
    /// Create a new summary service for a given agent run.
    pub fn new(agent_id: impl Into<String>, task_description: impl Into<String>) -> Self {
        Self {
            agent_id: agent_id.into(),
            task_description: task_description.into(),
            files_changed: Vec::new(),
            tools_used: Vec::new(),
            turns: 0,
            tokens_used: 0,
            start_time: Instant::now(),
            outcome: SummaryOutcome::Success,
        }
    }

    /// Record one conversation turn, adding token count.
    pub fn record_turn(&mut self, tokens: u64) {
        self.turns += 1;
        self.tokens_used += tokens;
    }

    /// Record a file that was changed.
    pub fn record_file_change(&mut self, path: impl Into<String>) {
        let path = path.into();
        if !self.files_changed.contains(&path) {
            self.files_changed.push(path);
        }
    }

    /// Record a tool invocation.
    pub fn record_tool_use(&mut self, tool_name: impl Into<String>) {
        let name = tool_name.into();
        if !self.tools_used.contains(&name) {
            self.tools_used.push(name);
        }
    }

    /// Set the outcome and finalize the summary.
    pub fn finalize(&mut self, outcome: SummaryOutcome) -> AgentSummary {
        self.outcome = outcome;
        AgentSummary {
            agent_id: self.agent_id.clone(),
            task_description: self.task_description.clone(),
            files_changed: self.files_changed.clone(),
            tools_used: self.tools_used.clone(),
            turns: self.turns,
            tokens_used: self.tokens_used,
            duration: self.start_time.elapsed(),
            outcome: self.outcome.clone(),
        }
    }

    /// Format a summary as a human-readable report.
    pub fn format_summary(summary: &AgentSummary) -> String {
        let mut lines = Vec::new();
        lines.push(format!("Agent: {}", summary.agent_id));
        lines.push(format!("Task: {}", summary.task_description));
        lines.push(format!("Outcome: {}", summary.outcome));
        lines.push(format!("Turns: {}", summary.turns));
        lines.push(format!("Tokens: {}", summary.tokens_used));
        lines.push(format!("Duration: {:.1}s", summary.duration.as_secs_f64()));

        if !summary.files_changed.is_empty() {
            lines.push(format!("Files changed ({})", summary.files_changed.len()));
            for f in &summary.files_changed {
                lines.push(format!("  - {}", f));
            }
        }

        if !summary.tools_used.is_empty() {
            lines.push(format!("Tools used: {}", summary.tools_used.join(", ")));
        }

        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_service() {
        let svc = AgentSummaryService::new("agent-1", "Fix bug #42");
        assert_eq!(svc.turns, 0);
        assert_eq!(svc.tokens_used, 0);
        assert!(svc.files_changed.is_empty());
    }

    #[test]
    fn test_record_turn() {
        let mut svc = AgentSummaryService::new("a", "task");
        svc.record_turn(100);
        svc.record_turn(200);
        assert_eq!(svc.turns, 2);
        assert_eq!(svc.tokens_used, 300);
    }

    #[test]
    fn test_record_file_change_dedup() {
        let mut svc = AgentSummaryService::new("a", "task");
        svc.record_file_change("src/main.rs");
        svc.record_file_change("src/main.rs");
        svc.record_file_change("src/lib.rs");
        assert_eq!(svc.files_changed.len(), 2);
    }

    #[test]
    fn test_record_tool_use_dedup() {
        let mut svc = AgentSummaryService::new("a", "task");
        svc.record_tool_use("Read");
        svc.record_tool_use("Read");
        svc.record_tool_use("Bash");
        assert_eq!(svc.tools_used.len(), 2);
    }

    #[test]
    fn test_finalize() {
        let mut svc = AgentSummaryService::new("agent-1", "Fix bug");
        svc.record_turn(500);
        svc.record_file_change("src/lib.rs");
        svc.record_tool_use("Edit");
        let summary = svc.finalize(SummaryOutcome::Success);
        assert_eq!(summary.agent_id, "agent-1");
        assert_eq!(summary.turns, 1);
        assert_eq!(summary.tokens_used, 500);
        assert_eq!(summary.outcome, SummaryOutcome::Success);
    }

    #[test]
    fn test_format_summary() {
        let summary = AgentSummary {
            agent_id: "agent-1".into(),
            task_description: "Fix bug".into(),
            files_changed: vec!["src/main.rs".into()],
            tools_used: vec!["Read".into(), "Edit".into()],
            turns: 3,
            tokens_used: 1500,
            duration: Duration::from_secs(10),
            outcome: SummaryOutcome::Failed("timeout".into()),
        };
        let text = AgentSummaryService::format_summary(&summary);
        assert!(text.contains("Agent: agent-1"));
        assert!(text.contains("failed: timeout"));
        assert!(text.contains("src/main.rs"));
        assert!(text.contains("Read, Edit"));
    }

    #[test]
    fn test_outcome_display() {
        assert_eq!(SummaryOutcome::Success.to_string(), "success");
        assert_eq!(SummaryOutcome::Cancelled.to_string(), "cancelled");
        assert_eq!(
            SummaryOutcome::Failed("err".into()).to_string(),
            "failed: err"
        );
    }
}
