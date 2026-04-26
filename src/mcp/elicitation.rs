use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Handles elicitation requests from MCP servers.
///
/// Elicitation allows servers to request user input during tool execution,
/// for example to collect credentials, confirm actions, or open an auth URL.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElicitationRequest {
    /// Name of the server making the request.
    pub server_name: String,
    /// Human-readable message explaining what is needed.
    pub message: String,
    /// The interaction mode.
    pub mode: ElicitationMode,
    /// Optional JSON-Schema-like description of expected fields.
    pub requested_schema: Option<HashMap<String, serde_json::Value>>,
    /// Opaque identifier for correlating request/response pairs.
    pub elicitation_id: Option<String>,
}

/// How the elicitation should be presented to the user.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ElicitationMode {
    /// Structured form input.
    Form,
    /// Open a URL for browser-based auth.
    Url,
}

/// The user's response to an elicitation request.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElicitationResult {
    /// What the user decided to do.
    pub action: ElicitationAction,
    /// Field values if the user accepted and provided input.
    pub content: Option<HashMap<String, serde_json::Value>>,
}

/// Possible user actions in response to an elicitation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum ElicitationAction {
    /// User accepted and provided values.
    Accept,
    /// User explicitly cancelled.
    Cancel,
    /// User dismissed without responding.
    Dismiss,
}

/// Processes elicitation requests from MCP servers.
pub struct ElicitationHandler;

impl ElicitationHandler {
    pub fn new() -> Self {
        Self
    }

    /// Process an elicitation request and return the user's response.
    ///
    /// In CLI mode this would print the message and wait for input.
    /// In headless mode (current default) it auto-cancels.
    pub async fn handle(&self, _request: &ElicitationRequest) -> ElicitationResult {
        // Default: auto-cancel in headless / non-interactive mode
        ElicitationResult {
            action: ElicitationAction::Cancel,
            content: None,
        }
    }

    /// Validate a user response against the requested schema.
    ///
    /// Checks that all fields marked `"required": true` in the schema
    /// are present in the response map.
    pub fn validate_response(
        &self,
        response: &HashMap<String, serde_json::Value>,
        schema: &HashMap<String, serde_json::Value>,
    ) -> bool {
        for (key, schema_def) in schema {
            if let Some(required) = schema_def.get("required") {
                if required.as_bool().unwrap_or(false) && !response.contains_key(key) {
                    return false;
                }
            }
        }
        true
    }
}

impl Default for ElicitationHandler {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_elicitation_action_eq() {
        assert_eq!(ElicitationAction::Accept, ElicitationAction::Accept);
        assert_ne!(ElicitationAction::Accept, ElicitationAction::Cancel);
    }

    #[test]
    fn test_validate_response_passes_when_required_present() {
        let handler = ElicitationHandler::new();
        let mut schema = HashMap::new();
        schema.insert("token".to_string(), json!({"required": true, "type": "string"}));

        let mut response = HashMap::new();
        response.insert("token".to_string(), json!("abc123"));

        assert!(handler.validate_response(&response, &schema));
    }

    #[test]
    fn test_validate_response_fails_when_required_missing() {
        let handler = ElicitationHandler::new();
        let mut schema = HashMap::new();
        schema.insert("token".to_string(), json!({"required": true}));

        let response = HashMap::new();
        assert!(!handler.validate_response(&response, &schema));
    }

    #[test]
    fn test_validate_response_passes_when_optional_missing() {
        let handler = ElicitationHandler::new();
        let mut schema = HashMap::new();
        schema.insert("note".to_string(), json!({"required": false}));

        let response = HashMap::new();
        assert!(handler.validate_response(&response, &schema));
    }

    #[tokio::test]
    async fn test_handle_returns_cancel_by_default() {
        let handler = ElicitationHandler::new();
        let request = ElicitationRequest {
            server_name: "test-server".to_string(),
            message: "Please authenticate".to_string(),
            mode: ElicitationMode::Form,
            requested_schema: None,
            elicitation_id: Some("e1".to_string()),
        };
        let result = handler.handle(&request).await;
        assert_eq!(result.action, ElicitationAction::Cancel);
        assert!(result.content.is_none());
    }

    #[test]
    fn test_elicitation_request_serialization() {
        let request = ElicitationRequest {
            server_name: "srv".to_string(),
            message: "msg".to_string(),
            mode: ElicitationMode::Url,
            requested_schema: None,
            elicitation_id: None,
        };
        let json = serde_json::to_string(&request).unwrap();
        assert!(json.contains("srv"));
        assert!(json.contains("Url"));
    }

    #[test]
    fn test_default_impl() {
        let handler = ElicitationHandler::default();
        let schema = HashMap::new();
        let response = HashMap::new();
        assert!(handler.validate_response(&response, &schema));
    }
}
