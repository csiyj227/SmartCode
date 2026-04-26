//! Memory index for fast keyword-based lookup.
//!
//! Maintains an inverted index mapping keywords to memory entry IDs,
//! supporting incremental updates and fuzzy matching via edit distance.

use std::collections::{HashMap, HashSet};

/// A lightweight descriptor for an indexed memory entry.
#[derive(Debug, Clone)]
pub struct IndexedEntry {
    /// Unique identifier.
    pub id: String,
    /// Human-readable title / name.
    pub title: String,
    /// Full text content used for indexing.
    pub content: String,
    /// Pre-extracted keywords (may be empty).
    pub keywords: Vec<String>,
    /// Creation timestamp (epoch seconds).
    pub created_at: u64,
}

/// Result returned by index search operations.
#[derive(Debug, Clone)]
pub struct IndexSearchResult {
    pub entry_id: String,
    pub score: f64,
    pub matched_keywords: Vec<String>,
}

/// An inverted index that maps keywords to entry IDs for fast lookup.
///
/// Supports exact search with relevance scoring, fuzzy matching via
/// Levenshtein edit distance, and incremental add / remove operations.
pub struct MemoryIndex {
    /// keyword -> set of entry IDs that contain the keyword
    inverted: HashMap<String, HashSet<String>>,
    /// entry ID -> IndexedEntry
    entries: HashMap<String, IndexedEntry>,
}

impl MemoryIndex {
    /// Create an empty index.
    pub fn new() -> Self {
        Self {
            inverted: HashMap::new(),
            entries: HashMap::new(),
        }
    }

    /// Number of entries currently in the index.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the index is empty.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    // ── Mutation ──────────────────────────────────────────────

    /// Add a single entry to the index (or update if the same ID already exists).
    pub fn add_entry(&mut self, entry: IndexedEntry) {
        // Remove stale postings if the entry already existed.
        if self.entries.contains_key(&entry.id) {
            self.remove_entry(&entry.id);
        }
        let tokens = Self::tokenize_entry(&entry);
        for token in &tokens {
            self.inverted
                .entry(token.clone())
                .or_default()
                .insert(entry.id.clone());
        }
        self.entries.insert(entry.id.clone(), entry);
    }

    /// Remove an entry by ID. Returns `true` if it existed.
    pub fn remove_entry(&mut self, id: &str) -> bool {
        if let Some(entry) = self.entries.remove(id) {
            let tokens = Self::tokenize_entry(&entry);
            for token in &tokens {
                if let Some(set) = self.inverted.get_mut(token.as_str()) {
                    set.remove(id);
                    if set.is_empty() {
                        self.inverted.remove(token.as_str());
                    }
                }
            }
            true
        } else {
            false
        }
    }

    /// Rebuild the entire index from a collection of entries.
    pub fn rebuild_index(&mut self, entries: Vec<IndexedEntry>) {
        self.inverted.clear();
        self.entries.clear();
        for entry in entries {
            self.add_entry(entry);
        }
    }

    // ── Search ───────────────────────────────────────────────

    /// Search the index with exact keyword matching.
    ///
    /// Each query token is looked up in the inverted index.  An entry's score
    /// is proportional to the number of distinct query tokens it matches
    /// weighted by inverse document frequency (log(N/df)).
    pub fn search(&self, query: &str, max_results: usize) -> Vec<IndexSearchResult> {
        let query_tokens = tokenize(query);
        if query_tokens.is_empty() || self.entries.is_empty() {
            return Vec::new();
        }
        let n = self.entries.len() as f64;

        let mut scores: HashMap<String, (f64, Vec<String>)> = HashMap::new();

        for token in &query_tokens {
            if let Some(ids) = self.inverted.get(token) {
                let idf = (n / ids.len() as f64).ln().max(0.1);
                for id in ids {
                    let e = scores.entry(id.clone()).or_insert_with(|| (0.0, Vec::new()));
                    e.0 += idf;
                    if !e.1.contains(token) {
                        e.1.push(token.clone());
                    }
                }
            }
        }

        let mut results: Vec<IndexSearchResult> = scores
            .into_iter()
            .map(|(id, (score, kw))| IndexSearchResult {
                entry_id: id,
                score,
                matched_keywords: kw,
            })
            .collect();

        results.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
        results.truncate(max_results);
        results
    }

