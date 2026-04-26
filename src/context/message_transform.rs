//! Message transformation pipeline for context assembly.
//!
//! Provides a `ContextTransform` trait and built-in transforms that can be
//! chained together via `TransformPipeline` to prepare messages before sending
//! them to the LLM.

use std::fmt;

/// A lightweight message representation used within the transform pipeline.
/// Decoupled from the LLM-specific `Message` type so transforms can operate
/// on any message-like data.
#[derive(Debug, Clone, PartialEq)]
pub struct TransformMessage {
    /// Role: "user", "assistant", "system", or "tool".
    pub role: String,
    /// Textual content of the message.
    pub content: String,
    /// Optional tool-use ID (for tool result messages).
    pub tool_use_id: Option<String>,
    /// Estimated token count (may be zero if not yet estimated).
    pub estimated_tokens: usize,
}

impl TransformMessage {
    pub fn new(role: &str, content: &str) -> Self {
        Self {
            role: role.to_string(),
            content: content.to_string(),
            tool_use_id: None,
            estimated_tokens: 0,
        }
    }

    pub fn with_tokens(mut self, tokens: usize) -> Self {
        self.estimated_tokens = tokens;
        self
    }

    pub fn with_tool_use_id(mut self, id: &str) -> Self {
        self.tool_use_id = Some(id.to_string());
        self
    }
}

/// Errors that can occur during message transformation.
#[derive(Debug, Clone, PartialEq)]
pub enum TransformError {
    /// The input message list is empty.
    EmptyInput,
    /// A transform-specific error with a description.
    Custom(String),
}

impl fmt::Display for TransformError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyInput => write!(f, "empty input message list"),
            Self::Custom(msg) => write!(f, "{}", msg),
        }
    }
}

/// Trait for a single transformation step in the pipeline.
pub trait ContextTransform: fmt::Debug {
    /// Transform a list of messages, returning the modified list.
    fn transform(
        &self,
        messages: Vec<TransformMessage>,
    ) -> Result<Vec<TransformMessage>, TransformError>;

    /// Human-readable name used for logging / debugging.
    fn name(&self) -> &str;
}

// ---------------------------------------------------------------------------
// Built-in transforms
// ---------------------------------------------------------------------------

/// Injects system reminder messages at regular intervals.
#[derive(Debug)]
pub struct InjectSystemReminders {
    /// The reminder text to inject.
    pub reminder: String,
    /// Insert a reminder every N messages.
    pub interval: usize,
}

impl InjectSystemReminders {
    pub fn new(reminder: &str, interval: usize) -> Self {
        Self {
            reminder: reminder.to_string(),
            interval: interval.max(1),
        }
    }
}

impl ContextTransform for InjectSystemReminders {
    fn transform(
        &self,
        messages: Vec<TransformMessage>,
    ) -> Result<Vec<TransformMessage>, TransformError> {
        if messages.is_empty() {
            return Ok(messages);
        }
        let mut out = Vec::with_capacity(messages.len() * 2);
        for (i, msg) in messages.into_iter().enumerate() {
            out.push(msg);
            // Insert reminder after every `interval` messages (1-indexed).
            if (i + 1) % self.interval == 0 {
                out.push(TransformMessage::new("system", &self.reminder));
            }
        }
        Ok(out)
    }

    fn name(&self) -> &str {
        "InjectSystemReminders"
    }
}

/// Ensures strict user/assistant role alternation by inserting placeholder
/// messages where the alternation is broken.
#[derive(Debug)]
pub struct EnforceRoleAlternation {
    /// Placeholder content used for injected filler messages.
    pub placeholder: String,
}

impl EnforceRoleAlternation {
    pub fn new(placeholder: &str) -> Self {
        Self {
            placeholder: placeholder.to_string(),
        }
    }
}

