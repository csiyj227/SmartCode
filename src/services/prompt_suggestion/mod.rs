//! Prompt suggestion service
//!
//! Suggests contextual prompts based on the current working directory,
//! recent files, error messages, and detected project type.

/// Category of a prompt suggestion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SuggestionCategory {
    /// Quick one-shot action
    QuickAction,
    /// File-related operation
    FileOperation,
    /// Git-related operation
    GitOperation,
    /// Debugging help
    Debug,
    /// Explanation request
    Explain,
    /// Refactoring action
    Refactor,
}

impl std::fmt::Display for SuggestionCategory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SuggestionCategory::QuickAction => write!(f, "quick_action"),
            SuggestionCategory::FileOperation => write!(f, "file_operation"),
            SuggestionCategory::GitOperation => write!(f, "git_operation"),
            SuggestionCategory::Debug => write!(f, "debug"),
            SuggestionCategory::Explain => write!(f, "explain"),
            SuggestionCategory::Refactor => write!(f, "refactor"),
        }
    }
}

/// A single prompt suggestion.
#[derive(Debug, Clone)]
pub struct Suggestion {
    /// The suggested prompt text
    pub text: String,
    /// Category of the suggestion
    pub category: SuggestionCategory,
    /// Relevance score (0.0 - 1.0)
    pub relevance: f64,
}

/// Detected project type used for tailoring suggestions.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ProjectType {
    Rust,
    Node,
    Python,
    Go,
    Unknown,
}

/// Service that generates prompt suggestions based on context.
pub struct PromptSuggestionService {
    /// Cached project type for the current working directory
    project_type: ProjectType,
}

impl PromptSuggestionService {
    /// Create a new suggestion service.
    pub fn new() -> Self {
        Self {
            project_type: ProjectType::Unknown,
        }
    }

