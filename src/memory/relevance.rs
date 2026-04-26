//! Memory relevance scoring.
//!
//! Scores memory entries against a current context using configurable
//! weighted factors: keyword overlap, recency, access frequency, and
//! type priority. Also includes TF-IDF based text similarity, keyword
//! extraction, batch scoring, and configurable thresholds.

use std::collections::{HashMap, HashSet};

/// A memory entry that can be scored for relevance.
#[derive(Debug, Clone)]
pub struct ScoredMemoryEntry {
    pub id: String,
    /// Pre-extracted keywords (lowercase).
    pub keywords: Vec<String>,
    /// Creation / last-modified timestamp (epoch seconds).
    pub timestamp: u64,
    /// Number of times this entry has been accessed.
    pub access_count: u64,
    /// Category label (e.g. "rules", "preferences", "context", "project").
    pub entry_type: String,
    /// Full text content (used for TF-IDF scoring).
    pub content: Option<String>,
}

/// The current context against which memories are scored.
#[derive(Debug, Clone)]
pub struct ScoringContext {
    /// Keywords extracted from the current prompt / conversation.
    pub keywords: Vec<String>,
    /// Current timestamp (epoch seconds) -- used for recency calculation.
    pub now: u64,
    /// Optional query text for TF-IDF scoring.
    pub query_text: Option<String>,
    /// Whether this is a behavior-related query (affects type weighting).
    pub is_behavior_query: bool,
}

impl ScoringContext {
    /// Create a simple context with keywords and timestamp.
    pub fn simple(keywords: Vec<String>, now: u64) -> Self {
        Self {
            keywords,
            now,
            query_text: None,
            is_behavior_query: false,
        }
    }
}

/// Weights controlling how much each factor contributes to the final score.
#[derive(Debug, Clone)]
pub struct ScoringWeights {
    /// Weight for keyword overlap (Jaccard similarity).
    pub keyword_overlap: f64,
    /// Weight for recency (decays with age).
    pub recency: f64,
    /// Weight for access frequency.
    pub access_frequency: f64,
    /// Weight for entry type priority.
    pub type_priority: f64,
    /// Weight for TF-IDF text similarity.
    pub tfidf_similarity: f64,
}

impl Default for ScoringWeights {
    fn default() -> Self {
        Self {
            keyword_overlap: 0.40,
            recency: 0.15,
            access_frequency: 0.10,
            type_priority: 0.15,
            tfidf_similarity: 0.20,
        }
    }
}

/// A single scored result.
#[derive(Debug, Clone)]
pub struct ScoredResult {
    pub entry_id: String,
    pub score: f64,
    pub keyword_score: f64,
    pub recency_score: f64,
    pub frequency_score: f64,
    pub type_score: f64,
    pub tfidf_score: f64,
}

/// Scores memory entries against a context using configurable weights.
pub struct RelevanceScorer {
    weights: ScoringWeights,
    /// Type -> priority value in [0, 1]. Types not listed get 0.
    type_priorities: Vec<(String, f64)>,
    /// Type priorities used for behavior queries (feedback > user > project > reference).
    behavior_type_priorities: Vec<(String, f64)>,
    /// Minimum score threshold; entries below this are filtered out.
    score_threshold: f64,
    /// Half-life for recency decay in seconds (default: 7 days).
    recency_half_life_secs: f64,
    /// IDF cache for TF-IDF scoring (term -> IDF value).
    idf_cache: HashMap<String, f64>,
}

impl RelevanceScorer {
    /// Create a scorer with default weights and type priorities.
    pub fn new() -> Self {
        Self {
            weights: ScoringWeights::default(),
            type_priorities: vec![
                ("rules".to_string(), 1.0),
                ("preferences".to_string(), 0.8),
                ("context".to_string(), 0.6),
                ("project".to_string(), 0.5),
                ("reference".to_string(), 0.3),
            ],
            behavior_type_priorities: vec![
                ("feedback".to_string(), 1.0),
                ("user".to_string(), 0.8),
                ("rules".to_string(), 0.7),
                ("preferences".to_string(), 0.6),
                ("project".to_string(), 0.4),
                ("reference".to_string(), 0.2),
            ],
            score_threshold: 0.0,
            recency_half_life_secs: 7.0 * 24.0 * 3600.0,
            idf_cache: HashMap::new(),
        }
    }

    /// Create a scorer with custom weights.
    pub fn with_weights(weights: ScoringWeights) -> Self {
        let mut scorer = Self::new();
        scorer.weights = weights;
        scorer
    }

