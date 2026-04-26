//! File-level memory directory management.
//!
//! Manages a directory of memory files stored as markdown with YAML frontmatter.
//! Provides CRUD operations, MEMORY.md index generation, staleness detection,
//! deduplication, and metadata management.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::MemoryKind;

// ── Memory type for file-level entries ──

/// The type of a memory file entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MemoryFileType {
    User,
    Feedback,
    Project,
    Reference,
}

impl MemoryFileType {
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "user" => Some(Self::User),
            "feedback" => Some(Self::Feedback),
            "project" => Some(Self::Project),
            "reference" => Some(Self::Reference),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Feedback => "feedback",
            Self::Project => "project",
            Self::Reference => "reference",
        }
    }

    pub fn all() -> &'static [MemoryFileType] {
        &[Self::User, Self::Feedback, Self::Project, Self::Reference]
    }

    /// Convert to MemoryKind from the parent module.
    pub fn to_memory_kind(&self) -> MemoryKind {
        match self {
            Self::User => MemoryKind::User,
            Self::Feedback => MemoryKind::Feedback,
            Self::Project => MemoryKind::Project,
            Self::Reference => MemoryKind::Reference,
        }
    }
}

// ── Frontmatter ──

/// Parsed YAML frontmatter from a memory file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frontmatter {
    pub name: String,
    pub description: String,
    pub memory_type: MemoryFileType,
    pub tags: Vec<String>,
    pub created_at: u64,
    pub modified_at: u64,
}

impl Frontmatter {
    /// Serialize frontmatter to YAML-like string.
    pub fn to_yaml(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("name: {}\n", self.name));
        out.push_str(&format!("description: {}\n", self.description));
        out.push_str(&format!("type: {}\n", self.memory_type.as_str()));
        if !self.tags.is_empty() {
            out.push_str(&format!("tags: {}\n", self.tags.join(", ")));
        }
        out.push_str(&format!("created_at: {}\n", self.created_at));
        out.push_str(&format!("modified_at: {}\n", self.modified_at));
        out
    }

    /// Parse frontmatter from a YAML-like string block (without the --- delimiters).
    pub fn from_yaml(yaml: &str) -> Option<Self> {
        let mut name = String::new();
        let mut description = String::new();
        let mut memory_type_str = String::new();
        let mut tags = Vec::new();
        let mut created_at: u64 = 0;
        let mut modified_at: u64 = 0;

        for line in yaml.lines() {
            let line = line.trim();
            if let Some(val) = line.strip_prefix("name:") {
                name = val.trim().to_string();
            } else if let Some(val) = line.strip_prefix("description:") {
                description = val.trim().to_string();
            } else if let Some(val) = line.strip_prefix("type:") {
                memory_type_str = val.trim().to_string();
            } else if let Some(val) = line.strip_prefix("tags:") {
                tags = val.trim().split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
            } else if let Some(val) = line.strip_prefix("created_at:") {
                created_at = val.trim().parse().unwrap_or(0);
            } else if let Some(val) = line.strip_prefix("modified_at:") {
                modified_at = val.trim().parse().unwrap_or(0);
            }
        }

        if name.is_empty() {
            return None;
        }

        let memory_type = MemoryFileType::from_str(&memory_type_str).unwrap_or(MemoryFileType::Reference);

        Some(Frontmatter {
            name,
            description,
            memory_type,
            tags,
            created_at,
            modified_at,
        })
    }
}

// ── Memory file entry ──

/// A single file-based memory entry with frontmatter and body content.
#[derive(Debug, Clone)]
pub struct MemoryFile {
    pub frontmatter: Frontmatter,
    pub content: String,
    pub file_path: PathBuf,
}

impl MemoryFile {
    /// Serialize to full markdown file content with frontmatter.
    pub fn to_markdown(&self) -> String {
        format!("---\n{}---\n\n{}", self.frontmatter.to_yaml(), self.content)
    }

    /// Parse a markdown file with frontmatter.
    pub fn from_markdown(raw: &str, file_path: PathBuf) -> Option<Self> {
        let (fm_str, body) = parse_frontmatter_block(raw)?;
        let frontmatter = Frontmatter::from_yaml(&fm_str)?;
        Some(MemoryFile {
            frontmatter,
            content: body,
            file_path,
        })
    }

    /// Whether this entry is stale given a threshold in seconds.
    pub fn is_stale(&self, now: u64, threshold_secs: u64) -> bool {
        now.saturating_sub(self.frontmatter.modified_at) > threshold_secs
    }

    /// Total size in bytes (approximate: frontmatter + content).
    pub fn size_bytes(&self) -> usize {
        self.to_markdown().len()
    }
}

/// Parse the frontmatter block and body from a raw markdown string.
/// Returns (frontmatter_yaml, body) if found.
pub fn parse_frontmatter_block(raw: &str) -> Option<(String, String)> {
    let trimmed = raw.trim();
    if !trimmed.starts_with("---") {
        return None;
    }
    let after_first = &trimmed[3..];
    let end_idx = after_first.find("---")?;
    let fm = after_first[..end_idx].to_string();
    let body = after_first[end_idx + 3..].trim().to_string();
    Some((fm, body))
}

// ── File metadata ──

/// Lightweight metadata about a memory file (without full content).
#[derive(Debug, Clone)]
pub struct MemoryFileMeta {
    pub name: String,
    pub description: String,
    pub memory_type: MemoryFileType,
    pub tags: Vec<String>,
    pub created_at: u64,
    pub modified_at: u64,
    pub file_path: PathBuf,
    pub size_bytes: usize,
}

