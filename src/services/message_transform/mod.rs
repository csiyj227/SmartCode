//! Message transformation pipeline
//!
//! Provides a `Transform` trait and a `MessageTransformer` that chains
//! multiple transforms together. Built-in transforms include injecting
//! system reminders, adding tool descriptions, truncating old messages,
//! redacting sensitive data, merging consecutive same-role messages,
//! tool-call result summarization, image/file reference resolution,
//! token counting integration, and message filtering.

use std::fmt;

/// A single message in the transform pipeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransformMessage {
    pub role: String,
    pub content: String,
    /// Turn index (0-based).
    pub turn: usize,
    /// Optional content type tag (e.g. "text", "tool_result", "image_ref").
    pub content_type: Option<String>,
    /// Optional metadata key-value pairs.
    pub metadata: Vec<(String, String)>,
}

impl TransformMessage {
    pub fn new(role: impl Into<String>, content: impl Into<String>, turn: usize) -> Self {
        Self {
            role: role.into(),
            content: content.into(),
            turn,
            content_type: None,
            metadata: Vec::new(),
        }
    }

    pub fn with_content_type(mut self, ct: impl Into<String>) -> Self {
        self.content_type = Some(ct.into());
        self
    }

    pub fn with_metadata(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.metadata.push((key.into(), value.into()));
        self
    }

    /// Approximate token count using a simple heuristic (words / 0.75).
    pub fn estimated_tokens(&self) -> usize {
        let word_count = self.content.split_whitespace().count();
        ((word_count as f64) / 0.75).ceil() as usize
    }
}

/// Trait for a message transform. Each transform receives the full
/// message list and returns a (possibly modified) list.
pub trait Transform: fmt::Debug {
    /// The name of this transform (for logging/debugging).
    fn name(&self) -> &str;

    /// Apply the transform to the message list.
    fn apply(&self, messages: Vec<TransformMessage>) -> Vec<TransformMessage>;
}

// ---------------------------------------------------------------------------
// Built-in transforms
// ---------------------------------------------------------------------------

/// Injects a system reminder at the beginning of the message list.
#[derive(Debug, Clone)]
pub struct InjectSystemReminder {
    pub reminder: String,
}

impl InjectSystemReminder {
    pub fn new(reminder: impl Into<String>) -> Self {
        Self {
            reminder: reminder.into(),
        }
    }
}

impl Transform for InjectSystemReminder {
    fn name(&self) -> &str {
        "InjectSystemReminder"
    }

    fn apply(&self, mut messages: Vec<TransformMessage>) -> Vec<TransformMessage> {
        let msg = TransformMessage::new("system", self.reminder.clone(), 0);
        messages.insert(0, msg);
        messages
    }
}

/// Extracts system reminders from messages and returns them separately.
#[derive(Debug, Clone)]
pub struct ExtractSystemReminders;

impl ExtractSystemReminders {
    pub fn new() -> Self {
        Self
    }

    /// Extract system reminder content from the message list without modifying it.
    pub fn extract(messages: &[TransformMessage]) -> Vec<String> {
        messages
            .iter()
            .filter(|m| m.role == "system")
            .map(|m| m.content.clone())
            .collect()
    }
}

impl Transform for ExtractSystemReminders {
    fn name(&self) -> &str {
        "ExtractSystemReminders"
    }

    fn apply(&self, messages: Vec<TransformMessage>) -> Vec<TransformMessage> {
        // As a transform, this is a no-op (use extract() for extraction).
        messages
    }
}

/// Appends tool description messages before the first user message.
#[derive(Debug, Clone)]
pub struct AddToolDescriptions {
    pub descriptions: Vec<(String, String)>, // (tool_name, description)
}

impl AddToolDescriptions {
    pub fn new(descriptions: Vec<(String, String)>) -> Self {
        Self { descriptions }
    }
}

impl Transform for AddToolDescriptions {
    fn name(&self) -> &str {
        "AddToolDescriptions"
    }

