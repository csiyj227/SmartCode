use serde::{Deserialize, Serialize};

/// Messages sent from an IDE or external tool to the bridge.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BridgeMessage {
    Query {
        id: String,
        text: String,
        #[serde(default)]
        context: Option<serde_json::Value>,
    },
    ToolCall {
        id: String,
        tool_name: String,
        #[serde(default)]
        params: serde_json::Value,
    },
    Cancel {
        id: String,
    },
    Ping,
    StatusRequest,
}

/// Events sent from the bridge back to the caller.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BridgeEvent {
    Response {
        id: String,
        content: String,
        done: bool,
    },
    ToolResult {
        id: String,
        result: serde_json::Value,
        #[serde(default)]
        error: Option<String>,
    },
    Status {
        model: String,
        cost: f64,
        tokens: u64,
        active_tools: Vec<String>,
    },
    Pong,
    Error {
        #[serde(default)]
        id: Option<String>,
        code: u32,
        message: String,
    },
}

/// Protocol metadata for version negotiation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BridgeProtocol {
    pub version: String,
}

impl BridgeProtocol {
    pub fn current() -> Self {
        Self {
            version: "1.0".to_string(),
        }
    }
}

impl BridgeMessage {
    /// Returns the message id if the variant carries one.
    pub fn message_id(&self) -> Option<&str> {
        match self {
            BridgeMessage::Query { id, .. } => Some(id),
            BridgeMessage::ToolCall { id, .. } => Some(id),
            BridgeMessage::Cancel { id } => Some(id),
            BridgeMessage::Ping => None,
            BridgeMessage::StatusRequest => None,
        }
    }

    /// Serialize to a `serde_json::Value`.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::to_value(self).expect("BridgeMessage should always serialize")
    }

    /// Deserialize from a `serde_json::Value`.
    pub fn from_json(value: &serde_json::Value) -> anyhow::Result<Self> {
        let msg: BridgeMessage = serde_json::from_value(value.clone())?;
        Ok(msg)
    }
}

impl BridgeEvent {
    /// Serialize to a `serde_json::Value`.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::to_value(self).expect("BridgeEvent should always serialize")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_query_roundtrip() {
        let msg = BridgeMessage::Query {
            id: "q1".into(),
            text: "hello".into(),
            context: None,
        };
        let json = msg.to_json();
        let restored = BridgeMessage::from_json(&json).unwrap();
        assert_eq!(restored.message_id(), Some("q1"));
    }

    #[test]
    fn test_tool_call_roundtrip() {
        let msg = BridgeMessage::ToolCall {
            id: "t1".into(),
            tool_name: "read_file".into(),
            params: serde_json::json!({"path": "/tmp/x"}),
        };
        let json = msg.to_json();
        let restored = BridgeMessage::from_json(&json).unwrap();
        assert_eq!(restored.message_id(), Some("t1"));
    }

    #[test]
    fn test_cancel_roundtrip() {
        let msg = BridgeMessage::Cancel { id: "c1".into() };
        let json = msg.to_json();
        let restored = BridgeMessage::from_json(&json).unwrap();
        assert_eq!(restored.message_id(), Some("c1"));
    }

    #[test]
    fn test_ping_roundtrip() {
        let msg = BridgeMessage::Ping;
        let json = msg.to_json();
        let restored = BridgeMessage::from_json(&json).unwrap();
        assert!(restored.message_id().is_none());
    }

    #[test]
    fn test_status_request_roundtrip() {
        let msg = BridgeMessage::StatusRequest;
        let json = msg.to_json();
        let restored = BridgeMessage::from_json(&json).unwrap();
        assert!(restored.message_id().is_none());
    }

    #[test]
    fn test_response_event_json() {
        let evt = BridgeEvent::Response {
            id: "r1".into(),
            content: "result text".into(),
            done: true,
        };
        let json = evt.to_json();
        assert_eq!(json["type"], "response");
        assert_eq!(json["done"], true);
    }

    #[test]
    fn test_error_event_json() {
        let evt = BridgeEvent::Error {
            id: Some("e1".into()),
            code: 404,
            message: "not found".into(),
        };
        let json = evt.to_json();
        assert_eq!(json["code"], 404);
    }

    #[test]
    fn test_pong_event_json() {
        let evt = BridgeEvent::Pong;
        let json = evt.to_json();
        assert_eq!(json["type"], "pong");
    }

    #[test]
    fn test_tool_result_event_json() {
        let evt = BridgeEvent::ToolResult {
            id: "tr1".into(),
            result: serde_json::json!({"ok": true}),
            error: None,
        };
        let json = evt.to_json();
        assert_eq!(json["type"], "tool_result");
        assert_eq!(json["error"], serde_json::Value::Null);
    }

    #[test]
    fn test_status_event_json() {
        let evt = BridgeEvent::Status {
            model: "smartcode-3".into(),
            cost: 0.05,
            tokens: 1200,
            active_tools: vec!["bash".into(), "read".into()],
        };
        let json = evt.to_json();
        assert_eq!(json["type"], "status");
        assert_eq!(json["tokens"], 1200);
    }

    #[test]
    fn test_from_json_invalid() {
        let bad = serde_json::json!({"type": "unknown_variant"});
        assert!(BridgeMessage::from_json(&bad).is_err());
    }

    #[test]
    fn test_bridge_protocol() {
        let proto = BridgeProtocol::current();
        assert_eq!(proto.version, "1.0");
    }
}
