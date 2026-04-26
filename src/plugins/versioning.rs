//! Semantic versioning
//!
//! Provides SemVer parsing, comparison, and constraint matching with support
//! for exact, caret, tilde, range, and wildcard constraints.

use std::cmp::Ordering;
use anyhow::Result;

/// A parsed semantic version.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre_release: Option<String>,
}

impl SemVer {
    /// Parse a version string like "1.2.3", "v1.2.3", or "1.2.3-beta.1".
    pub fn parse(version: &str) -> Result<Self> {
        let s = version.trim().trim_start_matches('v').trim_start_matches('V');
        if s.is_empty() {
            anyhow::bail!("Empty version string");
        }

        let (version_part, pre_release) = if let Some(idx) = s.find('-') {
            (&s[..idx], Some(s[idx + 1..].to_string()))
        } else {
            (s, None)
        };

        let parts: Vec<&str> = version_part.split('.').collect();
        if parts.len() < 2 || parts.len() > 3 {
            anyhow::bail!("Invalid version format: '{}' (expected X.Y or X.Y.Z)", version);
        }

        let major = parts[0]
            .parse::<u64>()
            .map_err(|_| anyhow::anyhow!("Invalid major version: '{}'", parts[0]))?;
        let minor = parts[1]
            .parse::<u64>()
            .map_err(|_| anyhow::anyhow!("Invalid minor version: '{}'", parts[1]))?;
        let patch = if parts.len() == 3 {
            parts[2]
                .parse::<u64>()
                .map_err(|_| anyhow::anyhow!("Invalid patch version: '{}'", parts[2]))?
        } else {
            0
        };

        Ok(Self {
            major,
            minor,
            patch,
            pre_release,
        })
    }

    /// Check if this version satisfies a constraint.
    pub fn satisfies(&self, constraint: &VersionConstraint) -> bool {
        match constraint {
            VersionConstraint::Any => true,
            VersionConstraint::Exact(target) => {
                self.major == target.major
                    && self.minor == target.minor
                    && self.patch == target.patch
            }
            VersionConstraint::Caret(target) => {
                if self.major != target.major {
                    return false;
                }
                self.cmp_tuple() >= target.cmp_tuple()
            }
            VersionConstraint::Tilde(target) => {
                self.major == target.major
                    && self.minor == target.minor
                    && self.patch >= target.patch
            }
            VersionConstraint::Range { min, max } => {
                self.cmp_tuple() >= min.cmp_tuple() && self.cmp_tuple() < max.cmp_tuple()
            }
        }
    }

    fn cmp_tuple(&self) -> (u64, u64, u64) {
        (self.major, self.minor, self.patch)
    }

    /// Whether this is a pre-release version.
    pub fn is_prerelease(&self) -> bool {
        self.pre_release.is_some()
    }
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        self.cmp_tuple().cmp(&other.cmp_tuple())
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl std::fmt::Display for SemVer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if let Some(ref pre) = self.pre_release {
            write!(f, "-{}", pre)?;
        }
        Ok(())
    }
}

/// A version constraint for dependency resolution.
#[derive(Debug, Clone)]
pub enum VersionConstraint {
    /// Exact match: `=1.0.0` or `1.0.0`
    Exact(SemVer),
    /// Caret: `^1.0.0` means `>=1.0.0 <2.0.0`
    Caret(SemVer),
    /// Tilde: `~1.0.0` means `>=1.0.0 <1.1.0`
    Tilde(SemVer),
    /// Range: `>=1.0.0 <3.0.0`
    Range { min: SemVer, max: SemVer },
    /// Any version: `*`
    Any,
}

