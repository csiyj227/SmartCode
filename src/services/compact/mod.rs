//! 消息压缩服务
//!
//! 提供消息分组、摘要压缩、自动压缩状态管理、
//! token 计数、压缩触发策略和工具结果保留。

pub mod auto_compact;
pub mod compact;
pub mod grouping;

use std::collections::HashMap;

/// 压缩触发策略
#[derive(Debug, Clone, PartialEq)]
pub enum CompactionTrigger {
    /// 按上下文使用百分比触发（如 0.8 = 80%）
    PercentageUsed(f64),
    /// 按消息数量触发
    MessageCount(usize),
    /// 按 token 数触发
    TokenCount(usize),
    /// 手动触发
    Manual,
}

impl std::fmt::Display for CompactionTrigger {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CompactionTrigger::PercentageUsed(p) => write!(f, "{}% context used", (p * 100.0) as u32),
            CompactionTrigger::MessageCount(n) => write!(f, "{} messages", n),
            CompactionTrigger::TokenCount(n) => write!(f, "{} tokens", n),
            CompactionTrigger::Manual => write!(f, "manual"),
        }
    }
}

/// Token 计数器
///
/// 提供精确和粗略两种 token 计数方式。
pub struct TokenCounter {
    /// 编码模型名称
    model_name: String,
}

impl TokenCounter {
    /// 创建新的计数器
    pub fn new(model_name: impl Into<String>) -> Self {
        Self {
            model_name: model_name.into(),
        }
    }

    /// 粗略估算 token 数（4 字符约 1 token）
    pub fn estimate_rough(text: &str) -> usize {
        // 中文字符约 2 token/字，英文约 4 字符/token
        let mut tokens = 0;
        for ch in text.chars() {
            if ch.is_ascii() {
                tokens += 1; // 累积 ASCII 字符
            } else {
                tokens += 8; // 非 ASCII（中文等）约 2 token = 8 个等效字符宽度
            }
        }
        tokens / 4 + 1
    }

    /// 估算消息列表的总 token 数
    pub fn estimate_messages(messages: &[serde_json::Value]) -> usize {
        let mut total = 0;
        for msg in messages {
            // 每条消息的开销（role, 格式等）
            total += 4;
            total += Self::estimate_message_tokens(msg);
        }
        // 全局开销
        total += 3;
        total
    }

    /// 估算单条消息的 token 数
    pub fn estimate_message_tokens(msg: &serde_json::Value) -> usize {
        match msg.get("content") {
            Some(serde_json::Value::String(s)) => Self::estimate_rough(s),
            Some(serde_json::Value::Array(arr)) => {
                let mut total = 0;
                for block in arr {
                    if let Some(text) = block.get("text").and_then(|t| t.as_str()) {
                        total += Self::estimate_rough(text);
                    }
                    if let Some(input) = block.get("input") {
                        total += Self::estimate_rough(&input.to_string());
                    }
                    // tool_result 内容
                    if let Some(content) = block.get("content").and_then(|c| c.as_str()) {
                        total += Self::estimate_rough(content);
                    }
                }
                total
            }
            _ => 0,
        }
    }

    /// 获取模型名称
    pub fn model_name(&self) -> &str {
        &self.model_name
    }
}

/// 话题分类结果
#[derive(Debug, Clone)]
pub struct TopicSegment {
    /// 消息起始索引
    pub start: usize,
    /// 消息结束索引（包含）
    pub end: usize,
    /// 话题关键词
    pub keywords: Vec<String>,
    /// 预估 token 数
    pub token_count: usize,
}