    /// Set the minimum score threshold.
    pub fn set_threshold(&mut self, threshold: f64) {
        self.score_threshold = threshold;
    }

    /// Get the current threshold.
    pub fn threshold(&self) -> f64 {
        self.score_threshold
    }

    /// Set the recency half-life in seconds.
    pub fn set_recency_half_life(&mut self, secs: f64) {
        self.recency_half_life_secs = secs;
    }

    /// Override type priorities.
    pub fn set_type_priorities(&mut self, priorities: Vec<(String, f64)>) {
        self.type_priorities = priorities;
    }

    /// Override behavior type priorities.
    pub fn set_behavior_type_priorities(&mut self, priorities: Vec<(String, f64)>) {
        self.behavior_type_priorities = priorities;
    }

    /// Get current weights.
    pub fn weights(&self) -> &ScoringWeights {
        &self.weights
    }

    /// Build IDF cache from a corpus of entries (for TF-IDF scoring).
    pub fn build_idf_cache(&mut self, entries: &[ScoredMemoryEntry]) {
        self.idf_cache.clear();
        let n = entries.len() as f64;
        if n == 0.0 {
            return;
        }

        // Count document frequency for each term
        let mut df: HashMap<String, usize> = HashMap::new();
        for entry in entries {
            let terms: HashSet<String> = self.extract_terms_from_entry(entry);
            for term in terms {
                *df.entry(term).or_insert(0) += 1;
            }
        }

        // Compute IDF = ln(N / df)
        for (term, count) in df {
            let idf = (n / count as f64).ln().max(0.0);
            self.idf_cache.insert(term, idf);
        }
    }

    /// Extract terms from an entry (keywords + content tokens).
    fn extract_terms_from_entry(&self, entry: &ScoredMemoryEntry) -> HashSet<String> {
        let mut terms: HashSet<String> = entry.keywords.iter().cloned().collect();
        if let Some(ref content) = entry.content {
            for token in tokenize(content) {
                terms.insert(token);
            }
        }
        terms
    }

    /// Score a single entry against the context.
    pub fn score(&self, entry: &ScoredMemoryEntry, ctx: &ScoringContext) -> ScoredResult {
        let kw = self.keyword_overlap_score(entry, ctx);
        let rec = self.recency_score(entry, ctx);
        let freq = self.frequency_score(entry);
        let tp = self.type_priority_score(entry, ctx.is_behavior_query);
        let tfidf = self.tfidf_score(entry, ctx);

        let total = kw * self.weights.keyword_overlap
            + rec * self.weights.recency
            + freq * self.weights.access_frequency
            + tp * self.weights.type_priority
            + tfidf * self.weights.tfidf_similarity;

        ScoredResult {
            entry_id: entry.id.clone(),
            score: total,
            keyword_score: kw,
            recency_score: rec,
            frequency_score: freq,
            type_score: tp,
            tfidf_score: tfidf,
        }
    }

    /// Score all entries and return them in descending score order.
    pub fn rank(
        &self,
        entries: &[ScoredMemoryEntry],
        ctx: &ScoringContext,
    ) -> Vec<ScoredResult> {
        let mut results: Vec<ScoredResult> = entries
            .iter()
            .map(|e| self.score(e, ctx))
            .filter(|r| r.score >= self.score_threshold)
            .collect();
        results.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
        results
    }

    /// Return the top-k most relevant entries.
    pub fn top_k(
        &self,
        entries: &[ScoredMemoryEntry],
        ctx: &ScoringContext,
        k: usize,
    ) -> Vec<ScoredResult> {
        let mut ranked = self.rank(entries, ctx);
        ranked.truncate(k);
        ranked
    }

    /// Score a batch of entries against a batch of contexts,
    /// returning the best match for each context.
    pub fn batch_score(
        &self,
        entries: &[ScoredMemoryEntry],
        contexts: &[ScoringContext],
    ) -> Vec<Vec<ScoredResult>> {
        contexts.iter().map(|ctx| self.rank(entries, ctx)).collect()
    }

    /// Score entries and return only those above the threshold.
    pub fn score_above_threshold(
        &self,
        entries: &[ScoredMemoryEntry],
        ctx: &ScoringContext,
        threshold: f64,
    ) -> Vec<ScoredResult> {
        let mut results: Vec<ScoredResult> = entries
            .iter()
            .map(|e| self.score(e, ctx))
            .filter(|r| r.score >= threshold)
            .collect();
        results.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
        results
    }

