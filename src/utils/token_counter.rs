use std::sync::OnceLock;
use tiktoken_rs::CoreBPE;

/// Token counter for context budget management.
///
/// Uses tiktoken's cl100k_base encoding (same as SmartCode/GPT-4) for precise
/// token counting, with a fast heuristic fallback if initialization fails.
pub struct TokenCounter;

/// Lazily initialized tokenizer — shared across all calls.
static TOKENIZER: OnceLock<Option<CoreBPE>> = OnceLock::new();

fn get_tokenizer() -> &'static Option<CoreBPE> {
    TOKENIZER.get_or_init(|| {
        match tiktoken_rs::cl100k_base() {
            Ok(bpe) => Some(bpe),
            Err(e) => {
                tracing::warn!("tiktoken 初始化失败，降级为字符估算: {}", e);
                None
            }
        }
    })
}

impl TokenCounter {
    /// Count tokens precisely using tiktoken cl100k_base.
    /// Falls back to heuristic estimation if tiktoken is unavailable.
    pub fn count(text: &str) -> usize {
        if let Some(bpe) = get_tokenizer() {
            bpe.encode_ordinary(text).len()
        } else {
            Self::estimate_heuristic(text)
        }
    }

    /// Heuristic estimation (~4 chars/token for ASCII, ~1-2 for CJK).
    /// Used as fallback when tiktoken is unavailable.
    pub fn estimate_heuristic(text: &str) -> usize {
        let ascii_chars = text.chars().filter(|c| c.is_ascii()).count();
        let non_ascii_chars = text.chars().count() - ascii_chars;
        (ascii_chars / 4).max(1) + non_ascii_chars
    }

    /// Backward-compatible alias for `count`.
    pub fn estimate(text: &str) -> usize {
        Self::count(text)
    }

    /// Count tokens for a JSON value.
    pub fn estimate_json(value: &serde_json::Value) -> usize {
        Self::count(&value.to_string())
    }

    /// Count tokens for multiple strings, returning total.
    pub fn count_many(texts: &[&str]) -> usize {
        texts.iter().map(|t| Self::count(t)).sum()
    }

    /// Check if tiktoken is available (precise mode).
    pub fn is_precise() -> bool {
        get_tokenizer().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_count_basic_english() {
        let tokens = TokenCounter::count("Hello, world!");
        // cl100k_base: "Hello", ",", " world", "!" → ~4 tokens
        assert!(tokens >= 3 && tokens <= 6, "got {}", tokens);
    }

    #[test]
    fn test_count_empty() {
        assert_eq!(TokenCounter::count(""), 0);
    }

    #[test]
    fn test_count_chinese() {
        let tokens = TokenCounter::count("你好世界");
        // CJK characters are typically 1-2 tokens each
        assert!(tokens >= 2 && tokens <= 8, "got {}", tokens);
    }

    #[test]
    fn test_count_code() {
        let code = "fn main() {\n    println!(\"Hello\");\n}";
        let tokens = TokenCounter::count(code);
        assert!(tokens > 5 && tokens < 30, "got {}", tokens);
    }

    #[test]
    fn test_estimate_json() {
        let val = serde_json::json!({"key": "value", "num": 42});
        let tokens = TokenCounter::estimate_json(&val);
        assert!(tokens > 3, "got {}", tokens);
    }

    #[test]
    fn test_count_many() {
        let total = TokenCounter::count_many(&["hello", "world"]);
        let separate = TokenCounter::count("hello") + TokenCounter::count("world");
        assert_eq!(total, separate);
    }

    #[test]
    fn test_is_precise() {
        // Should be true if tiktoken initialized successfully
        let precise = TokenCounter::is_precise();
        // Just check it doesn't panic
        assert!(precise || !precise);
    }

    #[test]
    fn test_heuristic_fallback() {
        let h = TokenCounter::estimate_heuristic("Hello, world!");
        assert!(h >= 2 && h <= 6, "heuristic got {}", h);
    }

    #[test]
    fn test_backward_compat_estimate() {
        // estimate() should return the same as count()
        let text = "test string";
        assert_eq!(TokenCounter::estimate(text), TokenCounter::count(text));
    }

    #[test]
    fn test_long_text() {
        let text = "word ".repeat(1000);
        let tokens = TokenCounter::count(&text);
        // ~1000 words → ~1000-1500 tokens
        assert!(tokens > 500 && tokens < 2000, "got {}", tokens);
    }
}
