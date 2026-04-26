use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Configuration for the plugin installer.
#[derive(Debug, Clone)]
pub struct InstallConfig {
    /// Root directory where plugins are installed.
    pub install_dir: PathBuf,
    /// Whether to verify cryptographic signatures on install.
    pub verify_signatures: bool,
    /// Whether network access is allowed during install.
    pub allow_network: bool,
    /// Registry URL for fetching plugins.
    pub registry_url: String,
    /// Maximum download size in bytes (default 50 MiB).
    pub max_download_size: u64,
    /// Timeout for network operations.
    pub network_timeout: Duration,
}

impl Default for InstallConfig {
    fn default() -> Self {
        Self {
            install_dir: PathBuf::from(".smart-code/plugins"),
            verify_signatures: true,
            allow_network: true,
            registry_url: "https://registry.smartcode.dev/plugins".to_string(),
            max_download_size: 50 * 1024 * 1024,
            network_timeout: Duration::from_secs(60),
        }
    }
}

/// Result of a plugin installation attempt.
#[derive(Debug, Clone)]
pub struct InstallResult {
    pub plugin_name: String,
    pub version: String,
    pub install_path: PathBuf,
    pub duration: Duration,
    pub success: bool,
    pub error: Option<String>,
}

/// Metadata about an installed plugin.
#[derive(Debug, Clone)]
pub struct InstalledPlugin {
    pub name: String,
    pub version: String,
    pub path: PathBuf,
    /// Unix timestamp of installation.
    pub installed_at: u64,
    pub enabled: bool,
    pub auto_update: bool,
    /// Dependencies this plugin requires (name -> version constraint).
    pub dependencies: HashMap<String, String>,
    /// SHA-256 checksum of the installed archive.
    pub checksum: Option<String>,
}

/// A semantic version with major.minor.patch components.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Option<String>,
}

impl SemVer {
    /// Parse a semver string like "1.2.3" or "1.2.3-beta.1".
    pub fn parse(s: &str) -> Result<Self, String> {
        let s = s.trim().trim_start_matches('v').trim_start_matches('V');
        if s.is_empty() {
            return Err("empty version string".to_string());
        }

        let (version_part, pre) = if let Some(idx) = s.find('-') {
            (&s[..idx], Some(s[idx + 1..].to_string()))
        } else {
            (s, None)
        };

        let parts: Vec<&str> = version_part.split('.').collect();
        if parts.len() < 2 || parts.len() > 3 {
            return Err(format!("invalid version format: '{}'", s));
        }

        let major = parts[0]
            .parse::<u64>()
            .map_err(|_| format!("invalid major version: '{}'", parts[0]))?;
        let minor = parts[1]
            .parse::<u64>()
            .map_err(|_| format!("invalid minor version: '{}'", parts[1]))?;
        let patch = if parts.len() == 3 {
            parts[2]
                .parse::<u64>()
                .map_err(|_| format!("invalid patch version: '{}'", parts[2]))?
        } else {
            0
        };

        Ok(Self {
            major,
            minor,
            patch,
            pre,
        })
    }

    /// Check whether this version satisfies a constraint string.
    ///
    /// Supported constraint formats:
    /// - `"1.2.3"` -- exact match
    /// - `"^1.2.3"` -- compatible (same major, >= minor.patch)
    /// - `"~1.2.3"` -- approximately (same major.minor, >= patch)
    /// - `">=1.2.3"` -- greater than or equal
    /// - `">1.2.3"` -- strictly greater
    /// - `"*"` -- any version
    pub fn satisfies(&self, constraint: &str) -> bool {
        let constraint = constraint.trim();
        if constraint == "*" {
            return true;
        }

        if let Some(rest) = constraint.strip_prefix(">=") {
            match SemVer::parse(rest) {
                Ok(target) => return self.cmp_tuple() >= target.cmp_tuple(),
                Err(_) => return false,
            }
        }

        if let Some(rest) = constraint.strip_prefix('>') {
            match SemVer::parse(rest) {
                Ok(target) => return self.cmp_tuple() > target.cmp_tuple(),
                Err(_) => return false,
            }
        }

        if let Some(rest) = constraint.strip_prefix("<=") {
            match SemVer::parse(rest) {
                Ok(target) => return self.cmp_tuple() <= target.cmp_tuple(),
                Err(_) => return false,
            }
        }

        if let Some(rest) = constraint.strip_prefix('<') {
            match SemVer::parse(rest) {
                Ok(target) => return self.cmp_tuple() < target.cmp_tuple(),
                Err(_) => return false,
            }
        }

        if let Some(rest) = constraint.strip_prefix('^') {
            match SemVer::parse(rest) {
                Ok(target) => {
                    // Compatible: same major, minor.patch >= target
                    if self.major != target.major {
                        return false;
                    }
                    self.cmp_tuple() >= target.cmp_tuple()
                }
                Err(_) => false,
            }
        } else if let Some(rest) = constraint.strip_prefix('~') {
            match SemVer::parse(rest) {
                Ok(target) => {
                    // Approximately: same major.minor, patch >= target
                    self.major == target.major
                        && self.minor == target.minor
                        && self.patch >= target.patch
                }
                Err(_) => false,
            }
        } else {
            // Exact match
            match SemVer::parse(constraint) {
                Ok(target) => {
                    self.major == target.major
                        && self.minor == target.minor
                        && self.patch == target.patch
                }
                Err(_) => false,
            }
        }
    }

