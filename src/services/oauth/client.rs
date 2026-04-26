//! OAuth client and token management
//!
//! Manages OAuth configuration, PKCE flow, token exchange/refresh/revocation,
//! secure file-based token storage, and multi-provider support.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

// ---------------------------------------------------------------------------
// PKCE
// ---------------------------------------------------------------------------

/// PKCE (Proof Key for Code Exchange) challenge pair.
#[derive(Debug, Clone)]
pub struct PkceChallenge {
    /// The code verifier (random high-entropy string).
    pub code_verifier: String,
    /// The code challenge (S256 hash of the verifier).
    pub code_challenge: String,
    /// Always "S256".
    pub code_challenge_method: String,
}

impl PkceChallenge {
    /// Generate a new PKCE challenge using a UUID-based verifier.
    pub fn generate() -> Self {
        // Use multiple UUIDs to get sufficient entropy (>= 43 chars)
        let verifier = format!("{}{}", uuid::Uuid::new_v4(), uuid::Uuid::new_v4())
            .replace('-', "");

        let mut hasher = Sha256::new();
        hasher.update(verifier.as_bytes());
        let hash = hasher.finalize();
        let challenge = base64_url_encode(&hash);

        Self {
            code_verifier: verifier,
            code_challenge: challenge,
            code_challenge_method: "S256".to_string(),
        }
    }

    /// Create from an existing verifier (for testing).
    pub fn from_verifier(verifier: &str) -> Self {
        let mut hasher = Sha256::new();
        hasher.update(verifier.as_bytes());
        let hash = hasher.finalize();
        let challenge = base64_url_encode(&hash);
        Self {
            code_verifier: verifier.to_string(),
            code_challenge: challenge,
            code_challenge_method: "S256".to_string(),
        }
    }
}

/// Base64 URL-safe encoding without padding.
fn base64_url_encode(input: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(input)
}

// ---------------------------------------------------------------------------
// Configuration
// ---------------------------------------------------------------------------

/// OAuth provider configuration.
#[derive(Debug, Clone)]
pub struct OAuthConfig {
    /// OAuth client identifier.
    pub client_id: String,
    /// Optional client secret (for confidential clients).
    pub client_secret: Option<String>,
    /// Authorization endpoint URL.
    pub auth_url: String,
    /// Token exchange endpoint URL.
    pub token_url: String,
    /// Token revocation endpoint URL (optional).
    pub revoke_url: Option<String>,
    /// Redirect URI for the OAuth callback.
    pub redirect_uri: String,
    /// Requested scopes.
    pub scopes: Vec<String>,
    /// Provider name (e.g. "github", "google", "custom").
    pub provider_name: String,
}

impl OAuthConfig {
    /// Create a new OAuth configuration (backward-compatible constructor).
    pub fn new(
        client_id: impl Into<String>,
        auth_url: impl Into<String>,
        token_url: impl Into<String>,
        redirect_uri: impl Into<String>,
        scopes: Vec<String>,
    ) -> Self {
        Self {
            client_id: client_id.into(),
            client_secret: None,
            auth_url: auth_url.into(),
            token_url: token_url.into(),
            revoke_url: None,
            redirect_uri: redirect_uri.into(),
            scopes,
            provider_name: "generic".to_string(),
        }
    }

    /// Set the provider name.
    pub fn with_provider_name(mut self, name: impl Into<String>) -> Self {
        self.provider_name = name.into();
        self
    }

    /// Set the client secret.
    pub fn with_client_secret(mut self, secret: impl Into<String>) -> Self {
        self.client_secret = Some(secret.into());
        self
    }

    /// Set the revocation endpoint.
    pub fn with_revoke_url(mut self, url: impl Into<String>) -> Self {
        self.revoke_url = Some(url.into());
        self
    }
}

// ---------------------------------------------------------------------------
// Token
// ---------------------------------------------------------------------------

/// An OAuth token with optional refresh capability.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct OAuthToken {
    /// The bearer access token.
    pub access_token: String,
    /// Optional refresh token for renewing access.
    pub refresh_token: Option<String>,
    /// Token expiry as a UNIX timestamp (seconds).
    pub expires_at: u64,
    /// Token type (typically "Bearer").
    pub token_type: String,
    /// Scopes granted by the server.
    #[serde(default)]
    pub scopes: Vec<String>,
}

