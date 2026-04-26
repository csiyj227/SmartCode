//! Update checker
//!
//! Self-update check: compare current version against the latest
//! release, display update notification if outdated, and cache
//! check results to avoid excessive network requests.

use serde::Deserialize;
use std::path::PathBuf;
use std::time::SystemTime;

/// crates.io version metadata.
#[derive(Debug, Deserialize)]
struct CrateVersion {
    #[serde(rename = "vers")]
    version: String,
    #[serde(default)]
    yanked: bool,
}

/// crates.io API response.
#[derive(Debug, Deserialize)]
struct CrateVersionsResponse {
    versions: Vec<CrateVersion>,
}

/// Information about an available update.
#[derive(Debug, Clone)]
pub struct UpdateInfo {
    /// Currently installed version.
    pub current: String,
    /// Latest available version.
    pub latest: String,
    /// Human-readable update message.
    pub message: String,
}

impl std::fmt::Display for UpdateInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

/// Cached update check result stored on disk.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct CachedCheck {
    /// Latest version found.
    latest_version: String,
    /// When the check was performed (Unix epoch seconds).
    checked_at_epoch: u64,
}

/// Update checker
pub struct UpdateChecker;

impl UpdateChecker {
    /// crates.io API URL.
    const CRATES_IO_API: &'static str = "https://crates.io/api/v1/crates/smart-code";

    /// Cache duration: don't check more than once every 4 hours.
    const CACHE_DURATION_SECS: u64 = 4 * 60 * 60;

    /// Path to the update check cache file.
    fn cache_path() -> PathBuf {
        let config_dir = dirs_path();
        config_dir.join("update-check.json")
    }

    /// Check for updates, using cache if available.
    ///
    /// Returns `Some(UpdateInfo)` if a newer version exists.
    /// Returns `None` if current, on error, or if cached result is fresh.
    pub async fn check_update(current_version: &str) -> Option<UpdateInfo> {
        // Check cache first
        if let Some(cached) = Self::load_cache() {
            if !Self::is_cache_expired(&cached) {
                return if Self::is_newer(current_version, &cached.latest_version) {
                    Some(Self::make_update_info(current_version, &cached.latest_version))
                } else {
                    None
                };
            }
        }

        // Fetch from network
        let latest = Self::fetch_latest_version().await?;

        // Save cache
        Self::save_cache(&latest);

        if Self::is_newer(current_version, &latest) {
            Some(Self::make_update_info(current_version, &latest))
        } else {
            None
        }
    }

    /// Check version comparison without network (for offline use).
    pub fn check_offline(current_version: &str) -> Option<UpdateInfo> {
        let cached = Self::load_cache()?;
        if Self::is_newer(current_version, &cached.latest_version) {
            Some(Self::make_update_info(current_version, &cached.latest_version))
        } else {
            None
        }
    }

    /// Fetch the latest non-yanked version from crates.io.
    async fn fetch_latest_version() -> Option<String> {
        let client = reqwest::Client::builder()
            .user_agent("smart-code-update-checker")
            .timeout(std::time::Duration::from_secs(5))
            .build()
            .ok()?;

        let response = client
            .get(Self::CRATES_IO_API)
            .send()
            .await
            .ok()?;

        if !response.status().is_success() {
            return None;
        }

        let data: CrateVersionsResponse = response.json().await.ok()?;

        data.versions
            .iter()
            .filter(|v| !v.yanked)
            .map(|v| v.version.clone())
            .next()
    }

    /// Compare two semver version strings.
    ///
    /// Returns `true` if `latest` is newer than `current`.
    pub fn is_newer(current: &str, latest: &str) -> bool {
        let parse_version = |v: &str| -> Vec<u64> {
            v.trim_start_matches('v')
                .split('.')
                .filter_map(|part| {
                    let numeric = part.split('-').next().unwrap_or("0");
                    numeric.parse::<u64>().ok()
                })
                .collect()
        };

        let current_parts = parse_version(current);
        let latest_parts = parse_version(latest);

        let max_len = current_parts.len().max(latest_parts.len());
        for i in 0..max_len {
            let c = current_parts.get(i).copied().unwrap_or(0);
            let l = latest_parts.get(i).copied().unwrap_or(0);
            if l > c {
                return true;
            }
            if l < c {
                return false;
            }
        }

        false
    }

    /// Format the update notification message.
    pub fn format_notification(info: &UpdateInfo) -> String {
        format!(
            "\n  Update available: {} -> {}\n  Run `cargo install smart-code` to update\n",
            info.current, info.latest
        )
    }