    /// Compare as (major, minor, patch) tuple for ordering.
    fn cmp_tuple(&self) -> (u64, u64, u64) {
        (self.major, self.minor, self.patch)
    }

    /// Format as a version string.
    pub fn to_string(&self) -> String {
        let base = format!("{}.{}.{}", self.major, self.minor, self.patch);
        match &self.pre {
            Some(pre) => format!("{}-{}", base, pre),
            None => base,
        }
    }

    /// Return true if this version is a pre-release.
    pub fn is_prerelease(&self) -> bool {
        self.pre.is_some()
    }
}

impl std::fmt::Display for SemVer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.to_string())
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp_tuple().cmp(&other.cmp_tuple()))
    }
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.cmp_tuple().cmp(&other.cmp_tuple())
    }
}

/// Plugin manifest as declared in a plugin's manifest file.
#[derive(Debug, Clone)]
pub struct PluginManifestData {
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub license: String,
    pub min_host_version: Option<String>,
    pub dependencies: HashMap<String, String>,
    pub capabilities: Vec<String>,
    pub entry_point: String,
}

impl PluginManifestData {
    /// Validate the manifest for correctness.
    pub fn validate(&self) -> Result<(), Vec<String>> {
        let mut errors = Vec::new();

        if self.name.is_empty() {
            errors.push("plugin name is required".to_string());
        } else if !self.name.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_') {
            errors.push(format!(
                "plugin name '{}' contains invalid characters (use a-z, 0-9, -, _)",
                self.name
            ));
        }

        if self.version.is_empty() {
            errors.push("plugin version is required".to_string());
        } else if SemVer::parse(&self.version).is_err() {
            errors.push(format!(
                "plugin version '{}' is not valid semver",
                self.version
            ));
        }

        if self.entry_point.is_empty() {
            errors.push("entry_point is required".to_string());
        }

        if self.description.is_empty() {
            errors.push("description is required".to_string());
        }

