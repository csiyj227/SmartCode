//! Global application state.
//!
//! All session-level state is centralized in [`AppState`].

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;

/// Global application state.
///
/// All session-level state is centralized in this struct.
/// Access via [`Store<AppState>`](super::store::Store) for thread-safe operations.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppState {
    /// Current model name.
    pub model: String,
    /// Current LLM provider.
    pub provider: String,
    /// Permission mode.
    pub permission_mode: String,
    /// Total cost (USD).
    pub total_cost_usd: f64,
    /// Per-model token usage.
    pub model_usage: HashMap<String, ModelUsage>,
    /// Session ID.
    pub session_id: String,
    /// Current working directory.
    pub cwd: String,
    /// Whether thinking mode is enabled.
    pub thinking_enabled: bool,
    /// Whether fast mode is enabled.
    pub fast_mode: bool,
    /// Whether plan mode is active.
    pub plan_mode: bool,
    /// Maximum budget (USD).
    pub max_budget_usd: Option<f64>,
    /// Active MCP connection count.
    pub mcp_connection_count: usize,
    /// Active agent count.
    pub active_agent_count: usize,
    /// Active tool execution count.
    pub active_tool_count: usize,
    /// Git branch name.
    pub git_branch: Option<String>,
    /// Whether inside a Git repository.
    pub is_git_repo: bool,
    /// Cumulative message count.
    pub message_count: usize,
    /// Cumulative tool call count.
    pub tool_call_count: usize,
    /// Consecutive permission denials.
    pub consecutive_denials: usize,
    /// Total permission denials.
    pub total_denials: usize,

    // ── Extended fields ──

    /// Conversation ID (distinct from session_id).
    pub conversation_id: String,
    /// Session start time (unix timestamp ms).
    pub session_start_ms: u64,
    /// MCP server names currently connected.
    pub mcp_servers: Vec<String>,
    /// Active plugin names.
    pub plugins: Vec<String>,
    /// Currently running task IDs.
    pub tasks: Vec<String>,
    /// Recently accessed file paths.
    pub file_history: Vec<String>,
    /// Maximum file history size.
    #[serde(default = "default_max_file_history")]
    pub max_file_history: usize,
    /// Context window maximum tokens.
    pub context_window_tokens: u64,
    /// Tokens currently used in context.
    pub context_tokens_used: u64,
    /// Cost at last compaction (for cost_since_compact).
    pub cost_at_last_compact: f64,
    /// Auto-approved permission count.
    pub auto_approved_count: usize,
}

fn default_max_file_history() -> usize { 100 }

/// Per-model usage statistics.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ModelUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_creation_tokens: u64,
    pub cost_usd: f64,
    pub request_count: u64,
}

impl AppState {
    /// Create new application state.
    pub fn new(model: String, provider: String, cwd: String) -> Self {
        Self {
            model,
            provider,
            cwd,
            permission_mode: String::from("Default"),
            total_cost_usd: 0.0,
            model_usage: HashMap::new(),
            session_id: uuid_v4(),
            thinking_enabled: false,
            fast_mode: false,
            plan_mode: false,
            max_budget_usd: None,
            mcp_connection_count: 0,
            active_agent_count: 0,
            active_tool_count: 0,
            git_branch: None,
            is_git_repo: false,
            message_count: 0,
            tool_call_count: 0,
            consecutive_denials: 0,
            total_denials: 0,
            conversation_id: uuid_v4(),
            session_start_ms: current_time_ms(),
            mcp_servers: Vec::new(),
            plugins: Vec::new(),
            tasks: Vec::new(),
            file_history: Vec::new(),
            max_file_history: 100,
            context_window_tokens: 200_000,
            context_tokens_used: 0,
            cost_at_last_compact: 0.0,
            auto_approved_count: 0,
        }
    }

