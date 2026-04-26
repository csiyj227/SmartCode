use std::collections::{HashMap, HashSet};

/// A searchable representation of a memory entry.
#[derive(Debug, Clone)]
pub struct SearchableEntry {
    pub id: String,
    pub name: String,
    pub content: String,
    pub memory_type: String,
    pub keywords: Vec<String>,
    pub created_at: u64,
}

/// A single search result with relevance scoring.
#[derive(Debug, Clone)]
pub struct SearchResult {
    pub entry_id: String,
    pub score: f64,
    pub matched_terms: Vec<String>,
}

/// In-memory search engine for memory entries.
///
/// Supports keyword-based search with TF-IDF scoring,
/// similarity matching, and type/recency filtering.
pub struct MemorySearchEngine {
    entries_cache: Vec<SearchableEntry>,
    /// Inverted index: term -> list of (entry_index, term_frequency)
    inverted_index: HashMap<String, Vec<(usize, f64)>>,
}

impl MemorySearchEngine {
    /// Create a new empty search engine.
    pub fn new() -> Self {
        Self {
            entries_cache: Vec::new(),
            inverted_index: HashMap::new(),
        }
    }

    /// Build the keyword index from a set of entries.
    pub fn index_entries(&mut self, entries: Vec<SearchableEntry>) {
        self.entries_cache = entries;
        self.inverted_index.clear();

        for (idx, entry) in self.entries_cache.iter().enumerate() {
            let text = format!("{} {} {}", entry.name, entry.content, entry.keywords.join(" "));
            let words = tokenize(&text);
            let total = words.len() as f64;
            if total == 0.0 {
                continue;
            }

            // Count term frequencies
            let mut freq: HashMap<String, usize> = HashMap::new();
            for w in &words {
                *freq.entry(w.clone()).or_insert(0) += 1;
            }

            for (term, count) in freq {
                let tf = count as f64 / total;
                self.inverted_index
                    .entry(term)
                    .or_insert_with(Vec::new)
                    .push((idx, tf));
            }
        }
    }

    /// Search entries by query string using TF-IDF scoring.
    pub fn search(&self, query: &str, max_results: usize) -> Vec<SearchResult> {
        let query_terms = tokenize(query);
        if query_terms.is_empty() {
            return Vec::new();
        }

        let num_docs = self.entries_cache.len() as f64;
        if num_docs == 0.0 {
            return Vec::new();
        }

        // Accumulate scores per entry
        let mut scores: HashMap<usize, (f64, Vec<String>)> = HashMap::new();

        for term in &query_terms {
            if let Some(postings) = self.inverted_index.get(term) {
                // IDF = log(N / df)
                let df = postings.len() as f64;
                let idf = (num_docs / df).ln().max(0.0);

                for &(idx, tf) in postings {
                    let tfidf = tf * idf;
                    let entry = scores.entry(idx).or_insert_with(|| (0.0, Vec::new()));
                    entry.0 += tfidf;
                    if !entry.1.contains(term) {
                        entry.1.push(term.clone());
                    }
                }
            }
        }

        let mut results: Vec<SearchResult> = scores
            .into_iter()
            .map(|(idx, (score, matched))| SearchResult {
                entry_id: self.entries_cache[idx].id.clone(),
                score,
                matched_terms: matched,
            })
            .collect();

        rank_results(&mut results);
        results.truncate(max_results);
        results
    }

    /// Find entries similar to a given entry by ID.
    pub fn find_similar(&self, entry_id: &str, max_results: usize) -> Vec<SearchResult> {
        let source = match self.entries_cache.iter().find(|e| e.id == entry_id) {
            Some(e) => e,
            None => return Vec::new(),
        };

        let source_text = format!("{} {}", source.name, source.content);
        let source_words: HashSet<String> = tokenize(&source_text).into_iter().collect();

        let mut results: Vec<SearchResult> = self
            .entries_cache
            .iter()
            .filter(|e| e.id != entry_id)
            .map(|e| {
                let other_text = format!("{} {}", e.name, e.content);
                let score = calculate_similarity(&source_text, &other_text);
                let other_words: HashSet<String> = tokenize(&other_text).into_iter().collect();
                let matched: Vec<String> = source_words.intersection(&other_words).cloned().collect();
                SearchResult {
                    entry_id: e.id.clone(),
                    score,
                    matched_terms: matched,
                }
            })
            .filter(|r| r.score > 0.0)
            .collect();

        rank_results(&mut results);
        results.truncate(max_results);
        results
    }

