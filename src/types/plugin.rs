use serde::{Deserialize, Serialize};

/// Definition of a tool provided by a plugin.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginToolDef {
    /// Tool name as it appears in the tool-use API.
    pub name: String,
    /// Human-readable description of the tool.
    pub description: String,
    /// Optional JSON Schema describing the tool's input.
    pub input_schema: Option<serde_json::Value>,
}

/// Manifest describing a plugin's metadata and capabilities.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginManifest {
    /// Unique plugin name.
    pub name: String,
    /// Semantic version string.
    pub version: String,
    /// Optional description of the plugin.
    pub description: Option<String>,
    /// Optional author name.
    pub author: Option<String>,
    /// Entry point path (relative to plugin root).
    pub entry_point: String,
    /// Permissions the plugin requires.
    pub permissions: Vec<String>,
    /// Tools the plugin provides.
    pub tools: Vec<PluginToolDef>,
    /// Hook event names the plugin subscribes to.
    pub hooks: Vec<String>,
}

/// Lifecycle state of a plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PluginState {
    NotInstalled,
    Installing,
    Installed,
    Active,
    Failed(String),
    Disabled,
}

/// A plugin that has been loaded into memory.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoadedPlugin {
    /// The plugin's manifest.
    pub manifest: PluginManifest,
    /// Current lifecycle state.
    pub state: PluginState,
    /// Unix timestamp (seconds) when the plugin was loaded, if it has been.
    pub loaded_at: Option<u64>,
}

impl PluginManifest {
    /// Create a minimal manifest for testing or placeholder use.
    pub fn new(name: &str, version: &str, entry_point: &str) -> Self {
        Self {
            name: name.to_string(),
            version: version.to_string(),
            description: None,
            author: None,
            entry_point: entry_point.to_string(),
            permissions: Vec::new(),
            tools: Vec::new(),
            hooks: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_plugin_manifest_new() {
        let m = PluginManifest::new("my-plugin", "1.0.0", "index.js");
        assert_eq!(m.name, "my-plugin");
        assert_eq!(m.version, "1.0.0");
        assert!(m.description.is_none());
        assert!(m.tools.is_empty());
    }

    #[test]
    fn test_plugin_state_variants() {
        let states = vec![
            PluginState::NotInstalled,
            PluginState::Installing,
            PluginState::Installed,
            PluginState::Active,
            PluginState::Failed("timeout".to_string()),
            PluginState::Disabled,
        ];
        for state in states {
            let json = serde_json::to_string(&state).unwrap();
            let back: PluginState = serde_json::from_str(&json).unwrap();
            assert_eq!(back, state);
        }
    }

    #[test]
    fn test_loaded_plugin() {
        let plugin = LoadedPlugin {
            manifest: PluginManifest::new("test", "0.1.0", "main.rs"),
            state: PluginState::Active,
            loaded_at: Some(1700000000),
        };
        assert_eq!(plugin.state, PluginState::Active);
        assert_eq!(plugin.loaded_at, Some(1700000000));
    }

    #[test]
    fn test_plugin_tool_def_serialization() {
        let tool = PluginToolDef {
            name: "lint".to_string(),
            description: "Run linter".to_string(),
            input_schema: Some(serde_json::json!({"type": "object"})),
        };
        let json = serde_json::to_string(&tool).unwrap();
        let back: PluginToolDef = serde_json::from_str(&json).unwrap();
        assert_eq!(back.name, "lint");
        assert!(back.input_schema.is_some());
    }
}
