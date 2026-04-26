//! Memory extraction service
//!
//! Automatically extracts memories from conversation messages
//! using pattern matching heuristics.

use serde::{Deserialize, Serialize};

/// Category of extracted memory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum MemoryCategory {
    /// User preference or personal info
    User,
    /// Feedback on assistant behaviour
    Feedback,
    /// Project-specific knowledge
    Project,
    /// External reference or link
    Reference,
}

impl std::fmt::Display for MemoryCategory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MemoryCategory::User => write!(f, "user"),
            MemoryCategory::Feedback => write!(f, "feedback"),
            MemoryCategory::Project => write!(f, "project"),
            MemoryCategory::Reference => write!(f, "reference"),
        }
    }
}

/// Configuration for the memory extractor.
#[derive(Debug, Clone)]
pub struct ExtractionConfig {
    /// Whether automatic extraction is enabled
    pub enabled: bool,
    /// Minimum number of messages before extraction triggers
    pub min_messages: usize,
    /// Which categories to look for
    pub categories: Vec<MemoryCategory>,
}

impl Default for ExtractionConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            min_messages: 5,
            categories: vec![
                MemoryCategory::User,
                MemoryCategory::Feedback,
                MemoryCategory::Project,
                MemoryCategory::Reference,
            ],
        }
    }
}

/// A candidate memory extracted from conversation.
#[derive(Debug, Clone)]
pub struct ExtractionCandidate {
    /// The extracted content
    pub content: String,
    /// Category of the memory
    pub category: MemoryCategory,
    /// Confidence score (0.0 - 1.0)
    pub confidence: f64,
    /// Index of the source message in the conversation
    pub source_message_index: usize,
}

/// Keyword patterns used for heuristic matching.
struct PatternSet {
    category: MemoryCategory,
    keywords: &'static [&'static str],
    base_confidence: f64,
}

const PATTERNS: &[PatternSet] = &[
    PatternSet {
        category: MemoryCategory::User,
        keywords: &[
            "i prefer",
            "i like",
            "i always",
            "i usually",
            "my preference",
            "i want you to",
            "please always",
            "remember that i",
        ],
        base_confidence: 0.7,
    },
    PatternSet {
        category: MemoryCategory::Feedback,
        keywords: &[
            "don't do that",
            "that was wrong",
            "next time",
            "instead you should",
            "please stop",
            "that's not right",
            "i didn't ask for",
        ],
        base_confidence: 0.75,
    },
    PatternSet {
        category: MemoryCategory::Project,
        keywords: &[
            "this project uses",
            "our codebase",
            "we use",
            "the architecture",
            "the stack is",
            "our convention",
            "project structure",
        ],
        base_confidence: 0.65,
    },
    PatternSet {
        category: MemoryCategory::Reference,
        keywords: &[
            "http://",
            "https://",
            "see the docs at",
            "refer to",
            "documentation:",
            "the spec says",
        ],
        base_confidence: 0.6,
    },
];

/// Service that extracts memories from conversation messages.
pub struct MemoryExtractorService {
    config: ExtractionConfig,
}

impl MemoryExtractorService {
    /// Create a new extractor with the given config.
    pub fn new(config: ExtractionConfig) -> Self {
        Self { config }
    }

    /// Whether extraction should run given the current message count.
    pub fn should_extract(&self, message_count: usize) -> bool {
        self.config.enabled && message_count >= self.config.min_messages
    }

    /// Analyse messages and return extraction candidates.
    ///
    /// Uses keyword pattern matching (no LLM calls).
    pub fn extract_candidates(&self, messages: &[&str]) -> Vec<ExtractionCandidate> {
        if !self.config.enabled {
            return Vec::new();
        }

        let mut candidates = Vec::new();

        for (idx, message) in messages.iter().enumerate() {
            let lower = message.to_lowercase();

            for pattern_set in PATTERNS {
                if !self.config.categories.contains(&pattern_set.category) {
                    continue;
                }

                let mut match_count = 0u32;
                for keyword in pattern_set.keywords {
                    if lower.contains(keyword) {
                        match_count += 1;
                    }
                }

                if match_count > 0 {
                    let confidence = (pattern_set.base_confidence
                        + 0.05 * (match_count as f64 - 1.0))
                        .min(0.95);

                    candidates.push(ExtractionCandidate {
                        content: message.to_string(),
                        category: pattern_set.category.clone(),
                        confidence,
                        source_message_index: idx,
                    });
                }
            }
        }

        candidates
    }

