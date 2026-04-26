//! Session persistence service
//!
//! Save and restore conversation sessions to disk as JSON.
//! Tracks messages, metadata, cost, and token usage so sessions
//! can be resumed after restart.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

/// Role in a conversation message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
    System,
    Tool,
}

/// A single message in a conversation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub content: String,
    /// Optional tool call ID (for tool messages).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// Timestamp as seconds since UNIX epoch.
    pub timestamp: u64,
}

impl Message {
    /// Create a user message.
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: Role::User,
            content: content.into(),
            tool_call_id: None,
            timestamp: current_epoch_secs(),
        }
    }

    /// Create an assistant message.
    pub fn assistant(content: impl Into<String>) -> Self {
        Self {
            role: Role::Assistant,
            content: content.into(),
            tool_call_id: None,
            timestamp: current_epoch_secs(),
        }
    }

    /// Create a system message.
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: Role::System,
            content: content.into(),
            tool_call_id: None,
            timestamp: current_epoch_secs(),
        }
    }

    /// Create a tool result message.
    pub fn tool_result(tool_call_id: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: Role::Tool,
            content: content.into(),
            tool_call_id: Some(tool_call_id.into()),
            timestamp: current_epoch_secs(),
        }
    }
}

/// Cost tracking state for a session.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CostState {
    pub total_cost_usd: f64,
    pub total_input_tokens: u64,
    pub total_output_tokens: u64,
    pub request_count: u64,
}

impl CostState {
    /// Record a single API request.
    pub fn record(&mut self, input_tokens: u64, output_tokens: u64, cost_usd: f64) {
        self.total_input_tokens += input_tokens;
        self.total_output_tokens += output_tokens;
        self.total_cost_usd += cost_usd;
        self.request_count += 1;
    }
}

/// Metadata about a persisted session.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionMetadata {
    pub session_id: String,
    pub model: String,
    pub created_at: u64,
    pub updated_at: u64,
    pub working_directory: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

/// A complete persisted session.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersistedSession {
    pub metadata: SessionMetadata,
    pub messages: Vec<Message>,
    pub cost: CostState,
    /// Schema version for forward compatibility.
    pub version: u32,
}

impl PersistedSession {
    /// Current schema version.
    const CURRENT_VERSION: u32 = 1;

    /// Create a new empty session.
    pub fn new(session_id: impl Into<String>, model: impl Into<String>) -> Self {
        let now = current_epoch_secs();
        Self {
            metadata: SessionMetadata {
                session_id: session_id.into(),
                model: model.into(),
                created_at: now,
                updated_at: now,
                working_directory: std::env::current_dir()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default(),
                tags: Vec::new(),
            },
            messages: Vec::new(),
            cost: CostState::default(),
            version: Self::CURRENT_VERSION,
        }
    }

    /// Add a message to the session.
    pub fn add_message(&mut self, message: Message) {
        self.metadata.updated_at = current_epoch_secs();
        self.messages.push(message);
    }

    /// Number of messages.
    pub fn message_count(&self) -> usize {
        self.messages.len()
    }

    /// Approximate total characters across all messages.
    pub fn total_chars(&self) -> usize {
        self.messages.iter().map(|m| m.content.len()).sum()
    }

    /// Serialize to JSON bytes.
    pub fn to_json(&self) -> anyhow::Result<Vec<u8>> {
        let json = serde_json::to_vec_pretty(self)?;
        Ok(json)
    }

    /// Deserialize from JSON bytes.
    pub fn from_json(data: &[u8]) -> anyhow::Result<Self> {
        let session: Self = serde_json::from_slice(data)?;
        Ok(session)
    }
}

/// Manages session files on disk.
pub struct SessionStore {
    /// Directory where session files are stored.
    base_dir: PathBuf,
}

impl SessionStore {
    /// Create a session store rooted at the given directory.
    pub fn new(base_dir: impl Into<PathBuf>) -> Self {
        Self {
            base_dir: base_dir.into(),
        }
    }

    /// Ensure the base directory exists.
    pub fn ensure_dir(&self) -> anyhow::Result<()> {
        std::fs::create_dir_all(&self.base_dir)?;
        Ok(())
    }

    /// Path for a session file.
    fn session_path(&self, session_id: &str) -> PathBuf {
        self.base_dir.join(format!("{}.json", session_id))
    }

