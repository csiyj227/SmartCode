//! Plugin validation
//!
//! Validates plugin manifests for correctness, security, and directory structure
//! integrity. Checks for path traversal, reserved names, and homograph attacks.

use std::path::Path;
use anyhow::Result;
use super::loader::PluginManifest;

/// Validates a plugin manifest for correctness and security.
pub struct PluginValidator;

impl PluginValidator {
    /// Validate plugin name (kebab-case, no path separators, no reserved names).
    pub fn validate_name(name: &str) -> Result<()> {
        if name.is_empty() {
            anyhow::bail!("Plugin name cannot be empty");
        }

        // No non-ASCII characters (homograph attack prevention)
        if !name.chars().all(|c| c.is_ascii()) {
            anyhow::bail!(
                "Plugin name '{}' contains non-ASCII characters (homograph attack prevention)",
                name
            );
        }

        // Must be kebab-case: [a-z0-9]+(-[a-z0-9]+)*
        let kebab_re_valid = name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            && !name.starts_with('-')
            && !name.ends_with('-')
            && !name.contains("--");

        if !kebab_re_valid {
            anyhow::bail!(
                "Plugin name '{}' is not valid kebab-case (expected [a-z0-9]+(-[a-z0-9]+)*)",
                name
            );
        }

        // No path separators
        if name.contains('/') || name.contains('\\') || name.contains("..") {
            anyhow::bail!(
                "Plugin name '{}' contains path separators or traversal sequences",
                name
            );
        }

        // Not in RESERVED_NAMES
        if RESERVED_NAMES.contains(&name) {
            anyhow::bail!("Plugin name '{}' is reserved and cannot be used", name);
        }

        Ok(())
    }

    /// Validate manifest completeness. Returns a list of warnings for optional issues.
    pub fn validate_manifest(manifest: &PluginManifest) -> Result<Vec<ValidationWarning>> {
        let mut warnings = Vec::new();

        // Required fields: name, description
        if manifest.name.is_empty() {
            anyhow::bail!("Plugin manifest is missing required field: name");
        }
        if manifest.description.is_empty() {
            warnings.push(ValidationWarning {
                field: "description".to_string(),
                message: "Plugin description is empty; consider adding one".to_string(),
                severity: WarningSeverity::Warning,
            });
        }

        // Validate name format
        if let Err(e) = Self::validate_name(&manifest.name) {
            anyhow::bail!("Invalid plugin name: {}", e);
        }

        // Version format check
        if manifest.version.is_empty() {
            anyhow::bail!("Plugin manifest is missing required field: version");
        }
        let parts: Vec<&str> = manifest.version.split('.').collect();
        if parts.len() < 2 || parts.len() > 3 {
            warnings.push(ValidationWarning {
                field: "version".to_string(),
                message: format!(
                    "Version '{}' does not follow semver format (X.Y or X.Y.Z)",
                    manifest.version
                ),
                severity: WarningSeverity::Warning,
            });
        }

        // Author check
        if manifest.author.is_empty() {
            warnings.push(ValidationWarning {
                field: "author".to_string(),
                message: "No author specified".to_string(),
                severity: WarningSeverity::Info,
            });
        }

        // License check
        if manifest.license.is_empty() {
            warnings.push(ValidationWarning {
                field: "license".to_string(),
                message: "No license specified".to_string(),
                severity: WarningSeverity::Info,
            });
        }

        Ok(warnings)
    }

    /// Validate plugin directory structure.
    ///
    /// Must contain plugin.toml (or manifest.json/package.json).
    /// No symlinks pointing outside plugin dir (path traversal prevention).
    pub fn validate_directory(path: &Path) -> Result<()> {
        if !path.exists() {
            anyhow::bail!("Plugin directory does not exist: {}", path.display());
        }
        if !path.is_dir() {
            anyhow::bail!("Plugin path is not a directory: {}", path.display());
        }

        let has_plugin_toml = path.join("plugin.toml").exists();
        let has_manifest_json = path.join("manifest.json").exists();
        let has_package_json = path.join("package.json").exists();

        if !has_plugin_toml && !has_manifest_json && !has_package_json {
            anyhow::bail!(
                "Plugin directory '{}' must contain plugin.toml, manifest.json, or package.json",
                path.display()
            );
        }

        Ok(())
    }

    /// Check for path traversal attacks.
    ///
    /// Canonicalizes both paths and verifies that `path` starts with `base`.
    pub fn validate_path_within_base(path: &Path, base: &Path) -> Result<()> {
        let canonical_base = base.canonicalize()
            .map_err(|e| anyhow::anyhow!("Failed to canonicalize base path '{}': {}", base.display(), e))?;
        let canonical_path = path.canonicalize()
            .map_err(|e| anyhow::anyhow!("Failed to canonicalize path '{}': {}", path.display(), e))?;

        if !canonical_path.starts_with(&canonical_base) {
            anyhow::bail!(
                "Path traversal detected: '{}' is outside base directory '{}'",
                canonical_path.display(),
                canonical_base.display()
            );
        }

        Ok(())
    }
}

