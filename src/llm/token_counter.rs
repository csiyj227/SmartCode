//! Token counting utilities with per-model estimators.
//!
//! Provides approximate token counts without requiring external tokenizer
//! crates. Uses character-based heuristics calibrated for cl100k (GPT-4) and
//! SmartCode tokenizers.

use super::config::ProviderType;
use super::types::{ContentBlock, Message, ToolDefinition};

/// Per-character token ratio for different tokenizer families.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TokenizerFamily {
    /// OpenAI cl100k_base (~4 chars per token for English).
    Cl100k,
    /// SmartCode tokenizer (~3.5 chars per token for English).
    SmartCode,
}

impl TokenizerFamily {
    /// Average characters per token for this tokenizer family.
    fn chars_per_token(&self) -> f64 {
        match self {
            Self::Cl100k => 4.0,
            Self::SmartCode => 3.5,
        }
    }

    /// Determine tokenizer family from provider type.
    pub fn from_provider(provider: ProviderType) -> Self {
        match provider {
            ProviderType::Anthropic => Self::SmartCode,
            ProviderType::OpenAi => Self::Cl100k,
        }
    }

    /// Determine tokenizer family from model name.
    pub fn from_model(model: &str) -> Self {
        let lower = model.to_lowercase();
        if lower.starts_with("smartcode") {
            Self::SmartCode
        } else {
            Self::Cl100k
        }
    }
}

/// Token counter with configurable tokenizer family.
pub struct TokenCounter {
    family: TokenizerFamily,
}

impl TokenCounter {
    /// Create a counter for a specific tokenizer family.
    pub fn new(family: TokenizerFamily) -> Self {
        Self { family }
    }

    /// Create a counter based on model name.
    pub fn for_model(model: &str) -> Self {
        Self::new(TokenizerFamily::from_model(model))
    }

    /// Estimate token count for a plain text string.
    ///
    /// Uses character-based heuristic with adjustments for whitespace and
    /// special characters.
    pub fn count_text(&self, text: &str) -> u64 {
        if text.is_empty() {
            return 0;
        }

        let char_count = text.chars().count() as f64;
        let cpt = self.family.chars_per_token();

        // Base estimate
        let mut estimate = char_count / cpt;

        // Adjust for whitespace-heavy text (more tokens per char)
        let whitespace_ratio =
            text.chars().filter(|c| c.is_whitespace()).count() as f64 / char_count;
        if whitespace_ratio > 0.2 {
            estimate *= 1.1;
        }

        // Adjust for code-like content (more special chars = more tokens)
        let special_ratio = text
            .chars()
            .filter(|c| !c.is_alphanumeric() && !c.is_whitespace())
            .count() as f64
            / char_count;
        if special_ratio > 0.15 {
            estimate *= 1.15;
        }

        // Minimum 1 token for non-empty text
        (estimate.ceil() as u64).max(1)
    }

    /// Estimate token count for a list of messages.
    ///
    /// Includes per-message overhead (role markers, delimiters) typical of
    /// chat-formatted prompts.
    pub fn count_messages(&self, messages: &[Message]) -> u64 {
        let per_message_overhead: u64 = match self.family {
            TokenizerFamily::Cl100k => 4, // <|im_start|>role\n...<|im_end|>
            TokenizerFamily::SmartCode => 3, // role markers
        };

        let mut total: u64 = 0;
        for msg in messages {
            total += per_message_overhead;
            for block in &msg.content {
                total += self.count_content_block(block);
            }
        }

        // Reply priming tokens
        total += match self.family {
            TokenizerFamily::Cl100k => 3,
            TokenizerFamily::SmartCode => 3,
        };

        total
    }

    /// Estimate tokens for a single content block.
    fn count_content_block(&self, block: &ContentBlock) -> u64 {
        match block {
            ContentBlock::Text { text } => self.count_text(text),
            ContentBlock::ToolUse { id, name, input } => {
                let json_str = input.to_string();
                self.count_text(id) + self.count_text(name) + self.count_text(&json_str) + 5
            }
            ContentBlock::ToolResult {
                tool_use_id,
                content,
                ..
            } => self.count_text(tool_use_id) + self.count_text(content) + 3,
            ContentBlock::Image { .. } => {
                // Images are typically billed at a fixed rate; approximate
                // based on typical image token counts.
                1000
            }
        }
    }

