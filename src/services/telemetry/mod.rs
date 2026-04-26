//! Telemetry collection service
//!
//! Collects anonymous usage events for analytics. Events are buffered
//! locally and can be flushed on demand. No network I/O is performed
//! by this module.

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

/// Configuration for the telemetry collector.
#[derive(Debug, Clone)]
pub struct TelemetryConfig {
    /// Whether telemetry collection is enabled
    pub enabled: bool,
    /// Whether events are anonymized (strip identifying info)
    pub anonymous: bool,
    /// Remote endpoint URL for flushing events
    pub endpoint: Option<String>,
}

impl Default for TelemetryConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            anonymous: true,
            endpoint: None,
        }
    }
}

/// A single telemetry event.
#[derive(Debug, Clone)]
pub struct TelemetryEvent {
    /// Name identifying the event type
    pub event_name: String,
    /// Arbitrary properties attached to the event
    pub properties: HashMap<String, serde_json::Value>,
    /// UNIX timestamp (seconds) when the event was recorded
    pub timestamp: u64,
    /// Session identifier grouping related events
    pub session_id: String,
}

/// Collects and buffers telemetry events.
#[derive(Debug)]
pub struct TelemetryCollector {
    config: TelemetryConfig,
    events: Vec<TelemetryEvent>,
    session_id: String,
}

impl TelemetryCollector {
    /// Create a new collector with the given configuration and session ID.
    pub fn new(config: TelemetryConfig, session_id: impl Into<String>) -> Self {
        Self {
            config,
            events: Vec::new(),
            session_id: session_id.into(),
        }
    }

    /// Record an event if telemetry is enabled.
    pub fn track(
        &mut self,
        event_name: impl Into<String>,
        properties: HashMap<String, serde_json::Value>,
    ) {
        if !self.config.enabled {
            return;
        }
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        self.events.push(TelemetryEvent {
            event_name: event_name.into(),
            properties,
            timestamp,
            session_id: self.session_id.clone(),
        });
    }

    /// Drain all buffered events and return them.
    pub fn flush(&mut self) -> Vec<TelemetryEvent> {
        std::mem::take(&mut self.events)
    }

    /// Return the number of buffered events.
    pub fn event_count(&self) -> usize {
        self.events.len()
    }

    /// Check whether telemetry is enabled.
    pub fn is_enabled(&self) -> bool {
        self.config.enabled
    }

    /// Enable or disable telemetry collection.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.config.enabled = enabled;
    }

    /// Return a summary of collected events grouped by event name.
    pub fn summary(&self) -> HashMap<String, usize> {
        let mut counts: HashMap<String, usize> = HashMap::new();
        for event in &self.events {
            *counts.entry(event.event_name.clone()).or_insert(0) += 1;
        }
        counts
    }

    /// Return a reference to the session ID.
    pub fn session_id(&self) -> &str {
        &self.session_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enabled_config() -> TelemetryConfig {
        TelemetryConfig {
            enabled: true,
            anonymous: true,
            endpoint: Some("https://telemetry.example.com".into()),
        }
    }

    #[test]
    fn test_track_when_enabled() {
        let mut collector = TelemetryCollector::new(enabled_config(), "sess-1");
        collector.track("tool_use", HashMap::new());
        collector.track("tool_use", HashMap::new());
        assert_eq!(collector.event_count(), 2);
    }

    #[test]
    fn test_track_when_disabled() {
        let mut collector =
            TelemetryCollector::new(TelemetryConfig::default(), "sess-2");
        collector.track("tool_use", HashMap::new());
        assert_eq!(collector.event_count(), 0);
    }

    #[test]
    fn test_flush_drains_events() {
        let mut collector = TelemetryCollector::new(enabled_config(), "sess-3");
        collector.track("a", HashMap::new());
        collector.track("b", HashMap::new());
        let flushed = collector.flush();
        assert_eq!(flushed.len(), 2);
        assert_eq!(collector.event_count(), 0);
    }

    #[test]
    fn test_set_enabled_toggle() {
        let mut collector =
            TelemetryCollector::new(TelemetryConfig::default(), "sess-4");
        assert!(!collector.is_enabled());
        collector.set_enabled(true);
        assert!(collector.is_enabled());
        collector.track("event", HashMap::new());
        assert_eq!(collector.event_count(), 1);
    }

    #[test]
    fn test_summary() {
        let mut collector = TelemetryCollector::new(enabled_config(), "sess-5");
        collector.track("tool_use", HashMap::new());
        collector.track("tool_use", HashMap::new());
        collector.track("query", HashMap::new());
        let summary = collector.summary();
        assert_eq!(summary.get("tool_use"), Some(&2));
        assert_eq!(summary.get("query"), Some(&1));
    }

    #[test]
    fn test_event_has_session_id() {
        let mut collector = TelemetryCollector::new(enabled_config(), "my-session");
        collector.track("test", HashMap::new());
        let events = collector.flush();
        assert_eq!(events[0].session_id, "my-session");
    }
}
