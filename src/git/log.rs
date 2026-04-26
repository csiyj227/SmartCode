use std::collections::HashMap;

/// Detailed information about a single commit from `git log`.
///
/// Named `LogEntry` to avoid collision with `CommitInfo` in the commit module.
#[derive(Debug, Clone)]
pub struct LogEntry {
    /// Full commit hash.
    pub hash: String,
    /// Short commit hash (first 7 characters).
    pub short_hash: String,
    /// Author name.
    pub author: String,
    /// Author email.
    pub email: String,
    /// Date string (e.g. "2024-01-15").
    pub date: String,
    /// Commit message (subject line).
    pub message: String,
    /// Number of files changed (from --stat output).
    pub files_changed: usize,
    /// Number of insertions.
    pub insertions: usize,
    /// Number of deletions.
    pub deletions: usize,
}

/// Display format for log output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFormat {
    /// Single line: short_hash message
    OneLine,
    /// Short: hash, author, message
    Short,
    /// Full: all fields
    Full,
    /// Stat: hash, message, file stats
    Stat,
}

/// Parse the output of `git log` with a custom format.
///
/// Expected format (one record per block, separated by record separator):
/// ```text
/// <hash>
/// <author>
/// <email>
/// <date>
/// <message>
/// <files_changed> files changed, <insertions> insertions(+), <deletions> deletions(-)
/// ---END---
/// ```
pub fn parse_log_output(output: &str) -> Vec<LogEntry> {
    let mut entries = Vec::new();
    let mut lines = output.lines().peekable();

    while lines.peek().is_some() {
        let hash = match lines.next() {
            Some(h) if !h.is_empty() && h != "---END---" => h.trim().to_string(),
            _ => {
                // Skip empty or separator lines
                continue;
            }
        };

        let author = lines.next().unwrap_or("").trim().to_string();
        let email = lines.next().unwrap_or("").trim().to_string();
        let date = lines.next().unwrap_or("").trim().to_string();
        let message = lines.next().unwrap_or("").trim().to_string();

        // Read stat line and any remaining lines until ---END---
        let mut files_changed = 0;
        let mut insertions = 0;
        let mut deletions = 0;

        for line in lines.by_ref() {
            let trimmed = line.trim();
            if trimmed == "---END---" {
                break;
            }
            // Try to parse stat line: "3 files changed, 10 insertions(+), 2 deletions(-)"
            if trimmed.contains("file") && trimmed.contains("changed") {
                let (fc, ins, del) = parse_stat_line(trimmed);
                files_changed = fc;
                insertions = ins;
                deletions = del;
            }
        }

        let short_hash = if hash.len() >= 7 {
            hash[..7].to_string()
        } else {
            hash.clone()
        };

        entries.push(LogEntry {
            hash,
            short_hash,
            author,
            email,
            date,
            message,
            files_changed,
            insertions,
            deletions,
        });
    }

    entries
}

/// Parse a diffstat summary line.
fn parse_stat_line(line: &str) -> (usize, usize, usize) {
    let mut files = 0;
    let mut ins = 0;
    let mut del = 0;

    // "3 files changed, 10 insertions(+), 2 deletions(-)"
    for part in line.split(',') {
        let trimmed = part.trim();
        let tokens: Vec<&str> = trimmed.split_whitespace().collect();
        if tokens.len() >= 2 {
            let num: usize = tokens[0].parse().unwrap_or(0);
            if trimmed.contains("file") {
                files = num;
            } else if trimmed.contains("insertion") {
                ins = num;
            } else if trimmed.contains("deletion") {
                del = num;
            }
        }
    }

    (files, ins, del)
}

/// Format log entries according to the specified format.
pub fn format_log(commits: &[LogEntry], format: LogFormat) -> String {
    if commits.is_empty() {
        return String::new();
    }

    let mut output = String::new();
    for commit in commits {
        match format {
            LogFormat::OneLine => {
                output.push_str(&format!("{} {}\n", commit.short_hash, commit.message));
            }
            LogFormat::Short => {
                output.push_str(&format!(
                    "{} {} <{}>\n  {}\n\n",
                    commit.short_hash, commit.author, commit.email, commit.message
                ));
            }
            LogFormat::Full => {
                output.push_str(&format!(
                    "commit {}\nAuthor: {} <{}>\nDate:   {}\n\n    {}\n\n",
                    commit.hash, commit.author, commit.email, commit.date, commit.message
                ));
            }
            LogFormat::Stat => {
                output.push_str(&format!(
                    "{} {}\n  {} files changed, {} insertions(+), {} deletions(-)\n\n",
                    commit.short_hash,
                    commit.message,
                    commit.files_changed,
                    commit.insertions,
                    commit.deletions
                ));
            }
        }
    }
    output
}