    // ── Factor computations ──

    /// Jaccard similarity between entry keywords and context keywords.
    fn keyword_overlap_score(&self, entry: &ScoredMemoryEntry, ctx: &ScoringContext) -> f64 {
        if entry.keywords.is_empty() || ctx.keywords.is_empty() {
            return 0.0;
        }
        let a: HashSet<&str> = entry.keywords.iter().map(|s| s.as_str()).collect();
        let b: HashSet<&str> = ctx.keywords.iter().map(|s| s.as_str()).collect();
        let intersection = a.intersection(&b).count() as f64;
        let union = a.union(&b).count() as f64;
        if union == 0.0 { 0.0 } else { intersection / union }
    }

    /// Recency score: exponential decay with configurable half-life.
    fn recency_score(&self, entry: &ScoredMemoryEntry, ctx: &ScoringContext) -> f64 {
        if ctx.now <= entry.timestamp {
            return 1.0;
        }
        let age_secs = (ctx.now - entry.timestamp) as f64;
        let decay = (-age_secs * (2.0_f64.ln()) / self.recency_half_life_secs).exp();
        decay.clamp(0.0, 1.0)
    }

    /// Frequency score: logarithmic scaling of access count.
    fn frequency_score(&self, entry: &ScoredMemoryEntry) -> f64 {
        if entry.access_count == 0 {
            return 0.0;
        }
        let raw = (entry.access_count as f64 + 1.0).log2() / 101.0_f64.log2();
        raw.clamp(0.0, 1.0)
    }

    /// Type priority score from the configured table, with behavior query support.
    fn type_priority_score(&self, entry: &ScoredMemoryEntry, is_behavior_query: bool) -> f64 {
        let lower = entry.entry_type.to_lowercase();
        let priorities = if is_behavior_query {
            &self.behavior_type_priorities
        } else {
            &self.type_priorities
        };
        for (t, p) in priorities {
            if t == &lower {
                return *p;
            }
        }
        0.0
    }

    /// TF-IDF based text similarity score.
    fn tfidf_score(&self, entry: &ScoredMemoryEntry, ctx: &ScoringContext) -> f64 {
        let query_text = match &ctx.query_text {
            Some(text) => text.clone(),
            None => {
                if ctx.keywords.is_empty() {
                    return 0.0;
                }
                ctx.keywords.join(" ")
            }
        };

        let query_terms = tokenize(&query_text);
        if query_terms.is_empty() {
            return 0.0;
        }

        // Build entry term frequencies
        let entry_terms = self.extract_terms_from_entry(entry);
        if entry_terms.is_empty() {
            return 0.0;
        }

        let mut score = 0.0;
        let mut max_possible = 0.0;

        for term in &query_terms {
            let idf = self.idf_cache.get(term).copied().unwrap_or(1.0);
            max_possible += idf;
            if entry_terms.contains(term) {
                score += idf;
            }
        }

        if max_possible == 0.0 {
            0.0
        } else {
            (score / max_possible).clamp(0.0, 1.0)
        }
    }
}

// ── Keyword extraction ──

/// Extract keywords from a query string, filtering stop words and short words.
pub fn extract_keywords(text: &str) -> Vec<String> {
    let stop_words: HashSet<&str> = [
        "the", "a", "an", "is", "are", "was", "were", "be", "been",
        "being", "have", "has", "had", "do", "does", "did", "will",
        "would", "could", "should", "may", "might", "can", "shall",
        "to", "of", "in", "for", "on", "with", "at", "by", "from",
        "as", "into", "through", "during", "before", "after", "and",
        "but", "or", "not", "no", "if", "then", "else", "when",
        "it", "its", "this", "that", "these", "those", "what", "how",
        "why", "where", "which", "who", "whom",
    ]
    .iter()
    .copied()
    .collect();

    tokenize(text)
        .into_iter()
        .filter(|w| w.len() >= 3 && !stop_words.contains(w.as_str()))
        .collect()
}

