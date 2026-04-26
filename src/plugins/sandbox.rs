use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Runtime sandbox for plugin execution.
///
/// Tracks allowed tools, denied paths, resource limits, and records
/// any violations that occur during plugin execution.
pub struct PluginRuntimeSandbox {
    allowed_tools: Vec<String>,
    denied_paths: Vec<PathBuf>,
    max_memory_mb: u64,
    timeout: Duration,
    network_allowed: bool,
    violations: Vec<SandboxViolation>,
}

/// A recorded sandbox violation.
#[derive(Debug, Clone)]
pub struct SandboxViolation {
    pub plugin_name: String,
    pub violation_type: ViolationType,
    pub details: String,
    pub timestamp: Instant,
}

/// The kind of sandbox violation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViolationType {
    /// Attempt to access a denied filesystem path.
    PathAccess,
    /// Attempt to use a tool that is not allowed.
    ToolAccess,
    /// Memory usage exceeded the configured limit.
    MemoryExceeded,
    /// Execution time exceeded the configured timeout.
    TimeoutExceeded,
    /// Attempt to perform network I/O when disallowed.
    NetworkAccess,
}

impl PluginRuntimeSandbox {
    /// Create a new sandbox with default settings.
    ///
    /// By default no tools are allowed, no paths are denied,
    /// memory limit is 256 MB, timeout is 30 seconds, and
    /// network access is disabled.
    pub fn new() -> Self {
        Self {
            allowed_tools: Vec::new(),
            denied_paths: Vec::new(),
            max_memory_mb: 256,
            timeout: Duration::from_secs(30),
            network_allowed: false,
            violations: Vec::new(),
        }
    }

    /// Check whether a tool call is allowed.
    ///
    /// Returns `Ok(())` if the tool is in the allow list,
    /// or `Err` with a description if it is not.
    pub fn check_tool_access(&mut self, plugin_name: &str, tool: &str) -> Result<(), String> {
        if self.is_tool_allowed(tool) {
            Ok(())
        } else {
            self.record_violation(plugin_name, ViolationType::ToolAccess, tool);
            Err(format!("Tool '{}' is not allowed for plugin '{}'", tool, plugin_name))
        }
    }

    /// Check whether a filesystem path is accessible.
    ///
    /// Returns `Err` if the path (or any of its ancestors) is in the denied list.
    pub fn check_path_access(&mut self, plugin_name: &str, path: &std::path::Path) -> Result<(), String> {
        for denied in &self.denied_paths {
            if path.starts_with(denied) {
                self.record_violation(
                    plugin_name,
                    ViolationType::PathAccess,
                    &path.display().to_string(),
                );
                return Err(format!(
                    "Path '{}' is denied for plugin '{}'",
                    path.display(),
                    plugin_name,
                ));
            }
        }
        Ok(())
    }

    /// Check whether network access is allowed.
    pub fn check_network(&mut self, plugin_name: &str) -> Result<(), String> {
        if self.network_allowed {
            Ok(())
        } else {
            self.record_violation(plugin_name, ViolationType::NetworkAccess, "network request");
            Err(format!("Network access is denied for plugin '{}'", plugin_name))
        }
    }

    /// Record a violation manually.
    pub fn record_violation(&mut self, plugin_name: &str, violation_type: ViolationType, details: &str) {
        self.violations.push(SandboxViolation {
            plugin_name: plugin_name.to_string(),
            violation_type,
            details: details.to_string(),
            timestamp: Instant::now(),
        });
    }

    /// Return all recorded violations.
    pub fn violations(&self) -> &[SandboxViolation] {
        &self.violations
    }

    /// Check if a tool name is in the allowed list.
    pub fn is_tool_allowed(&self, tool: &str) -> bool {
        self.allowed_tools.iter().any(|t| t == tool)
    }

    /// Add a tool to the allowed list.
    pub fn add_allowed_tool(&mut self, tool: impl Into<String>) {
        let t = tool.into();
        if !self.allowed_tools.contains(&t) {
            self.allowed_tools.push(t);
        }
    }

    /// Add a path to the denied list.
    pub fn deny_path(&mut self, path: PathBuf) {
        if !self.denied_paths.contains(&path) {
            self.denied_paths.push(path);
        }
    }

    /// Get the configured timeout.
    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    /// Set the timeout.
    pub fn set_timeout(&mut self, timeout: Duration) {
        self.timeout = timeout;
    }

