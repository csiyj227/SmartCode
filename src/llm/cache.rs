use std::collections::HashMap;
use std::time::{Duration, Instant};

// ─── Cache Configuration ───

/// Configuration for prompt caching behavior.
#[derive(Debug, Clone)]
pub struct CacheConfig {
    /// Whether caching is enabled.
    pub enabled: bool,
    /// Maximum number of cache entries.
    pub max_entries: usize,
    /// Time-to-live for cache entries.
    pub ttl: Duration,
    /// Minimum token savings required to cache an entry.
    pub min_token_savings: usize,
}

impl Default for CacheConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_entries: 256,
            ttl: Duration::from_secs(3600), // 1 hour
            min_token_savings: 100,
        }
    }
}

// ─── Cache Entry ───

/// A single cached prompt prefix entry.
#[derive(Debug, Clone)]
pub struct CacheEntry {
    /// Hash of the prompt prefix used as the key.
    pub key_hash: String,
    /// Number of tokens this entry represents.
    pub token_count: usize,
    /// When the entry was created.
    pub created_at: Instant,
    /// Number of cache hits.
    pub hit_count: u64,
    /// When the entry was last hit.
    pub last_hit: Instant,
}

impl CacheEntry {
    /// Check whether this entry has expired given a TTL.
    pub fn is_expired(&self, ttl: Duration) -> bool {
        self.created_at.elapsed() > ttl
    }
}

// ─── Cache Statistics ───

/// Aggregate statistics for the prompt cache.
#[derive(Debug, Clone, Default)]
pub struct CacheStats {
    /// Current number of entries in the cache.
    pub entries: usize,
    /// Total cache hits.
    pub hits: u64,
    /// Total cache misses.
    pub misses: u64,
    /// Total tokens saved across all hits.
    pub tokens_saved: u64,
    /// Hit rate as a fraction (0.0 to 1.0).
    pub hit_rate: f64,
}

// ─── Prompt Cache ───

/// Caches repeated prompt prefixes to reduce token costs.
///
/// When the same system prompt or conversation prefix is sent repeatedly,
/// the cache records the prefix hash so that callers can mark those
/// segments for API-level caching (e.g. Anthropic's `cache_control`).
pub struct PromptCache {
    /// Cache configuration.
    config: CacheConfig,
    /// Stored entries keyed by their hash.
    entries: HashMap<String, CacheEntry>,
    /// Running count of total hits.
    total_hits: u64,
    /// Running count of total misses.
    total_misses: u64,
    /// Running count of tokens saved.
    total_tokens_saved: u64,
}

impl PromptCache {
    /// Create a new prompt cache with the given configuration.
    pub fn new(config: CacheConfig) -> Self {
        Self {
            config,
            entries: HashMap::new(),
            total_hits: 0,
            total_misses: 0,
            total_tokens_saved: 0,
        }
    }

    /// Look up a cached entry by key hash.
    ///
    /// On a hit the entry's counters are updated and `Some` is returned.
    /// On a miss, `None` is returned and the miss counter is incremented.
    pub fn get(&mut self, key_hash: &str) -> Option<&CacheEntry> {
        if !self.config.enabled {
            self.total_misses += 1;
            return None;
        }

        // Check expiry first
        let expired = self
            .entries
            .get(key_hash)
            .map_or(false, |e| e.is_expired(self.config.ttl));
        if expired {
            self.entries.remove(key_hash);
            self.total_misses += 1;
            return None;
        }

        if let Some(entry) = self.entries.get_mut(key_hash) {
            entry.hit_count += 1;
            entry.last_hit = Instant::now();
            self.total_hits += 1;
            self.total_tokens_saved += entry.token_count as u64;
            // Re-borrow as immutable
            return self.entries.get(key_hash);
        }

        self.total_misses += 1;
        None
    }

    /// Insert or update a cache entry.
    ///
    /// If the token count is below `min_token_savings`, the entry is not
    /// stored. If the cache is full, the least-recently-hit entry is evicted.
    pub fn set(&mut self, key_hash: String, token_count: usize) {
        if !self.config.enabled {
            return;
        }
        if token_count < self.config.min_token_savings {
            return;
        }

        // Evict if at capacity
        if self.entries.len() >= self.config.max_entries && !self.entries.contains_key(&key_hash) {
            self.evict_lru();
        }

        let now = Instant::now();
        self.entries.insert(
            key_hash.clone(),
            CacheEntry {
                key_hash,
                token_count,
                created_at: now,
                hit_count: 0,
                last_hit: now,
            },
        );
    }

    /// Remove a specific entry by key hash.
    pub fn invalidate(&mut self, key_hash: &str) -> bool {
        self.entries.remove(key_hash).is_some()
    }

    /// Return current cache statistics.
    pub fn stats(&self) -> CacheStats {
        let total = self.total_hits + self.total_misses;
        let hit_rate = if total > 0 {
            self.total_hits as f64 / total as f64
        } else {
            0.0
        };
        CacheStats {
            entries: self.entries.len(),
            hits: self.total_hits,
            misses: self.total_misses,
            tokens_saved: self.total_tokens_saved,
            hit_rate,
        }
    }

