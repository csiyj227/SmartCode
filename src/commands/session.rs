//! `/session` command -- session management
//!
//! Subcommands: list, switch, delete, info, new, export, tag, cleanup

use async_trait::async_trait;
use super::types::*;

/// Session management command
pub struct SessionCommand;

/// Represents a saved session entry
#[derive(Debug, Clone)]
#[allow(dead_code)]
struct SessionEntry {
    id: String,
    created_at: String,
    model: String,
    message_count: usize,
    cwd: String,
    /// File size in bytes
    file_size: u64,
    /// Tags attached to this session
    tags: Vec<String>,
    /// Optional annotation/note
    annotation: Option<String>,
}

impl SessionEntry {
    fn format(&self, is_current: bool) -> String {
        let marker = if is_current { " <-- active" } else { "" };
        let tags_display = if self.tags.is_empty() {
            String::new()
        } else {
            format!(" [{}]", self.tags.join(", "))
        };
        format!(
            "  {} | {} | model: {} | msgs: {} | {} | {}{}{}",
            self.id,
            self.created_at,
            self.model,
            self.message_count,
            format_size(self.file_size),
            self.cwd,
            tags_display,
            marker,
        )
    }

    #[allow(dead_code)]
    fn format_detail(&self) -> String {
        let mut lines = vec![
            format!("Session: {}", self.id),
            "=".repeat(40),
            format!("  Created:   {}", self.created_at),
            format!("  Model:     {}", self.model),
            format!("  Messages:  {}", self.message_count),
            format!("  File size: {}", format_size(self.file_size)),
            format!("  Directory: {}", self.cwd),
        ];

        if !self.tags.is_empty() {
            lines.push(format!("  Tags:      {}", self.tags.join(", ")));
        }

        if let Some(note) = &self.annotation {
            lines.push(format!("  Note:      {}", note));
        }

        lines.join("\n")
    }
}

/// Export format options
#[derive(Debug, Clone, PartialEq)]
enum ExportFormat {
    Json,
    Markdown,
}

impl ExportFormat {
    fn from_str(s: &str) -> Result<Self, String> {
        match s.to_lowercase().as_str() {
            "json" => Ok(ExportFormat::Json),
            "md" | "markdown" => Ok(ExportFormat::Markdown),
            _ => Err(format!("Unknown export format '{}'. Use 'json' or 'markdown'.", s)),
        }
    }

    fn extension(&self) -> &'static str {
        match self {
            ExportFormat::Json => "json",
            ExportFormat::Markdown => "md",
        }
    }
}

/// Session cleanup criteria
#[derive(Debug, Clone)]
struct CleanupCriteria {
    /// Maximum age in days
    max_age_days: u64,
    /// Minimum message count to keep
    min_messages: usize,
    /// Whether to perform dry run (list without deleting)
    dry_run: bool,
}

impl Default for CleanupCriteria {
    fn default() -> Self {
        Self {
            max_age_days: 30,
            min_messages: 0,
            dry_run: true,
        }
    }
}

/// Format byte size for display
fn format_size(bytes: u64) -> String {
    if bytes >= 1_000_000 {
        format!("{:.1}MB", bytes as f64 / 1_000_000.0)
    } else if bytes >= 1_000 {
        format!("{:.1}KB", bytes as f64 / 1_000.0)
    } else {
        format!("{}B", bytes)
    }
}

/// Get sessions directory path
fn sessions_dir() -> std::path::PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("smart-code")
        .join("sessions")
}