impl OAuthToken {
    /// Check whether this token has expired.
    pub fn is_expired(&self) -> bool {
        now_secs() >= self.expires_at
    }

    /// Check whether this token will expire within the given number of seconds.
    pub fn expires_within(&self, seconds: u64) -> bool {
        now_secs() + seconds >= self.expires_at
    }

    /// Seconds remaining until expiry (0 if already expired).
    pub fn remaining_secs(&self) -> u64 {
        self.expires_at.saturating_sub(now_secs())
    }

    /// Create a token from a token-exchange response body.
    pub fn from_token_response(body: &serde_json::Value) -> Result<Self, String> {
        let access_token = body
            .get("access_token")
            .and_then(|v| v.as_str())
            .ok_or("missing access_token")?
            .to_string();

        let token_type = body
            .get("token_type")
            .and_then(|v| v.as_str())
            .unwrap_or("Bearer")
            .to_string();

        let refresh_token = body
            .get("refresh_token")
            .and_then(|v| v.as_str())
            .map(String::from);

        let expires_in = body
            .get("expires_in")
            .and_then(|v| v.as_u64())
            .unwrap_or(3600);

        let expires_at = now_secs() + expires_in;

        let scopes = body
            .get("scope")
            .and_then(|v| v.as_str())
            .map(|s| s.split_whitespace().map(String::from).collect())
            .unwrap_or_default();

        Ok(Self {
            access_token,
            refresh_token,
            expires_at,
            token_type,
            scopes,
        })
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

// ---------------------------------------------------------------------------
// Token storage
// ---------------------------------------------------------------------------

/// File-based secure token storage.
#[derive(Debug)]
pub struct TokenStorage {
    /// Directory where tokens are stored.
    base_dir: PathBuf,
}

impl TokenStorage {
    /// Create a new token storage rooted at the given directory.
    pub fn new(base_dir: impl Into<PathBuf>) -> Self {
        Self {
            base_dir: base_dir.into(),
        }
    }

    /// Default storage location (~/.config/smart-code/oauth/).
    pub fn default_location() -> Self {
        let dir = dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("smart-code")
            .join("oauth");
        Self::new(dir)
    }

    fn token_path(&self, provider: &str) -> PathBuf {
        self.base_dir.join(format!("{}.json", provider))
    }

    /// Save a token to disk with restricted permissions.
    pub fn save(&self, provider: &str, token: &OAuthToken) -> Result<(), String> {
        std::fs::create_dir_all(&self.base_dir)
            .map_err(|e| format!("cannot create token dir: {e}"))?;

        let path = self.token_path(provider);
        let json = serde_json::to_string_pretty(token)
            .map_err(|e| format!("serialize error: {e}"))?;

        let mut file = std::fs::File::create(&path)
            .map_err(|e| format!("cannot create token file: {e}"))?;

        // On Unix, set file permissions to 0600 (owner read/write only)
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let perms = std::fs::Permissions::from_mode(0o600);
            file.set_permissions(perms)
                .map_err(|e| format!("cannot set permissions: {e}"))?;
        }

        file.write_all(json.as_bytes())
            .map_err(|e| format!("write error: {e}"))?;

        Ok(())
    }

    /// Load a token from disk.
    pub fn load(&self, provider: &str) -> Result<OAuthToken, String> {
        let path = self.token_path(provider);
        let mut file = std::fs::File::open(&path)
            .map_err(|e| format!("cannot open token file: {e}"))?;
        let mut contents = String::new();
        file.read_to_string(&mut contents)
            .map_err(|e| format!("read error: {e}"))?;
        serde_json::from_str(&contents).map_err(|e| format!("deserialize error: {e}"))
    }

    /// Delete a stored token.
    pub fn delete(&self, provider: &str) -> Result<(), String> {
        let path = self.token_path(provider);
        if path.exists() {
            std::fs::remove_file(&path).map_err(|e| format!("remove error: {e}"))?;
        }
        Ok(())
    }

    /// List all stored provider names.
    pub fn list_providers(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(&self.base_dir) else {
            return Vec::new();
        };
        entries
            .filter_map(|e| e.ok())
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().to_string();
                name.strip_suffix(".json").map(String::from)
            })
            .collect()
    }

    /// Check if a token file exists for a provider.
    pub fn exists(&self, provider: &str) -> bool {
        self.token_path(provider).exists()
    }

    /// Return the storage base directory.
    pub fn base_dir(&self) -> &Path {
        &self.base_dir
    }
}