    /// Reset session state, preserving configuration.
    pub fn reset_session(&mut self) {
        self.total_cost_usd = 0.0;
        self.model_usage.clear();
        self.session_id = uuid_v4();
        self.conversation_id = uuid_v4();
        self.session_start_ms = current_time_ms();
        self.message_count = 0;
        self.tool_call_count = 0;
        self.consecutive_denials = 0;
        self.total_denials = 0;
        self.active_agent_count = 0;
        self.active_tool_count = 0;
        self.tasks.clear();
        self.file_history.clear();
        self.context_tokens_used = 0;
        self.cost_at_last_compact = 0.0;
        self.auto_approved_count = 0;
    }

    /// Record a model usage update.
    pub fn record_usage(
        &mut self,
        model: &str,
        input_tokens: u64,
        output_tokens: u64,
        cost_usd: f64,
    ) {
        let usage = self.model_usage.entry(model.to_string()).or_default();
        usage.input_tokens += input_tokens;
        usage.output_tokens += output_tokens;
        usage.cost_usd += cost_usd;
        usage.request_count += 1;
        self.total_cost_usd += cost_usd;
    }

    /// Record a file access in the history.
    pub fn record_file_access(&mut self, path: &str) {
        // Remove if already present (move to end).
        self.file_history.retain(|p| p != path);
        self.file_history.push(path.to_string());
        while self.file_history.len() > self.max_file_history {
            self.file_history.remove(0);
        }
    }

    /// Add a task.
    pub fn add_task(&mut self, task_id: &str) {
        if !self.tasks.contains(&task_id.to_string()) {
            self.tasks.push(task_id.to_string());
        }
    }

    /// Remove a completed task.
    pub fn remove_task(&mut self, task_id: &str) {
        self.tasks.retain(|t| t != task_id);
    }

    /// Add an MCP server.
    pub fn add_mcp_server(&mut self, name: &str) {
        if !self.mcp_servers.contains(&name.to_string()) {
            self.mcp_servers.push(name.to_string());
            self.mcp_connection_count = self.mcp_servers.len();
        }
    }

    /// Remove an MCP server.
    pub fn remove_mcp_server(&mut self, name: &str) {
        self.mcp_servers.retain(|s| s != name);
        self.mcp_connection_count = self.mcp_servers.len();
    }

    /// Mark compaction point (for cost_since_compact).
    pub fn mark_compact(&mut self) {
        self.cost_at_last_compact = self.total_cost_usd;
    }

    /// Get budget remaining, or None if no budget set.
    pub fn budget_remaining(&self) -> Option<f64> {
        self.max_budget_usd.map(|max| (max - self.total_cost_usd).max(0.0))
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new(String::new(), String::new(), String::new())
    }
}

// ── Session state tracking ──

/// Current processing state of a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionPhase {
    Idle,
    Processing,
    Streaming,
    Error,
}

impl std::fmt::Display for SessionPhase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Idle => write!(f, "idle"),
            Self::Processing => write!(f, "processing"),
            Self::Streaming => write!(f, "streaming"),
            Self::Error => write!(f, "error"),
        }
    }
}

// ── Conversation metadata ──

/// Metadata about the current conversation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationMetadata {
    pub conversation_id: String,
    pub started_at: u64,
    pub last_message_at: Option<u64>,
    pub title: Option<String>,
    pub tags: Vec<String>,
    pub user_turn_count: u32,
    pub assistant_turn_count: u32,
}

impl ConversationMetadata {
    pub fn new(conversation_id: String, started_at: u64) -> Self {
        Self {
            conversation_id, started_at,
            last_message_at: None, title: None, tags: Vec::new(),
            user_turn_count: 0, assistant_turn_count: 0,
        }
    }

    pub fn record_user_turn(&mut self, timestamp: u64) {
        self.user_turn_count += 1;
        self.last_message_at = Some(timestamp);
    }

    pub fn record_assistant_turn(&mut self, timestamp: u64) {
        self.assistant_turn_count += 1;
        self.last_message_at = Some(timestamp);
    }

    pub fn total_turns(&self) -> u32 {
        self.user_turn_count + self.assistant_turn_count
    }