    /// Find entries filtered by memory type.
    pub fn find_by_type(&self, memory_type: &str) -> Vec<&SearchableEntry> {
        self.entries_cache
            .iter()
            .filter(|e| e.memory_type == memory_type)
            .collect()
    }

    /// Find the most recent entries, up to `count`.
    pub fn find_recent(&self, count: usize) -> Vec<&SearchableEntry> {
        let mut sorted: Vec<&SearchableEntry> = self.entries_cache.iter().collect();
        sorted.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        sorted.truncate(count);
        sorted
    }

    /// Return the number of indexed entries.
    pub fn entry_count(&self) -> usize {
        self.entries_cache.len()
    }

    /// Multi-field search with separate weights for name, content, and type fields.
    pub fn search_multi_field(
        &self,
        query: &str,
        field_weights: &FieldWeights,
        max_results: usize,
    ) -> Vec<SearchResult> {
        let query_terms = tokenize(query);
        if query_terms.is_empty() || self.entries_cache.is_empty() {
            return Vec::new();
        }

        let mut scores: HashMap<usize, (f64, Vec<String>)> = HashMap::new();

        for (idx, entry) in self.entries_cache.iter().enumerate() {
            let name_tokens = tokenize(&entry.name);
            let content_tokens = tokenize(&entry.content);
            let type_tokens = tokenize(&entry.memory_type);

            let mut total_score = 0.0;
            let mut matched = Vec::new();

            for term in &query_terms {
                let name_tf = term_frequency(term, &name_tokens);
                let content_tf = term_frequency(term, &content_tokens);
                let type_tf = term_frequency(term, &type_tokens);

                let weighted = name_tf * field_weights.name
                    + content_tf * field_weights.content
                    + type_tf * field_weights.memory_type;

                if weighted > 0.0 {
                    // Apply IDF
                    let df = self.inverted_index.get(term).map_or(1, |p| p.len()) as f64;
                    let idf = (self.entries_cache.len() as f64 / df).ln().max(0.0);
                    total_score += weighted * idf;
                    if !matched.contains(term) {
                        matched.push(term.clone());
                    }
                }
            }

            if total_score > 0.0 {
                scores.insert(idx, (total_score, matched));
            }
        }

        let mut results: Vec<SearchResult> = scores
            .into_iter()
            .map(|(idx, (score, matched))| SearchResult {
                entry_id: self.entries_cache[idx].id.clone(),
                score,
                matched_terms: matched,
            })
            .collect();

        rank_results(&mut results);
        results.truncate(max_results);
        results
    }

    /// Search with a time-based decay factor applied to scores.
    ///
    /// More recent entries receive higher scores. `half_life_secs` controls
    /// the rate of decay: after `half_life_secs` seconds, the decay factor is 0.5.
    pub fn search_with_decay(
        &self,
        query: &str,
        now: u64,
        half_life_secs: u64,
        max_results: usize,
    ) -> Vec<SearchResult> {
        let mut results = self.search(query, self.entries_cache.len());

        if half_life_secs == 0 {
            results.truncate(max_results);
            return results;
        }

        let ln2 = std::f64::consts::LN_2;
        let decay_rate = ln2 / half_life_secs as f64;

        for result in &mut results {
            if let Some(entry) = self.entries_cache.iter().find(|e| e.id == result.entry_id) {
                let age_secs = now.saturating_sub(entry.created_at);
                let decay = (-decay_rate * age_secs as f64).exp();
                result.score *= decay;
            }
        }

        rank_results(&mut results);
        results.truncate(max_results);
        results
    }

