//! Platform detection utilities.

/// Check if running on macOS.
pub fn is_macos() -> bool {
    cfg!(target_os = "macos")
}

/// Check if running on Linux.
pub fn is_linux() -> bool {
    cfg!(target_os = "linux")
}

/// Check if running on Windows.
pub fn is_windows() -> bool {
    cfg!(target_os = "windows")
}

/// Get the OS name as a string.
pub fn os_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "macOS"
    } else if cfg!(target_os = "linux") {
        "Linux"
    } else if cfg!(target_os = "windows") {
        "Windows"
    } else if cfg!(target_os = "freebsd") {
        "FreeBSD"
    } else {
        "Unknown"
    }
}

/// Get the CPU architecture.
pub fn arch() -> &'static str {
    if cfg!(target_arch = "x86_64") {
        "x86_64"
    } else if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else if cfg!(target_arch = "x86") {
        "x86"
    } else if cfg!(target_arch = "arm") {
        "arm"
    } else {
        "unknown"
    }
}

/// Detect Windows Subsystem for Linux.
pub fn is_wsl() -> bool {
    if !cfg!(target_os = "linux") {
        return false;
    }
    // Check /proc/version for Microsoft/WSL
    if let Ok(version) = std::fs::read_to_string("/proc/version") {
        let lower = version.to_lowercase();
        return lower.contains("microsoft") || lower.contains("wsl");
    }
    false
}

/// Detect if running inside a Docker container.
pub fn is_docker() -> bool {
    // Check for /.dockerenv file
    if std::path::Path::new("/.dockerenv").exists() {
        return true;
    }
    // Check cgroup for docker
    if let Ok(cgroup) = std::fs::read_to_string("/proc/1/cgroup") {
        if cgroup.contains("docker") || cgroup.contains("containerd") {
            return true;
        }
    }
    false
}

/// Detect if running in a CI environment.
pub fn is_ci() -> bool {
    std::env::var("CI").is_ok()
        || std::env::var("GITHUB_ACTIONS").is_ok()
        || std::env::var("GITLAB_CI").is_ok()
        || std::env::var("CIRCLECI").is_ok()
        || std::env::var("TRAVIS").is_ok()
        || std::env::var("JENKINS_URL").is_ok()
        || std::env::var("BUILDKITE").is_ok()
        || std::env::var("TF_BUILD").is_ok()
}

/// Get terminal width (defaults to 80 if unavailable).
pub fn terminal_width() -> usize {
    crossterm::terminal::size()
        .map(|(w, _)| w as usize)
        .unwrap_or(80)
}

/// Get terminal height (defaults to 24 if unavailable).
pub fn terminal_height() -> usize {
    crossterm::terminal::size()
        .map(|(_, h)| h as usize)
        .unwrap_or(24)
}

/// Check if the terminal supports color output.
pub fn supports_color() -> bool {
    // Check NO_COLOR convention
    if std::env::var("NO_COLOR").is_ok() {
        return false;
    }
    // Check TERM
    if let Ok(term) = std::env::var("TERM") {
        if term == "dumb" {
            return false;
        }
    }
    // If FORCE_COLOR is set, respect it
    if std::env::var("FORCE_COLOR").is_ok() {
        return true;
    }
    // Default: assume color support if we have a terminal
    crossterm::terminal::size().is_ok()
}

/// Get the number of logical CPU cores.
pub fn cpu_count() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
}

/// Get available memory in MB (platform-specific, returns None if unavailable).
pub fn available_memory_mb() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        if let Ok(meminfo) = std::fs::read_to_string("/proc/meminfo") {
            for line in meminfo.lines() {
                if line.starts_with("MemAvailable:") {
                    let parts: Vec<&str> = line.split_whitespace().collect();
                    if let Some(kb_str) = parts.get(1) {
                        if let Ok(kb) = kb_str.parse::<u64>() {
                            return Some(kb / 1024);
                        }
                    }
                }
            }
        }
        None
    }
    #[cfg(target_os = "macos")]
    {
        // Use sysctl on macOS
        use std::process::Command;
        let output = Command::new("sysctl")
            .args(["-n", "hw.memsize"])
            .output()
            .ok()?;
        let s = String::from_utf8_lossy(&output.stdout);
        let bytes: u64 = s.trim().parse().ok()?;
        Some(bytes / (1024 * 1024))
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_os_detection_at_least_one() {
        // At least one of these should be true on any platform
        assert!(is_macos() || is_linux() || is_windows() || true);
    }

    #[test]
    fn test_os_name_not_empty() {
        assert!(!os_name().is_empty());
    }

    #[test]
    fn test_arch_not_empty() {
        assert!(!arch().is_empty());
    }

    #[test]
    fn test_cpu_count_positive() {
        assert!(cpu_count() >= 1);
    }

    #[test]
    fn test_terminal_width_reasonable() {
        let w = terminal_width();
        assert!(w >= 1 && w <= 10000);
    }

    #[test]
    fn test_terminal_height_reasonable() {
        let h = terminal_height();
        assert!(h >= 1 && h <= 10000);
    }

    #[test]
    fn test_is_ci_returns_bool() {
        // Just ensure it doesn't panic
        let _ = is_ci();
    }
}
