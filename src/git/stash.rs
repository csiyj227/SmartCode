/// A single entry from `git stash list`.
#[derive(Debug, Clone)]
pub struct StashEntry {
    /// Stash index (0 = most recent).
    pub index: usize,
    /// Stash message / description.
    pub message: String,
    /// Branch the stash was created on.
    pub branch: String,
    /// Date string when the stash was created.
    pub date: String,
}

/// Parse the output of `git stash list` into structured entries.
///
/// Expected format per line:
/// ```text
/// stash@{0}: On branch-name: stash message
/// stash@{1}: WIP on main: abc1234 commit message
/// ```
pub fn parse_stash_list(output: &str) -> Vec<StashEntry> {
    let mut entries = Vec::new();

    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        if let Some(entry) = parse_stash_line(trimmed) {
            entries.push(entry);
        }
    }

    entries
}

/// Parse a single stash list line.
fn parse_stash_line(line: &str) -> Option<StashEntry> {
    // Format: stash@{N}: <description>
    let stash_prefix = "stash@{";
    if !line.starts_with(stash_prefix) {
        return None;
    }

    let after_prefix = &line[stash_prefix.len()..];
    let close_brace = after_prefix.find('}')?;
    let index: usize = after_prefix[..close_brace].parse().ok()?;

    // After "}: "
    let rest = &after_prefix[close_brace + 1..];
    let rest = rest.strip_prefix(": ").unwrap_or(rest);

    // Try to extract branch: "On <branch>: <message>" or "WIP on <branch>: <hash> <message>"
    let (branch, message) = if let Some(stripped) = rest.strip_prefix("On ") {
        if let Some(colon_pos) = stripped.find(": ") {
            let branch = stripped[..colon_pos].to_string();
            let msg = stripped[colon_pos + 2..].to_string();
            (branch, msg)
        } else {
            (String::new(), stripped.to_string())
        }
    } else if let Some(stripped) = rest.strip_prefix("WIP on ") {
        if let Some(colon_pos) = stripped.find(": ") {
            let branch = stripped[..colon_pos].to_string();
            let msg = stripped[colon_pos + 2..].to_string();
            (branch, msg)
        } else {
            (String::new(), stripped.to_string())
        }
    } else {
        (String::new(), rest.to_string())
    };

    Some(StashEntry {
        index,
        message,
        branch,
        date: String::new(), // git stash list doesn't include dates by default
    })
}

/// Format stash entries into a human-readable string.
pub fn format_stash_list(entries: &[StashEntry]) -> String {
    if entries.is_empty() {
        return "No stashes found.".to_string();
    }

    let mut output = String::new();
    for entry in entries {
        let branch_info = if entry.branch.is_empty() {
            String::new()
        } else {
            format!(" ({})", entry.branch)
        };
        output.push_str(&format!(
            "stash@{{{}}}{}: {}\n",
            entry.index, branch_info, entry.message
        ));
    }
    output
}

/// Return the number of stash entries.
pub fn stash_count(entries: &[StashEntry]) -> usize {
    entries.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_STASH: &str = r#"stash@{0}: On main: work in progress
stash@{1}: WIP on feature/auth: abc1234 partial implementation
stash@{2}: On develop: save before rebase"#;

    #[test]
    fn test_parse_stash_list() {
        let entries = parse_stash_list(SAMPLE_STASH);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].index, 0);
        assert_eq!(entries[0].branch, "main");
        assert_eq!(entries[0].message, "work in progress");
    }

    #[test]
    fn test_parse_wip_entry() {
        let entries = parse_stash_list(SAMPLE_STASH);
        assert_eq!(entries[1].index, 1);
        assert_eq!(entries[1].branch, "feature/auth");
        assert!(entries[1].message.contains("abc1234"));
    }

    #[test]
    fn test_parse_empty_stash() {
        let entries = parse_stash_list("");
        assert!(entries.is_empty());
    }

    #[test]
    fn test_format_stash_list() {
        let entries = parse_stash_list(SAMPLE_STASH);
        let formatted = format_stash_list(&entries);
        assert!(formatted.contains("stash@{0}"));
        assert!(formatted.contains("(main)"));
        assert!(formatted.contains("work in progress"));
    }

    #[test]
    fn test_format_empty_stash() {
        let formatted = format_stash_list(&[]);
        assert_eq!(formatted, "No stashes found.");
    }

    #[test]
    fn test_stash_count() {
        let entries = parse_stash_list(SAMPLE_STASH);
        assert_eq!(stash_count(&entries), 3);
        assert_eq!(stash_count(&[]), 0);
    }
}
