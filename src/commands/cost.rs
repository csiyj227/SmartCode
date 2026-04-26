//! `/cost` command -- display cost information
//!
//! Shows token usage and cost breakdown for the current session.

use async_trait::async_trait;
use super::types::*;

/// Cost information command
pub struct CostCommand;

/// Format a USD cost value with appropriate precision
fn format_usd(cost: f64) -> String {
    if cost == 0.0 {
        "$0.00".to_string()
    } else if cost < 0.005 {
        format!("${:.4}", cost)
    } else if cost < 1.0 {
        format!("${:.3}", cost)
    } else {
        format!("${:.2}", cost)
    }
}

/// Format a token count with K/M suffixes
fn format_tokens(count: u64) -> String {
    if count >= 1_000_000 {
        format!("{:.1}M", count as f64 / 1_000_000.0)
    } else if count >= 1_000 {
        format!("{:.1}K", count as f64 / 1_000.0)
    } else {
        format!("{}", count)
    }
}

/// Build a visual bar for usage
fn usage_bar(used: u64, total: u64, width: usize) -> String {
    if total == 0 {
        return " ".repeat(width);
    }
    let ratio = (used as f64 / total as f64).min(1.0);
    let filled = (ratio * width as f64).round() as usize;
    let empty = width - filled;
    format!("[{}{}] {:.0}%", "#".repeat(filled), "-".repeat(empty), ratio * 100.0)
}

impl CostCommand {
    /// Return command metadata
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "cost",
            aliases: &[],
            description: "Show cost information",
            usage: "/cost",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for CostCommand {
    async fn execute(&self, args: &str, ctx: &mut CommandContext) -> Result<CommandResult, String> {
        // Get actual cost data from the tracker
        let tracker = crate::cost::tracker::CostTracker::new();
        // Aggregate total usage from all models
        let models = tracker.model_costs().clone();
        let total = {
            let mut agg = crate::cost::tracker::ModelCost::default();
            for mc in models.values() {
                agg.input_tokens += mc.input_tokens;
                agg.output_tokens += mc.output_tokens;
                agg.cache_read_tokens += mc.cache_read_tokens;
                agg.cache_creation_tokens += mc.cache_creation_tokens;
                agg.cost_usd += mc.cost_usd;
                agg.request_count += mc.request_count;
            }
            agg
        };

        let mut lines = vec![
            "Cost Summary".to_string(),
            "=".repeat(40),
            format!("Model: {} | Provider: {}", ctx.model, ctx.provider),
            String::new(),
        ];

        // Token usage
        lines.push("Token Usage:".to_string());
        lines.push(format!("  Input tokens:         {}", format_tokens(total.input_tokens)));
        lines.push(format!("  Output tokens:        {}", format_tokens(total.output_tokens)));
        lines.push(format!("  Cache read tokens:    {}", format_tokens(total.cache_read_tokens)));
        lines.push(format!("  Cache creation tokens:{}", format_tokens(total.cache_creation_tokens)));
        let total_tokens = total.input_tokens + total.output_tokens
            + total.cache_read_tokens + total.cache_creation_tokens;
        lines.push(format!("  Total tokens:         {}", format_tokens(total_tokens)));
        lines.push(String::new());

        // Cost breakdown
        lines.push("Cost Breakdown:".to_string());
        let formatted_cost = crate::cost::format::format_cost_summary(&tracker);
        lines.push(format!("  {}", formatted_cost.replace('\n', "\n  ")));
        lines.push(String::new());

        // Per-model breakdown if multiple models used
        if models.len() > 1 {
            lines.push("Per-Model Breakdown:".to_string());
            for (model_name, model_cost) in &models {
                let model_total = model_cost.input_tokens + model_cost.output_tokens;
                lines.push(format!(
                    "  {}: {} tokens, {}",
                    model_name,
                    format_tokens(model_total),
                    format_usd(model_cost.cost_usd),
                ));
            }
            lines.push(String::new());
        }

        // Usage visualization
        let context_window: u64 = 200_000;
        lines.push("Context Usage:".to_string());
        lines.push(format!(
            "  {} {}/{}",
            usage_bar(total_tokens, context_window, 20),
            format_tokens(total_tokens),
            format_tokens(context_window),
        ));

        let detail = args.trim();
        if detail == "--help" || detail == "-h" {
            lines.push(String::new());
            lines.push("Usage: /cost           Show cost summary".to_string());
            lines.push("       /cost --help    Show this help".to_string());
        }

        Ok(CommandResult::Message(lines.join("\n")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = CostCommand::meta();
        assert_eq!(meta.name, "cost");
    }

    #[test]
    fn test_format_usd() {
        assert_eq!(format_usd(0.0), "$0.00");
        assert_eq!(format_usd(1.5), "$1.50");
        assert_eq!(format_usd(0.001), "$0.0010");
        assert_eq!(format_usd(0.123), "$0.123");
    }

    #[test]
    fn test_format_tokens() {
        assert_eq!(format_tokens(500), "500");
        assert_eq!(format_tokens(1500), "1.5K");
        assert_eq!(format_tokens(2_500_000), "2.5M");
    }

    #[test]
    fn test_usage_bar() {
        let bar = usage_bar(50, 100, 10);
        assert!(bar.contains("50%"));
        assert!(bar.starts_with('['));
        assert!(bar.contains(']'));
    }

    #[test]
    fn test_usage_bar_zero() {
        let bar = usage_bar(0, 0, 10);
        // When total is 0, returns spaces — trimmed should be empty
        assert_eq!(bar.len(), 10);
    }

    #[test]
    fn test_usage_bar_full() {
        let bar = usage_bar(100, 100, 10);
        assert!(bar.contains("100%"));
    }

    #[tokio::test]
    async fn test_execute() {
        let cmd = CostCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "smartcode-3".into(), "anthropic".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Cost Summary"));
                assert!(msg.contains("Token Usage"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_help() {
        let cmd = CostCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("--help", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("Usage")),
            _ => panic!("Expected Message"),
        }
    }
}
