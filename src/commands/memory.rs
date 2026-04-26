//! `/memory` command -- memory management
//!
//! View, add, and manage memory entries stored in .smartcode.md files.
//! Memory files provide persistent context that survives session boundaries.

use async_trait::async_trait;
use super::types::*;

/// Memory management command
pub struct MemoryCommand;

/// Memory entry type classification
#[derive(Debug, Clone, PartialEq)]
enum MemoryType {
    /// User preference or instruction
    User,
    /// Feedback from a previous session
    Feedback,
    /// Project-specific context
    Project,
    /// Reference information (links, docs)
    Reference,
    /// Unknown/unclassified
    Unknown,
}

impl MemoryType {
    fn label(&self) -> &'static str {
        match self {
            MemoryType::User => "user",
            MemoryType::Feedback => "feedback",
            MemoryType::Project => "project",
            MemoryType::Reference => "reference",
            MemoryType::Unknown => "unknown",
        }
    }

    fn from_tag(tag: &str) -> Self {
        match tag.to_lowercase().as_str() {
            "user" | "preference" | "pref" => MemoryType::User,
            "feedback" | "fb" => MemoryType::Feedback,
            "project" | "proj" => MemoryType::Project,
            "reference" | "ref" | "link" | "doc" => MemoryType::Reference,
            _ => MemoryType::Unknown,
        }
    }
}

impl std::fmt::Display for MemoryType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.label())
    }
}

/// A parsed memory entry
#[derive(Debug, Clone)]
struct MemoryEntry {
    /// The text content of the entry
    content: String,
    /// Classified type
    memory_type: MemoryType,
    /// Line number in the source file (1-indexed)
    line_number: usize,
    /// Source file path
    source_file: String,
    /// Whether the entry looks stale
    is_stale: bool,
}

impl MemoryEntry {
    fn format(&self) -> String {
        let stale_marker = if self.is_stale { " [STALE?]" } else { "" };
        format!(
            "  [{}] L{}: {}{}",
            self.memory_type.label(),
            self.line_number,
            self.content,
            stale_marker,
        )
    }

    fn matches_keyword(&self, keyword: &str) -> bool {
        let lower = keyword.to_lowercase();
        self.content.to_lowercase().contains(&lower)
    }

    fn matches_type(&self, filter: &MemoryType) -> bool {
        &self.memory_type == filter
    }
}

/// Memory file locations
#[derive(Debug, Clone)]
struct MemoryFile {
    path: std::path::PathBuf,
    scope: &'static str,
    exists: bool,
    line_count: usize,
    byte_size: u64,
}

impl MemoryFile {
    fn new(path: std::path::PathBuf, scope: &'static str) -> Self {
        let exists = path.exists();
        let (line_count, byte_size) = if exists {
            let content = std::fs::read_to_string(&path).unwrap_or_default();
            (content.lines().count(), content.len() as u64)
        } else {
            (0, 0)
        };
        Self {
            path,
            scope,
            exists,
            line_count,
            byte_size,
        }
    }

    fn format(&self) -> String {
        let status = if self.exists {
            format!("{} lines, {}", self.line_count, format_size(self.byte_size))
        } else {
            "not created".to_string()
        };
        format!(
            "  [{}] {}: {} ({})",
            if self.exists { "+" } else { " " },
            self.scope,
            self.path.display(),
            status,
        )
    }
}

/// Memory statistics
#[derive(Debug, Clone)]
struct MemoryStats {
    total_entries: usize,
    by_type: Vec<(MemoryType, usize)>,
    total_size_bytes: u64,
    stale_count: usize,
    file_count: usize,
    active_file_count: usize,
}

impl MemoryStats {
    fn format(&self) -> String {
        let mut lines = vec![
            "Memory Statistics".to_string(),
            "=".repeat(30),
            String::new(),
            format!("  Total entries:  {}", self.total_entries),
            format!("  Total size:     {}", format_size(self.total_size_bytes)),
            format!("  Memory files:   {} ({} active)", self.file_count, self.active_file_count),
            format!("  Stale entries:  {}", self.stale_count),
            String::new(),
            "  By type:".to_string(),
        ];

        for (mtype, count) in &self.by_type {
            lines.push(format!("    {:<12} {}", mtype.label(), count));
        }

        lines.join("\n")
    }
}

