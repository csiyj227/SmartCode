pub mod project;
pub mod session;
pub mod team;
pub mod auto_extract;
pub mod auto_dream;
pub mod memdir;
pub mod search;
pub mod age;
pub mod team_sync;
pub mod index;
pub mod smartcode_md;
pub mod relevance;
pub mod sync;

pub use project::ProjectMemory;
pub use session::SessionNotes;
pub use team::TeamMemory;
pub use search::{MemorySearchEngine, SearchableEntry, SearchResult};
pub use age::MemoryAge;
pub use team_sync::{TeamSyncMemory, TeamMemoryConfig, TeamEntry, TeamScope, SyncStatus};
pub use index::{MemoryIndex, IndexedEntry, IndexSearchResult};
pub use smartcode_md::{SmartCodeMdParser, SmartCodeMdWriter, SmartCodeMdDocument, Section, SectionType};
pub use relevance::{RelevanceScorer, ScoredMemoryEntry, ScoringContext, ScoringWeights, ScoredResult};
pub use sync::{TeamMemorySync, SyncAction, ConflictStrategy, SyncResult, SyncConflict};

use std::collections::HashMap;

// ── Memory types ──

/// Valid memory types for the system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MemoryKind {
    User,
    Project,
    Feedback,
    Reference,
    Session,
    Team,
}

impl MemoryKind {
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "user" => Some(Self::User),
            "project" => Some(Self::Project),
            "feedback" => Some(Self::Feedback),
            "reference" => Some(Self::Reference),
            "session" => Some(Self::Session),
            "team" => Some(Self::Team),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Project => "project",
            Self::Feedback => "feedback",
            Self::Reference => "reference",
            Self::Session => "session",
            Self::Team => "team",
        }
    }

    pub fn all() -> &'static [MemoryKind] {
        &[
            Self::User,
            Self::Project,
            Self::Feedback,
            Self::Reference,
            Self::Session,
            Self::Team,
        ]
    }
}

// ── Memory record ──

/// A managed memory record with metadata.
#[derive(Debug, Clone)]
pub struct MemoryRecord {
    pub id: String,
    pub name: String,
    pub content: String,
    pub kind: MemoryKind,
    pub created_at: u64,
    pub updated_at: u64,
    pub access_count: u32,
    pub last_accessed_at: Option<u64>,
}

// ── Validation ──

/// Validation errors for memory operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MemoryValidationError {
    EmptyName,
    EmptyContent,
    NameTooLong(usize),
    ContentTooLong(usize),
    InvalidType(String),
    DuplicateName(String),
}

impl std::fmt::Display for MemoryValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyName => write!(f, "memory name cannot be empty"),
            Self::EmptyContent => write!(f, "memory content cannot be empty"),
            Self::NameTooLong(len) => write!(f, "memory name too long: {} chars (max 256)", len),
            Self::ContentTooLong(len) => write!(f, "memory content too long: {} chars (max 100000)", len),
            Self::InvalidType(t) => write!(f, "invalid memory type: '{}'", t),
            Self::DuplicateName(name) => write!(f, "duplicate memory name: '{}'", name),
        }
    }
}

/// Validate a memory record before creation or update.
pub fn validate_memory(
    name: &str,
    content: &str,
    kind_str: &str,
    existing_names: &[String],
) -> Result<MemoryKind, MemoryValidationError> {
    let name_trimmed = name.trim();
    if name_trimmed.is_empty() {
        return Err(MemoryValidationError::EmptyName);
    }
    if name_trimmed.len() > 256 {
        return Err(MemoryValidationError::NameTooLong(name_trimmed.len()));
    }
    if content.trim().is_empty() {
        return Err(MemoryValidationError::EmptyContent);
    }
    if content.len() > 100_000 {
        return Err(MemoryValidationError::ContentTooLong(content.len()));
    }
    let kind = MemoryKind::from_str(kind_str)
        .ok_or_else(|| MemoryValidationError::InvalidType(kind_str.to_string()))?;
    if existing_names.iter().any(|n| n == name_trimmed) {
        return Err(MemoryValidationError::DuplicateName(name_trimmed.to_string()));
    }
    Ok(kind)
}

// ── Memory Store (lifecycle management) ──