    pub fn duration_secs(&self, now: u64) -> u64 {
        now.saturating_sub(self.started_at) / 1000
    }
}

// ── Tool execution history ──

/// A record of a single tool execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolExecutionRecord {
    pub tool_name: String,
    pub started_at: u64,
    pub duration_ms: u64,
    pub success: bool,
    pub error_message: Option<String>,
}

/// Tracks history of tool executions within a session.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolExecutionHistory {
    records: Vec<ToolExecutionRecord>,
    max_records: usize,
}

impl ToolExecutionHistory {
    pub fn new(max_records: usize) -> Self {
        Self { records: Vec::new(), max_records }
    }

    pub fn record(
        &mut self,
        tool_name: impl Into<String>,
        started_at: u64,
        duration_ms: u64,
        success: bool,
        error_message: Option<String>,
    ) {
        if self.records.len() >= self.max_records {
            self.records.remove(0);
        }
        self.records.push(ToolExecutionRecord {
            tool_name: tool_name.into(), started_at, duration_ms, success, error_message,
        });
    }

    pub fn records(&self) -> &[ToolExecutionRecord] { &self.records }

    pub fn success_count(&self) -> usize {
        self.records.iter().filter(|r| r.success).count()
    }

    pub fn failure_count(&self) -> usize {
        self.records.iter().filter(|r| !r.success).count()
    }

    pub fn average_duration_ms(&self) -> f64 {
        if self.records.is_empty() { return 0.0; }
        let total: u64 = self.records.iter().map(|r| r.duration_ms).sum();
        total as f64 / self.records.len() as f64
    }

    pub fn most_used_tools(&self, top_n: usize) -> Vec<(String, usize)> {
        let mut counts: HashMap<String, usize> = HashMap::new();
        for r in &self.records {
            *counts.entry(r.tool_name.clone()).or_insert(0) += 1;
        }
        let mut sorted: Vec<(String, usize)> = counts.into_iter().collect();
        sorted.sort_by(|a, b| b.1.cmp(&a.1));
        sorted.truncate(top_n);
        sorted
    }

    pub fn recent(&self, count: usize) -> &[ToolExecutionRecord] {
        let start = self.records.len().saturating_sub(count);
        &self.records[start..]
    }

    pub fn clear(&mut self) { self.records.clear(); }

    /// Count of distinct tool names used.
    pub fn distinct_tool_count(&self) -> usize {
        let mut seen = std::collections::HashSet::new();
        for r in &self.records {
            seen.insert(&r.tool_name);
        }
        seen.len()
    }

    /// Success rate as a percentage (0-100).
    pub fn success_rate_pct(&self) -> f64 {
        let total = self.records.len();
        if total == 0 { return 100.0; }
        self.success_count() as f64 / total as f64 * 100.0
    }
}

// ── Notification queue ──

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum NotificationPriority {
    Low, Normal, High, Critical,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Notification {
    pub id: u64,
    pub priority: NotificationPriority,
    pub message: String,
    pub source: String,
    pub created_at: u64,
    pub read: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotificationQueue {
    notifications: Vec<Notification>,
    next_id: u64,
    max_size: usize,
}

impl NotificationQueue {
    pub fn new(max_size: usize) -> Self {
        Self { notifications: Vec::new(), next_id: 1, max_size }
    }

    pub fn push(
        &mut self,
        priority: NotificationPriority,
        message: impl Into<String>,
        source: impl Into<String>,
        timestamp: u64,
    ) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        if self.notifications.len() >= self.max_size {
            if let Some(pos) = self.notifications.iter().position(|n| n.read) {
                self.notifications.remove(pos);
            } else {
                self.notifications.remove(0);
            }
        }
        self.notifications.push(Notification {
            id, priority, message: message.into(), source: source.into(),
            created_at: timestamp, read: false,
        });
        id
    }

    pub fn mark_read(&mut self, id: u64) -> bool {
        if let Some(n) = self.notifications.iter_mut().find(|n| n.id == id) {
            n.read = true; true
        } else { false }
    }

    pub fn mark_all_read(&mut self) {
        for n in &mut self.notifications { n.read = true; }
    }

    pub fn unread_count(&self) -> usize {
        self.notifications.iter().filter(|n| !n.read).count()
    }

    pub fn unread(&self) -> Vec<&Notification> {
        self.notifications.iter().filter(|n| !n.read).collect()
    }

    pub fn all(&self) -> &[Notification] { &self.notifications }

    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.notifications.len();
        self.notifications.retain(|n| n.id != id);
        self.notifications.len() < before
    }

    pub fn clear(&mut self) { self.notifications.clear(); }
    pub fn len(&self) -> usize { self.notifications.len() }
    pub fn is_empty(&self) -> bool { self.notifications.is_empty() }
}