/// Format a byte size for display
fn format_size(bytes: u64) -> String {
    if bytes >= 1_000_000 {
        format!("{:.1}MB", bytes as f64 / 1_000_000.0)
    } else if bytes >= 1_000 {
        format!("{:.1}KB", bytes as f64 / 1_000.0)
    } else {
        format!("{}B", bytes)
    }
}

/// Classify a memory entry line by heuristic content analysis
fn classify_entry(line: &str) -> MemoryType {
    let lower = line.to_lowercase();

    // Check for explicit tags like [user], [project], etc.
    if lower.starts_with("[user]") || lower.starts_with("[pref") {
        return MemoryType::User;
    }
    if lower.starts_with("[feedback]") || lower.starts_with("[fb]") {
        return MemoryType::Feedback;
    }
    if lower.starts_with("[project]") || lower.starts_with("[proj]") {
        return MemoryType::Project;
    }
    if lower.starts_with("[ref") || lower.starts_with("[link]") || lower.starts_with("[doc]") {
        return MemoryType::Reference;
    }

    // Heuristic classification
    if lower.contains("prefer") || lower.contains("always ") || lower.contains("never ")
        || lower.contains("style:") || lower.contains("formatting:")
    {
        return MemoryType::User;
    }
    if lower.contains("http://") || lower.contains("https://") || lower.contains("see ")
        || lower.contains("docs:") || lower.contains("reference:")
    {
        return MemoryType::Reference;
    }
    if lower.contains("feedback:") || lower.contains("note:") || lower.contains("learned:")
        || lower.contains("remember:")
    {
        return MemoryType::Feedback;
    }
    if lower.contains("project") || lower.contains("codebase") || lower.contains("architecture")
        || lower.contains("stack:") || lower.contains("tech:")
    {
        return MemoryType::Project;
    }

    MemoryType::Unknown
}

/// Detect if a memory entry appears stale
fn detect_staleness(line: &str) -> bool {
    let lower = line.to_lowercase();

    // Entries with old dates
    if lower.contains("2022") || lower.contains("2021") || lower.contains("2020") {
        return true;
    }

    // Entries mentioning removed/deprecated things
    if lower.contains("deprecated") || lower.contains("removed") || lower.contains("no longer") {
        return true;
    }

    // Entries marked as temporary
    if lower.contains("todo:") || lower.contains("temporary") || lower.contains("temp:") {
        return true;
    }

    false
}

/// Parse memory entries from file content
fn parse_memory_entries(content: &str, source_file: &str) -> Vec<MemoryEntry> {
    let mut entries = Vec::new();

    for (idx, line) in content.lines().enumerate() {
        let trimmed = line.trim();
        // Skip empty lines and markdown headers
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }

        // Strip leading "- " for bullet entries
        let text = if trimmed.starts_with("- ") {
            &trimmed[2..]
        } else {
            trimmed
        };

        if text.is_empty() {
            continue;
        }

        let memory_type = classify_entry(text);
        let is_stale = detect_staleness(text);

        entries.push(MemoryEntry {
            content: text.to_string(),
            memory_type,
            line_number: idx + 1,
            source_file: source_file.to_string(),
            is_stale,
        });
    }

    entries
}

/// Collect all memory entries from all discovered memory files
fn collect_all_entries(cwd: &str) -> Vec<MemoryEntry> {
    let files = discover_memory_files(cwd);
    let mut all_entries = Vec::new();

    for f in &files {
        if f.exists {
            if let Ok(content) = std::fs::read_to_string(&f.path) {
                let entries = parse_memory_entries(&content, &f.path.to_string_lossy());
                all_entries.extend(entries);
            }
        }
    }

    all_entries
}

/// Compute memory statistics
fn compute_stats(cwd: &str) -> MemoryStats {
    let files = discover_memory_files(cwd);
    let entries = collect_all_entries(cwd);

    let total_size: u64 = files.iter().filter(|f| f.exists).map(|f| f.byte_size).sum();
    let stale_count = entries.iter().filter(|e| e.is_stale).count();

    let mut type_counts = std::collections::HashMap::new();
    for entry in &entries {
        *type_counts.entry(entry.memory_type.label().to_string()).or_insert(0usize) += 1;
    }

    let by_type = vec![
        (MemoryType::User, *type_counts.get("user").unwrap_or(&0)),
        (MemoryType::Feedback, *type_counts.get("feedback").unwrap_or(&0)),
        (MemoryType::Project, *type_counts.get("project").unwrap_or(&0)),
        (MemoryType::Reference, *type_counts.get("reference").unwrap_or(&0)),
        (MemoryType::Unknown, *type_counts.get("unknown").unwrap_or(&0)),
    ];

    MemoryStats {
        total_entries: entries.len(),
        by_type,
        total_size_bytes: total_size,
        stale_count,
        file_count: files.len(),
        active_file_count: files.iter().filter(|f| f.exists).count(),
    }
}

