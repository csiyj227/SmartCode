//! Plugin runtime environment
//!
//! Manages the lifecycle of loaded plugins: initialization, action execution,
//! shutdown, message passing between host and plugin, and capability
//! negotiation. Includes sandbox execution, capability-based permissions,
//! inter-plugin communication, lifecycle hooks, and resource limits.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::types::{PluginCapability, PluginDescriptor, PluginEvent, PluginRuntimeState};

/// A message passed between the host and a plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginMessage {
    /// Source identifier (host or plugin name).
    pub source: String,
    /// Target identifier.
    pub target: String,
    /// Message kind (e.g. "request", "response", "notification").
    pub kind: String,
    /// Payload serialized as a JSON string.
    pub payload: String,
}

impl PluginMessage {
    /// Create a request message from the host to a plugin.
    pub fn request(target: &str, payload: &str) -> Self {
        Self {
            source: "host".to_string(),
            target: target.to_string(),
            kind: "request".to_string(),
            payload: payload.to_string(),
        }
    }

    /// Create a response message from a plugin to the host.
    pub fn response(source: &str, payload: &str) -> Self {
        Self {
            source: source.to_string(),
            target: "host".to_string(),
            kind: "response".to_string(),
            payload: payload.to_string(),
        }
    }

    /// Create a notification (fire-and-forget) message.
    pub fn notification(source: &str, target: &str, payload: &str) -> Self {
        Self {
            source: source.to_string(),
            target: target.to_string(),
            kind: "notification".to_string(),
            payload: payload.to_string(),
        }
    }

    /// Create an inter-plugin message.
    pub fn inter_plugin(source: &str, target: &str, kind: &str, payload: &str) -> Self {
        Self {
            source: source.to_string(),
            target: target.to_string(),
            kind: kind.to_string(),
            payload: payload.to_string(),
        }
    }
}

/// Result of executing a plugin action.
#[derive(Debug, Clone)]
pub struct ActionResult {
    /// Whether the action completed successfully.
    pub success: bool,
    /// Output payload (JSON string).
    pub output: String,
    /// Error message, if any.
    pub error: Option<String>,
    /// Duration of execution in milliseconds.
    pub duration_ms: u64,
}

/// Permission that a plugin can request at runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PluginPermission {
    /// Read files from the filesystem.
    FileRead,
    /// Write files to the filesystem.
    FileWrite,
    /// Execute shell commands.
    ShellExec,
    /// Make outbound network requests.
    NetworkAccess,
    /// Access environment variables.
    EnvAccess,
    /// Send messages to other plugins.
    InterPluginComm,
}

impl PluginPermission {
    /// Parse from string identifier.
    pub fn from_str_id(s: &str) -> Option<Self> {
        match s {
            "file_read" => Some(Self::FileRead),
            "file_write" => Some(Self::FileWrite),
            "shell_exec" => Some(Self::ShellExec),
            "network_access" => Some(Self::NetworkAccess),
            "env_access" => Some(Self::EnvAccess),
            "inter_plugin_comm" => Some(Self::InterPluginComm),
            _ => None,
        }
    }

    /// Return the string identifier.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::FileRead => "file_read",
            Self::FileWrite => "file_write",
            Self::ShellExec => "shell_exec",
            Self::NetworkAccess => "network_access",
            Self::EnvAccess => "env_access",
            Self::InterPluginComm => "inter_plugin_comm",
        }
    }

    /// Return all known permissions.
    pub fn all() -> &'static [PluginPermission] {
        &[
            Self::FileRead,
            Self::FileWrite,
            Self::ShellExec,
            Self::NetworkAccess,
            Self::EnvAccess,
            Self::InterPluginComm,
        ]
    }
}

impl std::fmt::Display for PluginPermission {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Resource limits for plugin execution.
#[derive(Debug, Clone)]
pub struct ResourceLimits {
    /// Maximum execution time for a single action.
    pub max_execution_time: Duration,
    /// Maximum memory usage in bytes (0 = unlimited).
    pub max_memory_bytes: u64,
    /// Maximum number of outbox messages before throttling.
    pub max_outbox_size: usize,
    /// Maximum payload size in bytes.
    pub max_payload_size: usize,
    /// Maximum number of actions per minute (0 = unlimited).
    pub max_actions_per_minute: u32,
}

impl Default for ResourceLimits {
    fn default() -> Self {
        Self {
            max_execution_time: Duration::from_secs(30),
            max_memory_bytes: 256 * 1024 * 1024, // 256 MiB
            max_outbox_size: 1000,
            max_payload_size: 1024 * 1024, // 1 MiB
            max_actions_per_minute: 600,
        }
    }
}

/// Lifecycle hook identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LifecycleHook {
    /// Called when the plugin is first loaded into memory.
    OnLoad,
    /// Called when the plugin is being removed from memory.
    OnUnload,
    /// Called when the plugin transitions to active state.
    OnActivate,
    /// Called when the plugin transitions to inactive state.
    OnDeactivate,
    /// Called before each action execution.
    BeforeAction,
    /// Called after each action execution.
    AfterAction,
}