// ── State snapshot for diagnostics ──

/// A snapshot of the application state for diagnostic purposes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StateSnapshot {
    pub session_id: String,
    pub session_phase: String,
    pub model: String,
    pub provider: String,
    pub total_cost_usd: f64,
    pub message_count: usize,
    pub tool_call_count: usize,
    pub mcp_connection_count: usize,
    pub active_tool_count: usize,
    pub unread_notifications: usize,
    pub tool_success_rate: f64,
    pub snapshot_at: u64,
    pub context_tokens_used: u64,
    pub context_window_tokens: u64,
    pub mcp_servers: Vec<String>,
    pub active_tasks: usize,
    pub file_history_size: usize,
}

impl AppState {
    /// Take a diagnostic snapshot.
    pub fn snapshot(
        &self,
        phase: SessionPhase,
        unread_notifications: usize,
        tool_history: &ToolExecutionHistory,
        now: u64,
    ) -> StateSnapshot {
        let total_tools = tool_history.success_count() + tool_history.failure_count();
        let success_rate = if total_tools > 0 {
            tool_history.success_count() as f64 / total_tools as f64
        } else { 1.0 };

        StateSnapshot {
            session_id: self.session_id.clone(),
            session_phase: phase.to_string(),
            model: self.model.clone(),
            provider: self.provider.clone(),
            total_cost_usd: self.total_cost_usd,
            message_count: self.message_count,
            tool_call_count: self.tool_call_count,
            mcp_connection_count: self.mcp_connection_count,
            active_tool_count: self.active_tool_count,
            unread_notifications,
            tool_success_rate: success_rate,
            snapshot_at: now,
            context_tokens_used: self.context_tokens_used,
            context_window_tokens: self.context_window_tokens,
            mcp_servers: self.mcp_servers.clone(),
            active_tasks: self.tasks.len(),
            file_history_size: self.file_history.len(),
        }
    }
}

/// Compute a diff between two snapshots.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StateDiff {
    pub cost_delta: f64,
    pub message_delta: isize,
    pub tool_call_delta: isize,
    pub mcp_delta: isize,
    pub context_tokens_delta: i64,
    pub time_delta_ms: u64,
}

impl StateDiff {
    /// Compute the diff between two snapshots.
    pub fn between(before: &StateSnapshot, after: &StateSnapshot) -> Self {
        StateDiff {
            cost_delta: after.total_cost_usd - before.total_cost_usd,
            message_delta: after.message_count as isize - before.message_count as isize,
            tool_call_delta: after.tool_call_count as isize - before.tool_call_count as isize,
            mcp_delta: after.mcp_connection_count as isize - before.mcp_connection_count as isize,
            context_tokens_delta: after.context_tokens_used as i64 - before.context_tokens_used as i64,
            time_delta_ms: after.snapshot_at.saturating_sub(before.snapshot_at),
        }
    }
}

// ── Thread-safe state wrapper ──

/// Thread-safe state accessor wrapping AppState in Arc<RwLock<>>.
#[derive(Clone)]
pub struct SharedAppState {
    inner: Arc<RwLock<AppState>>,
}

