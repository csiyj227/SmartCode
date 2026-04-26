use std::path::Path;

use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// TransportType
// ---------------------------------------------------------------------------

/// The kind of transport the bridge should use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransportType {
    Stdio,
    WebSocket,
    Http,
}

impl std::fmt::Display for TransportType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TransportType::Stdio => write!(f, "stdio"),
            TransportType::WebSocket => write!(f, "websocket"),
            TransportType::Http => write!(f, "http"),
        }
    }
}

// ---------------------------------------------------------------------------
// BridgeConfig
// ---------------------------------------------------------------------------

/// Persistent configuration for the bridge subsystem.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BridgeConfig {
    /// Whether the bridge is enabled at all.
    pub enabled: bool,
    /// Which transport mechanism to use.
    pub transport: TransportType,
    /// Optional port for network-based transports.
    pub port: Option<u16>,
    /// Whether clients must authenticate before using the bridge.
    pub auth_required: bool,
    /// Shared secret used for authentication (if enabled).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth_secret: Option<String>,
    /// Origins that are allowed to connect.
    #[serde(default)]
    pub allowed_origins: Vec<String>,
    /// Maximum number of concurrent sessions.
    pub max_sessions: usize,
    /// How many seconds a session can be idle before being reaped.
    pub idle_timeout_secs: u64,
    /// Internal buffer size in bytes.
    pub buffer_size: usize,
}

impl Default for BridgeConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            transport: TransportType::Stdio,
            port: None,
            auth_required: false,
            auth_secret: None,
            allowed_origins: Vec::new(),
            max_sessions: 8,
            idle_timeout_secs: 300,
            buffer_size: 8192,
        }
    }
}

impl BridgeConfig {
    /// Load configuration from a TOML file.
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let content = std::fs::read_to_string(path)?;
        let config: BridgeConfig = toml::from_str(&content)?;
        Ok(config)
    }

    /// Save configuration to a TOML file.
    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        let content = toml::to_string_pretty(self)?;
        std::fs::write(path, content)?;
        Ok(())
    }

    /// Validate the configuration and return a list of problems (empty if
    /// valid).
    pub fn validate(&self) -> Vec<String> {
        let mut errors = Vec::new();

        if self.auth_required && self.auth_secret.is_none() {
            errors.push("auth_required is true but no auth_secret is set".into());
        }

        if matches!(self.transport, TransportType::WebSocket | TransportType::Http)
            && self.port.is_none()
        {
            errors.push(format!(
                "transport '{}' requires a port to be configured",
                self.transport
            ));
        }

        if self.max_sessions == 0 {
            errors.push("max_sessions must be at least 1".into());
        }

        if self.buffer_size == 0 {
            errors.push("buffer_size must be greater than 0".into());
        }

        if self.idle_timeout_secs == 0 {
            errors.push("idle_timeout_secs must be greater than 0".into());
        }

        errors
    }

    /// Convenience: returns `true` when `validate()` produces no errors.
    pub fn is_valid(&self) -> bool {
        self.validate().is_empty()
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::NamedTempFile;

    #[test]
    fn test_default_config_is_valid() {
        let config = BridgeConfig::default();
        assert!(config.is_valid());
    }

    #[test]
    fn test_auth_required_without_secret_is_invalid() {
        let mut config = BridgeConfig::default();
        config.auth_required = true;
        config.auth_secret = None;
        let errors = config.validate();
        assert!(!errors.is_empty());
        assert!(errors[0].contains("auth_secret"));
    }

    #[test]
    fn test_websocket_without_port_is_invalid() {
        let mut config = BridgeConfig::default();
        config.transport = TransportType::WebSocket;
        config.port = None;
        assert!(!config.is_valid());
    }

    #[test]
    fn test_save_and_load_roundtrip() {
        let config = BridgeConfig {
            enabled: true,
            transport: TransportType::WebSocket,
            port: Some(9100),
            auth_required: true,
            auth_secret: Some("my-secret".into()),
            allowed_origins: vec!["http://localhost:3000".into()],
            max_sessions: 16,
            idle_timeout_secs: 600,
            buffer_size: 4096,
        };

        let tmp = NamedTempFile::new().unwrap();
        config.save(tmp.path()).unwrap();

        let loaded = BridgeConfig::load(tmp.path()).unwrap();
        assert_eq!(loaded.enabled, config.enabled);
        assert_eq!(loaded.transport, config.transport);
        assert_eq!(loaded.port, config.port);
        assert_eq!(loaded.auth_secret, config.auth_secret);
        assert_eq!(loaded.max_sessions, config.max_sessions);
    }

    #[test]
    fn test_load_nonexistent_file_fails() {
        let result = BridgeConfig::load(Path::new("/tmp/nonexistent_bridge_cfg_xyz.toml"));
        assert!(result.is_err());
    }

    #[test]
    fn test_transport_type_display() {
        assert_eq!(TransportType::Stdio.to_string(), "stdio");
        assert_eq!(TransportType::WebSocket.to_string(), "websocket");
        assert_eq!(TransportType::Http.to_string(), "http");
    }

    #[test]
    fn test_zero_max_sessions_is_invalid() {
        let mut config = BridgeConfig::default();
        config.max_sessions = 0;
        assert!(!config.is_valid());
    }
}