    /// Save a session to disk.
    pub fn save(&self, session: &PersistedSession) -> anyhow::Result<PathBuf> {
        self.ensure_dir()?;
        let path = self.session_path(&session.metadata.session_id);
        let data = session.to_json()?;
        std::fs::write(&path, data)?;
        Ok(path)
    }

    /// Load a session from disk.
    pub fn load(&self, session_id: &str) -> anyhow::Result<PersistedSession> {
        let path = self.session_path(session_id);
        let data = std::fs::read(&path)?;
        PersistedSession::from_json(&data)
    }

    /// Check if a session file exists.
    pub fn exists(&self, session_id: &str) -> bool {
        self.session_path(session_id).exists()
    }

    /// List all session IDs in the store directory.
    pub fn list_sessions(&self) -> anyhow::Result<Vec<String>> {
        let mut sessions = Vec::new();
        if !self.base_dir.exists() {
            return Ok(sessions);
        }
        for entry in std::fs::read_dir(&self.base_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("json") {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    sessions.push(stem.to_string());
                }
            }
        }
        sessions.sort();
        Ok(sessions)
    }

    /// Delete a session file.
    pub fn delete(&self, session_id: &str) -> anyhow::Result<()> {
        let path = self.session_path(session_id);
        if path.exists() {
            std::fs::remove_file(&path)?;
        }
        Ok(())
    }

    /// Delete sessions older than the given age.
    pub fn cleanup_older_than(&self, max_age: std::time::Duration) -> anyhow::Result<u32> {
        let mut deleted = 0u32;
        if !self.base_dir.exists() {
            return Ok(0);
        }
        for entry in std::fs::read_dir(&self.base_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            if let Ok(meta) = std::fs::metadata(&path) {
                if let Ok(modified) = meta.modified() {
                    if let Ok(age) = SystemTime::now().duration_since(modified) {
                        if age > max_age {
                            std::fs::remove_file(&path)?;
                            deleted += 1;
                        }
                    }
                }
            }
        }
        Ok(deleted)
    }

    /// Base directory path.
    pub fn base_dir(&self) -> &Path {
        &self.base_dir
    }
}

/// An entry in the append-only log for incremental saves.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
    /// Sequential entry number (1-based).
    pub seq: u64,
    /// Type of entry.
    pub kind: LogEntryKind,
    /// Timestamp as seconds since UNIX epoch.
    pub timestamp: u64,
}

/// The kind of append-only log entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum LogEntryKind {
    /// A new message was added.
    MessageAdded { message: Message },
    /// Cost was updated.
    CostUpdate { input_tokens: u64, output_tokens: u64, cost_usd: f64 },
    /// Metadata field changed.
    MetadataUpdate { key: String, value: String },
}

/// Manages an append-only log file alongside the main session JSON.
pub struct SessionLog {
    log_path: PathBuf,
    next_seq: u64,
}

impl SessionLog {
    /// Create a new log writer for the given session.
    pub fn new(log_path: impl Into<PathBuf>) -> Self {
        Self {
            log_path: log_path.into(),
            next_seq: 1,
        }
    }

    /// Open an existing log, counting existing entries to set the sequence counter.
    pub fn open(log_path: impl Into<PathBuf>) -> anyhow::Result<Self> {
        let log_path = log_path.into();
        let mut next_seq = 1u64;
        if log_path.exists() {
            let content = std::fs::read_to_string(&log_path)?;
            for line in content.lines() {
                if !line.trim().is_empty() {
                    if let Ok(entry) = serde_json::from_str::<LogEntry>(line) {
                        if entry.seq >= next_seq {
                            next_seq = entry.seq + 1;
                        }
                    }
                }
            }
        }
        Ok(Self { log_path, next_seq })
    }

    /// Append an entry to the log file.
    pub fn append(&mut self, kind: LogEntryKind) -> anyhow::Result<u64> {
        use std::io::Write;
        let entry = LogEntry {
            seq: self.next_seq,
            kind,
            timestamp: current_epoch_secs(),
        };
        let mut line = serde_json::to_string(&entry)?;
        line.push('\n');

        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.log_path)?;
        file.write_all(line.as_bytes())?;

