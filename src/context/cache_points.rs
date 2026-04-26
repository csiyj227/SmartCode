//! Cache breakpoint management for Anthropic prompt caching.
//!
//! Identifies optimal cache breakpoints in system prompts so that stable
//! (rarely-changing) sections can be cached, while dynamic sections are
//! re-sent each turn.

/// Stability classification for a prompt section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SectionStability {
    /// Content that never changes across turns (e.g., base system prompt).
    Static,
    /// Content that changes infrequently (e.g., loaded SMARTCODE.md).
    SemiStatic,
    /// Content that changes every turn (e.g., environment info, date).
    Dynamic,
}

/// A labelled section of prompt content with stability metadata.
#[derive(Debug, Clone)]
pub struct PromptSection {
    /// Human-readable label (e.g., "base_system_prompt").
    pub label: String,
    /// The textual content of the section.
    pub content: String,
    /// Stability classification.
    pub stability: SectionStability,
    /// Estimated token count.
    pub estimated_tokens: usize,
}

impl PromptSection {
    pub fn new(label: &str, content: &str, stability: SectionStability) -> Self {
        // Rough 4-chars-per-token estimate.
        let estimated_tokens = content.len() / 4 + 1;
        Self {
            label: label.to_string(),
            content: content.to_string(),
            stability,
            estimated_tokens,
        }
    }

    pub fn with_tokens(mut self, tokens: usize) -> Self {
        self.estimated_tokens = tokens;
        self
    }
}

/// Represents a cache breakpoint inserted between sections.
#[derive(Debug, Clone, PartialEq)]
pub struct CacheBreakpoint {
    /// Index into the section list *after* which this breakpoint is placed.
    pub after_section_index: usize,
    /// Cumulative tokens up to and including this section.
    pub cumulative_tokens: usize,
}

/// Manages cache breakpoint placement for Anthropic prompt caching.
#[derive(Debug)]
pub struct CachePointManager {
    sections: Vec<PromptSection>,
}

impl CachePointManager {
    pub fn new() -> Self {
        Self {
            sections: Vec::new(),
        }
    }

    /// Add a prompt section.
    pub fn add_section(&mut self, section: PromptSection) {
        self.sections.push(section);
    }

    /// Return a reference to all sections.
    pub fn sections(&self) -> &[PromptSection] {
        &self.sections
    }

    /// Identify optimal cache breakpoints.
    ///
    /// Strategy: place breakpoints at the boundary between stable and less-stable
    /// content. Specifically, a breakpoint is placed after a section if:
    /// - The next section has *lower* stability (Static > SemiStatic > Dynamic), or
    /// - It is the last Static/SemiStatic section before Dynamic content begins.
    ///
    /// Anthropic allows a limited number of cache breakpoints (typically 4), so
    /// we cap the result at `max_breakpoints`.
    pub fn insert_cache_points(&self, max_breakpoints: usize) -> Vec<CacheBreakpoint> {
        if self.sections.is_empty() || max_breakpoints == 0 {
            return Vec::new();
        }

        let mut candidates: Vec<CacheBreakpoint> = Vec::new();
        let mut cumulative = 0usize;

        for (i, section) in self.sections.iter().enumerate() {
            cumulative += section.estimated_tokens;

            // Check if this is a good boundary.
            let dominated_by_next = if i + 1 < self.sections.len() {
                stability_rank(self.sections[i].stability)
                    > stability_rank(self.sections[i + 1].stability)
            } else {
                // Last section: place a breakpoint if it is stable.
                self.sections[i].stability != SectionStability::Dynamic
            };

            if dominated_by_next {
                candidates.push(CacheBreakpoint {
                    after_section_index: i,
                    cumulative_tokens: cumulative,
                });
            }
        }

        // Keep only the top `max_breakpoints` candidates, preferring those with
        // the most cumulative tokens (maximises the cached prefix).
        candidates.sort_by(|a, b| b.cumulative_tokens.cmp(&a.cumulative_tokens));
        candidates.truncate(max_breakpoints);
        // Re-sort by section index for ordered output.
        candidates.sort_by_key(|bp| bp.after_section_index);
        candidates
    }