/// Discover all memory file locations
fn discover_memory_files(cwd: &str) -> Vec<MemoryFile> {
    let mut files = Vec::new();

    // Global memory file: ~/.smartcode.md
    if let Some(home) = dirs::home_dir() {
        files.push(MemoryFile::new(home.join(".smartcode.md"), "Global"));
    }

    // Config directory memory: ~/.config/smart-code/SMARTCODE.md
    if let Some(config) = dirs::config_dir() {
        files.push(MemoryFile::new(
            config.join("smart-code").join("SMARTCODE.md"),
            "Config",
        ));
    }

    // Project-level memory: <cwd>/.smartcode.md
    let project_path = std::path::Path::new(cwd).join(".smartcode.md");
    files.push(MemoryFile::new(project_path, "Project"));

    // Project subdirectory: <cwd>/SMARTCODE.md
    let project_smartcode = std::path::Path::new(cwd).join("SMARTCODE.md");
    files.push(MemoryFile::new(project_smartcode, "Project (alt)"));

    files
}

/// Read memory content from a file
fn read_memory(path: &std::path::Path) -> Result<String, String> {
    std::fs::read_to_string(path)
        .map_err(|e| format!("Could not read {}: {}", path.display(), e))
}

/// Append a memory entry to a file
fn append_memory(path: &std::path::Path, entry: &str) -> Result<(), String> {
    // Ensure parent directory exists
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Could not create directory: {}", e))?;
    }

    let existing = std::fs::read_to_string(path).unwrap_or_default();
    let separator = if existing.is_empty() || existing.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    let content = format!("{}{}- {}\n", existing, separator, entry);
    std::fs::write(path, content)
        .map_err(|e| format!("Could not write to {}: {}", path.display(), e))
}

/// Delete a memory entry by line number from a file
fn delete_memory_entry(path: &std::path::Path, line_number: usize) -> Result<String, String> {
    let content = std::fs::read_to_string(path)
        .map_err(|e| format!("Could not read {}: {}", path.display(), e))?;

    let lines: Vec<&str> = content.lines().collect();
    if line_number == 0 || line_number > lines.len() {
        return Err(format!(
            "Line number {} is out of range (file has {} lines).",
            line_number,
            lines.len()
        ));
    }

    let removed = lines[line_number - 1].to_string();
    let new_lines: Vec<&str> = lines.iter().enumerate()
        .filter(|(i, _)| *i != line_number - 1)
        .map(|(_, l)| *l)
        .collect();
    let new_content = new_lines.join("\n") + "\n";
    std::fs::write(path, new_content)
        .map_err(|e| format!("Could not write to {}: {}", path.display(), e))?;

    Ok(removed)
}

/// Generate a MEMORY.md index file content
fn generate_memory_index(cwd: &str) -> String {
    let entries = collect_all_entries(cwd);
    let stats = compute_stats(cwd);

    let mut lines = vec![
        "# Memory Index".to_string(),
        String::new(),
        format!("Generated at: {}", chrono::Utc::now().format("%Y-%m-%d %H:%M:%S UTC")),
        format!("Total entries: {}", stats.total_entries),
        format!("Total size: {}", format_size(stats.total_size_bytes)),
        String::new(),
    ];

    // Group by type
    for (mtype, _count) in &stats.by_type {
        let typed_entries: Vec<&MemoryEntry> = entries.iter()
            .filter(|e| &e.memory_type == mtype)
            .collect();

        if typed_entries.is_empty() {
            continue;
        }

        lines.push(format!("## {}", mtype.label().to_uppercase()));
        lines.push(String::new());
        for entry in &typed_entries {
            let stale = if entry.is_stale { " (stale?)" } else { "" };
            lines.push(format!("- {}{}", entry.content, stale));
        }
        lines.push(String::new());
    }

    if stats.stale_count > 0 {
        lines.push(format!("---\nNote: {} entries may be stale. Review and clean up as needed.", stats.stale_count));
    }

    lines.join("\n")
}