        let seq = self.next_seq;
        self.next_seq += 1;
        Ok(seq)
    }

    /// Read all log entries from disk.
    pub fn read_entries(&self) -> anyhow::Result<Vec<LogEntry>> {
        if !self.log_path.exists() {
            return Ok(Vec::new());
        }
        let content = std::fs::read_to_string(&self.log_path)?;
        let mut entries = Vec::new();
        for line in content.lines() {
            if !line.trim().is_empty() {
                let entry: LogEntry = serde_json::from_str(line)?;
                entries.push(entry);
            }
        }
        entries.sort_by_key(|e| e.seq);
        Ok(entries)
    }

    /// Replay log entries onto a session, applying each change incrementally.
    pub fn replay_into(&self, session: &mut PersistedSession) -> anyhow::Result<u64> {
        let entries = self.read_entries()?;
        let count = entries.len() as u64;
        for entry in entries {
            match entry.kind {
                LogEntryKind::MessageAdded { message } => {
                    session.messages.push(message);
                }
                LogEntryKind::CostUpdate { input_tokens, output_tokens, cost_usd } => {
                    session.cost.record(input_tokens, output_tokens, cost_usd);
                }
                LogEntryKind::MetadataUpdate { key, value } => {
                    match key.as_str() {
                        "model" => session.metadata.model = value,
                        "working_directory" => session.metadata.working_directory = value,
                        _ => {
                            if !session.metadata.tags.contains(&value) {
                                session.metadata.tags.push(value);
                            }
                        }
                    }
                }
            }
            session.metadata.updated_at = entry.timestamp;
        }
        Ok(count)
    }

    /// Current sequence number (next entry to be written).
    pub fn next_seq(&self) -> u64 {
        self.next_seq
    }

    /// Path to the log file.
    pub fn log_path(&self) -> &Path {
        &self.log_path
    }
}

/// Extended metadata for session listing.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionListEntry {
    pub session_id: String,
    pub model: String,
    pub created_at: u64,
    pub updated_at: u64,
    pub message_count: usize,
    pub total_cost_usd: f64,
    pub total_tokens: u64,
    pub working_directory: String,
    pub tags: Vec<String>,
    /// Size of the session file in bytes.
    pub file_size_bytes: u64,
}

/// Validation result when resuming a session.
#[derive(Debug, Clone)]
pub struct SessionValidation {
    pub is_valid: bool,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
}

impl SessionValidation {
    fn valid() -> Self {
        Self { is_valid: true, warnings: Vec::new(), errors: Vec::new() }
    }

    fn with_error(mut self, msg: impl Into<String>) -> Self {
        self.is_valid = false;
        self.errors.push(msg.into());
        self
    }

    fn with_warning(mut self, msg: impl Into<String>) -> Self {
        self.warnings.push(msg.into());
        self
    }
}

/// Storage quota configuration.
#[derive(Debug, Clone)]
pub struct StorageQuota {
    /// Maximum total bytes for all sessions.
    pub max_total_bytes: u64,
    /// Maximum number of sessions.
    pub max_session_count: usize,
    /// Maximum size of a single session file in bytes.
    pub max_single_session_bytes: u64,
}

impl Default for StorageQuota {
    fn default() -> Self {
        Self {
            max_total_bytes: 500 * 1024 * 1024, // 500 MB
            max_session_count: 1000,
            max_single_session_bytes: 50 * 1024 * 1024, // 50 MB
        }
    }
}

/// Result of a quota check.
#[derive(Debug, Clone)]
pub struct QuotaStatus {
    pub total_bytes_used: u64,
    pub session_count: usize,
    pub within_limits: bool,
    pub violations: Vec<String>,
}

impl SessionStore {
    /// List sessions with full metadata (for display/selection).
    pub fn list_sessions_with_metadata(&self) -> anyhow::Result<Vec<SessionListEntry>> {
        let mut entries = Vec::new();
        if !self.base_dir.exists() {
            return Ok(entries);
        }
        for dir_entry in std::fs::read_dir(&self.base_dir)? {
            let dir_entry = dir_entry?;
            let path = dir_entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            // Skip log files
            if path.to_string_lossy().ends_with(".log.json") {
                continue;
            }
            let file_size_bytes = std::fs::metadata(&path)
                .map(|m| m.len())
                .unwrap_or(0);
            match std::fs::read(&path).and_then(|data| {
                serde_json::from_slice::<PersistedSession>(&data)
                    .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
            }) {
                Ok(session) => {
                    entries.push(SessionListEntry {
                        session_id: session.metadata.session_id,
                        model: session.metadata.model,
                        created_at: session.metadata.created_at,
                        updated_at: session.metadata.updated_at,
                        message_count: session.messages.len(),
                        total_cost_usd: session.cost.total_cost_usd,
                        total_tokens: session.cost.total_input_tokens + session.cost.total_output_tokens,
                        working_directory: session.metadata.working_directory,
                        tags: session.metadata.tags,
                        file_size_bytes,
                    });
                }
                Err(_) => continue,
            }
        }
        entries.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        Ok(entries)
    }

