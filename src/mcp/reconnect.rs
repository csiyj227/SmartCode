use std::time::{Duration, Instant};

/// Configuration for automatic reconnection behavior
#[derive(Debug, Clone)]
pub struct ReconnectConfig {
    /// Maximum number of reconnection attempts before giving up
    pub max_attempts: u32,
    /// Base delay in milliseconds before the first retry
    pub base_delay_ms: u64,
    /// Maximum delay in milliseconds (caps exponential backoff)
    pub max_delay_ms: u64,
    /// Multiplier applied to the delay after each failed attempt
    pub backoff_multiplier: f64,
}

impl Default for ReconnectConfig {
    fn default() -> Self {
        Self {
            max_attempts: 5,
            base_delay_ms: 1000,
            max_delay_ms: 30000,
            backoff_multiplier: 2.0,
        }
    }
}

/// Current state of the reconnection state machine
#[derive(Debug)]
pub enum ReconnectState {
    /// Successfully connected
    Connected,
    /// Connection lost, not yet attempting reconnection
    Disconnected,
    /// Actively attempting to reconnect
    Reconnecting {
        /// Current attempt number (1-based)
        attempt: u32,
        /// When the next retry should be attempted
        next_retry_at: Instant,
    },
    /// All reconnection attempts exhausted
    Failed {
        /// Total attempts made
        attempts: u32,
        /// Description of the last error encountered
        last_error: String,
    },
    /// Reconnection has been explicitly disabled
    Disabled,
}

/// Manages the reconnection lifecycle for an MCP connection
pub struct ReconnectManager {
    /// Reconnection configuration
    config: ReconnectConfig,
    /// Current state
    state: ReconnectState,
    /// Total number of successful reconnections over the manager's lifetime
    total_reconnects: u64,
    /// Timestamp of the last successful connection
    last_connected_at: Option<Instant>,
}

impl ReconnectManager {
    /// Create a new reconnect manager with the given configuration
    pub fn new(config: ReconnectConfig) -> Self {
        Self {
            config,
            state: ReconnectState::Disconnected,
            total_reconnects: 0,
            last_connected_at: None,
        }
    }

    /// Called when a connection is successfully established.
    /// Sets state to Connected and records the timestamp.
    pub fn on_connected(&mut self) {
        self.state = ReconnectState::Connected;
        self.last_connected_at = Some(Instant::now());
    }

    /// Called when the connection is lost.
    /// Transitions to Reconnecting with attempt 1 if reconnection is not disabled.
    pub fn on_disconnected(&mut self) {
        if matches!(self.state, ReconnectState::Disabled) {
            return;
        }
        let delay = Duration::from_millis(self.config.base_delay_ms);
        self.state = ReconnectState::Reconnecting {
            attempt: 1,
            next_retry_at: Instant::now() + delay,
        };
    }

    /// Called when a reconnection attempt succeeds.
    /// Transitions back to Connected and increments the reconnect counter.
    pub fn on_reconnect_success(&mut self) {
        self.state = ReconnectState::Connected;
        self.last_connected_at = Some(Instant::now());
        self.total_reconnects += 1;
    }

    /// Called when a reconnection attempt fails.
    /// Either schedules the next attempt or transitions to Failed.
    pub fn on_reconnect_failure(&mut self, error: &str) {
        let current_attempt = match &self.state {
            ReconnectState::Reconnecting { attempt, .. } => *attempt,
            _ => 1,
        };

        if current_attempt >= self.config.max_attempts {
            self.state = ReconnectState::Failed {
                attempts: current_attempt,
                last_error: error.to_string(),
            };
        } else {
            let next_attempt = current_attempt + 1;
            let delay = self.compute_delay(current_attempt);
            self.state = ReconnectState::Reconnecting {
                attempt: next_attempt,
                next_retry_at: Instant::now() + delay,
            };
        }
    }

    /// Returns true if a reconnection attempt should be made
    pub fn should_reconnect(&self) -> bool {
        matches!(self.state, ReconnectState::Reconnecting { .. })
    }

