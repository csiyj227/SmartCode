use serde::{Deserialize, Serialize};

/// Messages sent from the client to the remote server.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type")]
pub enum RemoteMessage {
    /// Request to connect, optionally resuming an existing session.
    Connect {
        session_id: Option<String>,
        auth_token: String,
    },
    /// Submit a query for processing.
    Query {
        id: String,
        text: String,
    },
    /// Approve or deny a tool execution request.
    ToolApproval {
        id: String,
        approved: bool,
    },
    /// Disconnect cleanly from the server.
    Disconnect,
    /// Keep the connection alive.
    Heartbeat,
}

/// Responses sent from the remote server to the client.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type")]
pub enum RemoteResponse {
    /// Confirmation of a successful connection.
    Connected {
        session_id: String,
    },
    /// A chunk of streamed response content.
    StreamChunk {
        id: String,
        content: String,
        done: bool,
    },
    /// A request from the server to approve a tool execution.
    ToolRequest {
        id: String,
        tool_name: String,
        description: String,
    },
    /// An error response.
    Error {
        code: u32,
        message: String,
    },
    /// Acknowledgement of a heartbeat.
    HeartbeatAck,
}

/// Encodes a `RemoteMessage` as a JSON string.
pub fn encode_message(msg: &RemoteMessage) -> String {
    serde_json::to_string(msg).expect("RemoteMessage serialization should not fail")
}

/// Decodes a JSON string into a `RemoteResponse`.
pub fn decode_response(data: &str) -> anyhow::Result<RemoteResponse> {
    let response: RemoteResponse = serde_json::from_str(data)?;
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_encode_connect() {
        let msg = RemoteMessage::Connect {
            session_id: Some("sess-1".to_string()),
            auth_token: "tok-abc".to_string(),
        };
        let json = encode_message(&msg);
        assert!(json.contains("\"type\":\"Connect\""));
        assert!(json.contains("\"auth_token\":\"tok-abc\""));
    }

    #[test]
    fn test_encode_disconnect() {
        let msg = RemoteMessage::Disconnect;
        let json = encode_message(&msg);
        assert!(json.contains("\"type\":\"Disconnect\""));
    }

    #[test]
    fn test_encode_heartbeat() {
        let msg = RemoteMessage::Heartbeat;
        let json = encode_message(&msg);
        assert!(json.contains("\"type\":\"Heartbeat\""));
    }

    #[test]
    fn test_decode_connected_response() {
        let json = r#"{"type":"Connected","session_id":"sess-42"}"#;
        let resp = decode_response(json).unwrap();
        match resp {
            RemoteResponse::Connected { session_id } => {
                assert_eq!(session_id, "sess-42");
            }
            _ => panic!("expected Connected response"),
        }
    }

    #[test]
    fn test_decode_error_response() {
        let json = r#"{"type":"Error","code":401,"message":"Unauthorized"}"#;
        let resp = decode_response(json).unwrap();
        match resp {
            RemoteResponse::Error { code, message } => {
                assert_eq!(code, 401);
                assert_eq!(message, "Unauthorized");
            }
            _ => panic!("expected Error response"),
        }
    }

    #[test]
    fn test_roundtrip_query() {
        let msg = RemoteMessage::Query {
            id: "q-1".to_string(),
            text: "What is Rust?".to_string(),
        };
        let json = encode_message(&msg);
        let deserialized: RemoteMessage = serde_json::from_str(&json).unwrap();
        assert_eq!(msg, deserialized);
    }

    #[test]
    fn test_roundtrip_tool_approval() {
        let msg = RemoteMessage::ToolApproval {
            id: "t-1".to_string(),
            approved: true,
        };
        let json = encode_message(&msg);
        let deserialized: RemoteMessage = serde_json::from_str(&json).unwrap();
        assert_eq!(msg, deserialized);
    }

    #[test]
    fn test_decode_stream_chunk() {
        let json = r#"{"type":"StreamChunk","id":"c-1","content":"Hello","done":false}"#;
        let resp = decode_response(json).unwrap();
        match resp {
            RemoteResponse::StreamChunk { id, content, done } => {
                assert_eq!(id, "c-1");
                assert_eq!(content, "Hello");
                assert!(!done);
            }
            _ => panic!("expected StreamChunk response"),
        }
    }

    #[test]
    fn test_decode_invalid_json() {
        let result = decode_response("not json at all");
        assert!(result.is_err());
    }
}