    fn apply(&self, mut messages: Vec<TransformMessage>) -> Vec<TransformMessage> {
        if self.descriptions.is_empty() {
            return messages;
        }
        let mut tool_text = String::from("Available tools:\n");
        for (name, desc) in &self.descriptions {
            tool_text.push_str(&format!("- {}: {}\n", name, desc));
        }

        let insert_pos = messages
            .iter()
            .position(|m| m.role == "user")
            .unwrap_or(messages.len());

        messages.insert(insert_pos, TransformMessage::new("system", tool_text, 0));
        messages
    }
}

/// Truncates messages older than a certain turn count, keeping only
/// the most recent `keep_turns` turns.
#[derive(Debug, Clone)]
pub struct TruncateOldMessages {
    pub keep_turns: usize,
}

impl TruncateOldMessages {
    pub fn new(keep_turns: usize) -> Self {
        Self { keep_turns }
    }
}

impl Transform for TruncateOldMessages {
    fn name(&self) -> &str {
        "TruncateOldMessages"
    }

    fn apply(&self, messages: Vec<TransformMessage>) -> Vec<TransformMessage> {
        if messages.is_empty() {
            return messages;
        }
        let max_turn = messages.iter().map(|m| m.turn).max().unwrap_or(0);
        let cutoff = max_turn.saturating_sub(self.keep_turns.saturating_sub(1));

        messages
            .into_iter()
            .filter(|m| m.role == "system" || m.turn >= cutoff)
            .collect()
    }
}

/// Redacts patterns that look like secrets (API keys, tokens, passwords).
#[derive(Debug, Clone)]
pub struct RedactSensitiveData {
    pub patterns: Vec<String>,
    pub replacement: String,
}

impl RedactSensitiveData {
    pub fn new(patterns: Vec<String>, replacement: impl Into<String>) -> Self {
        Self {
            patterns,
            replacement: replacement.into(),
        }
    }

    pub fn with_defaults() -> Self {
        Self {
            patterns: vec![
                "sk-".to_string(),
                "api_key".to_string(),
                "password".to_string(),
                "secret".to_string(),
                "token=".to_string(),
                "Bearer ".to_string(),
            ],
            replacement: "[REDACTED]".to_string(),
        }
    }
}

impl Transform for RedactSensitiveData {
    fn name(&self) -> &str {
        "RedactSensitiveData"
    }

    fn apply(&self, messages: Vec<TransformMessage>) -> Vec<TransformMessage> {
        messages
            .into_iter()
            .map(|mut msg| {
                for pattern in &self.patterns {
                    if msg.content.contains(pattern) {
                        let lines: Vec<&str> = msg.content.lines().collect();
                        let redacted_lines: Vec<String> = lines
                            .into_iter()
                            .map(|line| {
                                if line.contains(pattern) {
                                    self.replacement.clone()
                                } else {
                                    line.to_string()
                                }
                            })
                            .collect();
                        msg.content = redacted_lines.join("\n");
                    }
                }
                msg
            })
            .collect()
    }
}

/// Limits message content length to a maximum number of characters.
#[derive(Debug, Clone)]
pub struct LimitContentLength {
    pub max_chars: usize,
    pub suffix: String,
}

impl LimitContentLength {
    pub fn new(max_chars: usize) -> Self {
        Self {
            max_chars,
            suffix: "... [truncated]".to_string(),
        }
    }
}

impl Transform for LimitContentLength {
    fn name(&self) -> &str {
        "LimitContentLength"
    }

    fn apply(&self, messages: Vec<TransformMessage>) -> Vec<TransformMessage> {
        messages
            .into_iter()
            .map(|mut msg| {
                if msg.content.len() > self.max_chars {
                    let mut truncated = msg.content[..self.max_chars].to_string();
                    truncated.push_str(&self.suffix);
                    msg.content = truncated;
                }
                msg
            })
            .collect()
    }
}