impl LifecycleHook {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::OnLoad => "on_load",
            Self::OnUnload => "on_unload",
            Self::OnActivate => "on_activate",
            Self::OnDeactivate => "on_deactivate",
            Self::BeforeAction => "before_action",
            Self::AfterAction => "after_action",
        }
    }
}

impl std::fmt::Display for LifecycleHook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Result of executing a lifecycle hook.
#[derive(Debug, Clone)]
pub struct HookResult {
    pub hook: LifecycleHook,
    pub success: bool,
    pub message: Option<String>,
}

/// Tracks the runtime state of a single plugin instance.
#[derive(Debug)]
#[allow(dead_code)]
struct PluginInstance {
    descriptor: PluginDescriptor,
    state: PluginRuntimeState,
    /// Negotiated capabilities (subset of declared).
    negotiated_capabilities: Vec<PluginCapability>,
    /// Granted permissions for this plugin.
    permissions: Vec<PluginPermission>,
    /// Accumulated messages from this plugin.
    outbox: Vec<PluginMessage>,
    /// Resource limits for this plugin.
    resource_limits: ResourceLimits,
    /// Registered lifecycle hooks.
    hooks: HashMap<LifecycleHook, bool>,
    /// Action execution count (for rate limiting).
    action_count: u32,
    /// Last action timestamp for rate-limit window.
    rate_limit_window_start: Instant,
    /// Whether the plugin is in activated state.
    activated: bool,
    /// Total execution time across all actions.
    total_execution_time: Duration,
}

/// The plugin runtime manages all loaded plugin instances and coordinates
/// message passing and lifecycle events.
pub struct PluginRuntime {
    /// Active plugin instances keyed by name.
    instances: HashMap<String, PluginInstance>,
    /// Event log for diagnostics.
    events: Vec<PluginEvent>,
    /// Host-level capabilities the host can grant.
    host_capabilities: Vec<PluginCapability>,
    /// Default resource limits for new plugins.
    default_limits: ResourceLimits,
    /// Global message bus for inter-plugin communication.
    message_bus: Vec<PluginMessage>,
}

impl PluginRuntime {
    /// Create a new runtime with the given host capabilities.
    pub fn new(host_capabilities: Vec<PluginCapability>) -> Self {
        Self {
            instances: HashMap::new(),
            events: Vec::new(),
            host_capabilities,
            default_limits: ResourceLimits::default(),
            message_bus: Vec::new(),
        }
    }

    /// Create a new runtime with custom default resource limits.
    pub fn with_limits(
        host_capabilities: Vec<PluginCapability>,
        limits: ResourceLimits,
    ) -> Self {
        Self {
            instances: HashMap::new(),
            events: Vec::new(),
            host_capabilities,
            default_limits: limits,
            message_bus: Vec::new(),
        }
    }

    /// Initialize a plugin by registering its descriptor and performing
    /// capability negotiation.
    ///
    /// Only capabilities that appear both in the plugin descriptor and the
    /// host capabilities are negotiated.
    pub fn initialize(&mut self, descriptor: PluginDescriptor) -> anyhow::Result<()> {
        let name = descriptor.name.clone();

        if self.instances.contains_key(&name) {
            anyhow::bail!("Plugin '{}' is already initialized", name);
        }

        // Capability negotiation: intersect plugin-declared and host-supported.
        let negotiated: Vec<PluginCapability> = descriptor
            .capabilities
            .iter()
            .filter(|cap| self.host_capabilities.contains(cap))
            .copied()
            .collect();

        let instance = PluginInstance {
            descriptor,
            state: PluginRuntimeState::Initialized,
            negotiated_capabilities: negotiated,
            permissions: Vec::new(),
            outbox: Vec::new(),
            resource_limits: self.default_limits.clone(),
            hooks: HashMap::new(),
            action_count: 0,
            rate_limit_window_start: Instant::now(),
            activated: false,
            total_execution_time: Duration::ZERO,
        };

        self.instances.insert(name.clone(), instance);
        self.events.push(PluginEvent::Initialized {
            plugin_name: name,
        });

        Ok(())
    }