        // Validate dependency version constraints
        for (dep_name, constraint) in &self.dependencies {
            if dep_name.is_empty() {
                errors.push("dependency name cannot be empty".to_string());
            }
            // Try parsing the constraint target version
            let stripped = constraint
                .trim_start_matches('^')
                .trim_start_matches('~')
                .trim_start_matches(">=")
                .trim_start_matches('>')
                .trim_start_matches("<=")
                .trim_start_matches('<');
            if stripped != "*" && SemVer::parse(stripped).is_err() {
                errors.push(format!(
                    "dependency '{}' has invalid version constraint '{}'",
                    dep_name, constraint
                ));
            }
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

/// Represents a registry entry for a plugin version available for download.
#[derive(Debug, Clone)]
pub struct RegistryEntry {
    pub name: String,
    pub version: String,
    pub checksum: String,
    pub download_url: String,
    pub size_bytes: u64,
    pub dependencies: HashMap<String, String>,
}

/// Snapshot of installed state used for rollback on failure.
#[derive(Debug, Clone)]
struct RollbackSnapshot {
    plugin_name: String,
    previous_version: Option<String>,
    previous_plugin: Option<InstalledPlugin>,
}

/// Plugin installer -- manages install, uninstall, update, and state of plugins.
pub struct PluginInstaller {
    config: InstallConfig,
    installed: HashMap<String, InstalledPlugin>,
    /// Registry cache: plugin name -> available versions.
    registry_cache: HashMap<String, Vec<RegistryEntry>>,
    /// Rollback stack for in-progress operations.
    rollback_stack: Vec<RollbackSnapshot>,
}

impl PluginInstaller {
    /// Create a new installer with the given configuration.
    pub fn new(config: InstallConfig) -> Self {
        Self {
            config,
            installed: HashMap::new(),
            registry_cache: HashMap::new(),
            rollback_stack: Vec::new(),
        }
    }

    /// Stub install -- records a plugin as installed without performing
    /// any actual download or filesystem operations.
    pub fn install(&mut self, name: &str, version: &str) -> InstallResult {
        let start = std::time::Instant::now();

        if self.installed.contains_key(name) {
            return InstallResult {
                plugin_name: name.to_string(),
                version: version.to_string(),
                install_path: self.config.install_dir.join(name),
                duration: start.elapsed(),
                success: false,
                error: Some(format!("Plugin '{}' is already installed", name)),
            };
        }

        // Validate version
        if let Err(e) = SemVer::parse(version) {
            return InstallResult {
                plugin_name: name.to_string(),
                version: version.to_string(),
                install_path: self.config.install_dir.join(name),
                duration: start.elapsed(),
                success: false,
                error: Some(format!("Invalid version '{}': {}", version, e)),
            };
        }

        // Check dependencies from registry cache
        if let Err(missing) = self.check_dependencies(name) {
            return InstallResult {
                plugin_name: name.to_string(),
                version: version.to_string(),
                install_path: self.config.install_dir.join(name),
                duration: start.elapsed(),
                success: false,
                error: Some(format!("Missing dependencies: {}", missing.join(", "))),
            };
        }

        let install_path = self.config.install_dir.join(name);
        let plugin = InstalledPlugin {
            name: name.to_string(),
            version: version.to_string(),
            path: install_path.clone(),
            installed_at: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
            enabled: true,
            auto_update: false,
            dependencies: self.get_cached_dependencies(name, version),
            checksum: None,
        };
        self.installed.insert(name.to_string(), plugin);

        InstallResult {
            plugin_name: name.to_string(),
            version: version.to_string(),
            install_path,
            duration: start.elapsed(),
            success: true,
            error: None,
        }
    }

    /// Install a plugin from a manifest, validating it first.
    pub fn install_from_manifest(&mut self, manifest: &PluginManifestData) -> InstallResult {
        let start = std::time::Instant::now();

        // Validate manifest
        if let Err(errors) = manifest.validate() {
            return InstallResult {
                plugin_name: manifest.name.clone(),
                version: manifest.version.clone(),
                install_path: self.config.install_dir.join(&manifest.name),
                duration: start.elapsed(),
                success: false,
                error: Some(format!("Manifest validation failed: {}", errors.join("; "))),
            };
        }

        // Check if already installed
        if self.installed.contains_key(&manifest.name) {
            return InstallResult {
                plugin_name: manifest.name.clone(),
                version: manifest.version.clone(),
                install_path: self.config.install_dir.join(&manifest.name),
                duration: start.elapsed(),
                success: false,
                error: Some(format!(
                    "Plugin '{}' is already installed",
                    manifest.name
                )),
            };
        }

        // Check all declared dependencies are installed with compatible versions
        for (dep_name, constraint) in &manifest.dependencies {
            if let Some(installed_dep) = self.installed.get(dep_name) {
                if let Ok(installed_ver) = SemVer::parse(&installed_dep.version) {
                    if !installed_ver.satisfies(constraint) {
                        return InstallResult {
                            plugin_name: manifest.name.clone(),
                            version: manifest.version.clone(),
                            install_path: self.config.install_dir.join(&manifest.name),
                            duration: start.elapsed(),
                            success: false,
                            error: Some(format!(
                                "Dependency '{}' version '{}' does not satisfy '{}'",
                                dep_name, installed_dep.version, constraint
                            )),
                        };
                    }
                }
            } else {
                return InstallResult {
                    plugin_name: manifest.name.clone(),
                    version: manifest.version.clone(),
                    install_path: self.config.install_dir.join(&manifest.name),
                    duration: start.elapsed(),
                    success: false,
                    error: Some(format!(
                        "Required dependency '{}' ({}) is not installed",
                        dep_name, constraint
                    )),
                };
            }
        }

        let install_path = self.config.install_dir.join(&manifest.name);
        let plugin = InstalledPlugin {
            name: manifest.name.clone(),
            version: manifest.version.clone(),
            path: install_path.clone(),
            installed_at: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
            enabled: true,
            auto_update: false,
            dependencies: manifest.dependencies.clone(),
            checksum: None,
        };
        self.installed.insert(manifest.name.clone(), plugin);

        InstallResult {
            plugin_name: manifest.name.clone(),
            version: manifest.version.clone(),
            install_path,
            duration: start.elapsed(),
            success: true,
            error: None,
        }
    }

    /// Remove a plugin from the installed set.
    pub fn uninstall(&mut self, name: &str) -> Result<(), String> {
        // Check if other plugins depend on this one
        let dependents: Vec<String> = self
            .installed
            .values()
            .filter(|p| p.name != name && p.dependencies.contains_key(name))
            .map(|p| p.name.clone())
            .collect();

        if !dependents.is_empty() {
            return Err(format!(
                "Cannot uninstall '{}': required by {}",
                name,
                dependents.join(", ")
            ));
        }

        if self.installed.remove(name).is_none() {
            return Err(format!("Plugin '{}' is not installed", name));
        }
        Ok(())
    }

    /// Force-uninstall a plugin even if others depend on it.
    pub fn force_uninstall(&mut self, name: &str) -> Result<(), String> {
        if self.installed.remove(name).is_none() {
            return Err(format!("Plugin '{}' is not installed", name));
        }
        Ok(())
    }

    /// Upgrade a plugin to a new version with rollback on failure.
    pub fn upgrade(&mut self, name: &str, new_version: &str) -> Result<(), String> {
        let plugin = self
            .installed
            .get(name)
            .ok_or_else(|| format!("Plugin '{}' is not installed", name))?;

        let current_ver =
            SemVer::parse(&plugin.version).map_err(|e| format!("Bad current version: {}", e))?;
        let new_ver =
            SemVer::parse(new_version).map_err(|e| format!("Bad target version: {}", e))?;

        if new_ver <= current_ver {
            return Err(format!(
                "Version '{}' is not newer than current '{}'",
                new_version, plugin.version
            ));
        }

        // Save rollback snapshot
        let snapshot = RollbackSnapshot {
            plugin_name: name.to_string(),
            previous_version: Some(plugin.version.clone()),
            previous_plugin: Some(plugin.clone()),
        };
        self.rollback_stack.push(snapshot);

        // Apply upgrade
        let plugin = self.installed.get_mut(name).unwrap();
        plugin.version = new_version.to_string();
        plugin.installed_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        Ok(())
    }

    /// Downgrade a plugin to an older version.
    pub fn downgrade(&mut self, name: &str, old_version: &str) -> Result<(), String> {
        let plugin = self
            .installed
            .get(name)
            .ok_or_else(|| format!("Plugin '{}' is not installed", name))?;

        let current_ver =
            SemVer::parse(&plugin.version).map_err(|e| format!("Bad current version: {}", e))?;
        let target_ver =
            SemVer::parse(old_version).map_err(|e| format!("Bad target version: {}", e))?;

        if target_ver >= current_ver {
            return Err(format!(
                "Version '{}' is not older than current '{}'",
                old_version, plugin.version
            ));
        }

        // Save rollback snapshot
        let snapshot = RollbackSnapshot {
            plugin_name: name.to_string(),
            previous_version: Some(plugin.version.clone()),
            previous_plugin: Some(plugin.clone()),
        };
        self.rollback_stack.push(snapshot);

        let plugin = self.installed.get_mut(name).unwrap();
        plugin.version = old_version.to_string();
        plugin.installed_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        Ok(())
    }

    /// Rollback the last operation, restoring the previous plugin state.
    pub fn rollback(&mut self) -> Result<String, String> {
        let snapshot = self
            .rollback_stack
            .pop()
            .ok_or_else(|| "No operations to roll back".to_string())?;

        let name = snapshot.plugin_name.clone();

        match snapshot.previous_plugin {
            Some(prev_plugin) => {
                self.installed.insert(name.clone(), prev_plugin);
            }
            None => {
                // The plugin did not exist before; remove it.
                self.installed.remove(&name);
            }
        }

        Ok(format!(
            "Rolled back '{}'{}",
            name,
            snapshot
                .previous_version
                .map(|v| format!(" to version {}", v))
                .unwrap_or_default()
        ))
    }

    /// Update a plugin to a new version (stub -- just changes the version string).
    pub fn update(&mut self, name: &str, new_version: &str) -> Result<(), String> {
        match self.installed.get_mut(name) {
            Some(plugin) => {
                plugin.version = new_version.to_string();
                Ok(())
            }
            None => Err(format!("Plugin '{}' is not installed", name)),
        }
    }

    /// Resolve the best matching version from the registry cache for a constraint.
    pub fn resolve_version(&self, name: &str, constraint: &str) -> Option<String> {
        let entries = self.registry_cache.get(name)?;

        let mut matching: Vec<&RegistryEntry> = entries
            .iter()
            .filter(|e| {
                SemVer::parse(&e.version)
                    .map(|v| v.satisfies(constraint))
                    .unwrap_or(false)
            })
            .collect();

        // Sort descending by version to pick the highest matching
        matching.sort_by(|a, b| {
            let va = SemVer::parse(&a.version).unwrap();
            let vb = SemVer::parse(&b.version).unwrap();
            vb.cmp(&va)
        });

        matching.first().map(|e| e.version.clone())
    }

    /// Add registry entries to the cache (used for testing or offline mode).
    pub fn add_registry_entries(&mut self, name: &str, entries: Vec<RegistryEntry>) {
        self.registry_cache.insert(name.to_string(), entries);
    }

    /// Return references to all currently installed plugins.
    pub fn list_installed(&self) -> Vec<&InstalledPlugin> {
        self.installed.values().collect()
    }

    /// Check whether a plugin is installed.
    pub fn is_installed(&self, name: &str) -> bool {
        self.installed.contains_key(name)
    }

    /// Enable a plugin.
    pub fn enable(&mut self, name: &str) -> Result<(), String> {
        match self.installed.get_mut(name) {
            Some(plugin) => {
                plugin.enabled = true;
                Ok(())
            }
            None => Err(format!("Plugin '{}' is not installed", name)),
        }
    }

    /// Disable a plugin.
    pub fn disable(&mut self, name: &str) -> Result<(), String> {
        match self.installed.get_mut(name) {
            Some(plugin) => {
                plugin.enabled = false;
                Ok(())
            }
            None => Err(format!("Plugin '{}' is not installed", name)),
        }
    }

    /// Stub integrity verification.
    ///
    /// Returns true if the plugin is installed and its path is recorded.
    /// A real implementation would check file hashes.
    pub fn verify_integrity(&self, name: &str) -> Result<bool, String> {
        match self.installed.get(name) {
            Some(plugin) => Ok(!plugin.path.as_os_str().is_empty()),
            None => Err(format!("Plugin '{}' is not installed", name)),
        }
    }

    /// Compute the total number of installed plugins (proxy for disk usage).
    ///
    /// A real implementation would walk the install directory and sum file sizes.
    pub fn install_dir_size(&self) -> u64 {
        self.installed.len() as u64
    }

    /// Access the underlying config.
    pub fn config(&self) -> &InstallConfig {
        &self.config
    }

    /// Get install directory.
    pub fn install_dir(&self) -> &Path {
        &self.config.install_dir
    }

    /// Check dependencies of a plugin from the registry cache.
    /// Returns Ok(()) if all deps are installed, or Err with missing dep names.
    fn check_dependencies(&self, name: &str) -> Result<(), Vec<String>> {
        let entries = match self.registry_cache.get(name) {
            Some(e) => e,
            None => return Ok(()), // No registry data, skip check
        };

        // Use the latest entry for dependency info
        let entry = match entries.last() {
            Some(e) => e,
            None => return Ok(()),
        };

        let mut missing = Vec::new();
        for (dep_name, constraint) in &entry.dependencies {
            match self.installed.get(dep_name) {
                Some(installed_dep) => {
                    if let Ok(v) = SemVer::parse(&installed_dep.version) {
                        if !v.satisfies(constraint) {
                            missing.push(format!(
                                "{} (installed {} does not satisfy {})",
                                dep_name, installed_dep.version, constraint
                            ));
                        }
                    }
                }
                None => {
                    missing.push(format!("{} ({})", dep_name, constraint));
                }
            }
        }

        if missing.is_empty() {
            Ok(())
        } else {
            Err(missing)
        }
    }

    /// Get dependencies from registry cache for a specific version.
    fn get_cached_dependencies(&self, name: &str, version: &str) -> HashMap<String, String> {
        self.registry_cache
            .get(name)
            .and_then(|entries| entries.iter().find(|e| e.version == version))
            .map(|e| e.dependencies.clone())
            .unwrap_or_default()
    }

    /// Return the number of rollback snapshots available.
    pub fn rollback_count(&self) -> usize {
        self.rollback_stack.len()
    }

    /// Set auto-update for a plugin.
    pub fn set_auto_update(&mut self, name: &str, enabled: bool) -> Result<(), String> {
        match self.installed.get_mut(name) {
            Some(plugin) => {
                plugin.auto_update = enabled;
                Ok(())
            }
            None => Err(format!("Plugin '{}' is not installed", name)),
        }
    }

    /// Return plugins that have auto-update enabled.
    pub fn auto_update_candidates(&self) -> Vec<&InstalledPlugin> {
        self.installed
            .values()
            .filter(|p| p.auto_update && p.enabled)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_installer() -> PluginInstaller {
        PluginInstaller::new(InstallConfig::default())
    }

    #[test]
    fn test_install_success() {
        let mut installer = make_installer();
        let result = installer.install("my-plugin", "1.0.0");
        assert!(result.success);
        assert_eq!(result.plugin_name, "my-plugin");
        assert_eq!(result.version, "1.0.0");
        assert!(result.error.is_none());
    }

    #[test]
    fn test_install_duplicate_fails() {
        let mut installer = make_installer();
        installer.install("dup", "1.0.0");
        let result = installer.install("dup", "2.0.0");
        assert!(!result.success);
        assert!(result.error.is_some());
    }

    #[test]
    fn test_uninstall_success() {
        let mut installer = make_installer();
        installer.install("remove-me", "1.0.0");
        assert!(installer.uninstall("remove-me").is_ok());
        assert!(!installer.is_installed("remove-me"));
    }

    #[test]
    fn test_uninstall_not_installed() {
        let mut installer = make_installer();
        assert!(installer.uninstall("nope").is_err());
    }

    #[test]
    fn test_update_success() {
        let mut installer = make_installer();
        installer.install("updatable", "1.0.0");
        assert!(installer.update("updatable", "2.0.0").is_ok());
        let plugins = installer.list_installed();
        let p = plugins.iter().find(|p| p.name == "updatable").unwrap();
        assert_eq!(p.version, "2.0.0");
    }

    #[test]
    fn test_update_not_installed() {
        let mut installer = make_installer();
        assert!(installer.update("nope", "2.0.0").is_err());
    }

    #[test]
    fn test_list_installed() {
        let mut installer = make_installer();
        installer.install("a", "1.0.0");
        installer.install("b", "2.0.0");
        assert_eq!(installer.list_installed().len(), 2);
    }

    #[test]
    fn test_is_installed() {
        let mut installer = make_installer();
        assert!(!installer.is_installed("x"));
        installer.install("x", "0.1.0");
        assert!(installer.is_installed("x"));
    }

    #[test]
    fn test_enable_disable() {
        let mut installer = make_installer();
        installer.install("toggle", "1.0.0");
        assert!(installer.disable("toggle").is_ok());
        let p = installer.list_installed().into_iter().find(|p| p.name == "toggle").unwrap();
        assert!(!p.enabled);
        assert!(installer.enable("toggle").is_ok());
        let p = installer.list_installed().into_iter().find(|p| p.name == "toggle").unwrap();
        assert!(p.enabled);
    }

    #[test]
    fn test_enable_not_installed() {
        let mut installer = make_installer();
        assert!(installer.enable("nope").is_err());
        assert!(installer.disable("nope").is_err());
    }

    #[test]
    fn test_verify_integrity() {
        let mut installer = make_installer();
        installer.install("check", "1.0.0");
        assert!(installer.verify_integrity("check").unwrap());
        assert!(installer.verify_integrity("nope").is_err());
    }

    #[test]
    fn test_install_dir_size() {
        let mut installer = make_installer();
        assert_eq!(installer.install_dir_size(), 0);
        installer.install("a", "1.0.0");
        installer.install("b", "1.0.0");
        assert_eq!(installer.install_dir_size(), 2);
    }

    #[test]
    fn test_config_defaults() {
        let config = InstallConfig::default();
        assert!(config.verify_signatures);
        assert!(config.allow_network);
    }

    #[test]
    fn test_install_result_path() {
        let mut installer = make_installer();
        let result = installer.install("path-test", "0.1.0");
        assert!(result.install_path.ends_with("path-test"));
    }

    // ---- New tests ----

    #[test]
    fn test_semver_parse_basic() {
        let v = SemVer::parse("1.2.3").unwrap();
        assert_eq!(v.major, 1);
        assert_eq!(v.minor, 2);
        assert_eq!(v.patch, 3);
        assert!(v.pre.is_none());
    }

    #[test]
    fn test_semver_parse_prerelease() {
        let v = SemVer::parse("2.0.0-beta.1").unwrap();
        assert_eq!(v.major, 2);
        assert_eq!(v.minor, 0);
        assert_eq!(v.patch, 0);
        assert_eq!(v.pre, Some("beta.1".to_string()));
        assert!(v.is_prerelease());
    }

    #[test]
    fn test_semver_parse_two_parts() {
        let v = SemVer::parse("3.5").unwrap();
        assert_eq!(v.major, 3);
        assert_eq!(v.minor, 5);
        assert_eq!(v.patch, 0);
    }

    #[test]
    fn test_semver_parse_with_v_prefix() {
        let v = SemVer::parse("v1.0.0").unwrap();
        assert_eq!(v.major, 1);
    }

    #[test]
    fn test_semver_parse_invalid() {
        assert!(SemVer::parse("").is_err());
        assert!(SemVer::parse("not.a.version").is_err());
        assert!(SemVer::parse("1").is_err());
    }

    #[test]
    fn test_semver_satisfies_exact() {
        let v = SemVer::parse("1.2.3").unwrap();
        assert!(v.satisfies("1.2.3"));
        assert!(!v.satisfies("1.2.4"));
        assert!(!v.satisfies("1.3.0"));
    }

    #[test]
    fn test_semver_satisfies_caret() {
        let v = SemVer::parse("1.5.0").unwrap();
        assert!(v.satisfies("^1.2.0")); // same major, >=1.2.0
        assert!(!v.satisfies("^2.0.0")); // different major
    }

    #[test]
    fn test_semver_satisfies_tilde() {
        let v = SemVer::parse("1.2.5").unwrap();
        assert!(v.satisfies("~1.2.3")); // same major.minor, patch >= 3
        assert!(!v.satisfies("~1.3.0")); // different minor
    }

    #[test]
    fn test_semver_satisfies_gte() {
        let v = SemVer::parse("2.0.0").unwrap();
        assert!(v.satisfies(">=1.0.0"));
        assert!(v.satisfies(">=2.0.0"));
        assert!(!v.satisfies(">=3.0.0"));
    }

    #[test]
    fn test_semver_satisfies_gt() {
        let v = SemVer::parse("2.0.0").unwrap();
        assert!(v.satisfies(">1.0.0"));
        assert!(!v.satisfies(">2.0.0"));
    }

    #[test]
    fn test_semver_satisfies_wildcard() {
        let v = SemVer::parse("99.99.99").unwrap();
        assert!(v.satisfies("*"));
    }

    #[test]
    fn test_semver_ordering() {
        let v1 = SemVer::parse("1.0.0").unwrap();
        let v2 = SemVer::parse("1.0.1").unwrap();
        let v3 = SemVer::parse("2.0.0").unwrap();
        assert!(v1 < v2);
        assert!(v2 < v3);
    }

    #[test]
    fn test_semver_display() {
        let v = SemVer::parse("1.2.3").unwrap();
        assert_eq!(format!("{}", v), "1.2.3");
        let v2 = SemVer::parse("1.0.0-alpha").unwrap();
        assert_eq!(format!("{}", v2), "1.0.0-alpha");
    }

    #[test]
    fn test_manifest_validate_valid() {
        let m = PluginManifestData {
            name: "my-plugin".to_string(),
            version: "1.0.0".to_string(),
            description: "A test plugin".to_string(),
            author: "Test".to_string(),
            license: "MIT".to_string(),
            min_host_version: None,
            dependencies: HashMap::new(),
            capabilities: vec!["tool_provider".to_string()],
            entry_point: "main.wasm".to_string(),
        };
        assert!(m.validate().is_ok());
    }

    #[test]
    fn test_manifest_validate_missing_fields() {
        let m = PluginManifestData {
            name: "".to_string(),
            version: "".to_string(),
            description: "".to_string(),
            author: "".to_string(),
            license: "".to_string(),
            min_host_version: None,
            dependencies: HashMap::new(),
            capabilities: vec![],
            entry_point: "".to_string(),
        };
        let errors = m.validate().unwrap_err();
        assert!(errors.len() >= 3);
    }

    #[test]
    fn test_manifest_validate_bad_name() {
        let m = PluginManifestData {
            name: "my plugin!".to_string(),
            version: "1.0.0".to_string(),
            description: "desc".to_string(),
            author: "a".to_string(),
            license: "MIT".to_string(),
            min_host_version: None,
            dependencies: HashMap::new(),
            capabilities: vec![],
            entry_point: "main.wasm".to_string(),
        };
        let errors = m.validate().unwrap_err();
        assert!(errors.iter().any(|e| e.contains("invalid characters")));
    }

    #[test]
    fn test_manifest_validate_bad_dep_version() {
        let mut deps = HashMap::new();
        deps.insert("other".to_string(), "not-a-version".to_string());
        let m = PluginManifestData {
            name: "test-plugin".to_string(),
            version: "1.0.0".to_string(),
            description: "desc".to_string(),
            author: "a".to_string(),
            license: "MIT".to_string(),
            min_host_version: None,
            dependencies: deps,
            capabilities: vec![],
            entry_point: "main.wasm".to_string(),
        };
        let errors = m.validate().unwrap_err();
        assert!(errors.iter().any(|e| e.contains("invalid version constraint")));
    }

    #[test]
    fn test_install_from_manifest_success() {
        let mut installer = make_installer();
        let manifest = PluginManifestData {
            name: "from-manifest".to_string(),
            version: "1.0.0".to_string(),
            description: "test".to_string(),
            author: "a".to_string(),
            license: "MIT".to_string(),
            min_host_version: None,
            dependencies: HashMap::new(),
            capabilities: vec![],
            entry_point: "main.wasm".to_string(),
        };
        let result = installer.install_from_manifest(&manifest);
        assert!(result.success);
        assert!(installer.is_installed("from-manifest"));
    }

    #[test]
    fn test_install_from_manifest_missing_dep() {
        let mut installer = make_installer();
        let mut deps = HashMap::new();
        deps.insert("missing-dep".to_string(), "^1.0.0".to_string());
        let manifest = PluginManifestData {
            name: "needs-dep".to_string(),
            version: "1.0.0".to_string(),
            description: "test".to_string(),
            author: "a".to_string(),
            license: "MIT".to_string(),
            min_host_version: None,
            dependencies: deps,
            capabilities: vec![],
            entry_point: "main.wasm".to_string(),
        };
        let result = installer.install_from_manifest(&manifest);
        assert!(!result.success);
        assert!(result.error.unwrap().contains("missing-dep"));
    }

    #[test]
    fn test_upgrade_success() {
        let mut installer = make_installer();
        installer.install("up", "1.0.0");
        assert!(installer.upgrade("up", "2.0.0").is_ok());
        let p = installer
            .list_installed()
            .into_iter()
            .find(|p| p.name == "up")
            .unwrap();
        assert_eq!(p.version, "2.0.0");
    }

    #[test]
    fn test_upgrade_not_newer_fails() {
        let mut installer = make_installer();
        installer.install("up", "2.0.0");
        assert!(installer.upgrade("up", "1.0.0").is_err());
    }

    #[test]
    fn test_downgrade_success() {
        let mut installer = make_installer();
        installer.install("dg", "2.0.0");
        assert!(installer.downgrade("dg", "1.0.0").is_ok());
        let p = installer
            .list_installed()
            .into_iter()
            .find(|p| p.name == "dg")
            .unwrap();
        assert_eq!(p.version, "1.0.0");
    }

    #[test]
    fn test_downgrade_not_older_fails() {
        let mut installer = make_installer();
        installer.install("dg", "1.0.0");
        assert!(installer.downgrade("dg", "2.0.0").is_err());
    }

    #[test]
    fn test_rollback_after_upgrade() {
        let mut installer = make_installer();
        installer.install("rb", "1.0.0");
        installer.upgrade("rb", "2.0.0").unwrap();
        assert_eq!(installer.rollback_count(), 1);

        let msg = installer.rollback().unwrap();
        assert!(msg.contains("rb"));
        let p = installer
            .list_installed()
            .into_iter()
            .find(|p| p.name == "rb")
            .unwrap();
        assert_eq!(p.version, "1.0.0");
    }

    #[test]
    fn test_rollback_empty_fails() {
        let mut installer = make_installer();
        assert!(installer.rollback().is_err());
    }

    #[test]
    fn test_resolve_version_from_cache() {
        let mut installer = make_installer();
        installer.add_registry_entries(
            "cached-plugin",
            vec![
                RegistryEntry {
                    name: "cached-plugin".to_string(),
                    version: "1.0.0".to_string(),
                    checksum: "abc".to_string(),
                    download_url: "https://example.com/1.0.0".to_string(),
                    size_bytes: 1000,
                    dependencies: HashMap::new(),
                },
                RegistryEntry {
                    name: "cached-plugin".to_string(),
                    version: "1.1.0".to_string(),
                    checksum: "def".to_string(),
                    download_url: "https://example.com/1.1.0".to_string(),
                    size_bytes: 1200,
                    dependencies: HashMap::new(),
                },
                RegistryEntry {
                    name: "cached-plugin".to_string(),
                    version: "2.0.0".to_string(),
                    checksum: "ghi".to_string(),
                    download_url: "https://example.com/2.0.0".to_string(),
                    size_bytes: 2000,
                    dependencies: HashMap::new(),
                },
            ],
        );

        // ^1.0.0 should resolve to 1.1.0 (highest matching major 1)
        let resolved = installer.resolve_version("cached-plugin", "^1.0.0");
        assert_eq!(resolved, Some("1.1.0".to_string()));

        // Exact match
        let resolved = installer.resolve_version("cached-plugin", "2.0.0");
        assert_eq!(resolved, Some("2.0.0".to_string()));

        // Wildcard picks highest
        let resolved = installer.resolve_version("cached-plugin", "*");
        assert_eq!(resolved, Some("2.0.0".to_string()));
    }

    #[test]
    fn test_resolve_version_no_cache() {
        let installer = make_installer();
        assert!(installer.resolve_version("unknown", "^1.0.0").is_none());
    }

    #[test]
    fn test_uninstall_blocked_by_dependent() {
        let mut installer = make_installer();
        installer.install("base-lib", "1.0.0");

        // Install a plugin that depends on base-lib
        let mut deps = HashMap::new();
        deps.insert("base-lib".to_string(), "^1.0.0".to_string());
        let manifest = PluginManifestData {
            name: "consumer".to_string(),
            version: "1.0.0".to_string(),
            description: "test".to_string(),
            author: "a".to_string(),
            license: "MIT".to_string(),
            min_host_version: None,
            dependencies: deps,
            capabilities: vec![],
            entry_point: "main.wasm".to_string(),
        };
        installer.install_from_manifest(&manifest);

        // Uninstall base-lib should fail
        let result = installer.uninstall("base-lib");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("consumer"));

        // Force uninstall should work
        assert!(installer.force_uninstall("base-lib").is_ok());
    }

    #[test]
    fn test_install_invalid_version_fails() {
        let mut installer = make_installer();
        let result = installer.install("bad-ver", "not-a-version");
        assert!(!result.success);
        assert!(result.error.unwrap().contains("Invalid version"));
    }

    #[test]
    fn test_auto_update_candidates() {
        let mut installer = make_installer();
        installer.install("a", "1.0.0");
        installer.install("b", "1.0.0");
        installer.set_auto_update("a", true).unwrap();
        installer.disable("b").unwrap();
        installer.set_auto_update("b", true).unwrap();

        let candidates = installer.auto_update_candidates();
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].name, "a");
    }

