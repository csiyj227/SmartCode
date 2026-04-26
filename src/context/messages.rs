use crate::llm::types::{ContentBlock, Message};

/// 消息预处理管线
///
/// 在发送给 LLM 之前对消息列表进行预处理：
/// 1. 工具结果截断（超长输出压缩，代码块感知）
/// 2. 图片 token 估算与缩减
/// 3. 重复工具结果折叠
/// 4. 去重（连续相同消息合并）
/// 5. Token 感知截断（整体 token 预算控制）
pub struct MessagePipeline;

/// 工具结果最大字符数（超过此长度会被截断）
const MAX_TOOL_RESULT_CHARS: usize = 10_000;

/// 重复工具结果相似度阈值（超过此比例视为重复）
const DEDUP_SIMILARITY_THRESHOLD: f64 = 0.9;

/// 重复结果窗口大小（向前看多少条消息）
const DEDUP_WINDOW: usize = 10;

impl MessagePipeline {
    /// 运行完整的预处理管线
    pub fn process(messages: &[Message], _max_tokens: usize) -> Vec<Message> {
        let mut result = messages.to_vec();

        // Step 1: 工具结果截断（代码块感知）
        Self::truncate_tool_results(&mut result);

        // Step 2: 重复工具结果折叠
        Self::fold_duplicate_tool_results(&mut result);

        // Step 3: 去重
        Self::dedup_messages(&mut result);

        result
    }

    /// 截断过长的工具执行结果（代码块感知）
    ///
    /// 截断时避免在代码块（``` 标记）中间切断，
    /// 确保截断后的文本在语法上是完整的。
    fn truncate_tool_results(messages: &mut [Message]) {
        for msg in messages.iter_mut() {
            let mut new_content = Vec::new();
            for block in &msg.content {
                match block {
                    ContentBlock::ToolResult {
                        tool_use_id,
                        content,
                        is_error,
                    } => {
                        if content.len() > MAX_TOOL_RESULT_CHARS {
                            let truncated = Self::smart_truncate(content, MAX_TOOL_RESULT_CHARS);
                            new_content.push(ContentBlock::ToolResult {
                                tool_use_id: tool_use_id.clone(),
                                content: truncated,
                                is_error: *is_error,
                            });
                        } else {
                            new_content.push(block.clone());
                        }
                    }
                    _ => {
                        new_content.push(block.clone());
                    }
                }
            }
            msg.content = new_content;
        }
    }

    /// 智能截断：保留前部+后部，避免在代码块中间截断
    ///
    /// 策略：
    /// 1. 按行分割
    /// 2. 保留前 N 行和后 M 行
    /// 3. 如果截断点落在代码块内，向前/后调整到代码块边界
    /// 4. 确保截断后没有未闭合的代码块标记
    fn smart_truncate(content: &str, max_chars: usize) -> String {
        let lines: Vec<&str> = content.lines().collect();
        let total_lines = lines.len();

        // 如果行数不多，用字符级截断
        if total_lines <= 20 {
            return Self::char_truncate(content, max_chars);
        }

        // 目标：前 60% + 后 40% 的字符预算
        let head_budget = (max_chars * 6) / 10;
        let tail_budget = max_chars - head_budget;

        // 找到 head 截断行
        let mut head_chars = 0;
        let mut head_end = 0;
        for (i, line) in lines.iter().enumerate() {
            head_chars += line.len() + 1; // +1 for newline
            if head_chars > head_budget {
                head_end = i;
                break;
            }
            head_end = i + 1;
        }

        // 找到 tail 开始行
        let mut tail_chars = 0;
        let mut tail_start = total_lines;
        for i in (0..total_lines).rev() {
            tail_chars += lines[i].len() + 1;
            if tail_chars > tail_budget {
                tail_start = i + 1;
                break;
            }
            tail_start = i;
        }

        // 确保不重叠
        if head_end >= tail_start {
            return Self::char_truncate(content, max_chars);
        }

        // 调整截断点以避免在代码块中间切断
        let head_end = Self::adjust_code_block_boundary(&lines, head_end, true);
        let tail_start = Self::adjust_code_block_boundary(&lines, tail_start, false);

        if head_end >= tail_start {
            return Self::char_truncate(content, max_chars);
        }

        let head: String = lines[..head_end].join("\n");
        let tail: String = lines[tail_start..].join("\n");
        let omitted = tail_start - head_end;

        // 确保没有未闭合的代码块
        let head = Self::close_unclosed_code_blocks(&head);

        format!(
            "{}\n\n... [已省略 {} 行，共 {} 行 / {} 字符] ...\n\n{}",
            head, omitted, total_lines, content.len(), tail
        )
    }