    /// Fuzzy search using Levenshtein edit distance.
    ///
    /// For each query token, any index keyword within `max_distance` edits is
    /// considered a match.  Closer matches receive a higher score.
    pub fn fuzzy_search(
        &self,
        query: &str,
        max_distance: usize,
        max_results: usize,
    ) -> Vec<IndexSearchResult> {
        let query_tokens = tokenize(query);
        if query_tokens.is_empty() || self.entries.is_empty() {
            return Vec::new();
        }
        let n = self.entries.len() as f64;

        let mut scores: HashMap<String, (f64, Vec<String>)> = HashMap::new();

        for q_token in &query_tokens {
            for (keyword, ids) in &self.inverted {
                let dist = edit_distance(q_token, keyword);
                if dist > max_distance {
                    continue;
                }
                // Score: closer distance -> higher contribution.
                let closeness = 1.0 - (dist as f64 / (max_distance as f64 + 1.0));
                let idf = (n / ids.len() as f64).ln().max(0.1);
                let contribution = closeness * idf;

                for id in ids {
                    let e = scores.entry(id.clone()).or_insert_with(|| (0.0, Vec::new()));
                    e.0 += contribution;
                    if !e.1.contains(keyword) {
                        e.1.push(keyword.clone());
                    }
                }
            }
        }

        let mut results: Vec<IndexSearchResult> = scores
            .into_iter()
            .map(|(id, (score, kw))| IndexSearchResult {
                entry_id: id,
                score,
                matched_keywords: kw,
            })
            .collect();

        results.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
        results.truncate(max_results);
        results
    }

    /// Retrieve an entry by its ID.
    pub fn get_entry(&self, id: &str) -> Option<&IndexedEntry> {
        self.entries.get(id)
    }

    /// Return all keywords present in the index.
    pub fn all_keywords(&self) -> Vec<String> {
        self.inverted.keys().cloned().collect()
    }

    // ── Helpers ──────────────────────────────────────────────

    fn tokenize_entry(entry: &IndexedEntry) -> Vec<String> {
        let combined = format!(
            "{} {} {}",
            entry.title,
            entry.content,
            entry.keywords.join(" ")
        );
        tokenize(&combined)
    }
}

// ── Free functions ───────────────────────────────────────────

/// Tokenize text into lowercase alphanumeric words, filtering out very short
/// tokens and common English stop words.
fn tokenize(text: &str) -> Vec<String> {
    let stop: HashSet<&str> = [
        "the", "a", "an", "is", "are", "was", "were", "be", "been", "have",
        "has", "had", "do", "does", "did", "will", "would", "could", "should",
        "to", "of", "in", "for", "on", "with", "at", "by", "from", "and",
        "but", "or", "not", "if", "it", "its", "this", "that",
    ]
    .iter()
    .copied()
    .collect();

    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| s.len() >= 2 && !stop.contains(s))
        .map(|s| s.to_string())
        .collect()
}