    #[test]
    fn test_install_with_missing_registry_dep() {
        let mut installer = make_installer();
        let mut deps = HashMap::new();
        deps.insert("required-dep".to_string(), "^1.0.0".to_string());
        installer.add_registry_entries(
            "dep-plugin",
            vec![RegistryEntry {
                name: "dep-plugin".to_string(),
                version: "1.0.0".to_string(),
                checksum: "abc".to_string(),
                download_url: "https://example.com".to_string(),
                size_bytes: 100,
                dependencies: deps,
            }],
        );

        let result = installer.install("dep-plugin", "1.0.0");
        assert!(!result.success);
        assert!(result.error.unwrap().contains("Missing dependencies"));
    }

    #[test]
    fn test_semver_satisfies_lte() {
        let v = SemVer::parse("1.0.0").unwrap();
        assert!(v.satisfies("<=1.0.0"));
        assert!(v.satisfies("<=2.0.0"));
        assert!(!v.satisfies("<=0.9.0"));
    }

    #[test]
    fn test_semver_satisfies_lt() {
        let v = SemVer::parse("1.0.0").unwrap();
        assert!(v.satisfies("<2.0.0"));
        assert!(!v.satisfies("<1.0.0"));
    }

    #[test]
    fn test_config_extended_defaults() {
        let config = InstallConfig::default();
        assert!(!config.registry_url.is_empty());
        assert_eq!(config.max_download_size, 50 * 1024 * 1024);
        assert_eq!(config.network_timeout, Duration::from_secs(60));
    }
}