    /// Fuzzy search using edit distance for approximate matching.
    ///
    /// `max_distance` controls how many edits are tolerated per term.
    pub fn fuzzy_search(
        &self,
        query: &str,
        max_distance: usize,
        max_results: usize,
    ) -> Vec<SearchResult> {
        let query_terms = tokenize(query);
        if query_terms.is_empty() || self.entries_cache.is_empty() {
            return Vec::new();
        }

        let mut scores: HashMap<usize, (f64, Vec<String>)> = HashMap::new();
        let all_index_terms: Vec<&String> = self.inverted_index.keys().collect();

        for query_term in &query_terms {
            // Find index terms within edit distance
            for index_term in &all_index_terms {
                let dist = edit_distance(query_term, index_term);
                if dist <= max_distance {
                    // Closer match => higher score contribution
                    let similarity = 1.0 - (dist as f64 / (query_term.len().max(index_term.len()) as f64 + 1.0));
                    if let Some(postings) = self.inverted_index.get(*index_term) {
                        let idf = (self.entries_cache.len() as f64 / postings.len() as f64).ln().max(0.0);
                        for &(idx, tf) in postings {
                            let entry = scores.entry(idx).or_insert_with(|| (0.0, Vec::new()));
                            entry.0 += tf * idf * similarity;
                            if !entry.1.contains(*index_term) {
                                entry.1.push((*index_term).clone());
                            }
                        }
                    }
                }
            }
        }

        let mut results: Vec<SearchResult> = scores
            .into_iter()
            .map(|(idx, (score, matched))| SearchResult {
                entry_id: self.entries_cache[idx].id.clone(),
                score,
                matched_terms: matched,
            })
            .collect();

        rank_results(&mut results);
        results.truncate(max_results);
        results
    }

    /// Rebuild the search index from the current entries_cache.
    pub fn rebuild_index(&mut self) {
        let entries = std::mem::take(&mut self.entries_cache);
        self.index_entries(entries);
    }

    /// Add a single entry to the index without full rebuild.
    pub fn add_entry(&mut self, entry: SearchableEntry) {
        let idx = self.entries_cache.len();
        let text = format!("{} {} {}", entry.name, entry.content, entry.keywords.join(" "));
        let words = tokenize(&text);
        let total = words.len() as f64;

        self.entries_cache.push(entry);

        if total == 0.0 {
            return;
        }

        let mut freq: HashMap<String, usize> = HashMap::new();
        for w in &words {
            *freq.entry(w.clone()).or_insert(0) += 1;
        }

        for (term, count) in freq {
            let tf = count as f64 / total;
            self.inverted_index
                .entry(term)
                .or_insert_with(Vec::new)
                .push((idx, tf));
        }
    }

    /// Remove an entry by ID and rebuild the index.
    pub fn remove_entry(&mut self, entry_id: &str) -> bool {
        let before = self.entries_cache.len();
        self.entries_cache.retain(|e| e.id != entry_id);
        if self.entries_cache.len() < before {
            self.rebuild_index();
            true
        } else {
            false
        }
    }

    /// Get index statistics.
    pub fn index_stats(&self) -> IndexStats {
        let total_postings: usize = self.inverted_index.values().map(|v| v.len()).sum();
        IndexStats {
            entry_count: self.entries_cache.len(),
            unique_terms: self.inverted_index.len(),
            total_postings,
            avg_terms_per_entry: if self.entries_cache.is_empty() {
                0.0
            } else {
                total_postings as f64 / self.entries_cache.len() as f64
            },
        }
    }
}

/// Sort search results by score descending.
pub fn rank_results(results: &mut Vec<SearchResult>) {
    results.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
}