    /// Validate a session for resumability.
    pub fn validate_for_resume(&self, session_id: &str) -> anyhow::Result<SessionValidation> {
        let path = self.session_path(session_id);
        if !path.exists() {
            return Ok(SessionValidation::valid().with_error(format!(
                "Session file not found: {}",
                path.display()
            )));
        }

        let data = std::fs::read(&path)?;
        let session = match PersistedSession::from_json(&data) {
            Ok(s) => s,
            Err(e) => {
                return Ok(SessionValidation::valid().with_error(format!(
                    "Failed to parse session: {}",
                    e
                )));
            }
        };

        let mut validation = SessionValidation::valid();

        // Check version compatibility
        if session.version > PersistedSession::CURRENT_VERSION {
            validation = validation.with_warning(format!(
                "Session version {} is newer than current {}; some features may not work",
                session.version,
                PersistedSession::CURRENT_VERSION
            ));
        }

        // Check for empty sessions
        if session.messages.is_empty() {
            validation = validation.with_warning("Session has no messages".to_string());
        }

        // Check for very old sessions (older than 30 days)
        let now = current_epoch_secs();
        if now.saturating_sub(session.metadata.updated_at) > 30 * 24 * 3600 {
            validation = validation.with_warning("Session is older than 30 days".to_string());
        }

        // Check working directory still exists
        if !session.metadata.working_directory.is_empty() {
            let wd = Path::new(&session.metadata.working_directory);
            if !wd.exists() {
                validation = validation.with_warning(format!(
                    "Working directory no longer exists: {}",
                    session.metadata.working_directory
                ));
            }
        }

        // Validate message ordering (timestamps should be non-decreasing)
        let mut last_ts = 0u64;
        for (i, msg) in session.messages.iter().enumerate() {
            if msg.timestamp < last_ts {
                validation = validation.with_warning(format!(
                    "Message {} has timestamp {} before previous {}",
                    i, msg.timestamp, last_ts
                ));
            }
            last_ts = msg.timestamp;
        }

        Ok(validation)
    }

    /// Check storage quota status.
    pub fn check_quota(&self, quota: &StorageQuota) -> anyhow::Result<QuotaStatus> {
        let mut total_bytes: u64 = 0;
        let mut session_count: usize = 0;
        let mut violations = Vec::new();

        if !self.base_dir.exists() {
            return Ok(QuotaStatus {
                total_bytes_used: 0,
                session_count: 0,
                within_limits: true,
                violations,
            });
        }

        for entry in std::fs::read_dir(&self.base_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            total_bytes += size;
            session_count += 1;

            if size > quota.max_single_session_bytes {
                let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("unknown");
                violations.push(format!(
                    "Session '{}' exceeds single session limit: {} > {} bytes",
                    stem, size, quota.max_single_session_bytes
                ));
            }
        }

        if total_bytes > quota.max_total_bytes {
            violations.push(format!(
                "Total storage exceeds limit: {} > {} bytes",
                total_bytes, quota.max_total_bytes
            ));
        }

        if session_count > quota.max_session_count {
            violations.push(format!(
                "Session count exceeds limit: {} > {}",
                session_count, quota.max_session_count
            ));
        }

        let within_limits = violations.is_empty();
        Ok(QuotaStatus {
            total_bytes_used: total_bytes,
            session_count,
            within_limits,
            violations,
        })
    }

    /// Enforce quota by deleting oldest sessions until within limits.
    /// Returns the number of sessions deleted.
    pub fn enforce_quota(&self, quota: &StorageQuota) -> anyhow::Result<u32> {
        let mut deleted = 0u32;
        loop {
            let status = self.check_quota(quota)?;
            if status.within_limits {
                break;
            }
            // Find the oldest session and delete it
            let entries = self.list_sessions_with_metadata()?;
            if let Some(oldest) = entries.last() {
                self.delete(&oldest.session_id)?;
                // Also clean up any associated log file
                let log_path = self.base_dir.join(format!("{}.log.jsonl", oldest.session_id));
                if log_path.exists() {
                    let _ = std::fs::remove_file(&log_path);
                }
                deleted += 1;
            } else {
                break;
            }
        }
        Ok(deleted)
    }

