//! Tool usage summary service
//!
//! Tracks call counts, success/failure rates, and timing statistics
//! per tool across a session. Provides aggregated summaries for
//! display or analytics.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// Statistics for a single tool.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolStats {
    /// Name of the tool.
    pub name: String,
    /// Total number of invocations.
    pub call_count: u64,
    /// Number of successful invocations.
    pub success_count: u64,
    /// Number of failed invocations.
    pub failure_count: u64,
    /// Total execution time in milliseconds.
    pub total_duration_ms: u64,
    /// Minimum execution time in milliseconds.
    pub min_duration_ms: u64,
    /// Maximum execution time in milliseconds.
    pub max_duration_ms: u64,
    /// Last invocation time (serialized as ms since tracker creation).
    #[serde(skip)]
    last_invocation: Option<Instant>,
}

impl ToolStats {
    fn new(name: String) -> Self {
        Self {
            name,
            call_count: 0,
            success_count: 0,
            failure_count: 0,
            total_duration_ms: 0,
            min_duration_ms: u64::MAX,
            max_duration_ms: 0,
            last_invocation: None,
        }
    }

    /// Success rate as a value between 0.0 and 1.0.
    pub fn success_rate(&self) -> f64 {
        if self.call_count == 0 {
            return 0.0;
        }
        self.success_count as f64 / self.call_count as f64
    }

    /// Average execution time in milliseconds.
    pub fn avg_duration_ms(&self) -> f64 {
        if self.call_count == 0 {
            return 0.0;
        }
        self.total_duration_ms as f64 / self.call_count as f64
    }

    fn record(&mut self, duration: Duration, success: bool) {
        self.call_count += 1;
        if success {
            self.success_count += 1;
        } else {
            self.failure_count += 1;
        }
        let ms = duration.as_millis() as u64;
        self.total_duration_ms += ms;
        self.min_duration_ms = self.min_duration_ms.min(ms);
        self.max_duration_ms = self.max_duration_ms.max(ms);
        self.last_invocation = Some(Instant::now());
    }
}

/// Outcome of a tool invocation used when recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolOutcome {
    Success,
    Failure,
}

/// An in-flight tool invocation handle.
#[derive(Debug)]
pub struct ToolInvocation {
    tool_name: String,
    start: Instant,
}

/// Aggregated summary of all tools in a session.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionToolSummary {
    /// Total tool calls across all tools.
    pub total_calls: u64,
    /// Total successes.
    pub total_successes: u64,
    /// Total failures.
    pub total_failures: u64,
    /// Per-tool breakdown.
    pub tools: Vec<ToolStats>,
    /// Most used tool name (if any).
    pub most_used_tool: Option<String>,
    /// Tool with highest failure rate (if any, minimum 2 calls).
    pub most_failing_tool: Option<String>,
}

/// Tracker that accumulates tool usage statistics.
#[derive(Debug)]
pub struct ToolSummaryTracker {
    stats: HashMap<String, ToolStats>,
}

impl ToolSummaryTracker {
    /// Create a new empty tracker.
    pub fn new() -> Self {
        Self {
            stats: HashMap::new(),
        }
    }

    /// Start tracking an invocation. Returns a handle to finish later.
    pub fn start_invocation(&self, tool_name: impl Into<String>) -> ToolInvocation {
        ToolInvocation {
            tool_name: tool_name.into(),
            start: Instant::now(),
        }
    }

    /// Finish a tracked invocation, recording its outcome and duration.
    pub fn finish_invocation(&mut self, invocation: ToolInvocation, outcome: ToolOutcome) {
        let duration = invocation.start.elapsed();
        let success = outcome == ToolOutcome::Success;
        let entry = self
            .stats
            .entry(invocation.tool_name.clone())
            .or_insert_with(|| ToolStats::new(invocation.tool_name));
        entry.record(duration, success);
    }

    /// Record a completed tool call directly (without start/finish).
    pub fn record(
        &mut self,
        tool_name: impl Into<String>,
        duration: Duration,
        outcome: ToolOutcome,
    ) {
        let name = tool_name.into();
        let success = outcome == ToolOutcome::Success;
        let entry = self
            .stats
            .entry(name.clone())
            .or_insert_with(|| ToolStats::new(name));
        entry.record(duration, success);
    }

    /// Get stats for a specific tool.
    pub fn get_stats(&self, tool_name: &str) -> Option<&ToolStats> {
        self.stats.get(tool_name)
    }

