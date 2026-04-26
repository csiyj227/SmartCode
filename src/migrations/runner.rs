//! Migration runner
//!
//! Tracks applied migrations in a JSON file and provides
//! run_pending, rollback_last, list_applied, list_pending operations.

use std::path::{Path, PathBuf};

use super::registry::MigrationRegistry;
use super::types::{MigrationDirection, MigrationRecord, MigrationStatus};

/// Path to the migration tracking JSON file.
const MIGRATION_TRACKING_FILE: &str = "migrations.json";

/// Migration runner that tracks applied migrations in a JSON file.
///
/// Unlike the simple `MigrationRunner` in mod.rs that uses a version file,
/// this runner keeps a full JSON log of every applied migration, including
/// timestamps, checksums, and rollback support.
pub struct DetailedMigrationRunner {
    /// Directory where config/data lives
    config_dir: PathBuf,
    /// Path to the JSON tracking file
    tracking_file: PathBuf,
    /// The registry of available migrations
    registry: MigrationRegistry,
}

/// Result of a migration run
#[derive(Debug, Clone)]
pub struct RunResult {
    /// Migrations that were successfully applied
    pub applied: Vec<MigrationRecord>,
    /// Migrations that failed (version, error message)
    pub failed: Vec<(String, String)>,
    /// Direction of the run
    pub direction: MigrationDirection,
}

impl RunResult {
    /// Whether all migrations succeeded
    pub fn is_success(&self) -> bool {
        self.failed.is_empty()
    }

    /// Total number of migrations attempted
    pub fn total_attempted(&self) -> usize {
        self.applied.len() + self.failed.len()
    }

    /// Format run result as a human-readable summary
    pub fn summary(&self) -> String {
        let dir_label = match self.direction {
            MigrationDirection::Up => "applied",
            MigrationDirection::Down => "rolled back",
        };
        let mut out = format!(
            "Migration run: {} {}, {} failed\n",
            self.applied.len(),
            dir_label,
            self.failed.len()
        );
        for rec in &self.applied {
            out.push_str(&format!("  [OK] {} - {}\n", rec.version, rec.description));
        }
        for (ver, err) in &self.failed {
            out.push_str(&format!("  [FAIL] {} - {}\n", ver, err));
        }
        out
    }
}

impl DetailedMigrationRunner {
    /// Create a new detailed migration runner.
    pub fn new(config_dir: &Path) -> Self {
        let tracking_file = config_dir.join(MIGRATION_TRACKING_FILE);
        Self {
            config_dir: config_dir.to_path_buf(),
            tracking_file,
            registry: MigrationRegistry::new(),
        }
    }

    /// Create a runner with a pre-populated registry.
    pub fn with_registry(config_dir: &Path, registry: MigrationRegistry) -> Self {
        let tracking_file = config_dir.join(MIGRATION_TRACKING_FILE);
        Self {
            config_dir: config_dir.to_path_buf(),
            tracking_file,
            registry,
        }
    }

    /// Load applied migration records from the JSON tracking file.
    pub fn list_applied(&self) -> Vec<MigrationRecord> {
        let content = match std::fs::read_to_string(&self.tracking_file) {
            Ok(c) => c,
            Err(_) => return Vec::new(),
        };
        serde_json::from_str(&content).unwrap_or_default()
    }

    /// List migrations that have not yet been applied.
    pub fn list_pending(&self) -> Vec<(String, String)> {
        let applied_versions: Vec<String> =
            self.list_applied().iter().map(|r| r.version.clone()).collect();
        self.registry
            .list_all()
            .into_iter()
            .filter(|(ver, _)| !applied_versions.contains(ver))
            .collect()
    }

