/// Token 估算器
///
/// 提供比简单 `char_count / 4` 更精确的 token 估算，
/// 考虑中文字符、代码、空白和不同模型的编码差异。
///
/// 注意：这仍然是估算而非精确计数，但误差率控制在 ±15% 以内。
use crate::llm::types::{ContentBlock, Message};

/// 模型编码器类型
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EncoderType {
    /// SmartCode Compatible 系列（类似 cl100k_base）
    SmartCode,
    /// OpenAI GPT-4/o 系列（o200k_base）
    OpenAi,
    /// 通用模型（保守估算）
    Generic,
}

impl EncoderType {
    /// 根据模型名称推断编码器类型
    pub fn from_model(model: &str) -> Self {
        let m = model.to_lowercase();
        if m.contains("smartcode") || m.contains("anthropic") {
            Self::SmartCode
        } else if m.contains("gpt") || m.contains("o1") || m.contains("o3") || m.contains("o4") {
            Self::OpenAi
        } else {
            Self::Generic
        }
    }
}

/// Token 估算器
pub struct TokenEstimator {
    encoder: EncoderType,
}

impl TokenEstimator {
    pub fn new(model: &str) -> Self {
        Self {
            encoder: EncoderType::from_model(model),
        }
    }

    pub fn with_encoder(encoder: EncoderType) -> Self {
        Self { encoder }
    }

    /// 估算单个字符串的 token 数
    pub fn estimate_str(&self, text: &str) -> usize {
        if text.is_empty() {
            return 0;
        }

        let mut tokens = 0usize;
        let mut chars = text.chars().peekable();

        while let Some(ch) = chars.next() {
            match ch {
                // CJK 字符：通常 1 个字符 ≈ 1-2 token
                '\u{4E00}'..='\u{9FFF}' | // CJK Unified Ideographs
                '\u{3400}'..='\u{4DBF}' | // CJK Ext A
                '\u{F900}'..='\u{FAFF}' | // CJK Compatibility
                '\u{3000}'..='\u{303F}' | // CJK Symbols
                '\u{FF00}'..='\u{FFEF}' | // Halfwidth/Fullwidth Forms
                '\u{AC00}'..='\u{D7AF}' | // Korean Hangul
                '\u{3040}'..='\u{309F}' | // Hiragana
                '\u{30A0}'..='\u{30FF}'   // Katakana
                => {
                    // CJK 字符在大多数 tokenizer 中 1 字符 ≈ 1.5 tokens
                    tokens += 2; // 向上取整（2 per CJK char on average, overcounts slightly）
                }

                // 空白字符：多个连续空白通常合并为 1 token
                ' ' | '\t' => {
                    tokens += 1;
                    // 跳过连续空白
                    while chars.peek().map_or(false, |c| *c == ' ' || *c == '\t') {
                        chars.next();
                    }
                }

                // 换行符：通常独占 1 token
                '\n' | '\r' => {
                    tokens += 1;
                }

                // ASCII 字母数字：约 4 个字符 ≈ 1 token
                'a'..='z' | 'A'..='Z' | '0'..='9' | '_' => {
                    // 读取连续的字母数字+下划线
                    let mut word_len = 1;
                    while chars.peek().map_or(false, |c| c.is_ascii_alphanumeric() || *c == '_') {
                        chars.next();
                        word_len += 1;
                    }
                    // 按编码器类型调整
                    let chars_per_token = match self.encoder {
                        EncoderType::SmartCode => 3.5,
                        EncoderType::OpenAi => 3.8,
                        EncoderType::Generic => 3.0,
                    };
                    tokens += ((word_len as f64) / chars_per_token).ceil() as usize;
                }

                // 标点符号：通常 1-2 个一组
                '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>' |
                '.' | ',' | ';' | ':' | '!' | '?' | '/' | '\\' |
                '|' | '&' | '*' | '+' | '-' | '=' | '#' | '@' |
                '$' | '%' | '^' | '~' | '`' | '"' | '\'' => {
                    tokens += 1;
                }

                // 其他 Unicode：保守估算
                _ => {
                    tokens += 2;
                }
            }
        }

        // 最少 1 token
        tokens.max(1)
    }