/// Compute the Levenshtein edit distance between two strings.
pub fn edit_distance(a: &str, b: &str) -> usize {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let m = a_chars.len();
    let n = b_chars.len();

    if m == 0 {
        return n;
    }
    if n == 0 {
        return m;
    }

    let mut prev = vec![0usize; n + 1];
    let mut curr = vec![0usize; n + 1];

    for j in 0..=n {
        prev[j] = j;
    }

    for i in 1..=m {
        curr[0] = i;
        for j in 1..=n {
            let cost = if a_chars[i - 1] == b_chars[j - 1] { 0 } else { 1 };
            curr[j] = (prev[j] + 1)
                .min(curr[j - 1] + 1)
                .min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }

    prev[n]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_entry(id: &str, title: &str, content: &str, keywords: &[&str]) -> IndexedEntry {
        IndexedEntry {
            id: id.to_string(),
            title: title.to_string(),
            content: content.to_string(),
            keywords: keywords.iter().map(|s| s.to_string()).collect(),
            created_at: 1000,
        }
    }

    fn sample_entries() -> Vec<IndexedEntry> {
        vec![
            make_entry("1", "rust setup", "Install Rust using rustup and cargo", &["rust", "cargo"]),
            make_entry("2", "python env", "Use virtualenv for Python projects", &["python"]),
            make_entry("3", "testing rust", "Run cargo test for unit tests", &["rust", "testing"]),
            make_entry("4", "docker deploy", "Deploy with Docker containers", &["docker", "deploy"]),
        ]
    }

    #[test]
    fn test_add_and_len() {
        let mut idx = MemoryIndex::new();
        assert!(idx.is_empty());
        idx.add_entry(make_entry("a", "hello", "world", &[]));
        assert_eq!(idx.len(), 1);
        idx.add_entry(make_entry("b", "foo", "bar", &[]));
        assert_eq!(idx.len(), 2);
    }

    #[test]
    fn test_remove_entry() {
        let mut idx = MemoryIndex::new();
        idx.add_entry(make_entry("a", "hello", "world", &[]));
        assert_eq!(idx.len(), 1);
        assert!(idx.remove_entry("a"));
        assert!(idx.is_empty());
        assert!(!idx.remove_entry("nonexistent"));
    }

    #[test]
    fn test_rebuild_index() {
        let mut idx = MemoryIndex::new();
        idx.add_entry(make_entry("old", "stale", "data", &[]));
        idx.rebuild_index(sample_entries());
        assert_eq!(idx.len(), 4);
        assert!(idx.get_entry("old").is_none());
        assert!(idx.get_entry("1").is_some());
    }

    #[test]
    fn test_search_exact_match() {
        let mut idx = MemoryIndex::new();
        idx.rebuild_index(sample_entries());
        let results = idx.search("rust cargo", 10);
        assert!(!results.is_empty());
        // Entries 1 and 3 mention rust
        let ids: Vec<&str> = results.iter().map(|r| r.entry_id.as_str()).collect();
        assert!(ids.contains(&"1"));
        assert!(ids.contains(&"3"));
    }

    #[test]
    fn test_search_no_match() {
        let mut idx = MemoryIndex::new();
        idx.rebuild_index(sample_entries());
        let results = idx.search("kubernetes helm", 10);
        assert!(results.is_empty());
    }

    #[test]
    fn test_search_empty_query() {
        let mut idx = MemoryIndex::new();
        idx.rebuild_index(sample_entries());
        let results = idx.search("", 10);
        assert!(results.is_empty());
    }

    #[test]
    fn test_search_max_results() {
        let mut idx = MemoryIndex::new();
        idx.rebuild_index(sample_entries());
        let results = idx.search("rust", 1);
        assert_eq!(results.len(), 1);
    }

    #[test]
    fn test_edit_distance_identical() {
        assert_eq!(edit_distance("hello", "hello"), 0);
    }

    #[test]
    fn test_edit_distance_one_off() {
        assert_eq!(edit_distance("hello", "helo"), 1);
        assert_eq!(edit_distance("kitten", "sitten"), 1);
    }

    #[test]
    fn test_edit_distance_empty() {
        assert_eq!(edit_distance("", "abc"), 3);
        assert_eq!(edit_distance("abc", ""), 3);
        assert_eq!(edit_distance("", ""), 0);
    }

    #[test]
    fn test_fuzzy_search_typo() {
        let mut idx = MemoryIndex::new();
        idx.rebuild_index(sample_entries());
        // "rut" is 1 edit away from "rust"
        let results = idx.fuzzy_search("rut", 1, 10);
        assert!(!results.is_empty());
        let ids: Vec<&str> = results.iter().map(|r| r.entry_id.as_str()).collect();
        assert!(ids.contains(&"1") || ids.contains(&"3"));
    }

    #[test]
    fn test_fuzzy_search_no_match_strict() {
        let mut idx = MemoryIndex::new();
        idx.rebuild_index(sample_entries());
        // "zzzzz" is far from anything
        let results = idx.fuzzy_search("zzzzz", 1, 10);
        assert!(results.is_empty());
    }

    #[test]
    fn test_add_entry_overwrites_existing() {
        let mut idx = MemoryIndex::new();
        idx.add_entry(make_entry("1", "old title", "old content", &["old"]));
        idx.add_entry(make_entry("1", "new title", "new content", &["new"]));
        assert_eq!(idx.len(), 1);
        let entry = idx.get_entry("1").unwrap();
        assert_eq!(entry.title, "new title");
    }

    #[test]
    fn test_all_keywords_populated() {
        let mut idx = MemoryIndex::new();
        idx.add_entry(make_entry("1", "alpha", "beta gamma", &[]));
        let kw = idx.all_keywords();
        assert!(kw.contains(&"alpha".to_string()));
        assert!(kw.contains(&"beta".to_string()));
        assert!(kw.contains(&"gamma".to_string()));
    }
}