    /// Estimate token count for tool definitions (schema overhead in the
    /// prompt).
    pub fn count_tool_definitions(&self, tools: &[ToolDefinition]) -> u64 {
        let mut total: u64 = 0;
        for tool in tools {
            // Name + description + schema JSON
            total += self.count_text(&tool.name);
            total += self.count_text(&tool.description);
            let schema_str = tool.input_schema.to_string();
            total += self.count_text(&schema_str);
            // Structural overhead per tool
            total += 10;
        }
        // Global tool preamble
        if !tools.is_empty() {
            total += 12;
        }
        total
    }

    /// Estimate total prompt tokens including system, messages, and tools.
    pub fn estimate_prompt_tokens(
        &self,
        system: Option<&str>,
        messages: &[Message],
        tools: &[ToolDefinition],
    ) -> u64 {
        let mut total = 0u64;

        if let Some(sys) = system {
            total += self.count_text(sys) + 4; // system overhead
        }

        total += self.count_messages(messages);
        total += self.count_tool_definitions(tools);

        total
    }

    /// Return the tokenizer family.
    pub fn family(&self) -> TokenizerFamily {
        self.family
    }

    /// Count tokens for text that may contain CJK characters.
    ///
    /// CJK characters are typically tokenized as 1-2 tokens each
    /// (compared to ~4 English chars per token). This method applies
    /// a CJK-aware correction factor.
    pub fn count_text_cjk_aware(&self, text: &str) -> u64 {
        if text.is_empty() {
            return 0;
        }

        let mut ascii_chars = 0u64;
        let mut cjk_chars = 0u64;
        let mut other_chars = 0u64;

        for ch in text.chars() {
            if is_cjk_character(ch) {
                cjk_chars += 1;
            } else if ch.is_ascii() {
                ascii_chars += 1;
            } else {
                other_chars += 1;
            }
        }

        let cpt = self.family.chars_per_token();

        // ASCII: standard chars-per-token ratio
        let ascii_tokens = ascii_chars as f64 / cpt;
        // CJK: roughly 1.5 tokens per character for both tokenizer families
        let cjk_tokens = cjk_chars as f64 * 1.5;
        // Other Unicode: roughly 2 chars per token
        let other_tokens = other_chars as f64 / 2.0;

        let total = ascii_tokens + cjk_tokens + other_tokens;
        (total.ceil() as u64).max(1)
    }

    /// Calculate the token budget for a conversation after reserving
    /// tokens for the system prompt and output.
    ///
    /// Returns the maximum number of tokens available for conversation
    /// messages, given the model's context window.
    pub fn conversation_token_budget(
        &self,
        model: &str,
        system_prompt: Option<&str>,
        tools: &[ToolDefinition],
    ) -> ConversationBudget {
        let context_window = super::config::context_window_for_model(model);
        let max_output = super::config::max_output_for_model(model) as u64;

        // Reserve tokens for system prompt
        let system_tokens = match system_prompt {
            Some(text) => self.count_text(text) + 4, // +4 for system overhead
            None => 0,
        };

        // Reserve tokens for tool definitions
        let tool_tokens = self.count_tool_definitions(tools);

        // Reserve for output
        let output_reservation = max_output;

        // Safety margin (5% of context window, minimum 200 tokens)
        let safety_margin = ((context_window as f64 * 0.05) as u64).max(200);

        let reserved = system_tokens + tool_tokens + output_reservation + safety_margin;
        let available = context_window.saturating_sub(reserved);

        ConversationBudget {
            context_window,
            system_prompt_tokens: system_tokens,
            tool_definition_tokens: tool_tokens,
            output_reservation,
            safety_margin,
            available_for_messages: available,
        }
    }