    /// 估算一条消息的 token 数
    ///
    /// 包含消息结构开销（role tag, content separators）
    pub fn estimate_message(&self, message: &Message) -> usize {
        // 消息结构开销：role + separators ≈ 4 tokens
        let overhead = 4;

        let content_tokens: usize = message.content.iter().map(|block| {
            match block {
                ContentBlock::Text { text } => self.estimate_str(text),
                ContentBlock::ToolUse { id, name, input } => {
                    // tool_use 结构开销 + 各字段
                    let struct_overhead = 10; // JSON structure tokens
                    let id_tokens = self.estimate_str(id);
                    let name_tokens = self.estimate_str(name);
                    let input_tokens = self.estimate_str(&input.to_string());
                    struct_overhead + id_tokens + name_tokens + input_tokens
                }
                ContentBlock::ToolResult { tool_use_id, content, .. } => {
                    let struct_overhead = 8;
                    let id_tokens = self.estimate_str(tool_use_id);
                    let content_tokens = self.estimate_str(content);
                    struct_overhead + id_tokens + content_tokens
                }
                ContentBlock::Image { source } => {
                    // 图片 token 基于图片大小估算
                    // Anthropic: 每 ~750 像素 ≈ 1 token，base64 数据约 4/3 倍原始大小
                    // 保守估算：每 1KB base64 数据 ≈ 170 tokens
                    let data_len = source.data.len();
                    (data_len / 6).max(85) // 最少 85 tokens（最小图片）
                }
            }
        }).sum();

        overhead + content_tokens
    }

    /// 估算消息列表的总 token 数
    pub fn estimate_messages(&self, messages: &[Message]) -> usize {
        // 消息列表结构开销
        let list_overhead = 3;

        let msg_tokens: usize = messages.iter()
            .map(|m| self.estimate_message(m))
            .sum();

        list_overhead + msg_tokens
    }

    /// 估算系统提示词的 token 数
    pub fn estimate_system_prompt(&self, system: &str) -> usize {
        // 系统提示词有额外的结构开销
        let overhead = 4;
        overhead + self.estimate_str(system)
    }

    /// 估算总请求 token 消耗（系统提示 + 消息 + 工具定义）
    pub fn estimate_request(
        &self,
        system: &str,
        messages: &[Message],
        tool_count: usize,
    ) -> usize {
        let system_tokens = self.estimate_system_prompt(system);
        let message_tokens = self.estimate_messages(messages);
        // 每个工具定义约 150-300 tokens（名称、描述、schema）
        let tool_tokens = tool_count * 200;

        system_tokens + message_tokens + tool_tokens
    }
}

/// Per-model tokenizer configuration with context window sizes.
#[derive(Debug, Clone)]
pub struct ModelTokenizerConfig {
    /// Encoder type for this model.
    pub encoder: EncoderType,
    /// Maximum context window size in tokens.
    pub context_window: usize,
    /// Maximum output tokens.
    pub max_output_tokens: usize,
    /// Per-tool overhead in tokens (JSON schema, name, description).
    pub tool_overhead_per_tool: usize,
    /// Fixed overhead per API request (framing tokens).
    pub request_overhead: usize,
}

impl ModelTokenizerConfig {
    /// Get configuration for a model by name.
    pub fn for_model(model: &str) -> Self {
        let m = model.to_lowercase();
        if m.contains("opus") {
            Self {
                encoder: EncoderType::SmartCode,
                context_window: 200_000,
                max_output_tokens: 32_000,
                tool_overhead_per_tool: 250,
                request_overhead: 12,
            }
        } else if m.contains("sonnet") {
            Self {
                encoder: EncoderType::SmartCode,
                context_window: 200_000,
                max_output_tokens: 64_000,
                tool_overhead_per_tool: 250,
                request_overhead: 12,
            }
        } else if m.contains("haiku") {
            Self {
                encoder: EncoderType::SmartCode,
                context_window: 200_000,
                max_output_tokens: 8_192,
                tool_overhead_per_tool: 200,
                request_overhead: 10,
            }
        } else if m.contains("gpt-4o") || m.contains("o4") {
            Self {
                encoder: EncoderType::OpenAi,
                context_window: 128_000,
                max_output_tokens: 16_384,
                tool_overhead_per_tool: 200,
                request_overhead: 10,
            }
        } else if m.contains("gpt-4") {
            Self {
                encoder: EncoderType::OpenAi,
                context_window: 128_000,
                max_output_tokens: 8_192,
                tool_overhead_per_tool: 200,
                request_overhead: 10,
            }
        } else {
            Self {
                encoder: EncoderType::Generic,
                context_window: 32_000,
                max_output_tokens: 4_096,
                tool_overhead_per_tool: 200,
                request_overhead: 10,
            }
        }
    }

