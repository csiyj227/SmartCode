use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use uuid::Uuid;

/// Configuration for the HTTP daemon.
pub struct DaemonConfig {
    /// The host address to bind to.
    pub host: String,
    /// The port to listen on.
    pub port: u16,
    /// Optional authentication token for API access.
    pub auth_token: Option<String>,
    /// Maximum number of concurrent connections.
    pub max_connections: usize,
    /// Idle timeout in seconds before a session is reaped.
    pub idle_timeout_secs: u64,
    /// Path for the PID file.
    pub pid_file: Option<PathBuf>,
    /// Path for log files.
    pub log_dir: Option<PathBuf>,
    /// Maximum log file size in bytes before rotation.
    pub max_log_size_bytes: u64,
    /// Number of rotated log files to keep.
    pub max_log_files: usize,
}

impl Default for DaemonConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".to_string(),
            port: 3080,
            auth_token: None,
            max_connections: 10,
            idle_timeout_secs: 3600,
            pid_file: None,
            log_dir: None,
            max_log_size_bytes: 10 * 1024 * 1024, // 10 MB
            max_log_files: 5,
        }
    }
}

/// Information about an active session managed by the daemon.
#[derive(Clone, Debug)]
pub struct SessionInfo {
    /// Unique session identifier.
    pub id: String,
    /// When this session was created.
    pub created_at: Instant,
    /// When this session was last active.
    pub last_active: Instant,
    /// The model being used in this session.
    pub model: String,
    /// Number of messages exchanged in this session.
    pub message_count: usize,
}

/// Shared state for the daemon, cheaply cloneable via Arc.
#[derive(Clone)]
pub struct DaemonState {
    /// When the daemon was started.
    pub started_at: Instant,
    /// Total number of requests handled.
    pub request_count: Arc<AtomicU64>,
    /// Currently active sessions keyed by session ID.
    pub active_sessions: Arc<Mutex<HashMap<String, SessionInfo>>>,
    /// Flag indicating graceful shutdown has been requested.
    pub shutdown_requested: Arc<AtomicBool>,
}