    /// Estimate the token savings from caching the stable prefix.
    ///
    /// Returns `(cached_tokens, dynamic_tokens)`. The `cached_tokens` portion
    /// only needs to be sent once and is then served from cache on subsequent
    /// turns, saving both latency and cost.
    pub fn estimate_cache_savings(&self) -> (usize, usize) {
        let mut cached = 0usize;
        let mut dynamic = 0usize;
        for section in &self.sections {
            match section.stability {
                SectionStability::Static | SectionStability::SemiStatic => {
                    cached += section.estimated_tokens;
                }
                SectionStability::Dynamic => {
                    dynamic += section.estimated_tokens;
                }
            }
        }
        (cached, dynamic)
    }

    /// Total estimated tokens across all sections.
    pub fn total_tokens(&self) -> usize {
        self.sections.iter().map(|s| s.estimated_tokens).sum()
    }
}

impl Default for CachePointManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Numeric rank for stability (higher = more stable).
fn stability_rank(s: SectionStability) -> u8 {
    match s {
        SectionStability::Static => 2,
        SectionStability::SemiStatic => 1,
        SectionStability::Dynamic => 0,
    }
}

// ---------------------------------------------------------------------------
// Cache hit tracking
// ---------------------------------------------------------------------------

/// Tracks cache hit/miss statistics for prompt caching.
#[derive(Debug, Clone)]
pub struct CacheHitTracker {
    /// Total number of cache lookups.
    hits: u64,
    /// Total number of cache misses.
    misses: u64,
    /// Token savings from cache hits (estimated).
    tokens_saved: u64,
    /// Per-section hit counts.
    section_hits: std::collections::HashMap<String, u64>,
    /// Per-section miss counts.
    section_misses: std::collections::HashMap<String, u64>,
}

impl CacheHitTracker {
    pub fn new() -> Self {
        Self {
            hits: 0,
            misses: 0,
            tokens_saved: 0,
            section_hits: std::collections::HashMap::new(),
            section_misses: std::collections::HashMap::new(),
        }
    }

    /// Record a cache hit for a section.
    pub fn record_hit(&mut self, section_label: &str, tokens: usize) {
        self.hits += 1;
        self.tokens_saved += tokens as u64;
        *self
            .section_hits
            .entry(section_label.to_string())
            .or_insert(0) += 1;
    }

    /// Record a cache miss for a section.
    pub fn record_miss(&mut self, section_label: &str) {
        self.misses += 1;
        *self
            .section_misses
            .entry(section_label.to_string())
            .or_insert(0) += 1;
    }

    /// Get total hits.
    pub fn total_hits(&self) -> u64 {
        self.hits
    }

    /// Get total misses.
    pub fn total_misses(&self) -> u64 {
        self.misses
    }

    /// Cache hit rate as a percentage (0.0 - 100.0).
    pub fn hit_rate(&self) -> f64 {
        let total = self.hits + self.misses;
        if total == 0 {
            return 0.0;
        }
        (self.hits as f64 / total as f64) * 100.0
    }

    /// Total tokens saved by cache hits.
    pub fn total_tokens_saved(&self) -> u64 {
        self.tokens_saved
    }

    /// Get the hit count for a specific section.
    pub fn section_hit_count(&self, label: &str) -> u64 {
        *self.section_hits.get(label).unwrap_or(&0)
    }

    /// Get the miss count for a specific section.
    pub fn section_miss_count(&self, label: &str) -> u64 {
        *self.section_misses.get(label).unwrap_or(&0)
    }

    /// Format a summary of cache statistics.
    pub fn format_summary(&self) -> String {
        format!(
            "Cache stats: {} hits, {} misses ({:.1}% hit rate), {} tokens saved",
            self.hits,
            self.misses,
            self.hit_rate(),
            self.tokens_saved,
        )
    }

    /// Reset all statistics.
    pub fn reset(&mut self) {
        self.hits = 0;
        self.misses = 0;
        self.tokens_saved = 0;
        self.section_hits.clear();
        self.section_misses.clear();
    }
}

