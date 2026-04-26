//! Authentication provider trait and local implementation.

use anyhow::Result;
use async_trait::async_trait;
use uuid::Uuid;

use super::profile::UserProfile;
use super::token::{self, AuthToken};

/// Trait for authentication providers.
#[async_trait]
pub trait AuthProvider: Send + Sync {
    /// Authenticate and obtain a token.
    async fn login(&mut self) -> Result<AuthToken>;

    /// Log out and clear credentials.
    async fn logout(&mut self) -> Result<()>;

    /// Check whether the user is currently authenticated.
    fn is_authenticated(&self) -> bool;

    /// Refresh the current token.
    async fn refresh(&mut self) -> Result<AuthToken>;

    /// Return the current user profile, if authenticated.
    fn get_profile(&self) -> Option<&UserProfile>;
}

/// A local authentication provider that generates UUID-based tokens
/// and persists them to `~/.smartcode/auth.json`.
///
/// Also supports the `SMARTCODE_API_KEY` environment variable as an
/// override for token-based authentication.
pub struct LocalAuthProvider {
    token: Option<AuthToken>,
    profile: Option<UserProfile>,
}

impl LocalAuthProvider {
    /// Create a new provider, loading any existing token from disk.
    pub fn new() -> Self {
        let token = token::load_token().ok().flatten();
        let profile = token.as_ref().map(|t| UserProfile::local(&t.user_id));
        Self { token, profile }
    }

    /// Check whether the `SMARTCODE_API_KEY` env var is set.
    pub fn has_api_key() -> bool {
        std::env::var("SMARTCODE_API_KEY").is_ok()
    }

    /// Return the API key from the environment, if set.
    pub fn api_key() -> Option<String> {
        std::env::var("SMARTCODE_API_KEY").ok()
    }
}

impl Default for LocalAuthProvider {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl AuthProvider for LocalAuthProvider {
    async fn login(&mut self) -> Result<AuthToken> {
        // If SMARTCODE_API_KEY is set, use it directly.
        if let Some(api_key) = Self::api_key() {
            let user_id = format!("api-key-user-{}", &api_key[..8.min(api_key.len())]);
            let auth_token = AuthToken::new(
                api_key,
                user_id.clone(),
                vec!["read".to_string(), "write".to_string()],
            );
            token::save_token(&auth_token)?;
            self.profile = Some(UserProfile::local(&user_id));
            self.token = Some(auth_token.clone());
            return Ok(auth_token);
        }

        // Otherwise generate a local UUID token.
        let user_id = Uuid::new_v4().to_string();
        let token_str = Uuid::new_v4().to_string();
        let auth_token = AuthToken::new(
            token_str,
            user_id.clone(),
            vec!["read".to_string(), "write".to_string()],
        );
        token::save_token(&auth_token)?;
        self.profile = Some(UserProfile::local(&user_id));
        self.token = Some(auth_token.clone());
        Ok(auth_token)
    }

    async fn logout(&mut self) -> Result<()> {
        token::clear_token()?;
        self.token = None;
        self.profile = None;
        Ok(())
    }

    fn is_authenticated(&self) -> bool {
        match &self.token {
            Some(t) => !t.is_expired(),
            None => Self::has_api_key(),
        }
    }

    async fn refresh(&mut self) -> Result<AuthToken> {
        // For the local provider, refreshing simply generates a new token
        // while keeping the same user id.
        let user_id = self
            .token
            .as_ref()
            .map(|t| t.user_id.clone())
            .unwrap_or_else(|| Uuid::new_v4().to_string());

        let token_str = Uuid::new_v4().to_string();
        let auth_token = AuthToken::new(
            token_str,
            user_id.clone(),
            vec!["read".to_string(), "write".to_string()],
        );
        token::save_token(&auth_token)?;
        self.profile = Some(UserProfile::local(&user_id));
        self.token = Some(auth_token.clone());
        Ok(auth_token)
    }

    fn get_profile(&self) -> Option<&UserProfile> {
        self.profile.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_local_provider_new() {
        let provider = LocalAuthProvider::new();
        // May or may not be authenticated depending on disk state;
        // just ensure it doesn't panic.
        let _ = provider.is_authenticated();
    }

    #[tokio::test]
    async fn test_local_provider_login_logout() {
        let mut provider = LocalAuthProvider::new();
        let token = provider.login().await.unwrap();
        assert!(!token.token.is_empty());
        assert!(provider.is_authenticated());
        assert!(provider.get_profile().is_some());

        provider.logout().await.unwrap();
        assert!(provider.get_profile().is_none());
    }

    #[tokio::test]
    async fn test_local_provider_refresh() {
        let mut provider = LocalAuthProvider::new();
        let t1 = provider.login().await.unwrap();
        let t2 = provider.refresh().await.unwrap();
        assert_ne!(t1.token, t2.token);
        assert_eq!(t1.user_id, t2.user_id);
    }
}