    /// Determine which messages to truncate to fit within a token budget.
    ///
    /// Returns indices of messages to keep, using the specified strategy.
    pub fn truncate_messages(
        &self,
        messages: &[Message],
        max_tokens: u64,
        strategy: TruncationStrategy,
    ) -> TruncationResult {
        let message_tokens: Vec<u64> = messages
            .iter()
            .map(|m| self.count_message_tokens(m))
            .collect();
        let total: u64 = message_tokens.iter().sum();

        if total <= max_tokens {
            return TruncationResult {
                kept_indices: (0..messages.len()).collect(),
                removed_count: 0,
                tokens_before: total,
                tokens_after: total,
            };
        }

        match strategy {
            TruncationStrategy::OldestFirst => {
                self.truncate_oldest_first(messages, &message_tokens, max_tokens, total)
            }
            TruncationStrategy::SummarizeOldest { keep_recent } => {
                self.truncate_summarize_oldest(
                    messages,
                    &message_tokens,
                    max_tokens,
                    total,
                    keep_recent,
                )
            }
            TruncationStrategy::DropToolResults => {
                self.truncate_drop_tool_results(messages, &message_tokens, max_tokens, total)
            }
        }
    }

    /// Estimate token count for a single message (including overhead).
    fn count_message_tokens(&self, message: &Message) -> u64 {
        let per_message_overhead: u64 = match self.family {
            TokenizerFamily::Cl100k => 4,
            TokenizerFamily::SmartCode => 3,
        };
        let content_tokens: u64 = message
            .content
            .iter()
            .map(|block| self.count_content_block(block))
            .sum();
        per_message_overhead + content_tokens
    }

    /// Truncation strategy: remove oldest messages first, always preserving
    /// the first message and the most recent messages.
    fn truncate_oldest_first(
        &self,
        messages: &[Message],
        tokens: &[u64],
        max_tokens: u64,
        total: u64,
    ) -> TruncationResult {
        if messages.len() <= 2 {
            return TruncationResult {
                kept_indices: (0..messages.len()).collect(),
                removed_count: 0,
                tokens_before: total,
                tokens_after: total,
            };
        }

        let mut kept = vec![true; messages.len()];
        let mut current_total = total;
        // Remove from index 1 forward (preserve first and work backward from end)
        for i in 1..messages.len().saturating_sub(1) {
            if current_total <= max_tokens {
                break;
            }
            kept[i] = false;
            current_total -= tokens[i];
        }

        let kept_indices: Vec<usize> = kept
            .iter()
            .enumerate()
            .filter(|(_, &k)| k)
            .map(|(i, _)| i)
            .collect();
        let removed = messages.len() - kept_indices.len();

        TruncationResult {
            kept_indices,
            removed_count: removed,
            tokens_before: total,
            tokens_after: current_total,
        }
    }

    /// Truncation strategy: mark oldest messages for summarization,
    /// keeping the N most recent messages.
    fn truncate_summarize_oldest(
        &self,
        messages: &[Message],
        tokens: &[u64],
        max_tokens: u64,
        total: u64,
        keep_recent: usize,
    ) -> TruncationResult {
        let keep_count = keep_recent.min(messages.len());
        let cutoff = messages.len().saturating_sub(keep_count);

        // Keep the most recent messages and the first message
        let mut kept_indices = Vec::new();
        let mut after_total = 0u64;

        // Always keep first message
        if !messages.is_empty() {
            kept_indices.push(0);
            after_total += tokens[0];
        }

        // Keep the most recent messages
        for i in cutoff..messages.len() {
            if i > 0 {
                kept_indices.push(i);
                after_total += tokens[i];
            }
        }

        // If still over budget, remove from the kept recent messages (oldest of the recent)
        let mut final_kept = kept_indices.clone();
        // Remove from index 1 (skip first), always removing the oldest remaining
        while after_total > max_tokens && final_kept.len() > 2 {
            after_total -= tokens[final_kept[1]];
            final_kept.remove(1);
        }

        let removed = messages.len() - final_kept.len();
        TruncationResult {
            kept_indices: final_kept,
            removed_count: removed,
            tokens_before: total,
            tokens_after: after_total,
        }
    }

