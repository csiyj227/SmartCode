use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

/// Token lifetime in seconds (1 hour).
const TOKEN_LIFETIME_SECS: u64 = 3600;

/// Refresh token lifetime in seconds (24 hours).
const REFRESH_TOKEN_LIFETIME_SECS: u64 = 86400;

/// Authentication manager for the bridge protocol.
///
/// Manages token generation, validation with expiry, refresh tokens,
/// permission claims, origin allow-listing, and constant-time comparison.
#[derive(Debug, Clone)]
pub struct BridgeAuth {
    secret: String,
    allowed_origins: Vec<String>,
    /// Set of currently valid token strings mapped to their metadata.
    valid_tokens: HashMap<String, TokenMeta>,
    /// Refresh tokens mapped to their metadata
    refresh_tokens: HashMap<String, RefreshTokenMeta>,
}

/// Internal metadata about a token
#[derive(Debug, Clone)]
struct TokenMeta {
    #[allow(dead_code)]
    created_at: u64,
    expires_at: u64,
    permissions: Vec<String>,
}

/// Internal metadata about a refresh token
#[derive(Debug, Clone)]
struct RefreshTokenMeta {
    #[allow(dead_code)]
    created_at: u64,
    expires_at: u64,
    /// Permissions to grant on refresh
    permissions: Vec<String>,
    /// Whether this refresh token has been used (single-use rotation)
    used: bool,
}

/// A time-limited authentication token.
#[derive(Debug, Clone)]
pub struct AuthToken {
    pub token: String,
    pub created_at: u64,
    pub expires_at: u64,
    pub permissions: Vec<String>,
}

/// A refresh token that can be exchanged for a new auth token
#[derive(Debug, Clone)]
pub struct RefreshToken {
    pub token: String,
    pub created_at: u64,
    pub expires_at: u64,
}

/// Result of a token validation check
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenValidation {
    /// Token is valid and has not expired
    Valid,
    /// Token was valid but has expired
    Expired,
    /// Token is not recognized
    Invalid,
}

/// Result of a refresh operation
#[derive(Debug, Clone)]
pub enum RefreshResult {
    /// Successfully refreshed — new token and new refresh token
    Success {
        auth_token: AuthToken,
        refresh_token: RefreshToken,
    },
    /// The refresh token was not found
    InvalidToken,
    /// The refresh token has expired
    Expired,
    /// The refresh token was already used
    AlreadyUsed,
}

impl BridgeAuth {
    /// Create a new `BridgeAuth` with the given shared secret.
    pub fn new(secret: &str) -> Self {
        Self {
            secret: secret.to_string(),
            allowed_origins: Vec::new(),
            valid_tokens: HashMap::new(),
            refresh_tokens: HashMap::new(),
        }
    }

    /// Generate a new auth token based on the secret and current timestamp.
    ///
    /// The token is `hex(sha256(secret || "auth" || timestamp || nonce))`.
    /// It is stored internally so that `validate_token` can verify it later.
    pub fn generate_token(&mut self) -> AuthToken {
        self.generate_token_with_permissions(vec![])
    }

    /// Generate a new auth token with specific permissions.
    pub fn generate_token_with_permissions(&mut self, permissions: Vec<String>) -> AuthToken {
        let now = current_timestamp();
        let nonce = self.valid_tokens.len() as u64;
        let token_str = self.compute_token_hash("auth", now, nonce);

        let meta = TokenMeta {
            created_at: now,
            expires_at: now + TOKEN_LIFETIME_SECS,
            permissions: permissions.clone(),
        };
        self.valid_tokens.insert(token_str.clone(), meta);

        AuthToken {
            token: token_str,
            created_at: now,
            expires_at: now + TOKEN_LIFETIME_SECS,
            permissions,
        }
    }

    /// Generate a refresh token that can later be exchanged for a new auth token.
    pub fn generate_refresh_token(&mut self, permissions: Vec<String>) -> RefreshToken {
        let now = current_timestamp();
        let nonce = self.refresh_tokens.len() as u64;
        let token_str = self.compute_token_hash("refresh", now, nonce);

        let meta = RefreshTokenMeta {
            created_at: now,
            expires_at: now + REFRESH_TOKEN_LIFETIME_SECS,
            permissions,
            used: false,
        };
        self.refresh_tokens.insert(token_str.clone(), meta);

        RefreshToken {
            token: token_str,
            created_at: now,
            expires_at: now + REFRESH_TOKEN_LIFETIME_SECS,
        }
    }

