/// URL utilities — basic parsing without external crate.

/// Check if a string looks like a valid URL (http/https with a host).
pub fn is_valid_url(s: &str) -> bool {
    let s = s.trim();
    let rest = if let Some(r) = s.strip_prefix("https://") {
        r
    } else if let Some(r) = s.strip_prefix("http://") {
        r
    } else {
        return false;
    };
    // Must have a non-empty host
    let host_end = rest.find('/').unwrap_or(rest.len());
    let host_part = &rest[..host_end];
    let host = if let Some(at) = host_part.rfind('@') {
        &host_part[at + 1..]
    } else {
        host_part
    };
    // Strip port
    let host = if let Some(colon) = host.rfind(':') {
        &host[..colon]
    } else {
        host
    };
    !host.is_empty() && host.contains('.')
}

/// Extract the domain (host) from a URL string.
pub fn extract_domain(url: &str) -> Option<String> {
    let url = url.trim();
    let rest = url.strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let host_end = rest.find('/').unwrap_or(rest.len());
    let host_part = &rest[..host_end];
    // Strip user info
    let host = if let Some(at) = host_part.rfind('@') {
        &host_part[at + 1..]
    } else {
        host_part
    };
    // Strip port
    let host = if let Some(colon) = host.rfind(':') {
        &host[..colon]
    } else {
        host
    };
    if host.is_empty() {
        None
    } else {
        Some(host.to_lowercase())
    }
}

/// Check if a URL is internal (matches any of the given allowed domains).
pub fn is_internal_url(url: &str, allowed_domains: &[&str]) -> bool {
    if let Some(domain) = extract_domain(url) {
        allowed_domains.iter().any(|&d| {
            domain == d.to_lowercase()
                || domain.ends_with(&format!(".{}", d.to_lowercase()))
        })
    } else {
        false
    }
}

/// Remove credentials (user:pass@) from a URL.
pub fn sanitize_url(url: &str) -> String {
    let url = url.trim();
    let (scheme, rest) = if let Some(r) = url.strip_prefix("https://") {
        ("https://", r)
    } else if let Some(r) = url.strip_prefix("http://") {
        ("http://", r)
    } else {
        return url.to_string();
    };

    if let Some(at) = rest.find('@') {
        // Only strip if '@' is before the first '/'
        let slash = rest.find('/').unwrap_or(rest.len());
        if at < slash {
            return format!("{}{}", scheme, &rest[at + 1..]);
        }
    }
    url.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_valid_url_valid() {
        assert!(is_valid_url("https://example.com"));
        assert!(is_valid_url("http://sub.example.com/path?q=1"));
    }

    #[test]
    fn test_is_valid_url_invalid() {
        assert!(!is_valid_url("not a url"));
        assert!(!is_valid_url("ftp://example.com"));
        assert!(!is_valid_url("https://"));
    }

    #[test]
    fn test_extract_domain() {
        assert_eq!(extract_domain("https://Example.COM/path"), Some("example.com".into()));
        assert_eq!(extract_domain("http://user:pass@host.io:8080/x"), Some("host.io".into()));
    }

    #[test]
    fn test_extract_domain_none() {
        assert_eq!(extract_domain("garbage"), None);
    }

    #[test]
    fn test_is_internal_url() {
        assert!(is_internal_url("https://app.example.com/api", &["example.com"]));
        assert!(!is_internal_url("https://evil.com", &["example.com"]));
    }

    #[test]
    fn test_sanitize_url_with_creds() {
        assert_eq!(
            sanitize_url("https://user:pass@host.com/path"),
            "https://host.com/path"
        );
    }

    #[test]
    fn test_sanitize_url_no_creds() {
        assert_eq!(
            sanitize_url("https://host.com/path"),
            "https://host.com/path"
        );
    }
}
