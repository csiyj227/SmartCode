use serde::{Deserialize, Serialize};

/// Action performed on a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileAction {
    Read,
    Write,
    Create,
    Delete,
    Edit,
}

/// A single tool call recorded in a log message.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogToolCall {
    /// Name of the tool that was invoked.
    pub tool_name: String,
    /// Brief summary of the input provided.
    pub input_summary: String,
    /// Brief summary of the output, if available.
    pub output_summary: Option<String>,
    /// How long the tool call took in milliseconds.
    pub duration_ms: u64,
    /// Whether the tool call succeeded.
    pub success: bool,
}

/// A single message within a session log.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogMessage {
    /// Role of the message sender (e.g. "user", "assistant", "system").
    pub role: String,
    /// Text content of the message.
    pub content: String,
    /// Unix timestamp (seconds) when the message was created.
    pub timestamp: u64,
    /// Tool calls made during this message turn.
    pub tool_calls: Vec<LogToolCall>,
    /// Token count for this message, if known.
    pub tokens: Option<u64>,
}

/// An entry recording a file operation during a session.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileHistoryEntry {
    /// Path of the file that was operated on.
    pub path: String,
    /// What action was taken.
    pub action: FileAction,
    /// Unix timestamp (seconds) of the operation.
    pub timestamp: u64,
}

/// Complete log of a single session.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionLog {
    /// Unique session identifier.
    pub session_id: String,
    /// Unix timestamp (seconds) when the session started.
    pub started_at: u64,
    /// Unix timestamp (seconds) when the session ended, if it has ended.
    pub ended_at: Option<u64>,
    /// Model used during the session.
    pub model: String,
    /// All messages exchanged during the session.
    pub messages: Vec<LogMessage>,
    /// Tags associated with the session.
    pub tags: Vec<String>,
    /// Optional summary of the session.
    pub summary: Option<String>,
    /// Git branch active during the session, if any.
    pub git_branch: Option<String>,
    /// Working directory for the session.
    pub cwd: String,
    /// Total cost in USD for the session.
    pub total_cost_usd: f64,
    /// Total input tokens consumed.
    pub total_input_tokens: u64,
    /// Total output tokens produced.
    pub total_output_tokens: u64,
}

impl SessionLog {
    /// Duration of the session in seconds, if the session has ended.
    pub fn duration_secs(&self) -> Option<u64> {
        self.ended_at.map(|end| end.saturating_sub(self.started_at))
    }

    /// Total number of messages in the session.
    pub fn message_count(&self) -> usize {
        self.messages.len()
    }

    /// Total number of tool calls across all messages.
    pub fn tool_call_count(&self) -> usize {
        self.messages.iter().map(|m| m.tool_calls.len()).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_session_log() -> SessionLog {
        SessionLog {
            session_id: "sess-1".to_string(),
            started_at: 1000,
            ended_at: Some(1060),
            model: "smartcode-3".to_string(),
            messages: vec![
                LogMessage {
                    role: "user".to_string(),
                    content: "Hello".to_string(),
                    timestamp: 1000,
                    tool_calls: vec![],
                    tokens: Some(5),
                },
                LogMessage {
                    role: "assistant".to_string(),
                    content: "Hi there".to_string(),
                    timestamp: 1002,
                    tool_calls: vec![
                        LogToolCall {
                            tool_name: "bash".to_string(),
                            input_summary: "ls".to_string(),
                            output_summary: Some("file.rs".to_string()),
                            duration_ms: 50,
                            success: true,
                        },
                        LogToolCall {
                            tool_name: "read".to_string(),
                            input_summary: "file.rs".to_string(),
                            output_summary: None,
                            duration_ms: 10,
                            success: true,
                        },
                    ],
                    tokens: Some(20),
                },
            ],
            tags: vec!["debug".to_string()],
            summary: Some("Quick debug session".to_string()),
            git_branch: Some("main".to_string()),
            cwd: "/home/user/project".to_string(),
            total_cost_usd: 0.01,
            total_input_tokens: 100,
            total_output_tokens: 200,
        }
    }

    #[test]
    fn test_duration_secs() {
        let log = make_session_log();
        assert_eq!(log.duration_secs(), Some(60));
    }

    #[test]
    fn test_duration_secs_none_when_not_ended() {
        let mut log = make_session_log();
        log.ended_at = None;
        assert_eq!(log.duration_secs(), None);
    }

    #[test]
    fn test_message_count() {
        let log = make_session_log();
        assert_eq!(log.message_count(), 2);
    }

    #[test]
    fn test_tool_call_count() {
        let log = make_session_log();
        assert_eq!(log.tool_call_count(), 2);
    }

    #[test]
    fn test_file_action_serialization() {
        let action = FileAction::Edit;
        let json = serde_json::to_string(&action).unwrap();
        let back: FileAction = serde_json::from_str(&json).unwrap();
        assert_eq!(back, action);
    }

    #[test]
    fn test_session_log_serialization() {
        let log = make_session_log();
        let json = serde_json::to_string(&log).unwrap();
        let back: SessionLog = serde_json::from_str(&json).unwrap();
        assert_eq!(back.session_id, "sess-1");
        assert_eq!(back.message_count(), 2);
    }
}