/// In-memory store managing create/update/delete operations with validation.
pub struct MemoryStore {
    records: Vec<MemoryRecord>,
    next_id: u64,
    max_records: usize,
    stale_threshold_secs: u64,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self {
            records: Vec::new(),
            next_id: 1,
            max_records: 10_000,
            stale_threshold_secs: 86400 * 90, // 90 days
        }
    }

    pub fn with_max_records(mut self, max: usize) -> Self {
        self.max_records = max;
        self
    }

    pub fn with_stale_threshold(mut self, secs: u64) -> Self {
        self.stale_threshold_secs = secs;
        self
    }

    fn generate_id(&mut self) -> String {
        let id = self.next_id;
        self.next_id += 1;
        format!("mem_{}", id)
    }

    /// Create a new memory record with validation.
    pub fn create(
        &mut self,
        name: &str,
        content: &str,
        kind_str: &str,
        now: u64,
    ) -> Result<String, MemoryValidationError> {
        let existing: Vec<String> = self.records.iter().map(|r| r.name.clone()).collect();
        let kind = validate_memory(name, content, kind_str, &existing)?;

        let id = self.generate_id();
        self.records.push(MemoryRecord {
            id: id.clone(),
            name: name.trim().to_string(),
            content: content.to_string(),
            kind,
            created_at: now,
            updated_at: now,
            access_count: 0,
            last_accessed_at: None,
        });
        Ok(id)
    }

    /// Update an existing memory record.
    pub fn update(
        &mut self,
        id: &str,
        content: &str,
        now: u64,
    ) -> Result<(), MemoryValidationError> {
        if content.trim().is_empty() {
            return Err(MemoryValidationError::EmptyContent);
        }
        if content.len() > 100_000 {
            return Err(MemoryValidationError::ContentTooLong(content.len()));
        }
        if let Some(record) = self.records.iter_mut().find(|r| r.id == id) {
            record.content = content.to_string();
            record.updated_at = now;
            Ok(())
        } else {
            // Not found is not a validation error per se, but we reuse the type
            Err(MemoryValidationError::EmptyName) // placeholder for "not found"
        }
    }

    /// Delete a memory record by ID.
    pub fn delete(&mut self, id: &str) -> bool {
        let before = self.records.len();
        self.records.retain(|r| r.id != id);
        self.records.len() < before
    }

    /// Get a record by ID.
    pub fn get(&self, id: &str) -> Option<&MemoryRecord> {
        self.records.iter().find(|r| r.id == id)
    }

    /// Get a mutable reference to a record by ID and record access.
    pub fn access(&mut self, id: &str, now: u64) -> Option<&MemoryRecord> {
        if let Some(record) = self.records.iter_mut().find(|r| r.id == id) {
            record.access_count += 1;
            record.last_accessed_at = Some(now);
            Some(record)
        } else {
            None
        }
    }

    /// Find records by name (exact match).
    pub fn find_by_name(&self, name: &str) -> Option<&MemoryRecord> {
        self.records.iter().find(|r| r.name == name)
    }

    /// Find records by kind.
    pub fn find_by_kind(&self, kind: MemoryKind) -> Vec<&MemoryRecord> {
        self.records.iter().filter(|r| r.kind == kind).collect()
    }

    /// Detect potential duplicates based on name similarity.
    pub fn find_duplicates(&self, name: &str, threshold: usize) -> Vec<&MemoryRecord> {
        let name_lower = name.to_lowercase();
        self.records
            .iter()
            .filter(|r| {
                let r_lower = r.name.to_lowercase();
                search::edit_distance(&name_lower, &r_lower) <= threshold
            })
            .collect()
    }

    /// Clean up stale memories (not accessed within stale_threshold_secs).
    pub fn cleanup_stale(&mut self, now: u64) -> usize {
        let threshold = self.stale_threshold_secs;
        let before = self.records.len();
        self.records.retain(|r| {
            let last_activity = r.last_accessed_at.unwrap_or(r.updated_at);
            now.saturating_sub(last_activity) < threshold
        });
        before - self.records.len()
    }

    /// Get the total number of records.
    pub fn count(&self) -> usize {
        self.records.len()
    }

    /// Get all records (read-only).
    pub fn all(&self) -> &[MemoryRecord] {
        &self.records
    }

    /// Get memory statistics.
    pub fn statistics(&self) -> MemoryStatistics {
        let mut by_kind: HashMap<MemoryKind, usize> = HashMap::new();
        let mut total_content_bytes: usize = 0;
        let mut total_access_count: u64 = 0;
        let mut oldest: Option<u64> = None;
        let mut newest: Option<u64> = None;

        for r in &self.records {
            *by_kind.entry(r.kind).or_insert(0) += 1;
            total_content_bytes += r.content.len();
            total_access_count += r.access_count as u64;
            oldest = Some(oldest.map_or(r.created_at, |o: u64| o.min(r.created_at)));
            newest = Some(newest.map_or(r.created_at, |n: u64| n.max(r.created_at)));
        }

        MemoryStatistics {
            total_records: self.records.len(),
            records_by_kind: by_kind,
            total_content_bytes,
            total_access_count,
            oldest_record_at: oldest,
            newest_record_at: newest,
            capacity: self.max_records,
        }
    }
}