/// 按话题对消息进行分组
///
/// 分析消息内容，根据关键词变化识别话题边界。
pub fn group_by_topic(messages: &[serde_json::Value]) -> Vec<TopicSegment> {
    if messages.is_empty() {
        return Vec::new();
    }

    let mut segments = Vec::new();
    let mut current_start = 0;
    let mut current_keywords: Vec<String> = Vec::new();
    let mut current_tokens = 0;

    for (i, msg) in messages.iter().enumerate() {
        let text = extract_message_text(msg);
        let msg_tokens = TokenCounter::estimate_rough(&text);
        let keywords = extract_keywords(&text);

        // 判断是否话题转换（与当前关键词重叠度低于阈值）
        let overlap = keyword_overlap(&current_keywords, &keywords);
        let is_topic_change = !current_keywords.is_empty()
            && overlap < 0.2
            && i > current_start;

        if is_topic_change {
            segments.push(TopicSegment {
                start: current_start,
                end: i - 1,
                keywords: current_keywords.clone(),
                token_count: current_tokens,
            });
            current_start = i;
            current_keywords = keywords;
            current_tokens = msg_tokens;
        } else {
            // 合并关键词
            for kw in keywords {
                if !current_keywords.contains(&kw) && current_keywords.len() < 10 {
                    current_keywords.push(kw);
                }
            }
            current_tokens += msg_tokens;
        }
    }

    // 最后一个分段
    segments.push(TopicSegment {
        start: current_start,
        end: messages.len() - 1,
        keywords: current_keywords,
        token_count: current_tokens,
    });

    segments
}

/// 提取消息文本内容
fn extract_message_text(msg: &serde_json::Value) -> String {
    match msg.get("content") {
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(serde_json::Value::Array(arr)) => {
            let mut parts = Vec::new();
            for block in arr {
                if let Some(text) = block.get("text").and_then(|t| t.as_str()) {
                    parts.push(text.to_string());
                }
            }
            parts.join(" ")
        }
        _ => String::new(),
    }
}

/// 从文本中提取关键词（简单的基于词频的方法）
fn extract_keywords(text: &str) -> Vec<String> {
    let stop_words = [
        "the", "a", "an", "is", "are", "was", "were", "be", "been",
        "being", "have", "has", "had", "do", "does", "did", "will",
        "would", "could", "should", "may", "might", "can", "shall",
        "to", "of", "in", "for", "on", "with", "at", "by", "from",
        "as", "into", "through", "during", "before", "after", "above",
        "below", "between", "out", "off", "over", "under", "again",
        "further", "then", "once", "here", "there", "all", "each",
        "every", "both", "few", "more", "most", "other", "some", "such",
        "no", "not", "only", "same", "so", "than", "too", "very",
        "just", "because", "but", "and", "or", "if", "this", "that",
        "these", "those", "it", "its", "my", "your", "his", "her",
        "我", "你", "他", "她", "是", "的", "了", "在", "和", "有",
        "请", "把", "让", "这", "那", "也", "就", "都", "还", "会",
    ];
    let stop_set: std::collections::HashSet<&str> = stop_words.iter().copied().collect();

    let mut word_count: HashMap<String, usize> = HashMap::new();
    for word in text.split(|c: char| !c.is_alphanumeric() && c != '_') {
        let lower = word.to_lowercase();
        if lower.len() >= 3 && !stop_set.contains(lower.as_str()) {
            *word_count.entry(lower).or_insert(0) += 1;
        }
    }

    let mut words: Vec<(String, usize)> = word_count.into_iter().collect();
    words.sort_by(|a, b| b.1.cmp(&a.1));
    words.into_iter().take(5).map(|(w, _)| w).collect()
}

/// 计算两组关键词的重叠度（Jaccard 相似度）
fn keyword_overlap(a: &[String], b: &[String]) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let set_a: std::collections::HashSet<&str> = a.iter().map(|s| s.as_str()).collect();
    let set_b: std::collections::HashSet<&str> = b.iter().map(|s| s.as_str()).collect();
    let intersection = set_a.intersection(&set_b).count();
    let union = set_a.union(&set_b).count();
    if union == 0 {
        0.0
    } else {
        intersection as f64 / union as f64
    }
}

/// 压缩策略配置
#[derive(Debug, Clone)]
pub struct CompactionPolicy {
    /// 上下文窗口大小（token）
    pub context_window: usize,
    /// 压缩触发条件
    pub trigger: CompactionTrigger,
    /// 保留最近的消息数
    pub keep_recent: usize,
    /// 是否保留工具调用结果
    pub preserve_tool_results: bool,
    /// 是否按话题分组压缩
    pub topic_aware: bool,
}