impl ContextTransform for EnforceRoleAlternation {
    fn transform(
        &self,
        messages: Vec<TransformMessage>,
    ) -> Result<Vec<TransformMessage>, TransformError> {
        if messages.is_empty() {
            return Ok(messages);
        }
        let mut out: Vec<TransformMessage> = Vec::with_capacity(messages.len());
        for msg in messages {
            if let Some(prev) = out.last() {
                // Only enforce alternation for user/assistant roles.
                if (prev.role == "user" && msg.role == "user")
                    || (prev.role == "assistant" && msg.role == "assistant")
                {
                    let filler_role = if msg.role == "user" {
                        "assistant"
                    } else {
                        "user"
                    };
                    out.push(TransformMessage::new(filler_role, &self.placeholder));
                }
            }
            out.push(msg);
        }
        Ok(out)
    }

    fn name(&self) -> &str {
        "EnforceRoleAlternation"
    }
}

/// Merges consecutive messages that share the same role into a single message.
#[derive(Debug)]
pub struct MergeAdjacentSameRole;

impl ContextTransform for MergeAdjacentSameRole {
    fn transform(
        &self,
        messages: Vec<TransformMessage>,
    ) -> Result<Vec<TransformMessage>, TransformError> {
        if messages.is_empty() {
            return Ok(messages);
        }
        let mut out: Vec<TransformMessage> = Vec::new();
        for msg in messages {
            if let Some(prev) = out.last_mut() {
                if prev.role == msg.role {
                    prev.content.push('\n');
                    prev.content.push_str(&msg.content);
                    prev.estimated_tokens += msg.estimated_tokens;
                    continue;
                }
            }
            out.push(msg);
        }
        Ok(out)
    }

    fn name(&self) -> &str {
        "MergeAdjacentSameRole"
    }
}

/// Injects a tool-descriptions block at the beginning of the message list.
#[derive(Debug)]
pub struct InjectToolDescriptions {
    /// Formatted tool description text.
    pub descriptions: String,
}

impl InjectToolDescriptions {
    pub fn new(descriptions: &str) -> Self {
        Self {
            descriptions: descriptions.to_string(),
        }
    }
}

impl ContextTransform for InjectToolDescriptions {
    fn transform(
        &self,
        messages: Vec<TransformMessage>,
    ) -> Result<Vec<TransformMessage>, TransformError> {
        let mut out = Vec::with_capacity(messages.len() + 1);
        out.push(TransformMessage::new("system", &self.descriptions));
        out.extend(messages);
        Ok(out)
    }

    fn name(&self) -> &str {
        "InjectToolDescriptions"
    }
}

// ---------------------------------------------------------------------------
// Pipeline
// ---------------------------------------------------------------------------

/// Chains multiple `ContextTransform` implementations and applies them in order.
#[derive(Debug)]
pub struct TransformPipeline {
    transforms: Vec<Box<dyn ContextTransform>>,
}

impl TransformPipeline {
    /// Create an empty pipeline.
    pub fn new() -> Self {
        Self {
            transforms: Vec::new(),
        }
    }

    /// Append a transform to the end of the pipeline.
    pub fn add(&mut self, t: Box<dyn ContextTransform>) -> &mut Self {
        self.transforms.push(t);
        self
    }

    /// Number of transforms in the pipeline.
    pub fn len(&self) -> usize {
        self.transforms.len()
    }

    /// Whether the pipeline has no transforms.
    pub fn is_empty(&self) -> bool {
        self.transforms.is_empty()
    }

    /// Run all transforms in sequence.
    pub fn run(
        &self,
        messages: Vec<TransformMessage>,
    ) -> Result<Vec<TransformMessage>, TransformError> {
        let mut current = messages;
        for t in &self.transforms {
            current = t.transform(current)?;
        }
        Ok(current)
    }
}

impl Default for TransformPipeline {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_messages() -> Vec<TransformMessage> {
        vec![
            TransformMessage::new("user", "Hello"),
            TransformMessage::new("assistant", "Hi there"),
            TransformMessage::new("user", "How are you?"),
            TransformMessage::new("assistant", "I'm fine"),
        ]
    }