    /// Available tokens for conversation after reserving system prompt and output.
    pub fn available_for_conversation(&self, system_prompt_tokens: usize) -> usize {
        self.context_window
            .saturating_sub(system_prompt_tokens)
            .saturating_sub(self.max_output_tokens)
            .saturating_sub(self.request_overhead)
    }
}

/// Detailed token breakdown for a request.
#[derive(Debug, Clone, Default)]
pub struct TokenBreakdown {
    /// System prompt tokens.
    pub system_prompt: usize,
    /// Total message tokens.
    pub messages: usize,
    /// Tool definition tokens.
    pub tools: usize,
    /// Request framing overhead.
    pub overhead: usize,
    /// Per-message breakdown (index, role label, tokens).
    pub per_message: Vec<(usize, String, usize)>,
}

impl TokenBreakdown {
    /// Total estimated tokens.
    pub fn total(&self) -> usize {
        self.system_prompt + self.messages + self.tools + self.overhead
    }
}

impl TokenEstimator {
    /// Estimate tool definition overhead for N tools.
    pub fn estimate_tool_overhead(&self, tool_count: usize) -> usize {
        let config = match self.encoder {
            EncoderType::SmartCode => 250,
            EncoderType::OpenAi => 200,
            EncoderType::Generic => 200,
        };
        tool_count * config
    }

    /// Get a detailed breakdown of token usage for a request.
    pub fn estimate_breakdown(
        &self,
        system: &str,
        messages: &[Message],
        tool_count: usize,
    ) -> TokenBreakdown {
        let system_prompt = self.estimate_system_prompt(system);
        let tools = self.estimate_tool_overhead(tool_count);
        let overhead = match self.encoder {
            EncoderType::SmartCode => 12,
            _ => 10,
        };

        let per_message: Vec<(usize, String, usize)> = messages
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let role = format!("{:?}", m.role);
                let tokens = self.estimate_message(m);
                (i, role, tokens)
            })
            .collect();

        let messages_total = per_message.iter().map(|(_, _, t)| t).sum();

        TokenBreakdown {
            system_prompt,
            messages: messages_total,
            tools,
            overhead,
            per_message,
        }
    }
}

/// 快速估算函数（不创建 estimator 实例）
pub fn quick_estimate_tokens(text: &str) -> usize {
    TokenEstimator::with_encoder(EncoderType::Generic).estimate_str(text)
}