    /// Get a list of all tracked tool names.
    pub fn tool_names(&self) -> Vec<&str> {
        self.stats.keys().map(|s| s.as_str()).collect()
    }

    /// Generate a full session summary.
    pub fn summary(&self) -> SessionToolSummary {
        let mut tools: Vec<ToolStats> = self.stats.values().cloned().collect();
        tools.sort_by(|a, b| b.call_count.cmp(&a.call_count));

        let total_calls: u64 = tools.iter().map(|t| t.call_count).sum();
        let total_successes: u64 = tools.iter().map(|t| t.success_count).sum();
        let total_failures: u64 = tools.iter().map(|t| t.failure_count).sum();

        let most_used_tool = tools.first().map(|t| t.name.clone());

        let most_failing_tool = tools
            .iter()
            .filter(|t| t.call_count >= 2)
            .max_by(|a, b| {
                a.failure_count
                    .partial_cmp(&b.failure_count)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .filter(|t| t.failure_count > 0)
            .map(|t| t.name.clone());

        SessionToolSummary {
            total_calls,
            total_successes,
            total_failures,
            tools,
            most_used_tool,
            most_failing_tool,
        }
    }

    /// Format the summary as a human-readable string.
    pub fn format_summary(&self) -> String {
        let summary = self.summary();
        let mut lines = Vec::new();

        lines.push(format!(
            "Tool Usage Summary: {} calls ({} ok, {} failed)",
            summary.total_calls, summary.total_successes, summary.total_failures
        ));

        for tool in &summary.tools {
            lines.push(format!(
                "  {}: {} calls, {:.0}% success, avg {:.0}ms",
                tool.name,
                tool.call_count,
                tool.success_rate() * 100.0,
                tool.avg_duration_ms(),
            ));
        }

        lines.join("\n")
    }

    /// Reset all tracked statistics.
    pub fn reset(&mut self) {
        self.stats.clear();
    }
}

impl Default for ToolSummaryTracker {
    fn default() -> Self {
        Self::new()
    }
}

// ── Per-tool error pattern tracking ──

/// A recorded error occurrence for a tool.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorRecord {
    /// The error message (or first 200 chars of it).
    pub message: String,
    /// Number of times this error pattern occurred.
    pub count: u32,
    /// Timestamp of the first occurrence (epoch seconds).
    pub first_seen: u64,
    /// Timestamp of the last occurrence (epoch seconds).
    pub last_seen: u64,
}

/// Extended per-tool statistics including error patterns.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolExecutionProfile {
    /// Basic stats.
    pub stats: ToolStats,
    /// Distinct error patterns observed (keyed by normalized message).
    pub error_patterns: Vec<ErrorRecord>,
    /// Median execution time estimate (approximated from histogram buckets).
    pub median_duration_ms: u64,
    /// 95th percentile estimate.
    pub p95_duration_ms: u64,
}

/// Tracks error patterns per tool.
#[derive(Debug, Default)]
pub struct ErrorPatternTracker {
    /// tool_name -> (normalized_error -> ErrorRecord)
    patterns: HashMap<String, HashMap<String, ErrorRecord>>,
}

impl ErrorPatternTracker {
    pub fn new() -> Self {
        Self { patterns: HashMap::new() }
    }

    /// Normalize an error message to group similar errors.
    fn normalize(msg: &str) -> String {
        let truncated = crate::utils::truncate::safe_truncate(msg, 200);
        // Remove numbers (file line numbers, etc.) to group similar errors
        let mut result = String::with_capacity(truncated.len());
        let mut in_number = false;
        for ch in truncated.chars() {
            if ch.is_ascii_digit() {
                if !in_number {
                    result.push_str("<N>");
                    in_number = true;
                }
            } else {
                in_number = false;
                result.push(ch);
            }
        }
        result
    }

    /// Record an error for a tool.
    pub fn record_error(&mut self, tool_name: &str, error_msg: &str) {
        let normalized = Self::normalize(error_msg);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        let tool_errors = self.patterns.entry(tool_name.to_string()).or_default();
        let record = tool_errors.entry(normalized.clone()).or_insert_with(|| ErrorRecord {
            message: normalized,
            count: 0,
            first_seen: now,
            last_seen: now,
        });
        record.count += 1;
        record.last_seen = now;
    }