// ---------------------------------------------------------------------------
// Request builders (for token exchange, refresh, revocation)
// ---------------------------------------------------------------------------

/// Build the query parameters for a token exchange request.
pub fn build_token_exchange_params(
    config: &OAuthConfig,
    auth_code: &str,
    pkce_verifier: Option<&str>,
) -> HashMap<String, String> {
    let mut params = HashMap::new();
    params.insert("grant_type".into(), "authorization_code".into());
    params.insert("code".into(), auth_code.into());
    params.insert("redirect_uri".into(), config.redirect_uri.clone());
    params.insert("client_id".into(), config.client_id.clone());
    if let Some(secret) = &config.client_secret {
        params.insert("client_secret".into(), secret.clone());
    }
    if let Some(verifier) = pkce_verifier {
        params.insert("code_verifier".into(), verifier.into());
    }
    params
}

/// Build the query parameters for a token refresh request.
pub fn build_token_refresh_params(
    config: &OAuthConfig,
    refresh_token: &str,
) -> HashMap<String, String> {
    let mut params = HashMap::new();
    params.insert("grant_type".into(), "refresh_token".into());
    params.insert("refresh_token".into(), refresh_token.into());
    params.insert("client_id".into(), config.client_id.clone());
    if let Some(secret) = &config.client_secret {
        params.insert("client_secret".into(), secret.clone());
    }
    params
}

/// Build the query parameters for a token revocation request.
pub fn build_token_revoke_params(
    config: &OAuthConfig,
    token: &str,
    token_type_hint: Option<&str>,
) -> HashMap<String, String> {
    let mut params = HashMap::new();
    params.insert("token".into(), token.into());
    params.insert("client_id".into(), config.client_id.clone());
    if let Some(secret) = &config.client_secret {
        params.insert("client_secret".into(), secret.clone());
    }
    if let Some(hint) = token_type_hint {
        params.insert("token_type_hint".into(), hint.into());
    }
    params
}

// ---------------------------------------------------------------------------
// OAuth Client
// ---------------------------------------------------------------------------

/// OAuth client managing configuration and token state.
#[derive(Debug)]
pub struct OAuthClient {
    config: OAuthConfig,
    token: Option<OAuthToken>,
    pkce: Option<PkceChallenge>,
    storage: Option<TokenStorage>,
}

impl OAuthClient {
    /// Create a new OAuth client with the given configuration.
    pub fn new(config: OAuthConfig) -> Self {
        Self {
            config,
            token: None,
            pkce: None,
            storage: None,
        }
    }

    /// Attach a token storage backend.
    pub fn with_storage(mut self, storage: TokenStorage) -> Self {
        self.storage = Some(storage);
        self
    }

    /// Build the authorization URL with query parameters, including PKCE.
    pub fn build_auth_url(&mut self) -> String {
        let pkce = PkceChallenge::generate();
        let scopes = self.config.scopes.join(" ");
        let state = uuid::Uuid::new_v4().to_string();
        let url = format!(
            "{}?client_id={}&redirect_uri={}&scope={}&response_type=code&state={}&code_challenge={}&code_challenge_method={}",
            self.config.auth_url,
            self.config.client_id,
            self.config.redirect_uri,
            scopes,
            state,
            pkce.code_challenge,
            pkce.code_challenge_method,
        );
        self.pkce = Some(pkce);
        url
    }

    /// Build the authorization URL without PKCE (simpler flow).
    pub fn build_auth_url_simple(&self) -> String {
        let scopes = self.config.scopes.join(" ");
        format!(
            "{}?client_id={}&redirect_uri={}&scope={}&response_type=code",
            self.config.auth_url, self.config.client_id, self.config.redirect_uri, scopes,
        )
    }

    /// Build token exchange parameters from an authorization code.
    pub fn build_exchange_params(&self, auth_code: &str) -> HashMap<String, String> {
        let verifier = self.pkce.as_ref().map(|p| p.code_verifier.as_str());
        build_token_exchange_params(&self.config, auth_code, verifier)
    }