// ── MEMORY.md index ──

/// Generates and parses MEMORY.md index files.
pub struct MemdirIndex;

impl MemdirIndex {
    /// Generate MEMORY.md content from a list of metadata entries.
    pub fn generate(entries: &[MemoryFileMeta]) -> String {
        let mut content = String::from("# Memory Index\n\n");
        content.push_str(&format!("Total entries: {}\n\n", entries.len()));
        content.push_str("| Name | Type | Description | Tags | Modified |\n");
        content.push_str("|------|------|-------------|------|----------|\n");

        for entry in entries {
            let tags_str = entry.tags.join(", ");
            content.push_str(&format!(
                "| {} | {} | {} | {} | {} |\n",
                entry.name,
                entry.memory_type.as_str(),
                entry.description,
                tags_str,
                entry.modified_at,
            ));
        }
        content
    }

    /// Parse a MEMORY.md index file into a list of (name, type, description).
    pub fn parse(content: &str) -> Vec<(String, String, String)> {
        let mut results = Vec::new();
        let mut in_table = false;

        for line in content.lines() {
            let line = line.trim();
            if line.starts_with("|------") || line.starts_with("| Name") {
                in_table = true;
                continue;
            }
            if !in_table || !line.starts_with('|') {
                continue;
            }
            let cols: Vec<&str> = line.split('|').collect();
            // cols[0] is empty before first |, cols[1] is name, etc.
            if cols.len() >= 4 {
                let name = cols[1].trim().to_string();
                let mem_type = cols[2].trim().to_string();
                let desc = cols[3].trim().to_string();
                if !name.is_empty() {
                    results.push((name, mem_type, desc));
                }
            }
        }
        results
    }
}

// ── MemoryDir (in-memory representation of a directory) ──

/// Error type for MemoryDir operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MemoryDirError {
    NotFound(String),
    DuplicateName(String),
    EmptyName,
    EmptyContent,
    NameTooLong(usize),
    ContentTooLong(usize),
    InvalidType(String),
    MaxFilesExceeded(usize),
}

impl std::fmt::Display for MemoryDirError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound(name) => write!(f, "memory file not found: '{}'", name),
            Self::DuplicateName(name) => write!(f, "duplicate memory name: '{}'", name),
            Self::EmptyName => write!(f, "memory name cannot be empty"),
            Self::EmptyContent => write!(f, "memory content cannot be empty"),
            Self::NameTooLong(len) => write!(f, "memory name too long: {} chars (max 256)", len),
            Self::ContentTooLong(len) => write!(f, "memory content too long: {} chars (max 100000)", len),
            Self::InvalidType(t) => write!(f, "invalid memory type: '{}'", t),
            Self::MaxFilesExceeded(max) => write!(f, "maximum files exceeded: {}", max),
        }
    }
}

/// Manages a directory of memory files in-memory.
/// Provides CRUD, deduplication, staleness detection, and index generation.
pub struct MemoryDir {
    base_dir: PathBuf,
    files: Vec<MemoryFile>,
    max_files: usize,
    max_name_len: usize,
    max_content_len: usize,
    stale_threshold_secs: u64,
}

impl MemoryDir {
    /// Create a new MemoryDir for the given base directory.
    pub fn new(base_dir: PathBuf) -> Self {
        Self {
            base_dir,
            files: Vec::new(),
            max_files: 200,
            max_name_len: 256,
            max_content_len: 100_000,
            stale_threshold_secs: 86400 * 90, // 90 days
        }
    }

    /// Set the maximum number of files allowed.
    pub fn with_max_files(mut self, max: usize) -> Self {
        self.max_files = max;
        self
    }

    /// Set the staleness threshold in seconds.
    pub fn with_stale_threshold(mut self, secs: u64) -> Self {
        self.stale_threshold_secs = secs;
        self
    }

    /// Get the base directory path.
    pub fn base_dir(&self) -> &Path {
        &self.base_dir
    }

    /// Get all loaded files.
    pub fn files(&self) -> &[MemoryFile] {
        &self.files
    }

    /// Get count of loaded files.
    pub fn count(&self) -> usize {
        self.files.len()
    }

    // ── Validation ──