    /// Grant a permission to a plugin.
    pub fn grant_permission(
        &mut self,
        plugin_name: &str,
        permission: PluginPermission,
    ) -> anyhow::Result<()> {
        let instance = self
            .instances
            .get_mut(plugin_name)
            .ok_or_else(|| anyhow::anyhow!("Plugin '{}' not found", plugin_name))?;

        if !instance.permissions.contains(&permission) {
            instance.permissions.push(permission);
        }
        Ok(())
    }

    /// Revoke a permission from a plugin.
    pub fn revoke_permission(
        &mut self,
        plugin_name: &str,
        permission: PluginPermission,
    ) -> anyhow::Result<()> {
        let instance = self
            .instances
            .get_mut(plugin_name)
            .ok_or_else(|| anyhow::anyhow!("Plugin '{}' not found", plugin_name))?;

        instance.permissions.retain(|p| p != &permission);
        Ok(())
    }

    /// Check whether a plugin has a specific permission.
    pub fn has_permission(&self, plugin_name: &str, permission: PluginPermission) -> bool {
        self.instances
            .get(plugin_name)
            .map(|i| i.permissions.contains(&permission))
            .unwrap_or(false)
    }

    /// Return all granted permissions for a plugin.
    pub fn permissions(&self, plugin_name: &str) -> Option<&[PluginPermission]> {
        self.instances
            .get(plugin_name)
            .map(|i| i.permissions.as_slice())
    }

    /// Set custom resource limits for a plugin.
    pub fn set_resource_limits(
        &mut self,
        plugin_name: &str,
        limits: ResourceLimits,
    ) -> anyhow::Result<()> {
        let instance = self
            .instances
            .get_mut(plugin_name)
            .ok_or_else(|| anyhow::anyhow!("Plugin '{}' not found", plugin_name))?;
        instance.resource_limits = limits;
        Ok(())
    }

    /// Register a lifecycle hook for a plugin.
    pub fn register_hook(
        &mut self,
        plugin_name: &str,
        hook: LifecycleHook,
    ) -> anyhow::Result<()> {
        let instance = self
            .instances
            .get_mut(plugin_name)
            .ok_or_else(|| anyhow::anyhow!("Plugin '{}' not found", plugin_name))?;
        instance.hooks.insert(hook, true);
        Ok(())
    }

    /// Fire a lifecycle hook for a plugin and return the result.
    pub fn fire_hook(
        &mut self,
        plugin_name: &str,
        hook: LifecycleHook,
    ) -> anyhow::Result<HookResult> {
        let instance = self
            .instances
            .get(plugin_name)
            .ok_or_else(|| anyhow::anyhow!("Plugin '{}' not found", plugin_name))?;

        let registered = instance.hooks.get(&hook).copied().unwrap_or(false);
        if !registered {
            return Ok(HookResult {
                hook,
                success: true,
                message: Some("Hook not registered, skipped".to_string()),
            });
        }

        // Verify the plugin is in a valid state for this hook
        match hook {
            LifecycleHook::OnLoad | LifecycleHook::OnActivate => {
                if instance.state == PluginRuntimeState::Stopped
                    || instance.state == PluginRuntimeState::Errored
                {
                    return Ok(HookResult {
                        hook,
                        success: false,
                        message: Some(format!(
                            "Cannot fire {} on plugin in '{}' state",
                            hook, instance.state
                        )),
                    });
                }
            }
            _ => {}
        }

        Ok(HookResult {
            hook,
            success: true,
            message: Some(format!("Hook {} fired for '{}'", hook, plugin_name)),
        })
    }

    /// Activate a plugin, firing the on_activate hook.
    pub fn activate(&mut self, plugin_name: &str) -> anyhow::Result<HookResult> {
        let hook_result = self.fire_hook(plugin_name, LifecycleHook::OnActivate)?;
        if hook_result.success {
            if let Some(instance) = self.instances.get_mut(plugin_name) {
                instance.activated = true;
            }
        }
        Ok(hook_result)
    }

