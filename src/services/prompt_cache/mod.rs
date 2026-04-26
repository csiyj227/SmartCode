//! Multi-tier prompt caching service
//!
//! Caches assembled system prompts and prompt segments using an in-memory
//! LRU cache with TTL-based expiration, content-hash keys, file-change
//! invalidation, max-size enforcement with eviction, and hit/miss/eviction
//! statistics tracking.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

// ---------------------------------------------------------------------------
// Invalidation reasons
// ---------------------------------------------------------------------------

/// Reason for cache invalidation.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum InvalidationReason {
    ConfigChanged,
    ToolsChanged,
    McpChanged,
    FileChanged,
    Manual,
    Expired,
}

// ---------------------------------------------------------------------------
// Cache key generation
// ---------------------------------------------------------------------------

/// Compute a SHA-256 based cache key from arbitrary content bytes.
pub fn content_hash(content: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(content);
    let result = hasher.finalize();
    format!("{:x}", result)
}

/// Compute a cache key from a string.
pub fn content_hash_str(content: &str) -> String {
    content_hash(content.as_bytes())
}

/// Compute a combined hash from multiple string parts.
pub fn combined_hash(parts: &[&str]) -> String {
    let mut hasher = Sha256::new();
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            hasher.update(b"\x00"); // separator
        }
        hasher.update(part.as_bytes());
    }
    let result = hasher.finalize();
    format!("{:x}", result)
}

// ---------------------------------------------------------------------------
// Cache statistics
// ---------------------------------------------------------------------------

/// Cache statistics.
#[derive(Debug, Clone, Default)]
pub struct CacheStats {
    pub hits: u64,
    pub misses: u64,
    pub invalidations: u64,
    pub evictions: u64,
    pub invalidation_reasons: HashMap<InvalidationReason, u64>,
}

impl CacheStats {
    /// Cache hit rate as a fraction (0.0..1.0).
    pub fn hit_rate(&self) -> f64 {
        let total = self.hits + self.misses;
        if total == 0 {
            return 0.0;
        }
        self.hits as f64 / total as f64
    }

    /// Total lookups (hits + misses).
    pub fn total_lookups(&self) -> u64 {
        self.hits + self.misses
    }

    /// Reset all statistics.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

// ---------------------------------------------------------------------------
// Serializable cache entry
// ---------------------------------------------------------------------------

/// A serializable cache entry for persistence.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SerializableCacheEntry {
    pub key: String,
    pub content: String,
    pub created_at_epoch_ms: u64,
    pub ttl_ms: u64,
    pub size_bytes: usize,
}

// ---------------------------------------------------------------------------
// Internal cache entry
// ---------------------------------------------------------------------------

/// A cached prompt entry.
#[derive(Debug, Clone)]
struct CacheEntry {
    /// The cached content.
    content: String,
    /// When this entry was created.
    created_at: Instant,
    /// Hash of the inputs that produced this content.
    input_hash: u64,
    /// Size in bytes for memory tracking.
    size_bytes: usize,
    /// Last access time for LRU eviction.
    last_accessed: Instant,
    /// Number of times this entry has been accessed.
    access_count: u64,
}

impl CacheEntry {
    fn is_expired(&self, max_age: Duration) -> bool {
        self.created_at.elapsed() >= max_age
    }
}

// ---------------------------------------------------------------------------
// Prompt inputs
// ---------------------------------------------------------------------------

/// Inputs used to build a system prompt.
#[derive(Debug, Clone)]
pub struct PromptInputs {
    /// Configuration version or hash.
    pub config_version: u64,
    /// List of enabled tool names.
    pub tool_names: Vec<String>,
    /// List of active MCP server names.
    pub mcp_servers: Vec<String>,
    /// Any additional context keys.
    pub extra: HashMap<String, String>,
}

impl PromptInputs {
    /// Compute a simple hash of the inputs for cache key purposes.
    pub fn compute_hash(&self) -> u64 {
        let mut h: u64 = self.config_version;
        for name in &self.tool_names {
            for b in name.bytes() {
                h = h.wrapping_mul(31).wrapping_add(b as u64);
            }
        }
        for name in &self.mcp_servers {
            for b in name.bytes() {
                h = h.wrapping_mul(37).wrapping_add(b as u64);
            }
        }
        for (k, v) in &self.extra {
            for b in k.bytes().chain(v.bytes()) {
                h = h.wrapping_mul(41).wrapping_add(b as u64);
            }
        }
        h
    }