    /// 简单字符级截断（保留前半+后半）
    fn char_truncate(content: &str, max_chars: usize) -> String {
        let half = max_chars / 2;
        // 在 char boundary 上截断
        let head_end = content
            .char_indices()
            .take_while(|(i, _)| *i < half)
            .last()
            .map(|(i, c)| i + c.len_utf8())
            .unwrap_or(half.min(content.len()));

        let tail_start = content
            .char_indices()
            .rev()
            .take_while(|(i, _)| content.len() - *i < half)
            .last()
            .map(|(i, _)| i)
            .unwrap_or(content.len().saturating_sub(half));

        if head_end >= tail_start {
            return content[..max_chars.min(content.len())].to_string();
        }

        format!(
            "{}\n\n... [已截断 {} 字符，共 {} 字符] ...\n\n{}",
            &content[..head_end],
            tail_start - head_end,
            content.len(),
            &content[tail_start..]
        )
    }

    /// 调整截断位置以避免在代码块中间切断
    ///
    /// `is_head` 为 true 时向前调整（缩短 head），否则向后调整（缩短 tail）。
    fn adjust_code_block_boundary(lines: &[&str], pos: usize, is_head: bool) -> usize {
        // 统计 pos 之前的代码块标记数量
        let fence_count = lines[..pos].iter()
            .filter(|l| l.trim_start().starts_with("```"))
            .count();

        // 奇数个 ``` 表示当前在代码块内
        if fence_count % 2 == 1 {
            if is_head {
                // 向前找到最近的 ``` 开始标记（在它之前截断）
                for i in (0..pos).rev() {
                    if lines[i].trim_start().starts_with("```") {
                        return i; // 在代码块开始之前截断
                    }
                }
            } else {
                // 向后找到最近的 ``` 结束标记（在它之后开始）
                for i in pos..lines.len() {
                    if lines[i].trim_start().starts_with("```") {
                        return i + 1; // 在代码块结束之后开始
                    }
                }
            }
        }

        pos
    }

    /// 闭合未闭合的代码块标记
    fn close_unclosed_code_blocks(text: &str) -> String {
        let fence_count = text.lines()
            .filter(|l| l.trim_start().starts_with("```"))
            .count();

        if fence_count % 2 == 1 {
            // 有一个未闭合的代码块
            format!("{}\n```", text)
        } else {
            text.to_string()
        }
    }

    /// 折叠重复的工具结果
    ///
    /// 检测在窗口内的相似工具结果，替换为引用标记以节省 token。
    fn fold_duplicate_tool_results(messages: &mut Vec<Message>) {
        // 收集所有工具结果的指纹
        let mut seen_results: Vec<(usize, usize, String)> = Vec::new(); // (msg_idx, block_idx, content)

        for (msg_idx, msg) in messages.iter().enumerate() {
            for (block_idx, block) in msg.content.iter().enumerate() {
                if let ContentBlock::ToolResult { content, is_error, .. } = block {
                    if !is_error && content.len() > 200 {
                        seen_results.push((msg_idx, block_idx, content.clone()));
                    }
                }
            }
        }

        // 对于每个结果，检查前面是否有高度相似的
        let mut replacements: Vec<(usize, usize, String)> = Vec::new();

        for i in 1..seen_results.len() {
            let (msg_i, block_i, ref content_i) = seen_results[i];
            let window_start = i.saturating_sub(DEDUP_WINDOW);

            for j in window_start..i {
                let (_, _, ref content_j) = seen_results[j];
                if Self::similarity(content_i, content_j) > DEDUP_SIMILARITY_THRESHOLD {
                    replacements.push((
                        msg_i,
                        block_i,
                        format!("[与前面的工具结果相似，已折叠（原始 {} 字符）]", content_i.len()),
                    ));
                    break;
                }
            }
        }

        // 应用替换
        for (msg_idx, block_idx, replacement) in replacements {
            if let Some(msg) = messages.get_mut(msg_idx) {
                if let Some(ContentBlock::ToolResult { content, .. }) = msg.content.get_mut(block_idx) {
                    *content = replacement;
                }
            }
        }
    }

    /// 计算两个字符串的相似度（基于前 N 个字符的 Jaccard 相似度）
    fn similarity(a: &str, b: &str) -> f64 {
        // 快速预检：长度差异过大直接判不同
        let len_ratio = a.len().min(b.len()) as f64 / a.len().max(b.len()) as f64;
        if len_ratio < 0.8 {
            return len_ratio;
        }

        // 取前 500 字节比较（节省计算量），确保不在 UTF-8 多字节字符中间截断
        let sample_a: &str = if a.len() > 500 {
            let mut end = 500;
            while end > 0 && !a.is_char_boundary(end) {
                end -= 1;
            }
            &a[..end]
        } else {
            a
        };
        let sample_b: &str = if b.len() > 500 {
            let mut end = 500;
            while end > 0 && !b.is_char_boundary(end) {
                end -= 1;
            }
            &b[..end]
        } else {
            b
        };

        // 按行比较
        let lines_a: std::collections::HashSet<&str> = sample_a.lines().collect();
        let lines_b: std::collections::HashSet<&str> = sample_b.lines().collect();

        if lines_a.is_empty() && lines_b.is_empty() {
            return 1.0;
        }

        let intersection = lines_a.intersection(&lines_b).count() as f64;
        let union = lines_a.union(&lines_b).count() as f64;

        if union == 0.0 { 1.0 } else { intersection / union }
    }