impl DaemonState {
    /// Creates a new daemon state initialized at the current instant.
    pub fn new() -> Self {
        Self {
            started_at: Instant::now(),
            request_count: Arc::new(AtomicU64::new(0)),
            active_sessions: Arc::new(Mutex::new(HashMap::new())),
            shutdown_requested: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Request a graceful shutdown.
    pub fn request_shutdown(&self) {
        self.shutdown_requested.store(true, Ordering::SeqCst);
    }

    /// Returns true if a shutdown has been requested.
    pub fn is_shutdown_requested(&self) -> bool {
        self.shutdown_requested.load(Ordering::SeqCst)
    }
}

impl Default for DaemonState {
    fn default() -> Self {
        Self::new()
    }
}

/// The HTTP daemon for headless operation.
///
/// This struct defines the interface for running SmartCode as an HTTP service.
/// It does NOT implement actual HTTP serving (no axum dependency); it manages
/// configuration, session tracking, and request counting.
pub struct Daemon {
    /// Daemon configuration.
    pub config: DaemonConfig,
    /// Shared daemon state.
    pub state: DaemonState,
}

impl Daemon {
    /// Creates a new daemon with the given configuration.
    pub fn new(config: DaemonConfig) -> Self {
        Self {
            config,
            state: DaemonState::new(),
        }
    }

    /// Returns the address string in "host:port" format.
    pub fn addr(&self) -> String {
        format!("{}:{}", self.config.host, self.config.port)
    }

    /// Creates a new session for the given model and returns its unique ID.
    pub fn create_session(&self, model: &str) -> String {
        let id = Uuid::new_v4().to_string();
        let now = Instant::now();
        let info = SessionInfo {
            id: id.clone(),
            created_at: now,
            last_active: now,
            model: model.to_string(),
            message_count: 0,
        };
        let mut sessions = self.state.active_sessions.lock().unwrap();
        sessions.insert(id.clone(), info);
        id
    }

    /// Removes a session by ID. Returns `true` if the session existed.
    pub fn remove_session(&self, id: &str) -> bool {
        let mut sessions = self.state.active_sessions.lock().unwrap();
        sessions.remove(id).is_some()
    }

    /// Lists all active sessions.
    pub fn list_sessions(&self) -> Vec<SessionInfo> {
        let sessions = self.state.active_sessions.lock().unwrap();
        sessions.values().cloned().collect()
    }

    /// Returns the number of active sessions.
    pub fn session_count(&self) -> usize {
        let sessions = self.state.active_sessions.lock().unwrap();
        sessions.len()
    }

    /// Returns the total number of requests handled.
    pub fn request_count(&self) -> u64 {
        self.state.request_count.load(Ordering::Relaxed)
    }

    /// Increments the request counter by one.
    pub fn increment_requests(&self) {
        self.state.request_count.fetch_add(1, Ordering::Relaxed);
    }

    /// Returns the duration since the daemon was started.
    pub fn uptime(&self) -> Duration {
        self.state.started_at.elapsed()
    }

    /// Touch a session to update its last_active timestamp and increment message count.
    pub fn touch_session(&self, id: &str) -> bool {
        let mut sessions = self.state.active_sessions.lock().unwrap();
        if let Some(session) = sessions.get_mut(id) {
            session.last_active = Instant::now();
            session.message_count += 1;
            true
        } else {
            false
        }
    }

    /// Reap idle sessions that have been inactive longer than the configured timeout.
    /// Returns the number of sessions reaped.
    pub fn reap_idle_sessions(&self) -> usize {
        let timeout = Duration::from_secs(self.config.idle_timeout_secs);
        let mut sessions = self.state.active_sessions.lock().unwrap();
        let before = sessions.len();
        sessions.retain(|_, s| s.last_active.elapsed() < timeout);
        before - sessions.len()
    }

    /// Check if the maximum number of connections has been reached.
    pub fn at_capacity(&self) -> bool {
        self.session_count() >= self.config.max_connections
    }

    /// Request a graceful shutdown.
    pub fn request_shutdown(&self) {
        self.state.request_shutdown();
    }

    /// Returns true if shutdown has been requested.
    pub fn is_shutdown_requested(&self) -> bool {
        self.state.is_shutdown_requested()
    }

    /// Perform graceful shutdown: remove PID file, clean up all sessions.
    /// Returns the number of sessions that were cleaned up.
    pub fn shutdown(&self) -> usize {
        self.state.request_shutdown();
        // Remove PID file if configured
        if let Some(ref pid_path) = self.config.pid_file {
            let _ = std::fs::remove_file(pid_path);
        }
        // Clear all sessions
        let mut sessions = self.state.active_sessions.lock().unwrap();
        let count = sessions.len();
        sessions.clear();
        count
    }

    /// Build a health check response structure.
    pub fn health_check(&self) -> HealthStatus {
        let uptime = self.uptime();
        let session_count = self.session_count();
        let request_count = self.request_count();
        let shutting_down = self.is_shutdown_requested();

        HealthStatus {
            status: if shutting_down {
                "shutting_down".to_string()
            } else {
                "ok".to_string()
            },
            uptime_secs: uptime.as_secs(),
            session_count,
            request_count,
            max_connections: self.config.max_connections,
            version: env!("CARGO_PKG_VERSION").to_string(),
        }
    }

    /// Validate an auth token against the configured token.
    /// Returns true if no token is configured (open access) or if the token matches.
    pub fn validate_token(&self, token: &str) -> bool {
        match &self.config.auth_token {
            None => true,
            Some(expected) => expected == token,
        }
    }
}

// ---------------------------------------------------------------------------
// Health Status
// ---------------------------------------------------------------------------

/// Health check response data.
#[derive(Debug, Clone)]
pub struct HealthStatus {
    pub status: String,
    pub uptime_secs: u64,
    pub session_count: usize,
    pub request_count: u64,
    pub max_connections: usize,
    pub version: String,
}

impl HealthStatus {
    /// Serialize to a simple JSON string.
    pub fn to_json(&self) -> String {
        format!(
            r#"{{"status":"{}","uptime_secs":{},"session_count":{},"request_count":{},"max_connections":{},"version":"{}"}}"#,
            self.status,
            self.uptime_secs,
            self.session_count,
            self.request_count,
            self.max_connections,
            self.version,
        )
    }
}

// ---------------------------------------------------------------------------
// PID File Management
// ---------------------------------------------------------------------------

/// Manages a PID file for the daemon process.
pub struct PidFile {
    path: PathBuf,
    pid: u32,
}

impl PidFile {
    /// Create and write a PID file. Returns an error if a PID file already exists
    /// and the process is still running.
    pub fn create(path: impl Into<PathBuf>) -> std::io::Result<Self> {
        let path = path.into();
        let pid = std::process::id();

        // Check if an existing PID file points to a running process
        if path.exists() {
            if let Ok(contents) = std::fs::read_to_string(&path) {
                if let Ok(existing_pid) = contents.trim().parse::<u32>() {
                    if is_process_running(existing_pid) {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::AlreadyExists,
                            format!(
                                "daemon already running with PID {} (pid file: {})",
                                existing_pid,
                                path.display()
                            ),
                        ));
                    }
                }
            }
            // Stale PID file — remove it
            let _ = std::fs::remove_file(&path);
        }

        // Write our PID
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&path, pid.to_string())?;

