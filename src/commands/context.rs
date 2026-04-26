//! `/context` command -- display context window usage
//!
//! Shows how much of the context window is used, with a visual bar and breakdown.
//! Supports --verbose mode for detailed view, cache point info, and optimization suggestions.

use async_trait::async_trait;
use super::types::*;

/// Context window command
pub struct ContextCommand;

/// A context source with its token usage
#[derive(Debug, Clone)]
struct ContextSource {
    /// Human-readable name
    name: String,
    /// Category for grouping
    category: ContextCategory,
    /// Estimated token count
    tokens: u64,
    /// Optional detail (e.g., file path, message count)
    detail: Option<String>,
}

impl ContextSource {
    fn new(name: &str, category: ContextCategory, tokens: u64) -> Self {
        Self {
            name: name.to_string(),
            category,
            tokens,
            detail: None,
        }
    }

    fn with_detail(mut self, detail: &str) -> Self {
        self.detail = Some(detail.to_string());
        self
    }

    fn format(&self, total: u64) -> String {
        let pct = if total > 0 {
            (self.tokens as f64 / total as f64) * 100.0
        } else {
            0.0
        };
        let detail_str = self.detail.as_deref().map(|d| format!(" ({})", d)).unwrap_or_default();
        format!(
            "    {:<24} {:>8} tokens  {:>5.1}%{}",
            self.name,
            fmt_tokens(self.tokens),
            pct,
            detail_str,
        )
    }
}

/// Categories for context sources
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum ContextCategory {
    SystemPrompt,
    Conversation,
    ToolResults,
    Memory,
    FileContent,
    Other,
}

impl ContextCategory {
    fn label(&self) -> &'static str {
        match self {
            ContextCategory::SystemPrompt => "System Prompt",
            ContextCategory::Conversation => "Conversation",
            ContextCategory::ToolResults => "Tool Results",
            ContextCategory::Memory => "Memory Files",
            ContextCategory::FileContent => "File Content",
            ContextCategory::Other => "Other",
        }
    }
}

/// Cache point information
#[derive(Debug, Clone)]
struct CachePoint {
    /// Position in the context (token offset)
    token_offset: u64,
    /// Description of what this cache point covers
    description: String,
    /// Whether this cache point is currently active
    is_active: bool,
}

impl CachePoint {
    fn format(&self) -> String {
        let status = if self.is_active { "active" } else { "inactive" };
        format!(
            "    @{} tokens - {} [{}]",
            fmt_tokens(self.token_offset),
            self.description,
            status,
        )
    }
}

/// Optimization suggestion
#[derive(Debug, Clone)]
struct OptimizationSuggestion {
    /// Priority (higher = more impactful)
    priority: u8,
    /// The suggestion text
    message: String,
    /// Estimated tokens that could be saved
    estimated_savings: u64,
}

impl OptimizationSuggestion {
    fn format(&self) -> String {
        let savings = if self.estimated_savings > 0 {
            format!(" (~{} tokens)", fmt_tokens(self.estimated_savings))
        } else {
            String::new()
        };
        format!("  [P{}] {}{}", self.priority, self.message, savings)
    }
}

/// Full context analysis result
#[derive(Debug, Clone)]
#[allow(dead_code)]
struct ContextAnalysis {
    model: String,
    window_size: u64,
    sources: Vec<ContextSource>,
    cache_points: Vec<CachePoint>,
    suggestions: Vec<OptimizationSuggestion>,
}

impl ContextAnalysis {
    fn total_used(&self) -> u64 {
        self.sources.iter().map(|s| s.tokens).sum()
    }

    fn available(&self) -> u64 {
        self.window_size.saturating_sub(self.total_used())
    }

    fn usage_ratio(&self) -> f64 {
        if self.window_size == 0 {
            return 0.0;
        }
        self.total_used() as f64 / self.window_size as f64
    }