    /// Get the memory limit in MB.
    pub fn max_memory_mb(&self) -> u64 {
        self.max_memory_mb
    }

    /// Set the memory limit.
    pub fn set_max_memory_mb(&mut self, mb: u64) {
        self.max_memory_mb = mb;
    }

    /// Set whether network access is allowed.
    pub fn set_network_allowed(&mut self, allowed: bool) {
        self.network_allowed = allowed;
    }

    /// Whether network access is allowed.
    pub fn network_allowed(&self) -> bool {
        self.network_allowed
    }
}

impl Default for PluginRuntimeSandbox {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_sandbox_defaults() {
        let sb = PluginRuntimeSandbox::new();
        assert_eq!(sb.max_memory_mb(), 256);
        assert_eq!(sb.timeout(), Duration::from_secs(30));
        assert!(!sb.network_allowed());
        assert!(sb.violations().is_empty());
    }

    #[test]
    fn test_tool_access_allowed() {
        let mut sb = PluginRuntimeSandbox::new();
        sb.add_allowed_tool("Read");
        assert!(sb.check_tool_access("test-plugin", "Read").is_ok());
        assert!(sb.violations().is_empty());
    }

    #[test]
    fn test_tool_access_denied() {
        let mut sb = PluginRuntimeSandbox::new();
        sb.add_allowed_tool("Read");
        let result = sb.check_tool_access("test-plugin", "Write");
        assert!(result.is_err());
        assert_eq!(sb.violations().len(), 1);
        assert_eq!(sb.violations()[0].violation_type, ViolationType::ToolAccess);
    }

    #[test]
    fn test_path_access_denied() {
        let mut sb = PluginRuntimeSandbox::new();
        sb.deny_path(PathBuf::from("/etc"));
        let result = sb.check_path_access("p", std::path::Path::new("/etc/passwd"));
        assert!(result.is_err());
        assert_eq!(sb.violations().len(), 1);
        assert_eq!(sb.violations()[0].violation_type, ViolationType::PathAccess);
    }

    #[test]
    fn test_path_access_allowed() {
        let mut sb = PluginRuntimeSandbox::new();
        sb.deny_path(PathBuf::from("/etc"));
        assert!(sb.check_path_access("p", std::path::Path::new("/tmp/file")).is_ok());
    }

    #[test]
    fn test_network_denied_by_default() {
        let mut sb = PluginRuntimeSandbox::new();
        assert!(sb.check_network("p").is_err());
        assert_eq!(sb.violations().len(), 1);
        assert_eq!(sb.violations()[0].violation_type, ViolationType::NetworkAccess);
    }

    #[test]
    fn test_network_allowed_when_enabled() {
        let mut sb = PluginRuntimeSandbox::new();
        sb.set_network_allowed(true);
        assert!(sb.check_network("p").is_ok());
    }

    #[test]
    fn test_add_allowed_tool_dedup() {
        let mut sb = PluginRuntimeSandbox::new();
        sb.add_allowed_tool("Read");
        sb.add_allowed_tool("Read");
        assert!(sb.is_tool_allowed("Read"));
        // Only one entry despite two adds.
        assert_eq!(sb.allowed_tools.len(), 1);
    }

    #[test]
    fn test_deny_path_dedup() {
        let mut sb = PluginRuntimeSandbox::new();
        sb.deny_path(PathBuf::from("/etc"));
        sb.deny_path(PathBuf::from("/etc"));
        assert_eq!(sb.denied_paths.len(), 1);
    }

    #[test]
    fn test_record_violation_manually() {
        let mut sb = PluginRuntimeSandbox::new();
        sb.record_violation("plugin-x", ViolationType::MemoryExceeded, "used 512MB");
        assert_eq!(sb.violations().len(), 1);
        assert_eq!(sb.violations()[0].plugin_name, "plugin-x");
        assert_eq!(sb.violations()[0].violation_type, ViolationType::MemoryExceeded);
        assert_eq!(sb.violations()[0].details, "used 512MB");
    }

    #[test]
    fn test_set_timeout_and_memory() {
        let mut sb = PluginRuntimeSandbox::new();
        sb.set_timeout(Duration::from_secs(60));
        sb.set_max_memory_mb(512);
        assert_eq!(sb.timeout(), Duration::from_secs(60));
        assert_eq!(sb.max_memory_mb(), 512);
    }
}