/// Merges consecutive messages with the same role into a single message.
#[derive(Debug, Clone)]
pub struct MergeConsecutiveMessages {
    /// Separator inserted between merged content blocks.
    pub separator: String,
}

impl MergeConsecutiveMessages {
    pub fn new() -> Self {
        Self {
            separator: "\n\n".to_string(),
        }
    }

    pub fn with_separator(separator: impl Into<String>) -> Self {
        Self {
            separator: separator.into(),
        }
    }
}

impl Default for MergeConsecutiveMessages {
    fn default() -> Self {
        Self::new()
    }
}

impl Transform for MergeConsecutiveMessages {
    fn name(&self) -> &str {
        "MergeConsecutiveMessages"
    }

    fn apply(&self, messages: Vec<TransformMessage>) -> Vec<TransformMessage> {
        if messages.is_empty() {
            return messages;
        }

        let mut result: Vec<TransformMessage> = Vec::new();
        for msg in messages {
            if let Some(last) = result.last_mut() {
                if last.role == msg.role {
                    last.content.push_str(&self.separator);
                    last.content.push_str(&msg.content);
                    // Keep the later turn index
                    last.turn = last.turn.max(msg.turn);
                    continue;
                }
            }
            result.push(msg);
        }
        result
    }
}

/// Summarizes tool-call results by truncating long outputs.
#[derive(Debug, Clone)]
pub struct SummarizeToolResults {
    /// Maximum characters for a tool result before summarization.
    pub max_result_chars: usize,
    /// Number of leading characters to keep.
    pub head_chars: usize,
    /// Number of trailing characters to keep.
    pub tail_chars: usize,
}

impl SummarizeToolResults {
    pub fn new(max_result_chars: usize) -> Self {
        let head = max_result_chars / 2;
        let tail = max_result_chars / 4;
        Self {
            max_result_chars,
            head_chars: head,
            tail_chars: tail,
        }
    }

    pub fn with_head_tail(max_result_chars: usize, head: usize, tail: usize) -> Self {
        Self {
            max_result_chars,
            head_chars: head,
            tail_chars: tail,
        }
    }
}

impl Transform for SummarizeToolResults {
    fn name(&self) -> &str {
        "SummarizeToolResults"
    }

    fn apply(&self, messages: Vec<TransformMessage>) -> Vec<TransformMessage> {
        messages
            .into_iter()
            .map(|mut msg| {
                let is_tool = msg.role == "tool"
                    || msg
                        .content_type
                        .as_deref()
                        .map_or(false, |ct| ct == "tool_result");
                if is_tool && msg.content.len() > self.max_result_chars {
                    let head = safe_truncate(&msg.content, self.head_chars);
                    let tail_start = msg.content.len().saturating_sub(self.tail_chars);
                    let tail = &msg.content[tail_start..];
                    let omitted = msg.content.len() - head.len() - tail.len();
                    let line_count = msg.content.lines().count();
                    msg.content = format!(
                        "{}\n\n... [{} chars, ~{} lines omitted] ...\n\n{}",
                        head, omitted, line_count, tail
                    );
                }
                msg
            })
            .collect()
    }
}

