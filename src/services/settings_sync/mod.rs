//! Settings synchronization service
//!
//! Tracks synchronization state between local and remote settings.
//! No actual network I/O — only state management.

use std::time::Instant;

/// Configuration for settings synchronization.
#[derive(Debug, Clone)]
pub struct SyncConfig {
    /// Remote endpoint URL for syncing
    pub remote_url: Option<String>,
    /// Interval in seconds between automatic sync attempts
    pub sync_interval_secs: u64,
    /// Whether automatic syncing is enabled
    pub auto_sync: bool,
}

impl Default for SyncConfig {
    fn default() -> Self {
        Self {
            remote_url: None,
            sync_interval_secs: 300,
            auto_sync: false,
        }
    }
}

/// Current synchronization status.
#[derive(Debug, Clone)]
pub enum SyncStatus {
    /// No sync activity
    Idle,
    /// Currently syncing
    Syncing,
    /// Successfully synced at a given instant
    Synced(Instant),
    /// Last sync attempt failed
    Failed(String),
    /// Synchronization is disabled
    Disabled,
}

/// Manages settings synchronization state.
#[derive(Debug)]
pub struct SettingsSync {
    config: SyncConfig,
    status: SyncStatus,
    last_sync: Option<Instant>,
    local_version: u64,
    remote_version: u64,
}

impl SettingsSync {
    /// Create a new SettingsSync instance.
    pub fn new(config: SyncConfig) -> Self {
        let status = if config.auto_sync {
            SyncStatus::Idle
        } else {
            SyncStatus::Disabled
        };
        Self {
            config,
            status,
            last_sync: None,
            local_version: 0,
            remote_version: 0,
        }
    }

    /// Return the current sync status.
    pub fn status(&self) -> &SyncStatus {
        &self.status
    }

    /// Check whether a sync is needed based on version mismatch or interval.
    pub fn needs_sync(&self) -> bool {
        if !self.is_enabled() {
            return false;
        }
        if self.local_version != self.remote_version {
            return true;
        }
        match self.last_sync {
            None => true,
            Some(last) => last.elapsed().as_secs() >= self.config.sync_interval_secs,
        }
    }

    /// Mark the sync as successfully completed.
    pub fn mark_synced(&mut self) {
        let now = Instant::now();
        self.status = SyncStatus::Synced(now);
        self.last_sync = Some(now);
        self.remote_version = self.local_version;
    }

    /// Mark the sync as failed with an error message.
    pub fn mark_failed(&mut self, reason: impl Into<String>) {
        self.status = SyncStatus::Failed(reason.into());
    }

    /// Check whether syncing is enabled.
    pub fn is_enabled(&self) -> bool {
        self.config.auto_sync && self.config.remote_url.is_some()
    }

    /// Return the current (local_version, remote_version) pair.
    pub fn versions(&self) -> (u64, u64) {
        (self.local_version, self.remote_version)
    }

    /// Increment the local version (e.g., after a settings change).
    pub fn bump_local_version(&mut self) {
        self.local_version += 1;
    }

    /// Return a reference to the configuration.
    pub fn config(&self) -> &SyncConfig {
        &self.config
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enabled_config() -> SyncConfig {
        SyncConfig {
            remote_url: Some("https://sync.example.com".into()),
            sync_interval_secs: 60,
            auto_sync: true,
        }
    }

    #[test]
    fn test_new_disabled_by_default() {
        let sync = SettingsSync::new(SyncConfig::default());
        assert!(!sync.is_enabled());
        assert!(matches!(sync.status(), SyncStatus::Disabled));
    }

    #[test]
    fn test_enabled_needs_sync_initially() {
        let sync = SettingsSync::new(enabled_config());
        assert!(sync.is_enabled());
        assert!(sync.needs_sync());
    }

    #[test]
    fn test_mark_synced() {
        let mut sync = SettingsSync::new(enabled_config());
        sync.mark_synced();
        assert!(matches!(sync.status(), SyncStatus::Synced(_)));
        assert_eq!(sync.versions(), (0, 0));
    }

    #[test]
    fn test_version_mismatch_needs_sync() {
        let mut sync = SettingsSync::new(enabled_config());
        sync.mark_synced();
        sync.bump_local_version();
        assert_eq!(sync.versions(), (1, 0));
        assert!(sync.needs_sync());
    }

    #[test]
    fn test_mark_failed() {
        let mut sync = SettingsSync::new(enabled_config());
        sync.mark_failed("connection timeout");
        match sync.status() {
            SyncStatus::Failed(msg) => assert_eq!(msg, "connection timeout"),
            other => panic!("expected Failed, got {:?}", other),
        }
    }

    #[test]
    fn test_disabled_never_needs_sync() {
        let mut sync = SettingsSync::new(SyncConfig::default());
        sync.bump_local_version();
        assert!(!sync.needs_sync());
    }
}