    /// Run all pending migrations in order.
    pub fn run_pending(&self) -> RunResult {
        let applied_versions: Vec<String> =
            self.list_applied().iter().map(|r| r.version.clone()).collect();
        let mut current_records = self.list_applied();
        let mut result = RunResult {
            applied: Vec::new(),
            failed: Vec::new(),
            direction: MigrationDirection::Up,
        };

        let pending = self.registry.get_pending(&applied_versions);

        for (version, description, migrate_fn) in pending {
            match migrate_fn(&self.config_dir) {
                Ok(()) => {
                    let record = MigrationRecord {
                        version: version.clone(),
                        applied_at: current_timestamp(),
                        description: description.clone(),
                        checksum: compute_checksum(&version, &description),
                        status: MigrationStatus::Applied,
                    };
                    current_records.push(record.clone());
                    result.applied.push(record);
                    tracing::info!("Migration {} applied: {}", version, description);
                }
                Err(e) => {
                    let err_msg = e.to_string();
                    tracing::error!("Migration {} failed: {}", version, err_msg);
                    // Record the failure
                    let record = MigrationRecord {
                        version: version.clone(),
                        applied_at: current_timestamp(),
                        description: description.clone(),
                        checksum: compute_checksum(&version, &description),
                        status: MigrationStatus::Failed,
                    };
                    current_records.push(record);
                    result.failed.push((version, err_msg));
                    break; // Stop on first failure
                }
            }
        }

        // Persist records
        let _ = self.save_records(&current_records);

        result
    }

    /// Rollback the last applied migration.
    pub fn rollback_last(&self) -> RunResult {
        let mut records = self.list_applied();
        let mut result = RunResult {
            applied: Vec::new(),
            failed: Vec::new(),
            direction: MigrationDirection::Down,
        };

        // Find the last successfully applied migration
        let last_applied = records
            .iter()
            .rev()
            .find(|r| r.status == MigrationStatus::Applied)
            .cloned();

        if let Some(last) = last_applied {
            match self.registry.get_rollback(&last.version) {
                Some(rollback_fn) => match rollback_fn(&self.config_dir) {
                    Ok(()) => {
                        // Remove from records
                        records.retain(|r| r.version != last.version);
                        result.applied.push(last.clone());
                        tracing::info!("Rolled back migration {}", last.version);
                    }
                    Err(e) => {
                        result.failed.push((last.version.clone(), e.to_string()));
                    }
                },
                None => {
                    result
                        .failed
                        .push((last.version.clone(), "No rollback function registered".into()));
                }
            }
        }

        let _ = self.save_records(&records);
        result
    }

    /// Compare two version strings (semver-like).
    pub fn version_cmp(a: &str, b: &str) -> std::cmp::Ordering {
        let parse = |v: &str| -> Vec<u32> {
            v.split('.').filter_map(|s| s.parse().ok()).collect()
        };
        parse(a).cmp(&parse(b))
    }

    /// Save records to the tracking file.
    fn save_records(&self, records: &[MigrationRecord]) -> anyhow::Result<()> {
        if let Some(parent) = self.tracking_file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(records)?;
        std::fs::write(&self.tracking_file, json)?;
        Ok(())
    }
}

/// Generate a current timestamp string.
fn current_timestamp() -> String {
    // Simple monotonic-ish timestamp without external crate
    let dur = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    format!("{}", dur.as_secs())
}