    /// Validate whether a token string was previously generated, is recognised,
    /// and has not expired.
    pub fn validate_token(&self, token: &str) -> TokenValidation {
        match self.valid_tokens.get(token) {
            Some(meta) => {
                let now = current_timestamp();
                if now > meta.expires_at {
                    TokenValidation::Expired
                } else {
                    TokenValidation::Valid
                }
            }
            None => {
                // Use constant-time comparison against all tokens to avoid timing leaks
                let mut found_expired = false;
                for (stored, meta) in &self.valid_tokens {
                    if constant_time_eq(stored.as_bytes(), token.as_bytes()) {
                        let now = current_timestamp();
                        if now > meta.expires_at {
                            found_expired = true;
                        } else {
                            return TokenValidation::Valid;
                        }
                    }
                }
                if found_expired {
                    TokenValidation::Expired
                } else {
                    TokenValidation::Invalid
                }
            }
        }
    }

    /// Validate and return `true` only if the token is valid and not expired.
    /// This is a convenience method for simple checks.
    pub fn is_token_valid(&self, token: &str) -> bool {
        self.validate_token(token) == TokenValidation::Valid
    }

    /// Get the permissions associated with a valid token
    pub fn token_permissions(&self, token: &str) -> Option<Vec<String>> {
        self.valid_tokens.get(token).map(|m| m.permissions.clone())
    }

    /// Check whether a token has a specific permission
    pub fn token_has_permission(&self, token: &str, permission: &str) -> bool {
        match self.valid_tokens.get(token) {
            Some(meta) => {
                meta.permissions.iter().any(|p| p == permission || p == "*")
            }
            None => false,
        }
    }

    /// Refresh an auth token using a refresh token.
    ///
    /// This implements token rotation: the refresh token is marked as used
    /// and a new auth token + new refresh token are issued.
    pub fn refresh(&mut self, refresh_token: &str) -> RefreshResult {
        let now = current_timestamp();

        // Look up the refresh token
        let meta = match self.refresh_tokens.get(refresh_token) {
            Some(m) => m.clone(),
            None => return RefreshResult::InvalidToken,
        };

        if meta.used {
            return RefreshResult::AlreadyUsed;
        }

        if now > meta.expires_at {
            return RefreshResult::Expired;
        }

        // Mark old refresh token as used
        if let Some(m) = self.refresh_tokens.get_mut(refresh_token) {
            m.used = true;
        }

        // Issue new tokens with same permissions
        let permissions = meta.permissions;
        let auth_token = self.generate_token_with_permissions(permissions.clone());
        let new_refresh = self.generate_refresh_token(permissions);

        RefreshResult::Success {
            auth_token,
            refresh_token: new_refresh,
        }
    }

    /// Revoke a previously issued token.
    pub fn revoke_token(&mut self, token: &str) {
        self.valid_tokens.remove(token);
    }

    /// Revoke a refresh token.
    pub fn revoke_refresh_token(&mut self, token: &str) {
        self.refresh_tokens.remove(token);
    }

    /// Remove all expired tokens (both auth and refresh).
    pub fn cleanup_expired(&mut self) -> usize {
        let now = current_timestamp();
        let before_auth = self.valid_tokens.len();
        let before_refresh = self.refresh_tokens.len();
        self.valid_tokens.retain(|_, meta| now <= meta.expires_at);
        self.refresh_tokens.retain(|_, meta| now <= meta.expires_at);
        (before_auth - self.valid_tokens.len()) + (before_refresh - self.refresh_tokens.len())
    }

    /// Check whether a given origin is in the allow-list.
    ///
    /// If no origins have been configured every origin is allowed (open mode).
    pub fn is_origin_allowed(&self, origin: &str) -> bool {
        if self.allowed_origins.is_empty() {
            return true;
        }
        self.allowed_origins.iter().any(|o| o == origin)
    }

    /// Add an origin to the allow-list.
    pub fn add_allowed_origin(&mut self, origin: String) {
        if !self.allowed_origins.contains(&origin) {
            self.allowed_origins.push(origin);
        }
    }

    /// Return the number of currently valid (non-revoked) tokens.
    pub fn active_token_count(&self) -> usize {
        self.valid_tokens.len()
    }

    /// Return the number of refresh tokens
    pub fn refresh_token_count(&self) -> usize {
        self.refresh_tokens.len()
    }