    fn validate_name(&self, name: &str) -> Result<(), MemoryDirError> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(MemoryDirError::EmptyName);
        }
        if trimmed.len() > self.max_name_len {
            return Err(MemoryDirError::NameTooLong(trimmed.len()));
        }
        Ok(())
    }

    fn validate_content(&self, content: &str) -> Result<(), MemoryDirError> {
        if content.trim().is_empty() {
            return Err(MemoryDirError::EmptyContent);
        }
        if content.len() > self.max_content_len {
            return Err(MemoryDirError::ContentTooLong(content.len()));
        }
        Ok(())
    }

    // ── CRUD ──

    /// Create a new memory file entry.
    pub fn create(
        &mut self,
        name: &str,
        description: &str,
        content: &str,
        memory_type: &str,
        now: u64,
    ) -> Result<(), MemoryDirError> {
        self.validate_name(name)?;
        self.validate_content(content)?;

        let ft = MemoryFileType::from_str(memory_type)
            .ok_or_else(|| MemoryDirError::InvalidType(memory_type.to_string()))?;

        // Check for duplicates
        let name_trimmed = name.trim();
        if self.files.iter().any(|f| f.frontmatter.name == name_trimmed) {
            return Err(MemoryDirError::DuplicateName(name_trimmed.to_string()));
        }

        if self.files.len() >= self.max_files {
            return Err(MemoryDirError::MaxFilesExceeded(self.max_files));
        }

        let file_path = self.base_dir.join(format!("{}.md", sanitize_filename(name_trimmed)));

        let file = MemoryFile {
            frontmatter: Frontmatter {
                name: name_trimmed.to_string(),
                description: description.to_string(),
                memory_type: ft,
                tags: Vec::new(),
                created_at: now,
                modified_at: now,
            },
            content: content.to_string(),
            file_path,
        };

        self.files.push(file);
        Ok(())
    }

    /// Read a memory file by name.
    pub fn read(&self, name: &str) -> Result<&MemoryFile, MemoryDirError> {
        self.files
            .iter()
            .find(|f| f.frontmatter.name == name)
            .ok_or_else(|| MemoryDirError::NotFound(name.to_string()))
    }

    /// Update the content of an existing memory file.
    pub fn update(
        &mut self,
        name: &str,
        content: &str,
        now: u64,
    ) -> Result<(), MemoryDirError> {
        self.validate_content(content)?;

        let file = self.files
            .iter_mut()
            .find(|f| f.frontmatter.name == name)
            .ok_or_else(|| MemoryDirError::NotFound(name.to_string()))?;

        file.content = content.to_string();
        file.frontmatter.modified_at = now;
        Ok(())
    }

    /// Update the description and tags of an existing entry.
    pub fn update_metadata(
        &mut self,
        name: &str,
        description: Option<&str>,
        tags: Option<Vec<String>>,
        now: u64,
    ) -> Result<(), MemoryDirError> {
        let file = self.files
            .iter_mut()
            .find(|f| f.frontmatter.name == name)
            .ok_or_else(|| MemoryDirError::NotFound(name.to_string()))?;

        if let Some(desc) = description {
            file.frontmatter.description = desc.to_string();
        }
        if let Some(t) = tags {
            file.frontmatter.tags = t;
        }
        file.frontmatter.modified_at = now;
        Ok(())
    }

    /// Delete a memory file by name. Returns true if found and removed.
    pub fn delete(&mut self, name: &str) -> bool {
        let before = self.files.len();
        self.files.retain(|f| f.frontmatter.name != name);
        self.files.len() < before
    }

    // ── Listing and queries ──

    /// List metadata for all loaded files.
    pub fn list_metadata(&self) -> Vec<MemoryFileMeta> {
        self.files.iter().map(|f| MemoryFileMeta {
            name: f.frontmatter.name.clone(),
            description: f.frontmatter.description.clone(),
            memory_type: f.frontmatter.memory_type,
            tags: f.frontmatter.tags.clone(),
            created_at: f.frontmatter.created_at,
            modified_at: f.frontmatter.modified_at,
            file_path: f.file_path.clone(),
            size_bytes: f.size_bytes(),
        }).collect()
    }

    /// Find files by type.
    pub fn find_by_type(&self, memory_type: MemoryFileType) -> Vec<&MemoryFile> {
        self.files.iter().filter(|f| f.frontmatter.memory_type == memory_type).collect()
    }

    /// Find files matching a tag.
    pub fn find_by_tag(&self, tag: &str) -> Vec<&MemoryFile> {
        let tag_lower = tag.to_lowercase();
        self.files.iter().filter(|f| {
            f.frontmatter.tags.iter().any(|t| t.to_lowercase() == tag_lower)
        }).collect()
    }

    // ── Staleness detection ──

    /// Find all stale entries (not modified within the threshold).
    pub fn stale_entries(&self, now: u64) -> Vec<&MemoryFile> {
        self.files.iter().filter(|f| f.is_stale(now, self.stale_threshold_secs)).collect()
    }

    /// Remove stale entries. Returns the number removed.
    pub fn cleanup_stale(&mut self, now: u64) -> usize {
        let threshold = self.stale_threshold_secs;
        let before = self.files.len();
        self.files.retain(|f| !f.is_stale(now, threshold));
        before - self.files.len()
    }

    // ── Deduplication ──

    /// Check if a name is a potential duplicate of an existing entry.
    /// Uses case-insensitive comparison and simple edit distance.
    pub fn check_duplicate(&self, name: &str, max_distance: usize) -> Option<&str> {
        let name_lower = name.to_lowercase();
        for f in &self.files {
            let existing_lower = f.frontmatter.name.to_lowercase();
            if existing_lower == name_lower {
                return Some(&f.frontmatter.name);
            }
            if super::search::edit_distance(&name_lower, &existing_lower) <= max_distance {
                return Some(&f.frontmatter.name);
            }
        }
        None
    }

    /// Find all entries that are similar to the given name within edit distance.
    pub fn find_similar_names(&self, name: &str, max_distance: usize) -> Vec<&str> {
        let name_lower = name.to_lowercase();
        self.files.iter()
            .filter(|f| {
                let existing_lower = f.frontmatter.name.to_lowercase();
                super::search::edit_distance(&name_lower, &existing_lower) <= max_distance
            })
            .map(|f| f.frontmatter.name.as_str())
            .collect()
    }

    // ── Index generation ──

    /// Generate MEMORY.md index content.
    pub fn generate_index(&self) -> String {
        let meta = self.list_metadata();
        MemdirIndex::generate(&meta)
    }

    // ── Statistics ──

    /// Get summary statistics about the memory directory.
    pub fn statistics(&self) -> MemoryDirStats {
        let mut by_type: HashMap<MemoryFileType, usize> = HashMap::new();
        let mut total_size: usize = 0;
        let mut oldest: Option<u64> = None;
        let mut newest: Option<u64> = None;

        for f in &self.files {
            *by_type.entry(f.frontmatter.memory_type).or_insert(0) += 1;
            total_size += f.size_bytes();
            let t = f.frontmatter.created_at;
            oldest = Some(oldest.map_or(t, |o: u64| o.min(t)));
            newest = Some(newest.map_or(t, |n: u64| n.max(t)));
        }

        MemoryDirStats {
            total_files: self.files.len(),
            files_by_type: by_type,
            total_size_bytes: total_size,
            oldest_entry_at: oldest,
            newest_entry_at: newest,
            capacity: self.max_files,
        }
    }

    /// Load files from pre-parsed markdown strings (for testing or batch import).
    pub fn load_from_strings(&mut self, items: Vec<(PathBuf, String)>) {
        for (path, raw) in items {
            if let Some(file) = MemoryFile::from_markdown(&raw, path) {
                self.files.push(file);
            }
        }
    }
}