    /// Build token refresh parameters.
    pub fn build_refresh_params(&self) -> Option<HashMap<String, String>> {
        let rt = self.token.as_ref()?.refresh_token.as_deref()?;
        Some(build_token_refresh_params(&self.config, rt))
    }

    /// Build token revocation parameters.
    pub fn build_revoke_params(&self) -> Option<HashMap<String, String>> {
        let token = self.token.as_ref()?;
        Some(build_token_revoke_params(
            &self.config,
            &token.access_token,
            Some("access_token"),
        ))
    }

    /// Handle a token response body (from exchange or refresh).
    pub fn handle_token_response(&mut self, body: &serde_json::Value) -> Result<(), String> {
        let token = OAuthToken::from_token_response(body)?;
        if let Some(storage) = &self.storage {
            storage.save(&self.config.provider_name, &token)?;
        }
        self.token = Some(token);
        self.pkce = None; // PKCE is single-use
        Ok(())
    }

    /// Check whether the current token is present and not expired.
    pub fn is_token_valid(&self) -> bool {
        self.token.as_ref().map_or(false, |t| !t.is_expired())
    }

    /// Store a new token.
    pub fn set_token(&mut self, token: OAuthToken) {
        self.token = Some(token);
    }

    /// Clear the stored token (both in-memory and on disk).
    pub fn clear_token(&mut self) {
        self.token = None;
        if let Some(storage) = &self.storage {
            let _ = storage.delete(&self.config.provider_name);
        }
    }

    /// Check whether the token needs refreshing (expires within 5 minutes).
    pub fn needs_refresh(&self) -> bool {
        match &self.token {
            None => false,
            Some(t) => t.expires_within(300) && t.refresh_token.is_some(),
        }
    }

    /// Try to load a token from storage.
    pub fn load_from_storage(&mut self) -> Result<(), String> {
        let storage = self.storage.as_ref().ok_or("no storage configured")?;
        let token = storage.load(&self.config.provider_name)?;
        self.token = Some(token);
        Ok(())
    }

    /// Return a reference to the current token, if any.
    pub fn token(&self) -> Option<&OAuthToken> {
        self.token.as_ref()
    }

    /// Return a reference to the OAuth configuration.
    pub fn config(&self) -> &OAuthConfig {
        &self.config
    }

    /// Return the current PKCE challenge, if one has been generated.
    pub fn pkce(&self) -> Option<&PkceChallenge> {
        self.pkce.as_ref()
    }

    /// Return the authorization header value (e.g. "Bearer <token>").
    pub fn auth_header(&self) -> Option<String> {
        self.token
            .as_ref()
            .filter(|t| !t.is_expired())
            .map(|t| format!("{} {}", t.token_type, t.access_token))
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_config() -> OAuthConfig {
        OAuthConfig::new(
            "client-123",
            "https://auth.example.com/authorize",
            "https://auth.example.com/token",
            "http://localhost:8080/callback",
            vec!["read".into(), "write".into()],
        )
    }

    fn future_token(secs_from_now: u64) -> OAuthToken {
        OAuthToken {
            access_token: "access-abc".into(),
            refresh_token: Some("refresh-xyz".into()),
            expires_at: now_secs() + secs_from_now,
            token_type: "Bearer".into(),
            scopes: vec!["read".into()],
        }
    }

    #[test]
    fn test_build_auth_url_simple() {
        let client = OAuthClient::new(sample_config());
        let url = client.build_auth_url_simple();
        assert!(url.starts_with("https://auth.example.com/authorize?"));
        assert!(url.contains("client_id=client-123"));
        assert!(url.contains("redirect_uri=http://localhost:8080/callback"));
        assert!(url.contains("scope=read write"));
        assert!(url.contains("response_type=code"));
    }

    #[test]
    fn test_build_auth_url_with_pkce() {
        let mut client = OAuthClient::new(sample_config());
        let url = client.build_auth_url();
        assert!(url.contains("code_challenge="));
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains("state="));
        assert!(client.pkce().is_some());
    }

    #[test]
    fn test_no_token_is_invalid() {
        let client = OAuthClient::new(sample_config());
        assert!(!client.is_token_valid());
    }

    #[test]
    fn test_valid_token() {
        let mut client = OAuthClient::new(sample_config());
        client.set_token(future_token(3600));
        assert!(client.is_token_valid());
    }