/// Simple keyword extraction: lowercase, split on non-alphanumeric,
/// filter short words and common stop words.
pub fn extract_keywords(text: &str) -> Vec<String> {
    let stop_words: HashSet<&str> = [
        "the", "a", "an", "is", "are", "was", "were", "be", "been",
        "being", "have", "has", "had", "do", "does", "did", "will",
        "would", "could", "should", "may", "might", "can", "shall",
        "to", "of", "in", "for", "on", "with", "at", "by", "from",
        "as", "into", "through", "during", "before", "after", "and",
        "but", "or", "not", "no", "if", "then", "else", "when",
        "it", "its", "this", "that", "these", "those",
    ]
    .iter()
    .copied()
    .collect();

    tokenize(text)
        .into_iter()
        .filter(|w| w.len() >= 3 && !stop_words.contains(w.as_str()))
        .collect()
}

/// Jaccard similarity on word sets of two strings.
pub fn calculate_similarity(a: &str, b: &str) -> f64 {
    let set_a: HashSet<String> = tokenize(a).into_iter().collect();
    let set_b: HashSet<String> = tokenize(b).into_iter().collect();

    if set_a.is_empty() && set_b.is_empty() {
        return 0.0;
    }

    let intersection = set_a.intersection(&set_b).count() as f64;
    let union = set_a.union(&set_b).count() as f64;

    if union == 0.0 {
        0.0
    } else {
        intersection / union
    }
}

/// Weights for multi-field search scoring.
#[derive(Debug, Clone)]
pub struct FieldWeights {
    pub name: f64,
    pub content: f64,
    pub memory_type: f64,
}

impl Default for FieldWeights {
    fn default() -> Self {
        Self {
            name: 3.0,
            content: 1.0,
            memory_type: 2.0,
        }
    }
}

/// Statistics about the search index.
#[derive(Debug, Clone)]
pub struct IndexStats {
    pub entry_count: usize,
    pub unique_terms: usize,
    pub total_postings: usize,
    pub avg_terms_per_entry: f64,
}

/// Compute term frequency: occurrences of `term` in `tokens` / total tokens.
fn term_frequency(term: &str, tokens: &[String]) -> f64 {
    if tokens.is_empty() {
        return 0.0;
    }
    let count = tokens.iter().filter(|t| *t == term).count();
    count as f64 / tokens.len() as f64
}