/// Aggregated statistics about the memory store.
#[derive(Debug, Clone)]
pub struct MemoryStatistics {
    pub total_records: usize,
    pub records_by_kind: HashMap<MemoryKind, usize>,
    pub total_content_bytes: usize,
    pub total_access_count: u64,
    pub oldest_record_at: Option<u64>,
    pub newest_record_at: Option<u64>,
    pub capacity: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_memory_kind_roundtrip() {
        for kind in MemoryKind::all() {
            let s = kind.as_str();
            let parsed = MemoryKind::from_str(s).unwrap();
            assert_eq!(*kind, parsed);
        }
    }

    #[test]
    fn test_memory_kind_invalid() {
        assert!(MemoryKind::from_str("invalid").is_none());
        assert!(MemoryKind::from_str("").is_none());
    }

    #[test]
    fn test_validate_memory_success() {
        let result = validate_memory("test note", "some content", "project", &[]);
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), MemoryKind::Project);
    }

    #[test]
    fn test_validate_memory_empty_name() {
        let result = validate_memory("", "content", "project", &[]);
        assert_eq!(result, Err(MemoryValidationError::EmptyName));
    }

    #[test]
    fn test_validate_memory_empty_content() {
        let result = validate_memory("name", "", "project", &[]);
        assert_eq!(result, Err(MemoryValidationError::EmptyContent));
    }

    #[test]
    fn test_validate_memory_invalid_type() {
        let result = validate_memory("name", "content", "bogus", &[]);
        assert!(matches!(result, Err(MemoryValidationError::InvalidType(_))));
    }

    #[test]
    fn test_validate_memory_duplicate() {
        let existing = vec!["existing note".to_string()];
        let result = validate_memory("existing note", "content", "project", &existing);
        assert!(matches!(result, Err(MemoryValidationError::DuplicateName(_))));
    }

    #[test]
    fn test_validate_memory_name_too_long() {
        let long_name = "a".repeat(300);
        let result = validate_memory(&long_name, "content", "project", &[]);
        assert!(matches!(result, Err(MemoryValidationError::NameTooLong(_))));
    }

    #[test]
    fn test_memory_store_create_and_get() {
        let mut store = MemoryStore::new();
        let id = store.create("note1", "hello world", "project", 1000).unwrap();
        assert_eq!(store.count(), 1);

        let record = store.get(&id).unwrap();
        assert_eq!(record.name, "note1");
        assert_eq!(record.content, "hello world");
        assert_eq!(record.kind, MemoryKind::Project);
        assert_eq!(record.created_at, 1000);
    }

    #[test]
    fn test_memory_store_update() {
        let mut store = MemoryStore::new();
        let id = store.create("note1", "old content", "user", 1000).unwrap();

        store.update(&id, "new content", 2000).unwrap();
        let record = store.get(&id).unwrap();
        assert_eq!(record.content, "new content");
        assert_eq!(record.updated_at, 2000);
    }

    #[test]
    fn test_memory_store_delete() {
        let mut store = MemoryStore::new();
        let id = store.create("note1", "content", "project", 1000).unwrap();
        assert_eq!(store.count(), 1);

        assert!(store.delete(&id));
        assert_eq!(store.count(), 0);
        assert!(!store.delete("nonexistent"));
    }

    #[test]
    fn test_memory_store_access_tracking() {
        let mut store = MemoryStore::new();
        let id = store.create("note1", "content", "project", 1000).unwrap();

        store.access(&id, 2000);
        store.access(&id, 3000);

        let record = store.get(&id).unwrap();
        assert_eq!(record.access_count, 2);
        assert_eq!(record.last_accessed_at, Some(3000));
    }

    #[test]
    fn test_memory_store_find_by_kind() {
        let mut store = MemoryStore::new();
        store.create("p1", "content", "project", 1000).unwrap();
        store.create("p2", "content", "project", 1000).unwrap();
        store.create("u1", "content", "user", 1000).unwrap();

        assert_eq!(store.find_by_kind(MemoryKind::Project).len(), 2);
        assert_eq!(store.find_by_kind(MemoryKind::User).len(), 1);
        assert_eq!(store.find_by_kind(MemoryKind::Feedback).len(), 0);
    }

    #[test]
    fn test_memory_store_find_duplicates() {
        let mut store = MemoryStore::new();
        store.create("rust setup", "content", "project", 1000).unwrap();
        store.create("rust testing", "content", "project", 1000).unwrap();
        store.create("python env", "content", "project", 1000).unwrap();

        // "rust setub" is within edit distance 1 of "rust setup"
        let dups = store.find_duplicates("rust setub", 1);
        assert_eq!(dups.len(), 1);
        assert_eq!(dups[0].name, "rust setup");
    }

    #[test]
    fn test_memory_store_cleanup_stale() {
        let mut store = MemoryStore::new().with_stale_threshold(100);
        store.create("old", "content", "project", 100).unwrap();
        store.create("new", "content", "project", 900).unwrap();

        // At time 1000, "old" was last updated at 100 (age=900 > threshold=100)
        // "new" was last updated at 900 (age=100, NOT < threshold, so it is also removed)
        // Let's adjust: at time=250, "old" age=150 > 100, "new" age=-650? No.
        // Cleaner: created_at=100, threshold=100, now=250 => age=150 > 100 stale
        //          created_at=200, threshold=100, now=250 => age=50 < 100, kept
        let mut store2 = MemoryStore::new().with_stale_threshold(100);
        store2.create("old_entry", "content", "project", 100).unwrap();
        store2.create("new_entry", "content", "project", 200).unwrap();

        let removed = store2.cleanup_stale(250);
        assert_eq!(removed, 1);
        assert_eq!(store2.count(), 1);
        assert!(store2.find_by_name("new_entry").is_some());
    }

    #[test]
    fn test_memory_store_statistics() {
        let mut store = MemoryStore::new();
        store.create("p1", "hello world", "project", 1000).unwrap();
        store.create("u1", "some user info", "user", 2000).unwrap();

        let stats = store.statistics();
        assert_eq!(stats.total_records, 2);
        assert_eq!(*stats.records_by_kind.get(&MemoryKind::Project).unwrap(), 1);
        assert_eq!(*stats.records_by_kind.get(&MemoryKind::User).unwrap(), 1);
        assert!(stats.total_content_bytes > 0);
        assert_eq!(stats.oldest_record_at, Some(1000));
        assert_eq!(stats.newest_record_at, Some(2000));
    }

    #[test]
    fn test_memory_store_duplicate_prevention() {
        let mut store = MemoryStore::new();
        store.create("note1", "content", "project", 1000).unwrap();
        let result = store.create("note1", "different content", "project", 2000);
        assert!(matches!(result, Err(MemoryValidationError::DuplicateName(_))));
    }

    #[test]
    fn test_memory_validation_error_display() {
        let err = MemoryValidationError::EmptyName;
        assert!(err.to_string().contains("empty"));

        let err = MemoryValidationError::InvalidType("foo".to_string());
        assert!(err.to_string().contains("foo"));
    }

    #[test]
    fn test_memory_store_find_by_name() {
        let mut store = MemoryStore::new();
        store.create("unique_name", "content", "project", 1000).unwrap();
        assert!(store.find_by_name("unique_name").is_some());
        assert!(store.find_by_name("nonexistent").is_none());
    }
}