    /// Truncation strategy: drop tool result messages first (they tend to be large).
    fn truncate_drop_tool_results(
        &self,
        messages: &[Message],
        tokens: &[u64],
        max_tokens: u64,
        total: u64,
    ) -> TruncationResult {
        let mut kept = vec![true; messages.len()];
        let mut current_total = total;

        // First pass: drop tool results (oldest first)
        for i in 0..messages.len() {
            if current_total <= max_tokens {
                break;
            }
            let has_tool_result = messages[i].content.iter().any(|b| {
                matches!(b, ContentBlock::ToolResult { .. })
            });
            if has_tool_result {
                kept[i] = false;
                current_total -= tokens[i];
            }
        }

        // Second pass: if still over, remove oldest non-tool messages
        if current_total > max_tokens {
            for i in 1..messages.len().saturating_sub(1) {
                if current_total <= max_tokens {
                    break;
                }
                if kept[i] {
                    kept[i] = false;
                    current_total -= tokens[i];
                }
            }
        }

        let kept_indices: Vec<usize> = kept
            .iter()
            .enumerate()
            .filter(|(_, &k)| k)
            .map(|(i, _)| i)
            .collect();
        let removed = messages.len() - kept_indices.len();

        TruncationResult {
            kept_indices,
            removed_count: removed,
            tokens_before: total,
            tokens_after: current_total,
        }
    }
}

/// Token budget breakdown for a conversation.
#[derive(Debug, Clone)]
pub struct ConversationBudget {
    /// Total context window size.
    pub context_window: u64,
    /// Tokens reserved for the system prompt.
    pub system_prompt_tokens: u64,
    /// Tokens reserved for tool definitions.
    pub tool_definition_tokens: u64,
    /// Tokens reserved for model output.
    pub output_reservation: u64,
    /// Safety margin tokens.
    pub safety_margin: u64,
    /// Tokens available for conversation messages.
    pub available_for_messages: u64,
}

impl ConversationBudget {
    /// Total reserved tokens (everything except available_for_messages).
    pub fn total_reserved(&self) -> u64 {
        self.system_prompt_tokens + self.tool_definition_tokens
            + self.output_reservation + self.safety_margin
    }

    /// Percentage of context window available for messages.
    pub fn available_pct(&self) -> f64 {
        if self.context_window == 0 {
            return 0.0;
        }
        self.available_for_messages as f64 / self.context_window as f64
    }
}

/// Strategy for truncating messages to fit within a token budget.
#[derive(Debug, Clone)]
pub enum TruncationStrategy {
    /// Remove oldest messages first (preserve first and latest).
    OldestFirst,
    /// Keep the N most recent messages and mark older ones for summarization.
    SummarizeOldest { keep_recent: usize },
    /// Drop tool result messages first (they tend to be large).
    DropToolResults,
}

/// Result of a truncation operation.
#[derive(Debug, Clone)]
pub struct TruncationResult {
    /// Indices of messages that should be kept.
    pub kept_indices: Vec<usize>,
    /// Number of messages removed.
    pub removed_count: usize,
    /// Total tokens before truncation.
    pub tokens_before: u64,
    /// Total tokens after truncation.
    pub tokens_after: u64,
}

impl TruncationResult {
    /// Whether any truncation occurred.
    pub fn was_truncated(&self) -> bool {
        self.removed_count > 0
    }

    /// Tokens saved by truncation.
    pub fn tokens_saved(&self) -> u64 {
        self.tokens_before.saturating_sub(self.tokens_after)
    }
}