    /// Remove duplicate candidates that share the same source index and category.
    pub fn filter_duplicates(candidates: &mut Vec<ExtractionCandidate>) {
        let mut seen = std::collections::HashSet::new();
        candidates.retain(|c| {
            let key = (c.source_message_index, c.category.to_string());
            seen.insert(key)
        });
    }

    /// Format a candidate for persistent storage.
    pub fn format_for_storage(candidate: &ExtractionCandidate) -> String {
        format!(
            "[{}] (confidence: {:.2}) {}",
            candidate.category, candidate.confidence, candidate.content
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config() {
        let config = ExtractionConfig::default();
        assert!(config.enabled);
        assert_eq!(config.min_messages, 5);
        assert_eq!(config.categories.len(), 4);
    }

    #[test]
    fn test_should_extract() {
        let svc = MemoryExtractorService::new(ExtractionConfig::default());
        assert!(!svc.should_extract(3));
        assert!(svc.should_extract(5));
        assert!(svc.should_extract(10));

        let disabled = MemoryExtractorService::new(ExtractionConfig {
            enabled: false,
            ..ExtractionConfig::default()
        });
        assert!(!disabled.should_extract(100));
    }

    #[test]
    fn test_extract_user_preference() {
        let svc = MemoryExtractorService::new(ExtractionConfig::default());
        let messages = vec!["I prefer using tabs over spaces"];
        let candidates = svc.extract_candidates(&messages);
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].category, MemoryCategory::User);
        assert!(candidates[0].confidence >= 0.7);
    }

    #[test]
    fn test_extract_reference() {
        let svc = MemoryExtractorService::new(ExtractionConfig::default());
        let messages = vec!["Check the docs at https://example.com/api"];
        let candidates = svc.extract_candidates(&messages);
        assert!(!candidates.is_empty());
        assert!(candidates.iter().any(|c| c.category == MemoryCategory::Reference));
    }

    #[test]
    fn test_no_match() {
        let svc = MemoryExtractorService::new(ExtractionConfig::default());
        let messages = vec!["Hello, how are you?", "Fine, thanks."];
        let candidates = svc.extract_candidates(&messages);
        assert!(candidates.is_empty());
    }

    #[test]
    fn test_filter_duplicates() {
        let mut candidates = vec![
            ExtractionCandidate {
                content: "a".into(),
                category: MemoryCategory::User,
                confidence: 0.7,
                source_message_index: 0,
            },
            ExtractionCandidate {
                content: "b".into(),
                category: MemoryCategory::User,
                confidence: 0.8,
                source_message_index: 0,
            },
            ExtractionCandidate {
                content: "c".into(),
                category: MemoryCategory::Project,
                confidence: 0.6,
                source_message_index: 0,
            },
        ];
        MemoryExtractorService::filter_duplicates(&mut candidates);
        assert_eq!(candidates.len(), 2);
    }

    #[test]
    fn test_format_for_storage() {
        let candidate = ExtractionCandidate {
            content: "I prefer Rust".into(),
            category: MemoryCategory::User,
            confidence: 0.75,
            source_message_index: 2,
        };
        let formatted = MemoryExtractorService::format_for_storage(&candidate);
        assert!(formatted.contains("[user]"));
        assert!(formatted.contains("0.75"));
        assert!(formatted.contains("I prefer Rust"));
    }

    #[test]
    fn test_disabled_returns_empty() {
        let svc = MemoryExtractorService::new(ExtractionConfig {
            enabled: false,
            ..ExtractionConfig::default()
        });
        let messages = vec!["I prefer tabs"];
        assert!(svc.extract_candidates(&messages).is_empty());
    }
}
