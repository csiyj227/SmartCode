//! Authentication cache for tokens, profiles, and capabilities.

use super::profile::UserProfile;
use super::token::AuthToken;

/// In-memory cache for authentication state.
///
/// Avoids repeated disk I/O and network calls by caching the current
/// token, profile, and capability list.
#[derive(Debug, Clone, Default)]
pub struct AuthCache {
    /// Cached auth token.
    token: Option<AuthToken>,
    /// Cached user profile.
    profile: Option<UserProfile>,
    /// Cached list of capabilities/features available to the user.
    capabilities: Option<Vec<String>>,
}

impl AuthCache {
    /// Create an empty cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// Get the cached token.
    pub fn token(&self) -> Option<&AuthToken> {
        self.token.as_ref()
    }

    /// Set the cached token.
    pub fn set_token(&mut self, token: AuthToken) {
        self.token = Some(token);
    }

    /// Get the cached profile.
    pub fn profile(&self) -> Option<&UserProfile> {
        self.profile.as_ref()
    }

    /// Set the cached profile.
    pub fn set_profile(&mut self, profile: UserProfile) {
        self.profile = Some(profile);
    }

    /// Get the cached capabilities.
    pub fn capabilities(&self) -> Option<&[String]> {
        self.capabilities.as_deref()
    }

    /// Set the cached capabilities.
    pub fn set_capabilities(&mut self, capabilities: Vec<String>) {
        self.capabilities = Some(capabilities);
    }

    /// Invalidate everything.
    pub fn invalidate(&mut self) {
        self.token = None;
        self.profile = None;
        self.capabilities = None;
    }

    /// Invalidate only the profile cache.
    pub fn invalidate_profile(&mut self) {
        self.profile = None;
    }

    /// Invalidate only the capabilities cache.
    pub fn invalidate_capabilities(&mut self) {
        self.capabilities = None;
    }

    /// Check whether the cache has a non-expired token.
    pub fn has_valid_token(&self) -> bool {
        self.token.as_ref().map_or(false, |t| !t.is_expired())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::token::AuthToken;

    #[test]
    fn test_cache_new_is_empty() {
        let cache = AuthCache::new();
        assert!(cache.token().is_none());
        assert!(cache.profile().is_none());
        assert!(cache.capabilities().is_none());
    }

    #[test]
    fn test_cache_set_and_get() {
        let mut cache = AuthCache::new();
        let token = AuthToken::new("t".into(), "u".into(), vec![]);
        cache.set_token(token);
        assert!(cache.token().is_some());
        assert!(cache.has_valid_token());

        let profile = UserProfile::local("u");
        cache.set_profile(profile);
        assert!(cache.profile().is_some());

        cache.set_capabilities(vec!["code".into()]);
        assert_eq!(cache.capabilities().unwrap().len(), 1);
    }

    #[test]
    fn test_cache_invalidate() {
        let mut cache = AuthCache::new();
        cache.set_token(AuthToken::new("t".into(), "u".into(), vec![]));
        cache.set_profile(UserProfile::local("u"));
        cache.set_capabilities(vec!["x".into()]);

        cache.invalidate();
        assert!(cache.token().is_none());
        assert!(cache.profile().is_none());
        assert!(cache.capabilities().is_none());
    }

    #[test]
    fn test_cache_invalidate_profile_only() {
        let mut cache = AuthCache::new();
        cache.set_token(AuthToken::new("t".into(), "u".into(), vec![]));
        cache.set_profile(UserProfile::local("u"));

        cache.invalidate_profile();
        assert!(cache.token().is_some());
        assert!(cache.profile().is_none());
    }

    #[test]
    fn test_cache_invalidate_capabilities_only() {
        let mut cache = AuthCache::new();
        cache.set_capabilities(vec!["x".into()]);

        cache.invalidate_capabilities();
        assert!(cache.capabilities().is_none());
    }
}
