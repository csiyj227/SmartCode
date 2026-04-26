use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Snapshot of agent memory for context preservation across sub-agent invocations.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AgentMemorySnapshot {
    /// Key findings or facts discovered during the session.
    pub facts: Vec<String>,
    /// File paths that have been read or are known to be relevant.
    pub relevant_files: Vec<String>,
    /// Decisions made and their rationale.
    pub decisions: Vec<AgentDecision>,
    /// Free-form key-value metadata.
    pub metadata: HashMap<String, String>,
}

/// A recorded decision with its rationale.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentDecision {
    pub decision: String,
    pub rationale: String,
}

impl AgentMemorySnapshot {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_fact(&mut self, fact: impl Into<String>) {
        self.facts.push(fact.into());
    }

    pub fn add_file(&mut self, path: impl Into<String>) {
        let p = path.into();
        if !self.relevant_files.contains(&p) {
            self.relevant_files.push(p);
        }
    }

    pub fn add_decision(&mut self, decision: impl Into<String>, rationale: impl Into<String>) {
        self.decisions.push(AgentDecision {
            decision: decision.into(),
            rationale: rationale.into(),
        });
    }

    pub fn to_context_string(&self) -> String {
        let mut parts = Vec::new();
        if !self.facts.is_empty() {
            parts.push(format!("Known facts:\n{}", self.facts.iter()
                .map(|f| format!("- {}", f)).collect::<Vec<_>>().join("\n")));
        }
        if !self.relevant_files.is_empty() {
            parts.push(format!("Relevant files:\n{}", self.relevant_files.iter()
                .map(|f| format!("- {}", f)).collect::<Vec<_>>().join("\n")));
        }
        if !self.decisions.is_empty() {
            parts.push(format!("Decisions:\n{}", self.decisions.iter()
                .map(|d| format!("- {} (because: {})", d.decision, d.rationale))
                .collect::<Vec<_>>().join("\n")));
        }
        parts.join("\n\n")
    }

    pub fn is_empty(&self) -> bool {
        self.facts.is_empty() && self.relevant_files.is_empty()
            && self.decisions.is_empty() && self.metadata.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_snapshot_is_empty() {
        let snap = AgentMemorySnapshot::new();
        assert!(snap.is_empty());
    }

    #[test]
    fn test_add_fact() {
        let mut snap = AgentMemorySnapshot::new();
        snap.add_fact("The project uses Rust");
        assert!(!snap.is_empty());
    }

    #[test]
    fn test_add_file_deduplicates() {
        let mut snap = AgentMemorySnapshot::new();
        snap.add_file("src/main.rs");
        snap.add_file("src/main.rs");
        assert_eq!(snap.relevant_files.len(), 1);
    }

    #[test]
    fn test_to_context_string() {
        let mut snap = AgentMemorySnapshot::new();
        snap.add_fact("Uses Cargo");
        snap.add_file("Cargo.toml");
        snap.add_decision("Build with release", "performance matters");
        let ctx = snap.to_context_string();
        assert!(ctx.contains("Uses Cargo"));
        assert!(ctx.contains("Cargo.toml"));
    }

    #[test]
    fn test_serialization() {
        let mut snap = AgentMemorySnapshot::new();
        snap.add_fact("test fact");
        let json = serde_json::to_string(&snap).unwrap();
        let deserialized: AgentMemorySnapshot = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized.facts, snap.facts);
    }
}
