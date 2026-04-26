use std::collections::{HashMap, HashSet};
use std::time::Duration;

use super::types::TaskResult;

/// A conflict detected when multiple agents modify the same file.
#[derive(Debug, Clone)]
pub struct FileConflict {
    /// The file path that was modified by more than one task.
    pub file_path: String,
    /// Task IDs that modified this file.
    pub task_ids: Vec<String>,
}

impl FileConflict {
    /// Human-readable description of the conflict.
    pub fn describe(&self) -> String {
        format!(
            "'{}' modified by tasks: [{}]",
            self.file_path,
            self.task_ids.join(", ")
        )
    }
}

/// A single result entry tagged with its originating task.
#[derive(Debug, Clone)]
struct TaggedResult {
    task_id: String,
    result: TaskResult,
}

/// Aggregates results from multiple agent tasks.
///
/// Provides conflict detection (when agents touch the same files),
/// merged summaries, and basic statistics.
#[derive(Debug)]
pub struct ResultAggregator {
    results: Vec<TaggedResult>,
}

impl ResultAggregator {
    pub fn new() -> Self {
        Self {
            results: Vec::new(),
        }
    }

    /// Add a result from a completed task.
    pub fn add_result(&mut self, task_id: impl Into<String>, result: TaskResult) {
        self.results.push(TaggedResult {
            task_id: task_id.into(),
            result,
        });
    }