    #[test]
    fn test_expired_token() {
        let mut client = OAuthClient::new(sample_config());
        client.set_token(OAuthToken {
            access_token: "old".into(),
            refresh_token: None,
            expires_at: 0,
            token_type: "Bearer".into(),
            scopes: vec![],
        });
        assert!(!client.is_token_valid());
    }

    #[test]
    fn test_clear_token() {
        let mut client = OAuthClient::new(sample_config());
        client.set_token(future_token(3600));
        assert!(client.token().is_some());
        client.clear_token();
        assert!(client.token().is_none());
        assert!(!client.is_token_valid());
    }

    #[test]
    fn test_needs_refresh_when_expiring_soon() {
        let mut client = OAuthClient::new(sample_config());
        client.set_token(future_token(60));
        assert!(client.needs_refresh());
    }

    #[test]
    fn test_no_refresh_without_refresh_token() {
        let mut client = OAuthClient::new(sample_config());
        client.set_token(OAuthToken {
            access_token: "a".into(),
            refresh_token: None,
            expires_at: now_secs() + 60,
            token_type: "Bearer".into(),
            scopes: vec![],
        });
        assert!(!client.needs_refresh());
    }

    #[test]
    fn test_no_refresh_when_token_is_fresh() {
        let mut client = OAuthClient::new(sample_config());
        client.set_token(future_token(7200));
        assert!(!client.needs_refresh());
    }

    #[test]
    fn test_pkce_challenge_generation() {
        let pkce = PkceChallenge::generate();
        assert!(!pkce.code_verifier.is_empty());
        assert!(!pkce.code_challenge.is_empty());
        assert_eq!(pkce.code_challenge_method, "S256");
        // Verifier and challenge must differ
        assert_ne!(pkce.code_verifier, pkce.code_challenge);
    }

    #[test]
    fn test_pkce_from_verifier_deterministic() {
        let a = PkceChallenge::from_verifier("test-verifier-123");
        let b = PkceChallenge::from_verifier("test-verifier-123");
        assert_eq!(a.code_challenge, b.code_challenge);
    }

    #[test]
    fn test_pkce_different_verifiers() {
        let a = PkceChallenge::from_verifier("verifier-a");
        let b = PkceChallenge::from_verifier("verifier-b");
        assert_ne!(a.code_challenge, b.code_challenge);
    }

    #[test]
    fn test_token_from_response() {
        let body = serde_json::json!({
            "access_token": "at_123",
            "token_type": "Bearer",
            "refresh_token": "rt_456",
            "expires_in": 3600,
            "scope": "read write"
        });
        let token = OAuthToken::from_token_response(&body).unwrap();
        assert_eq!(token.access_token, "at_123");
        assert_eq!(token.refresh_token, Some("rt_456".into()));
        assert_eq!(token.token_type, "Bearer");
        assert_eq!(token.scopes, vec!["read", "write"]);
        assert!(token.remaining_secs() > 3500);
    }

    #[test]
    fn test_token_from_response_minimal() {
        let body = serde_json::json!({
            "access_token": "at_min"
        });
        let token = OAuthToken::from_token_response(&body).unwrap();
        assert_eq!(token.access_token, "at_min");
        assert_eq!(token.token_type, "Bearer");
        assert!(token.refresh_token.is_none());
    }

    #[test]
    fn test_token_from_response_missing_access() {
        let body = serde_json::json!({ "token_type": "Bearer" });
        assert!(OAuthToken::from_token_response(&body).is_err());
    }

    #[test]
    fn test_build_exchange_params() {
        let mut client = OAuthClient::new(sample_config());
        client.build_auth_url(); // generates PKCE
        let params = client.build_exchange_params("code_abc");
        assert_eq!(params["grant_type"], "authorization_code");
        assert_eq!(params["code"], "code_abc");
        assert!(params.contains_key("code_verifier"));
        assert_eq!(params["client_id"], "client-123");
    }

    #[test]
    fn test_build_refresh_params() {
        let mut client = OAuthClient::new(sample_config());
        client.set_token(future_token(60));
        let params = client.build_refresh_params().unwrap();
        assert_eq!(params["grant_type"], "refresh_token");
        assert_eq!(params["refresh_token"], "refresh-xyz");
    }