    /// Check if a version string is a pre-release (contains '-').
    pub fn is_prerelease(version: &str) -> bool {
        let stripped = version.trim_start_matches('v');
        stripped.contains('-')
    }

    fn make_update_info(current: &str, latest: &str) -> UpdateInfo {
        UpdateInfo {
            current: current.to_string(),
            latest: latest.to_string(),
            message: format!(
                "New version available: {} -> {} (run `cargo install smart-code` to update)",
                current, latest
            ),
        }
    }

    fn load_cache() -> Option<CachedCheck> {
        let path = Self::cache_path();
        let data = std::fs::read_to_string(&path).ok()?;
        serde_json::from_str(&data).ok()
    }

    fn save_cache(latest_version: &str) {
        let cache = CachedCheck {
            latest_version: latest_version.to_string(),
            checked_at_epoch: SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
        };
        let path = Self::cache_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string(&cache) {
            let _ = std::fs::write(&path, json);
        }
    }

    fn is_cache_expired(cached: &CachedCheck) -> bool {
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        now.saturating_sub(cached.checked_at_epoch) > Self::CACHE_DURATION_SECS
    }
}

/// Get the SmartCode config directory path.
fn dirs_path() -> PathBuf {
    if let Some(home) = std::env::var_os("HOME") {
        PathBuf::from(home).join(".config").join("smartcode")
    } else {
        std::env::temp_dir().join("smartcode")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_newer_true() {
        assert!(UpdateChecker::is_newer("0.1.0", "0.2.0"));
        assert!(UpdateChecker::is_newer("1.0.0", "1.0.1"));
        assert!(UpdateChecker::is_newer("0.9.9", "1.0.0"));
    }

    #[test]
    fn test_is_newer_false() {
        assert!(!UpdateChecker::is_newer("1.0.0", "1.0.0"));
        assert!(!UpdateChecker::is_newer("2.0.0", "1.9.9"));
        assert!(!UpdateChecker::is_newer("0.2.0", "0.1.0"));
    }

    #[test]
    fn test_is_newer_different_lengths() {
        assert!(UpdateChecker::is_newer("1.0", "1.0.1"));
        assert!(!UpdateChecker::is_newer("1.0.1", "1.0"));
    }

    #[test]
    fn test_is_newer_with_v_prefix() {
        assert!(UpdateChecker::is_newer("v0.1.0", "v0.2.0"));
        assert!(!UpdateChecker::is_newer("v1.0.0", "v0.9.0"));
    }

    #[test]
    fn test_update_info_display() {
        let info = UpdateInfo {
            current: "0.1.0".to_string(),
            latest: "0.2.0".to_string(),
            message: "Update available!".to_string(),
        };
        assert_eq!(format!("{}", info), "Update available!");
    }

    #[test]
    fn test_is_prerelease() {
        assert!(UpdateChecker::is_prerelease("1.0.0-beta.1"));
        assert!(UpdateChecker::is_prerelease("v2.0.0-rc.1"));
        assert!(!UpdateChecker::is_prerelease("1.0.0"));
        assert!(!UpdateChecker::is_prerelease("v1.0.0"));
    }

    #[test]
    fn test_format_notification() {
        let info = UpdateInfo {
            current: "0.1.0".to_string(),
            latest: "0.2.0".to_string(),
            message: String::new(),
        };
        let notification = UpdateChecker::format_notification(&info);
        assert!(notification.contains("0.1.0"));
        assert!(notification.contains("0.2.0"));
        assert!(notification.contains("cargo install"));
    }

    #[test]
    fn test_make_update_info() {
        let info = UpdateChecker::make_update_info("0.1.0", "0.2.0");
        assert_eq!(info.current, "0.1.0");
        assert_eq!(info.latest, "0.2.0");
        assert!(info.message.contains("0.1.0"));
        assert!(info.message.contains("0.2.0"));
    }

    #[test]
    fn test_cache_expired() {
        let cached = CachedCheck {
            latest_version: "1.0.0".to_string(),
            checked_at_epoch: 0, // epoch = definitely expired
        };
        assert!(UpdateChecker::is_cache_expired(&cached));
    }

    #[test]
    fn test_cache_not_expired() {
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let cached = CachedCheck {
            latest_version: "1.0.0".to_string(),
            checked_at_epoch: now,
        };
        assert!(!UpdateChecker::is_cache_expired(&cached));
    }
}