impl SharedAppState {
    pub fn new(state: AppState) -> Self {
        Self { inner: Arc::new(RwLock::new(state)) }
    }

    pub async fn read(&self) -> tokio::sync::RwLockReadGuard<'_, AppState> {
        self.inner.read().await
    }

    pub async fn write(&self) -> tokio::sync::RwLockWriteGuard<'_, AppState> {
        self.inner.write().await
    }

    pub async fn get_clone(&self) -> AppState {
        self.inner.read().await.clone()
    }

    pub async fn update<F: FnOnce(&mut AppState)>(&self, f: F) {
        let mut guard = self.inner.write().await;
        f(&mut *guard);
    }

    /// Take a snapshot through the shared wrapper.
    pub async fn snapshot(
        &self,
        phase: SessionPhase,
        unread: usize,
        tool_history: &ToolExecutionHistory,
        now: u64,
    ) -> StateSnapshot {
        let guard = self.inner.read().await;
        guard.snapshot(phase, unread, tool_history, now)
    }
}

// ── State serialization helpers ──

impl AppState {
    /// Serialize state to JSON string.
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    /// Deserialize state from JSON string.
    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }
}

// ── Helpers ──

fn uuid_v4() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let nanos = now.as_nanos();
    let secs = now.as_secs();
    let pid = std::process::id();
    format!(
        "{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}",
        (nanos & 0xFFFF_FFFF) as u32,
        (secs & 0xFFFF) as u16,
        (pid & 0xFFF) as u16,
        (0x8000 | (nanos >> 32 & 0x3FFF)) as u16,
        (nanos >> 46 ^ secs as u128) & 0xFFFF_FFFF_FFFF,
    )
}

