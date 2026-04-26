use std::sync::Arc;
use crate::llm::r#trait::LlmProvider;
use crate::llm::types::*;

/// 自动上下文压缩管理器
///
/// 当对话长度接近 token 预算时，使用 LLM 对旧消息进行摘要压缩，
/// 保留最近的消息和关键上下文。
///
/// 增强特性：
/// - 保留 system-reminder 标签内容
/// - 加权重要性评分（工具结果、错误信息权重更高）
/// - 增量压缩（检测已有摘要，不重复压缩）
/// - 保留 is_meta 标记的系统注入消息
pub struct CompactManager {
    /// 触发压缩的 token 阈值
    pub threshold: usize,
    /// 压缩后保留的最近消息数量
    pub keep_recent: usize,
}

/// 消息重要性权重
#[derive(Debug, Clone, Copy)]
enum MessageWeight {
    /// 高重要性（错误信息、用户明确指令）
    High,
    /// 中重要性（工具调用、正常对话）
    Medium,
    /// 低重要性（系统提示、重复内容）
    Low,
}

impl CompactManager {
    pub fn new(threshold: usize) -> Self {
        Self {
            threshold,
            keep_recent: 6,
        }
    }

    /// 设置保留的最近消息数
    pub fn with_keep_recent(mut self, n: usize) -> Self {
        self.keep_recent = n;
        self
    }

    /// 检查是否需要压缩
    pub fn should_compact(&self, current_tokens: usize) -> bool {
        current_tokens >= self.threshold
    }

    /// 压缩消息历史
    ///
    /// 改进策略：
    /// 1. 检测已有摘要（增量压缩）
    /// 2. 保留 system-reminder 标签内容
    /// 3. 按重要性加权选择保留的内容
    pub async fn compact(
        &self,
        messages: &[Message],
        provider: &Arc<dyn LlmProvider>,
        model: &str,
    ) -> anyhow::Result<Vec<Message>> {
        if messages.len() <= self.keep_recent {
            return Ok(messages.to_vec());
        }

        // 找到分割点：保留最近 N 条
        let split_point = messages.len() - self.keep_recent;
        let old_messages = &messages[..split_point];
        let recent_messages = &messages[split_point..];

        // 检测是否已有先前的压缩摘要（增量压缩）
        let (prior_summary, messages_to_summarize) = Self::detect_prior_summary(old_messages);

        if messages_to_summarize.is_empty() {
            return Ok(messages.to_vec());
        }

        // 提取 system-reminder 内容（需要保留）
        let system_reminders = Self::extract_system_reminders(&messages_to_summarize);

        // 按重要性格式化消息
        let formatted = Self::format_with_weights(&messages_to_summarize);

        if formatted.trim().is_empty() {
            return Ok(messages.to_vec());
        }

        // 构建摘要提示（包含先前摘要作为上下文）
        let summary = self.generate_summary(
            provider, model, &formatted, prior_summary.as_deref(),
        ).await?;

        // 构建压缩后的消息列表
        let mut result = Vec::new();

        // 摘要消息
        let mut summary_text = format!(
            "[以下是之前对话的摘要，用于恢复上下文]\n\n{}",
            summary
        );

        // 附加保留的 system-reminder 内容
        if !system_reminders.is_empty() {
            summary_text.push_str("\n\n[保留的系统标签]\n");
            for reminder in &system_reminders {
                summary_text.push_str(reminder);
                summary_text.push('\n');
            }
        }

        summary_text.push_str("\n\n[摘要结束，以下是最近的对话]");

        result.push(Message {
            role: Role::User,
            content: vec![ContentBlock::Text { text: summary_text }],
            id: None,
            uuid: Some(uuid::Uuid::new_v4().to_string()),
            parent_uuid: None,
            is_meta: true,
        });

        // 助手确认消息
        result.push(Message {
            role: Role::Assistant,
            content: vec![ContentBlock::Text {
                text: "已理解之前的对话上下文，我将基于此继续回答。".to_string(),
            }],
            id: None,
            uuid: Some(uuid::Uuid::new_v4().to_string()),
            parent_uuid: None,
            is_meta: true,
        });

        // 保留最近的消息
        result.extend_from_slice(recent_messages);

        tracing::info!(
            "上下文压缩: {} 条消息 → {} 条（摘要 + {} 条最近消息），保留 {} 个 system-reminder",
            messages.len(),
            result.len(),
            recent_messages.len(),
            system_reminders.len()
        );

        Ok(result)
    }

