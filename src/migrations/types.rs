//! Migration type definitions
//!
//! Core types used by the migration system: records, statuses, directions.

use std::path::Path;

/// Migration trait — implemented by each versioned migration.
pub trait Migration: Send + Sync {
    /// Target version string (e.g. "0.1.0")
    fn version(&self) -> &str;
    /// Human-readable description
    fn description(&self) -> &str;
    /// Execute the forward migration
    fn migrate(&self, config_dir: &Path) -> anyhow::Result<()>;
}

/// A persistent record of an applied (or failed) migration.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MigrationRecord {
    /// Version that was migrated to
    pub version: String,
    /// Timestamp when the migration was applied (Unix seconds as string)
    pub applied_at: String,
    /// Description of the migration
    pub description: String,
    /// Checksum for integrity verification
    pub checksum: String,
    /// Whether the migration succeeded or failed
    pub status: MigrationStatus,
}

impl MigrationRecord {
    /// Create a new migration record with Applied status.
    pub fn new(version: String, description: String, checksum: String) -> Self {
        let applied_at = {
            let dur = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default();
            format!("{}", dur.as_secs())
        };
        Self {
            version,
            applied_at,
            description,
            checksum,
            status: MigrationStatus::Applied,
        }
    }

    /// Check whether this record represents a successful migration.
    pub fn is_applied(&self) -> bool {
        self.status == MigrationStatus::Applied
    }

    /// Check whether this record represents a failed migration.
    pub fn is_failed(&self) -> bool {
        self.status == MigrationStatus::Failed
    }
}

/// Status of a migration.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MigrationStatus {
    /// Migration has not been run yet.
    Pending,
    /// Migration was applied successfully.
    Applied,
    /// Migration failed during execution.
    Failed,
}

impl std::fmt::Display for MigrationStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MigrationStatus::Pending => write!(f, "pending"),
            MigrationStatus::Applied => write!(f, "applied"),
            MigrationStatus::Failed => write!(f, "failed"),
        }
    }
}

/// Direction of a migration operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MigrationDirection {
    /// Forward migration (applying changes).
    Up,
    /// Reverse migration (rolling back changes).
    Down,
}

impl std::fmt::Display for MigrationDirection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MigrationDirection::Up => write!(f, "up"),
            MigrationDirection::Down => write!(f, "down"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_migration_record_new() {
        let rec = MigrationRecord::new("0.1.0".into(), "test".into(), "abc".into());
        assert_eq!(rec.version, "0.1.0");
        assert!(rec.is_applied());
        assert!(!rec.is_failed());
    }

    #[test]
    fn test_migration_record_applied_at_populated() {
        let rec = MigrationRecord::new("0.1.0".into(), "desc".into(), "chk".into());
        // applied_at should be a non-empty numeric string
        assert!(!rec.applied_at.is_empty());
        assert!(rec.applied_at.parse::<u64>().is_ok());
    }

    #[test]
    fn test_migration_status_display() {
        assert_eq!(format!("{}", MigrationStatus::Pending), "pending");
        assert_eq!(format!("{}", MigrationStatus::Applied), "applied");
        assert_eq!(format!("{}", MigrationStatus::Failed), "failed");
    }

    #[test]
    fn test_migration_direction_display() {
        assert_eq!(format!("{}", MigrationDirection::Up), "up");
        assert_eq!(format!("{}", MigrationDirection::Down), "down");
    }

    #[test]
    fn test_migration_status_equality() {
        assert_eq!(MigrationStatus::Applied, MigrationStatus::Applied);
        assert_ne!(MigrationStatus::Applied, MigrationStatus::Failed);
        assert_ne!(MigrationStatus::Pending, MigrationStatus::Applied);
    }

    #[test]
    fn test_migration_record_serialization() {
        let rec = MigrationRecord::new("1.0.0".into(), "major".into(), "xyz".into());
        let json = serde_json::to_string(&rec).unwrap();
        let deserialized: MigrationRecord = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized.version, "1.0.0");
        assert_eq!(deserialized.description, "major");
        assert_eq!(deserialized.status, MigrationStatus::Applied);
    }

    #[test]
    fn test_migration_record_failed_status() {
        let mut rec = MigrationRecord::new("0.2.0".into(), "broken".into(), "chk".into());
        rec.status = MigrationStatus::Failed;
        assert!(rec.is_failed());
        assert!(!rec.is_applied());
    }
}
