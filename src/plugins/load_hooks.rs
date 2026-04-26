//! Load plugin hooks
//!
//! Loads hooks from a plugin's manifest. Hooks allow plugins to intercept
//! events like PreToolUse and PostToolUse.

use std::path::Path;
use anyhow::Result;

use super::loader::PluginManifest;

/// Load hooks from a plugin's manifest.
///
/// Currently reads from the manifest's `hooks` field, which contains
/// event names as strings. In the future, this should support structured
/// hook definitions with matchers and inline commands.
pub fn load_plugin_hooks(
    _plugin_path: &Path,
    manifest: &PluginManifest,
) -> Result<Vec<PluginHook>> {
    let mut hooks = Vec::new();

    for hook_str in &manifest.hooks {
        // Parse hook string format: "EventName" or "EventName:matcher:command"
        let parts: Vec<&str> = hook_str.splitn(3, ':').collect();
        let event = parts[0].to_string();
        let matcher = parts.get(1).map(|s| s.to_string());
        let command = parts
            .get(2)
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("echo 'Hook {} triggered'", event));

        hooks.push(PluginHook {
            event,
            command,
            matcher,
            plugin_name: manifest.name.clone(),
        });
    }

    Ok(hooks)
}

/// A hook loaded from a plugin manifest.
#[derive(Debug, Clone)]
pub struct PluginHook {
    /// Event name this hook responds to (e.g., "PreToolUse", "PostToolUse").
    pub event: String,
    /// Shell command to run when the hook fires.
    pub command: String,
    /// Optional tool name matcher (if the hook should only fire for specific tools).
    pub matcher: Option<String>,
    /// Name of the plugin this hook belongs to.
    pub plugin_name: String,
}

impl PluginHook {
    /// Check if this hook should fire for a given event and optional tool name.
    pub fn matches(&self, event: &str, tool_name: Option<&str>) -> bool {
        if self.event != event {
            return false;
        }
        match (&self.matcher, tool_name) {
            (Some(pattern), Some(tool)) => {
                // Simple glob: "*" matches all, otherwise exact match
                pattern == "*" || pattern == tool
            }
            (Some(_), None) => false, // matcher set but no tool name provided
            (None, _) => true,        // no matcher, fires for all
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use crate::plugins::loader::PluginManifest;

    fn test_manifest(hooks: Vec<String>) -> PluginManifest {
        PluginManifest {
            name: "hook-plugin".into(),
            version: "1.0.0".into(),
            description: "A hook plugin".into(),
            entry_point: "plugin.wasm".into(),
            permissions: vec![],
            author: "".into(),
            license: "".into(),
            min_host_version: None,
            tools: vec![],
            hooks,
            protocol: "wasm".into(),
            command: None,
            command_args: vec![],
        }
    }

    #[test]
    fn test_load_empty_hooks() {
        let manifest = test_manifest(vec![]);
        let hooks = load_plugin_hooks(&PathBuf::from("/tmp"), &manifest).unwrap();
        assert!(hooks.is_empty());
    }

    #[test]
    fn test_load_simple_hooks() {
        let manifest = test_manifest(vec!["PreToolUse".to_string(), "PostToolUse".to_string()]);
        let hooks = load_plugin_hooks(&PathBuf::from("/tmp"), &manifest).unwrap();
        assert_eq!(hooks.len(), 2);
        assert_eq!(hooks[0].event, "PreToolUse");
        assert_eq!(hooks[1].event, "PostToolUse");
        assert_eq!(hooks[0].plugin_name, "hook-plugin");
    }

    #[test]
    fn test_load_structured_hooks() {
        let manifest = test_manifest(vec![
            "PreToolUse:Bash:echo running".to_string(),
        ]);
        let hooks = load_plugin_hooks(&PathBuf::from("/tmp"), &manifest).unwrap();
        assert_eq!(hooks.len(), 1);
        assert_eq!(hooks[0].event, "PreToolUse");
        assert_eq!(hooks[0].matcher, Some("Bash".to_string()));
        assert_eq!(hooks[0].command, "echo running");
    }

    #[test]
    fn test_hook_matches_event() {
        let hook = PluginHook {
            event: "PreToolUse".into(),
            command: "echo test".into(),
            matcher: None,
            plugin_name: "test".into(),
        };
        assert!(hook.matches("PreToolUse", None));
        assert!(hook.matches("PreToolUse", Some("Bash")));
        assert!(!hook.matches("PostToolUse", None));
    }

    #[test]
    fn test_hook_matches_with_matcher() {
        let hook = PluginHook {
            event: "PreToolUse".into(),
            command: "echo test".into(),
            matcher: Some("Bash".into()),
            plugin_name: "test".into(),
        };
        assert!(hook.matches("PreToolUse", Some("Bash")));
        assert!(!hook.matches("PreToolUse", Some("Read")));
        assert!(!hook.matches("PreToolUse", None));
    }

    #[test]
    fn test_hook_matches_wildcard() {
        let hook = PluginHook {
            event: "PreToolUse".into(),
            command: "echo test".into(),
            matcher: Some("*".into()),
            plugin_name: "test".into(),
        };
        assert!(hook.matches("PreToolUse", Some("Bash")));
        assert!(hook.matches("PreToolUse", Some("Read")));
    }
}