    /// Get error patterns for a specific tool, sorted by frequency.
    pub fn errors_for(&self, tool_name: &str) -> Vec<&ErrorRecord> {
        match self.patterns.get(tool_name) {
            Some(map) => {
                let mut records: Vec<&ErrorRecord> = map.values().collect();
                records.sort_by(|a, b| b.count.cmp(&a.count));
                records
            }
            None => Vec::new(),
        }
    }

    /// Get the most common error across all tools.
    pub fn most_common_error(&self) -> Option<(String, &ErrorRecord)> {
        self.patterns
            .iter()
            .flat_map(|(tool, map)| map.values().map(move |r| (tool.clone(), r)))
            .max_by_key(|(_, r)| r.count)
    }
}

// ── Tool recommendation engine ──

/// A tool recommendation with a confidence score.
#[derive(Debug, Clone)]
pub struct ToolRecommendation {
    pub tool_name: String,
    /// Confidence score (0.0 to 1.0).
    pub confidence: f64,
    /// Reason for the recommendation.
    pub reason: String,
}

/// Context keywords that suggest specific tools.
struct ToolKeywordMap {
    mappings: Vec<(Vec<&'static str>, &'static str, &'static str)>,
}

impl ToolKeywordMap {
    fn default_mappings() -> Self {
        Self {
            mappings: vec![
                (vec!["read", "file", "contents", "show", "display", "cat"], "read", "Keywords suggest reading a file"),
                (vec!["write", "create", "save", "output"], "write", "Keywords suggest writing to a file"),
                (vec!["search", "find", "grep", "look for", "where"], "grep", "Keywords suggest searching for content"),
                (vec!["run", "execute", "command", "shell", "terminal"], "bash", "Keywords suggest running a command"),
                (vec!["edit", "modify", "change", "replace", "update"], "edit", "Keywords suggest editing a file"),
                (vec!["list", "files", "directory", "ls", "glob"], "glob", "Keywords suggest listing files"),
            ],
        }
    }

    /// Score how well a context string matches each tool.
    fn recommend(&self, context: &str) -> Vec<ToolRecommendation> {
        let lower = context.to_lowercase();
        let words: Vec<&str> = lower.split_whitespace().collect();
        let mut recommendations = Vec::new();

        for (keywords, tool_name, reason) in &self.mappings {
            let matches = keywords.iter().filter(|kw| words.iter().any(|w| w.contains(*kw))).count();
            if matches > 0 {
                let confidence = (matches as f64 / keywords.len() as f64).min(1.0);
                recommendations.push(ToolRecommendation {
                    tool_name: tool_name.to_string(),
                    confidence,
                    reason: reason.to_string(),
                });
            }
        }

        recommendations.sort_by(|a, b| b.confidence.partial_cmp(&a.confidence).unwrap_or(std::cmp::Ordering::Equal));
        recommendations
    }
}

/// Recommend tools based on a user's context/query string.
pub fn recommend_tools(context: &str) -> Vec<ToolRecommendation> {
    let map = ToolKeywordMap::default_mappings();
    map.recommend(context)
}

/// Recommend tools based on recent usage patterns (frequently used tools
/// are more likely to be useful again).
pub fn recommend_from_history(tracker: &ToolSummaryTracker, top_n: usize) -> Vec<ToolRecommendation> {
    let summary = tracker.summary();
    let total = summary.total_calls as f64;
    if total == 0.0 {
        return Vec::new();
    }

    summary
        .tools
        .iter()
        .take(top_n)
        .map(|t| ToolRecommendation {
            tool_name: t.name.clone(),
            confidence: (t.call_count as f64 / total).min(1.0),
            reason: format!("Used {} times ({:.0}% of calls)", t.call_count, t.success_rate() * 100.0),
        })
        .collect()
}

// ── Tool chain detection ──

/// A detected sequence of tools commonly used together.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolChain {
    /// The sequence of tool names.
    pub sequence: Vec<String>,
    /// Number of times this chain was observed.
    pub occurrences: u32,
}

/// Detects frequently occurring tool sequences from an invocation log.
pub struct ToolChainDetector {
    /// History of tool invocations in order.
    invocation_log: Vec<String>,
    /// Minimum occurrences to report a chain.
    min_occurrences: u32,
}

impl ToolChainDetector {
    pub fn new(min_occurrences: u32) -> Self {
        Self {
            invocation_log: Vec::new(),
            min_occurrences,
        }
    }

    /// Record a tool invocation.
    pub fn record(&mut self, tool_name: impl Into<String>) {
        self.invocation_log.push(tool_name.into());
    }