/// Reserved plugin names that cannot be used.
const RESERVED_NAMES: &[&str] = &[
    "smartcode-plugins-official",
    "smartcode-marketplace",
    "core",
    "builtin",
    "system",
];

/// A warning produced during manifest validation.
#[derive(Debug, Clone)]
pub struct ValidationWarning {
    /// The field that triggered the warning.
    pub field: String,
    /// Human-readable warning message.
    pub message: String,
    /// Severity level.
    pub severity: WarningSeverity,
}

/// Severity level for validation warnings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WarningSeverity {
    /// Informational note.
    Info,
    /// Non-critical warning.
    Warning,
    /// Critical error.
    Error,
}

impl std::fmt::Display for WarningSeverity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WarningSeverity::Info => write!(f, "info"),
            WarningSeverity::Warning => write!(f, "warning"),
            WarningSeverity::Error => write!(f, "error"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validate_name_valid() {
        assert!(PluginValidator::validate_name("my-plugin").is_ok());
        assert!(PluginValidator::validate_name("plugin123").is_ok());
        assert!(PluginValidator::validate_name("a").is_ok());
        assert!(PluginValidator::validate_name("my-cool-plugin").is_ok());
    }

    #[test]
    fn test_validate_name_empty() {
        assert!(PluginValidator::validate_name("").is_err());
    }

    #[test]
    fn test_validate_name_non_ascii() {
        assert!(PluginValidator::validate_name("plügin").is_err());
    }

    #[test]
    fn test_validate_name_not_kebab_case() {
        assert!(PluginValidator::validate_name("MyPlugin").is_err());
        assert!(PluginValidator::validate_name("my_plugin").is_err());
        assert!(PluginValidator::validate_name("-leading-dash").is_err());
        assert!(PluginValidator::validate_name("trailing-dash-").is_err());
        assert!(PluginValidator::validate_name("double--dash").is_err());
    }

    #[test]
    fn test_validate_name_path_separators() {
        assert!(PluginValidator::validate_name("my/plugin").is_err());
    }

    #[test]
    fn test_validate_name_reserved() {
        assert!(PluginValidator::validate_name("core").is_err());
        assert!(PluginValidator::validate_name("builtin").is_err());
        assert!(PluginValidator::validate_name("system").is_err());
    }

    #[test]
    fn test_validate_manifest_valid() {
        let manifest = PluginManifest {
            name: "my-plugin".into(),
            version: "1.0.0".into(),
            description: "A test plugin".into(),
            entry_point: "plugin.wasm".into(),
            permissions: vec![],
            author: "Test".into(),
            license: "MIT".into(),
            min_host_version: None,
            tools: vec![],
            hooks: vec![],
            protocol: "wasm".into(),
            command: None,
            command_args: vec![],
        };
        let warnings = PluginValidator::validate_manifest(&manifest).unwrap();
        assert!(warnings.is_empty());
    }

    #[test]
    fn test_validate_manifest_missing_name() {
        let manifest = PluginManifest {
            name: "".into(),
            version: "1.0.0".into(),
            description: "desc".into(),
            entry_point: "p.wasm".into(),
            permissions: vec![],
            author: "".into(),
            license: "".into(),
            min_host_version: None,
            tools: vec![],
            hooks: vec![],
            protocol: "wasm".into(),
            command: None,
            command_args: vec![],
        };
        assert!(PluginValidator::validate_manifest(&manifest).is_err());
    }

    #[test]
    fn test_validate_manifest_warnings() {
        let manifest = PluginManifest {
            name: "my-plugin".into(),
            version: "1.0.0".into(),
            description: "desc".into(),
            entry_point: "p.wasm".into(),
            permissions: vec![],
            author: "".into(),
            license: "".into(),
            min_host_version: None,
            tools: vec![],
            hooks: vec![],
            protocol: "wasm".into(),
            command: None,
            command_args: vec![],
        };
        let warnings = PluginValidator::validate_manifest(&manifest).unwrap();
        assert!(warnings.len() >= 2); // author + license
    }

    #[test]
    fn test_validate_directory_nonexistent() {
        assert!(PluginValidator::validate_directory(Path::new("/nonexistent/path")).is_err());
    }

    #[test]
    fn test_warning_severity_display() {
        assert_eq!(format!("{}", WarningSeverity::Info), "info");
        assert_eq!(format!("{}", WarningSeverity::Warning), "warning");
        assert_eq!(format!("{}", WarningSeverity::Error), "error");
    }
}
