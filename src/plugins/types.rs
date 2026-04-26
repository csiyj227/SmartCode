//! Plugin type definitions
//!
//! Core types shared across the plugin subsystem: manifests, capabilities,
//! states, and events.

use std::collections::HashMap;
use std::path::PathBuf;
use serde::{Deserialize, Serialize};

/// Capability that a plugin can provide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PluginCapability {
    /// Plugin provides one or more tools (e.g. file search, code analysis).
    ToolProvider,
    /// Plugin provides lifecycle hooks (pre-commit, post-build, etc.).
    HookProvider,
    /// Plugin registers CLI commands.
    CommandProvider,
    /// Plugin provides a code formatter.
    FormatterProvider,
    /// Plugin provides a linter.
    LinterProvider,
}

impl PluginCapability {
    /// Parse from a string identifier.
    pub fn from_str_id(s: &str) -> Option<Self> {
        match s {
            "tool_provider" | "ToolProvider" => Some(PluginCapability::ToolProvider),
            "hook_provider" | "HookProvider" => Some(PluginCapability::HookProvider),
            "command_provider" | "CommandProvider" => Some(PluginCapability::CommandProvider),
            "formatter_provider" | "FormatterProvider" => Some(PluginCapability::FormatterProvider),
            "linter_provider" | "LinterProvider" => Some(PluginCapability::LinterProvider),
            _ => None,
        }
    }

    /// Return the string identifier.
    pub fn as_str(&self) -> &'static str {
        match self {
            PluginCapability::ToolProvider => "tool_provider",
            PluginCapability::HookProvider => "hook_provider",
            PluginCapability::CommandProvider => "command_provider",
            PluginCapability::FormatterProvider => "formatter_provider",
            PluginCapability::LinterProvider => "linter_provider",
        }
    }

    /// Return all known capabilities.
    pub fn all() -> &'static [PluginCapability] {
        &[
            PluginCapability::ToolProvider,
            PluginCapability::HookProvider,
            PluginCapability::CommandProvider,
            PluginCapability::FormatterProvider,
            PluginCapability::LinterProvider,
        ]
    }
}

impl std::fmt::Display for PluginCapability {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Runtime state of a plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PluginRuntimeState {
    /// Discovered on disk but not yet loaded.
    Discovered,
    /// Manifest parsed and validated.
    Validated,
    /// Plugin binary/WASM loaded into memory.
    Loaded,
    /// Plugin initialized and ready to accept requests.
    Initialized,
    /// Plugin is actively executing an action.
    Running,
    /// Plugin has been cleanly shut down.
    Stopped,
    /// Plugin encountered an error.
    Errored,
}

impl std::fmt::Display for PluginRuntimeState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            PluginRuntimeState::Discovered => "discovered",
            PluginRuntimeState::Validated => "validated",
            PluginRuntimeState::Loaded => "loaded",
            PluginRuntimeState::Initialized => "initialized",
            PluginRuntimeState::Running => "running",
            PluginRuntimeState::Stopped => "stopped",
            PluginRuntimeState::Errored => "errored",
        };
        f.write_str(s)
    }
}

/// Events emitted during a plugin lifecycle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginEvent {
    /// Plugin was loaded from disk.
    Loaded { plugin_name: String },
    /// Plugin finished initialization.
    Initialized { plugin_name: String },
    /// Plugin started executing an action.
    ActionStarted { plugin_name: String, action: String },
    /// Plugin finished executing an action.
    ActionCompleted { plugin_name: String, action: String },
    /// Plugin action failed.
    ActionFailed { plugin_name: String, action: String, error: String },
    /// Plugin was shut down.
    Shutdown { plugin_name: String },
    /// Plugin encountered a fatal error.
    Error { plugin_name: String, error: String },
}

impl PluginEvent {
    /// Return the plugin name associated with this event.
    pub fn plugin_name(&self) -> &str {
        match self {
            PluginEvent::Loaded { plugin_name }
            | PluginEvent::Initialized { plugin_name }
            | PluginEvent::ActionStarted { plugin_name, .. }
            | PluginEvent::ActionCompleted { plugin_name, .. }
            | PluginEvent::ActionFailed { plugin_name, .. }
            | PluginEvent::Shutdown { plugin_name }
            | PluginEvent::Error { plugin_name, .. } => plugin_name,
        }
    }

