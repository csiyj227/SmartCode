use std::collections::HashMap;
use std::time::Instant;

use serde_json::Value;

use super::client::{McpToolInfo, ServerCapabilities, AutoReconnectConfig};
use super::transport::McpTransportConfig;

// ── Server health ──

/// Health status of a managed MCP server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerHealth {
    /// Server is healthy and responding.
    Healthy,
    /// Server is degraded (slow or intermittent errors).
    Degraded,
    /// Server is unreachable or has failed.
    Unhealthy,
    /// Server health is unknown (not yet checked).
    Unknown,
}

/// Health check result for a server.
#[derive(Debug, Clone)]
pub struct HealthCheckResult {
    pub server_name: String,
    pub health: ServerHealth,
    pub latency_ms: Option<u64>,
    pub checked_at: Instant,
    pub error_message: Option<String>,
}

/// Tracks health monitoring state for a single server.
#[derive(Debug)]
struct ServerHealthState {
    health: ServerHealth,
    consecutive_failures: u32,
    total_checks: u64,
    total_failures: u64,
    last_check: Option<Instant>,
    last_success: Option<Instant>,
    avg_latency_ms: f64,
}

impl ServerHealthState {
    fn new() -> Self {
        Self {
            health: ServerHealth::Unknown,
            consecutive_failures: 0,
            total_checks: 0,
            total_failures: 0,
            last_check: None,
            last_success: None,
            avg_latency_ms: 0.0,
        }
    }

    fn record_success(&mut self, latency_ms: u64) {
        self.total_checks += 1;
        self.consecutive_failures = 0;
        self.last_check = Some(Instant::now());
        self.last_success = Some(Instant::now());
        // Exponential moving average
        self.avg_latency_ms = self.avg_latency_ms * 0.8 + latency_ms as f64 * 0.2;
        self.health = if latency_ms > 5000 {
            ServerHealth::Degraded
        } else {
            ServerHealth::Healthy
        };
    }

    fn record_failure(&mut self) {
        self.total_checks += 1;
        self.total_failures += 1;
        self.consecutive_failures += 1;
        self.last_check = Some(Instant::now());
        self.health = if self.consecutive_failures >= 3 {
            ServerHealth::Unhealthy
        } else {
            ServerHealth::Degraded
        };
    }
}

// ── Capability cache ──

/// Cached capabilities for a server, with expiry.
#[derive(Debug, Clone)]
pub struct CachedCapabilities {
    pub capabilities: ServerCapabilities,
    pub tools: Vec<McpToolInfo>,
    pub cached_at: Instant,
    pub ttl_secs: u64,
}

impl CachedCapabilities {
    pub fn new(capabilities: ServerCapabilities, tools: Vec<McpToolInfo>, ttl_secs: u64) -> Self {
        Self {
            capabilities,
            tools,
            cached_at: Instant::now(),
            ttl_secs,
        }
    }

    pub fn is_expired(&self) -> bool {
        self.cached_at.elapsed().as_secs() > self.ttl_secs
    }
}

// ── Tool conflict resolution ──

/// Describes how a tool name conflict across servers was resolved.
#[derive(Debug, Clone)]
pub struct ToolConflictResolution {
    pub tool_name: String,
    pub servers: Vec<String>,
    pub resolved_name: String,
    pub chosen_server: String,
}

/// Strategy for resolving tool name conflicts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictStrategy {
    /// Use the first server that registered the tool.
    FirstWins,
    /// Use the last server that registered the tool (overrides).
    LastWins,
    /// Prefix tool names with server name to disambiguate.
    PrefixWithServer,
}

/// Resolves tool name conflicts across multiple servers.
pub struct ToolConflictResolver {
    strategy: ConflictStrategy,
    resolutions: Vec<ToolConflictResolution>,
}

impl ToolConflictResolver {
    pub fn new(strategy: ConflictStrategy) -> Self {
        Self {
            strategy,
            resolutions: Vec::new(),
        }
    }

