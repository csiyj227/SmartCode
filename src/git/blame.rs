use std::collections::HashMap;

/// A single line from `git blame` output.
#[derive(Debug, Clone)]
pub struct BlameLine {
    /// The commit hash that last modified this line.
    pub commit_hash: String,
    /// Author name.
    pub author: String,
    /// Date string (e.g. "2024-01-15").
    pub date: String,
    /// 1-based line number in the file.
    pub line_number: usize,
    /// The actual line content.
    pub content: String,
}

/// Aggregated blame result for a file.
#[derive(Debug, Clone)]
pub struct BlameResult {
    /// Path of the blamed file.
    pub file_path: String,
    /// All blame lines.
    pub lines: Vec<BlameLine>,
    /// Number of distinct authors.
    pub total_authors: usize,
}

/// Parse `git blame --porcelain` style output into a BlameResult.
///
/// Expected input format per line:
/// ```text
/// <hash> (<author> <date> <time> <tz> <lineno>) <content>
/// ```
///
/// This also handles the common short format:
/// ```text
/// ^abc1234 (Alice 2024-01-15 10:00:00 +0000 1) fn main() {
/// ```
pub fn parse_blame_output(file_path: &str, output: &str) -> BlameResult {
    let mut lines = Vec::new();
    let mut authors_set: HashMap<String, bool> = HashMap::new();

    for raw_line in output.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }

        // Try to parse: <hash> (<author> <date> ... <lineno>) <content>
        if let Some(parsed) = parse_blame_line(trimmed) {
            authors_set.insert(parsed.author.clone(), true);
            lines.push(parsed);
        }
    }

    BlameResult {
        file_path: file_path.to_string(),
        lines,
        total_authors: authors_set.len(),
    }
}

/// Parse a single blame line.
///
/// Format: `<hash> (<author> <date> <time> <tz> <lineno>) <content>`
fn parse_blame_line(line: &str) -> Option<BlameLine> {
    // Find the opening and closing parens
    let paren_open = line.find('(')?;
    let paren_close = line.find(')')?;
    if paren_close <= paren_open {
        return None;
    }

    let hash_part = line[..paren_open].trim();
    let commit_hash = hash_part.trim_start_matches('^').to_string();

    let inside = &line[paren_open + 1..paren_close];
    let content = if paren_close + 1 < line.len() {
        line[paren_close + 1..].trim_start().to_string()
    } else {
        String::new()
    };

    // Inside parens: "Author Name  2024-01-15 10:00:00 +0000  5"
    // We parse from the right: line_number is last token, then tz, time, date
    let tokens: Vec<&str> = inside.split_whitespace().collect();
    if tokens.len() < 4 {
        return None;
    }

    let line_number: usize = tokens.last()?.parse().ok()?;

    // Date is typically 3 tokens from end (before tz and lineno)
    // tokens: [Author, Name, ..., date, time, tz, lineno]
    let _tz_idx = tokens.len() - 2; // timezone
    let _time_idx = tokens.len() - 3; // time
    let date_idx = tokens.len() - 4; // date

    let date = if date_idx < tokens.len() {
        tokens[date_idx].to_string()
    } else {
        String::new()
    };

    // Author is everything before the date
    let author = if date_idx > 0 {
        tokens[..date_idx].join(" ")
    } else {
        String::new()
    };

    Some(BlameLine {
        commit_hash,
        author,
        date,
        line_number,
        content,
    })
}

/// Produce a summary mapping author name to number of lines they own.
pub fn blame_summary(result: &BlameResult) -> HashMap<String, usize> {
    let mut map: HashMap<String, usize> = HashMap::new();
    for line in &result.lines {
        *map.entry(line.author.clone()).or_insert(0) += 1;
    }
    map
}

/// Filter blame lines to only those changed within the last `days` days.
///
/// Compares the date field (YYYY-MM-DD format) against an approximate
/// threshold. Lines with unparseable dates are excluded.
pub fn recent_changes<'a>(result: &'a BlameResult, days: u64) -> Vec<&'a BlameLine> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let threshold_secs = now.saturating_sub(days * 86400);

    result
        .lines
        .iter()
        .filter(|line| {
            if let Some(ts) = parse_date_approx(&line.date) {
                ts >= threshold_secs
            } else {
                false
            }
        })
        .collect()
}

/// Very rough date parser for "YYYY-MM-DD" -> approximate unix timestamp.
fn parse_date_approx(date: &str) -> Option<u64> {
    let parts: Vec<&str> = date.split('-').collect();
    if parts.len() != 3 {
        return None;
    }
    let year: u64 = parts[0].parse().ok()?;
    let month: u64 = parts[1].parse().ok()?;
    let day: u64 = parts[2].parse().ok()?;

    // Approximate: seconds since epoch
    // Not perfectly accurate but sufficient for filtering
    let days_since_epoch = (year - 1970) * 365 + (month - 1) * 30 + day;
    Some(days_since_epoch * 86400)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_BLAME: &str = r#"abc1234 (Alice   2024-01-15 10:00:00 +0000 1) fn main() {
def5678 (Bob     2024-06-20 14:30:00 +0000 2)     println!("hello");
abc1234 (Alice   2024-01-15 10:00:00 +0000 3) }
ghi9012 (Charlie 2024-03-10 09:00:00 +0000 4) // comment
def5678 (Bob     2024-06-20 14:30:00 +0000 5) // another"#;

    #[test]
    fn test_parse_blame_output() {
        let result = parse_blame_output("src/main.rs", SAMPLE_BLAME);
        assert_eq!(result.file_path, "src/main.rs");
        assert_eq!(result.lines.len(), 5);
        assert_eq!(result.total_authors, 3);
    }

    #[test]
    fn test_blame_line_fields() {
        let result = parse_blame_output("f.rs", SAMPLE_BLAME);
        let first = &result.lines[0];
        assert_eq!(first.commit_hash, "abc1234");
        assert_eq!(first.author, "Alice");
        assert_eq!(first.date, "2024-01-15");
        assert_eq!(first.line_number, 1);
        assert_eq!(first.content, "fn main() {");
    }

    #[test]
    fn test_blame_summary() {
        let result = parse_blame_output("f.rs", SAMPLE_BLAME);
        let summary = blame_summary(&result);
        assert_eq!(summary.get("Alice"), Some(&2));
        assert_eq!(summary.get("Bob"), Some(&2));
        assert_eq!(summary.get("Charlie"), Some(&1));
    }

    #[test]
    fn test_parse_blame_empty() {
        let result = parse_blame_output("f.rs", "");
        assert!(result.lines.is_empty());
        assert_eq!(result.total_authors, 0);
    }

    #[test]
    fn test_parse_blame_caret_prefix() {
        let line = "^abc1234 (Alice 2024-01-15 10:00:00 +0000 1) initial";
        let result = parse_blame_output("f.rs", line);
        assert_eq!(result.lines.len(), 1);
        assert_eq!(result.lines[0].commit_hash, "abc1234");
    }

    #[test]
    fn test_parse_date_approx() {
        assert!(parse_date_approx("2024-01-15").is_some());
        assert!(parse_date_approx("not-a-date").is_none());
        assert!(parse_date_approx("2024-13").is_none());
    }
}