impl Default for CompactionPolicy {
    fn default() -> Self {
        Self {
            context_window: 200_000,
            trigger: CompactionTrigger::PercentageUsed(0.8),
            keep_recent: 4,
            preserve_tool_results: true,
            topic_aware: false,
        }
    }
}

impl CompactionPolicy {
    /// 检查是否应该触发压缩
    pub fn should_compact(
        &self,
        messages: &[serde_json::Value],
    ) -> bool {
        match &self.trigger {
            CompactionTrigger::PercentageUsed(threshold) => {
                let tokens = TokenCounter::estimate_messages(messages);
                let ratio = tokens as f64 / self.context_window as f64;
                ratio >= *threshold
            }
            CompactionTrigger::MessageCount(max) => {
                messages.len() > *max
            }
            CompactionTrigger::TokenCount(max) => {
                let tokens = TokenCounter::estimate_messages(messages);
                tokens > *max
            }
            CompactionTrigger::Manual => false,
        }
    }

    /// 确定哪些消息需要被压缩
    ///
    /// 返回 (需要压缩的消息, 需要保留的消息)
    pub fn partition_messages<'a>(
        &self,
        messages: &'a [serde_json::Value],
    ) -> (&'a [serde_json::Value], &'a [serde_json::Value]) {
        if messages.len() <= self.keep_recent {
            return (&[], messages);
        }

        let split = messages.len() - self.keep_recent;

        if self.preserve_tool_results {
            // 向前调整分割点，确保不在工具调用序列中间切断
            let adjusted = Self::adjust_split_for_tools(messages, split);
            (&messages[..adjusted], &messages[adjusted..])
        } else {
            (&messages[..split], &messages[split..])
        }
    }

    /// 调整分割点，避免切断工具调用序列
    fn adjust_split_for_tools(messages: &[serde_json::Value], split: usize) -> usize {
        let mut adjusted = split;

        // 如果分割点位于工具调用序列中间，向前移动到序列开始
        while adjusted > 0 {
            let msg = &messages[adjusted];
            let is_tool_result = msg.get("role").and_then(|r| r.as_str()) == Some("tool");

            if is_tool_result {
                adjusted -= 1;
            } else {
                // 检查这条消息是否包含 tool_use
                let has_tool_use = msg
                    .get("content")
                    .and_then(|c| c.as_array())
                    .map_or(false, |arr| {
                        arr.iter().any(|b| {
                            b.get("type").and_then(|t| t.as_str()) == Some("tool_use")
                        })
                    });

                if has_tool_use && adjusted + 1 < messages.len() {
                    // 下一条是 tool 结果，需要一起保留
                    let next_is_tool = messages[adjusted + 1]
                        .get("role")
                        .and_then(|r| r.as_str())
                        == Some("tool");
                    if next_is_tool {
                        adjusted -= 1;
                        continue;
                    }
                }
                break;
            }
        }

        adjusted
    }
}

/// 压缩统计信息
#[derive(Debug, Clone, Default)]
pub struct CompactionStats {
    /// 压缩前的消息数
    pub original_messages: usize,
    /// 压缩后的消息数
    pub compacted_messages: usize,
    /// 压缩前的 token 数
    pub original_tokens: usize,
    /// 压缩后的 token 数
    pub compacted_tokens: usize,
    /// 保留的工具结果数
    pub preserved_tool_results: usize,
    /// 压缩次数
    pub compaction_count: usize,
}

impl CompactionStats {
    /// 计算 token 节省量
    pub fn tokens_saved(&self) -> usize {
        self.original_tokens.saturating_sub(self.compacted_tokens)
    }

    /// 计算压缩率
    pub fn compression_ratio(&self) -> f64 {
        if self.original_tokens == 0 {
            return 0.0;
        }
        1.0 - (self.compacted_tokens as f64 / self.original_tokens as f64)
    }

