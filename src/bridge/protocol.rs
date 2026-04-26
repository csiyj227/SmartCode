use std::fmt;

use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// ProtocolVersion
// ---------------------------------------------------------------------------

/// Semantic version for the bridge protocol.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProtocolVersion {
    pub major: u8,
    pub minor: u8,
    pub patch: u8,
}

impl ProtocolVersion {
    pub fn new(major: u8, minor: u8, patch: u8) -> Self {
        Self {
            major,
            minor,
            patch,
        }
    }

    /// The current protocol version shipped with this build.
    pub fn current() -> Self {
        Self::new(1, 0, 0)
    }

    /// Two versions are compatible if they share the same major version.
    pub fn is_compatible(&self, other: &ProtocolVersion) -> bool {
        self.major == other.major
    }
}

impl fmt::Display for ProtocolVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

// ---------------------------------------------------------------------------
// Capability
// ---------------------------------------------------------------------------

/// Optional capabilities that a bridge client or server can advertise during
/// the handshake.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    Query,
    ToolCall,
    Streaming,
    FileAccess,
    SessionManagement,
    Authentication,
}

impl fmt::Display for Capability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Capability::Query => write!(f, "query"),
            Capability::ToolCall => write!(f, "tool_call"),
            Capability::Streaming => write!(f, "streaming"),
            Capability::FileAccess => write!(f, "file_access"),
            Capability::SessionManagement => write!(f, "session_management"),
            Capability::Authentication => write!(f, "authentication"),
        }
    }
}

// ---------------------------------------------------------------------------
// Handshake / HandshakeResponse
// ---------------------------------------------------------------------------

/// Sent by the client when first connecting to negotiate capabilities.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Handshake {
    pub version: ProtocolVersion,
    pub capabilities: Vec<Capability>,
    pub client_name: String,
    pub client_version: String,
}

/// The server's reply to a `Handshake`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HandshakeResponse {
    /// Whether the server accepted the connection.
    pub accepted: bool,
    /// The server's own protocol version.
    pub server_version: ProtocolVersion,
    /// The intersection of client-requested and server-supported capabilities.
    pub supported_capabilities: Vec<Capability>,
    /// A unique session id assigned by the server.
    pub session_id: String,
}

// ---------------------------------------------------------------------------
// Negotiation helpers
// ---------------------------------------------------------------------------

/// Given the capabilities requested by the client and those offered by the
/// server, return the intersection (order preserved from `client`).
pub fn negotiate_capabilities(
    client: &[Capability],
    server: &[Capability],
) -> Vec<Capability> {
    client
        .iter()
        .filter(|c| server.contains(c))
        .copied()
        .collect()
}

/// Check whether a client version is compatible with the server version.
pub fn is_compatible(client: &ProtocolVersion, server: &ProtocolVersion) -> bool {
    client.is_compatible(server)
}

/// Format a `ProtocolVersion` as a string (convenience wrapper).
pub fn format_version(version: &ProtocolVersion) -> String {
    version.to_string()
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_protocol_version_display() {
        let v = ProtocolVersion::new(1, 2, 3);
        assert_eq!(format_version(&v), "1.2.3");
    }

    #[test]
    fn test_protocol_version_compatible_same_major() {
        let a = ProtocolVersion::new(1, 0, 0);
        let b = ProtocolVersion::new(1, 5, 2);
        assert!(is_compatible(&a, &b));
    }

    #[test]
    fn test_protocol_version_incompatible_different_major() {
        let a = ProtocolVersion::new(1, 0, 0);
        let b = ProtocolVersion::new(2, 0, 0);
        assert!(!is_compatible(&a, &b));
    }

    #[test]
    fn test_negotiate_capabilities_intersection() {
        let client = vec![Capability::Query, Capability::Streaming, Capability::FileAccess];
        let server = vec![Capability::Query, Capability::ToolCall, Capability::FileAccess];
        let result = negotiate_capabilities(&client, &server);
        assert_eq!(result, vec![Capability::Query, Capability::FileAccess]);
    }

    #[test]
    fn test_negotiate_capabilities_empty() {
        let client = vec![Capability::Streaming];
        let server = vec![Capability::Authentication];
        let result = negotiate_capabilities(&client, &server);
        assert!(result.is_empty());
    }

    #[test]
    fn test_handshake_roundtrip_json() {
        let handshake = Handshake {
            version: ProtocolVersion::current(),
            capabilities: vec![Capability::Query, Capability::ToolCall],
            client_name: "vscode".to_string(),
            client_version: "1.0.0".to_string(),
        };
        let json = serde_json::to_string(&handshake).unwrap();
        let restored: Handshake = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.version, handshake.version);
        assert_eq!(restored.capabilities.len(), 2);
        assert_eq!(restored.client_name, "vscode");
    }

    #[test]
    fn test_handshake_response_json() {
        let response = HandshakeResponse {
            accepted: true,
            server_version: ProtocolVersion::current(),
            supported_capabilities: vec![Capability::Query],
            session_id: "sess-123".to_string(),
        };
        let json = serde_json::to_value(&response).unwrap();
        assert_eq!(json["accepted"], true);
        assert_eq!(json["session_id"], "sess-123");
    }

    #[test]
    fn test_capability_display() {
        assert_eq!(Capability::Query.to_string(), "query");
        assert_eq!(Capability::SessionManagement.to_string(), "session_management");
    }
}
