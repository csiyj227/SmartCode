//! Migration registration
//!
//! Provides `MigrationRegistry` for registering and querying migrations,
//! and built-in migrations for config format changes.

use super::types::Migration;
use std::path::Path;

/// Type alias for migration functions (up/down).
pub type MigrateFn = Box<dyn Fn(&Path) -> anyhow::Result<()> + Send + Sync>;

/// A registered migration entry with optional rollback.
struct RegisteredMigration {
    version: String,
    description: String,
    up: MigrateFn,
    down: Option<MigrateFn>,
}

/// Registry that holds all known migrations.
///
/// Migrations are stored in insertion order and should be registered
/// from oldest to newest version.
pub struct MigrationRegistry {
    migrations: Vec<RegisteredMigration>,
}

impl MigrationRegistry {
    /// Create an empty registry.
    pub fn new() -> Self {
        Self {
            migrations: Vec::new(),
        }
    }

    /// Create a registry pre-loaded with built-in migrations.
    pub fn with_builtins() -> Self {
        let mut reg = Self::new();
        register_builtin_migrations(&mut reg);
        reg
    }

    /// Register a migration with an optional rollback function.
    pub fn register(
        &mut self,
        version: String,
        description: String,
        up: MigrateFn,
        down: Option<MigrateFn>,
    ) {
        self.migrations.push(RegisteredMigration {
            version,
            description,
            up,
            down,
        });
    }

    /// Return versions that have not yet been applied.
    ///
    /// `applied_versions` is the list of already-applied version strings.
    /// Returns (version, description, up_fn) tuples in registration order.
    pub fn get_pending(
        &self,
        applied_versions: &[String],
    ) -> Vec<(String, String, &MigrateFn)> {
        self.migrations
            .iter()
            .filter(|m| !applied_versions.contains(&m.version))
            .map(|m| (m.version.clone(), m.description.clone(), &m.up))
            .collect()
    }

    /// Get the rollback function for a specific version.
    pub fn get_rollback(&self, version: &str) -> Option<&MigrateFn> {
        self.migrations
            .iter()
            .find(|m| m.version == version)
            .and_then(|m| m.down.as_ref())
    }

    /// List all registered migrations as (version, description) pairs.
    pub fn list_all(&self) -> Vec<(String, String)> {
        self.migrations
            .iter()
            .map(|m| (m.version.clone(), m.description.clone()))
            .collect()
    }

    /// Number of registered migrations.
    pub fn len(&self) -> usize {
        self.migrations.len()
    }

    /// Whether the registry is empty.
    pub fn is_empty(&self) -> bool {
        self.migrations.is_empty()
    }
}

impl Default for MigrationRegistry {
    fn default() -> Self {
        Self::new()
    }
}

// ── Built-in migrations ──────────────────────────────────────────

/// Register all built-in migrations for config format changes.
fn register_builtin_migrations(reg: &mut MigrationRegistry) {
    // 0.1.0: Create initial config directory structure
    reg.register(
        "0.1.0".into(),
        "Create initial config directory structure".into(),
        Box::new(|config_dir: &Path| {
            let dirs = ["memory", "sessions", "plugins", "skills", "plans"];
            for dir in &dirs {
                let path = config_dir.join(dir);
                if !path.exists() {
                    std::fs::create_dir_all(&path)?;
                }
            }
            Ok(())
        }),
        Some(Box::new(|config_dir: &Path| {
            let dirs = ["plans", "skills", "plugins", "sessions", "memory"];
            for dir in &dirs {
                let path = config_dir.join(dir);
                if path.exists() && path.read_dir().map(|mut d| d.next().is_none()).unwrap_or(true) {
                    let _ = std::fs::remove_dir(&path);
                }
            }
            Ok(())
        })),
    );

    // 0.2.0: Initialize default settings.json
    reg.register(
        "0.2.0".into(),
        "Initialize default settings.json".into(),
        Box::new(|config_dir: &Path| {
            let settings_path = config_dir.join("settings.json");
            if !settings_path.exists() {
                std::fs::write(&settings_path, "{}\n")?;
            }
            Ok(())
        }),
        Some(Box::new(|config_dir: &Path| {
            let settings_path = config_dir.join("settings.json");
            if settings_path.exists() {
                let content = std::fs::read_to_string(&settings_path).unwrap_or_default();
                if content.trim() == "{}" {
                    std::fs::remove_file(&settings_path)?;
                }
            }
            Ok(())
        })),
    );

    // 0.3.0: Create hooks.json template
    reg.register(
        "0.3.0".into(),
        "Create hooks.json template".into(),
        Box::new(|config_dir: &Path| {
            let hooks_path = config_dir.join("hooks.json");
            if !hooks_path.exists() {
                std::fs::write(&hooks_path, "{}\n")?;
            }
            Ok(())
        }),
        Some(Box::new(|config_dir: &Path| {
            let hooks_path = config_dir.join("hooks.json");
            if hooks_path.exists() {
                let content = std::fs::read_to_string(&hooks_path).unwrap_or_default();
                if content.trim() == "{}" {
                    std::fs::remove_file(&hooks_path)?;
                }
            }
            Ok(())
        })),
    );
}