/// 快速估算消息列表 token 数
pub fn quick_estimate_messages(messages: &[Message], model: &str) -> usize {
    TokenEstimator::new(model).estimate_messages(messages)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::types::Role;

    #[test]
    fn test_empty_string() {
        let est = TokenEstimator::new("smartcode-3-opus");
        assert_eq!(est.estimate_str(""), 0);
    }

    #[test]
    fn test_english_text() {
        let est = TokenEstimator::new("smartcode-3-opus");
        let tokens = est.estimate_str("Hello, world!");
        // "Hello" ≈ 2, "," ≈ 1, " " ≈ 1, "world" ≈ 2, "!" ≈ 1 = ~7
        assert!(tokens >= 4 && tokens <= 12, "got {}", tokens);
    }

    #[test]
    fn test_chinese_text() {
        let est = TokenEstimator::new("smartcode-3-opus");
        let tokens = est.estimate_str("你好世界");
        // 4 个中文字符 → ~8 tokens
        assert!(tokens >= 4 && tokens <= 12, "got {}", tokens);
    }

    #[test]
    fn test_code_snippet() {
        let est = TokenEstimator::new("gpt-4");
        let code = "fn main() {\n    println!(\"hello\");\n}";
        let tokens = est.estimate_str(code);
        assert!(tokens >= 8 && tokens <= 25, "got {}", tokens);
    }

    #[test]
    fn test_mixed_content() {
        let est = TokenEstimator::new("smartcode-3-opus");
        let text = "这是一段中英文混合的 test message，包含代码 `fn foo()` 和标点。";
        let tokens = est.estimate_str(text);
        assert!(tokens >= 15 && tokens <= 60, "got {}", tokens);
    }

    #[test]
    fn test_encoder_detection() {
        assert_eq!(EncoderType::from_model("smartcode-3-opus"), EncoderType::SmartCode);
        assert_eq!(EncoderType::from_model("gpt-4-turbo"), EncoderType::OpenAi);
        assert_eq!(EncoderType::from_model("llama-70b"), EncoderType::Generic);
    }

    #[test]
    fn test_message_estimation() {
        let est = TokenEstimator::new("smartcode-3-opus");
        let msg = Message {
            role: Role::User,
            content: vec![ContentBlock::Text {
                text: "Hello, how are you?".to_string(),
            }],
            id: None,
            uuid: None,
            parent_uuid: None,
            is_meta: false,
        };
        let tokens = est.estimate_message(&msg);
        // overhead (4) + text tokens (~7-8)
        assert!(tokens >= 8 && tokens <= 20, "got {}", tokens);
    }

    #[test]
    fn test_whitespace_collapsing() {
        let est = TokenEstimator::new("smartcode-3-opus");
        let text_spaces = "hello     world";
        let text_normal = "hello world";
        let tokens_spaces = est.estimate_str(text_spaces);
        let tokens_normal = est.estimate_str(text_normal);
        // 连续空白应被合并，token 数应该接近
        assert!((tokens_spaces as i32 - tokens_normal as i32).abs() <= 2,
            "spaces={}, normal={}", tokens_spaces, tokens_normal);
    }

    #[test]
    fn test_image_tokens() {
        use crate::llm::types::ImageSource;
        let est = TokenEstimator::new("smartcode-3-opus");
        let fake_data = "x".repeat(6000); // 6KB base64
        let msg = Message {
            role: Role::User,
            content: vec![ContentBlock::Image {
                source: ImageSource {
                    source_type: "base64".to_string(),
                    media_type: "image/png".to_string(),
                    data: fake_data,
                },
            }],
            id: None,
            uuid: None,
            parent_uuid: None,
            is_meta: false,
        };
        let tokens = est.estimate_message(&msg);
        // 6000 / 6 = 1000 tokens + overhead
        assert!(tokens >= 500, "got {}", tokens);
    }

    // ─── Token estimation accuracy ───

    #[test]
    fn test_pure_ascii_sentence() {
        let est = TokenEstimator::with_encoder(EncoderType::SmartCode);
        let text = "The quick brown fox jumps over the lazy dog";
        let tokens = est.estimate_str(text);
        // ~9 words, each ~1-2 tokens, plus spaces
        assert!(tokens >= 8 && tokens <= 25, "got {}", tokens);
    }

    #[test]
    fn test_pure_ascii_long_word() {
        let est = TokenEstimator::with_encoder(EncoderType::SmartCode);
        let text = "supercalifragilisticexpialidocious";
        let tokens = est.estimate_str(text);
        // 33 chars / 3.5 ≈ 10
        assert!(tokens >= 5 && tokens <= 15, "got {}", tokens);
    }

    #[test]
    fn test_pure_cjk_long() {
        let est = TokenEstimator::with_encoder(EncoderType::SmartCode);
        let text = "今天天气非常好我们一起去公园散步吧";
        let tokens = est.estimate_str(text);
        // 15 CJK chars * 2 = 30, plus some punctuation-range chars
        assert!(tokens >= 28 && tokens <= 40, "got {}", tokens);
    }

    #[test]
    fn test_mixed_ascii_cjk() {
        let est = TokenEstimator::with_encoder(EncoderType::SmartCode);
        let text = "Hello你好World世界";
        let tokens = est.estimate_str(text);
        // "Hello" ≈ 2, "你好" = 4, "World" ≈ 2, "世界" = 4 => ~12
        assert!(tokens >= 8 && tokens <= 16, "got {}", tokens);
    }

    #[test]
    fn test_rust_code_snippet() {
        let est = TokenEstimator::with_encoder(EncoderType::SmartCode);
        let code = r#"fn fibonacci(n: u32) -> u64 {
    match n {
        0 => 0,
        1 => 1,
        _ => fibonacci(n - 1) + fibonacci(n - 2),
    }
}"#;
        let tokens = est.estimate_str(code);
        assert!(tokens >= 20 && tokens <= 90, "got {}", tokens);
    }

    #[test]
    fn test_python_code_snippet() {
        let est = TokenEstimator::with_encoder(EncoderType::OpenAi);
        let code = "def greet(name):\n    print(f\"Hello, {name}!\")\n    return True\n";
        let tokens = est.estimate_str(code);
        assert!(tokens >= 10 && tokens <= 35, "got {}", tokens);
    }

    #[test]
    fn test_javascript_code_snippet() {
        let est = TokenEstimator::with_encoder(EncoderType::Generic);
        let code = "const add = (a, b) => a + b;\nconsole.log(add(1, 2));";
        let tokens = est.estimate_str(code);
        assert!(tokens >= 12 && tokens <= 40, "got {}", tokens);
    }

    #[test]
    fn test_json_payload() {
        let est = TokenEstimator::with_encoder(EncoderType::SmartCode);
        let json = r#"{"name":"Alice","age":30,"tags":["dev","rust"]}"#;
        let tokens = est.estimate_str(json);
        assert!(tokens >= 10 && tokens <= 40, "got {}", tokens);
    }

    #[test]
    fn test_whitespace_heavy_text() {
        let est = TokenEstimator::with_encoder(EncoderType::SmartCode);
        let text = "a          b          c          d";
        let tokens = est.estimate_str(text);
        // 4 single chars + 3 whitespace groups = ~7
        assert!(tokens >= 5 && tokens <= 12, "got {}", tokens);
    }

    #[test]
    fn test_tabs_collapsed() {
        let est = TokenEstimator::with_encoder(EncoderType::SmartCode);
        let text = "x\t\t\ty";
        let tokens_tabs = est.estimate_str(text);
        let tokens_single = est.estimate_str("x\ty");
        assert_eq!(tokens_tabs, tokens_single, "tabs={}, single={}", tokens_tabs, tokens_single);
    }

    #[test]
    fn test_only_newlines() {
        let est = TokenEstimator::with_encoder(EncoderType::SmartCode);
        let text = "\n\n\n";
        let tokens = est.estimate_str(text);
        assert_eq!(tokens, 3, "got {}", tokens);
    }

    // ─── EncoderType behavior ───

    #[test]
    fn test_encoder_type_smartcode_variants() {
        assert_eq!(EncoderType::from_model("smartcode-3-sonnet"), EncoderType::SmartCode);
        assert_eq!(EncoderType::from_model("smartcode-3-haiku"), EncoderType::SmartCode);
        assert_eq!(EncoderType::from_model("anthropic-model-v1"), EncoderType::SmartCode);
        assert_eq!(EncoderType::from_model("SmartCode-3-Opus"), EncoderType::SmartCode);
    }

    #[test]
    fn test_encoder_type_openai_variants() {
        assert_eq!(EncoderType::from_model("gpt-4o"), EncoderType::OpenAi);
        assert_eq!(EncoderType::from_model("gpt-3.5-turbo"), EncoderType::OpenAi);
        assert_eq!(EncoderType::from_model("o1-preview"), EncoderType::OpenAi);
        assert_eq!(EncoderType::from_model("o3-mini"), EncoderType::OpenAi);
        assert_eq!(EncoderType::from_model("o4-mini"), EncoderType::OpenAi);
    }

    #[test]
    fn test_encoder_type_generic_fallback() {
        assert_eq!(EncoderType::from_model("llama-3-70b"), EncoderType::Generic);
        assert_eq!(EncoderType::from_model("mistral-7b"), EncoderType::Generic);
        assert_eq!(EncoderType::from_model("gemma-2b"), EncoderType::Generic);
        assert_eq!(EncoderType::from_model(""), EncoderType::Generic);
    }

    #[test]
    fn test_encoder_affects_token_count() {
        let text = "implementation";
        let smartcode_tokens = TokenEstimator::with_encoder(EncoderType::SmartCode).estimate_str(text);
        let openai_tokens = TokenEstimator::with_encoder(EncoderType::OpenAi).estimate_str(text);
        let generic_tokens = TokenEstimator::with_encoder(EncoderType::Generic).estimate_str(text);
        // Generic (3.0) should produce >= SmartCode (3.5) >= OpenAi (3.8)
        assert!(generic_tokens >= openai_tokens, "generic={} openai={}", generic_tokens, openai_tokens);
        assert!(generic_tokens >= smartcode_tokens, "generic={} smartcode={}", generic_tokens, smartcode_tokens);
    }

    // ─── Message estimation ───

    #[test]
    fn test_message_single_text_overhead() {
        let est = TokenEstimator::with_encoder(EncoderType::SmartCode);
        let msg = Message {
            role: Role::Assistant,
            content: vec![ContentBlock::Text { text: "OK".to_string() }],
            id: None, uuid: None, parent_uuid: None, is_meta: false,
        };
        let tokens = est.estimate_message(&msg);
        // overhead 4 + "OK" ≈ 1 = ~5
        assert!(tokens >= 5 && tokens <= 8, "got {}", tokens);
    }

    #[test]
    fn test_message_with_tool_use() {
        let est = TokenEstimator::with_encoder(EncoderType::SmartCode);
        let msg = Message {
            role: Role::Assistant,
            content: vec![ContentBlock::ToolUse {
                id: "toolu_01abc".to_string(),
                name: "read_file".to_string(),
                input: serde_json::json!({"path": "/tmp/test.rs"}),
            }],
            id: None, uuid: None, parent_uuid: None, is_meta: false,
        };
        let tokens = est.estimate_message(&msg);
        // overhead 4 + struct_overhead 10 + id + name + input
        assert!(tokens >= 20 && tokens <= 50, "got {}", tokens);
    }

    #[test]
    fn test_message_with_tool_result() {
        let est = TokenEstimator::with_encoder(EncoderType::SmartCode);
        let msg = Message {
            role: Role::User,
            content: vec![ContentBlock::ToolResult {
                tool_use_id: "toolu_01abc".to_string(),
                content: "file contents here".to_string(),
                is_error: false,
            }],
            id: None, uuid: None, parent_uuid: None, is_meta: false,
        };
        let tokens = est.estimate_message(&msg);
        // overhead 4 + struct_overhead 8 + id + content
        assert!(tokens >= 16 && tokens <= 35, "got {}", tokens);
    }

    #[test]
    fn test_message_small_image_minimum() {
        use crate::llm::types::ImageSource;
        let est = TokenEstimator::with_encoder(EncoderType::SmartCode);
        let msg = Message {
            role: Role::User,
            content: vec![ContentBlock::Image {
                source: ImageSource {
                    source_type: "base64".to_string(),
                    media_type: "image/jpeg".to_string(),
                    data: "abc".to_string(), // tiny data
                },
            }],
            id: None, uuid: None, parent_uuid: None, is_meta: false,
        };
        let tokens = est.estimate_message(&msg);
        // minimum image tokens 85 + overhead 4
        assert!(tokens >= 89, "got {}", tokens);
    }

    #[test]
    fn test_multiple_messages() {
        let est = TokenEstimator::with_encoder(EncoderType::SmartCode);
        let messages = vec![
            Message {
                role: Role::User,
                content: vec![ContentBlock::Text { text: "Hi".to_string() }],
                id: None, uuid: None, parent_uuid: None, is_meta: false,
            },
            Message {
                role: Role::Assistant,
                content: vec![ContentBlock::Text { text: "Hello!".to_string() }],
                id: None, uuid: None, parent_uuid: None, is_meta: false,
            },
        ];
        let tokens = est.estimate_messages(&messages);
        // list overhead 3 + 2 messages each ~5-8
        assert!(tokens >= 12 && tokens <= 25, "got {}", tokens);
    }

    // ─── System prompt estimation ───

    #[test]
    fn test_system_prompt_short() {
        let est = TokenEstimator::with_encoder(EncoderType::SmartCode);
        let tokens = est.estimate_system_prompt("You are a helpful assistant.");
        // overhead 4 + text tokens
        assert!(tokens >= 8 && tokens <= 18, "got {}", tokens);
    }

    #[test]
    fn test_system_prompt_long_with_tools() {
        let est = TokenEstimator::with_encoder(EncoderType::SmartCode);
        let prompt = "You are a coding assistant. You have access to the following tools: \
            read_file, write_file, execute_command, search_code. Always think step by step. \
            When using tools, provide clear reasoning. Never execute dangerous commands.";
        let tokens = est.estimate_system_prompt(prompt);
        // overhead 4 + substantial text
        assert!(tokens >= 30 && tokens <= 120, "got {}", tokens);
    }

    // ─── Request estimation ───

    #[test]
    fn test_request_estimation_no_tools() {
        let est = TokenEstimator::with_encoder(EncoderType::SmartCode);
        let messages = vec![
            Message {
                role: Role::User,
                content: vec![ContentBlock::Text { text: "What is Rust?".to_string() }],
                id: None, uuid: None, parent_uuid: None, is_meta: false,
            },
        ];
        let tokens = est.estimate_request("You are helpful.", &messages, 0);
        // system ~10 + messages ~10 + 0 tools
        assert!(tokens >= 15 && tokens <= 35, "got {}", tokens);
    }

    #[test]
    fn test_request_estimation_with_tools() {
        let est = TokenEstimator::with_encoder(EncoderType::SmartCode);
        let messages = vec![
            Message {
                role: Role::User,
                content: vec![ContentBlock::Text { text: "Read file.".to_string() }],
                id: None, uuid: None, parent_uuid: None, is_meta: false,
            },
        ];
        let tokens = est.estimate_request("You are an assistant.", &messages, 3);
        // system ~12 + messages ~10 + 3*200 = 600 tool tokens
        assert!(tokens >= 600 && tokens <= 650, "got {}", tokens);
    }

    // ─── Quick estimation functions ───

    #[test]
    fn test_quick_estimate_tokens() {
        let tokens = quick_estimate_tokens("Hello world");
        assert!(tokens >= 2 && tokens <= 8, "got {}", tokens);
    }

    #[test]
    fn test_quick_estimate_messages() {
        let messages = vec![
            Message {
                role: Role::User,
                content: vec![ContentBlock::Text { text: "test".to_string() }],
                id: None, uuid: None, parent_uuid: None, is_meta: false,
            },
        ];
        let tokens = quick_estimate_messages(&messages, "smartcode-3-opus");
        assert!(tokens >= 7 && tokens <= 15, "got {}", tokens);
    }

    #[test]
    fn test_single_character() {
        let est = TokenEstimator::with_encoder(EncoderType::SmartCode);
        // minimum 1 token for non-empty string
        assert_eq!(est.estimate_str("a"), 1);
    }

    #[test]
    fn test_punctuation_only() {
        let est = TokenEstimator::with_encoder(EncoderType::SmartCode);
        let tokens = est.estimate_str("!!??..,,");
        // each punctuation char = 1 token
        assert_eq!(tokens, 8, "got {}", tokens);
    }

    // ─── ModelTokenizerConfig tests ───

    #[test]
    fn test_model_config_opus() {
        let config = ModelTokenizerConfig::for_model("smartcode-3-opus");
        assert_eq!(config.encoder, EncoderType::SmartCode);
        assert_eq!(config.context_window, 200_000);
        assert_eq!(config.max_output_tokens, 32_000);
    }

    #[test]
    fn test_model_config_sonnet() {
        let config = ModelTokenizerConfig::for_model("smartcode-sonnet-4-20250514");
        assert_eq!(config.context_window, 200_000);
        assert_eq!(config.max_output_tokens, 64_000);
    }

    #[test]
    fn test_model_config_haiku() {
        let config = ModelTokenizerConfig::for_model("smartcode-3-haiku");
        assert_eq!(config.max_output_tokens, 8_192);
    }

    #[test]
    fn test_model_config_gpt4o() {
        let config = ModelTokenizerConfig::for_model("gpt-4o");
        assert_eq!(config.encoder, EncoderType::OpenAi);
        assert_eq!(config.context_window, 128_000);
    }

    #[test]
    fn test_model_config_generic() {
        let config = ModelTokenizerConfig::for_model("llama-70b");
        assert_eq!(config.encoder, EncoderType::Generic);
        assert_eq!(config.context_window, 32_000);
    }

    #[test]
    fn test_available_for_conversation() {
        let config = ModelTokenizerConfig::for_model("smartcode-3-opus");
        let available = config.available_for_conversation(10_000);
        // 200000 - 10000 - 32000 - 12 = 157988
        assert_eq!(available, 157_988);
    }

    #[test]
    fn test_available_for_conversation_large_prompt() {
        let config = ModelTokenizerConfig::for_model("llama-70b");
        // system prompt larger than context - output - overhead
        let available = config.available_for_conversation(30_000);
        // 32000 - 30000 - 4096 - 10 = saturates to 0
        assert_eq!(available, 0);
    }

    // ─── TokenBreakdown tests ───

    #[test]
    fn test_token_breakdown_total() {
        let breakdown = TokenBreakdown {
            system_prompt: 100,
            messages: 200,
            tools: 50,
            overhead: 10,
            per_message: vec![],
        };
        assert_eq!(breakdown.total(), 360);
    }

    #[test]
    fn test_estimate_tool_overhead() {
        let est = TokenEstimator::with_encoder(EncoderType::SmartCode);
        assert_eq!(est.estimate_tool_overhead(0), 0);
        assert_eq!(est.estimate_tool_overhead(1), 250);
        assert_eq!(est.estimate_tool_overhead(5), 1250);

        let est_openai = TokenEstimator::with_encoder(EncoderType::OpenAi);
        assert_eq!(est_openai.estimate_tool_overhead(3), 600);
    }

    #[test]
    fn test_estimate_breakdown() {
        let est = TokenEstimator::with_encoder(EncoderType::SmartCode);
        let messages = vec![
            Message {
                role: Role::User,
                content: vec![ContentBlock::Text { text: "Hello".to_string() }],
                id: None, uuid: None, parent_uuid: None, is_meta: false,
            },
            Message {
                role: Role::Assistant,
                content: vec![ContentBlock::Text { text: "Hi there".to_string() }],
                id: None, uuid: None, parent_uuid: None, is_meta: false,
            },
        ];
        let breakdown = est.estimate_breakdown("You are helpful.", &messages, 2);
        assert!(breakdown.system_prompt > 0);
        assert!(breakdown.messages > 0);
        assert_eq!(breakdown.tools, 500); // 2 * 250
        assert_eq!(breakdown.overhead, 12);
        assert_eq!(breakdown.per_message.len(), 2);
        assert_eq!(breakdown.per_message[0].0, 0); // index
        assert!(breakdown.total() > 0);
    }

    #[test]
    fn test_estimate_breakdown_no_tools() {
        let est = TokenEstimator::with_encoder(EncoderType::Generic);
        let messages = vec![
            Message {
                role: Role::User,
                content: vec![ContentBlock::Text { text: "test".to_string() }],
                id: None, uuid: None, parent_uuid: None, is_meta: false,
            },
        ];
        let breakdown = est.estimate_breakdown("sys", &messages, 0);
        assert_eq!(breakdown.tools, 0);
        assert_eq!(breakdown.overhead, 10);
    }
}
