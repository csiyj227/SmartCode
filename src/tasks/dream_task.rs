use std::path::PathBuf;

use super::types::TaskId;

/// Configuration for a dream (memory consolidation) background task.
///
/// Modeled after SmartCode's `DreamTask`, which manages automatic memory
/// consolidation by reviewing recent sessions and merging/pruning memory files.
#[derive(Debug, Clone)]
pub struct DreamTaskConfig {
    /// Directory where memory files are stored.
    pub memory_dir: PathBuf,
    /// Whether to automatically extract new memories from sessions.
    pub auto_extract: bool,
    /// Maximum number of memories to process in one run.
    pub max_memories: usize,
}

impl DreamTaskConfig {
    /// Create a config with the given memory directory and defaults.
    pub fn new(memory_dir: impl Into<PathBuf>) -> Self {
        Self {
            memory_dir: memory_dir.into(),
            auto_extract: true,
            max_memories: 10,
        }
    }
}

/// State tracker for a dream task. Records how many memories were
/// extracted, merged, and removed during the consolidation run.
///
/// The dream task in SmartCode has phases (starting -> updating) and
/// tracks files touched and turns. This Rust version focuses on the
/// aggregate counts for simplicity.
#[derive(Debug)]
pub struct DreamTaskState {
    config: DreamTaskConfig,
    task_id: TaskId,
    memories_extracted: usize,
    memories_merged: usize,
    memories_removed: usize,
}

impl DreamTaskState {
    /// Create a new dream task state from config and an assigned task ID.
    pub fn new(config: DreamTaskConfig, task_id: TaskId) -> Self {
        Self {
            config,
            task_id,
            memories_extracted: 0,
            memories_merged: 0,
            memories_removed: 0,
        }
    }

    /// Record that some memories were extracted from sessions.
    pub fn record_extraction(&mut self, count: usize) {
        self.memories_extracted += count;
    }

    /// Record that some memories were merged together.
    pub fn record_merge(&mut self, count: usize) {
        self.memories_merged += count;
    }

    /// Record that some memories were pruned/removed.
    pub fn record_removal(&mut self, count: usize) {
        self.memories_removed += count;
    }

    /// Total number of memory operations performed.
    pub fn total_operations(&self) -> usize {
        self.memories_extracted + self.memories_merged + self.memories_removed
    }

    /// Produce a human-readable summary of the dream task's progress.
    pub fn summary(&self) -> String {
        if self.total_operations() == 0 {
            return "dreaming (no changes yet)".to_string();
        }
        let mut parts = Vec::new();
        if self.memories_extracted > 0 {
            parts.push(format!("{} extracted", self.memories_extracted));
        }
        if self.memories_merged > 0 {
            parts.push(format!("{} merged", self.memories_merged));
        }
        if self.memories_removed > 0 {
            parts.push(format!("{} removed", self.memories_removed));
        }
        format!("dream: {}", parts.join(", "))
    }

    /// The task ID associated with this dream task.
    pub fn task_id(&self) -> &TaskId {
        &self.task_id
    }

    /// The underlying configuration.
    pub fn config(&self) -> &DreamTaskConfig {
        &self.config
    }

    /// Number of memories extracted so far.
    pub fn memories_extracted(&self) -> usize {
        self.memories_extracted
    }

    /// Number of memories merged so far.
    pub fn memories_merged(&self) -> usize {
        self.memories_merged
    }

    /// Number of memories removed so far.
    pub fn memories_removed(&self) -> usize {
        self.memories_removed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_config() -> DreamTaskConfig {
        DreamTaskConfig::new("/tmp/memories")
    }

    #[test]
    fn new_dream_state() {
        let state = DreamTaskState::new(sample_config(), TaskId::new("d1"));
        assert_eq!(state.memories_extracted(), 0);
        assert_eq!(state.memories_merged(), 0);
        assert_eq!(state.memories_removed(), 0);
        assert_eq!(state.total_operations(), 0);
    }

    #[test]
    fn record_operations() {
        let mut state = DreamTaskState::new(sample_config(), TaskId::new("d2"));
        state.record_extraction(3);
        state.record_merge(2);
        state.record_removal(1);
        assert_eq!(state.memories_extracted(), 3);
        assert_eq!(state.memories_merged(), 2);
        assert_eq!(state.memories_removed(), 1);
        assert_eq!(state.total_operations(), 6);
    }

    #[test]
    fn summary_no_operations() {
        let state = DreamTaskState::new(sample_config(), TaskId::new("d3"));
        assert_eq!(state.summary(), "dreaming (no changes yet)");
    }

    #[test]
    fn summary_with_operations() {
        let mut state = DreamTaskState::new(sample_config(), TaskId::new("d4"));
        state.record_extraction(5);
        state.record_merge(2);
        let s = state.summary();
        assert!(s.contains("5 extracted"));
        assert!(s.contains("2 merged"));
        assert!(!s.contains("removed"));
    }

    #[test]
    fn config_defaults() {
        let cfg = DreamTaskConfig::new("/home/user/.memories");
        assert!(cfg.auto_extract);
        assert_eq!(cfg.max_memories, 10);
        assert_eq!(cfg.memory_dir, PathBuf::from("/home/user/.memories"));
    }
}
