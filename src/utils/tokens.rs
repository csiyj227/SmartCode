//! Token estimation utilities.

/// Rough token count estimation: ~4 characters per token.
pub fn estimate_tokens(text: &str) -> usize {
    // This is a widely-used heuristic for English text with code.
    // More accurate would require a real tokenizer (tiktoken), but this
    // is useful for quick budgeting.
    let char_count = text.len();
    (char_count + 3) / 4 // ceiling division
}

/// Estimate token count for a list of messages by serializing their content.
pub fn estimate_message_tokens(messages: &[crate::llm::types::Message]) -> usize {
    use crate::llm::types::ContentBlock;
    let mut total = 0;
    for msg in messages {
        // Each message has ~4 tokens overhead for role/separators
        total += 4;
        for block in &msg.content {
            match block {
                ContentBlock::Text { text } => {
                    total += estimate_tokens(text);
                }
                ContentBlock::ToolUse { input, .. } => {
                    total += estimate_tokens(&input.to_string());
                }
                ContentBlock::ToolResult { content, .. } => {
                    total += estimate_tokens(content);
                }
                ContentBlock::Image { .. } => {
                    // Images are roughly ~1000 tokens
                    total += 1000;
                }
            }
        }
    }
    total
}

/// Truncate text to fit within a token budget.
pub fn truncate_to_token_budget(text: &str, max_tokens: usize) -> String {
    let estimated = estimate_tokens(text);
    if estimated <= max_tokens {
        return text.to_string();
    }
    // Approximate character count for the budget
    let max_chars = max_tokens * 4;
    let mut end = max_chars.min(text.len());
    // Don't break in the middle of a UTF-8 character
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    let mut result = text[..end].to_string();
    result.push_str("\n... [truncated]");
    result
}

/// Estimate API cost in USD based on token counts and model.
pub fn estimate_cost(input_tokens: usize, output_tokens: usize, model: &str) -> f64 {
    // Pricing per million tokens (input, output)
    let (input_rate, output_rate) = match model {
        m if m.contains("opus") => (15.0, 75.0),
        m if m.contains("sonnet") => (3.0, 15.0),
        m if m.contains("haiku") => (0.25, 1.25),
        m if m.contains("gpt-4o") => (2.5, 10.0),
        m if m.contains("gpt-4") => (10.0, 30.0),
        m if m.contains("gpt-3.5") => (0.5, 1.5),
        _ => (3.0, 15.0), // default to sonnet-like pricing
    };
    let input_cost = (input_tokens as f64 / 1_000_000.0) * input_rate;
    let output_cost = (output_tokens as f64 / 1_000_000.0) * output_rate;
    input_cost + output_cost
}

/// Format token count as a human-readable string.
pub fn format_tokens(tokens: usize) -> String {
    if tokens < 1_000 {
        format!("{}", tokens)
    } else if tokens < 1_000_000 {
        format!("{:.1}K", tokens as f64 / 1_000.0)
    } else {
        format!("{:.1}M", tokens as f64 / 1_000_000.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_estimate_tokens_empty() {
        assert_eq!(estimate_tokens(""), 0);
    }

    #[test]
    fn test_estimate_tokens_short() {
        // "hello" = 5 chars => ceil(5/4) = 2
        assert_eq!(estimate_tokens("hello"), 2);
    }

    #[test]
    fn test_estimate_tokens_longer() {
        // 100 chars => 25 tokens
        let text = "a".repeat(100);
        assert_eq!(estimate_tokens(&text), 25);
    }

    #[test]
    fn test_truncate_to_token_budget_no_truncation() {
        let text = "short text";
        assert_eq!(truncate_to_token_budget(text, 100), text);
    }

    #[test]
    fn test_truncate_to_token_budget_truncates() {
        let text = "a".repeat(1000);
        let result = truncate_to_token_budget(&text, 10);
        assert!(result.len() < 1000);
        assert!(result.contains("[truncated]"));
    }

    #[test]
    fn test_estimate_cost() {
        let cost = estimate_cost(1_000_000, 100_000, "smartcode-sonnet");
        assert!((cost - 4.5).abs() < 0.01); // 3.0 + 1.5
    }

    #[test]
    fn test_format_tokens() {
        assert_eq!(format_tokens(500), "500");
        assert_eq!(format_tokens(1500), "1.5K");
        assert_eq!(format_tokens(1_500_000), "1.5M");
    }
}