    /// 去除连续的相同消息
    fn dedup_messages(messages: &mut Vec<Message>) {
        if messages.len() < 2 {
            return;
        }

        let mut i = 1;
        while i < messages.len() {
            let same_role = messages[i].role as u8 == messages[i - 1].role as u8;
            if same_role {
                let prev_text = Self::extract_text(&messages[i - 1]);
                let curr_text = Self::extract_text(&messages[i]);
                if !prev_text.is_empty() && prev_text == curr_text {
                    messages.remove(i);
                    continue;
                }
            }
            i += 1;
        }
    }

    /// 提取消息的纯文本内容（用于去重比较）
    fn extract_text(msg: &Message) -> String {
        msg.content
            .iter()
            .filter_map(|b| match b {
                ContentBlock::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("")
    }

    /// Token 感知截断：当总 token 超过预算时，从最旧的非系统消息开始截断
    ///
    /// 保留最近 `keep_recent` 条消息不被截断。
    pub fn token_aware_truncate(
        messages: &[Message],
        max_tokens: usize,
        keep_recent: usize,
    ) -> Vec<Message> {
        if max_tokens == 0 {
            return messages.to_vec();
        }

        let total_tokens = Self::estimate_messages_tokens(messages);
        if total_tokens <= max_tokens {
            return messages.to_vec();
        }

        let mut result = messages.to_vec();
        let excess = total_tokens - max_tokens;
        let mut removed_tokens = 0usize;

        // 从前到后移除消息（保留最近 keep_recent 条）
        let removable = if result.len() > keep_recent {
            result.len() - keep_recent
        } else {
            0
        };

        let mut i = 0;
        while i < removable && removed_tokens < excess {
            // 跳过 is_meta 消息（系统注入的）
            if result[i].is_meta {
                i += 1;
                continue;
            }

            let msg_tokens = Self::estimate_message_tokens(&result[i]);
            removed_tokens += msg_tokens;
            result.remove(i);
            // removable 变化了但 i 不需要自增因为 remove 后索引前移
        }

        // 如果仍然超标，对剩余消息的工具结果进行更激进的截断
        if removed_tokens < excess {
            let remaining_excess = excess - removed_tokens;
            Self::aggressive_truncate_tool_results(&mut result, remaining_excess);
        }

        result
    }

    /// 估算消息列表的总 token 数
    pub fn estimate_messages_tokens(messages: &[Message]) -> usize {
        messages.iter().map(|m| Self::estimate_message_tokens(m)).sum()
    }

    /// 估算单条消息的 token 数
    pub fn estimate_message_tokens(msg: &Message) -> usize {
        let mut tokens = 4; // 消息开销（role + formatting）

        for block in &msg.content {
            tokens += match block {
                ContentBlock::Text { text } => Self::estimate_text_tokens(text),
                ContentBlock::ToolUse { name, input, .. } => {
                    Self::estimate_text_tokens(name)
                        + Self::estimate_text_tokens(&input.to_string())
                        + 10
                }
                ContentBlock::ToolResult { content, .. } => {
                    Self::estimate_text_tokens(content) + 5
                }
                ContentBlock::Image { .. } => Self::estimate_image_tokens(),
            };
        }

        tokens
    }

    /// 估算文本 token 数（启发式：英文 ~4 字符/token，CJK ~1.5 字符/token）
    fn estimate_text_tokens(text: &str) -> usize {
        if text.is_empty() {
            return 0;
        }

        let mut cjk_chars = 0usize;
        let mut other_chars = 0usize;

        for ch in text.chars() {
            if ch >= '\u{4E00}' && ch <= '\u{9FFF}'
                || ch >= '\u{3400}' && ch <= '\u{4DBF}'
                || ch >= '\u{F900}' && ch <= '\u{FAFF}'
            {
                cjk_chars += 1;
            } else {
                other_chars += 1;
            }
        }

        let cjk_tokens = (cjk_chars as f64 / 1.5).ceil() as usize;
        let other_tokens = (other_chars as f64 / 4.0).ceil() as usize;

        cjk_tokens + other_tokens + 1 // +1 for safety
    }

    /// 估算图片的 token 消耗
    ///
    /// Anthropic 的图片 token 计算基于分辨率:
    /// - 每个 tile (768x768) 消耗约 ~800 tokens
    /// - 典型截图约 1500-3000 tokens
    fn estimate_image_tokens() -> usize {
        // 默认估算：典型图片约 2000 tokens
        2000
    }

    /// 激进截断工具结果以释放更多 token
    fn aggressive_truncate_tool_results(messages: &mut [Message], target_reduction: usize) {
        let aggressive_max = MAX_TOOL_RESULT_CHARS / 3; // 缩小到原来的 1/3
        let mut reduced = 0usize;

        for msg in messages.iter_mut() {
            if reduced >= target_reduction {
                break;
            }
            for block in msg.content.iter_mut() {
                if let ContentBlock::ToolResult { content, .. } = block {
                    if content.len() > aggressive_max {
                        let old_tokens = Self::estimate_text_tokens(content);
                        *content = Self::smart_truncate(content, aggressive_max);
                        let new_tokens = Self::estimate_text_tokens(content);
                        if old_tokens > new_tokens {
                            reduced += old_tokens - new_tokens;
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::types::Role;

    #[test]
    fn test_smart_truncate_preserves_code_blocks() {
        // 构建一个包含代码块的长内容
        let mut content = String::new();
        for i in 0..50 {
            content.push_str(&format!("行 {}\n", i));
        }
        content.push_str("```rust\nfn main() {\n    println!(\"hello\");\n}\n```\n");
        for i in 50..200 {
            content.push_str(&format!("行 {}\n", i));
        }

        let truncated = MessagePipeline::smart_truncate(&content, 500);

        // 确保没有未闭合的代码块
        let fence_count = truncated.lines()
            .filter(|l| l.trim_start().starts_with("```"))
            .count();
        assert!(fence_count % 2 == 0, "代码块未闭合: fence_count={}", fence_count);
    }

    #[test]
    fn test_char_truncate() {
        let content = "a".repeat(20_000);
        let truncated = MessagePipeline::char_truncate(&content, 10_000);
        // 截断后应包含省略标记
        assert!(truncated.contains("已截断"));
        assert!(truncated.len() < 15_000); // 带标记后不应过长
    }

    #[test]
    fn test_close_unclosed_code_blocks() {
        let text = "hello\n```rust\ncode here";
        let closed = MessagePipeline::close_unclosed_code_blocks(text);
        assert!(closed.ends_with("```"), "应以 ``` 结尾");

        let text2 = "hello\n```rust\ncode\n```";
        let closed2 = MessagePipeline::close_unclosed_code_blocks(text2);
        // 已闭合（2个```），不应再追加
        assert_eq!(closed2, text2, "已闭合不应追加");
    }

    #[test]
    fn test_similarity() {
        assert!(MessagePipeline::similarity("hello world", "hello world") > 0.99);
        assert!(MessagePipeline::similarity("hello", "completely different text") < 0.5);

        // 相同前缀的长文本
        let a = "line1\nline2\nline3\nline4\nline5";
        let b = "line1\nline2\nline3\nline4\nline6";
        let sim = MessagePipeline::similarity(a, b);
        assert!(sim > 0.5, "相似度应较高: got {}", sim);
    }

    #[test]
    fn test_dedup_messages() {
        let messages = vec![
            Message {
                role: Role::User,
                content: vec![ContentBlock::Text { text: "hello".to_string() }],
                id: None, uuid: None, parent_uuid: None, is_meta: false,
            },
            Message {
                role: Role::User,
                content: vec![ContentBlock::Text { text: "hello".to_string() }],
                id: None, uuid: None, parent_uuid: None, is_meta: false,
            },
            Message {
                role: Role::Assistant,
                content: vec![ContentBlock::Text { text: "hi".to_string() }],
                id: None, uuid: None, parent_uuid: None, is_meta: false,
            },
        ];

        let result = MessagePipeline::process(&messages, 100_000);
        assert_eq!(result.len(), 2, "重复消息应被去除");
    }

    #[test]
    fn test_estimate_text_tokens_english() {
        // ~4 chars per token for English
        let tokens = MessagePipeline::estimate_text_tokens("hello world test string");
        assert!(tokens > 3 && tokens < 15, "got {}", tokens);
    }

    #[test]
    fn test_estimate_text_tokens_cjk() {
        // ~1.5 chars per token for CJK
        let tokens = MessagePipeline::estimate_text_tokens("你好世界测试");
        assert!(tokens > 2 && tokens < 10, "got {}", tokens);
    }

    #[test]
    fn test_estimate_image_tokens() {
        let tokens = MessagePipeline::estimate_image_tokens();
        assert_eq!(tokens, 2000);
    }

    #[test]
    fn test_token_aware_truncate_within_budget() {
        let messages = vec![
            Message {
                role: Role::User,
                content: vec![ContentBlock::Text { text: "hello".to_string() }],
                id: None, uuid: None, parent_uuid: None, is_meta: false,
            },
        ];

        let result = MessagePipeline::token_aware_truncate(&messages, 100_000, 5);
        assert_eq!(result.len(), 1);
    }

    #[test]
    fn test_token_aware_truncate_over_budget() {
        let mut messages = Vec::new();
        for i in 0..20 {
            messages.push(Message {
                role: if i % 2 == 0 { Role::User } else { Role::Assistant },
                content: vec![ContentBlock::Text { text: "x".repeat(1000) }],
                id: None, uuid: None, parent_uuid: None, is_meta: false,
            });
        }

        // 设置较小的预算，应该截断一些旧消息
        // 每条消息约 1000/4 + 5 ≈ 255 tokens，20条 ≈ 5100 tokens
        // 预算设为 2000，应该移除约 12 条
        let result = MessagePipeline::token_aware_truncate(&messages, 2000, 3);
        assert!(result.len() < messages.len(), "应该截断一些消息");
        assert!(result.len() >= 3, "至少保留 keep_recent 条");
    }

    #[test]
    fn test_estimate_message_tokens() {
        let msg = Message {
            role: Role::User,
            content: vec![ContentBlock::Text { text: "hello world".to_string() }],
            id: None, uuid: None, parent_uuid: None, is_meta: false,
        };
        let tokens = MessagePipeline::estimate_message_tokens(&msg);
        assert!(tokens > 0);
    }

    #[test]
    fn test_tool_result_truncation() {
        let long_content = "x".repeat(20_000);
        let messages = vec![Message {
            role: Role::User,
            content: vec![ContentBlock::ToolResult {
                tool_use_id: "test".to_string(),
                content: long_content,
                is_error: false,
            }],
            id: None, uuid: None, parent_uuid: None, is_meta: false,
        }];

        let result = MessagePipeline::process(&messages, 100_000);
        if let ContentBlock::ToolResult { content, .. } = &result[0].content[0] {
            assert!(content.len() < 15_000, "截断后不应过长: {}", content.len());
            assert!(content.contains("已省略") || content.contains("已截断"),
                "应包含截断标记");
        } else {
            panic!("期望 ToolResult");
        }
    }

    // ============================================================
    // smart_truncate tests
    // ============================================================

    #[test]
    fn test_smart_truncate_empty_string() {
        let result = MessagePipeline::smart_truncate("", 100);
        assert_eq!(result, "");
    }

    #[test]
    fn test_smart_truncate_shorter_than_limit() {
        let content = "short text";
        let result = MessagePipeline::smart_truncate(content, 1000);
        // Content fits within limit, should be returned via char_truncate path
        // (fewer than 20 lines), and char_truncate won't truncate if it fits
        assert!(result.contains("short text"));
    }

    #[test]
    fn test_smart_truncate_exactly_at_limit() {
        let content = "abcde";
        let result = MessagePipeline::smart_truncate(content, 5);
        // 5 chars, limit 5, fewer than 20 lines => char_truncate with half=2
        // head_end >= tail_start case returns content[..max_chars] = "abcde"
        // OR truncation with marker. Either way, verify it does not panic
        // and produces reasonable output.
        assert!(result.len() <= content.len() + 100, "Result should be bounded: got len {}", result.len());
        assert!(result.contains("ab"), "Should contain beginning: got '{}'", result);
    }

    #[test]
    fn test_smart_truncate_few_lines_triggers_char_truncate() {
        // Fewer than 20 lines but content exceeds max_chars
        let content = "x".repeat(500);
        let result = MessagePipeline::smart_truncate(&content, 100);
        assert!(result.contains("已截断"), "Should use char_truncate for few lines");
        assert!(result.len() < 500);
    }

    #[test]
    fn test_smart_truncate_many_lines() {
        let mut content = String::new();
        for i in 0..100 {
            content.push_str(&format!("line number {}\n", i));
        }
        let result = MessagePipeline::smart_truncate(&content, 500);
        assert!(result.contains("已省略"), "Should contain omission marker for many-line truncation");
    }

    #[test]
    fn test_smart_truncate_unicode_cjk() {
        // CJK characters: each is 3 bytes in UTF-8
        let content = "你好世界".repeat(100);
        let result = MessagePipeline::smart_truncate(&content, 50);
        // Should not panic on multi-byte char boundaries
        assert!(result.len() > 0);
    }

    #[test]
    fn test_smart_truncate_mixed_unicode_content() {
        let mut content = String::new();
        for i in 0..50 {
            content.push_str(&format!("行 {} 你好世界 hello\n", i));
        }
        let result = MessagePipeline::smart_truncate(&content, 200);
        // Should handle mixed CJK and ASCII without panicking
        assert!(result.len() > 0);
    }

    // ============================================================
    // char_truncate tests
    // ============================================================

    #[test]
    fn test_char_truncate_empty() {
        let result = MessagePipeline::char_truncate("", 100);
        assert_eq!(result, "");
    }

    #[test]
    fn test_char_truncate_within_limit() {
        let content = "hello";
        let result = MessagePipeline::char_truncate(content, 100);
        // head_end >= tail_start case: returns content as-is (sliced to max_chars)
        assert!(result.contains("hello"));
    }

    // ============================================================
    // adjust_code_block_boundary tests
    // ============================================================

    #[test]
    fn test_adjust_code_block_boundary_no_code_blocks() {
        let lines = vec!["line 1", "line 2", "line 3", "line 4"];
        let result = MessagePipeline::adjust_code_block_boundary(&lines, 2, true);
        assert_eq!(result, 2, "Without code blocks, position should not change");
    }

    #[test]
    fn test_adjust_code_block_boundary_outside_code_block() {
        let lines = vec!["before", "```rust", "code", "```", "after", "more"];
        // Position 5 is after the closed code block (even fence count = 2)
        let result = MessagePipeline::adjust_code_block_boundary(&lines, 5, true);
        assert_eq!(result, 5, "Outside code block, position should not change");
    }

    #[test]
    fn test_adjust_code_block_boundary_inside_code_block_head() {
        let lines = vec!["before", "```rust", "code line 1", "code line 2", "```", "after"];
        // Position 3 is inside the code block (fence count before pos=3 is 1, odd)
        let result = MessagePipeline::adjust_code_block_boundary(&lines, 3, true);
        // Should move back to before the opening fence (index 1)
        assert_eq!(result, 1, "Should adjust head to before code block start");
    }

    #[test]
    fn test_adjust_code_block_boundary_inside_code_block_tail() {
        let lines = vec!["before", "```rust", "code line 1", "code line 2", "```", "after"];
        // Position 3 is inside the code block
        let result = MessagePipeline::adjust_code_block_boundary(&lines, 3, false);
        // Should move forward to after the closing fence (index 4 + 1 = 5)
        assert_eq!(result, 5, "Should adjust tail to after code block end");
    }

    #[test]
    fn test_adjust_code_block_boundary_multiple_blocks() {
        let lines = vec![
            "text",          // 0
            "```",           // 1 - open block 1
            "code1",         // 2
            "```",           // 3 - close block 1
            "between",       // 4
            "```python",     // 5 - open block 2
            "code2",         // 6
            "```",           // 7 - close block 2
            "end",           // 8
        ];
        // Position 6 is inside block 2 (fence count = 3, odd)
        let result = MessagePipeline::adjust_code_block_boundary(&lines, 6, true);
        assert_eq!(result, 5, "Should adjust to before the opening of block 2");
    }

    #[test]
    fn test_adjust_code_block_boundary_nested_blocks() {
        // Nested fences: the algorithm counts all fences, so nested ``` are just counted
        let lines = vec![
            "text",           // 0
            "```markdown",    // 1 - fence 1
            "some md",        // 2
            "```rust",        // 3 - fence 2 (treated as closing by count)
            "nested code",    // 4
            "```",            // 5 - fence 3
            "more md",        // 6
            "```",            // 7 - fence 4
            "end",            // 8
        ];
        // At position 4, fence count before is 2 (even) => not in code block
        let result = MessagePipeline::adjust_code_block_boundary(&lines, 4, true);
        assert_eq!(result, 4, "Even fence count means outside block by algorithm");
    }

    #[test]
    fn test_adjust_code_block_boundary_at_fence_line() {
        let lines = vec!["before", "```", "code", "```", "after"];
        // Position 1: fence count before pos=1 is 0 (even) => outside
        let result = MessagePipeline::adjust_code_block_boundary(&lines, 1, true);
        assert_eq!(result, 1);
    }

    // ============================================================
    // close_unclosed_code_blocks tests
    // ============================================================

    #[test]
    fn test_close_unclosed_code_blocks_already_closed() {
        let text = "hello\n```rust\ncode\n```\nworld";
        let result = MessagePipeline::close_unclosed_code_blocks(text);
        assert_eq!(result, text, "Already closed blocks should not be modified");
    }

    #[test]
    fn test_close_unclosed_code_blocks_one_unclosed() {
        let text = "hello\n```python\ndef foo():\n    pass";
        let result = MessagePipeline::close_unclosed_code_blocks(text);
        assert!(result.ends_with("```"), "Should append closing fence");
        let fence_count = result.lines()
            .filter(|l| l.trim_start().starts_with("```"))
            .count();
        assert_eq!(fence_count % 2, 0, "Fence count should be even after closing");
    }

    #[test]
    fn test_close_unclosed_code_blocks_multiple_unclosed() {
        // 3 fences = odd => one unclosed block appended
        let text = "```\nblock1\n```\ntext\n```\nunclosed";
        let result = MessagePipeline::close_unclosed_code_blocks(text);
        assert!(result.ends_with("```"));
        let fence_count = result.lines()
            .filter(|l| l.trim_start().starts_with("```"))
            .count();
        assert_eq!(fence_count % 2, 0, "Should have even fence count");
    }

    #[test]
    fn test_close_unclosed_code_blocks_no_code_blocks() {
        let text = "just plain text\nno code blocks here";
        let result = MessagePipeline::close_unclosed_code_blocks(text);
        assert_eq!(result, text, "No code blocks means no change");
    }

    #[test]
    fn test_close_unclosed_code_blocks_empty() {
        let result = MessagePipeline::close_unclosed_code_blocks("");
        assert_eq!(result, "");
    }

    #[test]
    fn test_close_unclosed_code_blocks_even_fences() {
        let text = "```\nblock1\n```\n```\nblock2\n```";
        let result = MessagePipeline::close_unclosed_code_blocks(text);
        assert_eq!(result, text, "Even fence count should not be modified");
    }

    // ============================================================
    // fold_duplicate_tool_results tests
    // ============================================================

    #[test]
    fn test_fold_duplicate_tool_results_no_duplicates() {
        let mut messages = vec![
            Message {
                role: Role::User,
                content: vec![ContentBlock::ToolResult {
                    tool_use_id: "t1".to_string(),
                    content: "a".repeat(300),
                    is_error: false,
                }],
                id: None, uuid: None, parent_uuid: None, is_meta: false,
            },
            Message {
                role: Role::User,
                content: vec![ContentBlock::ToolResult {
                    tool_use_id: "t2".to_string(),
                    content: "b".repeat(300),
                    is_error: false,
                }],
                id: None, uuid: None, parent_uuid: None, is_meta: false,
            },
        ];
        MessagePipeline::fold_duplicate_tool_results(&mut messages);
        // Neither should be folded since contents are completely different
        if let ContentBlock::ToolResult { content, .. } = &messages[1].content[0] {
            assert!(!content.contains("已折叠"), "Different results should not be folded");
        }
    }

    #[test]
    fn test_fold_duplicate_tool_results_exact_duplicates() {
        let shared_content = "line1\nline2\nline3\nline4\nline5\n".repeat(20);
        let mut messages = vec![
            Message {
                role: Role::User,
                content: vec![ContentBlock::ToolResult {
                    tool_use_id: "t1".to_string(),
                    content: shared_content.clone(),
                    is_error: false,
                }],
                id: None, uuid: None, parent_uuid: None, is_meta: false,
            },
            Message {
                role: Role::User,
                content: vec![ContentBlock::ToolResult {
                    tool_use_id: "t2".to_string(),
                    content: shared_content.clone(),
                    is_error: false,
                }],
                id: None, uuid: None, parent_uuid: None, is_meta: false,
            },
        ];
        MessagePipeline::fold_duplicate_tool_results(&mut messages);
        // Second should be folded
        if let ContentBlock::ToolResult { content, .. } = &messages[1].content[0] {
            assert!(content.contains("已折叠"), "Exact duplicate should be folded, got: {}", content);
        }
    }

    #[test]
    fn test_fold_duplicate_tool_results_short_content_not_folded() {
        // Content <= 200 chars should not be considered for folding
        let short = "short content";
        let mut messages = vec![
            Message {
                role: Role::User,
                content: vec![ContentBlock::ToolResult {
                    tool_use_id: "t1".to_string(),
                    content: short.to_string(),
                    is_error: false,
                }],
                id: None, uuid: None, parent_uuid: None, is_meta: false,
            },
            Message {
                role: Role::User,
                content: vec![ContentBlock::ToolResult {
                    tool_use_id: "t2".to_string(),
                    content: short.to_string(),
                    is_error: false,
                }],
                id: None, uuid: None, parent_uuid: None, is_meta: false,
            },
        ];
        MessagePipeline::fold_duplicate_tool_results(&mut messages);
        if let ContentBlock::ToolResult { content, .. } = &messages[1].content[0] {
            assert_eq!(content, short, "Short content should not be folded");
        }
    }

    #[test]
    fn test_fold_duplicate_tool_results_error_not_folded() {
        let shared = "a".repeat(300);
        let mut messages = vec![
            Message {
                role: Role::User,
                content: vec![ContentBlock::ToolResult {
                    tool_use_id: "t1".to_string(),
                    content: shared.clone(),
                    is_error: true,
                }],
                id: None, uuid: None, parent_uuid: None, is_meta: false,
            },
            Message {
                role: Role::User,
                content: vec![ContentBlock::ToolResult {
                    tool_use_id: "t2".to_string(),
                    content: shared.clone(),
                    is_error: true,
                }],
                id: None, uuid: None, parent_uuid: None, is_meta: false,
            },
        ];
        MessagePipeline::fold_duplicate_tool_results(&mut messages);
        if let ContentBlock::ToolResult { content, .. } = &messages[1].content[0] {
            assert!(!content.contains("已折叠"), "Error results should not be folded");
        }
    }

    // ============================================================
    // similarity (Jaccard) tests
    // ============================================================

    #[test]
    fn test_similarity_empty_strings() {
        let sim = MessagePipeline::similarity("", "");
        assert!((sim - 1.0).abs() < 0.01, "Two empty strings should be similar: got {}", sim);
    }

    #[test]
    fn test_similarity_identical_strings() {
        let text = "line1\nline2\nline3";
        let sim = MessagePipeline::similarity(text, text);
        assert!(sim > 0.99, "Identical strings should have similarity ~1.0: got {}", sim);
    }

    #[test]
    fn test_similarity_completely_different() {
        let a = "aaa\nbbb\nccc";
        let b = "xxx\nyyy\nzzz";
        let sim = MessagePipeline::similarity(a, b);
        assert!(sim < 0.01, "Completely different strings should have low similarity: got {}", sim);
    }

    #[test]
    fn test_similarity_partially_overlapping() {
        let a = "line1\nline2\nline3\nline4";
        let b = "line1\nline2\nlineX\nlineY";
        let sim = MessagePipeline::similarity(a, b);
        // 2 shared out of 6 unique lines => 2/6 = 0.333
        assert!(sim > 0.2 && sim < 0.6, "Partial overlap should be moderate: got {}", sim);
    }

    #[test]
    fn test_similarity_length_ratio_shortcircuit() {
        // If length ratio < 0.8, returns the ratio directly
        let short = "ab";
        let long = "abcdefghijklmnop"; // 16 chars, ratio = 2/16 = 0.125
        let sim = MessagePipeline::similarity(short, long);
        assert!(sim < 0.2, "Large length difference should give low similarity: got {}", sim);
    }

    #[test]
    fn test_similarity_one_empty_one_nonempty() {
        let sim = MessagePipeline::similarity("", "hello\nworld");
        // len ratio = 0/11 = 0.0 < 0.8, returns 0.0
        assert!(sim < 0.01, "Empty vs non-empty should be ~0: got {}", sim);
    }

    // ============================================================
    // Integration / pipeline tests
    // ============================================================

    #[test]
    fn test_process_empty_messages() {
        let result = MessagePipeline::process(&[], 100_000);
        assert!(result.is_empty());
    }

    #[test]
    fn test_process_preserves_non_tool_content() {
        let messages = vec![Message {
            role: Role::User,
            content: vec![ContentBlock::Text { text: "hello world".to_string() }],
            id: None, uuid: None, parent_uuid: None, is_meta: false,
        }];
        let result = MessagePipeline::process(&messages, 100_000);
        assert_eq!(result.len(), 1);
        if let ContentBlock::Text { text } = &result[0].content[0] {
            assert_eq!(text, "hello world");
        } else {
            panic!("Expected Text block");
        }
    }

    #[test]
    fn test_dedup_different_roles_not_deduped() {
        let messages = vec![
            Message {
                role: Role::User,
                content: vec![ContentBlock::Text { text: "hello".to_string() }],
                id: None, uuid: None, parent_uuid: None, is_meta: false,
            },
            Message {
                role: Role::Assistant,
                content: vec![ContentBlock::Text { text: "hello".to_string() }],
                id: None, uuid: None, parent_uuid: None, is_meta: false,
            },
        ];
        let result = MessagePipeline::process(&messages, 100_000);
        assert_eq!(result.len(), 2, "Different roles should not be deduped");
    }

    #[test]
    fn test_estimate_text_tokens_empty() {
        let tokens = MessagePipeline::estimate_text_tokens("");
        assert_eq!(tokens, 0);
    }

    #[test]
    fn test_token_aware_truncate_zero_max() {
        let messages = vec![Message {
            role: Role::User,
            content: vec![ContentBlock::Text { text: "test".to_string() }],
            id: None, uuid: None, parent_uuid: None, is_meta: false,
        }];
        let result = MessagePipeline::token_aware_truncate(&messages, 0, 1);
        assert_eq!(result.len(), 1, "max_tokens=0 should return all messages");
    }
}
