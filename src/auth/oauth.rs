//! OAuth2 flow skeleton with PKCE support.

use anyhow::Result;
use async_trait::async_trait;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::token::AuthToken;

/// Trait for OAuth2 authentication flows.
#[async_trait]
pub trait OAuthFlow: Send + Sync {
    /// Start the authentication flow and return the authorization URL.
    async fn start_auth(&self) -> Result<String>;

    /// Handle the OAuth callback with the authorization code.
    async fn handle_callback(&self, code: &str) -> Result<AuthToken>;

    /// Return the name of this OAuth provider (e.g. "github", "google").
    fn provider_name(&self) -> &str;
}

/// A PKCE (Proof Key for Code Exchange) challenge for OAuth2.
#[derive(Debug, Clone)]
pub struct PkceChallenge {
    /// The code verifier (random string).
    pub verifier: String,
    /// The code challenge (Base64-URL-encoded SHA256 of the verifier).
    pub challenge: String,
    /// The challenge method (always "S256").
    pub method: String,
}

impl PkceChallenge {
    /// Generate a new PKCE challenge pair.
    ///
    /// This is a stub implementation suitable for local development.
    /// A production implementation would use a cryptographically secure
    /// random generator with the full 43-128 character range.
    pub fn generate() -> Self {
        // Use two UUIDs concatenated for a sufficiently long verifier.
        let verifier = format!("{}{}", Uuid::new_v4(), Uuid::new_v4())
            .replace('-', "");

        // SHA256 hash of the verifier, Base64-URL encoded.
        let mut hasher = Sha256::new();
        hasher.update(verifier.as_bytes());
        let hash = hasher.finalize();
        let challenge = base64_url_encode(&hash);

        Self {
            verifier,
            challenge,
            method: "S256".to_string(),
        }
    }
}

/// Minimal Base64-URL encoding (no padding) for the PKCE challenge.
fn base64_url_encode(data: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pkce_generate() {
        let pkce = PkceChallenge::generate();
        assert!(!pkce.verifier.is_empty());
        assert!(!pkce.challenge.is_empty());
        assert_eq!(pkce.method, "S256");
    }

    #[test]
    fn test_pkce_unique() {
        let a = PkceChallenge::generate();
        let b = PkceChallenge::generate();
        assert_ne!(a.verifier, b.verifier);
        assert_ne!(a.challenge, b.challenge);
    }

    #[test]
    fn test_pkce_challenge_is_base64url() {
        let pkce = PkceChallenge::generate();
        // Base64-URL should not contain '+', '/', or '='
        assert!(!pkce.challenge.contains('+'));
        assert!(!pkce.challenge.contains('/'));
        assert!(!pkce.challenge.contains('='));
    }
}