/// Safely truncate a string at a char boundary.
fn safe_truncate(s: &str, max: usize) -> &str {
    if max >= s.len() {
        return s;
    }
    let mut end = max;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Resolves image and file references in message content by replacing
/// placeholder patterns with descriptive text.
#[derive(Debug, Clone)]
pub struct ResolveFileReferences {
    /// Prefix pattern to detect file references (e.g. "file://").
    pub file_prefix: String,
    /// Prefix pattern to detect image references (e.g. "image://").
    pub image_prefix: String,
}

impl ResolveFileReferences {
    pub fn new() -> Self {
        Self {
            file_prefix: "file://".to_string(),
            image_prefix: "image://".to_string(),
        }
    }
}

impl Default for ResolveFileReferences {
    fn default() -> Self {
        Self::new()
    }
}

impl Transform for ResolveFileReferences {
    fn name(&self) -> &str {
        "ResolveFileReferences"
    }

    fn apply(&self, messages: Vec<TransformMessage>) -> Vec<TransformMessage> {
        messages
            .into_iter()
            .map(|mut msg| {
                let mut new_content = String::new();
                for line in msg.content.lines() {
                    let trimmed = line.trim();
                    if trimmed.starts_with(&self.image_prefix) {
                        let path = trimmed.trim_start_matches(&self.image_prefix);
                        new_content.push_str(&format!("[Image: {}]", path));
                    } else if trimmed.starts_with(&self.file_prefix) {
                        let path = trimmed.trim_start_matches(&self.file_prefix);
                        new_content.push_str(&format!("[File: {}]", path));
                    } else {
                        new_content.push_str(line);
                    }
                    new_content.push('\n');
                }
                // Remove trailing newline if original didn't have one
                if !msg.content.ends_with('\n') && new_content.ends_with('\n') {
                    new_content.pop();
                }
                msg.content = new_content;
                msg
            })
            .collect()
    }
}

/// Filters messages by role.
#[derive(Debug, Clone)]
pub struct FilterByRole {
    /// Roles to keep. If empty, all messages pass through.
    pub keep_roles: Vec<String>,
    /// Roles to remove. Applied after keep_roles.
    pub remove_roles: Vec<String>,
}

impl FilterByRole {
    pub fn keep(roles: Vec<String>) -> Self {
        Self {
            keep_roles: roles,
            remove_roles: Vec::new(),
        }
    }

    pub fn remove(roles: Vec<String>) -> Self {
        Self {
            keep_roles: Vec::new(),
            remove_roles: roles,
        }
    }
}

impl Transform for FilterByRole {
    fn name(&self) -> &str {
        "FilterByRole"
    }

    fn apply(&self, messages: Vec<TransformMessage>) -> Vec<TransformMessage> {
        messages
            .into_iter()
            .filter(|m| {
                if !self.keep_roles.is_empty() && !self.keep_roles.contains(&m.role) {
                    return false;
                }
                if self.remove_roles.contains(&m.role) {
                    return false;
                }
                true
            })
            .collect()
    }
}

/// Filters messages by content type tag.
#[derive(Debug, Clone)]
pub struct FilterByContentType {
    pub keep_types: Vec<String>,
}

impl FilterByContentType {
    pub fn new(keep_types: Vec<String>) -> Self {
        Self { keep_types }
    }
}

impl Transform for FilterByContentType {
    fn name(&self) -> &str {
        "FilterByContentType"
    }

    fn apply(&self, messages: Vec<TransformMessage>) -> Vec<TransformMessage> {
        if self.keep_types.is_empty() {
            return messages;
        }
        messages
            .into_iter()
            .filter(|m| {
                // Messages without content_type always pass
                m.content_type
                    .as_ref()
                    .map_or(true, |ct| self.keep_types.contains(ct))
            })
            .collect()
    }
}

/// Enforces a maximum estimated token budget by dropping oldest non-system messages.
#[derive(Debug, Clone)]
pub struct TokenBudget {
    pub max_tokens: usize,
}

impl TokenBudget {
    pub fn new(max_tokens: usize) -> Self {
        Self { max_tokens }
    }
}

impl Transform for TokenBudget {
    fn name(&self) -> &str {
        "TokenBudget"
    }

    fn apply(&self, messages: Vec<TransformMessage>) -> Vec<TransformMessage> {
        // Keep system messages always; then greedily add from the end
        let system_msgs: Vec<TransformMessage> = messages
            .iter()
            .filter(|m| m.role == "system")
            .cloned()
            .collect();
        let non_system: Vec<TransformMessage> = messages
            .into_iter()
            .filter(|m| m.role != "system")
            .collect();

        let mut budget_used: usize = system_msgs.iter().map(|m| m.estimated_tokens()).sum();
        let mut kept: Vec<TransformMessage> = Vec::new();

        // Walk from the end (newest first)
        for msg in non_system.into_iter().rev() {
            let tokens = msg.estimated_tokens();
            if budget_used + tokens <= self.max_tokens {
                budget_used += tokens;
                kept.push(msg);
            }
        }
        kept.reverse();

        // Reconstruct: system messages first, then kept messages
        let mut result = system_msgs;
        result.extend(kept);
        result
    }
}

// ---------------------------------------------------------------------------
// Transformer pipeline
// ---------------------------------------------------------------------------

/// Chains multiple transforms together and applies them in order.
#[derive(Debug)]
pub struct MessageTransformer {
    transforms: Vec<Box<dyn Transform>>,
}

impl MessageTransformer {
    /// Create an empty transformer pipeline.
    pub fn new() -> Self {
        Self {
            transforms: Vec::new(),
        }
    }

    /// Add a transform to the end of the pipeline.
    pub fn add<T: Transform + 'static>(&mut self, transform: T) {
        self.transforms.push(Box::new(transform));
    }

    /// Number of transforms in the pipeline.
    pub fn len(&self) -> usize {
        self.transforms.len()
    }

    /// Whether the pipeline is empty.
    pub fn is_empty(&self) -> bool {
        self.transforms.is_empty()
    }

    /// Get the names of all transforms in order.
    pub fn transform_names(&self) -> Vec<&str> {
        self.transforms.iter().map(|t| t.name()).collect()
    }

    /// Apply all transforms in order.
    pub fn apply(&self, messages: Vec<TransformMessage>) -> Vec<TransformMessage> {
        let mut msgs = messages;
        for transform in &self.transforms {
            msgs = transform.apply(msgs);
        }
        msgs
    }

    /// Apply transforms and return intermediate results (for debugging).
    pub fn apply_debug(
        &self,
        messages: Vec<TransformMessage>,
    ) -> Vec<(String, Vec<TransformMessage>)> {
        let mut results = Vec::new();
        let mut msgs = messages;
        for transform in &self.transforms {
            msgs = transform.apply(msgs);
            results.push((transform.name().to_string(), msgs.clone()));
        }
        results
    }

    /// Compute total estimated tokens in a message list.
    pub fn total_estimated_tokens(messages: &[TransformMessage]) -> usize {
        messages.iter().map(|m| m.estimated_tokens()).sum()
    }
}