impl MemoryCommand {
    /// Return command metadata
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "memory",
            aliases: &["mem"],
            description: "View or manage memory entries",
            usage: "/memory [show|add <text>|delete <line>|search <keyword>|stats|files|index|edit|clear]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }

    /// Build the memory file listing
    fn format_files(cwd: &str) -> String {
        let files = discover_memory_files(cwd);
        let mut lines = vec![
            "Memory Files".to_string(),
            "=".repeat(30),
            String::new(),
        ];

        for f in &files {
            lines.push(f.format());
        }

        let active_count = files.iter().filter(|f| f.exists).count();
        lines.push(String::new());
        lines.push(format!("{} memory file(s) active.", active_count));
        lines.push(String::new());
        lines.push("Memory files provide persistent context across sessions.".to_string());
        lines.push("Learn more: https://docs.smartcode.dev/memory".to_string());

        lines.join("\n")
    }

    /// Show memory content from all active files
    fn show_memory(cwd: &str, type_filter: Option<&str>) -> String {
        let files = discover_memory_files(cwd);
        let active: Vec<&MemoryFile> = files.iter().filter(|f| f.exists).collect();

        if active.is_empty() {
            return "No memory files found.\n\n\
                    Memory files store persistent context. Create one with:\n\
                    /memory add <text to remember>\n\n\
                    Or create a .smartcode.md file manually in your project directory."
                .to_string();
        }

        let filter_type = type_filter.map(MemoryType::from_tag);

        let mut lines = vec![
            "Memory Contents".to_string(),
            "=".repeat(30),
        ];

        if let Some(ft) = &filter_type {
            lines.push(format!("Filter: type={}", ft.label()));
        }

        for f in &active {
            lines.push(String::new());
            lines.push(format!("[{}] {}:", f.scope, f.path.display()));
            match read_memory(&f.path) {
                Ok(content) => {
                    let entries = parse_memory_entries(&content, &f.path.to_string_lossy());
                    let filtered: Vec<&MemoryEntry> = if let Some(ft) = &filter_type {
                        entries.iter().filter(|e| e.matches_type(ft)).collect()
                    } else {
                        entries.iter().collect()
                    };

                    if filtered.is_empty() {
                        lines.push("  (no matching entries)".to_string());
                    } else {
                        for entry in filtered.iter().take(50) {
                            lines.push(entry.format());
                        }
                        if filtered.len() > 50 {
                            lines.push("  ... (truncated)".to_string());
                        }
                    }
                }
                Err(e) => lines.push(format!("  Error: {}", e)),
            }
        }

        lines.join("\n")
    }

    /// Search memories by keyword
    fn search_memory(cwd: &str, keyword: &str) -> String {
        let entries = collect_all_entries(cwd);
        let matches: Vec<&MemoryEntry> = entries.iter()
            .filter(|e| e.matches_keyword(keyword))
            .collect();

        if matches.is_empty() {
            return format!("No memory entries matching '{}'.", keyword);
        }

        let mut lines = vec![
            format!("Search results for '{}' ({} matches):", keyword, matches.len()),
            "=".repeat(30),
            String::new(),
        ];

        for entry in &matches {
            lines.push(format!("  [{}] {} (L{} in {})",
                entry.memory_type.label(),
                entry.content,
                entry.line_number,
                entry.source_file,
            ));
        }

        lines.join("\n")
    }
}