/// Compute a simple checksum for a migration.
fn compute_checksum(version: &str, description: &str) -> String {
    // Simple hash without external crate — just combine lengths and chars
    let mut hash: u64 = 0xcbf29ce484222325; // FNV offset basis
    for b in version.bytes().chain(description.bytes()) {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3); // FNV prime
    }
    format!("{:016x}", hash)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_version_cmp_greater() {
        assert_eq!(
            DetailedMigrationRunner::version_cmp("1.0.0", "0.9.9"),
            std::cmp::Ordering::Greater
        );
    }

    #[test]
    fn test_version_cmp_equal() {
        assert_eq!(
            DetailedMigrationRunner::version_cmp("1.2.3", "1.2.3"),
            std::cmp::Ordering::Equal
        );
    }

    #[test]
    fn test_version_cmp_less() {
        assert_eq!(
            DetailedMigrationRunner::version_cmp("0.1.0", "0.2.0"),
            std::cmp::Ordering::Less
        );
    }

    #[test]
    fn test_list_applied_empty() {
        let tmp = tempfile::TempDir::new().unwrap();
        let runner = DetailedMigrationRunner::new(tmp.path());
        assert!(runner.list_applied().is_empty());
    }

    #[test]
    fn test_list_pending_all_pending() {
        let tmp = tempfile::TempDir::new().unwrap();
        let mut registry = MigrationRegistry::new();
        registry.register(
            "0.1.0".into(),
            "test migration".into(),
            Box::new(|_: &Path| Ok(())),
            None,
        );
        let runner = DetailedMigrationRunner::with_registry(tmp.path(), registry);
        let pending = runner.list_pending();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].0, "0.1.0");
    }

    #[test]
    fn test_run_pending_applies() {
        let tmp = tempfile::TempDir::new().unwrap();
        let mut registry = MigrationRegistry::new();
        registry.register(
            "0.1.0".into(),
            "create marker".into(),
            Box::new(|dir: &Path| {
                std::fs::write(dir.join("marker.txt"), "applied")?;
                Ok(())
            }),
            None,
        );
        let runner = DetailedMigrationRunner::with_registry(tmp.path(), registry);
        let result = runner.run_pending();
        assert!(result.is_success());
        assert_eq!(result.applied.len(), 1);
        assert!(tmp.path().join("marker.txt").exists());
    }

    #[test]
    fn test_run_pending_stops_on_failure() {
        let tmp = tempfile::TempDir::new().unwrap();
        let mut registry = MigrationRegistry::new();
        registry.register(
            "0.1.0".into(),
            "will fail".into(),
            Box::new(|_: &Path| anyhow::bail!("intentional failure")),
            None,
        );
        registry.register(
            "0.2.0".into(),
            "should not run".into(),
            Box::new(|dir: &Path| {
                std::fs::write(dir.join("should_not_exist.txt"), "")?;
                Ok(())
            }),
            None,
        );
        let runner = DetailedMigrationRunner::with_registry(tmp.path(), registry);
        let result = runner.run_pending();
        assert!(!result.is_success());
        assert_eq!(result.failed.len(), 1);
        assert!(!tmp.path().join("should_not_exist.txt").exists());
    }

    #[test]
    fn test_rollback_last() {
        let tmp = tempfile::TempDir::new().unwrap();
        let marker = tmp.path().join("rollback_marker.txt");
        let marker_clone = marker.clone();
        let mut registry = MigrationRegistry::new();
        registry.register(
            "0.1.0".into(),
            "with rollback".into(),
            Box::new(|dir: &Path| {
                std::fs::write(dir.join("rollback_marker.txt"), "up")?;
                Ok(())
            }),
            Some(Box::new(move |_: &Path| {
                std::fs::remove_file(&marker_clone)?;
                Ok(())
            })),
        );
        let runner = DetailedMigrationRunner::with_registry(tmp.path(), registry);

        // First apply
        let up_result = runner.run_pending();
        assert!(up_result.is_success());
        assert!(marker.exists());

        // Then rollback
        let down_result = runner.rollback_last();
        assert!(down_result.is_success());
        assert!(!marker.exists());
    }

    #[test]
    fn test_run_result_summary() {
        let result = RunResult {
            applied: vec![MigrationRecord {
                version: "0.1.0".into(),
                applied_at: "123".into(),
                description: "test".into(),
                checksum: "abc".into(),
                status: MigrationStatus::Applied,
            }],
            failed: vec![],
            direction: MigrationDirection::Up,
        };
        let summary = result.summary();
        assert!(summary.contains("1 applied"));
        assert!(summary.contains("0 failed"));
        assert!(summary.contains("[OK] 0.1.0"));
    }

    #[test]
    fn test_compute_checksum_deterministic() {
        let c1 = compute_checksum("0.1.0", "test");
        let c2 = compute_checksum("0.1.0", "test");
        assert_eq!(c1, c2);
    }

    #[test]
    fn test_compute_checksum_differs() {
        let c1 = compute_checksum("0.1.0", "test");
        let c2 = compute_checksum("0.2.0", "test");
        assert_ne!(c1, c2);
    }
}
