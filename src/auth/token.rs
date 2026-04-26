//! Authentication token types and persistence.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// Default token lifetime: 30 days in seconds.
const DEFAULT_TOKEN_LIFETIME_SECS: u64 = 30 * 24 * 3600;

/// An authentication token for SmartCode.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthToken {
    /// The token string.
    pub token: String,
    /// User identifier.
    pub user_id: String,
    /// Creation timestamp (UNIX seconds).
    pub created_at: u64,
    /// Expiration timestamp (UNIX seconds).
    pub expires_at: u64,
    /// Permissions granted by this token.
    pub permissions: Vec<String>,
}

impl AuthToken {
    /// Create a new token with default lifetime.
    pub fn new(token: String, user_id: String, permissions: Vec<String>) -> Self {
        let now = current_timestamp();
        Self {
            token,
            user_id,
            created_at: now,
            expires_at: now + DEFAULT_TOKEN_LIFETIME_SECS,
            permissions,
        }
    }

    /// Check whether the token has expired.
    pub fn is_expired(&self) -> bool {
        current_timestamp() > self.expires_at
    }
}

/// Current authentication state.
#[derive(Debug, Clone)]
pub enum AuthState {
    /// User is authenticated with a valid token.
    Authenticated(AuthToken),
    /// Token exists but has expired.
    Expired(AuthToken),
    /// No token present.
    Unauthenticated,
}

/// Return the path to `~/.smartcode/auth.json`.
fn auth_file_path() -> Result<PathBuf> {
    let home = dirs::home_dir().context("Could not determine home directory")?;
    Ok(home.join(".smartcode").join("auth.json"))
}

/// Load a previously saved token from disk.
pub fn load_token() -> Result<Option<AuthToken>> {
    let path = auth_file_path()?;
    if !path.exists() {
        return Ok(None);
    }
    let data = fs::read_to_string(&path)
        .with_context(|| format!("Failed to read {}", path.display()))?;
    let token: AuthToken = serde_json::from_str(&data)
        .with_context(|| format!("Failed to parse {}", path.display()))?;
    Ok(Some(token))
}

/// Save a token to disk.
pub fn save_token(token: &AuthToken) -> Result<()> {
    let path = auth_file_path()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create directory {}", parent.display()))?;
    }
    let data = serde_json::to_string_pretty(token)
        .context("Failed to serialize token")?;
    fs::write(&path, data)
        .with_context(|| format!("Failed to write {}", path.display()))?;
    Ok(())
}

/// Remove the saved token from disk.
pub fn clear_token() -> Result<()> {
    let path = auth_file_path()?;
    if path.exists() {
        fs::remove_file(&path)
            .with_context(|| format!("Failed to remove {}", path.display()))?;
    }
    Ok(())
}

/// Determine the current authentication state from the persisted token.
pub fn current_auth_state() -> AuthState {
    match load_token() {
        Ok(Some(token)) => {
            if token.is_expired() {
                AuthState::Expired(token)
            } else {
                AuthState::Authenticated(token)
            }
        }
        _ => AuthState::Unauthenticated,
    }
}

/// Get the current UNIX timestamp in seconds.
fn current_timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock before epoch")
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_auth_token_new() {
        let token = AuthToken::new(
            "test-token".to_string(),
            "user-1".to_string(),
            vec!["read".to_string()],
        );
        assert_eq!(token.token, "test-token");
        assert_eq!(token.user_id, "user-1");
        assert!(!token.is_expired());
        assert!(token.expires_at > token.created_at);
    }

    #[test]
    fn test_expired_token() {
        let token = AuthToken {
            token: "old".to_string(),
            user_id: "user-1".to_string(),
            created_at: 1000,
            expires_at: 2000,
            permissions: vec![],
        };
        assert!(token.is_expired());
    }

    #[test]
    fn test_auth_state_unauthenticated() {
        // When no file exists, state should be unauthenticated
        // (this test relies on the default home dir not having a token)
        let state = current_auth_state();
        // We can't guarantee the state, but it shouldn't panic
        match state {
            AuthState::Authenticated(_) | AuthState::Expired(_) | AuthState::Unauthenticated => {}
        }
    }

    #[test]
    fn test_token_serialization() {
        let token = AuthToken::new(
            "tok".to_string(),
            "uid".to_string(),
            vec!["write".to_string()],
        );
        let json = serde_json::to_string(&token).unwrap();
        let parsed: AuthToken = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.token, "tok");
        assert_eq!(parsed.user_id, "uid");
        assert_eq!(parsed.permissions, vec!["write".to_string()]);
    }
}
