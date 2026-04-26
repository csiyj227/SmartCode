//! `/usage` command -- display detailed token usage statistics including
//! per-model breakdown and usage trends.

use async_trait::async_trait;
use super::types::*;

/// Per-model usage record.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelUsage {
    pub model: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub cost_usd: f64,
}

impl ModelUsage {
    /// Total tokens (input + output, excluding cache-only).
    pub fn total_tokens(&self) -> u64 {
        self.input_tokens + self.output_tokens
    }
}

/// Aggregate usage across all models.
#[derive(Debug, Clone)]
pub struct UsageSummary {
    pub models: Vec<ModelUsage>,
    pub session_duration_secs: u64,
    pub query_count: u64,
    /// USD saved by prompt caching (cache_read tokens charged at discounted rate).
    pub cache_savings_usd: f64,
}

impl UsageSummary {
    /// Grand total of input tokens across all models.
    pub fn total_input(&self) -> u64 {
        self.models.iter().map(|m| m.input_tokens).sum()
    }

    /// Grand total of output tokens across all models.
    pub fn total_output(&self) -> u64 {
        self.models.iter().map(|m| m.output_tokens).sum()
    }

    /// Grand total of all tokens.
    pub fn total_tokens(&self) -> u64 {
        self.total_input() + self.total_output()
    }

    /// Grand total cost in USD.
    pub fn total_cost(&self) -> f64 {
        self.models.iter().map(|m| m.cost_usd).sum()
    }

    /// Grand total cache read tokens.
    pub fn total_cache_read(&self) -> u64 {
        self.models.iter().map(|m| m.cache_read_tokens).sum()
    }

    /// Grand total cache write tokens.
    pub fn total_cache_write(&self) -> u64 {
        self.models.iter().map(|m| m.cache_write_tokens).sum()
    }

    /// Average tokens per query, or 0 when no queries.
    pub fn avg_tokens_per_query(&self) -> u64 {
        if self.query_count == 0 {
            0
        } else {
            self.total_tokens() / self.query_count
        }
    }
}

/// Format the full usage display.
pub fn format_usage(summary: &UsageSummary) -> String {
    let mut lines = Vec::new();

    lines.push("Token usage:".to_string());
    lines.push(format!("  Input tokens:       {}", summary.total_input()));
    lines.push(format!("  Output tokens:      {}", summary.total_output()));
    lines.push(format!("  Cache read tokens:  {}", summary.total_cache_read()));
    lines.push(format!("  Cache write tokens: {}", summary.total_cache_write()));
    lines.push(format!("  Total tokens:       {}", summary.total_tokens()));
    lines.push(format!("  Total cost:         ${:.4}", summary.total_cost()));
    if summary.cache_savings_usd > 0.0001 {
        lines.push(format!("  Cache savings:      ${:.4}", summary.cache_savings_usd));
    }
    lines.push(String::new());

    if summary.query_count > 0 {
        lines.push(format!("Queries: {}", summary.query_count));
        lines.push(format!("Avg tokens/query: {}", summary.avg_tokens_per_query()));
        lines.push(String::new());
    }

    if summary.models.len() > 1 {
        lines.push("Per-model breakdown:".to_string());
        for m in &summary.models {
            lines.push(format!(
                "  {}: {} in / {} out (${:.4})",
                m.model, m.input_tokens, m.output_tokens, m.cost_usd
            ));
        }
        lines.push(String::new());
    }

    if summary.session_duration_secs > 0 {
        let mins = summary.session_duration_secs / 60;
        let secs = summary.session_duration_secs % 60;
        lines.push(format!("Session duration: {}m {}s", mins, secs));
    }

    // Trim trailing blank lines
    while lines.last().map_or(false, |l| l.is_empty()) {
        lines.pop();
    }

    lines.join("\n")
}

/// The `/usage` slash command.
pub struct UsageCommand;

impl UsageCommand {
    /// Return command metadata.
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "usage",
            aliases: &[],
            description: "Show token usage statistics",
            usage: "/usage",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for UsageCommand {
    async fn execute(&self, _args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        // In a real implementation the summary would come from the session state.
        let summary = UsageSummary {
            models: Vec::new(),
            session_duration_secs: 0,
            query_count: 0,
            cache_savings_usd: 0.0,
        };

        let output = format_usage(&summary);
        Ok(CommandResult::Message(output))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_summary() -> UsageSummary {
        UsageSummary {
            models: vec![
                ModelUsage {
                    model: "smartcode-opus".to_string(),
                    input_tokens: 5000,
                    output_tokens: 2000,
                    cache_read_tokens: 1000,
                    cache_write_tokens: 500,
                    cost_usd: 0.05,
                },
                ModelUsage {
                    model: "smartcode-haiku".to_string(),
                    input_tokens: 3000,
                    output_tokens: 1000,
                    cache_read_tokens: 200,
                    cache_write_tokens: 100,
                    cost_usd: 0.005,
                },
            ],
            session_duration_secs: 125,
            query_count: 10,
            cache_savings_usd: 0.0,
        }
    }

    #[test]
    fn test_model_usage_total_tokens() {
        let m = ModelUsage {
            model: "m".into(),
            input_tokens: 100,
            output_tokens: 50,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
            cost_usd: 0.0,
        };
        assert_eq!(m.total_tokens(), 150);
    }

    #[test]
    fn test_usage_summary_totals() {
        let s = sample_summary();
        assert_eq!(s.total_input(), 8000);
        assert_eq!(s.total_output(), 3000);
        assert_eq!(s.total_tokens(), 11000);
        assert_eq!(s.total_cache_read(), 1200);
    }

    #[test]
    fn test_usage_summary_cost() {
        let s = sample_summary();
        assert!((s.total_cost() - 0.055).abs() < 1e-9);
    }

    #[test]
    fn test_avg_tokens_per_query() {
        let s = sample_summary();
        assert_eq!(s.avg_tokens_per_query(), 1100); // 11000 / 10
    }

    #[test]
    fn test_avg_tokens_per_query_zero_queries() {
        let s = UsageSummary {
            models: Vec::new(),
            session_duration_secs: 0,
            query_count: 0,
            cache_savings_usd: 0.0,
        };
        assert_eq!(s.avg_tokens_per_query(), 0);
    }

    #[test]
    fn test_format_usage_basic() {
        let s = sample_summary();
        let output = format_usage(&s);
        assert!(output.contains("Input tokens:       8000"));
        assert!(output.contains("Output tokens:      3000"));
        assert!(output.contains("Total tokens:       11000"));
        assert!(output.contains("$0.0550"));
    }

    #[test]
    fn test_format_usage_per_model() {
        let s = sample_summary();
        let output = format_usage(&s);
        assert!(output.contains("smartcode-opus"));
        assert!(output.contains("smartcode-haiku"));
        assert!(output.contains("Per-model breakdown"));
    }

    #[test]
    fn test_format_usage_duration() {
        let s = sample_summary();
        let output = format_usage(&s);
        assert!(output.contains("2m 5s"));
    }

    #[test]
    fn test_format_usage_empty() {
        let s = UsageSummary {
            models: Vec::new(),
            session_duration_secs: 0,
            query_count: 0,
            cache_savings_usd: 0.0,
        };
        let output = format_usage(&s);
        assert!(output.contains("Total tokens:       0"));
    }

    #[tokio::test]
    async fn test_execute_returns_message() {
        let cmd = UsageCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("Token usage")),
            _ => panic!("expected Message"),
        }
    }
}