    /// Get sources grouped by category with subtotals
    fn category_breakdown(&self) -> Vec<(ContextCategory, u64, Vec<&ContextSource>)> {
        let categories = vec![
            ContextCategory::SystemPrompt,
            ContextCategory::Conversation,
            ContextCategory::ToolResults,
            ContextCategory::Memory,
            ContextCategory::FileContent,
            ContextCategory::Other,
        ];

        let mut result = Vec::new();
        for cat in categories {
            let sources: Vec<&ContextSource> = self.sources.iter()
                .filter(|s| s.category == cat)
                .collect();
            if !sources.is_empty() {
                let subtotal: u64 = sources.iter().map(|s| s.tokens).sum();
                result.push((cat, subtotal, sources));
            }
        }
        result
    }

    /// Find the largest context consumers
    fn largest_consumers(&self, n: usize) -> Vec<&ContextSource> {
        let mut sorted: Vec<&ContextSource> = self.sources.iter().collect();
        sorted.sort_by(|a, b| b.tokens.cmp(&a.tokens));
        sorted.into_iter().take(n).collect()
    }

    /// Generate optimization suggestions based on current usage
    fn generate_suggestions(&self) -> Vec<OptimizationSuggestion> {
        let mut suggestions = Vec::new();
        let ratio = self.usage_ratio();
        let total = self.total_used();

        // Check for large tool results
        let tool_tokens: u64 = self.sources.iter()
            .filter(|s| s.category == ContextCategory::ToolResults)
            .map(|s| s.tokens)
            .sum();
        if total > 0 && (tool_tokens as f64 / total as f64) > 0.3 {
            suggestions.push(OptimizationSuggestion {
                priority: 1,
                message: "Tool results consume >30% of context. Consider compacting.".to_string(),
                estimated_savings: tool_tokens / 2,
            });
        }

        // Check for large file content
        let file_tokens: u64 = self.sources.iter()
            .filter(|s| s.category == ContextCategory::FileContent)
            .map(|s| s.tokens)
            .sum();
        if total > 0 && (file_tokens as f64 / total as f64) > 0.4 {
            suggestions.push(OptimizationSuggestion {
                priority: 1,
                message: "File content is >40% of context. Consider reading smaller portions.".to_string(),
                estimated_savings: file_tokens / 3,
            });
        }

        // If usage is high, suggest compact
        if ratio > 0.7 {
            suggestions.push(OptimizationSuggestion {
                priority: 2,
                message: "Run /compact to compress conversation history.".to_string(),
                estimated_savings: (total as f64 * 0.5) as u64,
            });
        }

        // If conversation is very long
        let conv_tokens: u64 = self.sources.iter()
            .filter(|s| s.category == ContextCategory::Conversation)
            .map(|s| s.tokens)
            .sum();
        if conv_tokens > self.window_size / 2 {
            suggestions.push(OptimizationSuggestion {
                priority: 1,
                message: "Conversation history exceeds 50% of window. Compaction highly recommended.".to_string(),
                estimated_savings: conv_tokens / 2,
            });
        }

        // If near capacity
        if ratio > 0.9 {
            suggestions.push(OptimizationSuggestion {
                priority: 0,
                message: "CRITICAL: Near context limit. Auto-compaction may trigger.".to_string(),
                estimated_savings: 0,
            });
        }

        // Sort by priority (lower number = higher priority)
        suggestions.sort_by_key(|s| s.priority);
        suggestions
    }
}

/// Context window sizes for known models
pub fn context_window_for_model(model: &str) -> u64 {
    let lower = model.to_lowercase();
    if lower.contains("opus") && lower.contains("[1m]") {
        1_000_000
    } else if lower.contains("sonnet") && lower.contains("[1m]") {
        1_000_000
    } else if lower.contains("smartcode-3") || lower.contains("opus") || lower.contains("sonnet") {
        200_000
    } else if lower.contains("haiku") {
        200_000
    } else if lower.contains("gpt-4") {
        128_000
    } else if lower.contains("gpt-3") {
        16_384
    } else {
        200_000 // default
    }
}

/// Format token count with appropriate suffix
fn fmt_tokens(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}K", n as f64 / 1_000.0)
    } else {
        format!("{}", n)
    }
}