    /// Remove all expired entries.
    pub fn cleanup_expired(&mut self) -> usize {
        let ttl = self.config.ttl;
        let before = self.entries.len();
        self.entries.retain(|_, e| !e.is_expired(ttl));
        before - self.entries.len()
    }

    /// Total tokens saved across all cache hits.
    pub fn total_savings(&self) -> u64 {
        self.total_tokens_saved
    }

    /// Current hit rate as a fraction (0.0 to 1.0).
    pub fn hit_rate(&self) -> f64 {
        let total = self.total_hits + self.total_misses;
        if total > 0 {
            self.total_hits as f64 / total as f64
        } else {
            0.0
        }
    }

    /// Evict the least-recently-hit entry.
    fn evict_lru(&mut self) {
        if let Some(lru_key) = self
            .entries
            .iter()
            .min_by_key(|(_, e)| e.last_hit)
            .map(|(k, _)| k.clone())
        {
            self.entries.remove(&lru_key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_cache() -> PromptCache {
        PromptCache::new(CacheConfig::default())
    }

    #[test]
    fn test_new_cache_is_empty() {
        let cache = default_cache();
        let stats = cache.stats();
        assert_eq!(stats.entries, 0);
        assert_eq!(stats.hits, 0);
        assert_eq!(stats.misses, 0);
    }

    #[test]
    fn test_set_and_get() {
        let mut cache = default_cache();
        cache.set("abc123".to_string(), 500);
        assert_eq!(cache.stats().entries, 1);

        let entry = cache.get("abc123");
        assert!(entry.is_some());
        assert_eq!(entry.unwrap().token_count, 500);
        assert_eq!(cache.stats().hits, 1);
    }

    #[test]
    fn test_get_miss() {
        let mut cache = default_cache();
        assert!(cache.get("nonexistent").is_none());
        assert_eq!(cache.stats().misses, 1);
    }

    #[test]
    fn test_set_below_min_token_savings_ignored() {
        let mut cache = PromptCache::new(CacheConfig {
            min_token_savings: 200,
            ..CacheConfig::default()
        });
        cache.set("small".to_string(), 50);
        assert_eq!(cache.stats().entries, 0);
    }

    #[test]
    fn test_invalidate() {
        let mut cache = default_cache();
        cache.set("key1".to_string(), 300);
        assert!(cache.invalidate("key1"));
        assert!(!cache.invalidate("key1")); // already removed
        assert_eq!(cache.stats().entries, 0);
    }

    #[test]
    fn test_hit_rate() {
        let mut cache = default_cache();
        cache.set("k".to_string(), 200);
        cache.get("k"); // hit
        cache.get("missing"); // miss
        let rate = cache.hit_rate();
        assert!((rate - 0.5).abs() < 0.01);
    }

    #[test]
    fn test_total_savings() {
        let mut cache = default_cache();
        cache.set("k".to_string(), 1000);
        cache.get("k");
        cache.get("k");
        assert_eq!(cache.total_savings(), 2000);
    }

    #[test]
    fn test_eviction_at_max_entries() {
        let mut cache = PromptCache::new(CacheConfig {
            max_entries: 2,
            min_token_savings: 1,
            ..CacheConfig::default()
        });
        cache.set("a".to_string(), 100);
        cache.set("b".to_string(), 200);
        // Touch "a" so "b" becomes LRU
        cache.get("a");
        cache.set("c".to_string(), 300);
        assert_eq!(cache.stats().entries, 2);
        // "b" should have been evicted
        assert!(cache.get("b").is_none());
    }

    #[test]
    fn test_disabled_cache() {
        let mut cache = PromptCache::new(CacheConfig {
            enabled: false,
            ..CacheConfig::default()
        });
        cache.set("k".to_string(), 500);
        assert_eq!(cache.stats().entries, 0);
        assert!(cache.get("k").is_none());
    }

    #[test]
    fn test_cleanup_expired() {
        let mut cache = PromptCache::new(CacheConfig {
            ttl: Duration::from_millis(0), // immediate expiry
            min_token_savings: 1,
            ..CacheConfig::default()
        });
        cache.set("old".to_string(), 100);
        // The entry is already expired (ttl=0)
        let removed = cache.cleanup_expired();
        assert_eq!(removed, 1);
        assert_eq!(cache.stats().entries, 0);
    }

    #[test]
    fn test_cache_stats_structure() {
        let mut cache = default_cache();
        cache.set("x".to_string(), 500);
        cache.get("x");
        cache.get("y");
        let stats = cache.stats();
        assert_eq!(stats.entries, 1);
        assert_eq!(stats.hits, 1);
        assert_eq!(stats.misses, 1);
        assert_eq!(stats.tokens_saved, 500);
        assert!((stats.hit_rate - 0.5).abs() < 0.01);
    }
}