    /// Compute a content-hash based key (SHA-256).
    pub fn content_hash_key(&self) -> String {
        let mut parts = vec![self.config_version.to_string()];
        parts.extend(self.tool_names.iter().cloned());
        parts.extend(self.mcp_servers.iter().cloned());
        for (k, v) in &self.extra {
            parts.push(format!("{}={}", k, v));
        }
        let combined = parts.join("\x00");
        content_hash_str(&combined)
    }
}

// ---------------------------------------------------------------------------
// File watcher integration
// ---------------------------------------------------------------------------

/// Tracks file modification times for cache invalidation.
#[derive(Debug, Default)]
pub struct FileChangeTracker {
    /// Map of file path to last known modification epoch (ms).
    known_mtimes: HashMap<String, u64>,
    /// Scopes that depend on each file.
    file_to_scopes: HashMap<String, Vec<String>>,
}

impl FileChangeTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a dependency: when `file_path` changes, `scope` should be invalidated.
    pub fn register_dependency(&mut self, file_path: &str, scope: &str) {
        self.file_to_scopes
            .entry(file_path.to_string())
            .or_default()
            .push(scope.to_string());
    }

    /// Record the current mtime for a file.
    pub fn record_mtime(&mut self, file_path: &str, mtime_ms: u64) {
        self.known_mtimes.insert(file_path.to_string(), mtime_ms);
    }

    /// Check if a file has changed since last recorded mtime.
    /// Returns the list of scopes that should be invalidated.
    pub fn check_file(&mut self, file_path: &str, current_mtime_ms: u64) -> Vec<String> {
        let changed = match self.known_mtimes.get(file_path) {
            Some(&prev) => current_mtime_ms > prev,
            None => true, // new file, treat as changed
        };

        if changed {
            self.known_mtimes
                .insert(file_path.to_string(), current_mtime_ms);
            self.file_to_scopes
                .get(file_path)
                .cloned()
                .unwrap_or_default()
        } else {
            Vec::new()
        }
    }

    /// Remove all tracked dependencies for a file.
    pub fn untrack_file(&mut self, file_path: &str) {
        self.known_mtimes.remove(file_path);
        self.file_to_scopes.remove(file_path);
    }

    /// Number of tracked files.
    pub fn tracked_file_count(&self) -> usize {
        self.known_mtimes.len()
    }

    /// Clear all tracking data.
    pub fn clear(&mut self) {
        self.known_mtimes.clear();
        self.file_to_scopes.clear();
    }
}

// ---------------------------------------------------------------------------
// LRU Segment Cache (in-memory, for prompt segments)
// ---------------------------------------------------------------------------

/// In-memory LRU cache for prompt segments keyed by content hash.
#[derive(Debug)]
pub struct SegmentCache {
    entries: HashMap<String, SegmentEntry>,
    max_entries: usize,
    max_total_bytes: usize,
    total_bytes: usize,
    ttl: Duration,
    stats: CacheStats,
}

#[derive(Debug, Clone)]
struct SegmentEntry {
    content: String,
    created_at: Instant,
    last_accessed: Instant,
    size_bytes: usize,
    access_count: u64,
}

impl SegmentCache {
    /// Create a new segment cache.
    pub fn new(max_entries: usize, max_total_bytes: usize, ttl: Duration) -> Self {
        Self {
            entries: HashMap::new(),
            max_entries,
            max_total_bytes,
            total_bytes: 0,
            ttl,
            stats: CacheStats::default(),
        }
    }

    /// Get a cached segment by its content-hash key.
    pub fn get(&mut self, key: &str) -> Option<&str> {
        // Check expiry first
        if let Some(entry) = self.entries.get(key) {
            if entry.created_at.elapsed() >= self.ttl {
                let size = entry.size_bytes;
                self.entries.remove(key);
                self.total_bytes -= size;
                self.stats.misses += 1;
                return None;
            }
        }

        if let Some(entry) = self.entries.get_mut(key) {
            entry.last_accessed = Instant::now();
            entry.access_count += 1;
            self.stats.hits += 1;
            Some(&entry.content)
        } else {
            self.stats.misses += 1;
            None
        }
    }