/// Extract the top-N keywords by frequency from a text.
pub fn extract_top_keywords(text: &str, n: usize) -> Vec<(String, usize)> {
    let keywords = extract_keywords(text);
    let mut freq: HashMap<String, usize> = HashMap::new();
    for kw in keywords {
        *freq.entry(kw).or_insert(0) += 1;
    }
    let mut sorted: Vec<(String, usize)> = freq.into_iter().collect();
    sorted.sort_by(|a, b| b.1.cmp(&a.1));
    sorted.truncate(n);
    sorted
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

    fn make_entry(id: &str, keywords: &[&str], ts: u64, access: u64, etype: &str) -> ScoredMemoryEntry {
        ScoredMemoryEntry {
            id: id.to_string(),
            keywords: keywords.iter().map(|s| s.to_string()).collect(),
            timestamp: ts,
            access_count: access,
            entry_type: etype.to_string(),
            content: None,
        }
    }

    fn make_entry_with_content(id: &str, keywords: &[&str], ts: u64, access: u64, etype: &str, content: &str) -> ScoredMemoryEntry {
        ScoredMemoryEntry {
            id: id.to_string(),
            keywords: keywords.iter().map(|s| s.to_string()).collect(),
            timestamp: ts,
            access_count: access,
            entry_type: etype.to_string(),
            content: Some(content.to_string()),
        }
    }

    fn ctx(keywords: &[&str], now: u64) -> ScoringContext {
        ScoringContext {
            keywords: keywords.iter().map(|s| s.to_string()).collect(),
            now,
            query_text: None,
            is_behavior_query: false,
        }
    }

    fn behavior_ctx(keywords: &[&str], now: u64) -> ScoringContext {
        ScoringContext {
            keywords: keywords.iter().map(|s| s.to_string()).collect(),
            now,
            query_text: None,
            is_behavior_query: true,
        }
    }

    #[test]
    fn test_keyword_overlap_full() {
        let scorer = RelevanceScorer::new();
        let entry = make_entry("1", &["rust", "cargo"], 1000, 0, "project");
        let c = ctx(&["rust", "cargo"], 1000);
        let result = scorer.score(&entry, &c);
        assert!((result.keyword_score - 1.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_keyword_overlap_partial() {
        let scorer = RelevanceScorer::new();
        let entry = make_entry("1", &["rust", "cargo"], 1000, 0, "project");
        let c = ctx(&["rust", "python"], 1000);
        let result = scorer.score(&entry, &c);
        assert!((result.keyword_score - 1.0 / 3.0).abs() < 0.01);
    }

    #[test]
    fn test_keyword_overlap_none() {
        let scorer = RelevanceScorer::new();
        let entry = make_entry("1", &["rust"], 1000, 0, "project");
        let c = ctx(&["python"], 1000);
        let result = scorer.score(&entry, &c);
        assert!((result.keyword_score - 0.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_recency_recent_is_high() {
        let scorer = RelevanceScorer::new();
        let now = 1_000_000u64;
        let entry = make_entry("1", &[], now - 3600, 0, "project");
        let c = ctx(&[], now);
        let result = scorer.score(&entry, &c);
        assert!(result.recency_score > 0.99);
    }

    #[test]
    fn test_recency_old_is_low() {
        let scorer = RelevanceScorer::new();
        let now = 10_000_000u64;
        let entry = make_entry("1", &[], now - 30 * 86400, 0, "project");
        let c = ctx(&[], now);
        let result = scorer.score(&entry, &c);
        assert!(result.recency_score < 0.1);
    }

    #[test]
    fn test_recency_future_timestamp() {
        let scorer = RelevanceScorer::new();
        let entry = make_entry("1", &[], 2000, 0, "project");
        let c = ctx(&[], 1000); // now < timestamp
        let result = scorer.score(&entry, &c);
        assert!((result.recency_score - 1.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_frequency_zero() {
        let scorer = RelevanceScorer::new();
        let entry = make_entry("1", &[], 1000, 0, "project");
        let c = ctx(&[], 1000);
        let result = scorer.score(&entry, &c);
        assert!((result.frequency_score - 0.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_frequency_high() {
        let scorer = RelevanceScorer::new();
        let entry = make_entry("1", &[], 1000, 100, "project");
        let c = ctx(&[], 1000);
        let result = scorer.score(&entry, &c);
        assert!(result.frequency_score > 0.95);
    }

    #[test]
    fn test_type_priority_rules_highest() {
        let scorer = RelevanceScorer::new();
        let rules_entry = make_entry("1", &[], 1000, 0, "rules");
        let ref_entry = make_entry("2", &[], 1000, 0, "reference");
        let c = ctx(&[], 1000);
        let r1 = scorer.score(&rules_entry, &c);
        let r2 = scorer.score(&ref_entry, &c);
        assert!(r1.type_score > r2.type_score);
    }

    #[test]
    fn test_behavior_query_type_priorities() {
        let scorer = RelevanceScorer::new();
        let feedback_entry = make_entry("1", &[], 1000, 0, "feedback");
        let project_entry = make_entry("2", &[], 1000, 0, "project");

        let c = behavior_ctx(&[], 1000);
        let r1 = scorer.score(&feedback_entry, &c);
        let r2 = scorer.score(&project_entry, &c);
        // Feedback should score higher than project for behavior queries
        assert!(r1.type_score > r2.type_score);
    }

    #[test]
    fn test_rank_order() {
        let scorer = RelevanceScorer::new();
        let now = 10_000_000u64;
        let entries = vec![
            make_entry("low", &["python"], now - 30 * 86400, 0, "reference"),
            make_entry("high", &["rust", "cargo"], now - 60, 50, "rules"),
        ];
        let c = ctx(&["rust", "cargo"], now);
        let ranked = scorer.rank(&entries, &c);
        assert_eq!(ranked[0].entry_id, "high");
        assert_eq!(ranked[1].entry_id, "low");
    }

    #[test]
    fn test_top_k() {
        let scorer = RelevanceScorer::new();
        let entries = vec![
            make_entry("a", &["x"], 1000, 0, "project"),
            make_entry("b", &["y"], 1000, 0, "project"),
            make_entry("c", &["z"], 1000, 0, "project"),
        ];
        let c = ctx(&["x", "y", "z"], 1000);
        let top = scorer.top_k(&entries, &c, 2);
        assert_eq!(top.len(), 2);
    }

    #[test]
    fn test_custom_weights() {
        let weights = ScoringWeights {
            keyword_overlap: 1.0,
            recency: 0.0,
            access_frequency: 0.0,
            type_priority: 0.0,
            tfidf_similarity: 0.0,
        };
        let scorer = RelevanceScorer::with_weights(weights);
        let entry = make_entry("1", &["rust"], 0, 100, "rules");
        let c = ctx(&["rust"], 1_000_000);
        let result = scorer.score(&entry, &c);
        assert!((result.score - 1.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_empty_entries() {
        let scorer = RelevanceScorer::new();
        let c = ctx(&["rust"], 1000);
        let ranked = scorer.rank(&[], &c);
        assert!(ranked.is_empty());
    }

    #[test]
    fn test_score_threshold() {
        let mut scorer = RelevanceScorer::new();
        scorer.set_threshold(0.5);
        let entries = vec![
            make_entry("high", &["rust", "cargo"], 1000, 50, "rules"),
            make_entry("low", &[], 0, 0, "unknown"),
        ];
        let c = ctx(&["rust", "cargo"], 1000);
        let results = scorer.rank(&entries, &c);
        // "low" should be filtered out by threshold
        assert!(results.iter().all(|r| r.score >= 0.5));
    }

    #[test]
    fn test_score_above_threshold() {
        let scorer = RelevanceScorer::new();
        let entries = vec![
            make_entry("high", &["rust", "cargo"], 1000, 50, "rules"),
            make_entry("low", &[], 0, 0, "unknown"),
        ];
        let c = ctx(&["rust", "cargo"], 1000);
        let results = scorer.score_above_threshold(&entries, &c, 0.3);
        assert!(!results.is_empty());
        assert!(results.iter().all(|r| r.score >= 0.3));
    }

    #[test]
    fn test_batch_score() {
        let scorer = RelevanceScorer::new();
        let entries = vec![
            make_entry("a", &["rust"], 1000, 0, "project"),
            make_entry("b", &["python"], 1000, 0, "project"),
        ];
        let contexts = vec![
            ctx(&["rust"], 1000),
            ctx(&["python"], 1000),
        ];
        let batch_results = scorer.batch_score(&entries, &contexts);
        assert_eq!(batch_results.len(), 2);
        // First context should prefer entry "a", second should prefer "b"
        assert_eq!(batch_results[0][0].entry_id, "a");
        assert_eq!(batch_results[1][0].entry_id, "b");
    }

    #[test]
    fn test_tfidf_score_with_content() {
        let mut scorer = RelevanceScorer::new();
        let entries = vec![
            make_entry_with_content("1", &[], 1000, 0, "project", "rust cargo build system"),
            make_entry_with_content("2", &[], 1000, 0, "project", "python pip virtualenv"),
        ];
        scorer.build_idf_cache(&entries);

        let c = ScoringContext {
            keywords: vec![],
            now: 1000,
            query_text: Some("rust cargo".to_string()),
            is_behavior_query: false,
        };
        let r1 = scorer.score(&entries[0], &c);
        let r2 = scorer.score(&entries[1], &c);
        assert!(r1.tfidf_score > r2.tfidf_score);
    }

    #[test]
    fn test_tfidf_score_empty_query() {
        let scorer = RelevanceScorer::new();
        let entry = make_entry("1", &[], 1000, 0, "project");
        let c = ScoringContext {
            keywords: vec![],
            now: 1000,
            query_text: None,
            is_behavior_query: false,
        };
        let result = scorer.score(&entry, &c);
        assert!((result.tfidf_score - 0.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_extract_keywords() {
        let kw = extract_keywords("The Rust programming language is great for systems");
        assert!(kw.contains(&"rust".to_string()));
        assert!(kw.contains(&"programming".to_string()));
        assert!(!kw.contains(&"the".to_string()));
        assert!(!kw.contains(&"is".to_string()));
    }

    #[test]
    fn test_extract_keywords_empty() {
        let kw = extract_keywords("");
        assert!(kw.is_empty());
    }

    #[test]
    fn test_extract_top_keywords() {
        let text = "rust rust rust cargo cargo python";
        let top = extract_top_keywords(text, 2);
        assert_eq!(top.len(), 2);
        assert_eq!(top[0].0, "rust");
        assert_eq!(top[0].1, 3);
        assert_eq!(top[1].0, "cargo");
        assert_eq!(top[1].1, 2);
    }

    #[test]
    fn test_extract_top_keywords_empty() {
        let top = extract_top_keywords("", 5);
        assert!(top.is_empty());
    }

    #[test]
    fn test_set_threshold() {
        let mut scorer = RelevanceScorer::new();
        assert!((scorer.threshold() - 0.0).abs() < f64::EPSILON);
        scorer.set_threshold(0.5);
        assert!((scorer.threshold() - 0.5).abs() < f64::EPSILON);
    }

    #[test]
    fn test_set_recency_half_life() {
        let mut scorer = RelevanceScorer::new();
        scorer.set_recency_half_life(3600.0); // 1 hour
        let now = 10000u64;
        // Entry 1 hour ago should be ~0.5 with 1-hour half-life
        let entry = make_entry("1", &[], now - 3600, 0, "project");
        let c = ctx(&[], now);
        let result = scorer.score(&entry, &c);
        assert!((result.recency_score - 0.5).abs() < 0.01);
    }

    #[test]
    fn test_build_idf_cache() {
        let mut scorer = RelevanceScorer::new();
        let entries = vec![
            make_entry_with_content("1", &["rust"], 1000, 0, "project", "rust programming"),
            make_entry_with_content("2", &["python"], 1000, 0, "project", "python scripting"),
            make_entry_with_content("3", &["rust"], 1000, 0, "project", "rust systems"),
        ];
        scorer.build_idf_cache(&entries);
        // "rust" appears in 2/3 entries, "python" in 1/3
        // IDF(python) > IDF(rust)
        let rust_idf = scorer.idf_cache.get("rust").copied().unwrap_or(0.0);
        let python_idf = scorer.idf_cache.get("python").copied().unwrap_or(0.0);
        assert!(python_idf > rust_idf);
    }

    #[test]
    fn test_scoring_context_simple() {
        let ctx = ScoringContext::simple(vec!["rust".to_string()], 1000);
        assert_eq!(ctx.keywords, vec!["rust"]);
        assert_eq!(ctx.now, 1000);
        assert!(ctx.query_text.is_none());
        assert!(!ctx.is_behavior_query);
    }

    #[test]
    fn test_default_weights_sum_to_one() {
        let w = ScoringWeights::default();
        let sum = w.keyword_overlap + w.recency + w.access_frequency + w.type_priority + w.tfidf_similarity;
        assert!((sum - 1.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_unknown_type_scores_zero() {
        let scorer = RelevanceScorer::new();
        let entry = make_entry("1", &[], 1000, 0, "nonexistent_type");
        let c = ctx(&[], 1000);
        let result = scorer.score(&entry, &c);
        assert!((result.type_score - 0.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_set_behavior_type_priorities() {
        let mut scorer = RelevanceScorer::new();
        scorer.set_behavior_type_priorities(vec![
            ("custom".to_string(), 1.0),
        ]);
        let entry = make_entry("1", &[], 1000, 0, "custom");
        let c = behavior_ctx(&[], 1000);
        let result = scorer.score(&entry, &c);
        assert!((result.type_score - 1.0).abs() < f64::EPSILON);
    }
}