/// List session files from the sessions directory
fn discover_sessions(_current_session_id: Option<&str>) -> Vec<SessionEntry> {
    let dir = sessions_dir();
    if !dir.exists() {
        return Vec::new();
    }

    let mut sessions = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().map(|e| e == "json").unwrap_or(false) {
                let id = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();

                let metadata = std::fs::metadata(&path).ok();
                let file_size = metadata.as_ref().map(|m| m.len()).unwrap_or(0);
                let created = metadata
                    .and_then(|m| m.created().ok())
                    .map(|t| {
                        let duration = t
                            .duration_since(std::time::SystemTime::UNIX_EPOCH)
                            .unwrap_or_default();
                        let secs = duration.as_secs();
                        let days = secs / 86400;
                        let hours = (secs % 86400) / 3600;
                        let mins = (secs % 3600) / 60;
                        format!("day-{} {:02}:{:02}", days, hours, mins)
                    })
                    .unwrap_or_else(|| "unknown".to_string());

                // Try to read tags from a sidecar file
                let tags_path = path.with_extension("tags");
                let tags = std::fs::read_to_string(&tags_path)
                    .ok()
                    .map(|content| {
                        content.lines()
                            .map(|l| l.trim().to_string())
                            .filter(|l| !l.is_empty())
                            .collect()
                    })
                    .unwrap_or_default();

                // Try to read annotation
                let note_path = path.with_extension("note");
                let annotation = std::fs::read_to_string(&note_path)
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());

                sessions.push(SessionEntry {
                    id,
                    created_at: created,
                    model: "unknown".to_string(),
                    message_count: 0,
                    cwd: "unknown".to_string(),
                    file_size,
                    tags,
                    annotation,
                });
            }
        }
    }

    sessions
}

/// Export a session to JSON format
fn export_session_json(session_id: &str) -> Result<String, String> {
    let session_file = sessions_dir().join(format!("{}.json", session_id));
    if !session_file.exists() {
        return Err(format!("Session '{}' not found.", session_id));
    }

    let content = std::fs::read_to_string(&session_file)
        .map_err(|e| format!("Could not read session file: {}", e))?;

    // Validate it's proper JSON
    let _: serde_json::Value = serde_json::from_str(&content)
        .map_err(|e| format!("Session file contains invalid JSON: {}", e))?;

    Ok(content)
}

/// Export a session to Markdown format
fn export_session_markdown(session_id: &str) -> Result<String, String> {
    let session_file = sessions_dir().join(format!("{}.json", session_id));
    if !session_file.exists() {
        return Err(format!("Session '{}' not found.", session_id));
    }

    let content = std::fs::read_to_string(&session_file)
        .map_err(|e| format!("Could not read session file: {}", e))?;

    let value: serde_json::Value = serde_json::from_str(&content)
        .map_err(|e| format!("Session file contains invalid JSON: {}", e))?;

    let mut md = vec![
        format!("# Session: {}", session_id),
        String::new(),
    ];

    if let Some(messages) = value.get("messages").and_then(|v| v.as_array()) {
        for msg in messages {
            let role = msg.get("role").and_then(|r| r.as_str()).unwrap_or("unknown");
            let content = msg.get("content").and_then(|c| c.as_str()).unwrap_or("");
            md.push(format!("## {}", role));
            md.push(String::new());
            md.push(content.to_string());
            md.push(String::new());
        }
    } else {
        md.push("(No messages found in session data)".to_string());
    }

    Ok(md.join("\n"))
}

/// Identify sessions that match cleanup criteria
fn identify_cleanup_candidates(criteria: &CleanupCriteria) -> Vec<SessionEntry> {
    let sessions = discover_sessions(None);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    let _cutoff_secs = criteria.max_age_days * 86400;

    sessions.into_iter().filter(|s| {
        // Parse age from created_at field (rough check)
        let is_old = s.created_at.starts_with("day-")
            && s.created_at[4..].split(' ').next()
                .and_then(|d| d.parse::<u64>().ok())
                .map(|day_num| {
                    let _session_secs = day_num * 86400;
                    let current_day = now / 86400;
                    current_day.saturating_sub(day_num) > criteria.max_age_days
                })
                .unwrap_or(false);

        let too_few_msgs = s.message_count < criteria.min_messages;

        is_old || too_few_msgs
    }).collect()
}