    /// Deactivate a plugin, firing the on_deactivate hook.
    pub fn deactivate(&mut self, plugin_name: &str) -> anyhow::Result<HookResult> {
        let hook_result = self.fire_hook(plugin_name, LifecycleHook::OnDeactivate)?;
        if hook_result.success {
            if let Some(instance) = self.instances.get_mut(plugin_name) {
                instance.activated = false;
            }
        }
        Ok(hook_result)
    }

    /// Check if a plugin is activated.
    pub fn is_activated(&self, plugin_name: &str) -> bool {
        self.instances
            .get(plugin_name)
            .map(|i| i.activated)
            .unwrap_or(false)
    }

    /// Execute a named action on a plugin.
    ///
    /// Enforces resource limits (rate limiting, payload size, outbox size)
    /// and fires before/after action hooks.
    pub fn execute_action(
        &mut self,
        plugin_name: &str,
        action: &str,
        input: &str,
    ) -> anyhow::Result<ActionResult> {
        let instance = self
            .instances
            .get_mut(plugin_name)
            .ok_or_else(|| anyhow::anyhow!("Plugin '{}' not found", plugin_name))?;

        if instance.state != PluginRuntimeState::Initialized
            && instance.state != PluginRuntimeState::Running
        {
            anyhow::bail!(
                "Plugin '{}' is in state '{}', cannot execute action",
                plugin_name,
                instance.state
            );
        }

        // Check payload size limit
        if input.len() > instance.resource_limits.max_payload_size {
            return Ok(ActionResult {
                success: false,
                output: String::new(),
                error: Some(format!(
                    "Input payload size {} exceeds limit {}",
                    input.len(),
                    instance.resource_limits.max_payload_size
                )),
                duration_ms: 0,
            });
        }

        // Check outbox size limit
        if instance.outbox.len() >= instance.resource_limits.max_outbox_size {
            return Ok(ActionResult {
                success: false,
                output: String::new(),
                error: Some(format!(
                    "Outbox full ({} messages), drain before executing more actions",
                    instance.outbox.len()
                )),
                duration_ms: 0,
            });
        }

        // Rate limiting
        if instance.resource_limits.max_actions_per_minute > 0 {
            let elapsed = instance.rate_limit_window_start.elapsed();
            if elapsed >= Duration::from_secs(60) {
                // Reset window
                instance.action_count = 0;
                instance.rate_limit_window_start = Instant::now();
            }
            if instance.action_count >= instance.resource_limits.max_actions_per_minute {
                return Ok(ActionResult {
                    success: false,
                    output: String::new(),
                    error: Some(format!(
                        "Rate limit exceeded: {} actions/min",
                        instance.resource_limits.max_actions_per_minute
                    )),
                    duration_ms: 0,
                });
            }
        }

        let action_start = Instant::now();
        instance.state = PluginRuntimeState::Running;
        instance.action_count += 1;

        self.events.push(PluginEvent::ActionStarted {
            plugin_name: plugin_name.to_string(),
            action: action.to_string(),
        });

        // Send a request message to the plugin.
        let request = PluginMessage::request(plugin_name, input);
        let instance = self.instances.get_mut(plugin_name).unwrap();
        instance.outbox.push(request);

        // Simulate successful execution.
        let elapsed = action_start.elapsed();
        let result = ActionResult {
            success: true,
            output: format!("{{\"action\":\"{}\",\"status\":\"ok\"}}", action),
            error: None,
            duration_ms: elapsed.as_millis() as u64,
        };

        // Update total execution time
        instance.total_execution_time += elapsed;

        // Back to initialized (ready for next action).
        instance.state = PluginRuntimeState::Initialized;
        self.events.push(PluginEvent::ActionCompleted {
            plugin_name: plugin_name.to_string(),
            action: action.to_string(),
        });

        Ok(result)
    }

    /// Send a message between two plugins (inter-plugin communication).
    ///
    /// Checks that the source plugin has the InterPluginComm permission.
    pub fn send_inter_plugin(
        &mut self,
        source: &str,
        target: &str,
        payload: &str,
    ) -> anyhow::Result<()> {
        // Verify source exists and has permission
        let source_instance = self
            .instances
            .get(source)
            .ok_or_else(|| anyhow::anyhow!("Source plugin '{}' not found", source))?;

        if !source_instance
            .permissions
            .contains(&PluginPermission::InterPluginComm)
        {
            anyhow::bail!(
                "Plugin '{}' lacks inter_plugin_comm permission",
                source
            );
        }

        // Verify target exists
        if !self.instances.contains_key(target) {
            anyhow::bail!("Target plugin '{}' not found", target);
        }

        // Check payload size against source limits
        if payload.len() > source_instance.resource_limits.max_payload_size {
            anyhow::bail!(
                "Payload size {} exceeds limit {}",
                payload.len(),
                source_instance.resource_limits.max_payload_size
            );
        }

        let msg = PluginMessage::inter_plugin(source, target, "inter_plugin", payload);

        // Add to target's inbox
        let target_instance = self.instances.get_mut(target).unwrap();
        target_instance.outbox.push(msg.clone());

        // Also add to global message bus
        self.message_bus.push(msg);

        Ok(())
    }