/// Build a visual usage bar
fn build_bar(used: u64, total: u64, width: usize) -> String {
    let ratio = if total > 0 {
        (used as f64 / total as f64).min(1.0)
    } else {
        0.0
    };
    let filled = (ratio * width as f64).round() as usize;
    let empty = width.saturating_sub(filled);

    let bar_char = if ratio > 0.9 {
        "!"
    } else if ratio > 0.7 {
        "#"
    } else {
        "="
    };

    format!(
        "[{}{}] {:.1}%",
        bar_char.repeat(filled),
        " ".repeat(empty),
        ratio * 100.0
    )
}

/// Determine usage level for warnings
fn usage_level(ratio: f64) -> &'static str {
    if ratio > 0.95 {
        "CRITICAL"
    } else if ratio > 0.85 {
        "HIGH"
    } else if ratio > 0.7 {
        "MODERATE"
    } else {
        "LOW"
    }
}

/// Build a simulated context analysis (in real implementation, would use actual data)
fn build_context_analysis(model: &str) -> ContextAnalysis {
    let window_size = context_window_for_model(model);

    // In a real implementation, these would come from actual tracking
    let sources = vec![
        ContextSource::new("Base system prompt", ContextCategory::SystemPrompt, 2_500)
            .with_detail("core instructions"),
        ContextSource::new("Tool definitions", ContextCategory::SystemPrompt, 800)
            .with_detail("12 tools"),
        ContextSource::new("Memory files", ContextCategory::Memory, 200)
            .with_detail(".smartcode.md"),
        ContextSource::new("User messages", ContextCategory::Conversation, 0)
            .with_detail("0 messages"),
        ContextSource::new("Assistant messages", ContextCategory::Conversation, 0)
            .with_detail("0 messages"),
        ContextSource::new("Tool results", ContextCategory::ToolResults, 0)
            .with_detail("0 calls"),
        ContextSource::new("File reads", ContextCategory::FileContent, 0)
            .with_detail("0 files"),
    ];

    let cache_points = vec![
        CachePoint {
            token_offset: 2_500,
            description: "System prompt boundary".to_string(),
            is_active: true,
        },
        CachePoint {
            token_offset: 3_500,
            description: "Post-memory boundary".to_string(),
            is_active: true,
        },
    ];

    ContextAnalysis {
        model: model.to_string(),
        window_size,
        sources,
        cache_points,
        suggestions: Vec::new(), // Will be generated dynamically
    }
}

/// Parse command flags
fn parse_flags(args: &str) -> (bool, bool) {
    let verbose = args.contains("--verbose") || args.contains("-v");
    let json = args.contains("--json");
    (verbose, json)
}

