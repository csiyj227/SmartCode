//! Fluent API for building LLM completion requests with validation and
//! per-model defaults.

use std::collections::HashMap;

use super::config::{get_model_info, max_output_for_model};
use super::types::{
    CompletionRequest, ContentBlock, Message, Role, SystemCacheBlocks, ToolDefinition,
};

/// Errors that can occur when building a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestBuildError {
    /// No model specified.
    MissingModel,
    /// No messages provided.
    EmptyMessages,
    /// Temperature out of range.
    InvalidTemperature(String),
    /// max_tokens exceeds model limit.
    MaxTokensExceeded { requested: u32, model_max: u32 },
    /// Messages contain invalid role sequences (e.g. two user messages in a row
    /// for Anthropic).
    InvalidRoleSequence(String),
}

impl std::fmt::Display for RequestBuildError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingModel => write!(f, "model is required"),
            Self::EmptyMessages => write!(f, "at least one message is required"),
            Self::InvalidTemperature(msg) => write!(f, "invalid temperature: {}", msg),
            Self::MaxTokensExceeded {
                requested,
                model_max,
            } => write!(
                f,
                "max_tokens {} exceeds model limit {}",
                requested, model_max
            ),
            Self::InvalidRoleSequence(msg) => write!(f, "invalid role sequence: {}", msg),
        }
    }
}

impl std::error::Error for RequestBuildError {}

/// Fluent builder for `CompletionRequest`.
pub struct RequestBuilder {
    model: Option<String>,
    system: Option<String>,
    messages: Vec<Message>,
    tools: Option<Vec<ToolDefinition>>,
    max_tokens: Option<u32>,
    temperature: Option<f32>,
    stream: bool,
    metadata: Option<HashMap<String, String>>,
    system_cache_blocks: Option<SystemCacheBlocks>,
    tool_choice: Option<serde_json::Value>,
    /// Whether to apply per-model defaults for max_tokens.
    apply_model_defaults: bool,
    /// Whether to validate role sequences.
    validate_roles: bool,
}

impl RequestBuilder {
    /// Create a new empty builder.
    pub fn new() -> Self {
        Self {
            model: None,
            system: None,
            messages: Vec::new(),
            tools: None,
            max_tokens: None,
            temperature: None,
            stream: false,
            metadata: None,
            system_cache_blocks: None,
            tool_choice: None,
            apply_model_defaults: true,
            validate_roles: true,
        }
    }

    /// Set the model ID.
    pub fn model(mut self, model: impl Into<String>) -> Self {
        self.model = Some(model.into());
        self
    }

    /// Set the system prompt.
    pub fn system(mut self, system: impl Into<String>) -> Self {
        self.system = Some(system.into());
        self
    }

    /// Set all messages at once.
    pub fn messages(mut self, messages: Vec<Message>) -> Self {
        self.messages = messages;
        self
    }

    /// Append a single user text message.
    pub fn user_message(mut self, text: impl Into<String>) -> Self {
        self.messages.push(Message {
            role: Role::User,
            content: vec![ContentBlock::Text { text: text.into() }],
            id: None,
            uuid: None,
            parent_uuid: None,
            is_meta: false,
        });
        self
    }

    /// Append a single assistant text message.
    pub fn assistant_message(mut self, text: impl Into<String>) -> Self {
        self.messages.push(Message {
            role: Role::Assistant,
            content: vec![ContentBlock::Text { text: text.into() }],
            id: None,
            uuid: None,
            parent_uuid: None,
            is_meta: false,
        });
        self
    }

    /// Set tool definitions.
    pub fn tools(mut self, tools: Vec<ToolDefinition>) -> Self {
        self.tools = if tools.is_empty() {
            None
        } else {
            Some(tools)
        };
        self
    }

    /// Set maximum output tokens.
    pub fn max_tokens(mut self, max_tokens: u32) -> Self {
        self.max_tokens = Some(max_tokens);
        self
    }

    /// Set sampling temperature.
    pub fn temperature(mut self, temperature: f32) -> Self {
        self.temperature = Some(temperature);
        self
    }

    /// Enable or disable streaming.
    pub fn stream(mut self, stream: bool) -> Self {
        self.stream = stream;
        self
    }

    /// Set metadata key-value pairs.
    pub fn metadata(mut self, metadata: HashMap<String, String>) -> Self {
        self.metadata = Some(metadata);
        self
    }

    /// Set system cache blocks for Anthropic prompt caching.
    pub fn system_cache_blocks(mut self, blocks: SystemCacheBlocks) -> Self {
        self.system_cache_blocks = Some(blocks);
        self
    }

    /// Set tool choice constraint.
    pub fn tool_choice(mut self, choice: serde_json::Value) -> Self {
        self.tool_choice = Some(choice);
        self
    }

    /// Disable automatic per-model default application.
    pub fn no_model_defaults(mut self) -> Self {
        self.apply_model_defaults = false;
        self
    }

    /// Disable role sequence validation.
    pub fn no_role_validation(mut self) -> Self {
        self.validate_roles = false;
        self
    }