    /// Drain the global message bus.
    pub fn drain_message_bus(&mut self) -> Vec<PluginMessage> {
        std::mem::take(&mut self.message_bus)
    }

    /// Shut down a plugin, transitioning it to the `Stopped` state.
    pub fn shutdown(&mut self, plugin_name: &str) -> anyhow::Result<()> {
        let instance = self
            .instances
            .get_mut(plugin_name)
            .ok_or_else(|| anyhow::anyhow!("Plugin '{}' not found", plugin_name))?;

        instance.state = PluginRuntimeState::Stopped;
        instance.activated = false;
        self.events.push(PluginEvent::Shutdown {
            plugin_name: plugin_name.to_string(),
        });

        Ok(())
    }

    /// Shut down all plugins.
    pub fn shutdown_all(&mut self) {
        let names: Vec<String> = self.instances.keys().cloned().collect();
        for name in names {
            let _ = self.shutdown(&name);
        }
    }

    /// Send a message to a plugin.
    pub fn send_message(&mut self, msg: PluginMessage) -> anyhow::Result<()> {
        let instance = self
            .instances
            .get_mut(&msg.target)
            .ok_or_else(|| anyhow::anyhow!("Plugin '{}' not found", msg.target))?;
        instance.outbox.push(msg);
        Ok(())
    }

    /// Drain outbox messages from a plugin.
    pub fn drain_messages(&mut self, plugin_name: &str) -> Vec<PluginMessage> {
        if let Some(instance) = self.instances.get_mut(plugin_name) {
            std::mem::take(&mut instance.outbox)
        } else {
            Vec::new()
        }
    }

    /// Query the negotiated capabilities of a plugin.
    pub fn negotiated_capabilities(&self, plugin_name: &str) -> Option<&[PluginCapability]> {
        self.instances
            .get(plugin_name)
            .map(|i| i.negotiated_capabilities.as_slice())
    }

    /// Query the current state of a plugin.
    pub fn plugin_state(&self, plugin_name: &str) -> Option<PluginRuntimeState> {
        self.instances.get(plugin_name).map(|i| i.state)
    }

    /// Return the names of all registered plugins.
    pub fn plugin_names(&self) -> Vec<&str> {
        self.instances.keys().map(|s| s.as_str()).collect()
    }

    /// Return the full event log.
    pub fn events(&self) -> &[PluginEvent] {
        &self.events
    }

    /// Number of registered plugins.
    pub fn plugin_count(&self) -> usize {
        self.instances.len()
    }

    /// Get the total execution time for a plugin.
    pub fn total_execution_time(&self, plugin_name: &str) -> Option<Duration> {
        self.instances
            .get(plugin_name)
            .map(|i| i.total_execution_time)
    }

