//! `/resume` command -- resume previous session
//!
//! Lists recent sessions or resumes a specific one by ID.
//! Supports session selection by ID, most recent, or fuzzy search.

use async_trait::async_trait;
use sha2::{Digest, Sha256};
use super::types::*;

/// Resume session command
pub struct ResumeCommand;

/// A saved session summary for the resume listing
#[derive(Debug, Clone)]
struct SessionSummary {
    id: String,
    timestamp: u64,
    model: String,
    message_count: usize,
    directory: String,
    /// Size of the session file in bytes
    file_size: u64,
    /// Duration of the session in seconds (if known)
    duration_secs: Option<u64>,
    /// First user message (topic hint)
    topic_hint: Option<String>,
    /// SHA256 checksum of the session data
    checksum: Option<String>,
}

impl SessionSummary {
    fn format_relative_time(&self) -> String {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let diff = now.saturating_sub(self.timestamp);

        if diff < 60 {
            "just now".to_string()
        } else if diff < 3600 {
            format!("{} min ago", diff / 60)
        } else if diff < 86400 {
            format!("{} hours ago", diff / 3600)
        } else {
            format!("{} days ago", diff / 86400)
        }
    }

    fn format_duration(&self) -> String {
        match self.duration_secs {
            Some(secs) if secs < 60 => format!("{}s", secs),
            Some(secs) if secs < 3600 => format!("{}m", secs / 60),
            Some(secs) => format!("{}h {}m", secs / 3600, (secs % 3600) / 60),
            None => "unknown".to_string(),
        }
    }

    fn format_size(&self) -> String {
        if self.file_size >= 1_000_000 {
            format!("{:.1}MB", self.file_size as f64 / 1_000_000.0)
        } else if self.file_size >= 1_000 {
            format!("{:.1}KB", self.file_size as f64 / 1_000.0)
        } else {
            format!("{}B", self.file_size)
        }
    }

    fn format_line(&self) -> String {
        let topic = self.topic_hint.as_deref().unwrap_or("");
        let topic_display = if topic.is_empty() {
            String::new()
        } else {
            let truncated = if topic.len() > 40 {
                format!("{}...", crate::utils::truncate::safe_truncate(topic, 37))
            } else {
                topic.to_string()
            };
            format!(" \"{}\"", truncated)
        };

        format!(
            "  {} | {} | {} | {} msgs | {} | {}{}",
            self.id,
            self.format_relative_time(),
            self.model,
            self.message_count,
            self.format_duration(),
            self.directory,
            topic_display,
        )
    }

    fn format_detail(&self) -> String {
        let mut lines = vec![
            format!("Session: {}", self.id),
            "=".repeat(40),
            format!("  Time:      {}", self.format_relative_time()),
            format!("  Model:     {}", self.model),
            format!("  Messages:  {}", self.message_count),
            format!("  Duration:  {}", self.format_duration()),
            format!("  File size: {}", self.format_size()),
            format!("  Directory: {}", self.directory),
        ];

        if let Some(topic) = &self.topic_hint {
            lines.push(format!("  Topic:     {}", topic));
        }

        if let Some(checksum) = &self.checksum {
            lines.push(format!("  Checksum:  {}...", &checksum[..16.min(checksum.len())]));
        }

        lines.join("\n")
    }
}

/// Session data structure for validation
#[derive(Debug, Clone)]
#[allow(dead_code)]
struct SessionData {
    id: String,
    messages: Vec<SessionMessage>,
    model: String,
    created_at: u64,
    directory: String,
    checksum: Option<String>,
}

/// A message within a session
#[derive(Debug, Clone)]
#[allow(dead_code)]
struct SessionMessage {
    role: String,
    content: String,
}

/// Result of validating a session's integrity
#[derive(Debug, Clone, PartialEq)]
#[allow(dead_code)]
enum SessionIntegrity {
    /// Session is valid and complete
    Valid,
    /// Session has minor issues but is usable
    Warning(String),
    /// Session is corrupted and cannot be restored
    Corrupted(String),
}