/// Compute Levenshtein edit distance between two strings.
pub fn edit_distance(a: &str, b: &str) -> usize {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let m = a_chars.len();
    let n = b_chars.len();

    if m == 0 { return n; }
    if n == 0 { return m; }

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

/// Tokenize text into lowercase words.
fn tokenize(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_entries() -> Vec<SearchableEntry> {
        vec![
            SearchableEntry {
                id: "1".into(),
                name: "rust setup".into(),
                content: "Install Rust using rustup. Configure cargo for fast builds.".into(),
                memory_type: "project".into(),
                keywords: vec!["rust".into(), "cargo".into(), "setup".into()],
                created_at: 1000,
            },
            SearchableEntry {
                id: "2".into(),
                name: "python env".into(),
                content: "Use virtualenv for Python projects. pip install requirements.".into(),
                memory_type: "project".into(),
                keywords: vec!["python".into(), "virtualenv".into()],
                created_at: 2000,
            },
            SearchableEntry {
                id: "3".into(),
                name: "user preference".into(),
                content: "User prefers dark theme and vim keybindings.".into(),
                memory_type: "user".into(),
                keywords: vec!["preference".into(), "theme".into()],
                created_at: 3000,
            },
            SearchableEntry {
                id: "4".into(),
                name: "rust testing".into(),
                content: "Run cargo test for unit tests. Use cargo nextest for faster runs.".into(),
                memory_type: "project".into(),
                keywords: vec!["rust".into(), "testing".into(), "cargo".into()],
                created_at: 4000,
            },
        ]
    }

    #[test]
    fn test_search_basic() {
        let mut engine = MemorySearchEngine::new();
        engine.index_entries(sample_entries());
        let results = engine.search("rust cargo", 10);
        assert!(!results.is_empty());
        // The rust-related entries should appear
        let ids: Vec<&str> = results.iter().map(|r| r.entry_id.as_str()).collect();
        assert!(ids.contains(&"1") || ids.contains(&"4"));
    }

    #[test]
    fn test_search_no_match() {
        let mut engine = MemorySearchEngine::new();
        engine.index_entries(sample_entries());
        let results = engine.search("kubernetes docker", 10);
        assert!(results.is_empty());
    }

    #[test]
    fn test_search_empty_query() {
        let mut engine = MemorySearchEngine::new();
        engine.index_entries(sample_entries());
        let results = engine.search("", 10);
        assert!(results.is_empty());
    }

    #[test]
    fn test_search_max_results() {
        let mut engine = MemorySearchEngine::new();
        engine.index_entries(sample_entries());
        let results = engine.search("rust", 1);
        assert_eq!(results.len(), 1);
    }

    #[test]
    fn test_find_similar() {
        let mut engine = MemorySearchEngine::new();
        engine.index_entries(sample_entries());
        let results = engine.find_similar("1", 5);
        // Entry 4 (rust testing) should be similar to entry 1 (rust setup)
        assert!(!results.is_empty());
        assert!(results.iter().any(|r| r.entry_id == "4"));
    }

    #[test]
    fn test_find_by_type() {
        let mut engine = MemorySearchEngine::new();
        engine.index_entries(sample_entries());
        let projects = engine.find_by_type("project");
        assert_eq!(projects.len(), 3);
        let users = engine.find_by_type("user");
        assert_eq!(users.len(), 1);
    }

    #[test]
    fn test_find_recent() {
        let mut engine = MemorySearchEngine::new();
        engine.index_entries(sample_entries());
        let recent = engine.find_recent(2);
        assert_eq!(recent.len(), 2);
        assert_eq!(recent[0].id, "4"); // highest created_at
        assert_eq!(recent[1].id, "3");
    }

    #[test]
    fn test_extract_keywords() {
        let kw = extract_keywords("The Rust programming language is great for systems work");
        assert!(kw.contains(&"rust".to_string()));
        assert!(kw.contains(&"programming".to_string()));
        assert!(!kw.contains(&"the".to_string()));
        assert!(!kw.contains(&"is".to_string()));
    }

    #[test]
    fn test_calculate_similarity_identical() {
        let sim = calculate_similarity("hello world", "hello world");
        assert!((sim - 1.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_calculate_similarity_disjoint() {
        let sim = calculate_similarity("hello world", "foo bar");
        assert!((sim - 0.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_calculate_similarity_partial() {
        let sim = calculate_similarity("hello world foo", "hello world bar");
        // intersection = {hello, world} = 2, union = {hello, world, foo, bar} = 4
        assert!((sim - 0.5).abs() < f64::EPSILON);
    }

    #[test]
    fn test_rank_results() {
        let mut results = vec![
            SearchResult { entry_id: "a".into(), score: 0.5, matched_terms: vec![] },
            SearchResult { entry_id: "b".into(), score: 0.9, matched_terms: vec![] },
            SearchResult { entry_id: "c".into(), score: 0.1, matched_terms: vec![] },
        ];
        rank_results(&mut results);
        assert_eq!(results[0].entry_id, "b");
        assert_eq!(results[1].entry_id, "a");
        assert_eq!(results[2].entry_id, "c");
    }

    // ── New tests for expanded functionality ──

    #[test]
    fn test_edit_distance() {
        assert_eq!(edit_distance("", ""), 0);
        assert_eq!(edit_distance("abc", "abc"), 0);
        assert_eq!(edit_distance("abc", ""), 3);
        assert_eq!(edit_distance("", "xyz"), 3);
        assert_eq!(edit_distance("kitten", "sitting"), 3);
        assert_eq!(edit_distance("rust", "ruts"), 2);
        assert_eq!(edit_distance("a", "b"), 1);
    }

    #[test]
    fn test_fuzzy_search() {
        let mut engine = MemorySearchEngine::new();
        engine.index_entries(sample_entries());

        // "ruts" is within edit distance 2 of "rust"
        let results = engine.fuzzy_search("ruts", 2, 10);
        assert!(!results.is_empty());
        let ids: Vec<&str> = results.iter().map(|r| r.entry_id.as_str()).collect();
        assert!(ids.contains(&"1") || ids.contains(&"4"));
    }

    #[test]
    fn test_fuzzy_search_no_match_strict() {
        let mut engine = MemorySearchEngine::new();
        engine.index_entries(sample_entries());

        // "zzzzz" is far from any indexed term
        let results = engine.fuzzy_search("zzzzz", 1, 10);
        assert!(results.is_empty());
    }

    #[test]
    fn test_multi_field_search() {
        let mut engine = MemorySearchEngine::new();
        engine.index_entries(sample_entries());

        let weights = FieldWeights {
            name: 5.0,
            content: 1.0,
            memory_type: 0.0,
        };

        // "rust" appears in name of entries 1 and 4
        let results = engine.search_multi_field("rust", &weights, 10);
        assert!(!results.is_empty());
        // With high name weight, entries with "rust" in name should score highest
        let top = &results[0];
        assert!(top.entry_id == "1" || top.entry_id == "4");
    }

    #[test]
    fn test_search_with_decay() {
        let mut engine = MemorySearchEngine::new();
        engine.index_entries(sample_entries());

        // Entry 4 (created_at=4000) is most recent
        // Entry 1 (created_at=1000) is oldest
        // With decay, newer entries should rank higher when relevance is similar
        let now = 5000;
        let half_life = 2000; // 2000 second half-life

        let results = engine.search_with_decay("rust cargo", now, half_life, 10);
        assert!(!results.is_empty());
        // Both entries 1 and 4 match, but 4 is newer
        if results.len() >= 2 {
            let ids: Vec<&str> = results.iter().map(|r| r.entry_id.as_str()).collect();
            assert!(ids.contains(&"4"));
        }
    }

    #[test]
    fn test_search_with_zero_half_life() {
        let mut engine = MemorySearchEngine::new();
        engine.index_entries(sample_entries());
        // zero half_life should skip decay
        let results = engine.search_with_decay("rust", 5000, 0, 10);
        assert!(!results.is_empty());
    }

    #[test]
    fn test_add_entry_incremental() {
        let mut engine = MemorySearchEngine::new();
        engine.index_entries(sample_entries());
        assert_eq!(engine.entry_count(), 4);

        engine.add_entry(SearchableEntry {
            id: "5".into(),
            name: "docker setup".into(),
            content: "Use Docker for containerized builds.".into(),
            memory_type: "project".into(),
            keywords: vec!["docker".into(), "container".into()],
            created_at: 5000,
        });

        assert_eq!(engine.entry_count(), 5);
        let results = engine.search("docker", 10);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].entry_id, "5");
    }

    #[test]
    fn test_remove_entry_and_rebuild() {
        let mut engine = MemorySearchEngine::new();
        engine.index_entries(sample_entries());
        assert_eq!(engine.entry_count(), 4);

        assert!(engine.remove_entry("2"));
        assert_eq!(engine.entry_count(), 3);

        // "python" was only in entry 2, should no longer match
        let results = engine.search("python", 10);
        assert!(results.is_empty());

        assert!(!engine.remove_entry("nonexistent"));
    }

    #[test]
    fn test_index_stats() {
        let mut engine = MemorySearchEngine::new();
        engine.index_entries(sample_entries());

        let stats = engine.index_stats();
        assert_eq!(stats.entry_count, 4);
        assert!(stats.unique_terms > 0);
        assert!(stats.total_postings > 0);
        assert!(stats.avg_terms_per_entry > 0.0);
    }

    #[test]
    fn test_rebuild_index() {
        let mut engine = MemorySearchEngine::new();
        engine.index_entries(sample_entries());
        let before = engine.index_stats();

        engine.rebuild_index();
        let after = engine.index_stats();

        assert_eq!(before.entry_count, after.entry_count);
        assert_eq!(before.unique_terms, after.unique_terms);
    }

    #[test]
    fn test_field_weights_default() {
        let w = FieldWeights::default();
        assert!((w.name - 3.0).abs() < f64::EPSILON);
        assert!((w.content - 1.0).abs() < f64::EPSILON);
        assert!((w.memory_type - 2.0).abs() < f64::EPSILON);
    }
}
