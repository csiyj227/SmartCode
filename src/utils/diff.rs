//! Diff utilities: line-by-line diff, unified format, fuzzy matching.

use std::fmt;

/// A single line in a diff.
#[derive(Debug, Clone, PartialEq)]
pub enum DiffLine {
    Same(String),
    Added(String),
    Removed(String),
}

/// Result of a diff computation.
#[derive(Debug, Clone)]
pub struct DiffResult {
    pub lines: Vec<DiffLine>,
    pub additions: usize,
    pub deletions: usize,
}

impl fmt::Display for DiffResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for line in &self.lines {
            match line {
                DiffLine::Same(s) => writeln!(f, " {}", s)?,
                DiffLine::Added(s) => writeln!(f, "+{}", s)?,
                DiffLine::Removed(s) => writeln!(f, "-{}", s)?,
            }
        }
        Ok(())
    }
}

/// Compute a line-by-line diff using a simple LCS algorithm.
pub fn compute_diff(old: &str, new: &str) -> DiffResult {
    let old_lines: Vec<&str> = old.lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();
    let m = old_lines.len();
    let n = new_lines.len();

    // Build LCS table
    let mut dp = vec![vec![0u32; n + 1]; m + 1];
    for i in 1..=m {
        for j in 1..=n {
            if old_lines[i - 1] == new_lines[j - 1] {
                dp[i][j] = dp[i - 1][j - 1] + 1;
            } else {
                dp[i][j] = dp[i - 1][j].max(dp[i][j - 1]);
            }
        }
    }

    // Backtrack to produce diff
    let mut lines = Vec::new();
    let mut i = m;
    let mut j = n;

    while i > 0 || j > 0 {
        if i > 0 && j > 0 && old_lines[i - 1] == new_lines[j - 1] {
            lines.push(DiffLine::Same(old_lines[i - 1].to_string()));
            i -= 1;
            j -= 1;
        } else if j > 0 && (i == 0 || dp[i][j - 1] >= dp[i - 1][j]) {
            lines.push(DiffLine::Added(new_lines[j - 1].to_string()));
            j -= 1;
        } else {
            lines.push(DiffLine::Removed(old_lines[i - 1].to_string()));
            i -= 1;
        }
    }

    lines.reverse();

    let additions = lines.iter().filter(|l| matches!(l, DiffLine::Added(_))).count();
    let deletions = lines.iter().filter(|l| matches!(l, DiffLine::Removed(_))).count();

    DiffResult {
        lines,
        additions,
        deletions,
    }
}

/// Format a DiffResult as a unified diff.
pub fn format_unified_diff(result: &DiffResult, old_name: &str, new_name: &str) -> String {
    let mut output = String::new();
    output.push_str(&format!("--- {}\n", old_name));
    output.push_str(&format!("+++ {}\n", new_name));

    // Simple approach: emit one big hunk
    let mut old_count = 0;
    let mut new_count = 0;
    for line in &result.lines {
        match line {
            DiffLine::Same(_) => {
                old_count += 1;
                new_count += 1;
            }
            DiffLine::Added(_) => new_count += 1,
            DiffLine::Removed(_) => old_count += 1,
        }
    }

    if result.additions == 0 && result.deletions == 0 {
        return output;
    }

    output.push_str(&format!("@@ -1,{} +1,{} @@\n", old_count, new_count));
    for line in &result.lines {
        match line {
            DiffLine::Same(s) => output.push_str(&format!(" {}\n", s)),
            DiffLine::Added(s) => output.push_str(&format!("+{}\n", s)),
            DiffLine::Removed(s) => output.push_str(&format!("-{}\n", s)),
        }
    }

    output
}

