use std::collections::HashMap;
use std::time::Instant;

// ─── Lifecycle State ───

/// The state of an individual MCP server in its lifecycle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LifecycleState {
    /// Server is not running.
    Stopped,
    /// Server is in the process of starting.
    Starting,
    /// Server is running and accepting requests.
    Running,
    /// Server is in the process of shutting down.
    Stopping,
    /// Server has crashed or failed to start.
    Failed,
    /// Server is being restarted.
    Restarting,
}

impl std::fmt::Display for LifecycleState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let label = match self {
            Self::Stopped => "stopped",
            Self::Starting => "starting",
            Self::Running => "running",
            Self::Stopping => "stopping",
            Self::Failed => "failed",
            Self::Restarting => "restarting",
        };
        write!(f, "{}", label)
    }
}

// ─── Server Lifecycle ───

/// Tracks the lifecycle of a single MCP server.
#[derive(Debug)]
pub struct ServerLifecycle {
    /// Server's logical name.
    pub server_name: String,
    /// Current state.
    pub state: LifecycleState,
    /// How many times the server has been started.
    pub start_count: u32,
    /// When the server was last started.
    pub last_start: Option<Instant>,
    /// Last error message, if any.
    pub last_error: Option<String>,
    /// Whether to automatically restart on exit.
    pub auto_restart: bool,
}

impl ServerLifecycle {
    /// Create a new lifecycle tracker for a server.
    fn new(name: String, auto_restart: bool) -> Self {
        Self {
            server_name: name,
            state: LifecycleState::Stopped,
            start_count: 0,
            last_start: None,
            last_error: None,
            auto_restart,
        }
    }
}

// ─── Lifecycle Manager ───

/// Manages the lifecycle of multiple MCP servers.
pub struct LifecycleManager {
    /// Server lifecycles keyed by server name.
    servers: HashMap<String, ServerLifecycle>,
}

impl LifecycleManager {
    /// Create a new lifecycle manager.
    pub fn new() -> Self {
        Self {
            servers: HashMap::new(),
        }
    }

    /// Register a new server to be managed.
    pub fn register_server(&mut self, name: &str, auto_restart: bool) {
        self.servers.insert(
            name.to_string(),
            ServerLifecycle::new(name.to_string(), auto_restart),
        );
    }

    /// Mark a server as starting.
    ///
    /// Returns an error if the server is not registered.
    pub fn start_server(&mut self, name: &str) -> Result<(), String> {
        let srv = self.servers.get_mut(name)
            .ok_or_else(|| format!("server '{}' not registered", name))?;

        match srv.state {
            LifecycleState::Running => {
                return Err(format!("server '{}' is already running", name));
            }
            LifecycleState::Starting => {
                return Err(format!("server '{}' is already starting", name));
            }
            _ => {}
        }

        srv.state = LifecycleState::Starting;
        srv.start_count += 1;
        srv.last_start = Some(Instant::now());
        srv.last_error = None;
        Ok(())
    }

    /// Mark a server as running (called after successful startup).
    pub fn on_server_running(&mut self, name: &str) -> Result<(), String> {
        let srv = self.servers.get_mut(name)
            .ok_or_else(|| format!("server '{}' not registered", name))?;
        srv.state = LifecycleState::Running;
        Ok(())
    }

    /// Initiate stopping a server.
    pub fn stop_server(&mut self, name: &str) -> Result<(), String> {
        let srv = self.servers.get_mut(name)
            .ok_or_else(|| format!("server '{}' not registered", name))?;

        match srv.state {
            LifecycleState::Stopped | LifecycleState::Failed => {
                return Err(format!("server '{}' is not running", name));
            }
            _ => {}
        }

        srv.state = LifecycleState::Stopping;
        Ok(())
    }

    /// Initiate restarting a server.
    pub fn restart_server(&mut self, name: &str) -> Result<(), String> {
        let srv = self.servers.get_mut(name)
            .ok_or_else(|| format!("server '{}' not registered", name))?;
        srv.state = LifecycleState::Restarting;
        Ok(())
    }

    /// Called when a server process exits.
    ///
    /// If the server has `auto_restart` enabled, transitions to Restarting;
    /// otherwise transitions to Stopped.
    pub fn on_server_exit(&mut self, name: &str) {
        if let Some(srv) = self.servers.get_mut(name) {
            if srv.auto_restart && srv.state == LifecycleState::Running {
                srv.state = LifecycleState::Restarting;
            } else {
                srv.state = LifecycleState::Stopped;
            }
        }
    }

    /// Called when a server encounters an error.
    pub fn on_server_error(&mut self, name: &str, error: &str) {
        if let Some(srv) = self.servers.get_mut(name) {
            srv.state = LifecycleState::Failed;
            srv.last_error = Some(error.to_string());
        }
    }

    /// List names of all currently running servers.
    pub fn list_running(&self) -> Vec<&str> {
        self.servers
            .values()
            .filter(|s| s.state == LifecycleState::Running)
            .map(|s| s.server_name.as_str())
            .collect()
    }

    /// List all registered server names.
    pub fn list_all(&self) -> Vec<&str> {
        self.servers.keys().map(|k| k.as_str()).collect()
    }

