//! Auth CLI handler functions
//!
//! Orchestrates authentication flows: login, logout, status display,
//! and token refresh from the CLI layer.

use anyhow::{Context, Result};

use crate::auth::{
    AuthProvider, AuthState, LocalAuthProvider,
    token::current_auth_state,
};

/// Arguments for the login flow.
#[derive(Debug, Clone, Default)]
pub struct LoginArgs {
    /// If true, force a new login even if a valid token exists.
    pub force: bool,
}

/// Orchestrate the login flow: check existing auth, prompt, save token.
pub async fn handle_auth_login(args: LoginArgs) -> Result<()> {
    let mut provider = LocalAuthProvider::new();

    // Check for an existing valid token unless forced
    if !args.force {
        if provider.is_authenticated() {
            println!("Already authenticated. Use --force to re-authenticate.");
            return Ok(());
        }
    }

    let _token = provider
        .login()
        .await
        .context("Login flow failed")?;

    println!("Login successful.");
    Ok(())
}

/// Clear tokens and caches, logging the user out.
pub async fn handle_auth_logout() -> Result<()> {
    let mut provider = LocalAuthProvider::new();

    provider
        .logout()
        .await
        .context("Logout failed")?;

    println!("Logged out successfully.");
    Ok(())
}

/// Display the current authentication state (token info, profile, plan tier).
pub fn handle_auth_status() -> Result<()> {
    let provider = LocalAuthProvider::new();
    let state = current_auth_state();

    match state {
        AuthState::Authenticated(ref token) => {
            println!("Status: Authenticated");
            println!("User: {}", token.user_id);
            if let Some(profile) = provider.get_profile() {
                if let Some(ref email) = profile.email {
                    println!("Email: {}", email);
                }
                println!("Plan: {}", profile.plan_tier);
            }
        }
        AuthState::Expired(ref token) => {
            println!("Status: Expired");
            println!("User: {}", token.user_id);
            println!("Run `smartcode auth refresh` to refresh your token.");
        }
        AuthState::Unauthenticated => {
            println!("Status: Not authenticated");
            println!("Run `smartcode auth login` to authenticate.");
        }
    }

    Ok(())
}

/// Refresh the current authentication token.
pub async fn handle_auth_refresh() -> Result<()> {
    let mut provider = LocalAuthProvider::new();

    provider
        .refresh()
        .await
        .context("Token refresh failed")?;

    println!("Token refreshed successfully.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_login_args_default() {
        let args = LoginArgs::default();
        assert!(!args.force);
    }

    #[test]
    fn test_login_args_force() {
        let args = LoginArgs { force: true };
        assert!(args.force);
    }

    #[test]
    fn test_login_args_clone() {
        let args = LoginArgs { force: true };
        let cloned = args.clone();
        assert_eq!(cloned.force, args.force);
    }

    #[test]
    fn test_handle_auth_status_does_not_panic() {
        // Should not panic regardless of disk state
        let _ = handle_auth_status();
    }
}