/// Find and replace text within content. Returns error if `old_text` is not found.
pub fn apply_edit(original: &str, old_text: &str, new_text: &str) -> anyhow::Result<String> {
    if old_text.is_empty() {
        anyhow::bail!("old_text cannot be empty");
    }
    if let Some(pos) = original.find(old_text) {
        // Ensure unique match
        if original[pos + old_text.len()..].contains(old_text) {
            anyhow::bail!("old_text appears multiple times in the content; provide more context to make it unique");
        }
        Ok(format!(
            "{}{}{}",
            &original[..pos],
            new_text,
            &original[pos + old_text.len()..]
        ))
    } else {
        anyhow::bail!("old_text not found in content");
    }
}

/// Fuzzy line matching: find a range of lines in `content` that best match `search`.
/// `tolerance` is the max number of lines that can differ.
/// Returns (start_line, end_line) as 0-indexed line numbers.
pub fn fuzzy_find_lines(content: &str, search: &str, tolerance: usize) -> Option<(usize, usize)> {
    let content_lines: Vec<&str> = content.lines().collect();
    let search_lines: Vec<&str> = search.lines().collect();

    if search_lines.is_empty() || content_lines.is_empty() {
        return None;
    }

    let search_len = search_lines.len();
    if search_len > content_lines.len() {
        return None;
    }

    let mut best_score = usize::MAX;
    let mut best_start = 0;

    for start in 0..=content_lines.len() - search_len {
        let mut mismatches = 0;
        for (i, search_line) in search_lines.iter().enumerate() {
            if content_lines[start + i].trim() != search_line.trim() {
                mismatches += 1;
                if mismatches > tolerance {
                    break;
                }
            }
        }
        if mismatches <= tolerance && mismatches < best_score {
            best_score = mismatches;
            best_start = start;
            if mismatches == 0 {
                break;
            }
        }
    }

    if best_score <= tolerance {
        Some((best_start, best_start + search_len))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compute_diff_identical() {
        let result = compute_diff("a\nb\nc", "a\nb\nc");
        assert_eq!(result.additions, 0);
        assert_eq!(result.deletions, 0);
    }

    #[test]
    fn test_compute_diff_additions() {
        let result = compute_diff("a\nc", "a\nb\nc");
        assert_eq!(result.additions, 1);
        assert_eq!(result.deletions, 0);
    }

    #[test]
    fn test_compute_diff_deletions() {
        let result = compute_diff("a\nb\nc", "a\nc");
        assert_eq!(result.deletions, 1);
        assert_eq!(result.additions, 0);
    }

    #[test]
    fn test_format_unified_diff() {
        let result = compute_diff("a\nb\nc", "a\nB\nc");
        let unified = format_unified_diff(&result, "old.txt", "new.txt");
        assert!(unified.contains("--- old.txt"));
        assert!(unified.contains("+++ new.txt"));
        assert!(unified.contains("-b"));
        assert!(unified.contains("+B"));
    }

    #[test]
    fn test_apply_edit() {
        let result = apply_edit("hello world", "world", "rust").unwrap();
        assert_eq!(result, "hello rust");
    }

    #[test]
    fn test_apply_edit_not_found() {
        assert!(apply_edit("hello world", "xyz", "abc").is_err());
    }

    #[test]
    fn test_apply_edit_duplicate() {
        assert!(apply_edit("aa bb aa", "aa", "cc").is_err());
    }

    #[test]
    fn test_fuzzy_find_lines_exact() {
        let content = "a\nb\nc\nd\ne";
        let search = "b\nc\nd";
        let (start, end) = fuzzy_find_lines(content, search, 0).unwrap();
        assert_eq!(start, 1);
        assert_eq!(end, 4);
    }

    #[test]
    fn test_fuzzy_find_lines_with_tolerance() {
        let content = "a\nb\nc\nd\ne";
        let search = "b\nX\nd";
        let result = fuzzy_find_lines(content, search, 1);
        assert!(result.is_some());
    }

    #[test]
    fn test_fuzzy_find_lines_no_match() {
        let content = "a\nb\nc";
        let search = "x\ny\nz";
        assert!(fuzzy_find_lines(content, search, 0).is_none());
    }
}