impl Default for CacheHitTracker {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// LRU eviction for cached sections
// ---------------------------------------------------------------------------

/// An LRU cache for prompt sections.
///
/// Tracks the order in which sections were last used and evicts the least
/// recently used section when the cache exceeds a token budget.
#[derive(Debug)]
pub struct LruSectionCache {
    /// Sections in order from most recently used (front) to least recently used (back).
    entries: Vec<LruEntry>,
    /// Maximum total tokens allowed in the cache.
    max_tokens: usize,
}

#[derive(Debug, Clone)]
struct LruEntry {
    label: String,
    content: String,
    estimated_tokens: usize,
    /// Monotonically increasing access counter.
    last_access: u64,
}

impl LruSectionCache {
    pub fn new(max_tokens: usize) -> Self {
        Self {
            entries: Vec::new(),
            max_tokens,
        }
    }

    /// Insert or update a section in the cache.
    /// Returns labels of any evicted sections.
    pub fn insert(&mut self, label: &str, content: &str, tokens: usize) -> Vec<String> {
        let access = self.next_access_counter();

        // Update existing entry if present
        if let Some(entry) = self.entries.iter_mut().find(|e| e.label == label) {
            entry.content = content.to_string();
            entry.estimated_tokens = tokens;
            entry.last_access = access;
            return self.evict_if_needed();
        }

        // Insert new entry
        self.entries.push(LruEntry {
            label: label.to_string(),
            content: content.to_string(),
            estimated_tokens: tokens,
            last_access: access,
        });

        self.evict_if_needed()
    }

    /// Access (touch) a section, updating its LRU position.
    pub fn touch(&mut self, label: &str) -> bool {
        let access = self.next_access_counter();
        if let Some(entry) = self.entries.iter_mut().find(|e| e.label == label) {
            entry.last_access = access;
            true
        } else {
            false
        }
    }

    /// Get a section's content.
    pub fn get(&self, label: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|e| e.label == label)
            .map(|e| e.content.as_str())
    }

    /// Get current total tokens in the cache.
    pub fn current_tokens(&self) -> usize {
        self.entries.iter().map(|e| e.estimated_tokens).sum()
    }

    /// Get the number of entries in the cache.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Check if the cache is empty.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// List all labels in the cache, ordered by most recently used first.
    pub fn labels_by_recency(&self) -> Vec<&str> {
        let mut sorted = self.entries.iter().collect::<Vec<_>>();
        sorted.sort_by(|a, b| b.last_access.cmp(&a.last_access));
        sorted.iter().map(|e| e.label.as_str()).collect()
    }

    /// Remove a specific section.
    pub fn remove(&mut self, label: &str) -> bool {
        let len_before = self.entries.len();
        self.entries.retain(|e| e.label != label);
        self.entries.len() < len_before
    }

    /// Evict least recently used entries until total tokens fits within max_tokens.
    /// Returns labels of evicted entries.
    fn evict_if_needed(&mut self) -> Vec<String> {
        let mut evicted = Vec::new();

        while self.current_tokens() > self.max_tokens && !self.entries.is_empty() {
            // Find the entry with the lowest last_access
            let min_idx = self
                .entries
                .iter()
                .enumerate()
                .min_by_key(|(_, e)| e.last_access)
                .map(|(i, _)| i);

            if let Some(idx) = min_idx {
                evicted.push(self.entries[idx].label.clone());
                self.entries.remove(idx);
            } else {
                break;
            }
        }

        evicted
    }

    fn next_access_counter(&self) -> u64 {
        self.entries
            .iter()
            .map(|e| e.last_access)
            .max()
            .unwrap_or(0)
            + 1
    }
}

// ---------------------------------------------------------------------------
// Cache serialization for persistence
// ---------------------------------------------------------------------------

