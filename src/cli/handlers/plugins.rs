//! Plugin CLI handler functions
//!
//! Handles plugin management from the CLI: install, uninstall, list,
//! search, validate, and update operations.

use std::path::Path;

use anyhow::{Context, Result};

use crate::plugins::{
    InstallConfig, Marketplace, PluginInstaller, PluginValidator,
};

/// Install a plugin by specifier (name@version).
pub fn handle_plugin_install(spec: &str) -> Result<()> {
    let (name, version) = parse_plugin_spec(spec);
    let config = InstallConfig::default();
    let mut installer = PluginInstaller::new(config);

    let result = installer.install(&name, &version);
    if !result.success {
        if let Some(err) = result.error {
            anyhow::bail!("Failed to install plugin '{}': {}", spec, err);
        }
    }

    println!("Plugin '{}@{}' installed successfully.", name, version);
    Ok(())
}

/// Uninstall a plugin by name.
pub fn handle_plugin_uninstall(name: &str) -> Result<()> {
    let config = InstallConfig::default();
    let mut installer = PluginInstaller::new(config);

    installer
        .uninstall(name)
        .map_err(|e| anyhow::anyhow!(e))
        .context("Failed to uninstall plugin")?;

    println!("Plugin '{}' uninstalled successfully.", name);
    Ok(())
}

/// List all installed plugins.
pub fn handle_plugin_list() -> Result<()> {
    let config = InstallConfig::default();
    let installer = PluginInstaller::new(config);

    let plugins = installer.list_installed();

    if plugins.is_empty() {
        println!("No plugins installed.");
    } else {
        println!("Installed plugins:");
        for plugin in &plugins {
            println!("  - {} v{}", plugin.name, plugin.version);
        }
    }

    Ok(())
}

/// Search the marketplace for plugins matching a query.
pub async fn handle_plugin_search(query: &str) -> Result<()> {
    let client = Marketplace::new("https://marketplace.smartcode.dev");

    let results = client
        .search(query)
        .await
        .context("Failed to search marketplace")?;

    if results.entries.is_empty() {
        println!("No plugins found matching '{}'.", query);
    } else {
        println!("Search results for '{}':", query);
        for entry in &results.entries {
            println!("  - {} : {}", entry.name, entry.description);
        }
    }

    Ok(())
}

/// Validate a plugin at the given directory path.
pub fn handle_plugin_validate(path: &Path) -> Result<()> {
    PluginValidator::validate_directory(path)
        .context("Plugin validation failed")?;

    println!("Plugin at '{}' is valid.", path.display());
    Ok(())
}

/// Update an installed plugin by name to a new version.
pub fn handle_plugin_update(name: &str) -> Result<()> {
    let config = InstallConfig::default();
    let mut installer = PluginInstaller::new(config);

    // Resolve latest version and update
    let latest = installer
        .resolve_version(name, "*")
        .ok_or_else(|| anyhow::anyhow!("No newer version found for '{}'", name))?;

    installer
        .update(name, &latest)
        .map_err(|e| anyhow::anyhow!(e))
        .context("Failed to update plugin")?;

    println!("Plugin '{}' updated to v{}.", name, latest);
    Ok(())
}

/// Parse a plugin specifier like `name@version` into (name, version).
/// If no version is given, defaults to `"latest"`.
fn parse_plugin_spec(spec: &str) -> (String, String) {
    if let Some(idx) = spec.rfind('@') {
        let name = spec[..idx].to_string();
        let version = spec[idx + 1..].to_string();
        if name.is_empty() || version.is_empty() {
            (spec.to_string(), "latest".to_string())
        } else {
            (name, version)
        }
    } else {
        (spec.to_string(), "latest".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn test_parse_plugin_spec_with_version() {
        let (name, version) = parse_plugin_spec("my-plugin@1.0.0");
        assert_eq!(name, "my-plugin");
        assert_eq!(version, "1.0.0");
    }

    #[test]
    fn test_parse_plugin_spec_without_version() {
        let (name, version) = parse_plugin_spec("my-plugin");
        assert_eq!(name, "my-plugin");
        assert_eq!(version, "latest");
    }

    #[test]
    fn test_parse_plugin_spec_empty_version() {
        let (name, version) = parse_plugin_spec("my-plugin@");
        // Fallback to treating entire string as name
        assert_eq!(name, "my-plugin@");
        assert_eq!(version, "latest");
    }

    #[test]
    fn test_parse_plugin_spec_scoped() {
        let (name, version) = parse_plugin_spec("@org/plugin@2.0.0");
        assert_eq!(name, "@org/plugin");
        assert_eq!(version, "2.0.0");
    }

    #[test]
    fn test_validate_path_display() {
        let path = PathBuf::from("/tmp/test-plugin");
        assert_eq!(path.display().to_string(), "/tmp/test-plugin");
    }
}