impl VersionConstraint {
    /// Parse a version constraint spec string.
    ///
    /// Supported formats:
    /// - `"*"` -- any version
    /// - `"1.0.0"` or `"=1.0.0"` -- exact match
    /// - `"^1.0.0"` -- caret (compatible)
    /// - `"~1.0.0"` -- tilde (approximately)
    /// - `">=1.0.0 <3.0.0"` -- range
    pub fn parse(spec: &str) -> Result<Self> {
        let spec = spec.trim();

        if spec == "*" {
            return Ok(VersionConstraint::Any);
        }

        // Range: ">=X.Y.Z <A.B.C"
        if spec.contains(' ') {
            let parts: Vec<&str> = spec.split_whitespace().collect();
            if parts.len() == 2 {
                let min_str = parts[0]
                    .strip_prefix(">=")
                    .ok_or_else(|| anyhow::anyhow!("Range min must start with >="))?;
                let max_str = parts[1]
                    .strip_prefix('<')
                    .ok_or_else(|| anyhow::anyhow!("Range max must start with <"))?;
                let min = SemVer::parse(min_str)?;
                let max = SemVer::parse(max_str)?;
                return Ok(VersionConstraint::Range { min, max });
            }
            anyhow::bail!("Invalid range constraint: '{}'", spec);
        }

        if let Some(rest) = spec.strip_prefix('^') {
            let ver = SemVer::parse(rest)?;
            return Ok(VersionConstraint::Caret(ver));
        }

        if let Some(rest) = spec.strip_prefix('~') {
            let ver = SemVer::parse(rest)?;
            return Ok(VersionConstraint::Tilde(ver));
        }

        if let Some(rest) = spec.strip_prefix('=') {
            let ver = SemVer::parse(rest)?;
            return Ok(VersionConstraint::Exact(ver));
        }

        // Default to exact match
        let ver = SemVer::parse(spec)?;
        Ok(VersionConstraint::Exact(ver))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_semver_parse_basic() {
        let v = SemVer::parse("1.2.3").unwrap();
        assert_eq!(v.major, 1);
        assert_eq!(v.minor, 2);
        assert_eq!(v.patch, 3);
        assert!(v.pre_release.is_none());
    }

    #[test]
    fn test_semver_parse_prerelease() {
        let v = SemVer::parse("2.0.0-beta.1").unwrap();
        assert_eq!(v.pre_release, Some("beta.1".to_string()));
        assert!(v.is_prerelease());
    }

    #[test]
    fn test_semver_parse_two_parts() {
        let v = SemVer::parse("3.5").unwrap();
        assert_eq!(v.major, 3);
        assert_eq!(v.minor, 5);
        assert_eq!(v.patch, 0);
    }

    #[test]
    fn test_semver_parse_v_prefix() {
        let v = SemVer::parse("v1.0.0").unwrap();
        assert_eq!(v.major, 1);
    }

    #[test]
    fn test_semver_parse_invalid() {
        assert!(SemVer::parse("").is_err());
        assert!(SemVer::parse("abc").is_err());
        assert!(SemVer::parse("1").is_err());
    }

    #[test]
    fn test_semver_ordering() {
        let v1 = SemVer::parse("1.0.0").unwrap();
        let v2 = SemVer::parse("1.0.1").unwrap();
        let v3 = SemVer::parse("2.0.0").unwrap();
        assert!(v1 < v2);
        assert!(v2 < v3);
        assert_eq!(v1, SemVer::parse("1.0.0").unwrap());
    }

    #[test]
    fn test_semver_display() {
        assert_eq!(format!("{}", SemVer::parse("1.2.3").unwrap()), "1.2.3");
        assert_eq!(
            format!("{}", SemVer::parse("1.0.0-alpha").unwrap()),
            "1.0.0-alpha"
        );
    }

    #[test]
    fn test_constraint_any() {
        let c = VersionConstraint::parse("*").unwrap();
        assert!(SemVer::parse("99.0.0").unwrap().satisfies(&c));
    }

    #[test]
    fn test_constraint_exact() {
        let c = VersionConstraint::parse("1.2.3").unwrap();
        assert!(SemVer::parse("1.2.3").unwrap().satisfies(&c));
        assert!(!SemVer::parse("1.2.4").unwrap().satisfies(&c));
    }

    #[test]
    fn test_constraint_exact_with_eq() {
        let c = VersionConstraint::parse("=1.2.3").unwrap();
        assert!(SemVer::parse("1.2.3").unwrap().satisfies(&c));
        assert!(!SemVer::parse("1.2.4").unwrap().satisfies(&c));
    }

    #[test]
    fn test_constraint_caret() {
        let c = VersionConstraint::parse("^1.2.0").unwrap();
        assert!(SemVer::parse("1.2.0").unwrap().satisfies(&c));
        assert!(SemVer::parse("1.5.0").unwrap().satisfies(&c));
        assert!(!SemVer::parse("2.0.0").unwrap().satisfies(&c));
        assert!(!SemVer::parse("1.1.0").unwrap().satisfies(&c));
    }

    #[test]
    fn test_constraint_tilde() {
        let c = VersionConstraint::parse("~1.2.3").unwrap();
        assert!(SemVer::parse("1.2.5").unwrap().satisfies(&c));
        assert!(SemVer::parse("1.2.3").unwrap().satisfies(&c));
        assert!(!SemVer::parse("1.3.0").unwrap().satisfies(&c));
        assert!(!SemVer::parse("1.2.2").unwrap().satisfies(&c));
    }

    #[test]
    fn test_constraint_range() {
        let c = VersionConstraint::parse(">=1.0.0 <3.0.0").unwrap();
        assert!(SemVer::parse("1.0.0").unwrap().satisfies(&c));
        assert!(SemVer::parse("2.5.0").unwrap().satisfies(&c));
        assert!(!SemVer::parse("3.0.0").unwrap().satisfies(&c));
        assert!(!SemVer::parse("0.9.0").unwrap().satisfies(&c));
    }

    #[test]
    fn test_constraint_parse_invalid() {
        assert!(VersionConstraint::parse("").is_err());
    }
}
