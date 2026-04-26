/// Smart text truncation utilities.

/// Truncate a string to at most `max_bytes` bytes, snapping back to a valid
/// UTF-8 char boundary so that multi-byte characters (CJK, emoji, etc.) are
/// never split.  Returns the original string when it already fits.
#[inline]
pub fn safe_truncate(text: &str, max_bytes: usize) -> &str {
    if text.len() <= max_bytes {
        return text;
    }
    let mut end = max_bytes.min(text.len());
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// Truncate text by keeping head and tail lines, inserting a summary in the middle.
/// `head_ratio` controls how much of the budget goes to the head (0.0..=1.0).
pub fn truncate_middle(text: &str, max_lines: usize, head_ratio: f64) -> String {
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() <= max_lines {
        return text.to_string();
    }
    let ratio = head_ratio.clamp(0.0, 1.0);
    let head_count = ((max_lines as f64) * ratio).floor() as usize;
    let tail_count = max_lines.saturating_sub(head_count).saturating_sub(1); // 1 line for marker
    let head_count = head_count.min(lines.len());
    let tail_count = tail_count.min(lines.len().saturating_sub(head_count));
    let skipped = lines.len() - head_count - tail_count;

    let mut result = String::new();
    for line in &lines[..head_count] {
        result.push_str(line);
        result.push('\n');
    }
    result.push_str(&format!("... {} lines truncated ...\n", skipped));
    let tail_start = lines.len() - tail_count;
    for (i, line) in lines[tail_start..].iter().enumerate() {
        result.push_str(line);
        if i < tail_count - 1 || text.ends_with('\n') {
            result.push('\n');
        }
    }
    result
}

/// Truncate text to at most `max_lines` lines, appending an indicator if truncated.
pub fn truncate_lines(text: &str, max_lines: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() <= max_lines {
        return text.to_string();
    }
    let mut result: String = lines[..max_lines].join("\n");
    let remaining = lines.len() - max_lines;
    result.push_str(&format!("\n... ({} more lines)", remaining));
    result
}

/// Truncate text to fit within an approximate token budget.
/// Uses a simple heuristic: ~4 characters per token.
pub fn truncate_to_token_budget(text: &str, max_tokens: usize) -> String {
    let chars_budget = max_tokens * 4;
    if text.len() <= chars_budget {
        return text.to_string();
    }
    let mut end = chars_budget;
    // Snap to char boundary
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    let truncated = &text[..end];
    let remaining_chars = text.len() - end;
    let approx_tokens = remaining_chars / 4;
    format!("{}... (~{} tokens truncated)", truncated, approx_tokens)
}

/// Truncate a string to `max_chars` characters, appending "..." if truncated.
pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let truncated: String = text.chars().take(max_chars.saturating_sub(3)).collect();
    format!("{}...", truncated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_safe_truncate_ascii() {
        assert_eq!(safe_truncate("hello world", 5), "hello");
        assert_eq!(safe_truncate("hi", 10), "hi");
    }

    #[test]
    fn test_safe_truncate_multibyte() {
        // Chinese characters are 3 bytes each in UTF-8
        let text = "你好世界"; // 12 bytes total
        // Requesting 4 bytes should snap back to 3 (one full char)
        assert_eq!(safe_truncate(text, 4), "你");
        // Requesting 7 bytes should snap back to 6 (two full chars)
        assert_eq!(safe_truncate(text, 7), "你好");
        // Exact boundary
        assert_eq!(safe_truncate(text, 6), "你好");
        // Larger than input
        assert_eq!(safe_truncate(text, 100), text);
    }

    #[test]
    fn test_safe_truncate_emoji() {
        // Emoji are 4 bytes each in UTF-8
        let text = "😀😁😂";
        assert_eq!(safe_truncate(text, 5), "😀");
        assert_eq!(safe_truncate(text, 4), "😀");
        assert_eq!(safe_truncate(text, 3), "");
    }

    #[test]
    fn test_truncate_middle_no_truncation() {
        let text = "line1\nline2\nline3";
        assert_eq!(truncate_middle(text, 5, 0.5), text.to_string());
    }

    #[test]
    fn test_truncate_middle_basic() {
        let text = "a\nb\nc\nd\ne\nf\ng\nh\ni\nj";
        let result = truncate_middle(text, 5, 0.5);
        assert!(result.contains("... "));
        assert!(result.contains("lines truncated"));
        assert!(result.starts_with("a\nb\n"));
    }

    #[test]
    fn test_truncate_middle_head_ratio() {
        let text = (1..=20).map(|i| format!("line{}", i)).collect::<Vec<_>>().join("\n");
        let result = truncate_middle(&text, 6, 0.8);
        // With ratio 0.8, head should have ~4 lines out of 6 budget
        assert!(result.contains("lines truncated"));
    }

    #[test]
    fn test_truncate_lines_no_truncation() {
        let text = "one\ntwo\nthree";
        assert_eq!(truncate_lines(text, 10), text.to_string());
    }

    #[test]
    fn test_truncate_lines_truncated() {
        let text = "a\nb\nc\nd\ne\nf";
        let result = truncate_lines(text, 3);
        assert!(result.starts_with("a\nb\nc\n"));
        assert!(result.contains("3 more lines"));
    }

    #[test]
    fn test_truncate_to_token_budget_no_truncation() {
        let text = "short";
        assert_eq!(truncate_to_token_budget(text, 100), text.to_string());
    }

    #[test]
    fn test_truncate_to_token_budget_truncated() {
        let text = "a".repeat(1000);
        let result = truncate_to_token_budget(&text, 10); // 40 chars budget
        assert!(result.len() < 1000);
        assert!(result.contains("tokens truncated"));
    }

    #[test]
    fn test_truncate_chars_no_truncation() {
        assert_eq!(truncate_chars("hello", 10), "hello");
    }

    #[test]
    fn test_truncate_chars_truncated() {
        let result = truncate_chars("hello world", 8);
        assert!(result.ends_with("..."));
        assert!(result.len() <= 8);
    }
}