/// Statistics about a memory directory.
#[derive(Debug, Clone)]
pub struct MemoryDirStats {
    pub total_files: usize,
    pub files_by_type: HashMap<MemoryFileType, usize>,
    pub total_size_bytes: usize,
    pub oldest_entry_at: Option<u64>,
    pub newest_entry_at: Option<u64>,
    pub capacity: usize,
}

/// Sanitize a name for use as a filename (replace non-alphanumeric with hyphens).
fn sanitize_filename(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect::<String>()
        .to_lowercase()
}

/// An entry in the memory directory (kept for backward compatibility).
#[derive(Debug, Clone)]
pub struct MemdirEntry {
    pub path: PathBuf,
    pub name: String,
    pub description: String,
    pub memory_type: String,
    pub content: String,
    pub created_at: u64,
    pub modified_at: u64,
}

/// Manages a directory of memory entries stored as markdown files
/// with YAML frontmatter (async filesystem version).
pub struct MemdirManager {
    base_dir: PathBuf,
    max_files: usize,
    max_file_size: usize,
}

impl MemdirManager {
    pub fn new(base_dir: PathBuf) -> Self {
        Self {
            base_dir,
            max_files: 100,
            max_file_size: 64 * 1024,
        }
    }

    pub async fn write_entry(&self, entry: &MemdirEntry) -> anyhow::Result<()> {
        tokio::fs::create_dir_all(&self.base_dir).await?;
        let file_path = self.base_dir.join(format!("{}.md", entry.name));
        let frontmatter = Self::format_frontmatter(entry);
        let full_content = format!("---\n{}---\n\n{}", frontmatter, entry.content);
        if full_content.len() > self.max_file_size {
            anyhow::bail!(
                "Entry '{}' exceeds max file size ({} > {})",
                entry.name, full_content.len(), self.max_file_size
            );
        }
        tokio::fs::write(&file_path, full_content).await?;
        Ok(())
    }