    /// Insert a segment into the cache.
    pub fn insert(&mut self, key: String, content: String) {
        let size = content.len();

        // If key already exists, update it
        if let Some(existing) = self.entries.get_mut(&key) {
            self.total_bytes -= existing.size_bytes;
            existing.content = content;
            existing.size_bytes = size;
            existing.created_at = Instant::now();
            existing.last_accessed = Instant::now();
            self.total_bytes += size;
            return;
        }

        // Evict until we have space
        while (self.entries.len() >= self.max_entries || self.total_bytes + size > self.max_total_bytes)
            && !self.entries.is_empty()
        {
            self.evict_lru();
        }

        self.entries.insert(
            key,
            SegmentEntry {
                content,
                created_at: Instant::now(),
                last_accessed: Instant::now(),
                size_bytes: size,
                access_count: 0,
            },
        );
        self.total_bytes += size;
    }

    /// Evict the least recently used entry.
    fn evict_lru(&mut self) {
        if let Some(lru_key) = self
            .entries
            .iter()
            .min_by_key(|(_, e)| e.last_accessed)
            .map(|(k, _)| k.clone())
        {
            if let Some(entry) = self.entries.remove(&lru_key) {
                self.total_bytes -= entry.size_bytes;
                self.stats.evictions += 1;
            }
        }
    }

    /// Remove expired entries.
    pub fn prune_expired(&mut self) -> usize {
        let expired_keys: Vec<String> = self
            .entries
            .iter()
            .filter(|(_, e)| e.created_at.elapsed() >= self.ttl)
            .map(|(k, _)| k.clone())
            .collect();
        let count = expired_keys.len();
        for key in expired_keys {
            if let Some(entry) = self.entries.remove(&key) {
                self.total_bytes -= entry.size_bytes;
                self.stats.evictions += 1;
            }
        }
        count
    }

    /// Invalidate a specific key.
    pub fn invalidate(&mut self, key: &str) {
        if let Some(entry) = self.entries.remove(key) {
            self.total_bytes -= entry.size_bytes;
            self.stats.invalidations += 1;
        }
    }

    /// Clear all entries.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.total_bytes = 0;
    }

    /// Number of cached segments.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Total bytes used.
    pub fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    /// Cache statistics.
    pub fn stats(&self) -> &CacheStats {
        &self.stats
    }

    /// Export entries for serialization.
    pub fn export_entries(&self) -> Vec<SerializableCacheEntry> {
        self.entries
            .iter()
            .map(|(key, entry)| SerializableCacheEntry {
                key: key.clone(),
                content: entry.content.clone(),
                created_at_epoch_ms: 0, // Instant doesn't map to epoch; placeholder
                ttl_ms: self.ttl.as_millis() as u64,
                size_bytes: entry.size_bytes,
            })
            .collect()
    }
}

// ---------------------------------------------------------------------------
// Prompt cache manager (scope-based, with LRU)
// ---------------------------------------------------------------------------

/// System prompt cache manager.
pub struct PromptCacheManager {
    /// Cached entries keyed by a string scope (e.g., "default", "coding").
    entries: HashMap<String, CacheEntry>,
    /// Maximum age for cache entries before auto-expiry.
    max_age: Duration,
    /// Maximum number of cached scopes.
    max_entries: usize,
    /// Maximum total bytes across all entries.
    max_total_bytes: usize,
    /// Current total bytes.
    total_bytes: usize,
    /// Cache statistics.
    stats: CacheStats,
    /// File change tracker for invalidation.
    file_tracker: FileChangeTracker,
    /// Segment cache for prompt parts.
    segment_cache: SegmentCache,
}

impl PromptCacheManager {
    /// Create a new cache manager.
    pub fn new(max_age: Duration, max_entries: usize) -> Self {
        Self {
            entries: HashMap::new(),
            max_age,
            max_entries,
            max_total_bytes: 10 * 1024 * 1024, // 10 MB default
            total_bytes: 0,
            stats: CacheStats::default(),
            file_tracker: FileChangeTracker::new(),
            segment_cache: SegmentCache::new(256, 5 * 1024 * 1024, max_age),
        }
    }