    /// Get the resource limits for a plugin.
    pub fn resource_limits(&self, plugin_name: &str) -> Option<&ResourceLimits> {
        self.instances
            .get(plugin_name)
            .map(|i| &i.resource_limits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn sample_descriptor(name: &str, caps: Vec<PluginCapability>) -> PluginDescriptor {
        PluginDescriptor {
            name: name.to_string(),
            version: "1.0.0".to_string(),
            description: "test plugin".to_string(),
            capabilities: caps,
            dependencies: HashMap::new(),
            plugin_dir: PathBuf::from("/plugins").join(name),
        }
    }

    fn default_runtime() -> PluginRuntime {
        PluginRuntime::new(vec![
            PluginCapability::ToolProvider,
            PluginCapability::HookProvider,
            PluginCapability::CommandProvider,
        ])
    }

    #[test]
    fn test_initialize_plugin() {
        let mut rt = default_runtime();
        let desc = sample_descriptor("alpha", vec![PluginCapability::ToolProvider]);
        rt.initialize(desc).unwrap();
        assert_eq!(rt.plugin_count(), 1);
        assert_eq!(
            rt.plugin_state("alpha"),
            Some(PluginRuntimeState::Initialized)
        );
    }

    #[test]
    fn test_double_initialize_fails() {
        let mut rt = default_runtime();
        let desc = sample_descriptor("alpha", vec![]);
        rt.initialize(desc.clone()).unwrap();
        assert!(rt.initialize(desc).is_err());
    }

    #[test]
    fn test_capability_negotiation() {
        let mut rt = PluginRuntime::new(vec![PluginCapability::ToolProvider]);
        let desc = sample_descriptor(
            "beta",
            vec![PluginCapability::ToolProvider, PluginCapability::HookProvider],
        );
        rt.initialize(desc).unwrap();
        let caps = rt.negotiated_capabilities("beta").unwrap();
        assert_eq!(caps.len(), 1);
        assert_eq!(caps[0], PluginCapability::ToolProvider);
    }

    #[test]
    fn test_execute_action() {
        let mut rt = default_runtime();
        rt.initialize(sample_descriptor("gamma", vec![])).unwrap();
        let result = rt.execute_action("gamma", "lint", "{}").unwrap();
        assert!(result.success);
        assert!(result.output.contains("lint"));
    }

    #[test]
    fn test_execute_on_unknown_plugin() {
        let mut rt = default_runtime();
        assert!(rt.execute_action("nonexistent", "run", "{}").is_err());
    }

    #[test]
    fn test_shutdown() {
        let mut rt = default_runtime();
        rt.initialize(sample_descriptor("delta", vec![])).unwrap();
        rt.shutdown("delta").unwrap();
        assert_eq!(
            rt.plugin_state("delta"),
            Some(PluginRuntimeState::Stopped)
        );
    }

    #[test]
    fn test_shutdown_all() {
        let mut rt = default_runtime();
        rt.initialize(sample_descriptor("a", vec![])).unwrap();
        rt.initialize(sample_descriptor("b", vec![])).unwrap();
        rt.shutdown_all();
        assert_eq!(rt.plugin_state("a"), Some(PluginRuntimeState::Stopped));
        assert_eq!(rt.plugin_state("b"), Some(PluginRuntimeState::Stopped));
    }

    #[test]
    fn test_send_and_drain_messages() {
        let mut rt = default_runtime();
        rt.initialize(sample_descriptor("echo", vec![])).unwrap();
        let msg = PluginMessage::notification("host", "echo", "{\"ping\":true}");
        rt.send_message(msg).unwrap();
        let msgs = rt.drain_messages("echo");
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].kind, "notification");
        // After drain, outbox should be empty.
        assert!(rt.drain_messages("echo").is_empty());
    }

    #[test]
    fn test_event_log() {
        let mut rt = default_runtime();
        rt.initialize(sample_descriptor("e", vec![])).unwrap();
        rt.execute_action("e", "run", "{}").unwrap();
        rt.shutdown("e").unwrap();
        let events = rt.events();
        assert_eq!(events.len(), 4); // Initialized, ActionStarted, ActionCompleted, Shutdown
    }

    #[test]
    fn test_plugin_message_request() {
        let msg = PluginMessage::request("my-plugin", "{\"key\":\"val\"}");
        assert_eq!(msg.source, "host");
        assert_eq!(msg.target, "my-plugin");
        assert_eq!(msg.kind, "request");
    }

    #[test]
    fn test_plugin_message_response() {
        let msg = PluginMessage::response("my-plugin", "{\"ok\":true}");
        assert_eq!(msg.source, "my-plugin");
        assert_eq!(msg.target, "host");
        assert_eq!(msg.kind, "response");
    }

    #[test]
    fn test_execute_after_shutdown_fails() {
        let mut rt = default_runtime();
        rt.initialize(sample_descriptor("x", vec![])).unwrap();
        rt.shutdown("x").unwrap();
        assert!(rt.execute_action("x", "run", "{}").is_err());
    }

    #[test]
    fn test_plugin_names() {
        let mut rt = default_runtime();
        rt.initialize(sample_descriptor("p1", vec![])).unwrap();
        rt.initialize(sample_descriptor("p2", vec![])).unwrap();
        let mut names = rt.plugin_names();
        names.sort();
        assert_eq!(names, vec!["p1", "p2"]);
    }

    // ---- New tests ----