    #[test]
    fn test_inject_system_reminders_every_two() {
        let t = InjectSystemReminders::new("Remember the rules", 2);
        let out = t.transform(sample_messages()).unwrap();
        // After index 1 and index 3 there should be reminders.
        assert_eq!(out.len(), 6);
        assert_eq!(out[2].role, "system");
        assert_eq!(out[2].content, "Remember the rules");
        assert_eq!(out[5].role, "system");
    }

    #[test]
    fn test_inject_system_reminders_empty_input() {
        let t = InjectSystemReminders::new("x", 3);
        let out = t.transform(vec![]).unwrap();
        assert!(out.is_empty());
    }

    #[test]
    fn test_enforce_role_alternation_consecutive_user() {
        let msgs = vec![
            TransformMessage::new("user", "a"),
            TransformMessage::new("user", "b"),
        ];
        let t = EnforceRoleAlternation::new("[placeholder]");
        let out = t.transform(msgs).unwrap();
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].role, "user");
        assert_eq!(out[1].role, "assistant");
        assert_eq!(out[1].content, "[placeholder]");
        assert_eq!(out[2].role, "user");
    }

    #[test]
    fn test_enforce_role_alternation_consecutive_assistant() {
        let msgs = vec![
            TransformMessage::new("assistant", "a"),
            TransformMessage::new("assistant", "b"),
        ];
        let t = EnforceRoleAlternation::new("...");
        let out = t.transform(msgs).unwrap();
        assert_eq!(out.len(), 3);
        assert_eq!(out[1].role, "user");
    }

    #[test]
    fn test_enforce_role_alternation_already_correct() {
        let msgs = sample_messages();
        let t = EnforceRoleAlternation::new("...");
        let out = t.transform(msgs.clone()).unwrap();
        assert_eq!(out.len(), msgs.len());
    }

    #[test]
    fn test_merge_adjacent_same_role() {
        let msgs = vec![
            TransformMessage::new("user", "Hello").with_tokens(5),
            TransformMessage::new("user", "World").with_tokens(3),
            TransformMessage::new("assistant", "Hi"),
        ];
        let t = MergeAdjacentSameRole;
        let out = t.transform(msgs).unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].content, "Hello\nWorld");
        assert_eq!(out[0].estimated_tokens, 8);
    }

    #[test]
    fn test_merge_adjacent_no_merge_needed() {
        let msgs = sample_messages();
        let t = MergeAdjacentSameRole;
        let out = t.transform(msgs.clone()).unwrap();
        assert_eq!(out.len(), msgs.len());
    }

    #[test]
    fn test_inject_tool_descriptions() {
        let t = InjectToolDescriptions::new("Tools: Bash, Read");
        let out = t.transform(sample_messages()).unwrap();
        assert_eq!(out.len(), 5);
        assert_eq!(out[0].role, "system");
        assert!(out[0].content.contains("Bash"));
    }

    #[test]
    fn test_pipeline_chains_transforms() {
        let mut pipeline = TransformPipeline::new();
        pipeline.add(Box::new(MergeAdjacentSameRole));
        pipeline.add(Box::new(InjectToolDescriptions::new("TOOLS")));
        assert_eq!(pipeline.len(), 2);

        let msgs = vec![
            TransformMessage::new("user", "a"),
            TransformMessage::new("user", "b"),
            TransformMessage::new("assistant", "c"),
        ];
        let out = pipeline.run(msgs).unwrap();
        // Merge reduces to 2, then tool inject adds 1 => 3
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].role, "system");
        assert_eq!(out[1].content, "a\nb");
    }

    #[test]
    fn test_pipeline_empty() {
        let pipeline = TransformPipeline::new();
        assert!(pipeline.is_empty());
        let out = pipeline.run(sample_messages()).unwrap();
        assert_eq!(out.len(), 4);
    }

    #[test]
    fn test_transform_message_builder() {
        let msg = TransformMessage::new("tool", "result")
            .with_tokens(42)
            .with_tool_use_id("id_123");
        assert_eq!(msg.estimated_tokens, 42);
        assert_eq!(msg.tool_use_id.as_deref(), Some("id_123"));
    }
}