impl ContextCommand {
    /// Return command metadata
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "context",
            aliases: &["ctx"],
            description: "Display context window usage",
            usage: "/context [--verbose|-v] [--json]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for ContextCommand {
    async fn execute(&self, args: &str, ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let (verbose, _json) = parse_flags(args);

        let mut analysis = build_context_analysis(&ctx.model);
        let suggestions = analysis.generate_suggestions();
        analysis.suggestions = suggestions;

        let used_tokens = analysis.total_used();
        let available = analysis.available();
        let ratio = analysis.usage_ratio();
        let level = usage_level(ratio);

        let mut lines = vec![
            "Context Window Usage".to_string(),
            "=".repeat(60),
            String::new(),
            format!("Model: {}", ctx.model),
            format!("Window size: {} tokens", fmt_tokens(analysis.window_size)),
            String::new(),
            format!("  {} {}/{}", build_bar(used_tokens, analysis.window_size, 40), fmt_tokens(used_tokens), fmt_tokens(analysis.window_size)),
            String::new(),
        ];

        // Category breakdown
        lines.push("Breakdown by category:".to_string());
        let breakdown = analysis.category_breakdown();
        for (cat, subtotal, sources) in &breakdown {
            let cat_pct = if analysis.window_size > 0 {
                (*subtotal as f64 / analysis.window_size as f64) * 100.0
            } else {
                0.0
            };
            lines.push(format!("  {} ({} tokens, {:.1}%):", cat.label(), fmt_tokens(*subtotal), cat_pct));

            if verbose {
                for src in sources {
                    lines.push(src.format(used_tokens));
                }
            }
        }

        lines.push(String::new());
        lines.push(format!("  Total used:       {:>8} tokens", fmt_tokens(used_tokens)));
        lines.push(format!("  Available:        {:>8} tokens", fmt_tokens(available)));
        lines.push(String::new());
        lines.push(format!("Usage level: {}", level));

        // Largest consumers (verbose mode)
        if verbose {
            lines.push(String::new());
            lines.push("Top context consumers:".to_string());
            let top = analysis.largest_consumers(5);
            for (i, src) in top.iter().enumerate() {
                let pct = if used_tokens > 0 {
                    (src.tokens as f64 / used_tokens as f64) * 100.0
                } else {
                    0.0
                };
                lines.push(format!("  {}. {} - {} tokens ({:.1}%)", i + 1, src.name, fmt_tokens(src.tokens), pct));
            }
        }

        // Cache points (verbose mode)
        if verbose && !analysis.cache_points.is_empty() {
            lines.push(String::new());
            lines.push("Cache points:".to_string());
            for cp in &analysis.cache_points {
                lines.push(cp.format());
            }
        }

        // Warnings
        if ratio > 0.7 {
            lines.push(String::new());
            lines.push("Warning: Context usage is high. Consider running /compact to free space.".to_string());
        }

        if ratio > 0.9 {
            lines.push("CRITICAL: Context window is nearly full. Auto-compaction may trigger soon.".to_string());
        }

        // Optimization suggestions
        if !analysis.suggestions.is_empty() {
            lines.push(String::new());
            lines.push("Optimization suggestions:".to_string());
            for sug in &analysis.suggestions {
                lines.push(sug.format());
            }
        }

        // Tips
        lines.push(String::new());
        lines.push("Tips:".to_string());
        lines.push("  /compact          -- Compress context to free space".to_string());
        lines.push("  /compact <inst>   -- Compress with custom instructions".to_string());
        lines.push("  /clear            -- Clear all conversation history".to_string());
        if !verbose {
            lines.push("  /context -v       -- Show detailed breakdown".to_string());
        }

        Ok(CommandResult::Message(lines.join("\n")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = ContextCommand::meta();
        assert_eq!(meta.name, "context");
        assert!(meta.aliases.contains(&"ctx"));
    }

    #[test]
    fn test_context_window_for_model() {
        assert_eq!(context_window_for_model("smartcode-3-opus"), 200_000);
        assert_eq!(context_window_for_model("gpt-4o"), 128_000);
        assert_eq!(context_window_for_model("opus[1m]"), 1_000_000);
        assert_eq!(context_window_for_model("unknown"), 200_000);
        assert_eq!(context_window_for_model("haiku"), 200_000);
        assert_eq!(context_window_for_model("gpt-3.5-turbo"), 16_384);
        assert_eq!(context_window_for_model("sonnet[1m]"), 1_000_000);
    }

    #[test]
    fn test_fmt_tokens() {
        assert_eq!(fmt_tokens(500), "500");
        assert_eq!(fmt_tokens(1500), "1.5K");
        assert_eq!(fmt_tokens(200_000), "200.0K");
        assert_eq!(fmt_tokens(1_000_000), "1.0M");
        assert_eq!(fmt_tokens(0), "0");
    }

    #[test]
    fn test_build_bar() {
        let bar = build_bar(50_000, 200_000, 20);
        assert!(bar.contains("25.0%"));
        assert!(bar.starts_with('['));
        assert!(bar.contains('='));
    }

    #[test]
    fn test_build_bar_empty() {
        let bar = build_bar(0, 200_000, 20);
        assert!(bar.contains("0.0%"));
    }

    #[test]
    fn test_build_bar_high_usage() {
        let bar = build_bar(160_000, 200_000, 20);
        assert!(bar.contains('#'));
        assert!(bar.contains("80.0%"));
    }

    #[test]
    fn test_build_bar_critical_usage() {
        let bar = build_bar(190_000, 200_000, 20);
        assert!(bar.contains('!'));
        assert!(bar.contains("95.0%"));
    }

    #[test]
    fn test_build_bar_zero_total() {
        let bar = build_bar(100, 0, 20);
        assert!(bar.contains("0.0%"));
    }

    #[test]
    fn test_usage_level() {
        assert_eq!(usage_level(0.5), "LOW");
        assert_eq!(usage_level(0.75), "MODERATE");
        assert_eq!(usage_level(0.9), "HIGH");
        assert_eq!(usage_level(0.96), "CRITICAL");
    }

    #[test]
    fn test_context_source_new() {
        let src = ContextSource::new("test", ContextCategory::Conversation, 1000);
        assert_eq!(src.name, "test");
        assert_eq!(src.tokens, 1000);
        assert!(src.detail.is_none());
    }

    #[test]
    fn test_context_source_with_detail() {
        let src = ContextSource::new("test", ContextCategory::Memory, 500)
            .with_detail("3 files");
        assert_eq!(src.detail, Some("3 files".to_string()));
    }

    #[test]
    fn test_context_source_format() {
        let src = ContextSource::new("System prompt", ContextCategory::SystemPrompt, 3000);
        let formatted = src.format(10000);
        assert!(formatted.contains("System prompt"));
        assert!(formatted.contains("3.0K"));
        assert!(formatted.contains("30.0%"));
    }

    #[test]
    fn test_context_source_format_zero_total() {
        let src = ContextSource::new("test", ContextCategory::Other, 100);
        let formatted = src.format(0);
        assert!(formatted.contains("0.0%"));
    }

    #[test]
    fn test_context_category_label() {
        assert_eq!(ContextCategory::SystemPrompt.label(), "System Prompt");
        assert_eq!(ContextCategory::Conversation.label(), "Conversation");
        assert_eq!(ContextCategory::ToolResults.label(), "Tool Results");
        assert_eq!(ContextCategory::Memory.label(), "Memory Files");
        assert_eq!(ContextCategory::FileContent.label(), "File Content");
        assert_eq!(ContextCategory::Other.label(), "Other");
    }

    #[test]
    fn test_cache_point_format() {
        let cp = CachePoint {
            token_offset: 5000,
            description: "System prompt end".to_string(),
            is_active: true,
        };
        let formatted = cp.format();
        assert!(formatted.contains("5.0K"));
        assert!(formatted.contains("System prompt end"));
        assert!(formatted.contains("active"));
    }

    #[test]
    fn test_cache_point_inactive() {
        let cp = CachePoint {
            token_offset: 10000,
            description: "Old boundary".to_string(),
            is_active: false,
        };
        let formatted = cp.format();
        assert!(formatted.contains("inactive"));
    }

    #[test]
    fn test_optimization_suggestion_format() {
        let sug = OptimizationSuggestion {
            priority: 1,
            message: "Compact your history".to_string(),
            estimated_savings: 50_000,
        };
        let formatted = sug.format();
        assert!(formatted.contains("[P1]"));
        assert!(formatted.contains("Compact your history"));
        assert!(formatted.contains("50.0K"));
    }

    #[test]
    fn test_optimization_suggestion_no_savings() {
        let sug = OptimizationSuggestion {
            priority: 0,
            message: "Critical warning".to_string(),
            estimated_savings: 0,
        };
        let formatted = sug.format();
        assert!(formatted.contains("[P0]"));
        assert!(!formatted.contains("tokens"));
    }

    #[test]
    fn test_context_analysis_totals() {
        let analysis = ContextAnalysis {
            model: "test".to_string(),
            window_size: 100_000,
            sources: vec![
                ContextSource::new("a", ContextCategory::SystemPrompt, 5000),
                ContextSource::new("b", ContextCategory::Conversation, 3000),
            ],
            cache_points: vec![],
            suggestions: vec![],
        };
        assert_eq!(analysis.total_used(), 8000);
        assert_eq!(analysis.available(), 92_000);
        assert!((analysis.usage_ratio() - 0.08).abs() < 0.001);
    }

    #[test]
    fn test_context_analysis_zero_window() {
        let analysis = ContextAnalysis {
            model: "test".to_string(),
            window_size: 0,
            sources: vec![],
            cache_points: vec![],
            suggestions: vec![],
        };
        assert_eq!(analysis.usage_ratio(), 0.0);
    }

    #[test]
    fn test_context_analysis_category_breakdown() {
        let analysis = ContextAnalysis {
            model: "test".to_string(),
            window_size: 100_000,
            sources: vec![
                ContextSource::new("sys1", ContextCategory::SystemPrompt, 2000),
                ContextSource::new("sys2", ContextCategory::SystemPrompt, 1000),
                ContextSource::new("conv", ContextCategory::Conversation, 5000),
            ],
            cache_points: vec![],
            suggestions: vec![],
        };
        let breakdown = analysis.category_breakdown();
        assert_eq!(breakdown.len(), 2); // SystemPrompt and Conversation
        assert_eq!(breakdown[0].1, 3000); // SystemPrompt subtotal
        assert_eq!(breakdown[1].1, 5000); // Conversation subtotal
    }

    #[test]
    fn test_context_analysis_largest_consumers() {
        let analysis = ContextAnalysis {
            model: "test".to_string(),
            window_size: 100_000,
            sources: vec![
                ContextSource::new("small", ContextCategory::Other, 100),
                ContextSource::new("large", ContextCategory::Conversation, 50_000),
                ContextSource::new("medium", ContextCategory::ToolResults, 10_000),
            ],
            cache_points: vec![],
            suggestions: vec![],
        };
        let top = analysis.largest_consumers(2);
        assert_eq!(top.len(), 2);
        assert_eq!(top[0].name, "large");
        assert_eq!(top[1].name, "medium");
    }

    #[test]
    fn test_context_analysis_generate_suggestions_low_usage() {
        let analysis = ContextAnalysis {
            model: "test".to_string(),
            window_size: 200_000,
            sources: vec![
                ContextSource::new("sys", ContextCategory::SystemPrompt, 3000),
            ],
            cache_points: vec![],
            suggestions: vec![],
        };
        let sug = analysis.generate_suggestions();
        assert!(sug.is_empty()); // Low usage, no suggestions
    }

    #[test]
    fn test_context_analysis_generate_suggestions_high_usage() {
        let analysis = ContextAnalysis {
            model: "test".to_string(),
            window_size: 200_000,
            sources: vec![
                ContextSource::new("sys", ContextCategory::SystemPrompt, 3000),
                ContextSource::new("conv", ContextCategory::Conversation, 150_000),
            ],
            cache_points: vec![],
            suggestions: vec![],
        };
        let sug = analysis.generate_suggestions();
        assert!(!sug.is_empty());
        // Should suggest compact since usage is high
        let has_compact_suggestion = sug.iter().any(|s| s.message.contains("compact") || s.message.contains("Compact"));
        assert!(has_compact_suggestion);
    }

    #[test]
    fn test_parse_flags() {
        let (v, j) = parse_flags("--verbose");
        assert!(v);
        assert!(!j);

        let (v2, j2) = parse_flags("-v --json");
        assert!(v2);
        assert!(j2);

        let (v3, j3) = parse_flags("");
        assert!(!v3);
        assert!(!j3);
    }

    #[test]
    fn test_build_context_analysis() {
        let analysis = build_context_analysis("smartcode-3-opus");
        assert_eq!(analysis.window_size, 200_000);
        assert!(!analysis.sources.is_empty());
        assert!(!analysis.cache_points.is_empty());
    }

    #[tokio::test]
    async fn test_execute() {
        let cmd = ContextCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "smartcode-3".into(), "anthropic".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Context Window Usage"));
                assert!(msg.contains("200.0K"));
                assert!(msg.contains("Breakdown"));
                assert!(msg.contains("Tips"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_verbose() {
        let cmd = ContextCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "smartcode-3".into(), "anthropic".into());
        let result = cmd.execute("--verbose", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Context Window Usage"));
                assert!(msg.contains("Top context consumers"));
                assert!(msg.contains("Cache points"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_gpt_model() {
        let cmd = ContextCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "gpt-4o".into(), "openai".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("128.0K"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_verbose_flag_short() {
        let cmd = ContextCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "smartcode-3".into(), "anthropic".into());
        let result = cmd.execute("-v", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Top context consumers"));
            }
            _ => panic!("Expected Message"),
        }
    }
}