    /// Create with sensible defaults (5 minute TTL, 16 entries max).
    pub fn with_defaults() -> Self {
        Self::new(Duration::from_secs(300), 16)
    }

    /// Set maximum total bytes.
    pub fn with_max_bytes(mut self, max_bytes: usize) -> Self {
        self.max_total_bytes = max_bytes;
        self
    }

    /// Get a cached prompt or build a new one.
    pub fn get_or_build<F>(&mut self, scope: &str, inputs: &PromptInputs, builder: F) -> String
    where
        F: FnOnce(&PromptInputs) -> String,
    {
        let hash = inputs.compute_hash();

        // Check for a cache hit
        if let Some(entry) = self.entries.get_mut(scope) {
            if entry.input_hash == hash && !entry.is_expired(self.max_age) {
                entry.last_accessed = Instant::now();
                entry.access_count += 1;
                self.stats.hits += 1;
                return entry.content.clone();
            }
            // Stale or mismatched, remove old entry
            self.total_bytes -= entry.size_bytes;
        }

        self.stats.misses += 1;

        let prompt = builder(inputs);
        let size = prompt.len();

        // Evict if at capacity
        while (self.entries.len() >= self.max_entries
            || self.total_bytes + size > self.max_total_bytes)
            && !self.entries.contains_key(scope)
            && !self.entries.is_empty()
        {
            self.evict_lru();
        }

        self.entries.insert(
            scope.to_string(),
            CacheEntry {
                content: prompt.clone(),
                created_at: Instant::now(),
                input_hash: hash,
                size_bytes: size,
                last_accessed: Instant::now(),
                access_count: 1,
            },
        );
        self.total_bytes += size;

        prompt
    }

    /// Invalidate a specific scope.
    pub fn invalidate(&mut self, scope: &str, reason: InvalidationReason) {
        if let Some(entry) = self.entries.remove(scope) {
            self.total_bytes -= entry.size_bytes;
            self.stats.invalidations += 1;
            *self.stats.invalidation_reasons.entry(reason).or_insert(0) += 1;
        }
    }

    /// Invalidate all cached entries.
    pub fn invalidate_all(&mut self, reason: InvalidationReason) {
        let count = self.entries.len() as u64;
        self.entries.clear();
        self.total_bytes = 0;
        self.stats.invalidations += count;
        *self.stats.invalidation_reasons.entry(reason).or_insert(0) += count;
    }

    /// Check a file for changes and invalidate affected scopes.
    pub fn check_file_change(&mut self, file_path: &str, current_mtime_ms: u64) -> Vec<String> {
        let scopes = self.file_tracker.check_file(file_path, current_mtime_ms);
        for scope in &scopes {
            self.invalidate(scope, InvalidationReason::FileChanged);
        }
        scopes
    }

    /// Register a file dependency for a scope.
    pub fn register_file_dependency(&mut self, file_path: &str, scope: &str) {
        self.file_tracker.register_dependency(file_path, scope);
    }

    /// Get cache statistics.
    pub fn stats(&self) -> &CacheStats {
        &self.stats
    }

    /// Number of currently cached entries.
    pub fn cached_count(&self) -> usize {
        self.entries.len()
    }

    /// Total bytes used by cached entries.
    pub fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    /// Check if a scope is cached.
    pub fn is_cached(&self, scope: &str) -> bool {
        self.entries.contains_key(scope)
    }

    /// Remove expired entries.
    pub fn prune_expired(&mut self) -> usize {
        let expired: Vec<String> = self
            .entries
            .iter()
            .filter(|(_, entry)| entry.is_expired(self.max_age))
            .map(|(k, _)| k.clone())
            .collect();
        let count = expired.len();
        for key in expired {
            if let Some(entry) = self.entries.remove(&key) {
                self.total_bytes -= entry.size_bytes;
                self.stats.evictions += 1;
            }
        }
        self.segment_cache.prune_expired();
        count
    }

    /// Access the segment cache for prompt parts.
    pub fn segment_cache(&mut self) -> &mut SegmentCache {
        &mut self.segment_cache
    }

    /// Access the file tracker.
    pub fn file_tracker(&self) -> &FileChangeTracker {
        &self.file_tracker
    }