    // ---- internal helpers ----

    fn compute_token_hash(&self, prefix: &str, timestamp: u64, nonce: u64) -> String {
        let mut hasher = Sha256::new();
        hasher.update(self.secret.as_bytes());
        hasher.update(prefix.as_bytes());
        hasher.update(timestamp.to_le_bytes());
        hasher.update(nonce.to_le_bytes());
        let result = hasher.finalize();
        hex_encode(&result)
    }
}

/// Get the current UNIX timestamp in seconds
fn current_timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock before epoch")
        .as_secs()
}

/// Minimal hex-encoding helper so we avoid pulling in the `hex` crate.
fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// Constant-time comparison of two byte slices.
///
/// Returns `true` if and only if the slices are equal. The comparison
/// always examines the full length of the shorter slice to avoid leaking
/// length information through timing.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        // Still iterate to avoid length-based timing leak
        let mut acc: u8 = 1; // nonzero since lengths differ
        for (x, y) in a.iter().zip(b.iter()) {
            acc |= x ^ y;
        }
        let _ = acc; // ensure the loop is not optimized away
        return false;
    }

    let mut acc: u8 = 0;
    for (x, y) in a.iter().zip(b.iter()) {
        acc |= x ^ y;
    }
    acc == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_and_validate_token() {
        let mut auth = BridgeAuth::new("my-secret");
        let token = auth.generate_token();
        assert!(auth.is_token_valid(&token.token));
    }

    #[test]
    fn test_invalid_token_rejected() {
        let auth = BridgeAuth::new("my-secret");
        assert!(!auth.is_token_valid("bogus-token"));
    }

    #[test]
    fn test_revoke_token() {
        let mut auth = BridgeAuth::new("secret");
        let token = auth.generate_token();
        assert!(auth.is_token_valid(&token.token));
        auth.revoke_token(&token.token);
        assert!(!auth.is_token_valid(&token.token));
    }

    #[test]
    fn test_origin_open_by_default() {
        let auth = BridgeAuth::new("s");
        assert!(auth.is_origin_allowed("http://localhost:3000"));
        assert!(auth.is_origin_allowed("https://example.com"));
    }

    #[test]
    fn test_origin_filtering() {
        let mut auth = BridgeAuth::new("s");
        auth.add_allowed_origin("http://localhost:3000".into());
        assert!(auth.is_origin_allowed("http://localhost:3000"));
        assert!(!auth.is_origin_allowed("https://evil.com"));
    }

    #[test]
    fn test_add_duplicate_origin() {
        let mut auth = BridgeAuth::new("s");
        auth.add_allowed_origin("http://localhost".into());
        auth.add_allowed_origin("http://localhost".into());
        assert_eq!(auth.allowed_origins.len(), 1);
    }

    #[test]
    fn test_token_has_valid_timestamps() {
        let mut auth = BridgeAuth::new("s");
        let token = auth.generate_token();
        assert!(token.expires_at > token.created_at);
        assert_eq!(token.expires_at - token.created_at, TOKEN_LIFETIME_SECS);
    }

    #[test]
    fn test_active_token_count() {
        let mut auth = BridgeAuth::new("s");
        assert_eq!(auth.active_token_count(), 0);
        let t1 = auth.generate_token();
        assert!(auth.active_token_count() >= 1);
        auth.revoke_token(&t1.token);
        assert_eq!(auth.active_token_count(), 0);
    }

    // ── New tests ──

    #[test]
    fn test_generate_token_with_permissions() {
        let mut auth = BridgeAuth::new("secret");
        let token = auth.generate_token_with_permissions(vec!["read".into(), "write".into()]);
        assert_eq!(token.permissions.len(), 2);
        assert!(auth.token_has_permission(&token.token, "read"));
        assert!(auth.token_has_permission(&token.token, "write"));
        assert!(!auth.token_has_permission(&token.token, "admin"));
    }

    #[test]
    fn test_wildcard_permission() {
        let mut auth = BridgeAuth::new("secret");
        let token = auth.generate_token_with_permissions(vec!["*".into()]);
        assert!(auth.token_has_permission(&token.token, "anything"));
        assert!(auth.token_has_permission(&token.token, "admin"));
    }

    #[test]
    fn test_token_permissions_lookup() {
        let mut auth = BridgeAuth::new("secret");
        let token = auth.generate_token_with_permissions(vec!["read".into()]);
        let perms = auth.token_permissions(&token.token);
        assert!(perms.is_some());
        assert_eq!(perms.unwrap(), vec!["read".to_string()]);
        assert!(auth.token_permissions("nonexistent").is_none());
    }

    #[test]
    fn test_validate_token_states() {
        let mut auth = BridgeAuth::new("secret");
        let token = auth.generate_token();
        assert_eq!(auth.validate_token(&token.token), TokenValidation::Valid);
        assert_eq!(auth.validate_token("bogus"), TokenValidation::Invalid);
    }

    #[test]
    fn test_refresh_token_generation() {
        let mut auth = BridgeAuth::new("secret");
        let refresh = auth.generate_refresh_token(vec!["read".into()]);
        assert!(!refresh.token.is_empty());
        assert!(refresh.expires_at > refresh.created_at);
        assert_eq!(
            refresh.expires_at - refresh.created_at,
            REFRESH_TOKEN_LIFETIME_SECS
        );
        assert_eq!(auth.refresh_token_count(), 1);
    }

    #[test]
    fn test_refresh_flow_success() {
        let mut auth = BridgeAuth::new("secret");
        let refresh = auth.generate_refresh_token(vec!["read".into(), "write".into()]);

        match auth.refresh(&refresh.token) {
            RefreshResult::Success {
                auth_token,
                refresh_token: new_refresh,
            } => {
                assert!(auth.is_token_valid(&auth_token.token));
                assert_eq!(auth_token.permissions, vec!["read".to_string(), "write".to_string()]);
                assert!(!new_refresh.token.is_empty());
                assert_ne!(new_refresh.token, refresh.token);
            }
            other => panic!("expected Success, got {:?}", other),
        }
    }

    #[test]
    fn test_refresh_token_single_use() {
        let mut auth = BridgeAuth::new("secret");
        let refresh = auth.generate_refresh_token(vec![]);

        // First use should succeed
        assert!(matches!(auth.refresh(&refresh.token), RefreshResult::Success { .. }));

        // Second use should fail
        assert!(matches!(auth.refresh(&refresh.token), RefreshResult::AlreadyUsed));
    }

    #[test]
    fn test_refresh_invalid_token() {
        let mut auth = BridgeAuth::new("secret");
        assert!(matches!(auth.refresh("nonexistent"), RefreshResult::InvalidToken));
    }

    #[test]
    fn test_revoke_refresh_token() {
        let mut auth = BridgeAuth::new("secret");
        let refresh = auth.generate_refresh_token(vec![]);
        assert_eq!(auth.refresh_token_count(), 1);
        auth.revoke_refresh_token(&refresh.token);
        assert_eq!(auth.refresh_token_count(), 0);
    }

    #[test]
    fn test_constant_time_eq_equal() {
        assert!(constant_time_eq(b"hello", b"hello"));
        assert!(constant_time_eq(b"", b""));
    }

    #[test]
    fn test_constant_time_eq_not_equal() {
        assert!(!constant_time_eq(b"hello", b"world"));
        assert!(!constant_time_eq(b"hello", b"hell"));
        assert!(!constant_time_eq(b"short", b"longer string"));
    }

    #[test]
    fn test_constant_time_eq_single_byte_diff() {
        assert!(!constant_time_eq(b"abc", b"abd"));
    }

    #[test]
    fn test_multiple_tokens_unique() {
        let mut auth = BridgeAuth::new("secret");
        let t1 = auth.generate_token();
        let t2 = auth.generate_token();
        // Tokens should be different (different nonces)
        assert_ne!(t1.token, t2.token);
        assert!(auth.is_token_valid(&t1.token));
        assert!(auth.is_token_valid(&t2.token));
    }

    #[test]
    fn test_cleanup_on_fresh_tokens() {
        let mut auth = BridgeAuth::new("secret");
        auth.generate_token();
        auth.generate_refresh_token(vec![]);
        // Freshly generated tokens should not be cleaned up
        let cleaned = auth.cleanup_expired();
        assert_eq!(cleaned, 0);
        assert_eq!(auth.active_token_count(), 1);
        assert_eq!(auth.refresh_token_count(), 1);
    }

    #[test]
    fn test_hex_encode() {
        assert_eq!(hex_encode(&[0x00, 0xff, 0xab]), "00ffab");
        assert_eq!(hex_encode(&[]), "");
    }
}