    /// Resolve tools from multiple servers into a unified tool map.
    /// Returns a map of resolved_tool_name -> (server_name, McpToolInfo).
    pub fn resolve(
        &mut self,
        server_tools: &[(String, Vec<McpToolInfo>)],
    ) -> HashMap<String, (String, McpToolInfo)> {
        let mut result: HashMap<String, (String, McpToolInfo)> = HashMap::new();
        // Track which tool names appear on which servers for conflict detection
        let mut seen: HashMap<String, Vec<String>> = HashMap::new();
        self.resolutions.clear();

        for (server_name, tools) in server_tools {
            for tool in tools {
                seen.entry(tool.name.clone())
                    .or_default()
                    .push(server_name.clone());
            }
        }

        for (server_name, tools) in server_tools {
            for tool in tools {
                let servers_with_tool = seen.get(&tool.name).cloned().unwrap_or_default();
                let is_conflict = servers_with_tool.len() > 1;

                let resolved_name = if is_conflict {
                    match self.strategy {
                        ConflictStrategy::PrefixWithServer => {
                            format!("{}_{}", server_name, tool.name)
                        }
                        ConflictStrategy::FirstWins => {
                            if result.contains_key(&tool.name) {
                                // Skip, first already won
                                continue;
                            }
                            tool.name.clone()
                        }
                        ConflictStrategy::LastWins => {
                            tool.name.clone()
                        }
                    }
                } else {
                    tool.name.clone()
                };

                if is_conflict {
                    self.resolutions.push(ToolConflictResolution {
                        tool_name: tool.name.clone(),
                        servers: servers_with_tool,
                        resolved_name: resolved_name.clone(),
                        chosen_server: server_name.clone(),
                    });
                }

                result.insert(resolved_name, (server_name.clone(), tool.clone()));
            }
        }

        result
    }

    pub fn resolutions(&self) -> &[ToolConflictResolution] {
        &self.resolutions
    }

    pub fn strategy(&self) -> ConflictStrategy {
        self.strategy
    }

    pub fn set_strategy(&mut self, strategy: ConflictStrategy) {
        self.strategy = strategy;
    }
}

// ── Server Manager ──

/// Entry for a managed server.
struct ManagedServer {
    config: McpTransportConfig,
    health: ServerHealthState,
    capability_cache: Option<CachedCapabilities>,
    restart_count: u32,
    added_at: Instant,
}

/// Multi-server orchestrator managing multiple MCP server connections.
///
/// Handles:
/// - Adding and removing servers
/// - Health monitoring
/// - Capability caching
/// - Tool name conflict resolution across servers
/// - Graceful server restart
pub struct ServerManager {
    servers: HashMap<String, ManagedServer>,
    conflict_resolver: ToolConflictResolver,
    reconnect_config: AutoReconnectConfig,
    capability_ttl_secs: u64,
    max_restart_attempts: u32,
}

impl ServerManager {
    pub fn new() -> Self {
        Self {
            servers: HashMap::new(),
            conflict_resolver: ToolConflictResolver::new(ConflictStrategy::PrefixWithServer),
            reconnect_config: AutoReconnectConfig::default(),
            capability_ttl_secs: 300,
            max_restart_attempts: 3,
        }
    }

    pub fn with_conflict_strategy(mut self, strategy: ConflictStrategy) -> Self {
        self.conflict_resolver.set_strategy(strategy);
        self
    }

    pub fn with_capability_ttl(mut self, ttl_secs: u64) -> Self {
        self.capability_ttl_secs = ttl_secs;
        self
    }

    pub fn with_reconnect_config(mut self, config: AutoReconnectConfig) -> Self {
        self.reconnect_config = config;
        self
    }

    /// Register a new server configuration.
    pub fn add_server(&mut self, name: impl Into<String>, config: McpTransportConfig) {
        let name = name.into();
        self.servers.insert(name, ManagedServer {
            config,
            health: ServerHealthState::new(),
            capability_cache: None,
            restart_count: 0,
            added_at: Instant::now(),
        });
    }

    /// Remove a server from management.
    pub fn remove_server(&mut self, name: &str) -> bool {
        self.servers.remove(name).is_some()
    }