/// Serializable representation of cached prompt sections for persistence.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SerializableCacheState {
    /// Section entries with their content and metadata.
    pub sections: Vec<SerializableCacheEntry>,
    /// Cache statistics snapshot.
    pub stats: SerializableCacheStats,
    /// Timestamp when the cache was serialized.
    pub serialized_at: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SerializableCacheEntry {
    pub label: String,
    pub content_hash: String,
    pub estimated_tokens: usize,
    pub stability: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SerializableCacheStats {
    pub total_hits: u64,
    pub total_misses: u64,
    pub tokens_saved: u64,
}

impl CachePointManager {
    /// Serialize the current cache state for persistence.
    pub fn serialize_state(&self, tracker: &CacheHitTracker) -> SerializableCacheState {
        let sections = self
            .sections
            .iter()
            .map(|s| {
                // Compute a simple hash of content for change detection
                let content_hash = {
                    use sha2::Digest;
                    let mut hasher = sha2::Sha256::new();
                    hasher.update(s.content.as_bytes());
                    format!("{:x}", hasher.finalize())
                };
                let stability = match s.stability {
                    SectionStability::Static => "static",
                    SectionStability::SemiStatic => "semi_static",
                    SectionStability::Dynamic => "dynamic",
                };
                SerializableCacheEntry {
                    label: s.label.clone(),
                    content_hash,
                    estimated_tokens: s.estimated_tokens,
                    stability: stability.to_string(),
                }
            })
            .collect();

        SerializableCacheState {
            sections,
            stats: SerializableCacheStats {
                total_hits: tracker.total_hits(),
                total_misses: tracker.total_misses(),
                tokens_saved: tracker.total_tokens_saved(),
            },
            serialized_at: chrono::Local::now().to_rfc3339(),
        }
    }

    /// Serialize the cache state to a JSON string.
    pub fn serialize_to_json(&self, tracker: &CacheHitTracker) -> String {
        let state = self.serialize_state(tracker);
        serde_json::to_string_pretty(&state).unwrap_or_default()
    }

    /// Check if a serialized cache state is still valid (no content changes).
    ///
    /// Compares content hashes of the current sections against the serialized state.
    /// Returns the list of section labels that have changed.
    pub fn diff_with_serialized(&self, state: &SerializableCacheState) -> Vec<String> {
        let mut changed = Vec::new();

        let current_hashes: std::collections::HashMap<&str, String> = self
            .sections
            .iter()
            .map(|s| {
                use sha2::Digest;
                let mut hasher = sha2::Sha256::new();
                hasher.update(s.content.as_bytes());
                (s.label.as_str(), format!("{:x}", hasher.finalize()))
            })
            .collect();

        for entry in &state.sections {
            match current_hashes.get(entry.label.as_str()) {
                Some(hash) if *hash != entry.content_hash => {
                    changed.push(entry.label.clone());
                }
                None => {
                    changed.push(entry.label.clone());
                }
                _ => {}
            }
        }

        // Also check for new sections not in the serialized state
        let serialized_labels: std::collections::HashSet<&str> =
            state.sections.iter().map(|s| s.label.as_str()).collect();
        for section in &self.sections {
            if !serialized_labels.contains(section.label.as_str()) {
                changed.push(section.label.clone());
            }
        }

        changed
    }

    /// Estimate the total cache size in bytes (content + metadata overhead).
    pub fn estimate_cache_size_bytes(&self) -> usize {
        self.sections
            .iter()
            .map(|s| {
                s.content.len()
                    + s.label.len()
                    + 64 // metadata overhead estimate
            })
            .sum()
    }

    /// Optimal breakpoint placement using a weighted scoring algorithm.
    ///
    /// Scores each potential breakpoint position based on:
    /// - Stability transition weight (Static->Dynamic gets highest score)
    /// - Cumulative token count (prefer breakpoints that cache more tokens)
    /// - Minimum token threshold (skip breakpoints that cache too few tokens)
    pub fn insert_cache_points_weighted(
        &self,
        max_breakpoints: usize,
        min_cached_tokens: usize,
    ) -> Vec<CacheBreakpoint> {
        if self.sections.is_empty() || max_breakpoints == 0 {
            return Vec::new();
        }

        let mut scored_candidates: Vec<(CacheBreakpoint, f64)> = Vec::new();
        let mut cumulative = 0usize;

        for (i, section) in self.sections.iter().enumerate() {
            cumulative += section.estimated_tokens;

            if cumulative < min_cached_tokens {
                continue;
            }

            let next_stability = if i + 1 < self.sections.len() {
                stability_rank(self.sections[i + 1].stability)
            } else {
                0 // treat end-of-list as dynamic
            };

            let current_stability = stability_rank(section.stability);

            // Only place breakpoints at stability transitions or end of stable sections
            if current_stability <= next_stability {
                continue;
            }

            // Score: higher transition gap = higher score
            let transition_score = (current_stability - next_stability) as f64 * 10.0;

            // Bonus for caching more tokens
            let token_score = (cumulative as f64).ln();

            let total_score = transition_score + token_score;

            scored_candidates.push((
                CacheBreakpoint {
                    after_section_index: i,
                    cumulative_tokens: cumulative,
                },
                total_score,
            ));
        }

        // Sort by score descending
        scored_candidates.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        scored_candidates.truncate(max_breakpoints);

        // Re-sort by section index for ordered output
        scored_candidates.sort_by_key(|(bp, _)| bp.after_section_index);
        scored_candidates.into_iter().map(|(bp, _)| bp).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_manager() -> CachePointManager {
        let mut mgr = CachePointManager::new();
        mgr.add_section(
            PromptSection::new("base", "System prompt base", SectionStability::Static)
                .with_tokens(1000),
        );
        mgr.add_section(
            PromptSection::new("smartcode_md", "SMARTCODE.md content", SectionStability::SemiStatic)
                .with_tokens(500),
        );
        mgr.add_section(
            PromptSection::new("env", "Environment info", SectionStability::Dynamic)
                .with_tokens(200),
        );
        mgr.add_section(
            PromptSection::new("date", "Today is ...", SectionStability::Dynamic)
                .with_tokens(50),
        );
        mgr
    }

    #[test]
    fn test_insert_cache_points_basic() {
        let mgr = sample_manager();
        let bps = mgr.insert_cache_points(4);
        // Expect a breakpoint after the SemiStatic section (index 1) because
        // it transitions to Dynamic.
        assert!(!bps.is_empty());
        assert!(bps.iter().any(|bp| bp.after_section_index == 1));
    }

    #[test]
    fn test_insert_cache_points_respects_max() {
        let mgr = sample_manager();
        let bps = mgr.insert_cache_points(1);
        assert!(bps.len() <= 1);
    }

    #[test]
    fn test_insert_cache_points_empty_sections() {
        let mgr = CachePointManager::new();
        let bps = mgr.insert_cache_points(4);
        assert!(bps.is_empty());
    }

    #[test]
    fn test_insert_cache_points_zero_max() {
        let mgr = sample_manager();
        let bps = mgr.insert_cache_points(0);
        assert!(bps.is_empty());
    }

    #[test]
    fn test_estimate_cache_savings() {
        let mgr = sample_manager();
        let (cached, dynamic) = mgr.estimate_cache_savings();
        assert_eq!(cached, 1500); // 1000 + 500
        assert_eq!(dynamic, 250); // 200 + 50
    }

    #[test]
    fn test_total_tokens() {
        let mgr = sample_manager();
        assert_eq!(mgr.total_tokens(), 1750);
    }

    #[test]
    fn test_all_static_sections() {
        let mut mgr = CachePointManager::new();
        mgr.add_section(
            PromptSection::new("a", "aaa", SectionStability::Static).with_tokens(100),
        );
        mgr.add_section(
            PromptSection::new("b", "bbb", SectionStability::Static).with_tokens(200),
        );
        let bps = mgr.insert_cache_points(4);
        // Last static section should have a breakpoint.
        assert!(bps.iter().any(|bp| bp.after_section_index == 1));
    }

    #[test]
    fn test_all_dynamic_sections() {
        let mut mgr = CachePointManager::new();
        mgr.add_section(
            PromptSection::new("a", "aaa", SectionStability::Dynamic).with_tokens(100),
        );
        mgr.add_section(
            PromptSection::new("b", "bbb", SectionStability::Dynamic).with_tokens(200),
        );
        let bps = mgr.insert_cache_points(4);
        // No stable-to-dynamic transition, no breakpoints.
        assert!(bps.is_empty());
    }

    #[test]
    fn test_prompt_section_auto_token_estimate() {
        let section = PromptSection::new("test", "Hello world!", SectionStability::Static);
        // 12 chars / 4 + 1 = 4
        assert_eq!(section.estimated_tokens, 4);
    }

    #[test]
    fn test_default_cache_point_manager() {
        let mgr = CachePointManager::default();
        assert!(mgr.sections().is_empty());
    }

    // ── CacheHitTracker tests ──

    #[test]
    fn test_cache_hit_tracker_basic() {
        let mut tracker = CacheHitTracker::new();
        assert_eq!(tracker.total_hits(), 0);
        assert_eq!(tracker.total_misses(), 0);
        assert_eq!(tracker.hit_rate(), 0.0);
    }

    #[test]
    fn test_cache_hit_tracker_record() {
        let mut tracker = CacheHitTracker::new();
        tracker.record_hit("base", 1000);
        tracker.record_hit("base", 1000);
        tracker.record_miss("env");

        assert_eq!(tracker.total_hits(), 2);
        assert_eq!(tracker.total_misses(), 1);
        assert_eq!(tracker.total_tokens_saved(), 2000);
        assert_eq!(tracker.section_hit_count("base"), 2);
        assert_eq!(tracker.section_miss_count("env"), 1);
    }

    #[test]
    fn test_cache_hit_rate() {
        let mut tracker = CacheHitTracker::new();
        tracker.record_hit("a", 100);
        tracker.record_hit("b", 100);
        tracker.record_miss("c");
        // 2 hits / 3 total = 66.67%
        let rate = tracker.hit_rate();
        assert!(rate > 66.0 && rate < 67.0);
    }

    #[test]
    fn test_cache_hit_tracker_format_summary() {
        let mut tracker = CacheHitTracker::new();
        tracker.record_hit("base", 500);
        tracker.record_miss("env");
        let summary = tracker.format_summary();
        assert!(summary.contains("1 hits"));
        assert!(summary.contains("1 misses"));
        assert!(summary.contains("500 tokens saved"));
    }

    #[test]
    fn test_cache_hit_tracker_reset() {
        let mut tracker = CacheHitTracker::new();
        tracker.record_hit("a", 100);
        tracker.record_miss("b");
        tracker.reset();
        assert_eq!(tracker.total_hits(), 0);
        assert_eq!(tracker.total_misses(), 0);
        assert_eq!(tracker.total_tokens_saved(), 0);
    }

    // ── LruSectionCache tests ──

    #[test]
    fn test_lru_cache_basic() {
        let mut cache = LruSectionCache::new(1000);
        assert!(cache.is_empty());
        assert_eq!(cache.len(), 0);

        let evicted = cache.insert("a", "content a", 100);
        assert!(evicted.is_empty());
        assert_eq!(cache.len(), 1);
        assert_eq!(cache.get("a"), Some("content a"));
    }

    #[test]
    fn test_lru_cache_eviction() {
        let mut cache = LruSectionCache::new(200);
        cache.insert("a", "first", 100);
        cache.insert("b", "second", 100);
        // Cache is at capacity (200 tokens)

        // Insert a third entry, should evict "a" (least recently used)
        let evicted = cache.insert("c", "third", 100);
        assert!(evicted.contains(&"a".to_string()));
        assert!(cache.get("a").is_none());
        assert!(cache.get("b").is_some());
        assert!(cache.get("c").is_some());
    }

    #[test]
    fn test_lru_cache_touch_prevents_eviction() {
        let mut cache = LruSectionCache::new(200);
        cache.insert("a", "first", 100);
        cache.insert("b", "second", 100);

        // Touch "a" to make it most recently used
        cache.touch("a");

        // Insert "c", should evict "b" now (least recently used)
        let evicted = cache.insert("c", "third", 100);
        assert!(evicted.contains(&"b".to_string()));
        assert!(cache.get("a").is_some());
        assert!(cache.get("b").is_none());
        assert!(cache.get("c").is_some());
    }

    #[test]
    fn test_lru_cache_update_existing() {
        let mut cache = LruSectionCache::new(500);
        cache.insert("a", "original", 100);
        cache.insert("a", "updated", 100);
        assert_eq!(cache.len(), 1);
        assert_eq!(cache.get("a"), Some("updated"));
    }

    #[test]
    fn test_lru_cache_remove() {
        let mut cache = LruSectionCache::new(500);
        cache.insert("a", "content", 100);
        assert!(cache.remove("a"));
        assert!(!cache.remove("a")); // already removed
        assert!(cache.is_empty());
    }

    #[test]
    fn test_lru_cache_labels_by_recency() {
        let mut cache = LruSectionCache::new(1000);
        cache.insert("a", "first", 100);
        cache.insert("b", "second", 100);
        cache.insert("c", "third", 100);

        let labels = cache.labels_by_recency();
        assert_eq!(labels, vec!["c", "b", "a"]);

        // Touch "a"
        cache.touch("a");
        let labels = cache.labels_by_recency();
        assert_eq!(labels[0], "a");
    }

    #[test]
    fn test_lru_cache_current_tokens() {
        let mut cache = LruSectionCache::new(1000);
        cache.insert("a", "x", 100);
        cache.insert("b", "y", 200);
        assert_eq!(cache.current_tokens(), 300);
    }

    // ── Serialization tests ──

    #[test]
    fn test_serialize_state() {
        let mgr = sample_manager();
        let tracker = CacheHitTracker::new();
        let state = mgr.serialize_state(&tracker);
        assert_eq!(state.sections.len(), 4);
        assert!(!state.serialized_at.is_empty());
        assert_eq!(state.stats.total_hits, 0);
    }

    #[test]
    fn test_serialize_to_json() {
        let mgr = sample_manager();
        let tracker = CacheHitTracker::new();
        let json = mgr.serialize_to_json(&tracker);
        assert!(json.contains("\"label\""));
        assert!(json.contains("\"content_hash\""));
        assert!(json.contains("\"serialized_at\""));
    }

    #[test]
    fn test_diff_with_serialized_no_changes() {
        let mgr = sample_manager();
        let tracker = CacheHitTracker::new();
        let state = mgr.serialize_state(&tracker);
        let diff = mgr.diff_with_serialized(&state);
        assert!(diff.is_empty(), "No changes expected, got: {:?}", diff);
    }

    #[test]
    fn test_diff_with_serialized_content_changed() {
        let mgr = sample_manager();
        let tracker = CacheHitTracker::new();
        let state = mgr.serialize_state(&tracker);

        // Create a modified manager
        let mut mgr2 = CachePointManager::new();
        mgr2.add_section(
            PromptSection::new("base", "MODIFIED base content", SectionStability::Static)
                .with_tokens(1000),
        );
        mgr2.add_section(
            PromptSection::new("smartcode_md", "SMARTCODE.md content", SectionStability::SemiStatic)
                .with_tokens(500),
        );
        mgr2.add_section(
            PromptSection::new("env", "Environment info", SectionStability::Dynamic)
                .with_tokens(200),
        );
        mgr2.add_section(
            PromptSection::new("date", "Today is ...", SectionStability::Dynamic)
                .with_tokens(50),
        );

        let diff = mgr2.diff_with_serialized(&state);
        assert!(diff.contains(&"base".to_string()));
        assert!(!diff.contains(&"smartcode_md".to_string()));
    }

    #[test]
    fn test_estimate_cache_size_bytes() {
        let mgr = sample_manager();
        let size = mgr.estimate_cache_size_bytes();
        assert!(size > 0);
        // Should be at least the sum of content lengths
        let content_len: usize = mgr.sections().iter().map(|s| s.content.len()).sum();
        assert!(size >= content_len);
    }

    // ── Weighted breakpoint placement tests ──

    #[test]
    fn test_weighted_cache_points_basic() {
        let mgr = sample_manager();
        let bps = mgr.insert_cache_points_weighted(4, 0);
        assert!(!bps.is_empty());
        // Should have a breakpoint at the Static->SemiStatic or SemiStatic->Dynamic boundary
        assert!(bps.iter().any(|bp| bp.after_section_index == 0 || bp.after_section_index == 1));
    }

    #[test]
    fn test_weighted_cache_points_min_tokens() {
        let mgr = sample_manager();
        // Set min_cached_tokens very high, should get no breakpoints
        let bps = mgr.insert_cache_points_weighted(4, 99999);
        assert!(bps.is_empty());
    }

    #[test]
    fn test_weighted_cache_points_empty() {
        let mgr = CachePointManager::new();
        let bps = mgr.insert_cache_points_weighted(4, 0);
        assert!(bps.is_empty());
    }

    #[test]
    fn test_weighted_vs_basic_breakpoints() {
        let mgr = sample_manager();
        let basic = mgr.insert_cache_points(4);
        let weighted = mgr.insert_cache_points_weighted(4, 0);
        // Both should produce breakpoints at the stability transitions
        assert!(!basic.is_empty());
        assert!(!weighted.is_empty());
    }
}