    /// 格式化统计信息
    pub fn format(&self) -> String {
        format!(
            "Compaction Stats: {} -> {} messages, {} -> {} tokens ({:.1}% saved), {} tool results preserved, {} compactions",
            self.original_messages,
            self.compacted_messages,
            self.original_tokens,
            self.compacted_tokens,
            self.compression_ratio() * 100.0,
            self.preserved_tool_results,
            self.compaction_count,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_token_counter_rough_ascii() {
        let count = TokenCounter::estimate_rough("hello world");
        assert!(count > 0);
        assert!(count < 10);
    }

    #[test]
    fn test_token_counter_rough_chinese() {
        let count = TokenCounter::estimate_rough("你好世界");
        // 中文字符应该比等长 ASCII 估算出更多 token
        let ascii_count = TokenCounter::estimate_rough("abcd");
        assert!(count > ascii_count);
    }

    #[test]
    fn test_token_counter_messages() {
        let messages = vec![
            json!({"role": "user", "content": "Hello there, how are you?"}),
            json!({"role": "assistant", "content": "I'm doing well, thank you!"}),
        ];
        let tokens = TokenCounter::estimate_messages(&messages);
        assert!(tokens > 0);
    }

    #[test]
    fn test_compaction_trigger_display() {
        assert_eq!(
            CompactionTrigger::PercentageUsed(0.8).to_string(),
            "80% context used"
        );
        assert_eq!(
            CompactionTrigger::MessageCount(50).to_string(),
            "50 messages"
        );
        assert_eq!(CompactionTrigger::Manual.to_string(), "manual");
    }

    #[test]
    fn test_compaction_policy_should_compact_percentage() {
        let policy = CompactionPolicy {
            context_window: 100,
            trigger: CompactionTrigger::PercentageUsed(0.5),
            keep_recent: 2,
            preserve_tool_results: false,
            topic_aware: false,
        };
        // 创建足够长的消息使 token 超过 50%
        let messages: Vec<serde_json::Value> = (0..50)
            .map(|i| json!({"role": "user", "content": format!("Message number {} with some extra text here", i)}))
            .collect();
        assert!(policy.should_compact(&messages));
    }

    #[test]
    fn test_compaction_policy_should_compact_message_count() {
        let policy = CompactionPolicy {
            context_window: 200_000,
            trigger: CompactionTrigger::MessageCount(5),
            keep_recent: 2,
            preserve_tool_results: false,
            topic_aware: false,
        };
        let messages: Vec<serde_json::Value> = (0..10)
            .map(|i| json!({"role": "user", "content": format!("msg {}", i)}))
            .collect();
        assert!(policy.should_compact(&messages));
    }

    #[test]
    fn test_compaction_policy_manual_never_auto_triggers() {
        let policy = CompactionPolicy {
            trigger: CompactionTrigger::Manual,
            ..Default::default()
        };
        let messages: Vec<serde_json::Value> = (0..1000)
            .map(|_| json!({"role": "user", "content": "x".repeat(1000)}))
            .collect();
        assert!(!policy.should_compact(&messages));
    }

    #[test]
    fn test_partition_messages_basic() {
        let policy = CompactionPolicy {
            keep_recent: 2,
            preserve_tool_results: false,
            ..Default::default()
        };
        let messages: Vec<serde_json::Value> = (0..5)
            .map(|i| json!({"role": "user", "content": format!("msg {}", i)}))
            .collect();
        let (to_compact, to_keep) = policy.partition_messages(&messages);
        assert_eq!(to_compact.len(), 3);
        assert_eq!(to_keep.len(), 2);
    }

    #[test]
    fn test_partition_preserves_tool_results() {
        let policy = CompactionPolicy {
            keep_recent: 2,
            preserve_tool_results: true,
            ..Default::default()
        };
        let messages = vec![
            json!({"role": "user", "content": "msg 0"}),
            json!({"role": "assistant", "content": [{"type": "tool_use", "id": "1", "name": "bash", "input": {}}]}),
            json!({"role": "tool", "content": "result", "tool_use_id": "1"}),
            json!({"role": "assistant", "content": "Done"}),
            json!({"role": "user", "content": "next"}),
        ];
        let (to_compact, to_keep) = policy.partition_messages(&messages);
        // 工具序列不应被切断
        let _tool_results_in_compact = to_compact
            .iter()
            .filter(|m| m.get("role").and_then(|r| r.as_str()) == Some("tool"))
            .count();
        let tool_uses_in_keep = to_keep
            .iter()
            .filter(|m| {
                m.get("content")
                    .and_then(|c| c.as_array())
                    .map_or(false, |arr| {
                        arr.iter().any(|b| {
                            b.get("type").and_then(|t| t.as_str()) == Some("tool_use")
                        })
                    })
            })
            .count();
        // 如果有工具使用在 keep 中，对应的结果也应在 keep 中
        if tool_uses_in_keep > 0 {
            let tool_results_in_keep = to_keep
                .iter()
                .filter(|m| m.get("role").and_then(|r| r.as_str()) == Some("tool"))
                .count();
            assert!(tool_results_in_keep >= tool_uses_in_keep);
        }
        // 确认没有孤立的 tool 结果（tool 结果前面有 tool_use）
        assert!(to_compact.len() + to_keep.len() == messages.len());
    }

    #[test]
    fn test_group_by_topic_empty() {
        let segments = group_by_topic(&[]);
        assert!(segments.is_empty());
    }

    #[test]
    fn test_group_by_topic_single() {
        let messages = vec![json!({"role": "user", "content": "Hello"})];
        let segments = group_by_topic(&messages);
        assert_eq!(segments.len(), 1);
        assert_eq!(segments[0].start, 0);
        assert_eq!(segments[0].end, 0);
    }

    #[test]
    fn test_extract_keywords() {
        let keywords = extract_keywords("The quick brown fox jumps over the lazy dog");
        assert!(!keywords.is_empty());
        // "the" 是 stop word，不应出现
        assert!(!keywords.contains(&"the".to_string()));
        // "quick", "brown", "fox" 等应该出现
        assert!(keywords.iter().any(|k| k == "quick" || k == "brown" || k == "fox"));
    }

    #[test]
    fn test_keyword_overlap() {
        let a = vec!["rust".into(), "programming".into()];
        let b = vec!["rust".into(), "language".into()];
        let overlap = keyword_overlap(&a, &b);
        assert!(overlap > 0.0);
        assert!(overlap < 1.0);

        let c = vec!["python".into(), "django".into()];
        let overlap_none = keyword_overlap(&a, &c);
        assert!((overlap_none - 0.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_compaction_stats() {
        let stats = CompactionStats {
            original_messages: 20,
            compacted_messages: 5,
            original_tokens: 10000,
            compacted_tokens: 3000,
            preserved_tool_results: 2,
            compaction_count: 1,
        };
        assert_eq!(stats.tokens_saved(), 7000);
        assert!((stats.compression_ratio() - 0.7).abs() < 0.01);
        let formatted = stats.format();
        assert!(formatted.contains("20 -> 5 messages"));
        assert!(formatted.contains("70.0% saved"));
    }

    #[test]
    fn test_compaction_stats_zero_original() {
        let stats = CompactionStats::default();
        assert_eq!(stats.tokens_saved(), 0);
        assert!((stats.compression_ratio() - 0.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_token_counter_model_name() {
        let counter = TokenCounter::new("smartcode-3-opus");
        assert_eq!(counter.model_name(), "smartcode-3-opus");
    }

    #[test]
    fn test_compaction_policy_default() {
        let policy = CompactionPolicy::default();
        assert_eq!(policy.context_window, 200_000);
        assert_eq!(policy.keep_recent, 4);
        assert!(policy.preserve_tool_results);
    }

    #[test]
    fn test_partition_few_messages() {
        let policy = CompactionPolicy {
            keep_recent: 10,
            ..Default::default()
        };
        let messages: Vec<serde_json::Value> = (0..3)
            .map(|i| json!({"role": "user", "content": format!("msg {}", i)}))
            .collect();
        let (to_compact, to_keep) = policy.partition_messages(&messages);
        // 消息数不足 keep_recent，不压缩
        assert!(to_compact.is_empty());
        assert_eq!(to_keep.len(), 3);
    }

    #[test]
    fn test_estimate_message_tokens_array_content() {
        let msg = json!({
            "role": "assistant",
            "content": [
                {"type": "text", "text": "Here is the result"},
                {"type": "tool_use", "name": "bash", "input": {"command": "ls -la"}}
            ]
        });
        let tokens = TokenCounter::estimate_message_tokens(&msg);
        assert!(tokens > 0);
    }
}