    /// Whether a server should be restarted.
    pub fn should_restart(&self, name: &str) -> bool {
        self.servers
            .get(name)
            .map_or(false, |s| s.state == LifecycleState::Restarting)
    }

    /// Build a human-readable status summary of all servers.
    pub fn status_summary(&self) -> String {
        if self.servers.is_empty() {
            return "No MCP servers registered.".to_string();
        }

        let mut lines = Vec::new();
        for (name, srv) in &self.servers {
            let mut line = format!("{}: {}", name, srv.state);
            if let Some(ref err) = srv.last_error {
                line.push_str(&format!(" (error: {})", err));
            }
            line.push_str(&format!(" [starts: {}]", srv.start_count));
            lines.push(line);
        }
        lines.sort();
        lines.join("\n")
    }

    /// Get the lifecycle state of a specific server.
    pub fn get_state(&self, name: &str) -> Option<&LifecycleState> {
        self.servers.get(name).map(|s| &s.state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_manager_is_empty() {
        let mgr = LifecycleManager::new();
        assert!(mgr.list_all().is_empty());
        assert!(mgr.list_running().is_empty());
    }

    #[test]
    fn test_register_and_start_server() {
        let mut mgr = LifecycleManager::new();
        mgr.register_server("srv1", false);
        assert_eq!(mgr.list_all().len(), 1);

        mgr.start_server("srv1").unwrap();
        assert_eq!(*mgr.get_state("srv1").unwrap(), LifecycleState::Starting);

        mgr.on_server_running("srv1").unwrap();
        assert_eq!(*mgr.get_state("srv1").unwrap(), LifecycleState::Running);
        assert_eq!(mgr.list_running().len(), 1);
    }

    #[test]
    fn test_start_unregistered_server_fails() {
        let mut mgr = LifecycleManager::new();
        let result = mgr.start_server("unknown");
        assert!(result.is_err());
    }

    #[test]
    fn test_stop_server() {
        let mut mgr = LifecycleManager::new();
        mgr.register_server("srv1", false);
        mgr.start_server("srv1").unwrap();
        mgr.on_server_running("srv1").unwrap();
        mgr.stop_server("srv1").unwrap();
        assert_eq!(*mgr.get_state("srv1").unwrap(), LifecycleState::Stopping);
    }

    #[test]
    fn test_stop_stopped_server_fails() {
        let mut mgr = LifecycleManager::new();
        mgr.register_server("srv1", false);
        let result = mgr.stop_server("srv1");
        assert!(result.is_err());
    }

    #[test]
    fn test_auto_restart_on_exit() {
        let mut mgr = LifecycleManager::new();
        mgr.register_server("srv1", true);
        mgr.start_server("srv1").unwrap();
        mgr.on_server_running("srv1").unwrap();

        mgr.on_server_exit("srv1");
        assert!(mgr.should_restart("srv1"));
        assert_eq!(*mgr.get_state("srv1").unwrap(), LifecycleState::Restarting);
    }

    #[test]
    fn test_no_auto_restart() {
        let mut mgr = LifecycleManager::new();
        mgr.register_server("srv1", false);
        mgr.start_server("srv1").unwrap();
        mgr.on_server_running("srv1").unwrap();

        mgr.on_server_exit("srv1");
        assert!(!mgr.should_restart("srv1"));
        assert_eq!(*mgr.get_state("srv1").unwrap(), LifecycleState::Stopped);
    }

    #[test]
    fn test_on_server_error() {
        let mut mgr = LifecycleManager::new();
        mgr.register_server("srv1", true);
        mgr.start_server("srv1").unwrap();
        mgr.on_server_running("srv1").unwrap();

        mgr.on_server_error("srv1", "segfault");
        assert_eq!(*mgr.get_state("srv1").unwrap(), LifecycleState::Failed);
    }

    #[test]
    fn test_status_summary() {
        let mut mgr = LifecycleManager::new();
        mgr.register_server("alpha", false);
        mgr.register_server("beta", true);
        mgr.start_server("alpha").unwrap();
        mgr.on_server_running("alpha").unwrap();
        mgr.on_server_error("beta", "crash");

        let summary = mgr.status_summary();
        assert!(summary.contains("alpha: running"));
        assert!(summary.contains("beta: failed"));
        assert!(summary.contains("crash"));
    }

    #[test]
    fn test_restart_server() {
        let mut mgr = LifecycleManager::new();
        mgr.register_server("srv1", false);
        mgr.start_server("srv1").unwrap();
        mgr.on_server_running("srv1").unwrap();
        mgr.restart_server("srv1").unwrap();
        assert_eq!(*mgr.get_state("srv1").unwrap(), LifecycleState::Restarting);
    }

    #[test]
    fn test_start_count_increments() {
        let mut mgr = LifecycleManager::new();
        mgr.register_server("srv1", false);
        mgr.start_server("srv1").unwrap();
        mgr.on_server_running("srv1").unwrap();
        mgr.on_server_exit("srv1"); // stopped
        mgr.start_server("srv1").unwrap();

        let state = &mgr.servers["srv1"];
        assert_eq!(state.start_count, 2);
    }

    #[test]
    fn test_empty_summary() {
        let mgr = LifecycleManager::new();
        assert_eq!(mgr.status_summary(), "No MCP servers registered.");
    }
}