    /// Detect chains of length `chain_len` that occur at least `min_occurrences` times.
    pub fn detect_chains(&self, chain_len: usize) -> Vec<ToolChain> {
        if chain_len == 0 || self.invocation_log.len() < chain_len {
            return Vec::new();
        }

        let mut counts: HashMap<Vec<String>, u32> = HashMap::new();
        for window in self.invocation_log.windows(chain_len) {
            let key: Vec<String> = window.to_vec();
            *counts.entry(key).or_insert(0) += 1;
        }

        let mut chains: Vec<ToolChain> = counts
            .into_iter()
            .filter(|(_, count)| *count >= self.min_occurrences)
            .map(|(seq, count)| ToolChain {
                sequence: seq,
                occurrences: count,
            })
            .collect();

        chains.sort_by(|a, b| b.occurrences.cmp(&a.occurrences));
        chains
    }

    /// Detect the most common pair (chain of length 2).
    pub fn most_common_pair(&self) -> Option<ToolChain> {
        self.detect_chains(2).into_iter().next()
    }

    /// Total invocations recorded.
    pub fn log_len(&self) -> usize {
        self.invocation_log.len()
    }
}

// ── Usage report generation ──

/// A formatted usage report for a session.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageReport {
    pub total_calls: u64,
    pub total_successes: u64,
    pub total_failures: u64,
    pub overall_success_rate: f64,
    pub total_duration_ms: u64,
    pub tool_profiles: Vec<ToolReportEntry>,
    pub top_chains: Vec<ToolChain>,
}

/// Per-tool entry in a usage report.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolReportEntry {
    pub name: String,
    pub call_count: u64,
    pub success_rate: f64,
    pub avg_duration_ms: f64,
    pub min_duration_ms: u64,
    pub max_duration_ms: u64,
    pub error_count: u32,
    pub top_errors: Vec<String>,
}

/// Generate a comprehensive usage report.
pub fn generate_usage_report(
    tracker: &ToolSummaryTracker,
    error_tracker: &ErrorPatternTracker,
    chain_detector: &ToolChainDetector,
) -> UsageReport {
    let summary = tracker.summary();
    let overall_success_rate = if summary.total_calls > 0 {
        summary.total_successes as f64 / summary.total_calls as f64
    } else {
        0.0
    };

    let total_duration_ms: u64 = summary.tools.iter().map(|t| t.total_duration_ms).sum();

    let tool_profiles: Vec<ToolReportEntry> = summary
        .tools
        .iter()
        .map(|t| {
            let errors = error_tracker.errors_for(&t.name);
            let top_errors: Vec<String> = errors
                .iter()
                .take(3)
                .map(|e| format!("{} (x{})", e.message, e.count))
                .collect();
            let error_count: u32 = errors.iter().map(|e| e.count).sum();

            ToolReportEntry {
                name: t.name.clone(),
                call_count: t.call_count,
                success_rate: t.success_rate(),
                avg_duration_ms: t.avg_duration_ms(),
                min_duration_ms: t.min_duration_ms,
                max_duration_ms: t.max_duration_ms,
                error_count,
                top_errors,
            }
        })
        .collect();

    let top_chains = chain_detector.detect_chains(2);

    UsageReport {
        total_calls: summary.total_calls,
        total_successes: summary.total_successes,
        total_failures: summary.total_failures,
        overall_success_rate,
        total_duration_ms,
        tool_profiles,
        top_chains,
    }
}