    /// 检测先前的压缩摘要（增量压缩）
    ///
    /// 如果消息列表开头有之前的摘要消息（is_meta=true 且包含 "摘要" 关键词），
    /// 则提取它作为先前摘要，并只对后续消息进行新的摘要。
    pub fn detect_prior_summary(messages: &[Message]) -> (Option<String>, Vec<Message>) {
        if messages.is_empty() {
            return (None, Vec::new());
        }

        // 检查第一条消息是否是先前摘要
        let first = &messages[0];
        if first.is_meta {
            let text = Self::extract_text(first);
            if text.contains("摘要") || text.contains("summary") {
                // 找到先前摘要，只对后续消息进行新摘要
                // 跳过摘要消息和其后的确认消息
                let skip = if messages.len() > 1 && messages[1].is_meta {
                    2
                } else {
                    1
                };
                return (Some(text), messages[skip..].to_vec());
            }
        }

        (None, messages.to_vec())
    }

    /// 提取消息中的 system-reminder 标签内容
    pub fn extract_system_reminders(messages: &[Message]) -> Vec<String> {
        let mut reminders = Vec::new();

        for msg in messages {
            let text = Self::extract_text(msg);
            // 提取 <system-reminder> 标签内容
            let mut search_pos = 0;
            while let Some(start) = text[search_pos..].find("<system-reminder>") {
                let abs_start = search_pos + start;
                if let Some(end) = text[abs_start..].find("</system-reminder>") {
                    let content = &text[abs_start..abs_start + end + "</system-reminder>".len()];
                    reminders.push(content.to_string());
                    search_pos = abs_start + end + "</system-reminder>".len();
                } else {
                    break;
                }
            }
        }

        reminders
    }

    /// 评估消息重要性
    fn classify_weight(msg: &Message) -> MessageWeight {
        // 错误结果 → 高重要性
        for block in &msg.content {
            if let ContentBlock::ToolResult { is_error, .. } = block {
                if *is_error {
                    return MessageWeight::High;
                }
            }
        }

        // meta 消息 → 低重要性（系统注入的）
        if msg.is_meta {
            return MessageWeight::Low;
        }

        // 用户消息 → 高重要性
        if msg.role == Role::User {
            let text = Self::extract_text(msg);
            // 简短的确认消息权重较低
            if text.len() < 20 {
                return MessageWeight::Low;
            }
            return MessageWeight::High;
        }

        // 工具调用 → 中等重要性
        for block in &msg.content {
            if matches!(block, ContentBlock::ToolUse { .. }) {
                return MessageWeight::Medium;
            }
        }

        MessageWeight::Medium
    }

    /// 按重要性格式化消息（高重要性消息保留更多细节）
    fn format_with_weights(messages: &[Message]) -> String {
        let mut text = String::new();

        for msg in messages {
            let weight = Self::classify_weight(msg);
            let role_label = match msg.role {
                Role::User => "用户",
                Role::Assistant => "助手",
                Role::System => "系统",
            };

            for block in &msg.content {
                match block {
                    ContentBlock::Text { text: t } => {
                        let truncated = match weight {
                            MessageWeight::High => {
                                // 高重要性：保留前 1000 字符
                                if t.len() > 1000 {
                                    format!("{}...(截断)", crate::utils::truncate::safe_truncate(t, 1000))
                                } else {
                                    t.clone()
                                }
                            }
                            MessageWeight::Medium => {
                                if t.len() > 500 {
                                    format!("{}...(截断)", crate::utils::truncate::safe_truncate(t, 500))
                                } else {
                                    t.clone()
                                }
                            }
                            MessageWeight::Low => {
                                if t.len() > 100 {
                                    format!("{}...(截断)", crate::utils::truncate::safe_truncate(t, 100))
                                } else {
                                    t.clone()
                                }
                            }
                        };
                        text.push_str(&format!("[{}]: {}\n\n", role_label, truncated));
                    }
                    ContentBlock::ToolUse { name, .. } => {
                        text.push_str(&format!("[助手调用工具]: {}\n\n", name));
                    }
                    ContentBlock::ToolResult { content, is_error, .. } => {
                        let status = if *is_error { "错误" } else { "成功" };
                        let max_len = match weight {
                            MessageWeight::High => 500,
                            MessageWeight::Medium => 200,
                            MessageWeight::Low => 50,
                        };
                        let truncated = if content.len() > max_len {
                            format!("{}...(截断)", &content[..max_len])
                        } else {
                            content.clone()
                        };
                        text.push_str(&format!("[工具结果-{}]: {}\n\n", status, truncated));
                    }
                    _ => {}
                }
            }
        }

        text
    }