impl Default for MessageTransformer {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_messages() -> Vec<TransformMessage> {
        vec![
            TransformMessage::new("user", "Hello, can you help?", 0),
            TransformMessage::new("assistant", "Sure! What do you need?", 0),
            TransformMessage::new("user", "Read my config file", 1),
            TransformMessage::new("tool", "api_key=sk-abc123\nhost=localhost", 1),
            TransformMessage::new("assistant", "I see your config", 1),
            TransformMessage::new("user", "Now edit it", 2),
            TransformMessage::new("assistant", "Done editing", 2),
        ]
    }

    #[test]
    fn test_inject_system_reminder() {
        let transform = InjectSystemReminder::new("Remember: be helpful");
        let result = transform.apply(sample_messages());
        assert_eq!(result[0].role, "system");
        assert_eq!(result[0].content, "Remember: be helpful");
        assert_eq!(result.len(), 8);
    }

    #[test]
    fn test_add_tool_descriptions() {
        let transform = AddToolDescriptions::new(vec![
            ("Read".to_string(), "Read a file".to_string()),
            ("Edit".to_string(), "Edit a file".to_string()),
        ]);
        let result = transform.apply(sample_messages());
        assert_eq!(result[0].role, "system");
        assert!(result[0].content.contains("Available tools"));
        assert!(result[0].content.contains("Read"));
    }

    #[test]
    fn test_truncate_old_messages() {
        let transform = TruncateOldMessages::new(1);
        let result = transform.apply(sample_messages());
        assert!(result.iter().all(|m| m.turn >= 2));
        assert_eq!(result.len(), 2);
    }