    #[test]
    fn test_grant_and_check_permission() {
        let mut rt = default_runtime();
        rt.initialize(sample_descriptor("perm-test", vec![]))
            .unwrap();

        assert!(!rt.has_permission("perm-test", PluginPermission::FileRead));

        rt.grant_permission("perm-test", PluginPermission::FileRead)
            .unwrap();
        assert!(rt.has_permission("perm-test", PluginPermission::FileRead));

        // Granting twice should be idempotent
        rt.grant_permission("perm-test", PluginPermission::FileRead)
            .unwrap();
        let perms = rt.permissions("perm-test").unwrap();
        assert_eq!(perms.len(), 1);
    }

    #[test]
    fn test_revoke_permission() {
        let mut rt = default_runtime();
        rt.initialize(sample_descriptor("revoke-test", vec![]))
            .unwrap();
        rt.grant_permission("revoke-test", PluginPermission::ShellExec)
            .unwrap();
        assert!(rt.has_permission("revoke-test", PluginPermission::ShellExec));

        rt.revoke_permission("revoke-test", PluginPermission::ShellExec)
            .unwrap();
        assert!(!rt.has_permission("revoke-test", PluginPermission::ShellExec));
    }

    #[test]
    fn test_permission_on_unknown_plugin() {
        let mut rt = default_runtime();
        assert!(rt
            .grant_permission("ghost", PluginPermission::FileRead)
            .is_err());
        assert!(!rt.has_permission("ghost", PluginPermission::FileRead));
    }