        Ok(Self { path, pid })
    }

    /// Returns the path of the PID file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Returns the PID written to the file.
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// Read the PID from an existing PID file.
    pub fn read(path: impl AsRef<Path>) -> std::io::Result<u32> {
        let contents = std::fs::read_to_string(path.as_ref())?;
        contents
            .trim()
            .parse::<u32>()
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    }

    /// Remove the PID file.
    pub fn remove(&self) -> std::io::Result<()> {
        if self.path.exists() {
            std::fs::remove_file(&self.path)
        } else {
            Ok(())
        }
    }
}

impl Drop for PidFile {
    fn drop(&mut self) {
        let _ = self.remove();
    }
}

/// Check if a process with the given PID is running.
///
/// Uses `/proc` on Linux or `kill -0` semantics via std::process::Command on Unix.
/// Falls back to assuming the process is NOT running on platforms where we cannot check.
fn is_process_running(pid: u32) -> bool {
    // Try using /proc filesystem (Linux)
    let proc_path = format!("/proc/{}", pid);
    if Path::new(&proc_path).exists() {
        return true;
    }

    // Try using `kill -0` via command (macOS and other Unix)
    #[cfg(unix)]
    {
        match std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
        {
            Ok(status) => return status.success(),
            Err(_) => return false,
        }
    }

    #[cfg(not(unix))]
    {
        let _ = pid;
        false
    }
}

// ---------------------------------------------------------------------------
// Log Rotation
// ---------------------------------------------------------------------------

/// Manages log file rotation based on file size.
pub struct LogRotation {
    log_dir: PathBuf,
    base_name: String,
    max_size_bytes: u64,
    max_files: usize,
    current_size: u64,
}

impl LogRotation {
    /// Create a new log rotation manager.
    pub fn new(
        log_dir: impl Into<PathBuf>,
        base_name: impl Into<String>,
        max_size_bytes: u64,
        max_files: usize,
    ) -> Self {
        Self {
            log_dir: log_dir.into(),
            base_name: base_name.into(),
            max_size_bytes,
            max_files: max_files.max(1),
            current_size: 0,
        }
    }

    /// Returns the path of the current (active) log file.
    pub fn current_log_path(&self) -> PathBuf {
        self.log_dir.join(format!("{}.log", self.base_name))
    }

    /// Returns the path of a rotated log file by index (1 = most recent rotation).
    pub fn rotated_log_path(&self, index: usize) -> PathBuf {
        self.log_dir.join(format!("{}.{}.log", self.base_name, index))
    }

    /// Check if rotation is needed (current log exceeds max size).
    pub fn needs_rotation(&self) -> bool {
        self.current_size >= self.max_size_bytes
    }

    /// Perform log rotation: rename current -> .1, .1 -> .2, etc.
    /// Removes the oldest file if it exceeds max_files.
    /// Returns Ok(true) if rotation was performed, Ok(false) if not needed.
    pub fn rotate(&mut self) -> std::io::Result<bool> {
        if !self.needs_rotation() {
            return Ok(false);
        }

        // Ensure log directory exists
        std::fs::create_dir_all(&self.log_dir)?;

        // Remove the oldest rotated file if it would exceed max_files
        let oldest = self.rotated_log_path(self.max_files);
        if oldest.exists() {
            std::fs::remove_file(&oldest)?;
        }

        // Shift existing rotated files: .N -> .N+1
        for i in (1..self.max_files).rev() {
            let from = self.rotated_log_path(i);
            let to = self.rotated_log_path(i + 1);
            if from.exists() {
                std::fs::rename(&from, &to)?;
            }
        }

        // Move current log to .1
        let current = self.current_log_path();
        if current.exists() {
            let first_rotated = self.rotated_log_path(1);
            std::fs::rename(&current, &first_rotated)?;
        }

        self.current_size = 0;
        Ok(true)
    }