/// Return all built-in migrations as trait objects (legacy interface).
///
/// Used by the simple `MigrationRunner` in `mod.rs`.
pub fn all_migrations() -> Vec<Box<dyn Migration>> {
    vec![
        Box::new(V010Migration),
        Box::new(V020Migration),
        Box::new(V030Migration),
    ]
}

// ── Legacy trait-based migration structs ──────────────────────────

/// 0.1.0: Initial config directory structure
struct V010Migration;
impl Migration for V010Migration {
    fn version(&self) -> &str { "0.1.0" }
    fn description(&self) -> &str { "Create initial config directory structure" }
    fn migrate(&self, config_dir: &Path) -> anyhow::Result<()> {
        let dirs = ["memory", "sessions", "plugins", "skills", "plans"];
        for dir in &dirs {
            let path = config_dir.join(dir);
            if !path.exists() {
                std::fs::create_dir_all(&path)?;
            }
        }
        Ok(())
    }
}

/// 0.2.0: Default settings.json
struct V020Migration;
impl Migration for V020Migration {
    fn version(&self) -> &str { "0.2.0" }
    fn description(&self) -> &str { "Initialize default settings.json" }
    fn migrate(&self, config_dir: &Path) -> anyhow::Result<()> {
        let settings_path = config_dir.join("settings.json");
        if !settings_path.exists() {
            std::fs::write(&settings_path, "{}\n")?;
        }
        Ok(())
    }
}

/// 0.3.0: Hooks template
struct V030Migration;
impl Migration for V030Migration {
    fn version(&self) -> &str { "0.3.0" }
    fn description(&self) -> &str { "Create hooks.json template" }
    fn migrate(&self, config_dir: &Path) -> anyhow::Result<()> {
        let hooks_path = config_dir.join("hooks.json");
        if !hooks_path.exists() {
            std::fs::write(&hooks_path, "{}\n")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_all_migrations_ordered() {
        let migrations = all_migrations();
        assert!(migrations.len() >= 3);
        for i in 1..migrations.len() {
            assert!(migrations[i].version() > migrations[i - 1].version());
        }
    }

    #[test]
    fn test_v010_creates_dirs() {
        let tmp = tempfile::TempDir::new().unwrap();
        let m = V010Migration;
        m.migrate(tmp.path()).unwrap();
        assert!(tmp.path().join("memory").exists());
        assert!(tmp.path().join("sessions").exists());
    }

    #[test]
    fn test_v020_creates_settings() {
        let tmp = tempfile::TempDir::new().unwrap();
        let m = V020Migration;
        m.migrate(tmp.path()).unwrap();
        assert!(tmp.path().join("settings.json").exists());
    }

    #[test]
    fn test_v030_creates_hooks() {
        let tmp = tempfile::TempDir::new().unwrap();
        let m = V030Migration;
        m.migrate(tmp.path()).unwrap();
        assert!(tmp.path().join("hooks.json").exists());
    }

    #[test]
    fn test_migrations_idempotent() {
        let tmp = tempfile::TempDir::new().unwrap();
        let m = V010Migration;
        m.migrate(tmp.path()).unwrap();
        m.migrate(tmp.path()).unwrap();
    }

    #[test]
    fn test_registry_new_empty() {
        let reg = MigrationRegistry::new();
        assert!(reg.is_empty());
        assert_eq!(reg.len(), 0);
    }

    #[test]
    fn test_registry_register_and_list() {
        let mut reg = MigrationRegistry::new();
        reg.register("1.0.0".into(), "first".into(), Box::new(|_| Ok(())), None);
        reg.register("1.1.0".into(), "second".into(), Box::new(|_| Ok(())), None);
        assert_eq!(reg.len(), 2);
        let all = reg.list_all();
        assert_eq!(all[0].0, "1.0.0");
        assert_eq!(all[1].0, "1.1.0");
    }

    #[test]
    fn test_registry_get_pending() {
        let mut reg = MigrationRegistry::new();
        reg.register("1.0.0".into(), "first".into(), Box::new(|_| Ok(())), None);
        reg.register("1.1.0".into(), "second".into(), Box::new(|_| Ok(())), None);
        let applied = vec!["1.0.0".to_string()];
        let pending = reg.get_pending(&applied);
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].0, "1.1.0");
    }

    #[test]
    fn test_registry_with_builtins() {
        let reg = MigrationRegistry::with_builtins();
        assert!(reg.len() >= 3);
        let all = reg.list_all();
        assert_eq!(all[0].0, "0.1.0");
    }

    #[test]
    fn test_registry_get_rollback_none() {
        let mut reg = MigrationRegistry::new();
        reg.register("1.0.0".into(), "no rollback".into(), Box::new(|_| Ok(())), None);
        assert!(reg.get_rollback("1.0.0").is_none());
    }

    #[test]
    fn test_registry_get_rollback_some() {
        let mut reg = MigrationRegistry::new();
        reg.register(
            "1.0.0".into(),
            "has rollback".into(),
            Box::new(|_| Ok(())),
            Some(Box::new(|_| Ok(()))),
        );
        assert!(reg.get_rollback("1.0.0").is_some());
    }
}