    #[test]
    fn test_redact_sensitive_data() {
        let transform = RedactSensitiveData::with_defaults();
        let result = transform.apply(sample_messages());
        let tool_msg = result.iter().find(|m| m.role == "tool").unwrap();
        assert!(tool_msg.content.contains("[REDACTED]"));
        assert!(!tool_msg.content.contains("sk-abc123"));
        assert!(tool_msg.content.contains("host=localhost"));
    }

    #[test]
    fn test_limit_content_length() {
        let transform = LimitContentLength::new(10);
        let msgs = vec![TransformMessage::new("user", "This is a very long message", 0)];
        let result = transform.apply(msgs);
        assert!(result[0].content.len() < 30);
        assert!(result[0].content.contains("[truncated]"));
    }

    #[test]
    fn test_chained_transforms() {
        let mut transformer = MessageTransformer::new();
        transformer.add(InjectSystemReminder::new("Be safe"));
        transformer.add(RedactSensitiveData::with_defaults());

        let result = transformer.apply(sample_messages());
        assert_eq!(result[0].role, "system");
        assert_eq!(result[0].content, "Be safe");

        let tool_msg = result.iter().find(|m| m.role == "tool").unwrap();
        assert!(tool_msg.content.contains("[REDACTED]"));
    }

    #[test]
    fn test_empty_pipeline() {
        let transformer = MessageTransformer::new();
        assert!(transformer.is_empty());
        let result = transformer.apply(sample_messages());
        assert_eq!(result.len(), 7);
    }

    #[test]
    fn test_transform_names() {
        let mut transformer = MessageTransformer::new();
        transformer.add(InjectSystemReminder::new("x"));
        transformer.add(TruncateOldMessages::new(5));
        let names = transformer.transform_names();
        assert_eq!(names, vec!["InjectSystemReminder", "TruncateOldMessages"]);
    }