/// Add a tag to a session
fn add_session_tag(session_id: &str, tag: &str) -> Result<String, String> {
    let session_file = sessions_dir().join(format!("{}.json", session_id));
    if !session_file.exists() {
        return Err(format!("Session '{}' not found.", session_id));
    }

    let tags_path = session_file.with_extension("tags");
    let mut existing_tags: Vec<String> = std::fs::read_to_string(&tags_path)
        .ok()
        .map(|content| content.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
        .unwrap_or_default();

    let tag = tag.trim().to_string();
    if existing_tags.contains(&tag) {
        return Ok(format!("Tag '{}' already exists on session '{}'.", tag, session_id));
    }

    existing_tags.push(tag.clone());
    std::fs::write(&tags_path, existing_tags.join("\n") + "\n")
        .map_err(|e| format!("Could not write tags: {}", e))?;

    Ok(format!("Added tag '{}' to session '{}'.", tag, session_id))
}

/// Add an annotation to a session
fn annotate_session(session_id: &str, note: &str) -> Result<String, String> {
    let session_file = sessions_dir().join(format!("{}.json", session_id));
    if !session_file.exists() {
        return Err(format!("Session '{}' not found.", session_id));
    }

    let note_path = session_file.with_extension("note");
    std::fs::write(&note_path, note.trim())
        .map_err(|e| format!("Could not write annotation: {}", e))?;

    Ok(format!("Annotated session '{}': {}", session_id, note.trim()))
}

/// Compute total size of all sessions
fn total_sessions_size() -> (usize, u64) {
    let sessions = discover_sessions(None);
    let total: u64 = sessions.iter().map(|s| s.file_size).sum();
    (sessions.len(), total)
}

impl SessionCommand {
    /// Return command metadata
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "session",
            aliases: &[],
            description: "Session management",
            usage: "/session [list|info|new|switch <id>|delete <id>|export <id> [format]|tag <id> <tag>|annotate <id> <note>|cleanup|size]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }

    /// Show info about the current session
    fn show_info(ctx: &CommandContext) -> String {
        let session_id = ctx.session_id.as_deref().unwrap_or("(no active session)");
        let mut lines = vec![
            "Session Information".to_string(),
            "=".repeat(30),
            format!("  Session ID:  {}", session_id),
            format!("  Model:       {}", ctx.model),
            format!("  Provider:    {}", ctx.provider),
            format!("  Directory:   {}", ctx.cwd),
            format!("  Permissions: {}", ctx.permission_mode),
        ];

        let dir = sessions_dir();
        lines.push(format!("  Sessions dir: {}", dir.display()));

        let (count, size) = total_sessions_size();
        lines.push(format!("  Total sessions: {} ({} on disk)", count, format_size(size)));

        lines.join("\n")
    }

    /// List all saved sessions
    fn list_sessions(ctx: &CommandContext) -> String {
        let sessions = discover_sessions(ctx.session_id.as_deref());

        if sessions.is_empty() {
            return "No saved sessions found.\n\n\
                    Sessions are automatically saved as you work.\n\
                    Use /resume to load a previous session."
                .to_string();
        }

        let mut lines = vec![
            format!("Saved Sessions ({} found):", sessions.len()),
            "=".repeat(50),
            String::new(),
        ];

        let is_current = |id: &str| ctx.session_id.as_deref() == Some(id);
        for session in &sessions {
            lines.push(session.format(is_current(&session.id)));
        }

        let total_size: u64 = sessions.iter().map(|s| s.file_size).sum();
        lines.push(String::new());
        lines.push(format!("Total size: {}", format_size(total_size)));
        lines.push(String::new());
        lines.push("Use /session switch <id> to switch sessions.".to_string());
        lines.push("Use /session delete <id> to delete a session.".to_string());
        lines.push("Use /session export <id> [json|markdown] to export.".to_string());

        lines.join("\n")
    }
}

#[async_trait]
impl CommandHandler for SessionCommand {
    async fn execute(&self, args: &str, ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let args = args.trim();
        let parts: Vec<&str> = args.splitn(2, ' ').collect();

        match parts.first().map(|s| *s) {
            None | Some("") | Some("info") => {
                Ok(CommandResult::Message(Self::show_info(ctx)))
            }
            Some("list") | Some("ls") => {
                Ok(CommandResult::Message(Self::list_sessions(ctx)))
            }
            Some("new") => {
                // Generate a new session ID
                let new_id = format!(
                    "session-{}",
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis()
                );
                ctx.session_id = Some(new_id.clone());
                Ok(CommandResult::Message(format!(
                    "Created new session: {}\nPrevious conversation context has been preserved.",
                    new_id
                )))
            }
            Some("switch") => {
                let target_id = parts
                    .get(1)
                    .ok_or("Usage: /session switch <session_id>")?
                    .trim();
                if target_id.is_empty() {
                    return Err("Please specify a session ID. Use /session list to see available sessions.".to_string());
                }
                ctx.session_id = Some(target_id.to_string());
                Ok(CommandResult::Message(format!(
                    "Switched to session: {}",
                    target_id
                )))
            }
            Some("delete") | Some("rm") => {
                let target_id = parts
                    .get(1)
                    .ok_or("Usage: /session delete <session_id>")?
                    .trim();
                if target_id.is_empty() {
                    return Err("Please specify a session ID to delete.".to_string());
                }
                // Check if trying to delete current session
                if ctx.session_id.as_deref() == Some(target_id) {
                    return Err("Cannot delete the active session. Switch to another session first.".to_string());
                }
                let session_file = sessions_dir().join(format!("{}.json", target_id));
                if session_file.exists() {
                    // Delete the session and any sidecar files
                    let _ = std::fs::remove_file(&session_file);
                    let _ = std::fs::remove_file(session_file.with_extension("tags"));
                    let _ = std::fs::remove_file(session_file.with_extension("note"));
                    Ok(CommandResult::Message(format!(
                        "Session '{}' has been deleted.",
                        target_id
                    )))
                } else {
                    Err(format!("Session '{}' not found.", target_id))
                }
            }
            Some("export") => {
                let rest = parts.get(1).ok_or("Usage: /session export <session_id> [json|markdown]")?.trim();
                let export_parts: Vec<&str> = rest.splitn(2, ' ').collect();
                let session_id = export_parts.first().ok_or("Please specify a session ID.")?.trim();
                let format = export_parts.get(1)
                    .map(|f| ExportFormat::from_str(f.trim()))
                    .unwrap_or(Ok(ExportFormat::Json))?;

                let content = match format {
                    ExportFormat::Json => export_session_json(session_id)?,
                    ExportFormat::Markdown => export_session_markdown(session_id)?,
                };

                let export_file = std::path::Path::new(&ctx.cwd)
                    .join(format!("session-{}.{}", session_id, format.extension()));

                match std::fs::write(&export_file, &content) {
                    Ok(_) => Ok(CommandResult::Message(format!(
                        "Exported session '{}' to: {}",
                        session_id,
                        export_file.display(),
                    ))),
                    Err(e) => {
                        // If can't write, display content
                        Ok(CommandResult::Message(format!(
                            "Could not write file ({}). Content:\n\n{}",
                            e,
                            if content.len() > 2000 {
                                format!("{}...\n(truncated, {} bytes total)", crate::utils::truncate::safe_truncate(&content, 2000), content.len())
                            } else {
                                content
                            }
                        )))
                    }
                }
            }
            Some("tag") => {
                let rest = parts.get(1).ok_or("Usage: /session tag <session_id> <tag>")?.trim();
                let tag_parts: Vec<&str> = rest.splitn(2, ' ').collect();
                let session_id = tag_parts.first().ok_or("Please specify a session ID.")?.trim();
                let tag = tag_parts.get(1).ok_or("Please specify a tag.")?.trim();
                if tag.is_empty() {
                    return Err("Tag cannot be empty.".to_string());
                }
                let result = add_session_tag(session_id, tag)?;
                Ok(CommandResult::Message(result))
            }
            Some("annotate") | Some("note") => {
                let rest = parts.get(1).ok_or("Usage: /session annotate <session_id> <note>")?.trim();
                let note_parts: Vec<&str> = rest.splitn(2, ' ').collect();
                let session_id = note_parts.first().ok_or("Please specify a session ID.")?.trim();
                let note = note_parts.get(1).ok_or("Please specify a note.")?.trim();
                if note.is_empty() {
                    return Err("Annotation cannot be empty.".to_string());
                }
                let result = annotate_session(session_id, note)?;
                Ok(CommandResult::Message(result))
            }
            Some("cleanup") => {
                let rest = parts.get(1).map(|s| s.trim()).unwrap_or("");
                let mut criteria = CleanupCriteria::default();

                // Parse --days=N and --confirm flags
                for part in rest.split_whitespace() {
                    if part.starts_with("--days=") {
                        if let Ok(days) = part[7..].parse::<u64>() {
                            criteria.max_age_days = days;
                        }
                    } else if part == "--confirm" {
                        criteria.dry_run = false;
                    }
                }

                let candidates = identify_cleanup_candidates(&criteria);

                if candidates.is_empty() {
                    return Ok(CommandResult::Message(
                        "No sessions match cleanup criteria. All sessions are recent enough.".to_string()
                    ));
                }

                let mut lines = vec![
                    format!("{} Cleanup (sessions older than {} days):",
                        if criteria.dry_run { "DRY RUN:" } else { "Performing" },
                        criteria.max_age_days),
                    "=".repeat(40),
                    String::new(),
                ];

                let total_freed: u64 = candidates.iter().map(|s| s.file_size).sum();

                for s in &candidates {
                    lines.push(s.format(false));
                }

                lines.push(String::new());
                lines.push(format!("{} session(s), {} would be freed.",
                    candidates.len(), format_size(total_freed)));

                if criteria.dry_run {
                    lines.push(String::new());
                    lines.push("Add --confirm to actually delete these sessions.".to_string());
                    lines.push("Example: /session cleanup --days=30 --confirm".to_string());
                } else {
                    // Actually delete
                    let mut deleted = 0;
                    for s in &candidates {
                        let path = sessions_dir().join(format!("{}.json", s.id));
                        if std::fs::remove_file(&path).is_ok() {
                            let _ = std::fs::remove_file(path.with_extension("tags"));
                            let _ = std::fs::remove_file(path.with_extension("note"));
                            deleted += 1;
                        }
                    }
                    lines.push(format!("Deleted {} session(s).", deleted));
                }

                Ok(CommandResult::Message(lines.join("\n")))
            }
            Some("size") => {
                let (count, size) = total_sessions_size();
                let mut lines = vec![
                    "Session Storage".to_string(),
                    "=".repeat(30),
                    format!("  Sessions: {}", count),
                    format!("  Total size: {}", format_size(size)),
                    format!("  Directory: {}", sessions_dir().display()),
                ];

                if size > 50_000_000 {
                    lines.push(String::new());
                    lines.push("Warning: Session storage is large. Consider running /session cleanup.".to_string());
                }

                Ok(CommandResult::Message(lines.join("\n")))
            }
            Some(sub) => Err(format!(
                "Unknown session subcommand: '{}'. Available: info, list, new, switch, delete, export, tag, annotate, cleanup, size",
                sub
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = SessionCommand::meta();
        assert_eq!(meta.name, "session");
    }

    #[test]
    fn test_show_info() {
        let mut ctx = CommandContext::new("/tmp".into(), "smartcode-3".into(), "anthropic".into());
        ctx.session_id = Some("test-session".to_string());
        let output = SessionCommand::show_info(&ctx);
        assert!(output.contains("test-session"));
        assert!(output.contains("smartcode-3"));
        assert!(output.contains("Total sessions"));
    }

    #[test]
    fn test_show_info_no_session() {
        let ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let output = SessionCommand::show_info(&ctx);
        assert!(output.contains("no active session"));
    }

    #[test]
    fn test_session_entry_format() {
        let entry = SessionEntry {
            id: "abc123".to_string(),
            created_at: "2024-01-01".to_string(),
            model: "smartcode-3".to_string(),
            message_count: 10,
            cwd: "/project".to_string(),
            file_size: 5000,
            tags: vec!["refactor".to_string(), "api".to_string()],
            annotation: None,
        };
        let formatted = entry.format(true);
        assert!(formatted.contains("abc123"));
        assert!(formatted.contains("active"));
        assert!(formatted.contains("refactor"));
        assert!(formatted.contains("api"));
        assert!(formatted.contains("5.0KB"));
    }

    #[test]
    fn test_session_entry_format_not_current() {
        let entry = SessionEntry {
            id: "abc".to_string(),
            created_at: "today".to_string(),
            model: "m".to_string(),
            message_count: 5,
            cwd: "/".to_string(),
            file_size: 100,
            tags: vec![],
            annotation: None,
        };
        let formatted = entry.format(false);
        assert!(!formatted.contains("active"));
    }

    #[test]
    fn test_session_entry_format_detail() {
        let entry = SessionEntry {
            id: "test-789".to_string(),
            created_at: "2024-06-15".to_string(),
            model: "opus".to_string(),
            message_count: 50,
            cwd: "/home/user/project".to_string(),
            file_size: 250_000,
            tags: vec!["important".to_string()],
            annotation: Some("Working on the API redesign".to_string()),
        };
        let detail = entry.format_detail();
        assert!(detail.contains("test-789"));
        assert!(detail.contains("opus"));
        assert!(detail.contains("important"));
        assert!(detail.contains("API redesign"));
        assert!(detail.contains("250.0KB"));
    }

    #[test]
    fn test_export_format_from_str() {
        assert_eq!(ExportFormat::from_str("json").unwrap(), ExportFormat::Json);
        assert_eq!(ExportFormat::from_str("JSON").unwrap(), ExportFormat::Json);
        assert_eq!(ExportFormat::from_str("markdown").unwrap(), ExportFormat::Markdown);
        assert_eq!(ExportFormat::from_str("md").unwrap(), ExportFormat::Markdown);
        assert!(ExportFormat::from_str("xml").is_err());
    }

    #[test]
    fn test_export_format_extension() {
        assert_eq!(ExportFormat::Json.extension(), "json");
        assert_eq!(ExportFormat::Markdown.extension(), "md");
    }

    #[test]
    fn test_format_size() {
        assert_eq!(format_size(500), "500B");
        assert_eq!(format_size(1500), "1.5KB");
        assert_eq!(format_size(1_500_000), "1.5MB");
        assert_eq!(format_size(0), "0B");
    }

    #[test]
    fn test_cleanup_criteria_default() {
        let c = CleanupCriteria::default();
        assert_eq!(c.max_age_days, 30);
        assert_eq!(c.min_messages, 0);
        assert!(c.dry_run);
    }

    #[test]
    fn test_total_sessions_size() {
        // Just verify it doesn't panic
        let (count, size) = total_sessions_size();
        assert!(count >= 0 || size >= 0); // always true, just exercise the code
    }

    #[tokio::test]
    async fn test_execute_info() {
        let cmd = SessionCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("Session Information")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_new() {
        let cmd = SessionCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("new", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Created new session"));
            }
            _ => panic!("Expected Message"),
        }
        assert!(ctx.session_id.is_some());
    }

    #[tokio::test]
    async fn test_execute_switch() {
        let cmd = SessionCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("switch my-session", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("Switched to session")),
            _ => panic!("Expected Message"),
        }
        assert_eq!(ctx.session_id.as_deref(), Some("my-session"));
    }

    #[tokio::test]
    async fn test_execute_switch_no_id() {
        let cmd = SessionCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("switch", &mut ctx).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_execute_unknown_subcmd() {
        let cmd = SessionCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("foobar", &mut ctx).await;
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(err.contains("Unknown session subcommand"));
    }

    #[tokio::test]
    async fn test_execute_delete_active() {
        let cmd = SessionCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        ctx.session_id = Some("active-session".to_string());
        let result = cmd.execute("delete active-session", &mut ctx).await;
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Cannot delete the active session"));
    }

    #[tokio::test]
    async fn test_execute_export_no_id() {
        let cmd = SessionCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("export", &mut ctx).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_execute_list() {
        let cmd = SessionCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("list", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(_) => {} // ok
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_size() {
        let cmd = SessionCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("size", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("Session Storage")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_cleanup_dry_run() {
        let cmd = SessionCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("cleanup", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(_) => {} // ok - either no candidates or dry run
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_tag_no_args() {
        let cmd = SessionCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("tag", &mut ctx).await;
        assert!(result.is_err());
    }
}