/// Check if a character is a CJK (Chinese, Japanese, Korean) character.
fn is_cjk_character(ch: char) -> bool {
    let cp = ch as u32;
    // CJK Unified Ideographs
    (0x4E00..=0x9FFF).contains(&cp)
    // CJK Unified Ideographs Extension A
    || (0x3400..=0x4DBF).contains(&cp)
    // CJK Unified Ideographs Extension B
    || (0x20000..=0x2A6DF).contains(&cp)
    // CJK Compatibility Ideographs
    || (0xF900..=0xFAFF).contains(&cp)
    // Hiragana
    || (0x3040..=0x309F).contains(&cp)
    // Katakana
    || (0x30A0..=0x30FF).contains(&cp)
    // Hangul Syllables
    || (0xAC00..=0xD7AF).contains(&cp)
    // Hangul Jamo
    || (0x1100..=0x11FF).contains(&cp)
    // CJK Symbols and Punctuation
    || (0x3000..=0x303F).contains(&cp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::types::{ContentBlock, Message, Role, ToolDefinition};

    fn make_counter(family: TokenizerFamily) -> TokenCounter {
        TokenCounter::new(family)
    }

    #[test]
    fn test_count_text_empty() {
        let counter = make_counter(TokenizerFamily::SmartCode);
        assert_eq!(counter.count_text(""), 0);
    }

    #[test]
    fn test_count_text_short() {
        let counter = make_counter(TokenizerFamily::SmartCode);
        let count = counter.count_text("hello");
        // "hello" = 5 chars, ~3.5 chars/token => ~2 tokens
        assert!(count >= 1 && count <= 5);
    }

    #[test]
    fn test_count_text_cl100k_vs_smartcode() {
        let cl100k = make_counter(TokenizerFamily::Cl100k);
        let smartcode = make_counter(TokenizerFamily::SmartCode);
        let text = "This is a moderately long piece of text used for testing token counting.";
        let cl100k_count = cl100k.count_text(text);
        let smartcode_count = smartcode.count_text(text);
        // SmartCode tokenizer has fewer chars per token, so should produce more tokens
        assert!(smartcode_count >= cl100k_count);
    }

    #[test]
    fn test_count_messages_basic() {
        let counter = make_counter(TokenizerFamily::SmartCode);
        let messages = vec![
            Message {
                role: Role::User,
                content: vec![ContentBlock::Text {
                    text: "What is Rust?".into(),
                }],
                id: None,
                uuid: None,
                parent_uuid: None,
                is_meta: false,
            },
            Message {
                role: Role::Assistant,
                content: vec![ContentBlock::Text {
                    text: "Rust is a systems programming language.".into(),
                }],
                id: None,
                uuid: None,
                parent_uuid: None,
                is_meta: false,
            },
        ];
        let count = counter.count_messages(&messages);
        // Should be > 0 and reasonable
        assert!(count > 5);
        assert!(count < 200);
    }

    #[test]
    fn test_count_tool_definitions() {
        let counter = make_counter(TokenizerFamily::Cl100k);
        let tools = vec![
            ToolDefinition {
                name: "bash".into(),
                description: "Execute a shell command".into(),
                input_schema: serde_json::json!({
                    "type": "object",
                    "properties": {
                        "command": {"type": "string"}
                    },
                    "required": ["command"]
                }),
            },
            ToolDefinition {
                name: "read_file".into(),
                description: "Read contents of a file".into(),
                input_schema: serde_json::json!({
                    "type": "object",
                    "properties": {
                        "path": {"type": "string"}
                    }
                }),
            },
        ];
        let count = counter.count_tool_definitions(&tools);
        // Should include overhead for 2 tools + global preamble
        assert!(count > 30);
    }

    #[test]
    fn test_tokenizer_family_from_model() {
        assert_eq!(
            TokenizerFamily::from_model("smartcode-sonnet-4-20250514"),
            TokenizerFamily::SmartCode
        );
        assert_eq!(
            TokenizerFamily::from_model("gpt-4o"),
            TokenizerFamily::Cl100k
        );
        assert_eq!(
            TokenizerFamily::from_model("o1"),
            TokenizerFamily::Cl100k
        );
    }

    #[test]
    fn test_for_model_constructor() {
        let counter = TokenCounter::for_model("smartcode-opus-4-20250514");
        assert_eq!(counter.family(), TokenizerFamily::SmartCode);
    }

    #[test]
    fn test_estimate_prompt_tokens() {
        let counter = make_counter(TokenizerFamily::SmartCode);
        let messages = vec![Message {
            role: Role::User,
            content: vec![ContentBlock::Text {
                text: "Hello".into(),
            }],
            id: None,
            uuid: None,
            parent_uuid: None,
            is_meta: false,
        }];
        let total = counter.estimate_prompt_tokens(
            Some("You are a helpful assistant."),
            &messages,
            &[],
        );
        assert!(total > 5);
    }

    #[test]
    fn test_count_code_text_adjustment() {
        let counter = make_counter(TokenizerFamily::Cl100k);
        let plain = "This is plain English text without special characters at all";
        let code = "fn main() { let x = vec![1,2,3]; println!(\"{:?}\", x); }";
        let plain_count = counter.count_text(plain);
        let code_count = counter.count_text(code);
        // Code with many special chars should have similar or higher count per char
        // Both should be reasonable
        assert!(plain_count > 0);
        assert!(code_count > 0);
    }

    // ── New tests: CJK character handling ──

    #[test]
    fn test_count_text_cjk_chinese() {
        let counter = make_counter(TokenizerFamily::SmartCode);
        let text = "你好世界，这是一个测试";
        let count = counter.count_text_cjk_aware(text);
        // CJK characters: ~1.5 tokens each. 10 CJK chars + 1 comma ≈ 16 tokens
        assert!(count > 10);
        assert!(count < 30);
    }

    #[test]
    fn test_count_text_cjk_japanese() {
        let counter = make_counter(TokenizerFamily::Cl100k);
        let text = "こんにちは世界";
        let count = counter.count_text_cjk_aware(text);
        // 7 characters, mostly hiragana/kanji
        assert!(count >= 7);
    }

    #[test]
    fn test_count_text_cjk_korean() {
        let counter = make_counter(TokenizerFamily::SmartCode);
        let text = "안녕하세요";
        let count = counter.count_text_cjk_aware(text);
        // 5 Hangul characters
        assert!(count >= 5);
    }

    #[test]
    fn test_count_text_cjk_mixed() {
        let counter = make_counter(TokenizerFamily::SmartCode);
        let english_text = "Hello world, this is a test message";
        let mixed_text = "Hello 你好 world 世界 test 测试";
        let en_count = counter.count_text_cjk_aware(english_text);
        let mixed_count = counter.count_text_cjk_aware(mixed_text);
        // Mixed text with CJK should use more tokens per character
        assert!(mixed_count > 0);
        assert!(en_count > 0);
    }

    #[test]
    fn test_count_text_cjk_empty() {
        let counter = make_counter(TokenizerFamily::SmartCode);
        assert_eq!(counter.count_text_cjk_aware(""), 0);
    }

    #[test]
    fn test_cjk_higher_than_english_per_char() {
        let counter = make_counter(TokenizerFamily::SmartCode);
        // Compare same-length strings
        let english = "abcdefghij"; // 10 ASCII chars
        let chinese = "一二三四五六七八九十"; // 10 CJK chars
        let en_tokens = counter.count_text_cjk_aware(english);
        let cjk_tokens = counter.count_text_cjk_aware(chinese);
        // CJK should produce more tokens for same character count
        assert!(cjk_tokens > en_tokens);
    }

    // ── New tests: Conversation token budget ──

    #[test]
    fn test_conversation_budget_basic() {
        let counter = make_counter(TokenizerFamily::SmartCode);
        let budget = counter.conversation_token_budget(
            "smartcode-sonnet-4-20250514",
            Some("You are a helpful assistant."),
            &[],
        );
        assert_eq!(budget.context_window, 200_000);
        assert!(budget.system_prompt_tokens > 0);
        assert!(budget.available_for_messages > 0);
        assert!(budget.available_for_messages < budget.context_window);
        assert!(budget.total_reserved() > 0);
    }

    #[test]
    fn test_conversation_budget_with_tools() {
        let counter = make_counter(TokenizerFamily::SmartCode);
        let tools = vec![
            ToolDefinition {
                name: "bash".into(),
                description: "Execute a shell command".into(),
                input_schema: serde_json::json!({"type": "object"}),
            },
        ];
        let without_tools = counter.conversation_token_budget(
            "smartcode-sonnet-4-20250514", Some("sys"), &[],
        );
        let with_tools = counter.conversation_token_budget(
            "smartcode-sonnet-4-20250514", Some("sys"), &tools,
        );
        // Budget with tools should have less available space
        assert!(with_tools.available_for_messages < without_tools.available_for_messages);
        assert!(with_tools.tool_definition_tokens > 0);
    }

    #[test]
    fn test_conversation_budget_available_pct() {
        let counter = make_counter(TokenizerFamily::SmartCode);
        let budget = counter.conversation_token_budget(
            "smartcode-sonnet-4-20250514",
            None,
            &[],
        );
        let pct = budget.available_pct();
        assert!(pct > 0.0);
        assert!(pct < 1.0);
    }

    // ── New tests: Truncation strategies ──

    fn make_test_messages(count: usize) -> Vec<Message> {
        (0..count).map(|i| {
            Message {
                role: if i % 2 == 0 { Role::User } else { Role::Assistant },
                content: vec![ContentBlock::Text {
                    text: format!("Message number {} with some additional content to make it longer for testing purposes", i),
                }],
                id: None,
                uuid: None,
                parent_uuid: None,
                is_meta: false,
            }
        }).collect()
    }

    #[test]
    fn test_truncate_no_truncation_needed() {
        let counter = make_counter(TokenizerFamily::SmartCode);
        let messages = make_test_messages(3);
        let result = counter.truncate_messages(&messages, 100_000, TruncationStrategy::OldestFirst);
        assert!(!result.was_truncated());
        assert_eq!(result.removed_count, 0);
        assert_eq!(result.kept_indices.len(), 3);
    }

    #[test]
    fn test_truncate_oldest_first() {
        let counter = make_counter(TokenizerFamily::SmartCode);
        let messages = make_test_messages(10);
        let result = counter.truncate_messages(&messages, 50, TruncationStrategy::OldestFirst);
        assert!(result.was_truncated());
        assert!(result.removed_count > 0);
        // First message should always be preserved
        assert!(result.kept_indices.contains(&0));
        // Last message should be preserved
        assert!(result.kept_indices.contains(&9));
        assert!(result.tokens_saved() > 0);
    }

    #[test]
    fn test_truncate_summarize_oldest() {
        let counter = make_counter(TokenizerFamily::SmartCode);
        let messages = make_test_messages(10);
        let result = counter.truncate_messages(
            &messages,
            50,
            TruncationStrategy::SummarizeOldest { keep_recent: 3 },
        );
        assert!(result.was_truncated());
        // First message preserved
        assert!(result.kept_indices.contains(&0));
        // Recent messages should be preserved
        assert!(result.kept_indices.contains(&9));
    }

    #[test]
    fn test_truncate_drop_tool_results() {
        let counter = make_counter(TokenizerFamily::SmartCode);
        let mut messages = make_test_messages(6);
        // Add a tool result message at index 2
        messages[2] = Message {
            role: Role::User,
            content: vec![ContentBlock::ToolResult {
                tool_use_id: "t1".into(),
                content: "A very long tool output that takes many tokens to encode in the conversation".repeat(10),
                is_error: false,
            }],
            id: None,
            uuid: None,
            parent_uuid: None,
            is_meta: false,
        };
        let result = counter.truncate_messages(
            &messages,
            100,
            TruncationStrategy::DropToolResults,
        );
        assert!(result.was_truncated());
        // Tool result message should be dropped first
        assert!(!result.kept_indices.contains(&2));
    }

    #[test]
    fn test_truncation_result_tokens_saved() {
        let result = TruncationResult {
            kept_indices: vec![0, 5],
            removed_count: 4,
            tokens_before: 1000,
            tokens_after: 200,
        };
        assert_eq!(result.tokens_saved(), 800);
        assert!(result.was_truncated());
    }

    // ── New tests: is_cjk_character ──

    #[test]
    fn test_is_cjk_character() {
        assert!(is_cjk_character('中'));
        assert!(is_cjk_character('は'));
        assert!(is_cjk_character('한'));
        assert!(!is_cjk_character('A'));
        assert!(!is_cjk_character('1'));
        assert!(!is_cjk_character(' '));
    }
}