    /// Compute the delay before the next reconnection attempt using
    /// exponential backoff. Includes a simple jitter component.
    pub fn next_delay(&self) -> Duration {
        let attempt = match &self.state {
            ReconnectState::Reconnecting { attempt, .. } => *attempt,
            _ => 1,
        };
        self.compute_delay(attempt)
    }

    /// Get a reference to the current state
    pub fn state(&self) -> &ReconnectState {
        &self.state
    }

    /// Check whether the manager is in the Connected state
    pub fn is_connected(&self) -> bool {
        matches!(self.state, ReconnectState::Connected)
    }

    /// Reset the manager back to its initial Disconnected state
    pub fn reset(&mut self) {
        self.state = ReconnectState::Disconnected;
        self.total_reconnects = 0;
        self.last_connected_at = None;
    }

    /// Disable automatic reconnection
    pub fn disable(&mut self) {
        self.state = ReconnectState::Disabled;
    }

    /// Get the total number of successful reconnections
    pub fn total_reconnects(&self) -> u64 {
        self.total_reconnects
    }

    /// Compute delay for a given attempt number using exponential backoff
    fn compute_delay(&self, attempt: u32) -> Duration {
        let exponent = attempt.saturating_sub(1);
        let multiplied = self.config.base_delay_ms as f64
            * self.config.backoff_multiplier.powi(exponent as i32);
        let capped = multiplied.min(self.config.max_delay_ms as f64) as u64;
        // Simple jitter: add up to 10% of the delay
        let jitter = capped / 10;
        Duration::from_millis(capped + jitter)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config() {
        let cfg = ReconnectConfig::default();
        assert_eq!(cfg.max_attempts, 5);
        assert_eq!(cfg.base_delay_ms, 1000);
        assert_eq!(cfg.max_delay_ms, 30000);
        assert!((cfg.backoff_multiplier - 2.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_initial_state_is_disconnected() {
        let mgr = ReconnectManager::new(ReconnectConfig::default());
        assert!(!mgr.is_connected());
        assert!(matches!(mgr.state(), ReconnectState::Disconnected));
        assert_eq!(mgr.total_reconnects(), 0);
    }

    #[test]
    fn test_on_connected() {
        let mut mgr = ReconnectManager::new(ReconnectConfig::default());
        mgr.on_connected();
        assert!(mgr.is_connected());
        assert!(mgr.last_connected_at.is_some());
    }

    #[test]
    fn test_on_disconnected_starts_reconnecting() {
        let mut mgr = ReconnectManager::new(ReconnectConfig::default());
        mgr.on_connected();
        mgr.on_disconnected();
        assert!(mgr.should_reconnect());
        match mgr.state() {
            ReconnectState::Reconnecting { attempt, .. } => assert_eq!(*attempt, 1),
            other => panic!("expected Reconnecting, got {:?}", other),
        }
    }

    #[test]
    fn test_on_reconnect_success() {
        let mut mgr = ReconnectManager::new(ReconnectConfig::default());
        mgr.on_connected();
        mgr.on_disconnected();
        mgr.on_reconnect_success();
        assert!(mgr.is_connected());
        assert_eq!(mgr.total_reconnects(), 1);
    }

    #[test]
    fn test_on_reconnect_failure_increments() {
        let mut mgr = ReconnectManager::new(ReconnectConfig::default());
        mgr.on_connected();
        mgr.on_disconnected(); // attempt 1
        mgr.on_reconnect_failure("connection refused"); // moves to attempt 2
        assert!(mgr.should_reconnect());
        match mgr.state() {
            ReconnectState::Reconnecting { attempt, .. } => assert_eq!(*attempt, 2),
            other => panic!("expected Reconnecting, got {:?}", other),
        }
    }

    #[test]
    fn test_max_attempts_reached() {
        let cfg = ReconnectConfig {
            max_attempts: 2,
            ..Default::default()
        };
        let mut mgr = ReconnectManager::new(cfg);
        mgr.on_connected();
        mgr.on_disconnected(); // attempt 1
        mgr.on_reconnect_failure("err1"); // attempt 1 failed -> move to 2
        mgr.on_reconnect_failure("err2"); // attempt 2 failed -> Failed

        assert!(!mgr.should_reconnect());
        match mgr.state() {
            ReconnectState::Failed { attempts, last_error } => {
                assert_eq!(*attempts, 2);
                assert_eq!(last_error, "err2");
            }
            other => panic!("expected Failed, got {:?}", other),
        }
    }

    #[test]
    fn test_exponential_backoff_increases() {
        let cfg = ReconnectConfig {
            base_delay_ms: 100,
            max_delay_ms: 10000,
            backoff_multiplier: 2.0,
            max_attempts: 10,
        };
        let mut mgr = ReconnectManager::new(cfg);
        mgr.on_connected();
        mgr.on_disconnected();

        let d1 = mgr.next_delay();
        mgr.on_reconnect_failure("e");
        let d2 = mgr.next_delay();
        mgr.on_reconnect_failure("e");
        let d3 = mgr.next_delay();

        // Each delay should be larger than the previous
        assert!(d2 > d1, "d2={:?} should be > d1={:?}", d2, d1);
        assert!(d3 > d2, "d3={:?} should be > d2={:?}", d3, d2);
    }

    #[test]
    fn test_delay_capped_at_max() {
        let cfg = ReconnectConfig {
            base_delay_ms: 10000,
            max_delay_ms: 15000,
            backoff_multiplier: 10.0,
            max_attempts: 5,
        };
        let mut mgr = ReconnectManager::new(cfg);
        mgr.on_connected();
        mgr.on_disconnected();
        mgr.on_reconnect_failure("e");
        mgr.on_reconnect_failure("e");

        let delay = mgr.next_delay();
        // max_delay_ms is 15000, with 10% jitter: max 16500ms
        assert!(delay.as_millis() <= 16500, "delay {:?} exceeds cap", delay);
    }

    #[test]
    fn test_disable_prevents_reconnection() {
        let mut mgr = ReconnectManager::new(ReconnectConfig::default());
        mgr.on_connected();
        mgr.disable();
        assert!(matches!(mgr.state(), ReconnectState::Disabled));

        // on_disconnected should be a no-op when disabled
        mgr.on_disconnected();
        assert!(matches!(mgr.state(), ReconnectState::Disabled));
        assert!(!mgr.should_reconnect());
    }

    #[test]
    fn test_reset() {
        let mut mgr = ReconnectManager::new(ReconnectConfig::default());
        mgr.on_connected();
        mgr.on_disconnected();
        mgr.on_reconnect_success();
        assert_eq!(mgr.total_reconnects(), 1);

        mgr.reset();
        assert!(matches!(mgr.state(), ReconnectState::Disconnected));
        assert_eq!(mgr.total_reconnects(), 0);
        assert!(mgr.last_connected_at.is_none());
    }

    #[test]
    fn test_full_reconnect_lifecycle() {
        let cfg = ReconnectConfig {
            max_attempts: 3,
            ..Default::default()
        };
        let mut mgr = ReconnectManager::new(cfg);

        // Initial connection
        mgr.on_connected();
        assert!(mgr.is_connected());

        // Connection drops
        mgr.on_disconnected();
        assert!(mgr.should_reconnect());

        // First attempt fails
        mgr.on_reconnect_failure("timeout");
        assert!(mgr.should_reconnect());

        // Second attempt succeeds
        mgr.on_reconnect_success();
        assert!(mgr.is_connected());
        assert_eq!(mgr.total_reconnects(), 1);

        // Drops again
        mgr.on_disconnected();
        mgr.on_reconnect_failure("refused");
        mgr.on_reconnect_failure("refused");
        mgr.on_reconnect_failure("refused");

        // Should be Failed now
        assert!(!mgr.should_reconnect());
        assert!(matches!(mgr.state(), ReconnectState::Failed { .. }));
    }
}