/// Filter commits by author name (case-insensitive substring match).
pub fn filter_by_author<'a>(commits: &'a [LogEntry], author: &str) -> Vec<&'a LogEntry> {
    let lower = author.to_lowercase();
    commits
        .iter()
        .filter(|c| c.author.to_lowercase().contains(&lower))
        .collect()
}

/// Filter commits whose message contains the given path string.
///
/// This is a simple heuristic; for accurate file-level filtering
/// you would need `git log -- <path>`.
pub fn filter_by_path<'a>(commits: &'a [LogEntry], path: &str) -> Vec<&'a LogEntry> {
    commits
        .iter()
        .filter(|c| c.message.contains(path))
        .collect()
}

/// Group commits by date string and return a count per day.
pub fn commits_per_day(commits: &[LogEntry]) -> HashMap<String, usize> {
    let mut map: HashMap<String, usize> = HashMap::new();
    for commit in commits {
        if !commit.date.is_empty() {
            *map.entry(commit.date.clone()).or_insert(0) += 1;
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_entries() -> Vec<LogEntry> {
        vec![
            LogEntry {
                hash: "abc1234567890".into(),
                short_hash: "abc1234".into(),
                author: "Alice".into(),
                email: "alice@example.com".into(),
                date: "2024-01-15".into(),
                message: "feat: add user auth".into(),
                files_changed: 3,
                insertions: 100,
                deletions: 10,
            },
            LogEntry {
                hash: "def5678901234".into(),
                short_hash: "def5678".into(),
                author: "Bob".into(),
                email: "bob@example.com".into(),
                date: "2024-01-15".into(),
                message: "fix: resolve login bug".into(),
                files_changed: 1,
                insertions: 5,
                deletions: 3,
            },
            LogEntry {
                hash: "ghi9012345678".into(),
                short_hash: "ghi9012".into(),
                author: "Alice".into(),
                email: "alice@example.com".into(),
                date: "2024-01-16".into(),
                message: "refactor: clean up auth/login module".into(),
                files_changed: 2,
                insertions: 20,
                deletions: 30,
            },
        ]
    }

    #[test]
    fn test_parse_log_output() {
        let output = "abc1234567890\nAlice\nalice@ex.com\n2024-01-15\nfeat: add auth\n3 files changed, 100 insertions(+), 10 deletions(-)\n---END---\n";
        let entries = parse_log_output(output);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].author, "Alice");
        assert_eq!(entries[0].files_changed, 3);
        assert_eq!(entries[0].insertions, 100);
        assert_eq!(entries[0].deletions, 10);
    }

    #[test]
    fn test_parse_log_multiple() {
        let output = "aaa\nA\na@b\n2024-01-01\nmsg1\n---END---\nbbb\nB\nb@c\n2024-01-02\nmsg2\n---END---\n";
        let entries = parse_log_output(output);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].message, "msg1");
        assert_eq!(entries[1].message, "msg2");
    }

    #[test]
    fn test_format_oneline() {
        let entries = sample_entries();
        let formatted = format_log(&entries, LogFormat::OneLine);
        assert!(formatted.contains("abc1234 feat: add user auth"));
        assert!(formatted.contains("def5678 fix: resolve login bug"));
    }

    #[test]
    fn test_format_full() {
        let entries = sample_entries();
        let formatted = format_log(&entries, LogFormat::Full);
        assert!(formatted.contains("commit abc1234567890"));
        assert!(formatted.contains("Author: Alice <alice@example.com>"));
        assert!(formatted.contains("Date:   2024-01-15"));
    }

    #[test]
    fn test_filter_by_author() {
        let entries = sample_entries();
        let alice = filter_by_author(&entries, "alice");
        assert_eq!(alice.len(), 2);
        let bob = filter_by_author(&entries, "Bob");
        assert_eq!(bob.len(), 1);
        let nobody = filter_by_author(&entries, "charlie");
        assert!(nobody.is_empty());
    }

    #[test]
    fn test_filter_by_path() {
        let entries = sample_entries();
        let auth = filter_by_path(&entries, "auth");
        assert_eq!(auth.len(), 2); // "add user auth" and "clean up auth/login module"
    }

    #[test]
    fn test_commits_per_day() {
        let entries = sample_entries();
        let per_day = commits_per_day(&entries);
        assert_eq!(per_day.get("2024-01-15"), Some(&2));
        assert_eq!(per_day.get("2024-01-16"), Some(&1));
    }

    #[test]
    fn test_format_stat() {
        let entries = sample_entries();
        let formatted = format_log(&entries, LogFormat::Stat);
        assert!(formatted.contains("100 insertions(+)"));
        assert!(formatted.contains("10 deletions(-)"));
    }

    #[test]
    fn test_parse_empty_log() {
        let entries = parse_log_output("");
        assert!(entries.is_empty());
    }
}