    /// Path for a session's append-only log file.
    fn log_path(&self, session_id: &str) -> PathBuf {
        self.base_dir.join(format!("{}.log.jsonl", session_id))
    }

    /// Get a SessionLog writer for a session.
    pub fn open_log(&self, session_id: &str) -> anyhow::Result<SessionLog> {
        self.ensure_dir()?;
        SessionLog::open(self.log_path(session_id))
    }

    /// Compact a session: merge the log into the main JSON and delete the log.
    pub fn compact_session(&self, session_id: &str) -> anyhow::Result<()> {
        let log_path = self.log_path(session_id);
        if !log_path.exists() {
            return Ok(());
        }
        let mut session = self.load(session_id)?;
        let log = SessionLog::open(&log_path)?;
        log.replay_into(&mut session)?;
        self.save(&session)?;
        std::fs::remove_file(&log_path)?;
        Ok(())
    }

    /// Migrate a session from an older version to the current version.
    /// Returns true if migration was performed, false if already current.
    pub fn migrate_session(&self, session_id: &str) -> anyhow::Result<bool> {
        let path = self.session_path(session_id);
        let data = std::fs::read(&path)?;

        // Try to parse as a raw JSON value first to check the version
        let raw: serde_json::Value = serde_json::from_slice(&data)?;
        let version = raw.get("version").and_then(|v| v.as_u64()).unwrap_or(0) as u32;

        if version >= PersistedSession::CURRENT_VERSION {
            return Ok(false);
        }

        // Perform migration: fill in missing fields with defaults
        let mut session: PersistedSession = serde_json::from_value(raw)?;

        // Migration from v0: add default tags
        if version == 0 {
            if session.metadata.tags.is_empty() {
                session.metadata.tags = Vec::new();
            }
        }

        // Upgrade version to current
        session.version = PersistedSession::CURRENT_VERSION;
        self.save(&session)?;
        Ok(true)
    }

    /// Get total storage used in bytes.
    pub fn total_storage_bytes(&self) -> anyhow::Result<u64> {
        let mut total = 0u64;
        if !self.base_dir.exists() {
            return Ok(0);
        }
        for entry in std::fs::read_dir(&self.base_dir)? {
            let entry = entry?;
            total += std::fs::metadata(entry.path()).map(|m| m.len()).unwrap_or(0);
        }
        Ok(total)
    }
}