    /// Update the tracked size of the current log file.
    pub fn update_size(&mut self, size: u64) {
        self.current_size = size;
    }

    /// Add to the tracked size (e.g., after writing a log entry).
    pub fn add_bytes(&mut self, bytes: u64) {
        self.current_size += bytes;
    }

    /// Returns the current tracked log size.
    pub fn current_size(&self) -> u64 {
        self.current_size
    }

    /// Sync the tracked size with the actual file size on disk.
    pub fn sync_size(&mut self) {
        let path = self.current_log_path();
        if let Ok(metadata) = std::fs::metadata(&path) {
            self.current_size = metadata.len();
        }
    }

    /// List all existing log files (current + rotated).
    pub fn list_log_files(&self) -> Vec<PathBuf> {
        let mut files = Vec::new();
        let current = self.current_log_path();
        if current.exists() {
            files.push(current);
        }
        for i in 1..=self.max_files {
            let rotated = self.rotated_log_path(i);
            if rotated.exists() {
                files.push(rotated);
            }
        }
        files
    }
}

// ---------------------------------------------------------------------------
// Signal Handling
// ---------------------------------------------------------------------------

/// Signal handler state for coordinating graceful shutdown.
/// Uses an atomic flag that can be set from a signal handler context.
#[derive(Clone)]
pub struct SignalHandler {
    /// Set to true when SIGTERM/SIGINT is received.
    shutdown_flag: Arc<AtomicBool>,
    /// Set to true when the handler has been installed.
    installed: Arc<AtomicBool>,
}

