//! Time formatting and parsing utilities.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Format a Duration as a human-readable string like "1m 23s" or "2h 5m".
pub fn format_duration(d: Duration) -> String {
    let total_secs = d.as_secs();

    if total_secs == 0 {
        let ms = d.as_millis();
        return format!("{}ms", ms);
    }

    let hours = total_secs / 3600;
    let minutes = (total_secs % 3600) / 60;
    let seconds = total_secs % 60;

    if hours > 0 {
        if minutes > 0 {
            format!("{}h {}m", hours, minutes)
        } else {
            format!("{}h", hours)
        }
    } else if minutes > 0 {
        if seconds > 0 {
            format!("{}m {}s", minutes, seconds)
        } else {
            format!("{}m", minutes)
        }
    } else {
        format!("{}s", seconds)
    }
}

/// Format a unix timestamp as a relative time string ("3 minutes ago", "yesterday").
pub fn format_relative(timestamp: u64) -> String {
    let now = now_unix();
    if timestamp > now {
        return "in the future".to_string();
    }
    let diff = now - timestamp;

    if diff < 60 {
        return "just now".to_string();
    }
    if diff < 3600 {
        let mins = diff / 60;
        return if mins == 1 {
            "1 minute ago".to_string()
        } else {
            format!("{} minutes ago", mins)
        };
    }
    if diff < 86400 {
        let hours = diff / 3600;
        return if hours == 1 {
            "1 hour ago".to_string()
        } else {
            format!("{} hours ago", hours)
        };
    }
    if diff < 86400 * 2 {
        return "yesterday".to_string();
    }
    if diff < 86400 * 30 {
        let days = diff / 86400;
        return format!("{} days ago", days);
    }
    if diff < 86400 * 365 {
        let months = diff / (86400 * 30);
        return if months == 1 {
            "1 month ago".to_string()
        } else {
            format!("{} months ago", months)
        };
    }
    let years = diff / (86400 * 365);
    if years == 1 {
        "1 year ago".to_string()
    } else {
        format!("{} years ago", years)
    }
}

/// Current time as a unix timestamp (seconds since epoch).
pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// Current time as an ISO 8601 string.
pub fn now_iso8601() -> String {
    chrono::Utc::now().to_rfc3339()
}

/// Parse a duration string like "30s", "5m", "1h", "2d" into a Duration.
pub fn parse_duration_str(s: &str) -> Option<Duration> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }

    let (num_str, unit) = if s.ends_with("ms") {
        (&s[..s.len() - 2], "ms")
    } else {
        let last = s.chars().last()?;
        if last.is_ascii_alphabetic() {
            (&s[..s.len() - 1], &s[s.len() - 1..])
        } else {
            // No unit, assume seconds
            (s, "s")
        }
    };

    let num: f64 = num_str.trim().parse().ok()?;
    if num < 0.0 {
        return None;
    }

    let millis = match unit {
        "ms" => num,
        "s" => num * 1000.0,
        "m" => num * 60_000.0,
        "h" => num * 3_600_000.0,
        "d" => num * 86_400_000.0,
        _ => return None,
    };

    Some(Duration::from_millis(millis as u64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_duration_ms() {
        assert_eq!(format_duration(Duration::from_millis(500)), "500ms");
    }

    #[test]
    fn test_format_duration_seconds() {
        assert_eq!(format_duration(Duration::from_secs(45)), "45s");
    }

    #[test]
    fn test_format_duration_minutes() {
        assert_eq!(format_duration(Duration::from_secs(90)), "1m 30s");
    }

    #[test]
    fn test_format_duration_hours() {
        assert_eq!(format_duration(Duration::from_secs(7500)), "2h 5m");
    }

    #[test]
    fn test_format_relative_just_now() {
        let ts = now_unix();
        assert_eq!(format_relative(ts), "just now");
    }

    #[test]
    fn test_parse_duration_str() {
        assert_eq!(parse_duration_str("30s"), Some(Duration::from_secs(30)));
        assert_eq!(parse_duration_str("5m"), Some(Duration::from_secs(300)));
        assert_eq!(parse_duration_str("1h"), Some(Duration::from_secs(3600)));
        assert_eq!(parse_duration_str("500ms"), Some(Duration::from_millis(500)));
        assert!(parse_duration_str("").is_none());
        assert!(parse_duration_str("abc").is_none());
    }

    #[test]
    fn test_now_unix_positive() {
        assert!(now_unix() > 1_700_000_000);
    }

    #[test]
    fn test_now_iso8601_format() {
        let s = now_iso8601();
        assert!(s.contains('T'));
        assert!(s.len() > 10);
    }
}