    #[test]
    fn test_apply_debug_returns_intermediates() {
        let mut transformer = MessageTransformer::new();
        transformer.add(InjectSystemReminder::new("reminder"));
        transformer.add(TruncateOldMessages::new(1));

        let results = transformer.apply_debug(sample_messages());
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].0, "InjectSystemReminder");
        assert_eq!(results[0].1.len(), 8);
        assert_eq!(results[1].0, "TruncateOldMessages");
        assert!(results[1].1.len() < 8);
    }

    #[test]
    fn test_truncate_keeps_system_messages() {
        let mut msgs = sample_messages();
        msgs.insert(0, TransformMessage::new("system", "system prompt", 0));
        let transform = TruncateOldMessages::new(1);
        let result = transform.apply(msgs);
        assert!(result
            .iter()
            .any(|m| m.role == "system" && m.content == "system prompt"));
    }

    #[test]
    fn test_redact_no_match_unchanged() {
        let transform = RedactSensitiveData::new(vec!["NOPE".to_string()], "[GONE]");
        let msgs = vec![TransformMessage::new("user", "normal message", 0)];
        let result = transform.apply(msgs);
        assert_eq!(result[0].content, "normal message");
    }

    #[test]
    fn test_add_tool_descriptions_empty() {
        let transform = AddToolDescriptions::new(vec![]);
        let msgs = sample_messages();
        let original_len = msgs.len();
        let result = transform.apply(msgs);
        assert_eq!(result.len(), original_len);
    }

    // --- New transform tests ---

    #[test]
    fn test_merge_consecutive_messages() {
        let msgs = vec![
            TransformMessage::new("user", "Hello", 0),
            TransformMessage::new("user", "World", 0),
            TransformMessage::new("assistant", "Hi!", 1),
            TransformMessage::new("assistant", "How can I help?", 1),
            TransformMessage::new("user", "Thanks", 2),
        ];
        let transform = MergeConsecutiveMessages::new();
        let result = transform.apply(msgs);
        assert_eq!(result.len(), 3);
        assert_eq!(result[0].content, "Hello\n\nWorld");
        assert_eq!(result[1].content, "Hi!\n\nHow can I help?");
        assert_eq!(result[2].content, "Thanks");
    }

    #[test]
    fn test_merge_with_custom_separator() {
        let msgs = vec![
            TransformMessage::new("user", "A", 0),
            TransformMessage::new("user", "B", 0),
        ];
        let transform = MergeConsecutiveMessages::with_separator(" | ");
        let result = transform.apply(msgs);
        assert_eq!(result[0].content, "A | B");
    }

    #[test]
    fn test_merge_empty_messages() {
        let transform = MergeConsecutiveMessages::new();
        let result = transform.apply(vec![]);
        assert!(result.is_empty());
    }

    #[test]
    fn test_merge_single_message() {
        let msgs = vec![TransformMessage::new("user", "only one", 0)];
        let transform = MergeConsecutiveMessages::new();
        let result = transform.apply(msgs);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].content, "only one");
    }

    #[test]
    fn test_summarize_tool_results() {
        let long_content = "x".repeat(500);
        let msgs = vec![
            TransformMessage::new("tool", long_content.clone(), 0),
            TransformMessage::new("user", "short message", 0),
        ];
        let transform = SummarizeToolResults::new(100);
        let result = transform.apply(msgs);
        assert!(result[0].content.len() < 500);
        assert!(result[0].content.contains("omitted"));
        // User message unchanged
        assert_eq!(result[1].content, "short message");
    }

    #[test]
    fn test_summarize_tool_results_short() {
        let msgs = vec![TransformMessage::new("tool", "short", 0)];
        let transform = SummarizeToolResults::new(100);
        let result = transform.apply(msgs);
        assert_eq!(result[0].content, "short");
    }

    #[test]
    fn test_summarize_respects_content_type() {
        let long_content = "y".repeat(500);
        let msgs = vec![
            TransformMessage::new("assistant", long_content.clone(), 0)
                .with_content_type("tool_result"),
        ];
        let transform = SummarizeToolResults::new(100);
        let result = transform.apply(msgs);
        assert!(result[0].content.contains("omitted"));
    }

    #[test]
    fn test_resolve_file_references() {
        let msgs = vec![TransformMessage::new(
            "user",
            "Look at this:\nfile:///home/user/code.rs\nAnd this image:\nimage:///tmp/screenshot.png",
            0,
        )];
        let transform = ResolveFileReferences::new();
        let result = transform.apply(msgs);
        assert!(result[0].content.contains("[File: /home/user/code.rs]"));
        assert!(result[0].content.contains("[Image: /tmp/screenshot.png]"));
        assert!(!result[0].content.contains("file://"));
    }

    #[test]
    fn test_resolve_no_references() {
        let msgs = vec![TransformMessage::new("user", "plain text only", 0)];
        let transform = ResolveFileReferences::new();
        let result = transform.apply(msgs);
        assert_eq!(result[0].content, "plain text only");
    }

    #[test]
    fn test_filter_by_role_keep() {
        let msgs = sample_messages();
        let transform = FilterByRole::keep(vec!["user".into()]);
        let result = transform.apply(msgs);
        assert!(result.iter().all(|m| m.role == "user"));
        assert_eq!(result.len(), 3);
    }

    #[test]
    fn test_filter_by_role_remove() {
        let msgs = sample_messages();
        let transform = FilterByRole::remove(vec!["tool".into()]);
        let result = transform.apply(msgs);
        assert!(!result.iter().any(|m| m.role == "tool"));
        assert_eq!(result.len(), 6);
    }

    #[test]
    fn test_filter_by_content_type() {
        let msgs = vec![
            TransformMessage::new("user", "hello", 0),
            TransformMessage::new("tool", "result", 0).with_content_type("tool_result"),
            TransformMessage::new("assistant", "ok", 0).with_content_type("text"),
        ];
        let transform = FilterByContentType::new(vec!["text".into()]);
        let result = transform.apply(msgs);
        // user (no content_type) passes, assistant (text) passes, tool (tool_result) removed
        assert_eq!(result.len(), 2);
    }

    #[test]
    fn test_filter_by_content_type_empty_keeps_all() {
        let msgs = sample_messages();
        let original_len = msgs.len();
        let transform = FilterByContentType::new(vec![]);
        let result = transform.apply(msgs);
        assert_eq!(result.len(), original_len);
    }

    #[test]
    fn test_token_budget() {
        // Create many messages that exceed the budget
        let msgs: Vec<TransformMessage> = (0..20)
            .map(|i| TransformMessage::new("user", format!("Message number {} with some words", i), i))
            .collect();
        let transform = TokenBudget::new(50);
        let result = transform.apply(msgs);
        let total: usize = result.iter().map(|m| m.estimated_tokens()).sum();
        assert!(total <= 50);
        // Should keep some messages
        assert!(!result.is_empty());
    }

    #[test]
    fn test_token_budget_keeps_system() {
        let msgs = vec![
            TransformMessage::new("system", "important system prompt", 0),
            TransformMessage::new("user", "hello", 1),
        ];
        let transform = TokenBudget::new(100);
        let result = transform.apply(msgs);
        assert!(result.iter().any(|m| m.role == "system"));
    }

    #[test]
    fn test_estimated_tokens() {
        let msg = TransformMessage::new("user", "one two three four", 0);
        let tokens = msg.estimated_tokens();
        // 4 words / 0.75 = ~5.33, ceil = 6
        assert_eq!(tokens, 6);
    }

    #[test]
    fn test_estimated_tokens_empty() {
        let msg = TransformMessage::new("user", "", 0);
        assert_eq!(msg.estimated_tokens(), 0);
    }

    #[test]
    fn test_total_estimated_tokens() {
        let msgs = vec![
            TransformMessage::new("user", "one two", 0),
            TransformMessage::new("assistant", "three four five", 0),
        ];
        let total = MessageTransformer::total_estimated_tokens(&msgs);
        assert!(total > 0);
    }

    #[test]
    fn test_extract_system_reminders() {
        let msgs = vec![
            TransformMessage::new("system", "reminder 1", 0),
            TransformMessage::new("user", "hello", 0),
            TransformMessage::new("system", "reminder 2", 0),
        ];
        let reminders = ExtractSystemReminders::extract(&msgs);
        assert_eq!(reminders.len(), 2);
        assert_eq!(reminders[0], "reminder 1");
        assert_eq!(reminders[1], "reminder 2");
    }

    #[test]
    fn test_extract_system_reminders_transform_noop() {
        let msgs = sample_messages();
        let original_len = msgs.len();
        let transform = ExtractSystemReminders::new();
        let result = transform.apply(msgs);
        assert_eq!(result.len(), original_len);
    }

    #[test]
    fn test_message_with_metadata() {
        let msg = TransformMessage::new("user", "hello", 0)
            .with_content_type("text")
            .with_metadata("source", "cli");
        assert_eq!(msg.content_type, Some("text".into()));
        assert_eq!(msg.metadata.len(), 1);
        assert_eq!(msg.metadata[0], ("source".into(), "cli".into()));
    }

    #[test]
    fn test_complex_pipeline() {
        let mut transformer = MessageTransformer::new();
        transformer.add(InjectSystemReminder::new("Be concise"));
        transformer.add(MergeConsecutiveMessages::new());
        transformer.add(RedactSensitiveData::with_defaults());
        transformer.add(LimitContentLength::new(200));

        let msgs = sample_messages();
        let result = transformer.apply(msgs);
        // System reminder injected
        assert_eq!(result[0].role, "system");
        // Sensitive data redacted
        let has_redacted = result.iter().any(|m| m.content.contains("[REDACTED]"));
        assert!(has_redacted);
    }
}