    /// Merge all result outputs into a single combined string, separated by headers.
    pub fn merge_results(&self) -> String {
        self.results
            .iter()
            .map(|tr| {
                format!("--- [{}] ---\n{}", tr.task_id, tr.result.output)
            })
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    /// Detect file conflicts: files modified by more than one task.
    pub fn detect_conflicts(&self) -> Vec<FileConflict> {
        let mut file_to_tasks: HashMap<&str, Vec<&str>> = HashMap::new();

        for tr in &self.results {
            for file in &tr.result.files_changed {
                file_to_tasks
                    .entry(file.as_str())
                    .or_default()
                    .push(&tr.task_id);
            }
        }

        let mut conflicts: Vec<FileConflict> = file_to_tasks
            .into_iter()
            .filter(|(_, tasks)| tasks.len() > 1)
            .map(|(file, tasks)| FileConflict {
                file_path: file.to_string(),
                task_ids: tasks.into_iter().map(String::from).collect(),
            })
            .collect();

        conflicts.sort_by(|a, b| a.file_path.cmp(&b.file_path));
        conflicts
    }

    /// Return true if any conflicts exist.
    pub fn has_conflicts(&self) -> bool {
        !self.detect_conflicts().is_empty()
    }

    /// Collect all unique files changed across all results.
    pub fn all_files_changed(&self) -> Vec<String> {
        let mut set = HashSet::new();
        for tr in &self.results {
            for f in &tr.result.files_changed {
                set.insert(f.clone());
            }
        }
        let mut files: Vec<String> = set.into_iter().collect();
        files.sort();
        files
    }

    /// Total tokens used across all results.
    pub fn total_tokens(&self) -> u64 {
        self.results.iter().map(|tr| tr.result.tokens_used).sum()
    }

    /// Total duration across all results (sum, not wall-clock).
    pub fn total_duration(&self) -> Duration {
        self.results
            .iter()
            .map(|tr| tr.result.duration)
            .sum()
    }

    /// Number of results collected so far.
    pub fn count(&self) -> usize {
        self.results.len()
    }

    /// Produce a human-readable summary of the aggregated results.
    pub fn summary(&self) -> String {
        let conflicts = self.detect_conflicts();
        let conflict_str = if conflicts.is_empty() {
            "no conflicts".to_string()
        } else {
            format!(
                "{} conflict(s): {}",
                conflicts.len(),
                conflicts
                    .iter()
                    .map(|c| c.describe())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        };

        format!(
            "Aggregated {} result(s) | {} file(s) changed | {} tokens | {:.1}s total | {}",
            self.count(),
            self.all_files_changed().len(),
            self.total_tokens(),
            self.total_duration().as_secs_f64(),
            conflict_str,
        )
    }

    /// Attempt a simple diff-based merge: concatenate non-conflicting file changes
    /// and flag conflicting ones. Returns (merged_files, conflict_files).
    pub fn diff_merge(&self) -> (Vec<String>, Vec<String>) {
        let conflicts: HashSet<String> = self
            .detect_conflicts()
            .into_iter()
            .map(|c| c.file_path)
            .collect();

        let all = self.all_files_changed();
        let merged: Vec<String> = all.iter().filter(|f| !conflicts.contains(*f)).cloned().collect();
        let conflicted: Vec<String> = all.iter().filter(|f| conflicts.contains(*f)).cloned().collect();
        (merged, conflicted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_result(output: &str, files: Vec<&str>, tokens: u64, ms: u64) -> TaskResult {
        TaskResult::new(
            output.to_string(),
            files.into_iter().map(String::from).collect(),
            tokens,
            Duration::from_millis(ms),
        )
    }

    #[test]
    fn test_add_and_count() {
        let mut agg = ResultAggregator::new();
        assert_eq!(agg.count(), 0);
        agg.add_result("t1", make_result("ok", vec![], 10, 50));
        assert_eq!(agg.count(), 1);
    }

    #[test]
    fn test_merge_results_format() {
        let mut agg = ResultAggregator::new();
        agg.add_result("t1", make_result("output A", vec![], 0, 0));
        agg.add_result("t2", make_result("output B", vec![], 0, 0));
        let merged = agg.merge_results();
        assert!(merged.contains("--- [t1] ---"));
        assert!(merged.contains("output A"));
        assert!(merged.contains("--- [t2] ---"));
        assert!(merged.contains("output B"));
    }

    #[test]
    fn test_no_conflicts() {
        let mut agg = ResultAggregator::new();
        agg.add_result("t1", make_result("ok", vec!["a.rs"], 0, 0));
        agg.add_result("t2", make_result("ok", vec!["b.rs"], 0, 0));
        assert!(!agg.has_conflicts());
        assert!(agg.detect_conflicts().is_empty());
    }

    #[test]
    fn test_conflict_detected() {
        let mut agg = ResultAggregator::new();
        agg.add_result("t1", make_result("ok", vec!["shared.rs", "a.rs"], 0, 0));
        agg.add_result("t2", make_result("ok", vec!["shared.rs", "b.rs"], 0, 0));

        let conflicts = agg.detect_conflicts();
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].file_path, "shared.rs");
        assert_eq!(conflicts[0].task_ids.len(), 2);
        assert!(agg.has_conflicts());
    }

    #[test]
    fn test_all_files_changed_deduplicates() {
        let mut agg = ResultAggregator::new();
        agg.add_result("t1", make_result("ok", vec!["x.rs", "y.rs"], 0, 0));
        agg.add_result("t2", make_result("ok", vec!["y.rs", "z.rs"], 0, 0));

        let files = agg.all_files_changed();
        assert_eq!(files.len(), 3);
        assert!(files.contains(&"x.rs".to_string()));
        assert!(files.contains(&"y.rs".to_string()));
        assert!(files.contains(&"z.rs".to_string()));
    }

    #[test]
    fn test_total_tokens() {
        let mut agg = ResultAggregator::new();
        agg.add_result("t1", make_result("", vec![], 100, 0));
        agg.add_result("t2", make_result("", vec![], 250, 0));
        assert_eq!(agg.total_tokens(), 350);
    }

    #[test]
    fn test_total_duration() {
        let mut agg = ResultAggregator::new();
        agg.add_result("t1", make_result("", vec![], 0, 100));
        agg.add_result("t2", make_result("", vec![], 0, 200));
        assert_eq!(agg.total_duration(), Duration::from_millis(300));
    }

    #[test]
    fn test_summary_no_conflicts() {
        let mut agg = ResultAggregator::new();
        agg.add_result("t1", make_result("done", vec!["f.rs"], 50, 100));
        let s = agg.summary();
        assert!(s.contains("1 result(s)"));
        assert!(s.contains("1 file(s)"));
        assert!(s.contains("50 tokens"));
        assert!(s.contains("no conflicts"));
    }

    #[test]
    fn test_summary_with_conflicts() {
        let mut agg = ResultAggregator::new();
        agg.add_result("t1", make_result("ok", vec!["x.rs"], 0, 0));
        agg.add_result("t2", make_result("ok", vec!["x.rs"], 0, 0));
        let s = agg.summary();
        assert!(s.contains("1 conflict(s)"));
        assert!(s.contains("x.rs"));
    }

    #[test]
    fn test_diff_merge_separates_conflicts() {
        let mut agg = ResultAggregator::new();
        agg.add_result("t1", make_result("ok", vec!["a.rs", "shared.rs"], 0, 0));
        agg.add_result("t2", make_result("ok", vec!["b.rs", "shared.rs"], 0, 0));

        let (merged, conflicted) = agg.diff_merge();
        assert!(merged.contains(&"a.rs".to_string()));
        assert!(merged.contains(&"b.rs".to_string()));
        assert!(!merged.contains(&"shared.rs".to_string()));
        assert!(conflicted.contains(&"shared.rs".to_string()));
    }

    #[test]
    fn test_conflict_describe() {
        let c = FileConflict {
            file_path: "lib.rs".into(),
            task_ids: vec!["t1".into(), "t2".into()],
        };
        let desc = c.describe();
        assert!(desc.contains("lib.rs"));
        assert!(desc.contains("t1"));
        assert!(desc.contains("t2"));
    }
}