    /// Validate and build the `CompletionRequest`.
    pub fn build(self) -> Result<CompletionRequest, RequestBuildError> {
        let model = self.model.ok_or(RequestBuildError::MissingModel)?;

        if self.messages.is_empty() {
            return Err(RequestBuildError::EmptyMessages);
        }

        // Validate temperature
        if let Some(t) = self.temperature {
            if !(0.0..=2.0).contains(&t) {
                return Err(RequestBuildError::InvalidTemperature(format!(
                    "{} is not in range [0.0, 2.0]",
                    t
                )));
            }
        }

        // Resolve max_tokens with model defaults
        let max_tokens = if let Some(mt) = self.max_tokens {
            mt
        } else if self.apply_model_defaults {
            max_output_for_model(&model)
        } else {
            8192 // global default
        };

        // Validate max_tokens against model limit
        if let Some(info) = get_model_info(&model) {
            if max_tokens > info.max_output_tokens {
                return Err(RequestBuildError::MaxTokensExceeded {
                    requested: max_tokens,
                    model_max: info.max_output_tokens,
                });
            }
        }

        // Validate role sequence
        if self.validate_roles && self.messages.len() >= 2 {
            for pair in self.messages.windows(2) {
                if pair[0].role == pair[1].role && pair[0].role != Role::User {
                    return Err(RequestBuildError::InvalidRoleSequence(format!(
                        "consecutive {:?} messages found",
                        pair[0].role
                    )));
                }
            }
        }

        Ok(CompletionRequest {
            model,
            messages: self.messages,
            system: self.system,
            max_tokens,
            temperature: self.temperature,
            tools: self.tools,
            tool_choice: self.tool_choice,
            stream: self.stream,
            metadata: self.metadata,
            system_cache_blocks: self.system_cache_blocks,
        })
    }
}

impl Default for RequestBuilder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn simple_user_msg(text: &str) -> Message {
        Message {
            role: Role::User,
            content: vec![ContentBlock::Text {
                text: text.to_string(),
            }],
            id: None,
            uuid: None,
            parent_uuid: None,
            is_meta: false,
        }
    }

    fn simple_assistant_msg(text: &str) -> Message {
        Message {
            role: Role::Assistant,
            content: vec![ContentBlock::Text {
                text: text.to_string(),
            }],
            id: None,
            uuid: None,
            parent_uuid: None,
            is_meta: false,
        }
    }

    #[test]
    fn test_build_minimal_request() {
        let req = RequestBuilder::new()
            .model("smartcode-sonnet-4-20250514")
            .user_message("hello")
            .build()
            .unwrap();
        assert_eq!(req.model, "smartcode-sonnet-4-20250514");
        assert_eq!(req.messages.len(), 1);
        // Should get model default max_tokens
        assert_eq!(req.max_tokens, 16_384);
    }

    #[test]
    fn test_build_missing_model() {
        let err = RequestBuilder::new()
            .user_message("hello")
            .build()
            .unwrap_err();
        assert_eq!(err, RequestBuildError::MissingModel);
    }

    #[test]
    fn test_build_empty_messages() {
        let err = RequestBuilder::new()
            .model("smartcode-sonnet-4-20250514")
            .build()
            .unwrap_err();
        assert_eq!(err, RequestBuildError::EmptyMessages);
    }

    #[test]
    fn test_build_invalid_temperature() {
        let err = RequestBuilder::new()
            .model("smartcode-sonnet-4-20250514")
            .user_message("hi")
            .temperature(3.0)
            .build()
            .unwrap_err();
        match err {
            RequestBuildError::InvalidTemperature(_) => {}
            _ => panic!("expected InvalidTemperature"),
        }
    }

    #[test]
    fn test_build_max_tokens_exceeded() {
        let err = RequestBuilder::new()
            .model("smartcode-sonnet-4-20250514")
            .user_message("hi")
            .max_tokens(999_999)
            .build()
            .unwrap_err();
        match err {
            RequestBuildError::MaxTokensExceeded { .. } => {}
            _ => panic!("expected MaxTokensExceeded"),
        }
    }

    #[test]
    fn test_build_fluent_chain() {
        let req = RequestBuilder::new()
            .model("gpt-4o")
            .system("You are helpful.")
            .user_message("What is 2+2?")
            .temperature(0.5)
            .max_tokens(1000)
            .stream(true)
            .build()
            .unwrap();
        assert_eq!(req.model, "gpt-4o");
        assert_eq!(req.system.as_deref(), Some("You are helpful."));
        assert_eq!(req.temperature, Some(0.5));
        assert_eq!(req.max_tokens, 1000);
        assert!(req.stream);
    }

    #[test]
    fn test_build_with_tools() {
        let tool = ToolDefinition {
            name: "bash".to_string(),
            description: "Run a command".to_string(),
            input_schema: serde_json::json!({"type": "object"}),
        };
        let req = RequestBuilder::new()
            .model("gpt-4o")
            .user_message("run ls")
            .tools(vec![tool])
            .build()
            .unwrap();
        assert!(req.tools.is_some());
        assert_eq!(req.tools.as_ref().unwrap().len(), 1);
    }

    #[test]
    fn test_build_consecutive_assistant_messages_rejected() {
        let msgs = vec![
            simple_user_msg("hi"),
            simple_assistant_msg("hello"),
            simple_assistant_msg("again"),
        ];
        let err = RequestBuilder::new()
            .model("gpt-4o")
            .messages(msgs)
            .build()
            .unwrap_err();
        match err {
            RequestBuildError::InvalidRoleSequence(_) => {}
            _ => panic!("expected InvalidRoleSequence"),
        }
    }

    #[test]
    fn test_build_no_role_validation() {
        let msgs = vec![simple_assistant_msg("a"), simple_assistant_msg("b")];
        let req = RequestBuilder::new()
            .model("gpt-4o")
            .no_model_defaults()
            .no_role_validation()
            .messages(msgs)
            .build()
            .unwrap();
        assert_eq!(req.messages.len(), 2);
    }

    #[test]
    fn test_build_unknown_model_defaults() {
        let req = RequestBuilder::new()
            .model("some-unknown-model")
            .user_message("hi")
            .build()
            .unwrap();
        // Unknown model gets fallback max_tokens of 8192
        assert_eq!(req.max_tokens, 8192);
    }
}