    /// Get the list of managed server names.
    pub fn server_names(&self) -> Vec<String> {
        self.servers.keys().cloned().collect()
    }

    /// Get the number of managed servers.
    pub fn server_count(&self) -> usize {
        self.servers.len()
    }

    /// Check if a server is registered.
    pub fn has_server(&self, name: &str) -> bool {
        self.servers.contains_key(name)
    }

    /// Get the health status of a specific server.
    pub fn server_health(&self, name: &str) -> Option<ServerHealth> {
        self.servers.get(name).map(|s| s.health.health)
    }

    /// Record a successful health check for a server.
    pub fn record_health_success(&mut self, name: &str, latency_ms: u64) {
        if let Some(server) = self.servers.get_mut(name) {
            server.health.record_success(latency_ms);
        }
    }

    /// Record a failed health check for a server.
    pub fn record_health_failure(&mut self, name: &str) {
        if let Some(server) = self.servers.get_mut(name) {
            server.health.record_failure();
        }
    }

    /// Get servers that are currently healthy.
    pub fn healthy_servers(&self) -> Vec<String> {
        self.servers
            .iter()
            .filter(|(_, s)| s.health.health == ServerHealth::Healthy)
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// Get servers that are unhealthy.
    pub fn unhealthy_servers(&self) -> Vec<String> {
        self.servers
            .iter()
            .filter(|(_, s)| s.health.health == ServerHealth::Unhealthy)
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// Cache server capabilities and tools.
    pub fn cache_capabilities(
        &mut self,
        name: &str,
        capabilities: ServerCapabilities,
        tools: Vec<McpToolInfo>,
    ) {
        if let Some(server) = self.servers.get_mut(name) {
            server.capability_cache = Some(CachedCapabilities::new(
                capabilities,
                tools,
                self.capability_ttl_secs,
            ));
        }
    }

    /// Get cached capabilities for a server, or None if expired/missing.
    pub fn get_cached_capabilities(&self, name: &str) -> Option<&CachedCapabilities> {
        self.servers.get(name).and_then(|s| {
            s.capability_cache.as_ref().filter(|c| !c.is_expired())
        })
    }

    /// Invalidate the capability cache for a server.
    pub fn invalidate_cache(&mut self, name: &str) {
        if let Some(server) = self.servers.get_mut(name) {
            server.capability_cache = None;
        }
    }

    /// Invalidate all capability caches.
    pub fn invalidate_all_caches(&mut self) {
        for server in self.servers.values_mut() {
            server.capability_cache = None;
        }
    }

    /// Resolve all tools across servers, handling name conflicts.
    pub fn resolve_all_tools(&mut self) -> HashMap<String, (String, McpToolInfo)> {
        let server_tools: Vec<(String, Vec<McpToolInfo>)> = self
            .servers
            .iter()
            .filter_map(|(name, s)| {
                s.capability_cache.as_ref().map(|c| (name.clone(), c.tools.clone()))
            })
            .collect();

        self.conflict_resolver.resolve(&server_tools)
    }

    /// Look up which server owns a resolved tool name.
    pub fn find_tool_server(&self, resolved_tool_name: &str) -> Option<String> {
        let all_tools = self.servers.iter().filter_map(|(name, s)| {
            s.capability_cache.as_ref().map(|c| (name.clone(), &c.tools))
        });

        // Check both direct name and prefixed names
        for (server_name, tools) in all_tools {
            for tool in tools {
                if tool.name == resolved_tool_name {
                    return Some(server_name);
                }
                let prefixed = format!("{}_{}", server_name, tool.name);
                if prefixed == resolved_tool_name {
                    return Some(server_name);
                }
            }
        }
        None
    }

    /// Record a restart attempt for a server.
    pub fn record_restart(&mut self, name: &str) -> bool {
        if let Some(server) = self.servers.get_mut(name) {
            if server.restart_count < self.max_restart_attempts {
                server.restart_count += 1;
                // Reset health on restart
                server.health = ServerHealthState::new();
                server.capability_cache = None;
                return true;
            }
        }
        false
    }

    /// Get restart count for a server.
    pub fn restart_count(&self, name: &str) -> Option<u32> {
        self.servers.get(name).map(|s| s.restart_count)
    }

    /// Check if a server can be restarted (hasn't exceeded max attempts).
    pub fn can_restart(&self, name: &str) -> bool {
        self.servers
            .get(name)
            .map_or(false, |s| s.restart_count < self.max_restart_attempts)
    }

    /// Get the transport config for a server (needed for reconnection).
    pub fn server_config(&self, name: &str) -> Option<&McpTransportConfig> {
        self.servers.get(name).map(|s| &s.config)
    }

    /// Get the auto-reconnect configuration.
    pub fn reconnect_config(&self) -> &AutoReconnectConfig {
        &self.reconnect_config
    }

    /// Get diagnostic info for all servers.
    pub fn diagnostics(&self) -> Value {
        let mut servers = serde_json::Map::new();
        for (name, s) in &self.servers {
            let info = serde_json::json!({
                "health": format!("{:?}", s.health.health),
                "consecutive_failures": s.health.consecutive_failures,
                "total_checks": s.health.total_checks,
                "total_failures": s.health.total_failures,
                "avg_latency_ms": s.health.avg_latency_ms,
                "restart_count": s.restart_count,
                "has_cached_capabilities": s.capability_cache.is_some(),
                "cache_expired": s.capability_cache.as_ref().map_or(true, |c| c.is_expired()),
                "uptime_secs": s.added_at.elapsed().as_secs(),
            });
            servers.insert(name.clone(), info);
        }
        Value::Object(servers)
    }

    /// Get a summary: total servers, healthy count, tool count, conflict count.
    pub fn summary(&self) -> ServerManagerSummary {
        let total = self.servers.len();
        let healthy = self.servers.values().filter(|s| s.health.health == ServerHealth::Healthy).count();
        let degraded = self.servers.values().filter(|s| s.health.health == ServerHealth::Degraded).count();
        let unhealthy = self.servers.values().filter(|s| s.health.health == ServerHealth::Unhealthy).count();
        let total_tools: usize = self.servers.values()
            .filter_map(|s| s.capability_cache.as_ref())
            .map(|c| c.tools.len())
            .sum();
        let conflict_count = self.conflict_resolver.resolutions().len();

        ServerManagerSummary {
            total_servers: total,
            healthy_servers: healthy,
            degraded_servers: degraded,
            unhealthy_servers: unhealthy,
            total_cached_tools: total_tools,
            conflict_resolutions: conflict_count,
        }
    }
}

/// Summary statistics for the server manager.
#[derive(Debug, Clone)]
pub struct ServerManagerSummary {
    pub total_servers: usize,
    pub healthy_servers: usize,
    pub degraded_servers: usize,
    pub unhealthy_servers: usize,
    pub total_cached_tools: usize,
    pub conflict_resolutions: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn test_config() -> McpTransportConfig {
        McpTransportConfig::Stdio {
            command: "echo".into(),
            args: vec![],
            env: vec![],
        }
    }

    fn test_tool(name: &str) -> McpToolInfo {
        McpToolInfo {
            name: name.to_string(),
            description: format!("Tool {}", name),
            input_schema: json!({"type": "object"}),
        }
    }

    fn test_caps() -> ServerCapabilities {
        ServerCapabilities {
            tools: true,
            resources: false,
            prompts: false,
            server_name: "test".to_string(),
            server_version: "1.0".to_string(),
        }
    }

    #[test]
    fn test_server_manager_add_remove() {
        let mut mgr = ServerManager::new();
        assert_eq!(mgr.server_count(), 0);

        mgr.add_server("srv1", test_config());
        assert_eq!(mgr.server_count(), 1);
        assert!(mgr.has_server("srv1"));

        mgr.add_server("srv2", test_config());
        assert_eq!(mgr.server_count(), 2);

        assert!(mgr.remove_server("srv1"));
        assert_eq!(mgr.server_count(), 1);
        assert!(!mgr.has_server("srv1"));

        assert!(!mgr.remove_server("nonexistent"));
    }

    #[test]
    fn test_server_health_tracking() {
        let mut mgr = ServerManager::new();
        mgr.add_server("srv1", test_config());

        assert_eq!(mgr.server_health("srv1"), Some(ServerHealth::Unknown));

        mgr.record_health_success("srv1", 50);
        assert_eq!(mgr.server_health("srv1"), Some(ServerHealth::Healthy));

        mgr.record_health_failure("srv1");
        assert_eq!(mgr.server_health("srv1"), Some(ServerHealth::Degraded));

        // Three consecutive failures -> Unhealthy
        mgr.record_health_failure("srv1");
        mgr.record_health_failure("srv1");
        assert_eq!(mgr.server_health("srv1"), Some(ServerHealth::Unhealthy));
    }

    #[test]
    fn test_healthy_unhealthy_lists() {
        let mut mgr = ServerManager::new();
        mgr.add_server("healthy1", test_config());
        mgr.add_server("unhealthy1", test_config());

        mgr.record_health_success("healthy1", 10);
        mgr.record_health_failure("unhealthy1");
        mgr.record_health_failure("unhealthy1");
        mgr.record_health_failure("unhealthy1");

        assert!(mgr.healthy_servers().contains(&"healthy1".to_string()));
        assert!(mgr.unhealthy_servers().contains(&"unhealthy1".to_string()));
    }

    #[test]
    fn test_capability_caching() {
        let mut mgr = ServerManager::new().with_capability_ttl(3600);
        mgr.add_server("srv1", test_config());

        assert!(mgr.get_cached_capabilities("srv1").is_none());

        mgr.cache_capabilities("srv1", test_caps(), vec![test_tool("read")]);
        let cached = mgr.get_cached_capabilities("srv1").unwrap();
        assert_eq!(cached.tools.len(), 1);
        assert!(!cached.is_expired());

        mgr.invalidate_cache("srv1");
        assert!(mgr.get_cached_capabilities("srv1").is_none());
    }

    #[test]
    fn test_tool_conflict_resolution_prefix() {
        let mut resolver = ToolConflictResolver::new(ConflictStrategy::PrefixWithServer);
        let server_tools = vec![
            ("server_a".to_string(), vec![test_tool("read"), test_tool("write")]),
            ("server_b".to_string(), vec![test_tool("read"), test_tool("delete")]),
        ];

        let resolved = resolver.resolve(&server_tools);
        // "read" exists on both servers, so should be prefixed
        assert!(resolved.contains_key("server_a_read"));
        assert!(resolved.contains_key("server_b_read"));
        // "write" and "delete" are unique
        assert!(resolved.contains_key("write"));
        assert!(resolved.contains_key("delete"));

        assert!(!resolver.resolutions().is_empty());
    }

    #[test]
    fn test_tool_conflict_first_wins() {
        let mut resolver = ToolConflictResolver::new(ConflictStrategy::FirstWins);
        let server_tools = vec![
            ("server_a".to_string(), vec![test_tool("read")]),
            ("server_b".to_string(), vec![test_tool("read")]),
        ];

        let resolved = resolver.resolve(&server_tools);
        // Only one "read" should exist, from first server
        assert!(resolved.contains_key("read"));
        assert_eq!(resolved["read"].0, "server_a");
    }

    #[test]
    fn test_tool_conflict_last_wins() {
        let mut resolver = ToolConflictResolver::new(ConflictStrategy::LastWins);
        let server_tools = vec![
            ("server_a".to_string(), vec![test_tool("read")]),
            ("server_b".to_string(), vec![test_tool("read")]),
        ];

        let resolved = resolver.resolve(&server_tools);
        assert!(resolved.contains_key("read"));
        assert_eq!(resolved["read"].0, "server_b");
    }

    #[test]
    fn test_graceful_restart() {
        let mut mgr = ServerManager::new();
        mgr.add_server("srv1", test_config());

        assert!(mgr.can_restart("srv1"));
        assert_eq!(mgr.restart_count("srv1"), Some(0));

        assert!(mgr.record_restart("srv1"));
        assert_eq!(mgr.restart_count("srv1"), Some(1));

        assert!(mgr.record_restart("srv1"));
        assert!(mgr.record_restart("srv1"));
        // After 3 restarts (max_restart_attempts default is 3), can't restart
        assert!(!mgr.can_restart("srv1"));
        assert!(!mgr.record_restart("srv1"));
    }

    #[test]
    fn test_find_tool_server() {
        let mut mgr = ServerManager::new();
        mgr.add_server("srv1", test_config());
        mgr.cache_capabilities("srv1", test_caps(), vec![test_tool("read_file")]);

        assert_eq!(mgr.find_tool_server("read_file"), Some("srv1".to_string()));
        assert_eq!(mgr.find_tool_server("srv1_read_file"), Some("srv1".to_string()));
        assert_eq!(mgr.find_tool_server("nonexistent"), None);
    }

    #[test]
    fn test_server_manager_summary() {
        let mut mgr = ServerManager::new();
        mgr.add_server("a", test_config());
        mgr.add_server("b", test_config());
        mgr.record_health_success("a", 10);
        mgr.cache_capabilities("a", test_caps(), vec![test_tool("t1"), test_tool("t2")]);

        let summary = mgr.summary();
        assert_eq!(summary.total_servers, 2);
        assert_eq!(summary.healthy_servers, 1);
        assert_eq!(summary.total_cached_tools, 2);
    }

    #[test]
    fn test_diagnostics_output() {
        let mut mgr = ServerManager::new();
        mgr.add_server("test_srv", test_config());
        mgr.record_health_success("test_srv", 25);

        let diag = mgr.diagnostics();
        assert!(diag.get("test_srv").is_some());
        let srv_diag = &diag["test_srv"];
        assert_eq!(srv_diag["health"], "Healthy");
        assert_eq!(srv_diag["consecutive_failures"], 0);
    }

    #[test]
    fn test_invalidate_all_caches() {
        let mut mgr = ServerManager::new();
        mgr.add_server("a", test_config());
        mgr.add_server("b", test_config());
        mgr.cache_capabilities("a", test_caps(), vec![test_tool("t1")]);
        mgr.cache_capabilities("b", test_caps(), vec![test_tool("t2")]);

        assert!(mgr.get_cached_capabilities("a").is_some());
        assert!(mgr.get_cached_capabilities("b").is_some());

        mgr.invalidate_all_caches();
        assert!(mgr.get_cached_capabilities("a").is_none());
        assert!(mgr.get_cached_capabilities("b").is_none());
    }

    #[test]
    fn test_server_health_degraded_on_high_latency() {
        let mut state = ServerHealthState::new();
        state.record_success(6000); // > 5000ms threshold
        assert_eq!(state.health, ServerHealth::Degraded);

        state.record_success(100); // back to healthy
        assert_eq!(state.health, ServerHealth::Healthy);
    }

    #[test]
    fn test_cached_capabilities_expiry() {
        let cache = CachedCapabilities {
            capabilities: test_caps(),
            tools: vec![],
            cached_at: Instant::now() - std::time::Duration::from_secs(400),
            ttl_secs: 300,
        };
        assert!(cache.is_expired());

        let fresh = CachedCapabilities::new(test_caps(), vec![], 300);
        assert!(!fresh.is_expired());
    }

    #[test]
    fn test_resolve_all_tools_integration() {
        let mut mgr = ServerManager::new().with_conflict_strategy(ConflictStrategy::PrefixWithServer);
        mgr.add_server("fs", test_config());
        mgr.add_server("db", test_config());
        mgr.cache_capabilities("fs", test_caps(), vec![test_tool("read"), test_tool("write")]);
        mgr.cache_capabilities("db", test_caps(), vec![test_tool("read"), test_tool("query")]);

        let tools = mgr.resolve_all_tools();
        // "read" conflicts -> prefixed, "write" and "query" unique
        assert!(tools.contains_key("fs_read") || tools.contains_key("db_read"));
        assert!(tools.contains_key("write"));
        assert!(tools.contains_key("query"));
    }
}