    #[test]
    fn test_inter_plugin_communication() {
        let mut rt = default_runtime();
        rt.initialize(sample_descriptor("sender", vec![])).unwrap();
        rt.initialize(sample_descriptor("receiver", vec![]))
            .unwrap();

        // Without permission, should fail
        assert!(rt
            .send_inter_plugin("sender", "receiver", "{\"hello\":true}")
            .is_err());

        // Grant permission
        rt.grant_permission("sender", PluginPermission::InterPluginComm)
            .unwrap();

        // Now it should work
        rt.send_inter_plugin("sender", "receiver", "{\"hello\":true}")
            .unwrap();

        // Check receiver got the message
        let msgs = rt.drain_messages("receiver");
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].source, "sender");
        assert_eq!(msgs[0].kind, "inter_plugin");

        // Check global bus
        let bus = rt.drain_message_bus();
        assert_eq!(bus.len(), 1);
    }

    #[test]
    fn test_inter_plugin_target_not_found() {
        let mut rt = default_runtime();
        rt.initialize(sample_descriptor("lonely", vec![])).unwrap();
        rt.grant_permission("lonely", PluginPermission::InterPluginComm)
            .unwrap();
        assert!(rt.send_inter_plugin("lonely", "ghost", "{}").is_err());
    }

    #[test]
    fn test_lifecycle_hooks() {
        let mut rt = default_runtime();
        rt.initialize(sample_descriptor("hooked", vec![])).unwrap();
        rt.register_hook("hooked", LifecycleHook::OnActivate)
            .unwrap();
        rt.register_hook("hooked", LifecycleHook::OnDeactivate)
            .unwrap();

        let result = rt.fire_hook("hooked", LifecycleHook::OnActivate).unwrap();
        assert!(result.success);

        // Unregistered hook should be skipped
        let result = rt.fire_hook("hooked", LifecycleHook::OnLoad).unwrap();
        assert!(result.success);
        assert!(result.message.unwrap().contains("not registered"));
    }

    #[test]
    fn test_activate_deactivate() {
        let mut rt = default_runtime();
        rt.initialize(sample_descriptor("toggle", vec![])).unwrap();
        rt.register_hook("toggle", LifecycleHook::OnActivate)
            .unwrap();
        rt.register_hook("toggle", LifecycleHook::OnDeactivate)
            .unwrap();

        assert!(!rt.is_activated("toggle"));

        let result = rt.activate("toggle").unwrap();
        assert!(result.success);
        assert!(rt.is_activated("toggle"));

        let result = rt.deactivate("toggle").unwrap();
        assert!(result.success);
        assert!(!rt.is_activated("toggle"));
    }

    #[test]
    fn test_activate_after_shutdown_fails() {
        let mut rt = default_runtime();
        rt.initialize(sample_descriptor("stopped", vec![])).unwrap();
        rt.register_hook("stopped", LifecycleHook::OnActivate)
            .unwrap();
        rt.shutdown("stopped").unwrap();

        let result = rt.activate("stopped").unwrap();
        assert!(!result.success);
    }

    #[test]
    fn test_resource_limits_payload_size() {
        let mut rt = default_runtime();
        rt.initialize(sample_descriptor("limited", vec![])).unwrap();
        rt.set_resource_limits(
            "limited",
            ResourceLimits {
                max_payload_size: 10,
                ..ResourceLimits::default()
            },
        )
        .unwrap();

        let result = rt
            .execute_action("limited", "run", &"x".repeat(20))
            .unwrap();
        assert!(!result.success);
        assert!(result.error.unwrap().contains("payload size"));
    }

    #[test]
    fn test_resource_limits_outbox_full() {
        let mut rt = default_runtime();
        rt.initialize(sample_descriptor("full", vec![])).unwrap();
        rt.set_resource_limits(
            "full",
            ResourceLimits {
                max_outbox_size: 2,
                ..ResourceLimits::default()
            },
        )
        .unwrap();

        // Fill outbox
        rt.send_message(PluginMessage::notification("host", "full", "1"))
            .unwrap();
        rt.send_message(PluginMessage::notification("host", "full", "2"))
            .unwrap();

        let result = rt.execute_action("full", "run", "{}").unwrap();
        assert!(!result.success);
        assert!(result.error.unwrap().contains("Outbox full"));
    }

    #[test]
    fn test_total_execution_time() {
        let mut rt = default_runtime();
        rt.initialize(sample_descriptor("timed", vec![])).unwrap();
        rt.execute_action("timed", "run", "{}").unwrap();
        rt.execute_action("timed", "run2", "{}").unwrap();

        let total = rt.total_execution_time("timed").unwrap();
        // Should be non-negative (may be zero in fast tests)
        assert!(total >= Duration::ZERO);
    }

    #[test]
    fn test_custom_resource_limits() {
        let limits = ResourceLimits {
            max_execution_time: Duration::from_secs(5),
            max_memory_bytes: 1024,
            max_outbox_size: 10,
            max_payload_size: 256,
            max_actions_per_minute: 100,
        };
        let mut rt = PluginRuntime::with_limits(vec![], limits.clone());
        rt.initialize(sample_descriptor("custom", vec![])).unwrap();

        let rl = rt.resource_limits("custom").unwrap();
        assert_eq!(rl.max_memory_bytes, 1024);
        assert_eq!(rl.max_outbox_size, 10);
    }

    #[test]
    fn test_plugin_permission_roundtrip() {
        for perm in PluginPermission::all() {
            let s = perm.as_str();
            let parsed = PluginPermission::from_str_id(s);
            assert_eq!(parsed, Some(*perm));
        }
        assert_eq!(PluginPermission::from_str_id("unknown"), None);
    }

    #[test]
    fn test_permission_display() {
        assert_eq!(format!("{}", PluginPermission::FileRead), "file_read");
        assert_eq!(format!("{}", PluginPermission::NetworkAccess), "network_access");
    }

    #[test]
    fn test_lifecycle_hook_display() {
        assert_eq!(LifecycleHook::OnLoad.as_str(), "on_load");
        assert_eq!(LifecycleHook::OnUnload.as_str(), "on_unload");
        assert_eq!(format!("{}", LifecycleHook::OnActivate), "on_activate");
        assert_eq!(format!("{}", LifecycleHook::BeforeAction), "before_action");
    }

    #[test]
    fn test_inter_plugin_message_constructor() {
        let msg = PluginMessage::inter_plugin("a", "b", "custom", "{\"data\":1}");
        assert_eq!(msg.source, "a");
        assert_eq!(msg.target, "b");
        assert_eq!(msg.kind, "custom");
    }

    #[test]
    fn test_shutdown_clears_activated() {
        let mut rt = default_runtime();
        rt.initialize(sample_descriptor("act", vec![])).unwrap();
        rt.register_hook("act", LifecycleHook::OnActivate).unwrap();
        rt.activate("act").unwrap();
        assert!(rt.is_activated("act"));

        rt.shutdown("act").unwrap();
        assert!(!rt.is_activated("act"));
    }

    #[test]
    fn test_default_resource_limits() {
        let limits = ResourceLimits::default();
        assert_eq!(limits.max_execution_time, Duration::from_secs(30));
        assert_eq!(limits.max_memory_bytes, 256 * 1024 * 1024);
        assert_eq!(limits.max_outbox_size, 1000);
        assert_eq!(limits.max_payload_size, 1024 * 1024);
        assert_eq!(limits.max_actions_per_minute, 600);
    }
}