fn current_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn temp_store() -> (SessionStore, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let store = SessionStore::new(dir.path().join("sessions"));
        (store, dir)
    }

    #[test]
    fn test_message_creation() {
        let msg = Message::user("hello");
        assert_eq!(msg.role, Role::User);
        assert_eq!(msg.content, "hello");
        assert!(msg.timestamp > 0);
    }

    #[test]
    fn test_assistant_message() {
        let msg = Message::assistant("I can help");
        assert_eq!(msg.role, Role::Assistant);
        assert!(msg.tool_call_id.is_none());
    }

    #[test]
    fn test_tool_result_message() {
        let msg = Message::tool_result("call-1", "file contents");
        assert_eq!(msg.role, Role::Tool);
        assert_eq!(msg.tool_call_id, Some("call-1".to_string()));
    }

    #[test]
    fn test_cost_state_record() {
        let mut cost = CostState::default();
        cost.record(100, 200, 0.01);
        cost.record(150, 300, 0.02);
        assert_eq!(cost.total_input_tokens, 250);
        assert_eq!(cost.total_output_tokens, 500);
        assert!((cost.total_cost_usd - 0.03).abs() < 0.001);
        assert_eq!(cost.request_count, 2);
    }

    #[test]
    fn test_session_serialization_roundtrip() {
        let mut session = PersistedSession::new("test-123", "smartcode-3");
        session.add_message(Message::user("hello"));
        session.add_message(Message::assistant("hi there"));
        session.cost.record(100, 200, 0.005);

        let json = session.to_json().unwrap();
        let restored = PersistedSession::from_json(&json).unwrap();

        assert_eq!(restored.metadata.session_id, "test-123");
        assert_eq!(restored.message_count(), 2);
        assert_eq!(restored.messages[0].content, "hello");
        assert_eq!(restored.version, 1);
    }

    #[test]
    fn test_session_store_save_load() {
        let (store, _dir) = temp_store();
        let mut session = PersistedSession::new("session-abc", "smartcode-3");
        session.add_message(Message::user("test message"));

        store.save(&session).unwrap();
        assert!(store.exists("session-abc"));

        let loaded = store.load("session-abc").unwrap();
        assert_eq!(loaded.metadata.session_id, "session-abc");
        assert_eq!(loaded.message_count(), 1);
    }

    #[test]
    fn test_session_store_list() {
        let (store, _dir) = temp_store();
        store.save(&PersistedSession::new("aaa", "m")).unwrap();
        store.save(&PersistedSession::new("bbb", "m")).unwrap();
        store.save(&PersistedSession::new("ccc", "m")).unwrap();

        let list = store.list_sessions().unwrap();
        assert_eq!(list, vec!["aaa", "bbb", "ccc"]);
    }

    #[test]
    fn test_session_store_delete() {
        let (store, _dir) = temp_store();
        store.save(&PersistedSession::new("to-delete", "m")).unwrap();
        assert!(store.exists("to-delete"));
        store.delete("to-delete").unwrap();
        assert!(!store.exists("to-delete"));
    }

    #[test]
    fn test_session_store_delete_nonexistent() {
        let (store, _dir) = temp_store();
        // Should not error
        store.delete("does-not-exist").unwrap();
    }

    #[test]
    fn test_session_total_chars() {
        let mut session = PersistedSession::new("s1", "m");
        session.add_message(Message::user("hello"));        // 5 chars
        session.add_message(Message::assistant("world!!"));  // 7 chars
        assert_eq!(session.total_chars(), 12);
    }

    #[test]
    fn test_list_empty_store() {
        let (store, _dir) = temp_store();
        // base_dir does not exist yet
        let list = store.list_sessions().unwrap();
        assert!(list.is_empty());
    }

    #[test]
    fn test_role_serialization() {
        let json = serde_json::to_string(&Role::Assistant).unwrap();
        assert_eq!(json, r#""assistant""#);
        let role: Role = serde_json::from_str(r#""user""#).unwrap();
        assert_eq!(role, Role::User);
    }

    // --- New tests ---

    #[test]
    fn test_session_log_append_and_read() {
        let dir = tempfile::tempdir().unwrap();
        let log_path = dir.path().join("test.log.jsonl");
        let mut log = SessionLog::new(&log_path);

        let seq1 = log.append(LogEntryKind::MessageAdded {
            message: Message::user("hello"),
        }).unwrap();
        let seq2 = log.append(LogEntryKind::CostUpdate {
            input_tokens: 100,
            output_tokens: 200,
            cost_usd: 0.01,
        }).unwrap();

        assert_eq!(seq1, 1);
        assert_eq!(seq2, 2);

        let entries = log.read_entries().unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].seq, 1);
        assert_eq!(entries[1].seq, 2);
    }

    #[test]
    fn test_session_log_replay_into() {
        let dir = tempfile::tempdir().unwrap();
        let log_path = dir.path().join("replay.log.jsonl");
        let mut log = SessionLog::new(&log_path);

        log.append(LogEntryKind::MessageAdded {
            message: Message::user("first"),
        }).unwrap();
        log.append(LogEntryKind::MessageAdded {
            message: Message::assistant("second"),
        }).unwrap();
        log.append(LogEntryKind::CostUpdate {
            input_tokens: 50,
            output_tokens: 100,
            cost_usd: 0.005,
        }).unwrap();

        let mut session = PersistedSession::new("replay-test", "smartcode-3");
        let count = log.replay_into(&mut session).unwrap();
        assert_eq!(count, 3);
        assert_eq!(session.messages.len(), 2);
        assert_eq!(session.messages[0].content, "first");
        assert_eq!(session.cost.total_input_tokens, 50);
    }

    #[test]
    fn test_session_log_open_existing() {
        let dir = tempfile::tempdir().unwrap();
        let log_path = dir.path().join("open.log.jsonl");

        {
            let mut log = SessionLog::new(&log_path);
            log.append(LogEntryKind::MessageAdded {
                message: Message::user("one"),
            }).unwrap();
            log.append(LogEntryKind::MessageAdded {
                message: Message::user("two"),
            }).unwrap();
        }

        // Reopen — should resume at seq 3
        let reopened = SessionLog::open(&log_path).unwrap();
        assert_eq!(reopened.next_seq(), 3);
    }

    #[test]
    fn test_list_sessions_with_metadata() {
        let (store, _dir) = temp_store();
        let mut s1 = PersistedSession::new("s1", "smartcode-3");
        s1.add_message(Message::user("hello"));
        s1.cost.record(100, 200, 0.01);
        store.save(&s1).unwrap();

        let mut s2 = PersistedSession::new("s2", "smartcode-3");
        s2.add_message(Message::user("hi"));
        s2.add_message(Message::assistant("hello"));
        store.save(&s2).unwrap();

        let listing = store.list_sessions_with_metadata().unwrap();
        assert_eq!(listing.len(), 2);
        // Sorted by updated_at desc — both have similar timestamps so check both present
        let ids: Vec<&str> = listing.iter().map(|e| e.session_id.as_str()).collect();
        assert!(ids.contains(&"s1"));
        assert!(ids.contains(&"s2"));

        let s1_entry = listing.iter().find(|e| e.session_id == "s1").unwrap();
        assert_eq!(s1_entry.message_count, 1);
        assert!(s1_entry.total_cost_usd > 0.0);
        assert!(s1_entry.file_size_bytes > 0);
    }

    #[test]
    fn test_validate_for_resume_valid() {
        let (store, _dir) = temp_store();
        let mut session = PersistedSession::new("valid-session", "smartcode-3");
        session.add_message(Message::user("test"));
        store.save(&session).unwrap();

        let validation = store.validate_for_resume("valid-session").unwrap();
        assert!(validation.is_valid);
        assert!(validation.errors.is_empty());
    }

    #[test]
    fn test_validate_for_resume_missing() {
        let (store, _dir) = temp_store();
        store.ensure_dir().unwrap();

        let validation = store.validate_for_resume("nonexistent").unwrap();
        assert!(!validation.is_valid);
        assert!(!validation.errors.is_empty());
    }

    #[test]
    fn test_validate_for_resume_empty_session() {
        let (store, _dir) = temp_store();
        let session = PersistedSession::new("empty-session", "smartcode-3");
        store.save(&session).unwrap();

        let validation = store.validate_for_resume("empty-session").unwrap();
        assert!(validation.is_valid);
        assert!(validation.warnings.iter().any(|w| w.contains("no messages")));
    }

    #[test]
    fn test_storage_quota_check() {
        let (store, _dir) = temp_store();
        store.save(&PersistedSession::new("a", "m")).unwrap();
        store.save(&PersistedSession::new("b", "m")).unwrap();

        let quota = StorageQuota {
            max_total_bytes: 1024 * 1024,
            max_session_count: 100,
            max_single_session_bytes: 1024 * 1024,
        };
        let status = store.check_quota(&quota).unwrap();
        assert!(status.within_limits);
        assert_eq!(status.session_count, 2);
        assert!(status.total_bytes_used > 0);
    }

    #[test]
    fn test_storage_quota_exceeded_count() {
        let (store, _dir) = temp_store();
        store.save(&PersistedSession::new("a", "m")).unwrap();
        store.save(&PersistedSession::new("b", "m")).unwrap();
        store.save(&PersistedSession::new("c", "m")).unwrap();

        let quota = StorageQuota {
            max_total_bytes: 1024 * 1024,
            max_session_count: 2, // Only allow 2
            max_single_session_bytes: 1024 * 1024,
        };
        let status = store.check_quota(&quota).unwrap();
        assert!(!status.within_limits);
        assert!(status.violations.iter().any(|v| v.contains("Session count")));
    }

    #[test]
    fn test_compact_session() {
        let (store, _dir) = temp_store();
        let session = PersistedSession::new("compact-me", "m");
        store.save(&session).unwrap();

        let mut log = store.open_log("compact-me").unwrap();
        log.append(LogEntryKind::MessageAdded {
            message: Message::user("from log"),
        }).unwrap();

        store.compact_session("compact-me").unwrap();

        let loaded = store.load("compact-me").unwrap();
        assert_eq!(loaded.messages.len(), 1);
        assert_eq!(loaded.messages[0].content, "from log");
        assert!(!store.log_path("compact-me").exists());
    }

    #[test]
    fn test_total_storage_bytes() {
        let (store, _dir) = temp_store();
        store.save(&PersistedSession::new("x", "m")).unwrap();
        let bytes = store.total_storage_bytes().unwrap();
        assert!(bytes > 0);
    }
}