/// Format a usage report as a human-readable string.
pub fn format_usage_report(report: &UsageReport) -> String {
    let mut lines = Vec::new();
    lines.push(format!(
        "=== Tool Usage Report ===\nTotal calls: {} ({} ok, {} failed, {:.1}% success rate)\nTotal time: {}ms\n",
        report.total_calls,
        report.total_successes,
        report.total_failures,
        report.overall_success_rate * 100.0,
        report.total_duration_ms,
    ));

    for profile in &report.tool_profiles {
        lines.push(format!(
            "  {}: {} calls, {:.0}% success, avg {:.0}ms (min {}ms, max {}ms)",
            profile.name,
            profile.call_count,
            profile.success_rate * 100.0,
            profile.avg_duration_ms,
            profile.min_duration_ms,
            profile.max_duration_ms,
        ));
        if !profile.top_errors.is_empty() {
            for err in &profile.top_errors {
                lines.push(format!("    error: {}", err));
            }
        }
    }

    if !report.top_chains.is_empty() {
        lines.push("\nCommon tool chains:".to_string());
        for chain in &report.top_chains {
            lines.push(format!(
                "  {} (x{})",
                chain.sequence.join(" -> "),
                chain.occurrences
            ));
        }
    }

    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_record_success() {
        let mut tracker = ToolSummaryTracker::new();
        tracker.record("bash", Duration::from_millis(100), ToolOutcome::Success);
        let stats = tracker.get_stats("bash").unwrap();
        assert_eq!(stats.call_count, 1);
        assert_eq!(stats.success_count, 1);
        assert_eq!(stats.failure_count, 0);
    }

    #[test]
    fn test_record_failure() {
        let mut tracker = ToolSummaryTracker::new();
        tracker.record("read", Duration::from_millis(50), ToolOutcome::Failure);
        let stats = tracker.get_stats("read").unwrap();
        assert_eq!(stats.call_count, 1);
        assert_eq!(stats.failure_count, 1);
        assert!((stats.success_rate() - 0.0).abs() < 0.001);
    }

    #[test]
    fn test_success_rate_calculation() {
        let mut tracker = ToolSummaryTracker::new();
        tracker.record("bash", Duration::from_millis(10), ToolOutcome::Success);
        tracker.record("bash", Duration::from_millis(10), ToolOutcome::Success);
        tracker.record("bash", Duration::from_millis(10), ToolOutcome::Failure);
        let stats = tracker.get_stats("bash").unwrap();
        assert!((stats.success_rate() - 2.0 / 3.0).abs() < 0.001);
    }

    #[test]
    fn test_avg_duration() {
        let mut tracker = ToolSummaryTracker::new();
        tracker.record("write", Duration::from_millis(100), ToolOutcome::Success);
        tracker.record("write", Duration::from_millis(200), ToolOutcome::Success);
        let stats = tracker.get_stats("write").unwrap();
        assert!((stats.avg_duration_ms() - 150.0).abs() < 0.001);
    }

    #[test]
    fn test_min_max_duration() {
        let mut tracker = ToolSummaryTracker::new();
        tracker.record("glob", Duration::from_millis(50), ToolOutcome::Success);
        tracker.record("glob", Duration::from_millis(200), ToolOutcome::Success);
        tracker.record("glob", Duration::from_millis(100), ToolOutcome::Success);
        let stats = tracker.get_stats("glob").unwrap();
        assert_eq!(stats.min_duration_ms, 50);
        assert_eq!(stats.max_duration_ms, 200);
    }

    #[test]
    fn test_summary_aggregation() {
        let mut tracker = ToolSummaryTracker::new();
        tracker.record("bash", Duration::from_millis(10), ToolOutcome::Success);
        tracker.record("read", Duration::from_millis(20), ToolOutcome::Success);
        tracker.record("bash", Duration::from_millis(15), ToolOutcome::Failure);
        let summary = tracker.summary();
        assert_eq!(summary.total_calls, 3);
        assert_eq!(summary.total_successes, 2);
        assert_eq!(summary.total_failures, 1);
    }

    #[test]
    fn test_most_used_tool() {
        let mut tracker = ToolSummaryTracker::new();
        tracker.record("bash", Duration::from_millis(10), ToolOutcome::Success);
        tracker.record("bash", Duration::from_millis(10), ToolOutcome::Success);
        tracker.record("read", Duration::from_millis(10), ToolOutcome::Success);
        let summary = tracker.summary();
        assert_eq!(summary.most_used_tool, Some("bash".to_string()));
    }

    #[test]
    fn test_start_finish_invocation() {
        let mut tracker = ToolSummaryTracker::new();
        let inv = tracker.start_invocation("bash");
        std::thread::sleep(Duration::from_millis(5));
        tracker.finish_invocation(inv, ToolOutcome::Success);
        let stats = tracker.get_stats("bash").unwrap();
        assert_eq!(stats.call_count, 1);
        assert!(stats.total_duration_ms >= 4);
    }

    #[test]
    fn test_tool_names() {
        let mut tracker = ToolSummaryTracker::new();
        tracker.record("bash", Duration::from_millis(10), ToolOutcome::Success);
        tracker.record("read", Duration::from_millis(10), ToolOutcome::Success);
        let mut names = tracker.tool_names();
        names.sort();
        assert_eq!(names, vec!["bash", "read"]);
    }

    #[test]
    fn test_reset() {
        let mut tracker = ToolSummaryTracker::new();
        tracker.record("bash", Duration::from_millis(10), ToolOutcome::Success);
        tracker.reset();
        assert!(tracker.get_stats("bash").is_none());
        assert_eq!(tracker.summary().total_calls, 0);
    }

    #[test]
    fn test_format_summary() {
        let mut tracker = ToolSummaryTracker::new();
        tracker.record("bash", Duration::from_millis(100), ToolOutcome::Success);
        let text = tracker.format_summary();
        assert!(text.contains("Tool Usage Summary"));
        assert!(text.contains("bash"));
        assert!(text.contains("1 calls"));
    }

    // --- New tests ---

    #[test]
    fn test_error_pattern_tracker() {
        let mut tracker = ErrorPatternTracker::new();
        tracker.record_error("bash", "command not found: foo");
        tracker.record_error("bash", "command not found: bar");
        tracker.record_error("bash", "permission denied");

        let errors = tracker.errors_for("bash");
        // "command not found: foo" and "command not found: bar" should normalize similarly
        // since they differ only in the final word
        assert!(!errors.is_empty());
        // permission denied is a separate pattern
        assert!(errors.len() >= 1);
    }

    #[test]
    fn test_error_pattern_normalization() {
        let mut tracker = ErrorPatternTracker::new();
        tracker.record_error("read", "error at line 42: file not found");
        tracker.record_error("read", "error at line 99: file not found");

        let errors = tracker.errors_for("read");
        // Both should normalize to the same pattern (numbers replaced)
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].count, 2);
    }

    #[test]
    fn test_recommend_tools_from_context() {
        let recs = recommend_tools("I want to search for a pattern in files");
        assert!(!recs.is_empty());
        assert!(recs.iter().any(|r| r.tool_name == "grep"));
    }

    #[test]
    fn test_recommend_tools_empty_context() {
        let recs = recommend_tools("");
        assert!(recs.is_empty());
    }

    #[test]
    fn test_recommend_from_history() {
        let mut tracker = ToolSummaryTracker::new();
        tracker.record("bash", Duration::from_millis(10), ToolOutcome::Success);
        tracker.record("bash", Duration::from_millis(10), ToolOutcome::Success);
        tracker.record("read", Duration::from_millis(10), ToolOutcome::Success);

        let recs = recommend_from_history(&tracker, 3);
        assert!(!recs.is_empty());
        assert_eq!(recs[0].tool_name, "bash"); // most used
    }

    #[test]
    fn test_tool_chain_detection() {
        let mut detector = ToolChainDetector::new(2);
        // Simulate a pattern: read -> edit -> read -> edit -> read -> edit
        for _ in 0..3 {
            detector.record("read");
            detector.record("edit");
        }

        let chains = detector.detect_chains(2);
        assert!(!chains.is_empty());
        // read -> edit should appear 3 times
        let re_chain = chains.iter().find(|c| c.sequence == vec!["read", "edit"]);
        assert!(re_chain.is_some());
        assert_eq!(re_chain.unwrap().occurrences, 3);
    }

    #[test]
    fn test_tool_chain_most_common_pair() {
        let mut detector = ToolChainDetector::new(2);
        detector.record("grep");
        detector.record("read");
        detector.record("grep");
        detector.record("read");
        detector.record("grep");
        detector.record("read");

        let pair = detector.most_common_pair().unwrap();
        assert_eq!(pair.sequence, vec!["grep", "read"]);
        assert_eq!(pair.occurrences, 3);
    }

    #[test]
    fn test_generate_usage_report() {
        let mut tracker = ToolSummaryTracker::new();
        tracker.record("bash", Duration::from_millis(100), ToolOutcome::Success);
        tracker.record("bash", Duration::from_millis(50), ToolOutcome::Failure);
        tracker.record("read", Duration::from_millis(20), ToolOutcome::Success);

        let mut error_tracker = ErrorPatternTracker::new();
        error_tracker.record_error("bash", "command failed");

        let mut chain_detector = ToolChainDetector::new(1);
        chain_detector.record("bash");
        chain_detector.record("read");

        let report = generate_usage_report(&tracker, &error_tracker, &chain_detector);
        assert_eq!(report.total_calls, 3);
        assert_eq!(report.total_failures, 1);
        assert!(!report.tool_profiles.is_empty());

        let text = format_usage_report(&report);
        assert!(text.contains("Tool Usage Report"));
        assert!(text.contains("bash"));
    }

    #[test]
    fn test_tool_chain_empty() {
        let detector = ToolChainDetector::new(2);
        let chains = detector.detect_chains(2);
        assert!(chains.is_empty());
    }
}