    /// Generate suggestions based on the current context.
    ///
    /// `cwd_files` is a list of filenames in the current directory.
    /// `has_git` indicates whether a `.git` directory was found.
    /// `recent_files` lists recently edited files.
    pub fn suggest_for_context(
        &mut self,
        cwd_files: &[&str],
        has_git: bool,
        recent_files: &[&str],
    ) -> Vec<Suggestion> {
        self.detect_project_type(cwd_files);
        let mut suggestions = Vec::new();

        // Git suggestions
        if has_git {
            suggestions.push(Suggestion {
                text: "Show me the git diff".into(),
                category: SuggestionCategory::GitOperation,
                relevance: 0.8,
            });
            suggestions.push(Suggestion {
                text: "Summarize recent commits".into(),
                category: SuggestionCategory::GitOperation,
                relevance: 0.6,
            });
        }

        // Project-type-specific suggestions
        match self.project_type {
            ProjectType::Rust => {
                suggestions.push(Suggestion {
                    text: "Run cargo test and fix failures".into(),
                    category: SuggestionCategory::QuickAction,
                    relevance: 0.85,
                });
                suggestions.push(Suggestion {
                    text: "Explain the module structure".into(),
                    category: SuggestionCategory::Explain,
                    relevance: 0.7,
                });
            }
            ProjectType::Node => {
                suggestions.push(Suggestion {
                    text: "Run npm test and fix failures".into(),
                    category: SuggestionCategory::QuickAction,
                    relevance: 0.85,
                });
            }
            ProjectType::Python => {
                suggestions.push(Suggestion {
                    text: "Run pytest and fix failures".into(),
                    category: SuggestionCategory::QuickAction,
                    relevance: 0.85,
                });
            }
            ProjectType::Go => {
                suggestions.push(Suggestion {
                    text: "Run go test ./... and fix failures".into(),
                    category: SuggestionCategory::QuickAction,
                    relevance: 0.85,
                });
            }
            ProjectType::Unknown => {}
        }

        // Recent file suggestions
        for file in recent_files.iter().take(2) {
            suggestions.push(Suggestion {
                text: format!("Explain {}", file),
                category: SuggestionCategory::Explain,
                relevance: 0.5,
            });
        }

        suggestions.sort_by(|a, b| {
            b.relevance
                .partial_cmp(&a.relevance)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        suggestions
    }

    /// Suggest prompts based on an error message.
    pub fn suggest_for_error(error: &str) -> Vec<Suggestion> {
        let mut suggestions = vec![
            Suggestion {
                text: format!("Explain this error: {}", truncate(error, 80)),
                category: SuggestionCategory::Debug,
                relevance: 0.9,
            },
            Suggestion {
                text: "Fix the error".into(),
                category: SuggestionCategory::Debug,
                relevance: 0.85,
            },
        ];

        if error.contains("test") || error.contains("assert") {
            suggestions.push(Suggestion {
                text: "Show me the failing test".into(),
                category: SuggestionCategory::Debug,
                relevance: 0.8,
            });
        }

        suggestions
    }

    /// Suggest follow-up prompts after a completed task.
    pub fn suggest_followup(last_action: &str) -> Vec<Suggestion> {
        let mut suggestions = Vec::new();

        if last_action.contains("edit") || last_action.contains("write") {
            suggestions.push(Suggestion {
                text: "Run the tests to verify".into(),
                category: SuggestionCategory::QuickAction,
                relevance: 0.8,
            });
            suggestions.push(Suggestion {
                text: "Review the changes".into(),
                category: SuggestionCategory::Explain,
                relevance: 0.7,
            });
        }

        if last_action.contains("test") {
            suggestions.push(Suggestion {
                text: "Commit the changes".into(),
                category: SuggestionCategory::GitOperation,
                relevance: 0.75,
            });
        }

        if last_action.contains("refactor") {
            suggestions.push(Suggestion {
                text: "Add tests for the refactored code".into(),
                category: SuggestionCategory::Refactor,
                relevance: 0.8,
            });
        }

        suggestions
    }

    /// Detect the project type from files in the current directory.
    fn detect_project_type(&mut self, files: &[&str]) {
        if files.iter().any(|f| *f == "Cargo.toml") {
            self.project_type = ProjectType::Rust;
        } else if files.iter().any(|f| *f == "package.json") {
            self.project_type = ProjectType::Node;
        } else if files
            .iter()
            .any(|f| *f == "pyproject.toml" || *f == "setup.py" || *f == "requirements.txt")
        {
            self.project_type = ProjectType::Python;
        } else if files.iter().any(|f| *f == "go.mod") {
            self.project_type = ProjectType::Go;
        } else {
            self.project_type = ProjectType::Unknown;
        }
    }
}

/// Truncate a string to `max` characters, appending "..." if truncated.
fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        s.to_string()
    } else {
        format!("{}...", &s[..max])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rust_project_suggestions() {
        let mut svc = PromptSuggestionService::new();
        let suggestions = svc.suggest_for_context(
            &["Cargo.toml", "src", "README.md"],
            true,
            &[],
        );
        assert!(suggestions.len() >= 3);
        assert!(suggestions
            .iter()
            .any(|s| s.text.contains("cargo test")));
    }

    #[test]
    fn test_git_suggestions() {
        let mut svc = PromptSuggestionService::new();
        let suggestions = svc.suggest_for_context(&[], true, &[]);
        assert!(suggestions
            .iter()
            .any(|s| s.category == SuggestionCategory::GitOperation));
    }

    #[test]
    fn test_no_git_no_git_suggestions() {
        let mut svc = PromptSuggestionService::new();
        let suggestions = svc.suggest_for_context(&[], false, &[]);
        assert!(!suggestions
            .iter()
            .any(|s| s.category == SuggestionCategory::GitOperation));
    }

    #[test]
    fn test_suggest_for_error() {
        let suggestions = PromptSuggestionService::suggest_for_error("assertion failed in test_foo");
        assert!(suggestions.len() >= 3);
        assert!(suggestions
            .iter()
            .any(|s| s.text.contains("failing test")));
    }

    #[test]
    fn test_suggest_followup_after_edit() {
        let suggestions = PromptSuggestionService::suggest_followup("edit file");
        assert!(!suggestions.is_empty());
        assert!(suggestions
            .iter()
            .any(|s| s.text.contains("tests")));
    }

    #[test]
    fn test_recent_files_suggestions() {
        let mut svc = PromptSuggestionService::new();
        let suggestions = svc.suggest_for_context(
            &[],
            false,
            &["src/main.rs", "src/lib.rs"],
        );
        assert!(suggestions
            .iter()
            .any(|s| s.text.contains("src/main.rs")));
    }
}
