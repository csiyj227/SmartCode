//! User profile types.

use serde::{Deserialize, Serialize};

/// User profile information.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserProfile {
    /// Unique user identifier.
    pub id: String,
    /// Display name.
    pub name: Option<String>,
    /// Email address.
    pub email: Option<String>,
    /// Subscription plan tier.
    pub plan_tier: PlanTier,
    /// Organization name (if applicable).
    pub organization: Option<String>,
}

impl UserProfile {
    /// Create a minimal local profile.
    pub fn local(id: &str) -> Self {
        Self {
            id: id.to_string(),
            name: None,
            email: None,
            plan_tier: PlanTier::default(),
            organization: None,
        }
    }
}

/// Subscription plan tier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlanTier {
    Free,
    Pro,
    Team,
    Enterprise,
    Max,
}

impl Default for PlanTier {
    fn default() -> Self {
        PlanTier::Free
    }
}

impl std::fmt::Display for PlanTier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PlanTier::Free => write!(f, "Free"),
            PlanTier::Pro => write!(f, "Pro"),
            PlanTier::Team => write!(f, "Team"),
            PlanTier::Enterprise => write!(f, "Enterprise"),
            PlanTier::Max => write!(f, "Max"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_plan_tier() {
        assert_eq!(PlanTier::default(), PlanTier::Free);
    }

    #[test]
    fn test_local_profile() {
        let profile = UserProfile::local("user-123");
        assert_eq!(profile.id, "user-123");
        assert!(profile.name.is_none());
        assert_eq!(profile.plan_tier, PlanTier::Free);
    }

    #[test]
    fn test_plan_tier_display() {
        assert_eq!(format!("{}", PlanTier::Pro), "Pro");
        assert_eq!(format!("{}", PlanTier::Max), "Max");
    }
}