impl SignalHandler {
    pub fn new() -> Self {
        Self {
            shutdown_flag: Arc::new(AtomicBool::new(false)),
            installed: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Mark this handler as installed (should be called after registering OS signal handlers).
    pub fn mark_installed(&self) {
        self.installed.store(true, Ordering::SeqCst);
    }

    /// Returns true if the handler has been installed.
    pub fn is_installed(&self) -> bool {
        self.installed.load(Ordering::SeqCst)
    }

    /// Trigger the shutdown flag (called from signal handler context).
    pub fn trigger_shutdown(&self) {
        self.shutdown_flag.store(true, Ordering::SeqCst);
    }

    /// Check if shutdown has been triggered.
    pub fn is_shutdown_triggered(&self) -> bool {
        self.shutdown_flag.load(Ordering::SeqCst)
    }

    /// Get a clone of the shutdown flag for use in signal handler closures.
    pub fn shutdown_flag(&self) -> Arc<AtomicBool> {
        self.shutdown_flag.clone()
    }

    /// Reset the shutdown flag (e.g., for testing).
    pub fn reset(&self) {
        self.shutdown_flag.store(false, Ordering::SeqCst);
    }
}

impl Default for SignalHandler {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config() {
        let config = DaemonConfig::default();
        assert_eq!(config.host, "127.0.0.1");
        assert_eq!(config.port, 3080);
        assert!(config.auth_token.is_none());
        assert_eq!(config.max_connections, 10);
        assert_eq!(config.idle_timeout_secs, 3600);
    }

    #[test]
    fn test_daemon_addr() {
        let daemon = Daemon::new(DaemonConfig::default());
        assert_eq!(daemon.addr(), "127.0.0.1:3080");
    }

    #[test]
    fn test_daemon_addr_custom() {
        let config = DaemonConfig {
            host: "0.0.0.0".to_string(),
            port: 8080,
            ..DaemonConfig::default()
        };
        let daemon = Daemon::new(config);
        assert_eq!(daemon.addr(), "0.0.0.0:8080");
    }

    #[test]
    fn test_create_session() {
        let daemon = Daemon::new(DaemonConfig::default());
        let id = daemon.create_session("smartcode-3-opus");
        assert!(!id.is_empty());
        assert_eq!(daemon.session_count(), 1);
    }

    #[test]
    fn test_remove_session() {
        let daemon = Daemon::new(DaemonConfig::default());
        let id = daemon.create_session("smartcode-3-opus");
        assert!(daemon.remove_session(&id));
        assert_eq!(daemon.session_count(), 0);
    }

    #[test]
    fn test_remove_nonexistent_session() {
        let daemon = Daemon::new(DaemonConfig::default());
        assert!(!daemon.remove_session("nonexistent"));
    }

    #[test]
    fn test_list_sessions() {
        let daemon = Daemon::new(DaemonConfig::default());
        daemon.create_session("model-a");
        daemon.create_session("model-b");
        daemon.create_session("model-c");

        let sessions = daemon.list_sessions();
        assert_eq!(sessions.len(), 3);

        let models: Vec<&str> = sessions.iter().map(|s| s.model.as_str()).collect();
        assert!(models.contains(&"model-a"));
        assert!(models.contains(&"model-b"));
        assert!(models.contains(&"model-c"));
    }

    #[test]
    fn test_request_count() {
        let daemon = Daemon::new(DaemonConfig::default());
        assert_eq!(daemon.request_count(), 0);

        daemon.increment_requests();
        daemon.increment_requests();
        daemon.increment_requests();
        assert_eq!(daemon.request_count(), 3);
    }

    #[test]
    fn test_uptime() {
        let daemon = Daemon::new(DaemonConfig::default());
        let uptime = daemon.uptime();
        // Uptime should be very small since we just created the daemon.
        assert!(uptime.as_secs() < 1);
    }

    #[test]
    fn test_session_info_fields() {
        let daemon = Daemon::new(DaemonConfig::default());
        let id = daemon.create_session("test-model");

        let sessions = daemon.list_sessions();
        let session = sessions.iter().find(|s| s.id == id).unwrap();
        assert_eq!(session.model, "test-model");
        assert_eq!(session.message_count, 0);
    }

    #[test]
    fn test_daemon_state_clone() {
        let state = DaemonState::new();
        let cloned = state.clone();
        state.request_count.fetch_add(5, Ordering::Relaxed);
        // Both references should see the same count since Arc is shared.
        assert_eq!(cloned.request_count.load(Ordering::Relaxed), 5);
    }

    #[test]
    fn test_touch_session() {
        let daemon = Daemon::new(DaemonConfig::default());
        let id = daemon.create_session("model-x");
        assert!(daemon.touch_session(&id));
        let sessions = daemon.list_sessions();
        let session = sessions.iter().find(|s| s.id == id).unwrap();
        assert_eq!(session.message_count, 1);
    }

    #[test]
    fn test_touch_nonexistent_session() {
        let daemon = Daemon::new(DaemonConfig::default());
        assert!(!daemon.touch_session("nope"));
    }

    #[test]
    fn test_at_capacity() {
        let config = DaemonConfig {
            max_connections: 2,
            ..DaemonConfig::default()
        };
        let daemon = Daemon::new(config);
        assert!(!daemon.at_capacity());
        daemon.create_session("a");
        assert!(!daemon.at_capacity());
        daemon.create_session("b");
        assert!(daemon.at_capacity());
    }

    #[test]
    fn test_shutdown_clears_sessions() {
        let daemon = Daemon::new(DaemonConfig::default());
        daemon.create_session("a");
        daemon.create_session("b");
        let cleaned = daemon.shutdown();
        assert_eq!(cleaned, 2);
        assert_eq!(daemon.session_count(), 0);
        assert!(daemon.is_shutdown_requested());
    }

    #[test]
    fn test_health_check() {
        let daemon = Daemon::new(DaemonConfig::default());
        daemon.create_session("model");
        daemon.increment_requests();
        let health = daemon.health_check();
        assert_eq!(health.status, "ok");
        assert_eq!(health.session_count, 1);
        assert_eq!(health.request_count, 1);
        assert_eq!(health.max_connections, 10);
    }

    #[test]
    fn test_health_check_shutting_down() {
        let daemon = Daemon::new(DaemonConfig::default());
        daemon.request_shutdown();
        let health = daemon.health_check();
        assert_eq!(health.status, "shutting_down");
    }

    #[test]
    fn test_health_status_to_json() {
        let status = HealthStatus {
            status: "ok".to_string(),
            uptime_secs: 120,
            session_count: 3,
            request_count: 42,
            max_connections: 10,
            version: "0.1.0".to_string(),
        };
        let json = status.to_json();
        assert!(json.contains("\"status\":\"ok\""));
        assert!(json.contains("\"uptime_secs\":120"));
        assert!(json.contains("\"session_count\":3"));
    }

    #[test]
    fn test_validate_token_no_config() {
        let daemon = Daemon::new(DaemonConfig::default());
        assert!(daemon.validate_token("anything"));
    }

    #[test]
    fn test_validate_token_matching() {
        let config = DaemonConfig {
            auth_token: Some("secret".to_string()),
            ..DaemonConfig::default()
        };
        let daemon = Daemon::new(config);
        assert!(daemon.validate_token("secret"));
        assert!(!daemon.validate_token("wrong"));
    }

    #[test]
    fn test_pid_file_create_and_remove() {
        let dir = tempfile::tempdir().unwrap();
        let pid_path = dir.path().join("test.pid");
        let pid_file = PidFile::create(&pid_path).unwrap();
        assert!(pid_path.exists());
        assert_eq!(pid_file.pid(), std::process::id());

        let read_pid = PidFile::read(&pid_path).unwrap();
        assert_eq!(read_pid, std::process::id());

        pid_file.remove().unwrap();
        assert!(!pid_path.exists());
    }

    #[test]
    fn test_pid_file_drop_removes_file() {
        let dir = tempfile::tempdir().unwrap();
        let pid_path = dir.path().join("drop-test.pid");
        {
            let _pid_file = PidFile::create(&pid_path).unwrap();
            assert!(pid_path.exists());
        }
        // After drop, the file should be removed
        assert!(!pid_path.exists());
    }

    #[test]
    fn test_log_rotation_paths() {
        let rotation = LogRotation::new("/tmp/logs", "smartcode", 1024, 3);
        assert_eq!(rotation.current_log_path(), PathBuf::from("/tmp/logs/smartcode.log"));
        assert_eq!(rotation.rotated_log_path(1), PathBuf::from("/tmp/logs/smartcode.1.log"));
        assert_eq!(rotation.rotated_log_path(2), PathBuf::from("/tmp/logs/smartcode.2.log"));
    }

    #[test]
    fn test_log_rotation_needs_rotation() {
        let mut rotation = LogRotation::new("/tmp/logs", "test", 100, 3);
        assert!(!rotation.needs_rotation());
        rotation.add_bytes(50);
        assert!(!rotation.needs_rotation());
        rotation.add_bytes(50);
        assert!(rotation.needs_rotation());
    }

    #[test]
    fn test_log_rotation_rotate() {
        let dir = tempfile::tempdir().unwrap();
        let mut rotation = LogRotation::new(dir.path(), "app", 10, 3);

        // Create a current log file with content exceeding max size
        let current = rotation.current_log_path();
        std::fs::write(&current, "0123456789AB").unwrap(); // 12 bytes > 10
        rotation.update_size(12);

        assert!(rotation.needs_rotation());
        let rotated = rotation.rotate().unwrap();
        assert!(rotated);
        assert!(!current.exists());
        assert!(rotation.rotated_log_path(1).exists());
        assert_eq!(rotation.current_size(), 0);
    }

    #[test]
    fn test_signal_handler() {
        let handler = SignalHandler::new();
        assert!(!handler.is_shutdown_triggered());
        assert!(!handler.is_installed());

        handler.mark_installed();
        assert!(handler.is_installed());

        handler.trigger_shutdown();
        assert!(handler.is_shutdown_triggered());

        handler.reset();
        assert!(!handler.is_shutdown_triggered());
    }

    #[test]
    fn test_signal_handler_clone_shares_state() {
        let handler = SignalHandler::new();
        let cloned = handler.clone();
        handler.trigger_shutdown();
        assert!(cloned.is_shutdown_triggered());
    }

    #[test]
    fn test_daemon_state_shutdown_flag() {
        let state = DaemonState::new();
        assert!(!state.is_shutdown_requested());
        state.request_shutdown();
        assert!(state.is_shutdown_requested());
    }

    #[test]
    fn test_daemon_config_extended_defaults() {
        let config = DaemonConfig::default();
        assert!(config.pid_file.is_none());
        assert!(config.log_dir.is_none());
        assert_eq!(config.max_log_size_bytes, 10 * 1024 * 1024);
        assert_eq!(config.max_log_files, 5);
    }
}