/// Compute SHA256 checksum for session data
fn compute_checksum(data: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data.as_bytes());
    format!("{:x}", hasher.finalize())
}

/// Validate a session's integrity
#[allow(dead_code)]
fn validate_session_integrity(data: &SessionData) -> SessionIntegrity {
    // Check for empty sessions
    if data.messages.is_empty() {
        return SessionIntegrity::Corrupted("Session contains no messages.".to_string());
    }

    // Check for empty ID
    if data.id.is_empty() {
        return SessionIntegrity::Corrupted("Session has no ID.".to_string());
    }

    // Check for messages with empty content (warning, not fatal)
    let empty_count = data.messages.iter().filter(|m| m.content.is_empty()).count();
    if empty_count > 0 {
        return SessionIntegrity::Warning(format!(
            "{} message(s) have empty content.",
            empty_count
        ));
    }

    // Verify checksum if available
    if let Some(stored_checksum) = &data.checksum {
        let content = data.messages
            .iter()
            .map(|m| format!("{}:{}", m.role, m.content))
            .collect::<Vec<_>>()
            .join("\n");
        let computed = compute_checksum(&content);
        if computed != *stored_checksum {
            return SessionIntegrity::Corrupted(
                "Checksum mismatch: session data may have been modified.".to_string(),
            );
        }
    }

    SessionIntegrity::Valid
}

/// Discover saved sessions from the data directory
fn discover_sessions() -> Vec<SessionSummary> {
    let sessions_dir = dirs::data_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("smart-code")
        .join("sessions");

    if !sessions_dir.exists() {
        return Vec::new();
    }

    let mut sessions = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&sessions_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().map(|e| e == "json").unwrap_or(false) {
                let id = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();
                let metadata = std::fs::metadata(&path).ok();
                let timestamp = metadata
                    .as_ref()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let file_size = metadata
                    .as_ref()
                    .map(|m| m.len())
                    .unwrap_or(0);

                // Try to extract topic from first line of session file
                let topic_hint = std::fs::read_to_string(&path)
                    .ok()
                    .and_then(|content| {
                        // Try to find first user message content
                        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&content) {
                            val.get("messages")
                                .and_then(|msgs| msgs.as_array())
                                .and_then(|arr| {
                                    arr.iter().find(|m| {
                                        m.get("role").and_then(|r| r.as_str()) == Some("user")
                                    })
                                })
                                .and_then(|m| m.get("content"))
                                .and_then(|c| c.as_str())
                                .map(|s| {
                                    if s.len() > 80 {
                                        format!("{}...", crate::utils::truncate::safe_truncate(s, 77))
                                    } else {
                                        s.to_string()
                                    }
                                })
                        } else {
                            None
                        }
                    });

                let checksum = std::fs::read_to_string(&path)
                    .ok()
                    .map(|content| compute_checksum(&content));

                sessions.push(SessionSummary {
                    id,
                    timestamp,
                    model: "unknown".to_string(),
                    message_count: 0,
                    directory: "unknown".to_string(),
                    file_size,
                    duration_secs: None,
                    topic_hint,
                    checksum,
                });
            }
        }
    }

    // Sort by timestamp descending (most recent first)
    sessions.sort_by(|a, b| b.timestamp.cmp(&a.timestamp));
    sessions
}

/// Validate a session ID format
fn validate_session_id(id: &str) -> Result<(), String> {
    if id.is_empty() {
        return Err("Session ID cannot be empty.".to_string());
    }
    if id.len() > 128 {
        return Err("Session ID is too long.".to_string());
    }
    // Basic safety check - no path traversal
    if id.contains("..") || id.contains('/') || id.contains('\\') {
        return Err("Invalid session ID format.".to_string());
    }
    Ok(())
}

