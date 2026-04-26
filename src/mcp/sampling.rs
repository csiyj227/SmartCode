use serde::{Deserialize, Serialize};

/// A sampling request from an MCP server asking the host to generate text
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SamplingRequest {
    /// Conversation messages to send to the model
    pub messages: Vec<SamplingMessage>,
    /// Optional model selection preferences
    #[serde(rename = "modelPreferences", default)]
    pub model_preferences: Option<ModelPreferences>,
    /// Optional system prompt
    #[serde(rename = "systemPrompt", default)]
    pub system_prompt: Option<String>,
    /// Maximum tokens to generate
    #[serde(rename = "maxTokens")]
    pub max_tokens: u32,
    /// Sampling temperature
    #[serde(default)]
    pub temperature: Option<f64>,
    /// Stop sequences
    #[serde(rename = "stopSequences", default)]
    pub stop_sequences: Option<Vec<String>>,
}

/// A message in a sampling conversation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SamplingMessage {
    /// Role: "user" or "assistant"
    pub role: String,
    /// Message content
    pub content: SamplingContent,
}

/// Content within a sampling message
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum SamplingContent {
    /// Text content
    #[serde(rename = "text")]
    Text { text: String },
    /// Image content (base64-encoded)
    #[serde(rename = "image")]
    Image { data: String, mime_type: String },
}

/// Preferences for model selection
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelPreferences {
    /// Hints about which model(s) to use
    #[serde(default)]
    pub hints: Vec<ModelHint>,
    /// Priority for cost optimization (0.0 to 1.0)
    #[serde(rename = "costPriority", default)]
    pub cost_priority: Option<f64>,
    /// Priority for speed (0.0 to 1.0)
    #[serde(rename = "speedPriority", default)]
    pub speed_priority: Option<f64>,
    /// Priority for intelligence/quality (0.0 to 1.0)
    #[serde(rename = "intelligencePriority", default)]
    pub intelligence_priority: Option<f64>,
}

/// A hint about which model to prefer
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelHint {
    /// Model name pattern (e.g., "smartcode-3", "gpt-4")
    #[serde(default)]
    pub name: Option<String>,
}

/// Response from the host after completing a sampling request
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SamplingResponse {
    /// The model that was used
    pub model: String,
    /// Generated content
    pub content: SamplingContent,
    /// Why generation stopped (e.g., "endTurn", "maxTokens", "stopSequence")
    #[serde(rename = "stopReason", default)]
    pub stop_reason: Option<String>,
}

/// Policy governing whether sampling requests are permitted
#[derive(Debug, Clone)]
pub enum SamplingPolicy {
    /// Allow all sampling requests
    Allow,
    /// Deny all sampling requests
    Deny,
    /// Prompt the user for approval
    AskUser,
    /// Allow with a per-request token limit
    AllowWithLimits { max_tokens: u32 },
}

/// Manages sampling request policy and tracks usage
pub struct SamplingManager {
    /// Current sampling policy
    policy: SamplingPolicy,
    /// Total number of sampling requests processed
    request_count: u64,
    /// Total tokens generated across all requests
    total_tokens: u64,
}

impl SamplingManager {
    /// Create a new sampling manager with the given policy
    pub fn new(policy: SamplingPolicy) -> Self {
        Self {
            policy,
            request_count: 0,
            total_tokens: 0,
        }
    }

    /// Check whether a request should be allowed under the current policy
    pub fn should_allow(&self, request: &SamplingRequest) -> bool {
        match &self.policy {
            SamplingPolicy::Allow => true,
            SamplingPolicy::Deny => false,
            SamplingPolicy::AskUser => false, // caller must handle user prompt
            SamplingPolicy::AllowWithLimits { max_tokens } => {
                request.max_tokens <= *max_tokens
            }
        }
    }

    /// Record a completed sampling request
    pub fn record_request(&mut self, tokens: u64) {
        self.request_count += 1;
        self.total_tokens += tokens;
    }

    /// Get the total number of sampling requests processed
    pub fn request_count(&self) -> u64 {
        self.request_count
    }

    /// Get the total number of tokens generated
    pub fn total_tokens(&self) -> u64 {
        self.total_tokens
    }

    /// Update the sampling policy
    pub fn set_policy(&mut self, policy: SamplingPolicy) {
        self.policy = policy;
    }