    /// Evict the least recently used entry.
    fn evict_lru(&mut self) {
        if let Some(lru_key) = self
            .entries
            .iter()
            .min_by_key(|(_, e)| e.last_accessed)
            .map(|(k, _)| k.clone())
        {
            if let Some(entry) = self.entries.remove(&lru_key) {
                self.total_bytes -= entry.size_bytes;
                self.stats.evictions += 1;
            }
        }
    }
}

impl std::fmt::Debug for PromptCacheManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PromptCacheManager")
            .field("cached_count", &self.entries.len())
            .field("total_bytes", &self.total_bytes)
            .field("max_age", &self.max_age)
            .field("max_entries", &self.max_entries)
            .field("stats", &self.stats)
            .finish()
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn test_inputs(version: u64) -> PromptInputs {
        PromptInputs {
            config_version: version,
            tool_names: vec!["Read".to_string(), "Edit".to_string()],
            mcp_servers: vec!["server-a".to_string()],
            extra: HashMap::new(),
        }
    }

    #[test]
    fn test_cache_miss_then_hit() {
        let mut cache = PromptCacheManager::with_defaults();
        let inputs = test_inputs(1);

        let p1 = cache.get_or_build("default", &inputs, |_| "prompt-v1".to_string());
        assert_eq!(p1, "prompt-v1");
        assert_eq!(cache.stats().misses, 1);
        assert_eq!(cache.stats().hits, 0);

        let p2 = cache.get_or_build("default", &inputs, |_| "should not be called".to_string());
        assert_eq!(p2, "prompt-v1");
        assert_eq!(cache.stats().hits, 1);
    }

    #[test]
    fn test_invalidation() {
        let mut cache = PromptCacheManager::with_defaults();
        let inputs = test_inputs(1);
        cache.get_or_build("default", &inputs, |_| "prompt".to_string());
        assert!(cache.is_cached("default"));

        cache.invalidate("default", InvalidationReason::ConfigChanged);
        assert!(!cache.is_cached("default"));
        assert_eq!(cache.stats().invalidations, 1);
    }

    #[test]
    fn test_invalidate_all() {
        let mut cache = PromptCacheManager::with_defaults();
        let inputs = test_inputs(1);
        cache.get_or_build("a", &inputs, |_| "pa".to_string());
        cache.get_or_build("b", &inputs, |_| "pb".to_string());
        assert_eq!(cache.cached_count(), 2);

        cache.invalidate_all(InvalidationReason::ToolsChanged);
        assert_eq!(cache.cached_count(), 0);
        assert_eq!(cache.stats().invalidations, 2);
    }

    #[test]
    fn test_rebuild_on_input_change() {
        let mut cache = PromptCacheManager::with_defaults();

        let inputs_v1 = test_inputs(1);
        cache.get_or_build("default", &inputs_v1, |_| "v1".to_string());

        let inputs_v2 = test_inputs(2);
        let p = cache.get_or_build("default", &inputs_v2, |_| "v2".to_string());
        assert_eq!(p, "v2");
        assert_eq!(cache.stats().misses, 2);
    }

    #[test]
    fn test_max_entries_eviction() {
        let mut cache = PromptCacheManager::new(Duration::from_secs(300), 2);
        let inputs = test_inputs(1);

        cache.get_or_build("a", &inputs, |_| "pa".to_string());
        cache.get_or_build("b", &inputs, |_| "pb".to_string());
        assert_eq!(cache.cached_count(), 2);

        cache.get_or_build("c", &inputs, |_| "pc".to_string());
        assert_eq!(cache.cached_count(), 2);
        assert_eq!(cache.stats().evictions, 1);
    }

    #[test]
    fn test_hit_rate() {
        let mut cache = PromptCacheManager::with_defaults();
        let inputs = test_inputs(1);

        cache.get_or_build("x", &inputs, |_| "p".to_string());
        cache.get_or_build("x", &inputs, |_| "p".to_string());
        cache.get_or_build("x", &inputs, |_| "p".to_string());

        let stats = cache.stats();
        assert_eq!(stats.total_lookups(), 3);
        assert!((stats.hit_rate() - 2.0 / 3.0).abs() < 0.01);
    }

    #[test]
    fn test_input_hash_deterministic() {
        let a = test_inputs(42);
        let b = test_inputs(42);
        assert_eq!(a.compute_hash(), b.compute_hash());
    }

    #[test]
    fn test_input_hash_differs() {
        let a = test_inputs(1);
        let b = test_inputs(2);
        assert_ne!(a.compute_hash(), b.compute_hash());
    }

    #[test]
    fn test_invalidation_reasons_tracked() {
        let mut cache = PromptCacheManager::with_defaults();
        let inputs = test_inputs(1);
        cache.get_or_build("a", &inputs, |_| "p".to_string());
        cache.get_or_build("b", &inputs, |_| "p".to_string());

        cache.invalidate("a", InvalidationReason::McpChanged);
        cache.invalidate("b", InvalidationReason::ConfigChanged);

        let reasons = &cache.stats().invalidation_reasons;
        assert_eq!(reasons.get(&InvalidationReason::McpChanged), Some(&1));
        assert_eq!(reasons.get(&InvalidationReason::ConfigChanged), Some(&1));
    }

    #[test]
    fn test_debug_format() {
        let cache = PromptCacheManager::with_defaults();
        let debug = format!("{:?}", cache);
        assert!(debug.contains("PromptCacheManager"));
        assert!(debug.contains("cached_count"));
    }

    // --- New tests ---

    #[test]
    fn test_content_hash_deterministic() {
        let h1 = content_hash_str("hello world");
        let h2 = content_hash_str("hello world");
        assert_eq!(h1, h2);
    }

    #[test]
    fn test_content_hash_differs() {
        let h1 = content_hash_str("hello");
        let h2 = content_hash_str("world");
        assert_ne!(h1, h2);
    }

    #[test]
    fn test_combined_hash() {
        let h1 = combined_hash(&["a", "b", "c"]);
        let h2 = combined_hash(&["a", "b", "c"]);
        assert_eq!(h1, h2);

        let h3 = combined_hash(&["a", "b"]);
        assert_ne!(h1, h3);
    }

    #[test]
    fn test_content_hash_key() {
        let inputs = test_inputs(1);
        let key1 = inputs.content_hash_key();
        let key2 = inputs.content_hash_key();
        assert_eq!(key1, key2);

        let inputs2 = test_inputs(2);
        let key3 = inputs2.content_hash_key();
        assert_ne!(key1, key3);
    }

    #[test]
    fn test_segment_cache_basic() {
        let mut cache = SegmentCache::new(10, 10_000, Duration::from_secs(60));
        cache.insert("k1".into(), "value1".into());
        assert_eq!(cache.get("k1"), Some("value1"));
        assert_eq!(cache.stats().hits, 1);
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn test_segment_cache_miss() {
        let mut cache = SegmentCache::new(10, 10_000, Duration::from_secs(60));
        assert_eq!(cache.get("missing"), None);
        assert_eq!(cache.stats().misses, 1);
    }

    #[test]
    fn test_segment_cache_eviction_by_count() {
        let mut cache = SegmentCache::new(2, 100_000, Duration::from_secs(60));
        cache.insert("a".into(), "A".into());
        cache.insert("b".into(), "B".into());
        cache.insert("c".into(), "C".into());
        assert_eq!(cache.len(), 2);
        assert_eq!(cache.stats().evictions, 1);
    }

    #[test]
    fn test_segment_cache_eviction_by_size() {
        let mut cache = SegmentCache::new(100, 10, Duration::from_secs(60));
        cache.insert("a".into(), "12345".into()); // 5 bytes
        cache.insert("b".into(), "12345".into()); // 5 bytes, total 10
        cache.insert("c".into(), "12345".into()); // would exceed, evict one
        assert!(cache.total_bytes() <= 10);
    }

    #[test]
    fn test_segment_cache_update_existing() {
        let mut cache = SegmentCache::new(10, 10_000, Duration::from_secs(60));
        cache.insert("k".into(), "old".into());
        cache.insert("k".into(), "new".into());
        assert_eq!(cache.get("k"), Some("new"));
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn test_segment_cache_invalidate() {
        let mut cache = SegmentCache::new(10, 10_000, Duration::from_secs(60));
        cache.insert("k".into(), "val".into());
        cache.invalidate("k");
        assert!(cache.is_empty());
        assert_eq!(cache.stats().invalidations, 1);
    }

    #[test]
    fn test_segment_cache_clear() {
        let mut cache = SegmentCache::new(10, 10_000, Duration::from_secs(60));
        cache.insert("a".into(), "x".into());
        cache.insert("b".into(), "y".into());
        cache.clear();
        assert!(cache.is_empty());
        assert_eq!(cache.total_bytes(), 0);
    }

    #[test]
    fn test_segment_cache_export() {
        let mut cache = SegmentCache::new(10, 10_000, Duration::from_secs(60));
        cache.insert("k1".into(), "v1".into());
        let entries = cache.export_entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].key, "k1");
        assert_eq!(entries[0].content, "v1");
    }

    #[test]
    fn test_file_change_tracker_basic() {
        let mut tracker = FileChangeTracker::new();
        tracker.register_dependency("/a.rs", "default");
        tracker.record_mtime("/a.rs", 1000);

        // No change
        let affected = tracker.check_file("/a.rs", 1000);
        assert!(affected.is_empty());

        // File changed
        let affected = tracker.check_file("/a.rs", 2000);
        assert_eq!(affected, vec!["default"]);
    }

    #[test]
    fn test_file_change_tracker_new_file() {
        let mut tracker = FileChangeTracker::new();
        tracker.register_dependency("/new.rs", "scope1");
        // First check for a new file always reports change
        let affected = tracker.check_file("/new.rs", 1000);
        assert_eq!(affected, vec!["scope1"]);
    }

    #[test]
    fn test_file_change_tracker_untrack() {
        let mut tracker = FileChangeTracker::new();
        tracker.register_dependency("/f.rs", "s");
        tracker.record_mtime("/f.rs", 100);
        tracker.untrack_file("/f.rs");
        assert_eq!(tracker.tracked_file_count(), 0);
    }

    #[test]
    fn test_cache_with_file_invalidation() {
        let mut cache = PromptCacheManager::with_defaults();
        let inputs = test_inputs(1);
        cache.register_file_dependency("/config.toml", "default");
        cache.get_or_build("default", &inputs, |_| "prompt".to_string());
        assert!(cache.is_cached("default"));

        // Simulate file change
        let invalidated = cache.check_file_change("/config.toml", 9999);
        assert_eq!(invalidated, vec!["default"]);
        assert!(!cache.is_cached("default"));
    }

    #[test]
    fn test_total_bytes_tracking() {
        let mut cache = PromptCacheManager::with_defaults();
        let inputs = test_inputs(1);
        cache.get_or_build("a", &inputs, |_| "hello".to_string()); // 5 bytes
        assert_eq!(cache.total_bytes(), 5);

        cache.invalidate("a", InvalidationReason::Manual);
        assert_eq!(cache.total_bytes(), 0);
    }

    #[test]
    fn test_max_bytes_eviction() {
        let mut cache = PromptCacheManager::new(Duration::from_secs(300), 100)
            .with_max_bytes(20);
        let inputs = test_inputs(1);

        cache.get_or_build("a", &inputs, |_| "1234567890".to_string()); // 10 bytes
        cache.get_or_build("b", &inputs, |_| "1234567890".to_string()); // 10 bytes
        assert_eq!(cache.cached_count(), 2);

        // This should trigger eviction
        let inputs2 = test_inputs(2); // different hash so "a" or "b" won't match
        cache.get_or_build("c", &inputs2, |_| "1234567890".to_string()); // 10 bytes
        assert!(cache.total_bytes() <= 20);
    }

    #[test]
    fn test_stats_reset() {
        let mut stats = CacheStats::default();
        stats.hits = 10;
        stats.misses = 5;
        stats.reset();
        assert_eq!(stats.hits, 0);
        assert_eq!(stats.misses, 0);
    }

    #[test]
    fn test_serializable_entry() {
        let entry = SerializableCacheEntry {
            key: "test".into(),
            content: "hello".into(),
            created_at_epoch_ms: 12345,
            ttl_ms: 60000,
            size_bytes: 5,
        };
        let json = serde_json::to_string(&entry).unwrap();
        let parsed: SerializableCacheEntry = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.key, "test");
        assert_eq!(parsed.content, "hello");
    }
}