    #[test]
    fn test_build_refresh_params_no_token() {
        let client = OAuthClient::new(sample_config());
        assert!(client.build_refresh_params().is_none());
    }

    #[test]
    fn test_build_revoke_params() {
        let mut client = OAuthClient::new(sample_config());
        client.set_token(future_token(3600));
        let params = client.build_revoke_params().unwrap();
        assert_eq!(params["token"], "access-abc");
        assert_eq!(params["token_type_hint"], "access_token");
    }

    #[test]
    fn test_handle_token_response() {
        let mut client = OAuthClient::new(sample_config());
        let body = serde_json::json!({
            "access_token": "new_at",
            "expires_in": 7200,
            "token_type": "Bearer"
        });
        client.handle_token_response(&body).unwrap();
        assert!(client.is_token_valid());
        assert_eq!(client.token().unwrap().access_token, "new_at");
    }

    #[test]
    fn test_auth_header() {
        let mut client = OAuthClient::new(sample_config());
        assert!(client.auth_header().is_none());
        client.set_token(future_token(3600));
        let header = client.auth_header().unwrap();
        assert_eq!(header, "Bearer access-abc");
    }

    #[test]
    fn test_auth_header_expired() {
        let mut client = OAuthClient::new(sample_config());
        client.set_token(OAuthToken {
            access_token: "old".into(),
            refresh_token: None,
            expires_at: 0,
            token_type: "Bearer".into(),
            scopes: vec![],
        });
        assert!(client.auth_header().is_none());
    }

    #[test]
    fn test_token_remaining_secs() {
        let token = future_token(100);
        let remaining = token.remaining_secs();
        assert!(remaining <= 100 && remaining >= 98);
    }

    #[test]
    fn test_token_remaining_secs_expired() {
        let token = OAuthToken {
            access_token: "x".into(),
            refresh_token: None,
            expires_at: 0,
            token_type: "Bearer".into(),
            scopes: vec![],
        };
        assert_eq!(token.remaining_secs(), 0);
    }

    #[test]
    fn test_config_with_provider_name() {
        let config = sample_config().with_provider_name("github");
        assert_eq!(config.provider_name, "github");
    }

    #[test]
    fn test_config_with_client_secret() {
        let config = sample_config().with_client_secret("s3cret");
        assert_eq!(config.client_secret, Some("s3cret".into()));
    }

    #[test]
    fn test_config_with_revoke_url() {
        let config = sample_config().with_revoke_url("https://auth.example.com/revoke");
        assert_eq!(
            config.revoke_url,
            Some("https://auth.example.com/revoke".into())
        );
    }

    #[test]
    fn test_token_storage_save_load_delete() {
        let dir = tempfile::tempdir().unwrap();
        let storage = TokenStorage::new(dir.path().join("tokens"));
        let token = future_token(3600);

        storage.save("test-provider", &token).unwrap();
        assert!(storage.exists("test-provider"));

        let loaded = storage.load("test-provider").unwrap();
        assert_eq!(loaded.access_token, "access-abc");

        let providers = storage.list_providers();
        assert!(providers.contains(&"test-provider".to_string()));

        storage.delete("test-provider").unwrap();
        assert!(!storage.exists("test-provider"));
    }

    #[test]
    fn test_token_storage_load_missing() {
        let dir = tempfile::tempdir().unwrap();
        let storage = TokenStorage::new(dir.path().join("tokens"));
        assert!(storage.load("nonexistent").is_err());
    }

    #[test]
    fn test_build_exchange_params_with_secret() {
        let config = sample_config().with_client_secret("mysecret");
        let params = build_token_exchange_params(&config, "code123", Some("verifier"));
        assert_eq!(params["client_secret"], "mysecret");
        assert_eq!(params["code_verifier"], "verifier");
    }

    #[test]
    fn test_build_refresh_params_fn() {
        let config = sample_config();
        let params = build_token_refresh_params(&config, "rt_abc");
        assert_eq!(params["grant_type"], "refresh_token");
        assert_eq!(params["refresh_token"], "rt_abc");
    }

    #[test]
    fn test_build_revoke_params_fn() {
        let config = sample_config();
        let params = build_token_revoke_params(&config, "at_xyz", Some("access_token"));
        assert_eq!(params["token"], "at_xyz");
        assert_eq!(params["token_type_hint"], "access_token");
    }
}