    pub async fn read_entry(&self, name: &str) -> anyhow::Result<MemdirEntry> {
        let file_path = self.base_dir.join(format!("{}.md", name));
        let raw = tokio::fs::read_to_string(&file_path).await?;
        let (parsed_name, description, memory_type, body) = Self::parse_frontmatter(&raw)
            .ok_or_else(|| anyhow::anyhow!("Failed to parse frontmatter for '{}'", name))?;
        let metadata = tokio::fs::metadata(&file_path).await?;
        let modified_at = metadata.modified().ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs()).unwrap_or(0);
        Ok(MemdirEntry {
            path: file_path, name: parsed_name, description, memory_type,
            content: body, created_at: modified_at, modified_at,
        })
    }

    pub async fn list_entries(&self) -> anyhow::Result<Vec<MemdirEntry>> {
        let mut entries = Vec::new();
        if !self.base_dir.exists() { return Ok(entries); }
        let mut dir = tokio::fs::read_dir(&self.base_dir).await?;
        let mut count = 0;
        while let Some(dir_entry) = dir.next_entry().await? {
            let path = dir_entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("md") { continue; }
            if path.file_name().and_then(|n| n.to_str()) == Some("MEMORY.md") { continue; }
            if count >= self.max_files { break; }
            let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("unknown").to_string();
            match self.read_entry(&name).await {
                Ok(entry) => { entries.push(entry); count += 1; }
                Err(_) => continue,
            }
        }
        Ok(entries)
    }

    pub async fn delete_entry(&self, name: &str) -> anyhow::Result<()> {
        let file_path = self.base_dir.join(format!("{}.md", name));
        tokio::fs::remove_file(&file_path).await?;
        Ok(())
    }

    pub async fn update_index(&self, entries: &[MemdirEntry]) -> anyhow::Result<()> {
        tokio::fs::create_dir_all(&self.base_dir).await?;
        let mut content = String::from("# Memory Index\n\n");
        content.push_str("| Name | Type | Description |\n");
        content.push_str("|------|------|-------------|\n");
        for entry in entries {
            content.push_str(&format!("| {} | {} | {} |\n", entry.name, entry.memory_type, entry.description));
        }
        let index_path = self.base_dir.join("MEMORY.md");
        tokio::fs::write(&index_path, content).await?;
        Ok(())
    }

    pub fn format_frontmatter(entry: &MemdirEntry) -> String {
        let mut fm = String::new();
        fm.push_str(&format!("name: {}\n", entry.name));
        fm.push_str(&format!("description: {}\n", entry.description));
        fm.push_str(&format!("type: {}\n", entry.memory_type));
        fm.push_str(&format!("created_at: {}\n", entry.created_at));
        fm.push_str(&format!("modified_at: {}\n", entry.modified_at));
        fm
    }

    pub fn parse_frontmatter(content: &str) -> Option<(String, String, String, String)> {
        let content = content.trim();
        if !content.starts_with("---") { return None; }
        let after_first = &content[3..];
        let end_idx = after_first.find("---")?;
        let frontmatter = &after_first[..end_idx];
        let body = after_first[end_idx + 3..].trim().to_string();
        let mut name = String::new();
        let mut description = String::new();
        let mut memory_type = String::new();
        for line in frontmatter.lines() {
            let line = line.trim();
            if let Some(val) = line.strip_prefix("name:") { name = val.trim().to_string(); }
            else if let Some(val) = line.strip_prefix("description:") { description = val.trim().to_string(); }
            else if let Some(val) = line.strip_prefix("type:") { memory_type = val.trim().to_string(); }
        }
        if name.is_empty() { return None; }
        Some((name, description, memory_type, body))
    }

    pub fn base_dir(&self) -> &Path { &self.base_dir }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── Frontmatter tests ──

    #[test]
    fn test_frontmatter_to_yaml() {
        let fm = Frontmatter {
            name: "test".to_string(),
            description: "A test entry".to_string(),
            memory_type: MemoryFileType::Project,
            tags: vec!["rust".to_string(), "setup".to_string()],
            created_at: 1000,
            modified_at: 2000,
        };
        let yaml = fm.to_yaml();
        assert!(yaml.contains("name: test"));
        assert!(yaml.contains("type: project"));
        assert!(yaml.contains("tags: rust, setup"));
        assert!(yaml.contains("created_at: 1000"));
        assert!(yaml.contains("modified_at: 2000"));
    }

    #[test]
    fn test_frontmatter_from_yaml() {
        let yaml = "name: my-note\ndescription: A note\ntype: user\ntags: a, b\ncreated_at: 100\nmodified_at: 200\n";
        let fm = Frontmatter::from_yaml(yaml).unwrap();
        assert_eq!(fm.name, "my-note");
        assert_eq!(fm.description, "A note");
        assert_eq!(fm.memory_type, MemoryFileType::User);
        assert_eq!(fm.tags, vec!["a", "b"]);
        assert_eq!(fm.created_at, 100);
        assert_eq!(fm.modified_at, 200);
    }

    #[test]
    fn test_frontmatter_from_yaml_missing_name() {
        let yaml = "description: A note\ntype: user\n";
        assert!(Frontmatter::from_yaml(yaml).is_none());
    }

    #[test]
    fn test_frontmatter_from_yaml_unknown_type_defaults_to_reference() {
        let yaml = "name: test\ntype: unknown\n";
        let fm = Frontmatter::from_yaml(yaml).unwrap();
        assert_eq!(fm.memory_type, MemoryFileType::Reference);
    }

    #[test]
    fn test_frontmatter_roundtrip() {
        let fm = Frontmatter {
            name: "roundtrip".to_string(),
            description: "Test roundtrip".to_string(),
            memory_type: MemoryFileType::Feedback,
            tags: vec!["tag1".to_string()],
            created_at: 500,
            modified_at: 600,
        };
        let yaml = fm.to_yaml();
        let parsed = Frontmatter::from_yaml(&yaml).unwrap();
        assert_eq!(fm, parsed);
    }

    // ── MemoryFile tests ──

    #[test]
    fn test_memory_file_to_markdown() {
        let file = MemoryFile {
            frontmatter: Frontmatter {
                name: "test".to_string(),
                description: "desc".to_string(),
                memory_type: MemoryFileType::Project,
                tags: vec![],
                created_at: 100,
                modified_at: 200,
            },
            content: "Hello world".to_string(),
            file_path: PathBuf::from("/tmp/test.md"),
        };
        let md = file.to_markdown();
        assert!(md.starts_with("---\n"));
        assert!(md.contains("Hello world"));
    }

    #[test]
    fn test_memory_file_from_markdown() {
        let raw = "---\nname: note1\ndescription: A note\ntype: user\ncreated_at: 1000\nmodified_at: 2000\n---\n\nBody content here";
        let file = MemoryFile::from_markdown(raw, PathBuf::from("/tmp/note1.md")).unwrap();
        assert_eq!(file.frontmatter.name, "note1");
        assert_eq!(file.content, "Body content here");
    }

    #[test]
    fn test_memory_file_from_markdown_invalid() {
        let raw = "No frontmatter here";
        assert!(MemoryFile::from_markdown(raw, PathBuf::from("/tmp/bad.md")).is_none());
    }

    #[test]
    fn test_memory_file_is_stale() {
        let file = MemoryFile {
            frontmatter: Frontmatter {
                name: "old".to_string(),
                description: String::new(),
                memory_type: MemoryFileType::Project,
                tags: vec![],
                created_at: 100,
                modified_at: 100,
            },
            content: "old content".to_string(),
            file_path: PathBuf::from("/tmp/old.md"),
        };
        assert!(file.is_stale(1000, 500));
        assert!(!file.is_stale(400, 500));
    }

    // ── MemoryDir CRUD tests ──

    #[test]
    fn test_memdir_create_and_read() {
        let mut dir = MemoryDir::new(PathBuf::from("/tmp/memdir"));
        dir.create("note1", "A note", "Hello world", "project", 1000).unwrap();
        assert_eq!(dir.count(), 1);
        let file = dir.read("note1").unwrap();
        assert_eq!(file.content, "Hello world");
        assert_eq!(file.frontmatter.memory_type, MemoryFileType::Project);
    }

    #[test]
    fn test_memdir_create_duplicate() {
        let mut dir = MemoryDir::new(PathBuf::from("/tmp/memdir"));
        dir.create("note1", "desc", "content", "project", 1000).unwrap();
        let result = dir.create("note1", "desc2", "content2", "project", 2000);
        assert_eq!(result, Err(MemoryDirError::DuplicateName("note1".to_string())));
    }

    #[test]
    fn test_memdir_create_empty_name() {
        let mut dir = MemoryDir::new(PathBuf::from("/tmp/memdir"));
        assert_eq!(dir.create("", "desc", "content", "project", 1000), Err(MemoryDirError::EmptyName));
    }

    #[test]
    fn test_memdir_create_empty_content() {
        let mut dir = MemoryDir::new(PathBuf::from("/tmp/memdir"));
        assert_eq!(dir.create("note", "desc", "  ", "project", 1000), Err(MemoryDirError::EmptyContent));
    }

    #[test]
    fn test_memdir_create_invalid_type() {
        let mut dir = MemoryDir::new(PathBuf::from("/tmp/memdir"));
        let result = dir.create("note", "desc", "content", "bogus", 1000);
        assert!(matches!(result, Err(MemoryDirError::InvalidType(_))));
    }

    #[test]
    fn test_memdir_update() {
        let mut dir = MemoryDir::new(PathBuf::from("/tmp/memdir"));
        dir.create("note1", "desc", "old content", "user", 1000).unwrap();
        dir.update("note1", "new content", 2000).unwrap();
        let file = dir.read("note1").unwrap();
        assert_eq!(file.content, "new content");
        assert_eq!(file.frontmatter.modified_at, 2000);
    }

    #[test]
    fn test_memdir_update_not_found() {
        let mut dir = MemoryDir::new(PathBuf::from("/tmp/memdir"));
        let result = dir.update("nonexistent", "content", 1000);
        assert!(matches!(result, Err(MemoryDirError::NotFound(_))));
    }

    #[test]
    fn test_memdir_delete() {
        let mut dir = MemoryDir::new(PathBuf::from("/tmp/memdir"));
        dir.create("note1", "desc", "content", "project", 1000).unwrap();
        assert!(dir.delete("note1"));
        assert_eq!(dir.count(), 0);
        assert!(!dir.delete("nonexistent"));
    }

    #[test]
    fn test_memdir_update_metadata() {
        let mut dir = MemoryDir::new(PathBuf::from("/tmp/memdir"));
        dir.create("note1", "old desc", "content", "project", 1000).unwrap();
        dir.update_metadata("note1", Some("new desc"), Some(vec!["tag1".to_string()]), 2000).unwrap();
        let file = dir.read("note1").unwrap();
        assert_eq!(file.frontmatter.description, "new desc");
        assert_eq!(file.frontmatter.tags, vec!["tag1"]);
    }

    #[test]
    fn test_memdir_find_by_type() {
        let mut dir = MemoryDir::new(PathBuf::from("/tmp/memdir"));
        dir.create("n1", "d", "c", "project", 1000).unwrap();
        dir.create("n2", "d", "c", "user", 1000).unwrap();
        dir.create("n3", "d", "c", "project", 1000).unwrap();
        assert_eq!(dir.find_by_type(MemoryFileType::Project).len(), 2);
        assert_eq!(dir.find_by_type(MemoryFileType::User).len(), 1);
    }

    #[test]
    fn test_memdir_find_by_tag() {
        let mut dir = MemoryDir::new(PathBuf::from("/tmp/memdir"));
        dir.create("n1", "d", "c", "project", 1000).unwrap();
        dir.update_metadata("n1", None, Some(vec!["Rust".to_string()]), 1000).unwrap();
        dir.create("n2", "d", "c", "project", 1000).unwrap();
        assert_eq!(dir.find_by_tag("rust").len(), 1); // case insensitive
        assert_eq!(dir.find_by_tag("python").len(), 0);
    }

    #[test]
    fn test_memdir_stale_entries() {
        let mut dir = MemoryDir::new(PathBuf::from("/tmp/memdir")).with_stale_threshold(100);
        dir.create("old", "d", "c", "project", 100).unwrap();
        dir.create("new", "d", "c", "project", 500).unwrap();
        let stale = dir.stale_entries(600);
        assert_eq!(stale.len(), 1);
        assert_eq!(stale[0].frontmatter.name, "old");
    }

    #[test]
    fn test_memdir_cleanup_stale() {
        let mut dir = MemoryDir::new(PathBuf::from("/tmp/memdir")).with_stale_threshold(100);
        dir.create("old", "d", "c", "project", 100).unwrap();
        dir.create("new", "d", "c", "project", 500).unwrap();
        let removed = dir.cleanup_stale(600);
        assert_eq!(removed, 1);
        assert_eq!(dir.count(), 1);
    }

    #[test]
    fn test_memdir_check_duplicate_exact() {
        let mut dir = MemoryDir::new(PathBuf::from("/tmp/memdir"));
        dir.create("rust-setup", "d", "c", "project", 1000).unwrap();
        assert_eq!(dir.check_duplicate("rust-setup", 0), Some("rust-setup"));
    }

    #[test]
    fn test_memdir_check_duplicate_similar() {
        let mut dir = MemoryDir::new(PathBuf::from("/tmp/memdir"));
        dir.create("rust-setup", "d", "c", "project", 1000).unwrap();
        // "rust-setub" has edit distance 1 from "rust-setup"
        assert!(dir.check_duplicate("rust-setub", 1).is_some());
        assert!(dir.check_duplicate("completely-different", 1).is_none());
    }

    #[test]
    fn test_memdir_find_similar_names() {
        let mut dir = MemoryDir::new(PathBuf::from("/tmp/memdir"));
        dir.create("rust-setup", "d", "c", "project", 1000).unwrap();
        dir.create("rust-setub", "d", "c", "project", 1000).unwrap();
        dir.create("python-env", "d", "c", "project", 1000).unwrap();
        let similar = dir.find_similar_names("rust-setup", 1);
        assert_eq!(similar.len(), 2); // rust-setup (distance 0) and rust-setub (distance 1)
    }

    #[test]
    fn test_memdir_max_files() {
        let mut dir = MemoryDir::new(PathBuf::from("/tmp/memdir")).with_max_files(2);
        dir.create("n1", "d", "c", "project", 1000).unwrap();
        dir.create("n2", "d", "c", "project", 1000).unwrap();
        let result = dir.create("n3", "d", "c", "project", 1000);
        assert!(matches!(result, Err(MemoryDirError::MaxFilesExceeded(2))));
    }

    #[test]
    fn test_memdir_statistics() {
        let mut dir = MemoryDir::new(PathBuf::from("/tmp/memdir"));
        dir.create("n1", "d", "content1", "project", 1000).unwrap();
        dir.create("n2", "d", "content2", "user", 2000).unwrap();
        let stats = dir.statistics();
        assert_eq!(stats.total_files, 2);
        assert_eq!(*stats.files_by_type.get(&MemoryFileType::Project).unwrap(), 1);
        assert_eq!(*stats.files_by_type.get(&MemoryFileType::User).unwrap(), 1);
        assert!(stats.total_size_bytes > 0);
        assert_eq!(stats.oldest_entry_at, Some(1000));
        assert_eq!(stats.newest_entry_at, Some(2000));
    }

    #[test]
    fn test_memdir_generate_index() {
        let mut dir = MemoryDir::new(PathBuf::from("/tmp/memdir"));
        dir.create("note-a", "First", "content", "project", 1000).unwrap();
        dir.create("note-b", "Second", "content", "user", 2000).unwrap();
        let index = dir.generate_index();
        assert!(index.contains("# Memory Index"));
        assert!(index.contains("Total entries: 2"));
        assert!(index.contains("note-a"));
        assert!(index.contains("note-b"));
    }

    // ── MemoryIndex tests ──

    #[test]
    fn test_memory_index_generate_and_parse() {
        let meta = vec![
            MemoryFileMeta {
                name: "entry1".to_string(),
                description: "First entry".to_string(),
                memory_type: MemoryFileType::Project,
                tags: vec!["rust".to_string()],
                created_at: 1000,
                modified_at: 2000,
                file_path: PathBuf::from("/tmp/entry1.md"),
                size_bytes: 100,
            },
        ];
        let content = MemdirIndex::generate(&meta);
        let parsed = MemdirIndex::parse(&content);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].0, "entry1");
        assert_eq!(parsed[0].1, "project");
        assert_eq!(parsed[0].2, "First entry");
    }

    #[test]
    fn test_memory_index_parse_empty() {
        let content = "# Memory Index\n\nTotal entries: 0\n\n| Name | Type | Description | Tags | Modified |\n|------|------|-------------|------|----------|\n";
        let parsed = MemdirIndex::parse(content);
        assert!(parsed.is_empty());
    }

    // ── MemoryFileType tests ──

    #[test]
    fn test_memory_file_type_roundtrip() {
        for ft in MemoryFileType::all() {
            let s = ft.as_str();
            let parsed = MemoryFileType::from_str(s).unwrap();
            assert_eq!(*ft, parsed);
        }
    }

    #[test]
    fn test_memory_file_type_invalid() {
        assert!(MemoryFileType::from_str("invalid").is_none());
    }

    #[test]
    fn test_memory_file_type_to_memory_kind() {
        assert_eq!(MemoryFileType::User.to_memory_kind(), MemoryKind::User);
        assert_eq!(MemoryFileType::Project.to_memory_kind(), MemoryKind::Project);
    }

    // ── parse_frontmatter_block tests ──

    #[test]
    fn test_parse_frontmatter_block_valid() {
        let raw = "---\nname: test\n---\n\nbody here";
        let (fm, body) = parse_frontmatter_block(raw).unwrap();
        assert!(fm.contains("name: test"));
        assert_eq!(body, "body here");
    }

    #[test]
    fn test_parse_frontmatter_block_no_delimiters() {
        assert!(parse_frontmatter_block("no frontmatter").is_none());
    }

    // ── sanitize_filename test ──

    #[test]
    fn test_sanitize_filename() {
        assert_eq!(sanitize_filename("Hello World!"), "hello-world-");
        assert_eq!(sanitize_filename("my_note-1"), "my_note-1");
        assert_eq!(sanitize_filename("a/b\\c"), "a-b-c");
    }

    // ── MemoryDirError display tests ──

    #[test]
    fn test_memory_dir_error_display() {
        let err = MemoryDirError::NotFound("test".to_string());
        assert!(err.to_string().contains("test"));
        let err = MemoryDirError::EmptyName;
        assert!(err.to_string().contains("empty"));
        let err = MemoryDirError::MaxFilesExceeded(100);
        assert!(err.to_string().contains("100"));
    }

    #[test]
    fn test_memdir_load_from_strings() {
        let mut dir = MemoryDir::new(PathBuf::from("/tmp/memdir"));
        let raw = "---\nname: loaded\ndescription: test\ntype: user\ncreated_at: 100\nmodified_at: 200\n---\n\nLoaded content";
        dir.load_from_strings(vec![(PathBuf::from("/tmp/loaded.md"), raw.to_string())]);
        assert_eq!(dir.count(), 1);
        assert_eq!(dir.read("loaded").unwrap().content, "Loaded content");
    }

    // ── Backward-compatible MemdirManager tests ──

    #[test]
    fn test_format_frontmatter() {
        let entry = MemdirEntry {
            path: PathBuf::from("/tmp/test.md"),
            name: "test-entry".to_string(),
            description: "A test entry".to_string(),
            memory_type: "note".to_string(),
            content: "Some content".to_string(),
            created_at: 1000,
            modified_at: 2000,
        };
        let fm = MemdirManager::format_frontmatter(&entry);
        assert!(fm.contains("name: test-entry"));
        assert!(fm.contains("description: A test entry"));
        assert!(fm.contains("type: note"));
    }

    #[test]
    fn test_parse_frontmatter_valid() {
        let content = "---\nname: my-note\ndescription: A note\ntype: context\n---\n\nHello world";
        let result = MemdirManager::parse_frontmatter(content);
        assert!(result.is_some());
        let (name, desc, mtype, body) = result.unwrap();
        assert_eq!(name, "my-note");
        assert_eq!(desc, "A note");
        assert_eq!(mtype, "context");
        assert_eq!(body, "Hello world");
    }

    #[test]
    fn test_parse_frontmatter_no_frontmatter() {
        assert!(MemdirManager::parse_frontmatter("Just plain text").is_none());
    }

    #[test]
    fn test_parse_frontmatter_missing_name() {
        let content = "---\ndescription: test\ntype: note\n---\n\nbody";
        assert!(MemdirManager::parse_frontmatter(content).is_none());
    }

    #[tokio::test]
    async fn test_write_and_read_entry() {
        let dir = tempfile::tempdir().unwrap();
        let manager = MemdirManager::new(dir.path().to_path_buf());
        let entry = MemdirEntry {
            path: PathBuf::new(),
            name: "test-note".to_string(),
            description: "Test description".to_string(),
            memory_type: "note".to_string(),
            content: "This is test content.".to_string(),
            created_at: 1000,
            modified_at: 2000,
        };
        manager.write_entry(&entry).await.unwrap();
        let read_back = manager.read_entry("test-note").await.unwrap();
        assert_eq!(read_back.name, "test-note");
        assert_eq!(read_back.description, "Test description");
        assert_eq!(read_back.content, "This is test content.");
    }

    #[tokio::test]
    async fn test_list_entries() {
        let dir = tempfile::tempdir().unwrap();
        let manager = MemdirManager::new(dir.path().to_path_buf());
        for i in 0..3 {
            let entry = MemdirEntry {
                path: PathBuf::new(),
                name: format!("entry-{}", i),
                description: format!("Entry {}", i),
                memory_type: "note".to_string(),
                content: format!("Content {}", i),
                created_at: 1000, modified_at: 2000,
            };
            manager.write_entry(&entry).await.unwrap();
        }
        let entries = manager.list_entries().await.unwrap();
        assert_eq!(entries.len(), 3);
    }

    #[tokio::test]
    async fn test_delete_entry() {
        let dir = tempfile::tempdir().unwrap();
        let manager = MemdirManager::new(dir.path().to_path_buf());
        let entry = MemdirEntry {
            path: PathBuf::new(),
            name: "to-delete".to_string(),
            description: "Will be deleted".to_string(),
            memory_type: "note".to_string(),
            content: "Bye".to_string(),
            created_at: 1000, modified_at: 2000,
        };
        manager.write_entry(&entry).await.unwrap();
        manager.delete_entry("to-delete").await.unwrap();
        assert!(manager.read_entry("to-delete").await.is_err());
    }

    #[tokio::test]
    async fn test_update_index() {
        let dir = tempfile::tempdir().unwrap();
        let manager = MemdirManager::new(dir.path().to_path_buf());
        let entries = vec![
            MemdirEntry {
                path: PathBuf::new(), name: "a".to_string(), description: "First".to_string(),
                memory_type: "note".to_string(), content: String::new(), created_at: 0, modified_at: 0,
            },
            MemdirEntry {
                path: PathBuf::new(), name: "b".to_string(), description: "Second".to_string(),
                memory_type: "context".to_string(), content: String::new(), created_at: 0, modified_at: 0,
            },
        ];
        manager.update_index(&entries).await.unwrap();
        let index_content = tokio::fs::read_to_string(dir.path().join("MEMORY.md")).await.unwrap();
        assert!(index_content.contains("# Memory Index"));
        assert!(index_content.contains("| a |"));
        assert!(index_content.contains("| b |"));
    }

    #[test]
    fn test_memdir_name_too_long() {
        let mut dir = MemoryDir::new(PathBuf::from("/tmp/memdir"));
        let long_name = "a".repeat(300);
        let result = dir.create(&long_name, "d", "c", "project", 1000);
        assert!(matches!(result, Err(MemoryDirError::NameTooLong(_))));
    }

    #[test]
    fn test_memdir_list_metadata() {
        let mut dir = MemoryDir::new(PathBuf::from("/tmp/memdir"));
        dir.create("n1", "desc1", "content1", "project", 1000).unwrap();
        let meta = dir.list_metadata();
        assert_eq!(meta.len(), 1);
        assert_eq!(meta[0].name, "n1");
        assert_eq!(meta[0].description, "desc1");
        assert!(meta[0].size_bytes > 0);
    }
}