    /// Validate a sampling request for structural correctness
    pub fn validate_request(&self, request: &SamplingRequest) -> anyhow::Result<()> {
        if request.messages.is_empty() {
            anyhow::bail!("sampling request must contain at least one message");
        }
        if request.max_tokens == 0 {
            anyhow::bail!("max_tokens must be greater than zero");
        }
        if let Some(temp) = request.temperature {
            if temp < 0.0 || temp > 2.0 {
                anyhow::bail!("temperature must be between 0.0 and 2.0, got {}", temp);
            }
        }
        for msg in &request.messages {
            if msg.role != "user" && msg.role != "assistant" {
                anyhow::bail!("invalid message role '{}', expected 'user' or 'assistant'", msg.role);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_request(max_tokens: u32) -> SamplingRequest {
        SamplingRequest {
            messages: vec![SamplingMessage {
                role: "user".to_string(),
                content: SamplingContent::Text {
                    text: "Hello".to_string(),
                },
            }],
            model_preferences: None,
            system_prompt: None,
            max_tokens,
            temperature: None,
            stop_sequences: None,
        }
    }

    #[test]
    fn test_allow_policy() {
        let mgr = SamplingManager::new(SamplingPolicy::Allow);
        assert!(mgr.should_allow(&sample_request(1000)));
    }

    #[test]
    fn test_deny_policy() {
        let mgr = SamplingManager::new(SamplingPolicy::Deny);
        assert!(!mgr.should_allow(&sample_request(1000)));
    }

    #[test]
    fn test_ask_user_policy() {
        let mgr = SamplingManager::new(SamplingPolicy::AskUser);
        assert!(!mgr.should_allow(&sample_request(1000)));
    }

    #[test]
    fn test_allow_with_limits_within() {
        let mgr = SamplingManager::new(SamplingPolicy::AllowWithLimits { max_tokens: 500 });
        assert!(mgr.should_allow(&sample_request(500)));
        assert!(mgr.should_allow(&sample_request(100)));
    }

    #[test]
    fn test_allow_with_limits_exceeded() {
        let mgr = SamplingManager::new(SamplingPolicy::AllowWithLimits { max_tokens: 500 });
        assert!(!mgr.should_allow(&sample_request(501)));
    }

    #[test]
    fn test_record_request_tracking() {
        let mut mgr = SamplingManager::new(SamplingPolicy::Allow);
        assert_eq!(mgr.request_count(), 0);
        assert_eq!(mgr.total_tokens(), 0);

        mgr.record_request(100);
        mgr.record_request(250);
        assert_eq!(mgr.request_count(), 2);
        assert_eq!(mgr.total_tokens(), 350);
    }

    #[test]
    fn test_set_policy() {
        let mut mgr = SamplingManager::new(SamplingPolicy::Allow);
        assert!(mgr.should_allow(&sample_request(1000)));
        mgr.set_policy(SamplingPolicy::Deny);
        assert!(!mgr.should_allow(&sample_request(1000)));
    }

    #[test]
    fn test_validate_request_valid() {
        let mgr = SamplingManager::new(SamplingPolicy::Allow);
        assert!(mgr.validate_request(&sample_request(100)).is_ok());
    }

    #[test]
    fn test_validate_request_empty_messages() {
        let mgr = SamplingManager::new(SamplingPolicy::Allow);
        let req = SamplingRequest {
            messages: vec![],
            model_preferences: None,
            system_prompt: None,
            max_tokens: 100,
            temperature: None,
            stop_sequences: None,
        };
        assert!(mgr.validate_request(&req).is_err());
    }

    #[test]
    fn test_validate_request_zero_tokens() {
        let mgr = SamplingManager::new(SamplingPolicy::Allow);
        assert!(mgr.validate_request(&sample_request(0)).is_err());
    }

    #[test]
    fn test_validate_request_bad_temperature() {
        let mgr = SamplingManager::new(SamplingPolicy::Allow);
        let mut req = sample_request(100);
        req.temperature = Some(3.0);
        assert!(mgr.validate_request(&req).is_err());
    }

    #[test]
    fn test_validate_request_invalid_role() {
        let mgr = SamplingManager::new(SamplingPolicy::Allow);
        let req = SamplingRequest {
            messages: vec![SamplingMessage {
                role: "system".to_string(),
                content: SamplingContent::Text {
                    text: "hi".to_string(),
                },
            }],
            model_preferences: None,
            system_prompt: None,
            max_tokens: 100,
            temperature: None,
            stop_sequences: None,
        };
        assert!(mgr.validate_request(&req).is_err());
    }

    #[test]
    fn test_sampling_request_serde_roundtrip() {
        let req = SamplingRequest {
            messages: vec![SamplingMessage {
                role: "user".to_string(),
                content: SamplingContent::Text {
                    text: "Explain Rust".to_string(),
                },
            }],
            model_preferences: Some(ModelPreferences {
                hints: vec![ModelHint {
                    name: Some("smartcode-3".to_string()),
                }],
                cost_priority: Some(0.3),
                speed_priority: Some(0.5),
                intelligence_priority: Some(0.8),
            }),
            system_prompt: Some("You are helpful.".to_string()),
            max_tokens: 1024,
            temperature: Some(0.7),
            stop_sequences: Some(vec!["END".to_string()]),
        };
        let json = serde_json::to_string(&req).unwrap();
        let de: SamplingRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(de.max_tokens, 1024);
        assert_eq!(de.messages.len(), 1);
        assert!(de.model_preferences.is_some());
    }

    #[test]
    fn test_sampling_response_serde() {
        let resp = SamplingResponse {
            model: "smartcode-3-sonnet".to_string(),
            content: SamplingContent::Text {
                text: "Hello!".to_string(),
            },
            stop_reason: Some("endTurn".to_string()),
        };
        let json = serde_json::to_value(&resp).unwrap();
        assert_eq!(json["model"], "smartcode-3-sonnet");
        assert_eq!(json["stopReason"], "endTurn");
    }

    #[test]
    fn test_sampling_content_image_variant() {
        let content = SamplingContent::Image {
            data: "iVBORw0KGgo=".to_string(),
            mime_type: "image/png".to_string(),
        };
        let json = serde_json::to_value(&content).unwrap();
        assert_eq!(json["type"], "image");
        assert_eq!(json["mime_type"], "image/png");
    }
}