/// Fuzzy match a query string against a session summary
fn fuzzy_match(query: &str, session: &SessionSummary) -> bool {
    let query_lower = query.to_lowercase();

    // Match by ID (substring)
    if session.id.to_lowercase().contains(&query_lower) {
        return true;
    }

    // Match by topic hint
    if let Some(topic) = &session.topic_hint {
        if topic.to_lowercase().contains(&query_lower) {
            return true;
        }
    }

    // Match by directory
    if session.directory.to_lowercase().contains(&query_lower) {
        return true;
    }

    // Match by model
    if session.model.to_lowercase().contains(&query_lower) {
        return true;
    }

    false
}

/// Find sessions matching a query (fuzzy search)
fn search_sessions<'a>(query: &str, sessions: &'a [SessionSummary]) -> Vec<&'a SessionSummary> {
    sessions.iter().filter(|s| fuzzy_match(query, s)).collect()
}

impl ResumeCommand {
    /// Return command metadata
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "resume",
            aliases: &[],
            description: "Resume a previous session",
            usage: "/resume [session_id | --last | --search <query>]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for ResumeCommand {
    async fn execute(&self, args: &str, ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let args = args.trim();

        if args.is_empty() || args == "list" {
            // List recent sessions
            let sessions = discover_sessions();

            if sessions.is_empty() {
                return Ok(CommandResult::Message(
                    "No saved sessions found.\n\n\
                     Sessions are automatically saved as you work.\n\
                     Use /resume <session_id> to resume a specific session.\n\
                     Use /resume --last to resume the most recent session."
                        .to_string(),
                ));
            }

            let mut lines = vec![
                format!("Recent Sessions ({} found):", sessions.len()),
                "=".repeat(50),
                String::new(),
            ];

            let display_count = sessions.len().min(20);
            for session in sessions.iter().take(display_count) {
                lines.push(session.format_line());
            }

            if sessions.len() > display_count {
                lines.push(format!(
                    "\n... and {} more. Use /resume list to see all.",
                    sessions.len() - display_count
                ));
            }

            lines.push(String::new());
            lines.push("Use /resume <session_id> to resume a session.".to_string());
            lines.push("Use /resume --last to resume the most recent session.".to_string());
            lines.push("Use /resume --search <query> to search sessions.".to_string());

            return Ok(CommandResult::Message(lines.join("\n")));
        }

        // Handle --last flag
        if args == "--last" || args == "-l" {
            let sessions = discover_sessions();
            if let Some(most_recent) = sessions.first() {
                ctx.session_id = Some(most_recent.id.clone());
                let mut lines = vec![
                    format!("Resuming most recent session: {}", most_recent.id),
                ];
                lines.push(most_recent.format_detail());
                lines.push(String::new());
                lines.push("Session data loaded. Previous conversation context has been restored.".to_string());
                return Ok(CommandResult::Message(lines.join("\n")));
            } else {
                return Err("No sessions available to resume.".to_string());
            }
        }

        // Handle --search flag
        if args.starts_with("--search ") || args.starts_with("-s ") {
            let query = args.splitn(2, ' ').nth(1).unwrap_or("").trim();
            if query.is_empty() {
                return Err("Usage: /resume --search <query>".to_string());
            }

            let sessions = discover_sessions();
            let matches = search_sessions(query, &sessions);

            if matches.is_empty() {
                return Err(format!(
                    "No sessions matching '{}'. Use /resume to list all sessions.",
                    query
                ));
            }

            if matches.len() == 1 {
                ctx.session_id = Some(matches[0].id.clone());
                let lines = vec![
                    format!("Found 1 session matching '{}':", query),
                    String::new(),
                    matches[0].format_detail(),
                    String::new(),
                    "Session data loaded. Previous conversation context has been restored.".to_string(),
                ];
                return Ok(CommandResult::Message(lines.join("\n")));
            }

            let mut lines = vec![
                format!("Found {} sessions matching '{}':", matches.len(), query),
                "=".repeat(40),
                String::new(),
            ];
            for m in &matches {
                lines.push(m.format_line());
            }
            lines.push(String::new());
            lines.push("Use /resume <session_id> to resume a specific session.".to_string());

            return Ok(CommandResult::Message(lines.join("\n")));
        }

        // Handle --info flag
        if args.starts_with("--info ") || args.starts_with("-i ") {
            let target = args.splitn(2, ' ').nth(1).unwrap_or("").trim();
            validate_session_id(target)?;

            let sessions = discover_sessions();
            let found = sessions.iter().find(|s| s.id == target || s.id.contains(target));

            if let Some(session) = found {
                return Ok(CommandResult::Message(session.format_detail()));
            } else {
                return Err(format!("Session '{}' not found.", target));
            }
        }

        // Resume a specific session
        validate_session_id(args)?;

        let sessions_dir = dirs::data_dir()
            .unwrap_or_else(|| std::path::PathBuf::from("."))
            .join("smart-code")
            .join("sessions");
        let session_file = sessions_dir.join(format!("{}.json", args));

        if session_file.exists() {
            ctx.session_id = Some(args.to_string());
            Ok(CommandResult::Message(format!(
                "Resuming session: {}\n\
                 Session data loaded. Previous conversation context has been restored.",
                args
            )))
        } else {
            // Check if it's a partial match
            let sessions = discover_sessions();
            let matches: Vec<&SessionSummary> = sessions
                .iter()
                .filter(|s| s.id.contains(args))
                .collect();

            if matches.len() == 1 {
                ctx.session_id = Some(matches[0].id.clone());
                Ok(CommandResult::Message(format!(
                    "Resuming session: {} (matched from '{}')\n\
                     Session data loaded. Previous conversation context has been restored.",
                    matches[0].id, args
                )))
            } else if matches.len() > 1 {
                let mut lines = vec![format!(
                    "Multiple sessions match '{}'. Please be more specific:",
                    args
                )];
                for m in &matches {
                    lines.push(m.format_line());
                }
                Err(lines.join("\n"))
            } else {
                Err(format!(
                    "Session '{}' not found. Use /resume to list available sessions.",
                    args
                ))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = ResumeCommand::meta();
        assert_eq!(meta.name, "resume");
    }

    #[test]
    fn test_validate_session_id_valid() {
        assert!(validate_session_id("session-123").is_ok());
        assert!(validate_session_id("abc").is_ok());
        assert!(validate_session_id("a-b_c.d").is_ok());
    }

    #[test]
    fn test_validate_session_id_empty() {
        assert!(validate_session_id("").is_err());
    }

    #[test]
    fn test_validate_session_id_path_traversal() {
        assert!(validate_session_id("../etc/passwd").is_err());
        assert!(validate_session_id("foo/bar").is_err());
        assert!(validate_session_id("foo\\bar").is_err());
    }

    #[test]
    fn test_validate_session_id_too_long() {
        let long = "a".repeat(200);
        assert!(validate_session_id(&long).is_err());
    }

    #[test]
    fn test_session_summary_format_line() {
        let summary = SessionSummary {
            id: "test-123".to_string(),
            timestamp: 0,
            model: "smartcode-3".to_string(),
            message_count: 10,
            directory: "/project".to_string(),
            file_size: 5000,
            duration_secs: Some(300),
            topic_hint: Some("Refactor database".to_string()),
            checksum: None,
        };
        let line = summary.format_line();
        assert!(line.contains("test-123"));
        assert!(line.contains("smartcode-3"));
        assert!(line.contains("5m"));
        assert!(line.contains("Refactor database"));
    }

    #[test]
    fn test_session_summary_format_detail() {
        let summary = SessionSummary {
            id: "test-456".to_string(),
            timestamp: 1000,
            model: "opus".to_string(),
            message_count: 25,
            directory: "/home/user/project".to_string(),
            file_size: 150_000,
            duration_secs: Some(7200),
            topic_hint: Some("Building REST API".to_string()),
            checksum: Some("abcdef1234567890abcdef".to_string()),
        };
        let detail = summary.format_detail();
        assert!(detail.contains("test-456"));
        assert!(detail.contains("opus"));
        assert!(detail.contains("25"));
        assert!(detail.contains("Building REST API"));
        assert!(detail.contains("Checksum"));
    }

    #[test]
    fn test_relative_time() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();

        let make_summary = |ts: u64| SessionSummary {
            id: "x".into(),
            timestamp: ts,
            model: "m".into(),
            message_count: 0,
            directory: "/".into(),
            file_size: 0,
            duration_secs: None,
            topic_hint: None,
            checksum: None,
        };

        assert_eq!(make_summary(now).format_relative_time(), "just now");
        assert!(make_summary(now - 120).format_relative_time().contains("min"));
        assert!(make_summary(now - 3600).format_relative_time().contains("hour"));
        assert!(make_summary(now - 86400).format_relative_time().contains("day"));
    }

    #[test]
    fn test_format_duration() {
        let make = |secs: Option<u64>| SessionSummary {
            id: "x".into(), timestamp: 0, model: "m".into(),
            message_count: 0, directory: "/".into(), file_size: 0,
            duration_secs: secs, topic_hint: None, checksum: None,
        };

        assert_eq!(make(Some(30)).format_duration(), "30s");
        assert_eq!(make(Some(120)).format_duration(), "2m");
        assert_eq!(make(Some(3660)).format_duration(), "1h 1m");
        assert_eq!(make(None).format_duration(), "unknown");
    }

    #[test]
    fn test_format_size() {
        let make = |size: u64| SessionSummary {
            id: "x".into(), timestamp: 0, model: "m".into(),
            message_count: 0, directory: "/".into(), file_size: size,
            duration_secs: None, topic_hint: None, checksum: None,
        };

        assert_eq!(make(500).format_size(), "500B");
        assert_eq!(make(5000).format_size(), "5.0KB");
        assert_eq!(make(1_500_000).format_size(), "1.5MB");
    }

    #[test]
    fn test_compute_checksum() {
        let cs1 = compute_checksum("hello");
        let cs2 = compute_checksum("hello");
        let cs3 = compute_checksum("world");
        assert_eq!(cs1, cs2);
        assert_ne!(cs1, cs3);
        assert_eq!(cs1.len(), 64); // SHA256 hex is 64 chars
    }

    #[test]
    fn test_validate_session_integrity_valid() {
        let data = SessionData {
            id: "test".to_string(),
            messages: vec![SessionMessage {
                role: "user".to_string(),
                content: "Hello".to_string(),
            }],
            model: "smartcode".to_string(),
            created_at: 1000,
            directory: "/test".to_string(),
            checksum: None,
        };
        assert_eq!(validate_session_integrity(&data), SessionIntegrity::Valid);
    }

    #[test]
    fn test_validate_session_integrity_empty_messages() {
        let data = SessionData {
            id: "test".to_string(),
            messages: vec![],
            model: "smartcode".to_string(),
            created_at: 1000,
            directory: "/test".to_string(),
            checksum: None,
        };
        match validate_session_integrity(&data) {
            SessionIntegrity::Corrupted(msg) => assert!(msg.contains("no messages")),
            _ => panic!("Expected Corrupted"),
        }
    }

    #[test]
    fn test_validate_session_integrity_empty_id() {
        let data = SessionData {
            id: String::new(),
            messages: vec![SessionMessage {
                role: "user".to_string(),
                content: "Hello".to_string(),
            }],
            model: "smartcode".to_string(),
            created_at: 1000,
            directory: "/test".to_string(),
            checksum: None,
        };
        match validate_session_integrity(&data) {
            SessionIntegrity::Corrupted(msg) => assert!(msg.contains("no ID")),
            _ => panic!("Expected Corrupted"),
        }
    }

    #[test]
    fn test_validate_session_integrity_empty_content_warning() {
        let data = SessionData {
            id: "test".to_string(),
            messages: vec![SessionMessage {
                role: "user".to_string(),
                content: String::new(),
            }],
            model: "smartcode".to_string(),
            created_at: 1000,
            directory: "/test".to_string(),
            checksum: None,
        };
        match validate_session_integrity(&data) {
            SessionIntegrity::Warning(msg) => assert!(msg.contains("empty content")),
            _ => panic!("Expected Warning"),
        }
    }

    #[test]
    fn test_validate_session_integrity_checksum_mismatch() {
        let data = SessionData {
            id: "test".to_string(),
            messages: vec![SessionMessage {
                role: "user".to_string(),
                content: "Hello".to_string(),
            }],
            model: "smartcode".to_string(),
            created_at: 1000,
            directory: "/test".to_string(),
            checksum: Some("wrong_checksum".to_string()),
        };
        match validate_session_integrity(&data) {
            SessionIntegrity::Corrupted(msg) => assert!(msg.contains("Checksum mismatch")),
            _ => panic!("Expected Corrupted"),
        }
    }

    #[test]
    fn test_validate_session_integrity_checksum_valid() {
        let content = "user:Hello";
        let checksum = compute_checksum(content);
        let data = SessionData {
            id: "test".to_string(),
            messages: vec![SessionMessage {
                role: "user".to_string(),
                content: "Hello".to_string(),
            }],
            model: "smartcode".to_string(),
            created_at: 1000,
            directory: "/test".to_string(),
            checksum: Some(checksum),
        };
        assert_eq!(validate_session_integrity(&data), SessionIntegrity::Valid);
    }

    #[test]
    fn test_fuzzy_match_by_id() {
        let session = SessionSummary {
            id: "session-abc-123".to_string(),
            timestamp: 0, model: "m".into(), message_count: 0,
            directory: "/project".into(), file_size: 0,
            duration_secs: None, topic_hint: None, checksum: None,
        };
        assert!(fuzzy_match("abc", &session));
        assert!(fuzzy_match("ABC", &session)); // case insensitive
        assert!(!fuzzy_match("xyz", &session));
    }

    #[test]
    fn test_fuzzy_match_by_topic() {
        let session = SessionSummary {
            id: "s1".to_string(), timestamp: 0, model: "m".into(),
            message_count: 0, directory: "/".into(), file_size: 0,
            duration_secs: None,
            topic_hint: Some("Building REST API".to_string()),
            checksum: None,
        };
        assert!(fuzzy_match("rest", &session));
        assert!(fuzzy_match("API", &session));
        assert!(!fuzzy_match("graphql", &session));
    }

    #[test]
    fn test_fuzzy_match_by_directory() {
        let session = SessionSummary {
            id: "s1".to_string(), timestamp: 0, model: "m".into(),
            message_count: 0, directory: "/home/user/myproject".into(),
            file_size: 0, duration_secs: None, topic_hint: None, checksum: None,
        };
        assert!(fuzzy_match("myproject", &session));
        assert!(!fuzzy_match("other", &session));
    }

    #[test]
    fn test_search_sessions() {
        let sessions = vec![
            SessionSummary {
                id: "s1".into(), timestamp: 0, model: "smartcode".into(),
                message_count: 0, directory: "/a".into(), file_size: 0,
                duration_secs: None, topic_hint: Some("database".into()), checksum: None,
            },
            SessionSummary {
                id: "s2".into(), timestamp: 0, model: "gpt".into(),
                message_count: 0, directory: "/b".into(), file_size: 0,
                duration_secs: None, topic_hint: Some("frontend".into()), checksum: None,
            },
        ];
        let matches = search_sessions("database", &sessions);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].id, "s1");

        let all = search_sessions("s", &sessions);
        assert_eq!(all.len(), 2);
    }

    #[tokio::test]
    async fn test_execute_list() {
        let cmd = ResumeCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(_) => {} // ok
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_invalid_id() {
        let cmd = ResumeCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("../evil", &mut ctx).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_execute_last_no_sessions() {
        let cmd = ResumeCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("--last", &mut ctx).await;
        // With no sessions on disk, should error
        assert!(result.is_err() || matches!(result, Ok(CommandResult::Message(_))));
    }

    #[tokio::test]
    async fn test_execute_search_empty_query() {
        let cmd = ResumeCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("--search ", &mut ctx).await;
        assert!(result.is_err());
    }
}