    /// 调用 LLM 生成对话摘要
    async fn generate_summary(
        &self,
        provider: &Arc<dyn LlmProvider>,
        model: &str,
        conversation_text: &str,
        prior_summary: Option<&str>,
    ) -> anyhow::Result<String> {
        let mut prompt = String::new();

        if let Some(prior) = prior_summary {
            prompt.push_str("以下是之前已有的对话摘要：\n");
            prompt.push_str(prior);
            prompt.push_str("\n\n---\n\n");
            prompt.push_str("在上述摘要的基础上，整合以下新增的对话内容，生成一份更新后的完整摘要。\n");
            prompt.push_str("不要重复已有摘要中的信息，只整合新内容。\n\n");
        } else {
            prompt.push_str("请用中文简洁地总结以下对话的关键信息。\n");
        }

        prompt.push_str(
            "重点保留：用户的需求和目标、已完成的操作、重要的决定和结论、\
             涉及的文件和代码变更。不要遗漏关键的技术细节。\n\n\
             ---\n"
        );
        prompt.push_str(conversation_text);
        prompt.push_str("\n---\n\n请生成精简摘要：");

        let request = CompletionRequest {
            model: model.to_string(),
            messages: vec![Message {
                role: Role::User,
                content: vec![ContentBlock::Text { text: prompt }],
                id: None,
                uuid: None,
                parent_uuid: None,
                is_meta: false,
            }],
            system: Some(
                "你是一个对话摘要助手。用中文生成简洁但完整的对话摘要。\
                 保留关键的文件路径、函数名、错误信息等技术细节。".to_string(),
            ),
            max_tokens: 2048,
            temperature: Some(0.0),
            tools: None,
            tool_choice: None,
            stream: false,
            metadata: None,
            system_cache_blocks: None,
        };

        let response = provider.complete(request).await?;

        let summary = response
            .content
            .iter()
            .filter_map(|block| match block {
                ContentBlock::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("");

        if summary.is_empty() {
            anyhow::bail!("LLM 未返回摘要内容");
        }

        Ok(summary)
    }

    /// 提取消息的纯文本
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
}

/// Tracks history of compaction operations.
#[derive(Debug, Clone)]
pub struct CompactionHistory {
    /// Records of each compaction performed.
    entries: Vec<CompactionRecord>,
}

/// Record of a single compaction operation.
#[derive(Debug, Clone)]
pub struct CompactionRecord {
    /// Number of messages before compaction.
    pub messages_before: usize,
    /// Number of messages after compaction.
    pub messages_after: usize,
    /// Estimated tokens before compaction.
    pub tokens_before: usize,
    /// Estimated tokens after compaction.
    pub tokens_after: usize,
    /// Timestamp (seconds since epoch).
    pub timestamp: u64,
    /// Number of preserved tool results.
    pub preserved_tool_results: usize,
    /// Number of preserved image blocks.
    pub preserved_images: usize,
}

impl CompactionHistory {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// Record a compaction event.
    pub fn record(&mut self, record: CompactionRecord) {
        self.entries.push(record);
    }

    /// Total number of compactions performed.
    pub fn compaction_count(&self) -> usize {
        self.entries.len()
    }

    /// Total tokens saved across all compactions.
    pub fn total_tokens_saved(&self) -> usize {
        self.entries
            .iter()
            .map(|r| r.tokens_before.saturating_sub(r.tokens_after))
            .sum()
    }

    /// Average compression ratio (tokens_after / tokens_before).
    pub fn average_compression_ratio(&self) -> f64 {
        if self.entries.is_empty() {
            return 1.0;
        }
        let total_before: usize = self.entries.iter().map(|r| r.tokens_before).sum();
        let total_after: usize = self.entries.iter().map(|r| r.tokens_after).sum();
        if total_before == 0 {
            return 1.0;
        }
        total_after as f64 / total_before as f64
    }

    /// Get the last compaction record.
    pub fn last(&self) -> Option<&CompactionRecord> {
        self.entries.last()
    }

    /// Get all records.
    pub fn entries(&self) -> &[CompactionRecord] {
        &self.entries
    }
}

/// Utilities for preserving important content blocks during compaction.
pub struct ContentPreserver;

impl ContentPreserver {
    /// Extract tool results from messages that should be preserved.
    /// Preserves error results and results from recent tool calls.
    pub fn extract_important_tool_results(messages: &[Message]) -> Vec<PreservedToolResult> {
        let mut results = Vec::new();
        for msg in messages {
            for block in &msg.content {
                if let ContentBlock::ToolResult {
                    tool_use_id,
                    content,
                    is_error,
                } = block
                {
                    // Always preserve error results
                    if *is_error {
                        results.push(PreservedToolResult {
                            tool_use_id: tool_use_id.clone(),
                            content_summary: Self::truncate_content(content, 500),
                            is_error: true,
                        });
                    } else if content.len() < 200 {
                        // Preserve short successful results
                        results.push(PreservedToolResult {
                            tool_use_id: tool_use_id.clone(),
                            content_summary: content.clone(),
                            is_error: false,
                        });
                    }
                }
            }
        }
        results
    }

    /// Count image blocks in messages.
    pub fn count_image_blocks(messages: &[Message]) -> usize {
        messages
            .iter()
            .flat_map(|m| &m.content)
            .filter(|b| matches!(b, ContentBlock::Image { .. }))
            .count()
    }

    /// Check if a message contains image blocks.
    pub fn has_images(msg: &Message) -> bool {
        msg.content
            .iter()
            .any(|b| matches!(b, ContentBlock::Image { .. }))
    }

    /// Truncate content to a maximum length with ellipsis.
    fn truncate_content(content: &str, max_len: usize) -> String {
        if content.len() <= max_len {
            content.to_string()
        } else {
            format!("{}...", &content[..max_len])
        }
    }

    /// Build a summary of preserved tool results for inclusion in compacted output.
    pub fn format_preserved_results(results: &[PreservedToolResult]) -> String {
        if results.is_empty() {
            return String::new();
        }
        let mut output = String::from("[Preserved tool results]\n");
        for result in results {
            let status = if result.is_error { "ERROR" } else { "OK" };
            output.push_str(&format!(
                "- [{}] {}: {}\n",
                status, result.tool_use_id, result.content_summary
            ));
        }
        output
    }
}

/// A preserved tool result for inclusion in compacted context.
#[derive(Debug, Clone)]
pub struct PreservedToolResult {
    pub tool_use_id: String,
    pub content_summary: String,
    pub is_error: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_msg(role: Role, text: &str, is_meta: bool) -> Message {
        Message {
            role,
            content: vec![ContentBlock::Text { text: text.to_string() }],
            id: None,
            uuid: None,
            parent_uuid: None,
            is_meta,
        }
    }

    #[test]
    fn test_detect_prior_summary_with_summary() {
        let messages = vec![
            make_msg(Role::User, "[摘要] 之前的对话内容", true),
            make_msg(Role::Assistant, "已理解", true),
            make_msg(Role::User, "新消息", false),
        ];

        let (prior, remaining) = CompactManager::detect_prior_summary(&messages);
        assert!(prior.is_some());
        assert!(prior.unwrap().contains("摘要"));
        assert_eq!(remaining.len(), 1);
        assert_eq!(CompactManager::extract_text(&remaining[0]), "新消息");
    }

    #[test]
    fn test_detect_prior_summary_without() {
        let messages = vec![
            make_msg(Role::User, "普通消息", false),
            make_msg(Role::Assistant, "回复", false),
        ];

        let (prior, remaining) = CompactManager::detect_prior_summary(&messages);
        assert!(prior.is_none());
        assert_eq!(remaining.len(), 2);
    }

    #[test]
    fn test_extract_system_reminders() {
        let messages = vec![
            make_msg(Role::User, "hello <system-reminder>remember this</system-reminder> world", false),
            make_msg(Role::Assistant, "ok <system-reminder>and this</system-reminder>", false),
        ];

        let reminders = CompactManager::extract_system_reminders(&messages);
        assert_eq!(reminders.len(), 2);
        assert!(reminders[0].contains("remember this"));
        assert!(reminders[1].contains("and this"));
    }

    #[test]
    fn test_classify_weight_error() {
        let msg = Message {
            role: Role::User,
            content: vec![ContentBlock::ToolResult {
                tool_use_id: "t1".to_string(),
                content: "error occurred".to_string(),
                is_error: true,
            }],
            id: None, uuid: None, parent_uuid: None, is_meta: false,
        };
        assert!(matches!(CompactManager::classify_weight(&msg), MessageWeight::High));
    }

    #[test]
    fn test_classify_weight_meta() {
        let msg = make_msg(Role::User, "system injected", true);
        assert!(matches!(CompactManager::classify_weight(&msg), MessageWeight::Low));
    }

    #[test]
    fn test_classify_weight_user() {
        let msg = make_msg(Role::User, "这是一个比较长的用户消息，包含详细的需求描述", false);
        assert!(matches!(CompactManager::classify_weight(&msg), MessageWeight::High));
    }

    #[test]
    fn test_format_with_weights_truncation() {
        let long_text = "x".repeat(2000);
        let messages = vec![
            make_msg(Role::User, &long_text, false), // High → 保留 1000
            make_msg(Role::System, &long_text, true), // Low (meta) → 保留 100
        ];

        let formatted = CompactManager::format_with_weights(&messages);
        // 高重要性截断到 1000
        assert!(formatted.contains("...(截断)"));
        // 不应包含完整的 2000 字符文本
        assert!(formatted.len() < long_text.len() * 2);
    }

    // ─── CompactionHistory tests ───

    #[test]
    fn test_compaction_history_new() {
        let history = CompactionHistory::new();
        assert_eq!(history.compaction_count(), 0);
        assert_eq!(history.total_tokens_saved(), 0);
        assert!((history.average_compression_ratio() - 1.0).abs() < 0.001);
        assert!(history.last().is_none());
    }

    #[test]
    fn test_compaction_history_record() {
        let mut history = CompactionHistory::new();
        history.record(CompactionRecord {
            messages_before: 20,
            messages_after: 8,
            tokens_before: 10000,
            tokens_after: 3000,
            timestamp: 1700000000,
            preserved_tool_results: 2,
            preserved_images: 0,
        });
        assert_eq!(history.compaction_count(), 1);
        assert_eq!(history.total_tokens_saved(), 7000);
        assert!((history.average_compression_ratio() - 0.3).abs() < 0.001);
    }

    #[test]
    fn test_compaction_history_multiple() {
        let mut history = CompactionHistory::new();
        history.record(CompactionRecord {
            messages_before: 20, messages_after: 8,
            tokens_before: 10000, tokens_after: 3000,
            timestamp: 1, preserved_tool_results: 0, preserved_images: 0,
        });
        history.record(CompactionRecord {
            messages_before: 15, messages_after: 6,
            tokens_before: 8000, tokens_after: 2000,
            timestamp: 2, preserved_tool_results: 1, preserved_images: 1,
        });
        assert_eq!(history.compaction_count(), 2);
        assert_eq!(history.total_tokens_saved(), 7000 + 6000);
        let ratio = history.average_compression_ratio();
        // (3000 + 2000) / (10000 + 8000) = 5000/18000 ≈ 0.278
        assert!(ratio > 0.27 && ratio < 0.29, "ratio = {}", ratio);
    }

    #[test]
    fn test_compaction_history_last() {
        let mut history = CompactionHistory::new();
        history.record(CompactionRecord {
            messages_before: 10, messages_after: 4,
            tokens_before: 5000, tokens_after: 1000,
            timestamp: 100, preserved_tool_results: 0, preserved_images: 0,
        });
        let last = history.last().unwrap();
        assert_eq!(last.timestamp, 100);
        assert_eq!(last.messages_before, 10);
    }

    #[test]
    fn test_compaction_history_entries() {
        let mut history = CompactionHistory::new();
        history.record(CompactionRecord {
            messages_before: 5, messages_after: 2,
            tokens_before: 1000, tokens_after: 300,
            timestamp: 1, preserved_tool_results: 0, preserved_images: 0,
        });
        assert_eq!(history.entries().len(), 1);
    }

    // ─── ContentPreserver tests ───

    #[test]
    fn test_extract_important_tool_results_errors() {
        let messages = vec![
            Message {
                role: Role::User,
                content: vec![ContentBlock::ToolResult {
                    tool_use_id: "t1".to_string(),
                    content: "Error: file not found".to_string(),
                    is_error: true,
                }],
                id: None, uuid: None, parent_uuid: None, is_meta: false,
            },
        ];
        let results = ContentPreserver::extract_important_tool_results(&messages);
        assert_eq!(results.len(), 1);
        assert!(results[0].is_error);
        assert!(results[0].content_summary.contains("file not found"));
    }

    #[test]
    fn test_extract_important_tool_results_short_success() {
        let messages = vec![
            Message {
                role: Role::User,
                content: vec![ContentBlock::ToolResult {
                    tool_use_id: "t1".to_string(),
                    content: "OK".to_string(),
                    is_error: false,
                }],
                id: None, uuid: None, parent_uuid: None, is_meta: false,
            },
        ];
        let results = ContentPreserver::extract_important_tool_results(&messages);
        assert_eq!(results.len(), 1);
        assert!(!results[0].is_error);
    }

    #[test]
    fn test_extract_important_tool_results_long_success_skipped() {
        let long_content = "x".repeat(500);
        let messages = vec![
            Message {
                role: Role::User,
                content: vec![ContentBlock::ToolResult {
                    tool_use_id: "t1".to_string(),
                    content: long_content,
                    is_error: false,
                }],
                id: None, uuid: None, parent_uuid: None, is_meta: false,
            },
        ];
        let results = ContentPreserver::extract_important_tool_results(&messages);
        assert!(results.is_empty()); // Long successful results are not preserved
    }

    #[test]
    fn test_count_image_blocks() {
        use crate::llm::types::ImageSource;
        let messages = vec![
            Message {
                role: Role::User,
                content: vec![
                    ContentBlock::Text { text: "look at this".to_string() },
                    ContentBlock::Image {
                        source: ImageSource {
                            source_type: "base64".to_string(),
                            media_type: "image/png".to_string(),
                            data: "abc".to_string(),
                        },
                    },
                ],
                id: None, uuid: None, parent_uuid: None, is_meta: false,
            },
            make_msg(Role::Assistant, "I see", false),
        ];
        assert_eq!(ContentPreserver::count_image_blocks(&messages), 1);
    }

    #[test]
    fn test_has_images() {
        use crate::llm::types::ImageSource;
        let msg_with_image = Message {
            role: Role::User,
            content: vec![ContentBlock::Image {
                source: ImageSource {
                    source_type: "base64".into(),
                    media_type: "image/png".into(),
                    data: "data".into(),
                },
            }],
            id: None, uuid: None, parent_uuid: None, is_meta: false,
        };
        assert!(ContentPreserver::has_images(&msg_with_image));

        let msg_without = make_msg(Role::User, "no image", false);
        assert!(!ContentPreserver::has_images(&msg_without));
    }

    #[test]
    fn test_format_preserved_results() {
        let results = vec![
            PreservedToolResult {
                tool_use_id: "t1".into(),
                content_summary: "file not found".into(),
                is_error: true,
            },
            PreservedToolResult {
                tool_use_id: "t2".into(),
                content_summary: "OK".into(),
                is_error: false,
            },
        ];
        let formatted = ContentPreserver::format_preserved_results(&results);
        assert!(formatted.contains("[ERROR] t1"));
        assert!(formatted.contains("[OK] t2"));
    }

    #[test]
    fn test_format_preserved_results_empty() {
        let formatted = ContentPreserver::format_preserved_results(&[]);
        assert!(formatted.is_empty());
    }
}