    /// Whether this event represents a failure.
    pub fn is_error(&self) -> bool {
        matches!(self, PluginEvent::ActionFailed { .. } | PluginEvent::Error { .. })
    }
}

/// Extended plugin manifest used by the runtime (built on top of the
/// loader-level `PluginManifest`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginDescriptor {
    /// Unique plugin identifier (must match manifest name).
    pub name: String,
    /// Semantic version string.
    pub version: String,
    /// Human-readable description.
    pub description: String,
    /// Capabilities this plugin declares.
    pub capabilities: Vec<PluginCapability>,
    /// Plugin dependencies by name and version constraint.
    pub dependencies: HashMap<String, String>,
    /// Filesystem location of the plugin.
    pub plugin_dir: PathBuf,
}

impl PluginDescriptor {
    /// Whether this plugin provides a given capability.
    pub fn has_capability(&self, cap: PluginCapability) -> bool {
        self.capabilities.contains(&cap)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_capability_roundtrip() {
        for cap in PluginCapability::all() {
            let s = cap.as_str();
            let parsed = PluginCapability::from_str_id(s);
            assert_eq!(parsed, Some(*cap));
        }
    }

    #[test]
    fn test_capability_from_unknown() {
        assert_eq!(PluginCapability::from_str_id("nonexistent"), None);
    }

    #[test]
    fn test_capability_display() {
        assert_eq!(format!("{}", PluginCapability::ToolProvider), "tool_provider");
        assert_eq!(format!("{}", PluginCapability::HookProvider), "hook_provider");
    }

    #[test]
    fn test_runtime_state_display() {
        assert_eq!(format!("{}", PluginRuntimeState::Discovered), "discovered");
        assert_eq!(format!("{}", PluginRuntimeState::Running), "running");
        assert_eq!(format!("{}", PluginRuntimeState::Errored), "errored");
    }

    #[test]
    fn test_plugin_event_name() {
        let event = PluginEvent::Loaded {
            plugin_name: "test-plugin".to_string(),
        };
        assert_eq!(event.plugin_name(), "test-plugin");
    }

    #[test]
    fn test_plugin_event_is_error() {
        let ok = PluginEvent::Initialized {
            plugin_name: "p".to_string(),
        };
        assert!(!ok.is_error());

        let err = PluginEvent::Error {
            plugin_name: "p".to_string(),
            error: "boom".to_string(),
        };
        assert!(err.is_error());

        let fail = PluginEvent::ActionFailed {
            plugin_name: "p".to_string(),
            action: "run".to_string(),
            error: "timeout".to_string(),
        };
        assert!(fail.is_error());
    }

    #[test]
    fn test_plugin_descriptor_has_capability() {
        let desc = PluginDescriptor {
            name: "my-plugin".to_string(),
            version: "1.0.0".to_string(),
            description: "test".to_string(),
            capabilities: vec![PluginCapability::ToolProvider, PluginCapability::HookProvider],
            dependencies: HashMap::new(),
            plugin_dir: PathBuf::from("/plugins/my-plugin"),
        };
        assert!(desc.has_capability(PluginCapability::ToolProvider));
        assert!(desc.has_capability(PluginCapability::HookProvider));
        assert!(!desc.has_capability(PluginCapability::CommandProvider));
    }

    #[test]
    fn test_plugin_event_action_started() {
        let event = PluginEvent::ActionStarted {
            plugin_name: "fmt".to_string(),
            action: "format_file".to_string(),
        };
        assert_eq!(event.plugin_name(), "fmt");
        assert!(!event.is_error());
    }

    #[test]
    fn test_plugin_runtime_state_eq() {
        assert_eq!(PluginRuntimeState::Loaded, PluginRuntimeState::Loaded);
        assert_ne!(PluginRuntimeState::Running, PluginRuntimeState::Stopped);
    }

    #[test]
    fn test_capability_serde_roundtrip() {
        let cap = PluginCapability::ToolProvider;
        let json = serde_json::to_string(&cap).unwrap();
        let parsed: PluginCapability = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, cap);
    }
}
