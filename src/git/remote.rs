/// Type of remote hosting service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteType {
    GitHub,
    GitLab,
    Bitbucket,
    Other(String),
}

/// Information about a single git remote.
#[derive(Debug, Clone)]
pub struct RemoteInfo {
    /// Remote name (e.g., "origin").
    pub name: String,
    /// URL used for fetching.
    pub fetch_url: String,
    /// URL used for pushing.
    pub push_url: String,
    /// Detected hosting service type.
    pub remote_type: RemoteType,
}

/// Parse the output of `git remote -v` into structured RemoteInfo entries.
///
/// Expected format per line:
/// ```text
/// origin  https://github.com/user/repo.git (fetch)
/// origin  https://github.com/user/repo.git (push)
/// ```
pub fn parse_remote_output(output: &str) -> Vec<RemoteInfo> {
    let mut remotes: Vec<RemoteInfo> = Vec::new();

    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        if parts.len() < 3 {
            continue;
        }

        let name = parts[0].to_string();
        let url = parts[1].to_string();
        let direction = parts[2]; // "(fetch)" or "(push)"

        // Find or create the remote entry
        let existing = remotes.iter_mut().find(|r| r.name == name);

        match existing {
            Some(remote) => {
                if direction.contains("fetch") {
                    remote.fetch_url = url;
                } else if direction.contains("push") {
                    remote.push_url = url;
                }
            }
            None => {
                let remote_type = detect_remote_type(&url);
                let mut remote = RemoteInfo {
                    name,
                    fetch_url: String::new(),
                    push_url: String::new(),
                    remote_type,
                };
                if direction.contains("fetch") {
                    remote.fetch_url = url;
                } else if direction.contains("push") {
                    remote.push_url = url;
                }
                remotes.push(remote);
            }
        }
    }

    remotes
}

/// Detect the hosting service type from a remote URL.
pub fn detect_remote_type(url: &str) -> RemoteType {
    let lower = url.to_lowercase();
    if lower.contains("github.com") {
        RemoteType::GitHub
    } else if lower.contains("gitlab.com") || lower.contains("gitlab") {
        RemoteType::GitLab
    } else if lower.contains("bitbucket.org") || lower.contains("bitbucket") {
        RemoteType::Bitbucket
    } else {
        // Try to extract the hostname for the Other variant
        let host = extract_host(&lower).unwrap_or_else(|| "unknown".to_string());
        RemoteType::Other(host)
    }
}

/// Extract "owner/repo" from a git remote URL.
///
/// Supports formats:
/// - `https://github.com/owner/repo.git`
/// - `git@github.com:owner/repo.git`
/// - `ssh://git@github.com/owner/repo.git`
pub fn extract_owner_repo(url: &str) -> Option<(String, String)> {
    let cleaned = url.trim_end_matches(".git").trim_end_matches('/');

    // SSH format: git@host:owner/repo
    if let Some(colon_part) = cleaned.strip_prefix("git@") {
        if let Some(colon_pos) = colon_part.find(':') {
            let path = &colon_part[colon_pos + 1..];
            return split_owner_repo(path);
        }
    }

    // HTTPS or SSH URL format: scheme://host/owner/repo
    if cleaned.contains("://") {
        let after_scheme = cleaned.split("://").nth(1)?;
        // Skip the host part
        let slash_pos = after_scheme.find('/')?;
        let path = &after_scheme[slash_pos + 1..];
        return split_owner_repo(path);
    }

    None
}

/// Split "owner/repo" path into a tuple.
fn split_owner_repo(path: &str) -> Option<(String, String)> {
    let parts: Vec<&str> = path.splitn(3, '/').collect();
    if parts.len() >= 2 && !parts[0].is_empty() && !parts[1].is_empty() {
        Some((parts[0].to_string(), parts[1].to_string()))
    } else {
        None
    }
}

/// Extract hostname from a URL.
fn extract_host(url: &str) -> Option<String> {
    if url.contains("://") {
        let after = url.split("://").nth(1)?;
        let host = after.split('/').next()?;
        Some(host.to_string())
    } else if url.starts_with("git@") {
        let after = url.strip_prefix("git@")?;
        let host = after.split(':').next()?;
        Some(host.to_string())
    } else {
        None
    }
}

/// Format a list of remotes into a readable table.
pub fn format_remote_list(remotes: &[RemoteInfo]) -> String {
    if remotes.is_empty() {
        return "No remotes configured.".to_string();
    }

    let mut output = String::new();
    for remote in remotes {
        let type_label = match &remote.remote_type {
            RemoteType::GitHub => "GitHub",
            RemoteType::GitLab => "GitLab",
            RemoteType::Bitbucket => "Bitbucket",
            RemoteType::Other(host) => host.as_str(),
        };
        output.push_str(&format!(
            "{}  {}  [{}]\n",
            remote.name, remote.fetch_url, type_label
        ));
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_REMOTE: &str = r#"origin	https://github.com/user/repo.git (fetch)
origin	https://github.com/user/repo.git (push)
upstream	git@gitlab.com:org/project.git (fetch)
upstream	git@gitlab.com:org/project.git (push)"#;

    #[test]
    fn test_parse_remote_output() {
        let remotes = parse_remote_output(SAMPLE_REMOTE);
        assert_eq!(remotes.len(), 2);
        assert_eq!(remotes[0].name, "origin");
        assert_eq!(remotes[0].fetch_url, "https://github.com/user/repo.git");
        assert_eq!(remotes[0].push_url, "https://github.com/user/repo.git");
    }

    #[test]
    fn test_detect_remote_type_github() {
        assert_eq!(
            detect_remote_type("https://github.com/user/repo.git"),
            RemoteType::GitHub
        );
    }

    #[test]
    fn test_detect_remote_type_gitlab() {
        assert_eq!(
            detect_remote_type("git@gitlab.com:user/repo.git"),
            RemoteType::GitLab
        );
    }

    #[test]
    fn test_detect_remote_type_bitbucket() {
        assert_eq!(
            detect_remote_type("https://bitbucket.org/user/repo.git"),
            RemoteType::Bitbucket
        );
    }

    #[test]
    fn test_detect_remote_type_other() {
        let rt = detect_remote_type("https://git.example.com/user/repo.git");
        assert!(matches!(rt, RemoteType::Other(_)));
    }

    #[test]
    fn test_extract_owner_repo_https() {
        let result = extract_owner_repo("https://github.com/myorg/myrepo.git");
        assert_eq!(result, Some(("myorg".into(), "myrepo".into())));
    }

    #[test]
    fn test_extract_owner_repo_ssh() {
        let result = extract_owner_repo("git@github.com:myorg/myrepo.git");
        assert_eq!(result, Some(("myorg".into(), "myrepo".into())));
    }

    #[test]
    fn test_extract_owner_repo_no_extension() {
        let result = extract_owner_repo("https://github.com/user/repo");
        assert_eq!(result, Some(("user".into(), "repo".into())));
    }

    #[test]
    fn test_extract_owner_repo_invalid() {
        assert!(extract_owner_repo("not-a-url").is_none());
    }

    #[test]
    fn test_format_remote_list() {
        let remotes = parse_remote_output(SAMPLE_REMOTE);
        let formatted = format_remote_list(&remotes);
        assert!(formatted.contains("origin"));
        assert!(formatted.contains("[GitHub]"));
    }

    #[test]
    fn test_format_empty_remote_list() {
        let formatted = format_remote_list(&[]);
        assert_eq!(formatted, "No remotes configured.");
    }

    #[test]
    fn test_parse_empty_remote() {
        let remotes = parse_remote_output("");
        assert!(remotes.is_empty());
    }
}
