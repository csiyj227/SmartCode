/// Semantic version parsing and comparison.

use std::fmt;

/// A semantic version: major.minor.patch with optional pre-release tag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Option<String>,
}

impl SemVer {
    /// Parse a version string like "1.2.3" or "1.2.3-beta.1".
    pub fn parse(s: &str) -> Option<SemVer> {
        let s = s.strip_prefix('v').unwrap_or(s);
        let (version_part, pre) = if let Some(idx) = s.find('-') {
            (&s[..idx], Some(s[idx + 1..].to_string()))
        } else {
            (s, None)
        };

        let parts: Vec<&str> = version_part.split('.').collect();
        if parts.len() < 2 || parts.len() > 3 {
            return None;
        }
        let major = parts[0].parse().ok()?;
        let minor = parts[1].parse().ok()?;
        let patch = if parts.len() == 3 {
            parts[2].parse().ok()?
        } else {
            0
        };
        Some(SemVer { major, minor, patch, pre })
    }

    /// Compare two versions. Returns Ordering.
    pub fn compare(&self, other: &SemVer) -> std::cmp::Ordering {
        self.cmp_tuple().cmp(&other.cmp_tuple())
            .then_with(|| match (&self.pre, &other.pre) {
                (None, None) => std::cmp::Ordering::Equal,
                (Some(_), None) => std::cmp::Ordering::Less, // pre-release < release
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (Some(a), Some(b)) => a.cmp(b),
            })
    }

    fn cmp_tuple(&self) -> (u64, u64, u64) {
        (self.major, self.minor, self.patch)
    }

    /// Check if this version satisfies a simple range expression.
    /// Supported: "^1.2.3" (compatible), "~1.2.3" (patch-level), ">=1.2.3", exact "1.2.3".
    pub fn satisfies_range(&self, range: &str) -> bool {
        let range = range.trim();
        if let Some(rest) = range.strip_prefix('^') {
            if let Some(base) = SemVer::parse(rest) {
                // ^major.minor.patch: >=base, <next major (or minor if major==0)
                if self.compare(&base) == std::cmp::Ordering::Less {
                    return false;
                }
                if base.major > 0 {
                    return self.major == base.major;
                }
                // major==0: lock minor
                return self.major == 0 && self.minor == base.minor;
            }
        } else if let Some(rest) = range.strip_prefix('~') {
            if let Some(base) = SemVer::parse(rest) {
                if self.compare(&base) == std::cmp::Ordering::Less {
                    return false;
                }
                return self.major == base.major && self.minor == base.minor;
            }
        } else if let Some(rest) = range.strip_prefix(">=") {
            if let Some(base) = SemVer::parse(rest) {
                return self.compare(&base) != std::cmp::Ordering::Less;
            }
        } else if let Some(base) = SemVer::parse(range) {
            return self.compare(&base) == std::cmp::Ordering::Equal;
        }
        false
    }
}

impl fmt::Display for SemVer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if let Some(pre) = &self.pre {
            write!(f, "-{}", pre)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cmp::Ordering;

    #[test]
    fn test_parse_basic() {
        let v = SemVer::parse("1.2.3").unwrap();
        assert_eq!((v.major, v.minor, v.patch), (1, 2, 3));
        assert_eq!(v.pre, None);
    }

    #[test]
    fn test_parse_with_v_prefix() {
        let v = SemVer::parse("v2.0.1").unwrap();
        assert_eq!(v.major, 2);
    }

    #[test]
    fn test_parse_pre_release() {
        let v = SemVer::parse("1.0.0-beta.1").unwrap();
        assert_eq!(v.pre, Some("beta.1".to_string()));
    }

    #[test]
    fn test_compare() {
        let a = SemVer::parse("1.0.0").unwrap();
        let b = SemVer::parse("1.0.1").unwrap();
        assert_eq!(a.compare(&b), Ordering::Less);
    }

    #[test]
    fn test_compare_pre_release() {
        let release = SemVer::parse("1.0.0").unwrap();
        let pre = SemVer::parse("1.0.0-alpha").unwrap();
        assert_eq!(pre.compare(&release), Ordering::Less);
    }

    #[test]
    fn test_satisfies_caret() {
        let v = SemVer::parse("1.3.0").unwrap();
        assert!(v.satisfies_range("^1.2.0"));
        assert!(!v.satisfies_range("^2.0.0"));
    }

    #[test]
    fn test_satisfies_tilde() {
        let v = SemVer::parse("1.2.5").unwrap();
        assert!(v.satisfies_range("~1.2.3"));
        assert!(!v.satisfies_range("~1.3.0"));
    }

    #[test]
    fn test_satisfies_gte() {
        let v = SemVer::parse("2.0.0").unwrap();
        assert!(v.satisfies_range(">=1.5.0"));
        assert!(!v.satisfies_range(">=3.0.0"));
    }

    #[test]
    fn test_display() {
        let v = SemVer::parse("1.2.3-rc.1").unwrap();
        assert_eq!(v.to_string(), "1.2.3-rc.1");
    }
}