fn current_time_ms() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_app_state_new() {
        let state = AppState::new(
            "smartcode-opus-4".to_string(), "anthropic".to_string(), "/home/user/project".to_string(),
        );
        assert_eq!(state.model, "smartcode-opus-4");
        assert_eq!(state.provider, "anthropic");
        assert_eq!(state.cwd, "/home/user/project");
        assert_eq!(state.permission_mode, "Default");
        assert_eq!(state.total_cost_usd, 0.0);
        assert!(state.model_usage.is_empty());
        assert!(!state.session_id.is_empty());
        assert!(!state.thinking_enabled);
        assert!(!state.fast_mode);
        assert!(!state.plan_mode);
        assert!(state.max_budget_usd.is_none());
        assert_eq!(state.mcp_connection_count, 0);
        assert_eq!(state.active_agent_count, 0);
        assert_eq!(state.active_tool_count, 0);
        assert!(state.git_branch.is_none());
        assert!(!state.is_git_repo);
        assert_eq!(state.message_count, 0);
        assert_eq!(state.tool_call_count, 0);
        assert_eq!(state.consecutive_denials, 0);
        assert_eq!(state.total_denials, 0);
        assert!(!state.conversation_id.is_empty());
        assert!(state.session_start_ms > 0);
        assert!(state.mcp_servers.is_empty());
        assert!(state.plugins.is_empty());
        assert!(state.tasks.is_empty());
        assert!(state.file_history.is_empty());
        assert_eq!(state.context_window_tokens, 200_000);
        assert_eq!(state.context_tokens_used, 0);
    }

    #[test]
    fn test_app_state_default() {
        let state = AppState::default();
        assert!(state.model.is_empty());
        assert!(state.provider.is_empty());
        assert_eq!(state.permission_mode, "Default");
    }

    #[test]
    fn test_model_usage_default() {
        let usage = ModelUsage::default();
        assert_eq!(usage.input_tokens, 0);
        assert_eq!(usage.output_tokens, 0);
        assert_eq!(usage.cost_usd, 0.0);
    }

    #[test]
    fn test_reset_session() {
        let mut state = AppState::new("smartcode-opus-4".into(), "anthropic".into(), "/home".into());
        state.total_cost_usd = 1.5;
        state.message_count = 42;
        state.tool_call_count = 10;
        state.tasks.push("task1".into());
        state.file_history.push("/tmp/foo".into());
        state.context_tokens_used = 5000;
        state.auto_approved_count = 3;
        let old_session_id = state.session_id.clone();
        let old_conv_id = state.conversation_id.clone();

        state.reset_session();

        assert_eq!(state.model, "smartcode-opus-4");
        assert_eq!(state.total_cost_usd, 0.0);
        assert!(state.model_usage.is_empty());
        assert_eq!(state.message_count, 0);
        assert!(state.tasks.is_empty());
        assert!(state.file_history.is_empty());
        assert_eq!(state.context_tokens_used, 0);
        assert_eq!(state.auto_approved_count, 0);
        assert_ne!(state.session_id, old_session_id);
        assert_ne!(state.conversation_id, old_conv_id);
    }

    #[test]
    fn test_session_phase_display() {
        assert_eq!(SessionPhase::Idle.to_string(), "idle");
        assert_eq!(SessionPhase::Processing.to_string(), "processing");
        assert_eq!(SessionPhase::Streaming.to_string(), "streaming");
        assert_eq!(SessionPhase::Error.to_string(), "error");
    }

    #[test]
    fn test_conversation_metadata() {
        let mut meta = ConversationMetadata::new("conv-1".to_string(), 1000);
        assert_eq!(meta.total_turns(), 0);
        meta.record_user_turn(2000);
        meta.record_assistant_turn(3000);
        assert_eq!(meta.total_turns(), 2);
        assert_eq!(meta.duration_secs(5000), 4);
    }

    #[test]
    fn test_tool_execution_history() {
        let mut history = ToolExecutionHistory::new(100);
        history.record("read_file", 1000, 50, true, None);
        history.record("write_file", 2000, 100, true, None);
        history.record("bash", 3000, 200, false, Some("timeout".to_string()));
        assert_eq!(history.success_count(), 2);
        assert_eq!(history.failure_count(), 1);
        assert!((history.average_duration_ms() - (350.0 / 3.0)).abs() < 0.01);
        assert_eq!(history.distinct_tool_count(), 3);
        assert!((history.success_rate_pct() - 200.0 / 3.0).abs() < 0.01);
    }

    #[test]
    fn test_tool_execution_history_max_records() {
        let mut history = ToolExecutionHistory::new(3);
        history.record("t1", 1, 10, true, None);
        history.record("t2", 2, 10, true, None);
        history.record("t3", 3, 10, true, None);
        history.record("t4", 4, 10, true, None);
        assert_eq!(history.records().len(), 3);
        assert_eq!(history.records()[0].tool_name, "t2");
    }

    #[test]
    fn test_notification_queue() {
        let mut queue = NotificationQueue::new(100);
        assert!(queue.is_empty());
        let id1 = queue.push(NotificationPriority::Normal, "hello", "system", 1000);
        let id2 = queue.push(NotificationPriority::High, "warning", "mcp", 2000);
        assert_eq!(queue.len(), 2);
        assert_eq!(queue.unread_count(), 2);
        assert!(queue.mark_read(id1));
        assert_eq!(queue.unread_count(), 1);
        queue.mark_all_read();
        assert_eq!(queue.unread_count(), 0);
        assert!(queue.remove(id1));
        assert_eq!(queue.len(), 1);
        queue.clear();
        assert!(queue.is_empty());
    }

    #[test]
    fn test_notification_queue_overflow() {
        let mut queue = NotificationQueue::new(2);
        queue.push(NotificationPriority::Low, "a", "sys", 1);
        queue.push(NotificationPriority::Low, "b", "sys", 2);
        queue.mark_read(1);
        queue.push(NotificationPriority::Low, "c", "sys", 3);
        assert_eq!(queue.len(), 2);
        assert!(queue.all().iter().all(|n| n.message != "a"));
    }

    #[test]
    fn test_state_snapshot() {
        let state = AppState::new("smartcode-opus-4".into(), "anthropic".into(), "/tmp".into());
        let history = ToolExecutionHistory::new(100);
        let snapshot = state.snapshot(SessionPhase::Idle, 3, &history, 5000);
        assert_eq!(snapshot.session_phase, "idle");
        assert_eq!(snapshot.model, "smartcode-opus-4");
        assert_eq!(snapshot.unread_notifications, 3);
        assert_eq!(snapshot.snapshot_at, 5000);
        assert_eq!(snapshot.context_window_tokens, 200_000);
    }

    #[test]
    fn test_budget_remaining() {
        let mut state = AppState::new("m".into(), "p".into(), "/".into());
        assert!(state.budget_remaining().is_none());
        state.max_budget_usd = Some(10.0);
        state.total_cost_usd = 5.0;
        assert!((state.budget_remaining().unwrap() - 5.0).abs() < f64::EPSILON);
        state.total_cost_usd = 15.0;
        assert!((state.budget_remaining().unwrap() - 0.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_record_usage() {
        let mut state = AppState::new("m".into(), "p".into(), "/".into());
        state.record_usage("smartcode-opus-4", 100, 50, 0.01);
        state.record_usage("smartcode-opus-4", 200, 100, 0.02);
        assert!((state.total_cost_usd - 0.03).abs() < f64::EPSILON);
        let usage = state.model_usage.get("smartcode-opus-4").unwrap();
        assert_eq!(usage.input_tokens, 300);
        assert_eq!(usage.output_tokens, 150);
        assert_eq!(usage.request_count, 2);
    }

    #[test]
    fn test_notification_priority_ordering() {
        assert!(NotificationPriority::Low < NotificationPriority::Normal);
        assert!(NotificationPriority::Normal < NotificationPriority::High);
        assert!(NotificationPriority::High < NotificationPriority::Critical);
    }

    #[test]
    fn test_tool_execution_history_clear() {
        let mut history = ToolExecutionHistory::new(100);
        history.record("t1", 1, 10, true, None);
        history.clear();
        assert_eq!(history.records().len(), 0);
    }

    // ── New tests for expanded functionality ──

    #[test]
    fn test_record_file_access() {
        let mut state = AppState::new("m".into(), "p".into(), "/".into());
        state.record_file_access("/tmp/a.rs");
        state.record_file_access("/tmp/b.rs");
        state.record_file_access("/tmp/a.rs"); // move to end
        assert_eq!(state.file_history.len(), 2);
        assert_eq!(state.file_history[0], "/tmp/b.rs");
        assert_eq!(state.file_history[1], "/tmp/a.rs");
    }

    #[test]
    fn test_file_history_max_size() {
        let mut state = AppState::new("m".into(), "p".into(), "/".into());
        state.max_file_history = 3;
        for i in 0..5 {
            state.record_file_access(&format!("/tmp/{}.rs", i));
        }
        assert_eq!(state.file_history.len(), 3);
        assert_eq!(state.file_history[0], "/tmp/2.rs");
    }

    #[test]
    fn test_add_remove_task() {
        let mut state = AppState::new("m".into(), "p".into(), "/".into());
        state.add_task("task-1");
        state.add_task("task-2");
        state.add_task("task-1"); // no duplicate
        assert_eq!(state.tasks.len(), 2);
        state.remove_task("task-1");
        assert_eq!(state.tasks, vec!["task-2"]);
    }

    #[test]
    fn test_add_remove_mcp_server() {
        let mut state = AppState::new("m".into(), "p".into(), "/".into());
        state.add_mcp_server("server-a");
        state.add_mcp_server("server-b");
        state.add_mcp_server("server-a"); // no duplicate
        assert_eq!(state.mcp_servers.len(), 2);
        assert_eq!(state.mcp_connection_count, 2);
        state.remove_mcp_server("server-a");
        assert_eq!(state.mcp_servers, vec!["server-b"]);
        assert_eq!(state.mcp_connection_count, 1);
    }

    #[test]
    fn test_mark_compact() {
        let mut state = AppState::new("m".into(), "p".into(), "/".into());
        state.total_cost_usd = 5.0;
        state.mark_compact();
        assert!((state.cost_at_last_compact - 5.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_state_diff() {
        let mut state = AppState::new("m".into(), "p".into(), "/".into());
        let history = ToolExecutionHistory::new(100);
        let snap1 = state.snapshot(SessionPhase::Idle, 0, &history, 1000);

        state.total_cost_usd = 0.05;
        state.message_count = 10;
        state.tool_call_count = 5;
        state.context_tokens_used = 5000;
        let snap2 = state.snapshot(SessionPhase::Processing, 0, &history, 2000);

        let diff = StateDiff::between(&snap1, &snap2);
        assert!((diff.cost_delta - 0.05).abs() < f64::EPSILON);
        assert_eq!(diff.message_delta, 10);
        assert_eq!(diff.tool_call_delta, 5);
        assert_eq!(diff.context_tokens_delta, 5000);
        assert_eq!(diff.time_delta_ms, 1000);
    }

    #[test]
    fn test_state_serialization_roundtrip() {
        let state = AppState::new("smartcode-opus-4".into(), "anthropic".into(), "/tmp".into());
        let json = state.to_json().unwrap();
        let restored = AppState::from_json(&json).unwrap();
        assert_eq!(restored.model, "smartcode-opus-4");
        assert_eq!(restored.provider, "anthropic");
        assert_eq!(restored.session_id, state.session_id);
    }

    #[tokio::test]
    async fn test_shared_app_state() {
        let state = AppState::new("m".into(), "p".into(), "/".into());
        let shared = SharedAppState::new(state);
        {
            let guard = shared.read().await;
            assert_eq!(guard.model, "m");
        }
        shared.update(|s| s.message_count = 42).await;
        {
            let guard = shared.read().await;
            assert_eq!(guard.message_count, 42);
        }
    }

    #[tokio::test]
    async fn test_shared_app_state_get_clone() {
        let state = AppState::new("m".into(), "p".into(), "/".into());
        let shared = SharedAppState::new(state);
        let clone = shared.get_clone().await;
        assert_eq!(clone.model, "m");
    }

    #[tokio::test]
    async fn test_shared_app_state_snapshot() {
        let state = AppState::new("m".into(), "p".into(), "/".into());
        let shared = SharedAppState::new(state);
        let history = ToolExecutionHistory::new(100);
        let snap = shared.snapshot(SessionPhase::Idle, 0, &history, 1000).await;
        assert_eq!(snap.model, "m");
    }

    #[test]
    fn test_snapshot_extended_fields() {
        let mut state = AppState::new("m".into(), "p".into(), "/".into());
        state.add_mcp_server("s1");
        state.add_task("t1");
        state.record_file_access("/tmp/a.rs");
        state.context_tokens_used = 10000;
        let history = ToolExecutionHistory::new(100);
        let snap = state.snapshot(SessionPhase::Idle, 0, &history, 1000);
        assert_eq!(snap.mcp_servers, vec!["s1"]);
        assert_eq!(snap.active_tasks, 1);
        assert_eq!(snap.file_history_size, 1);
        assert_eq!(snap.context_tokens_used, 10000);
    }

    #[test]
    fn test_tool_execution_distinct_count() {
        let mut history = ToolExecutionHistory::new(100);
        history.record("bash", 1, 10, true, None);
        history.record("bash", 2, 10, true, None);
        history.record("read", 3, 10, true, None);
        assert_eq!(history.distinct_tool_count(), 2);
    }

    #[test]
    fn test_tool_execution_success_rate() {
        let mut history = ToolExecutionHistory::new(100);
        assert!((history.success_rate_pct() - 100.0).abs() < f64::EPSILON);
        history.record("t1", 1, 10, true, None);
        history.record("t2", 2, 10, false, None);
        assert!((history.success_rate_pct() - 50.0).abs() < f64::EPSILON);
    }
}