#[async_trait]
impl CommandHandler for MemoryCommand {
    async fn execute(&self, args: &str, ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let args = args.trim();
        let parts: Vec<&str> = args.splitn(2, ' ').collect();
        let subcmd = parts.first().map(|s| *s).unwrap_or("");
        let rest = parts.get(1).map(|s| s.trim()).unwrap_or("");

        match subcmd {
            "" | "show" => {
                let type_filter = if rest.starts_with("--type=") || rest.starts_with("-t=") {
                    Some(rest.split('=').nth(1).unwrap_or(""))
                } else if rest.is_empty() {
                    None
                } else {
                    None
                };
                Ok(CommandResult::Message(Self::show_memory(&ctx.cwd, type_filter)))
            }
            "files" | "list" => {
                Ok(CommandResult::Message(Self::format_files(&ctx.cwd)))
            }
            "add" => {
                if rest.is_empty() {
                    return Err("Usage: /memory add <text to remember>".to_string());
                }
                // Add to project-level memory file
                let memory_path = std::path::Path::new(&ctx.cwd).join(".smartcode.md");
                match append_memory(&memory_path, rest) {
                    Ok(_) => Ok(CommandResult::Message(format!(
                        "Added memory entry: {}\nFile: {}",
                        rest,
                        memory_path.display()
                    ))),
                    Err(e) => Err(format!("Failed to add memory: {}", e)),
                }
            }
            "delete" | "rm" => {
                if rest.is_empty() {
                    return Err("Usage: /memory delete <line_number>\n\
                                Use /memory show to see line numbers.".to_string());
                }
                let line_num: usize = rest.parse()
                    .map_err(|_| "Please provide a valid line number.".to_string())?;
                let memory_path = std::path::Path::new(&ctx.cwd).join(".smartcode.md");
                match delete_memory_entry(&memory_path, line_num) {
                    Ok(removed) => Ok(CommandResult::Message(format!(
                        "Deleted memory entry at line {}:\n  {}\nFile: {}",
                        line_num,
                        removed.trim(),
                        memory_path.display()
                    ))),
                    Err(e) => Err(format!("Failed to delete: {}", e)),
                }
            }
            "search" | "find" => {
                if rest.is_empty() {
                    return Err("Usage: /memory search <keyword>".to_string());
                }
                Ok(CommandResult::Message(Self::search_memory(&ctx.cwd, rest)))
            }
            "stats" => {
                let stats = compute_stats(&ctx.cwd);
                Ok(CommandResult::Message(stats.format()))
            }
            "index" => {
                let index_content = generate_memory_index(&ctx.cwd);
                let index_path = std::path::Path::new(&ctx.cwd).join("MEMORY.md");
                match std::fs::write(&index_path, &index_content) {
                    Ok(_) => Ok(CommandResult::Message(format!(
                        "Memory index generated at: {}\n\n{}",
                        index_path.display(),
                        index_content,
                    ))),
                    Err(e) => {
                        // If can't write, just display it
                        Ok(CommandResult::Message(format!(
                            "Could not write index file ({}). Displaying instead:\n\n{}",
                            e, index_content,
                        )))
                    }
                }
            }
            "stale" => {
                let entries = collect_all_entries(&ctx.cwd);
                let stale: Vec<&MemoryEntry> = entries.iter().filter(|e| e.is_stale).collect();

                if stale.is_empty() {
                    return Ok(CommandResult::Message(
                        "No stale memory entries detected.".to_string()
                    ));
                }

                let mut lines = vec![
                    format!("Stale Memory Entries ({} found):", stale.len()),
                    "=".repeat(30),
                    String::new(),
                    "These entries may be outdated. Review and clean up as needed.".to_string(),
                    String::new(),
                ];

                for entry in &stale {
                    lines.push(entry.format());
                }

                lines.push(String::new());
                lines.push("Use /memory delete <line> to remove stale entries.".to_string());

                Ok(CommandResult::Message(lines.join("\n")))
            }
            "edit" => {
                let editor = std::env::var("EDITOR")
                    .or_else(|_| std::env::var("VISUAL"))
                    .unwrap_or_else(|_| "nano".to_string());
                let memory_path = std::path::Path::new(&ctx.cwd).join(".smartcode.md");
                Ok(CommandResult::Message(format!(
                    "To edit memory, run:\n  {} {}\n\n\
                     Or use /memory add <text> to append entries.\n\
                     Set $EDITOR or $VISUAL to choose your editor.",
                    editor,
                    memory_path.display(),
                )))
            }
            "clear" => {
                let memory_path = std::path::Path::new(&ctx.cwd).join(".smartcode.md");
                if memory_path.exists() {
                    Ok(CommandResult::Message(format!(
                        "To clear project memory, delete or empty: {}\n\
                         This action is irreversible.",
                        memory_path.display()
                    )))
                } else {
                    Ok(CommandResult::Message(
                        "No project memory file exists. Nothing to clear.".to_string(),
                    ))
                }
            }
            _ => {
                // Treat unknown subcommand as text to add
                let text = args;
                let memory_path = std::path::Path::new(&ctx.cwd).join(".smartcode.md");
                match append_memory(&memory_path, text) {
                    Ok(_) => Ok(CommandResult::Message(format!(
                        "Added memory entry: {}\nFile: {}",
                        text,
                        memory_path.display()
                    ))),
                    Err(e) => Err(format!("Failed to add memory: {}", e)),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = MemoryCommand::meta();
        assert_eq!(meta.name, "memory");
        assert!(meta.aliases.contains(&"mem"));
    }

    #[test]
    fn test_memory_type_label() {
        assert_eq!(MemoryType::User.label(), "user");
        assert_eq!(MemoryType::Feedback.label(), "feedback");
        assert_eq!(MemoryType::Project.label(), "project");
        assert_eq!(MemoryType::Reference.label(), "reference");
        assert_eq!(MemoryType::Unknown.label(), "unknown");
    }

    #[test]
    fn test_memory_type_from_tag() {
        assert_eq!(MemoryType::from_tag("user"), MemoryType::User);
        assert_eq!(MemoryType::from_tag("pref"), MemoryType::User);
        assert_eq!(MemoryType::from_tag("feedback"), MemoryType::Feedback);
        assert_eq!(MemoryType::from_tag("fb"), MemoryType::Feedback);
        assert_eq!(MemoryType::from_tag("project"), MemoryType::Project);
        assert_eq!(MemoryType::from_tag("ref"), MemoryType::Reference);
        assert_eq!(MemoryType::from_tag("link"), MemoryType::Reference);
        assert_eq!(MemoryType::from_tag("xyz"), MemoryType::Unknown);
    }

    #[test]
    fn test_memory_type_display() {
        assert_eq!(format!("{}", MemoryType::User), "user");
        assert_eq!(format!("{}", MemoryType::Reference), "reference");
    }

    #[test]
    fn test_classify_entry_explicit_tags() {
        assert_eq!(classify_entry("[user] prefer tabs"), MemoryType::User);
        assert_eq!(classify_entry("[feedback] code was good"), MemoryType::Feedback);
        assert_eq!(classify_entry("[project] uses React"), MemoryType::Project);
        assert_eq!(classify_entry("[ref] https://docs.rs"), MemoryType::Reference);
    }

    #[test]
    fn test_classify_entry_heuristic() {
        assert_eq!(classify_entry("Always use snake_case"), MemoryType::User);
        assert_eq!(classify_entry("prefer TypeScript"), MemoryType::User);
        assert_eq!(classify_entry("https://example.com/docs"), MemoryType::Reference);
        assert_eq!(classify_entry("feedback: good work on the API"), MemoryType::Feedback);
        assert_eq!(classify_entry("the project uses a microservice architecture"), MemoryType::Project);
        assert_eq!(classify_entry("just some random text"), MemoryType::Unknown);
    }

    #[test]
    fn test_detect_staleness() {
        assert!(detect_staleness("Updated in 2021"));
        assert!(detect_staleness("This API is deprecated"));
        assert!(detect_staleness("TODO: fix this later"));
        assert!(detect_staleness("temporary workaround"));
        assert!(!detect_staleness("Important coding preference"));
    }

    #[test]
    fn test_parse_memory_entries() {
        let content = "# Project Memory\n\n- Always use tabs\n- https://docs.rs\n\n- deprecated old API\n";
        let entries = parse_memory_entries(content, "/test/.smartcode.md");
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].content, "Always use tabs");
        assert_eq!(entries[0].memory_type, MemoryType::User);
        assert_eq!(entries[1].content, "https://docs.rs");
        assert_eq!(entries[1].memory_type, MemoryType::Reference);
        assert!(entries[2].is_stale);
    }

    #[test]
    fn test_parse_memory_entries_empty() {
        let entries = parse_memory_entries("", "/test/.smartcode.md");
        assert!(entries.is_empty());

        let entries2 = parse_memory_entries("# Just a header\n\n", "/test/.smartcode.md");
        assert!(entries2.is_empty());
    }

    #[test]
    fn test_memory_entry_matches_keyword() {
        let entry = MemoryEntry {
            content: "Always use TypeScript".to_string(),
            memory_type: MemoryType::User,
            line_number: 1,
            source_file: "/test".to_string(),
            is_stale: false,
        };
        assert!(entry.matches_keyword("typescript"));
        assert!(entry.matches_keyword("TypeScript"));
        assert!(!entry.matches_keyword("python"));
    }

    #[test]
    fn test_memory_entry_matches_type() {
        let entry = MemoryEntry {
            content: "test".to_string(),
            memory_type: MemoryType::User,
            line_number: 1,
            source_file: "/test".to_string(),
            is_stale: false,
        };
        assert!(entry.matches_type(&MemoryType::User));
        assert!(!entry.matches_type(&MemoryType::Project));
    }

    #[test]
    fn test_memory_entry_format() {
        let entry = MemoryEntry {
            content: "Always use tabs".to_string(),
            memory_type: MemoryType::User,
            line_number: 3,
            source_file: "/test/.smartcode.md".to_string(),
            is_stale: false,
        };
        let formatted = entry.format();
        assert!(formatted.contains("[user]"));
        assert!(formatted.contains("L3"));
        assert!(formatted.contains("Always use tabs"));
        assert!(!formatted.contains("STALE"));
    }

    #[test]
    fn test_memory_entry_format_stale() {
        let entry = MemoryEntry {
            content: "deprecated stuff".to_string(),
            memory_type: MemoryType::Unknown,
            line_number: 1,
            source_file: "/test".to_string(),
            is_stale: true,
        };
        let formatted = entry.format();
        assert!(formatted.contains("[STALE?]"));
    }

    #[test]
    fn test_memory_file_new_nonexistent() {
        let mf = MemoryFile::new(std::path::PathBuf::from("/nonexistent/path.md"), "test");
        assert!(!mf.exists);
        assert_eq!(mf.line_count, 0);
        assert_eq!(mf.byte_size, 0);
    }

    #[test]
    fn test_memory_file_format() {
        let mf = MemoryFile {
            path: std::path::PathBuf::from("/test.md"),
            scope: "Global",
            exists: true,
            line_count: 5,
            byte_size: 1500,
        };
        let formatted = mf.format();
        assert!(formatted.contains("[+]"));
        assert!(formatted.contains("Global"));
        assert!(formatted.contains("5 lines"));
        assert!(formatted.contains("1.5KB"));
    }

    #[test]
    fn test_memory_file_format_not_exists() {
        let mf = MemoryFile {
            path: std::path::PathBuf::from("/test.md"),
            scope: "Project",
            exists: false,
            line_count: 0,
            byte_size: 0,
        };
        let formatted = mf.format();
        assert!(formatted.contains("[ ]"));
        assert!(formatted.contains("not created"));
    }

    #[test]
    fn test_format_size() {
        assert_eq!(format_size(500), "500B");
        assert_eq!(format_size(1500), "1.5KB");
        assert_eq!(format_size(1_500_000), "1.5MB");
    }

    #[test]
    fn test_memory_stats_format() {
        let stats = MemoryStats {
            total_entries: 10,
            by_type: vec![
                (MemoryType::User, 4),
                (MemoryType::Project, 3),
                (MemoryType::Unknown, 3),
            ],
            total_size_bytes: 5000,
            stale_count: 2,
            file_count: 4,
            active_file_count: 2,
        };
        let formatted = stats.format();
        assert!(formatted.contains("Memory Statistics"));
        assert!(formatted.contains("10"));
        assert!(formatted.contains("5.0KB"));
        assert!(formatted.contains("Stale entries:  2"));
    }

    #[test]
    fn test_discover_memory_files() {
        let files = discover_memory_files("/tmp");
        assert!(files.len() >= 2); // At least project and project-alt
    }

    #[test]
    fn test_format_files() {
        let output = MemoryCommand::format_files("/tmp");
        assert!(output.contains("Memory Files"));
        assert!(output.contains("Project"));
    }

    #[test]
    fn test_generate_memory_index() {
        let index = generate_memory_index("/tmp/nonexistent_project_12345");
        assert!(index.contains("# Memory Index"));
        assert!(index.contains("Total entries:"));
    }

    #[tokio::test]
    async fn test_execute_show() {
        let cmd = MemoryCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(_) => {} // ok
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_files() {
        let cmd = MemoryCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("files", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("Memory Files")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_add_empty() {
        let cmd = MemoryCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("add", &mut ctx).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_execute_search_empty() {
        let cmd = MemoryCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("search", &mut ctx).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_execute_delete_empty() {
        let cmd = MemoryCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("delete", &mut ctx).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_execute_delete_invalid_number() {
        let cmd = MemoryCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("delete abc", &mut ctx).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_execute_stats() {
        let cmd = MemoryCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("stats", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("Memory Statistics")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_edit() {
        let cmd = MemoryCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("edit", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("edit")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_stale() {
        let cmd = MemoryCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("stale", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(_) => {} // ok
            _ => panic!("Expected Message"),
        }
    }
}
