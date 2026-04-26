/// Unified Diff 解析器
///
/// 解析 `git diff` 输出为结构化数据，
/// 支持统计、文件列表提取、和 TUI 渲染用数据。

/// Diff 解析器
pub struct DiffParser;

/// 解析后的 diff 文件
#[derive(Debug, Clone)]
pub struct DiffFile {
    /// 旧文件路径
    pub old_path: String,
    /// 新文件路径
    pub new_path: String,
    /// 文件是否新增
    pub is_new: bool,
    /// 文件是否删除
    pub is_deleted: bool,
    /// 文件是否重命名
    pub is_renamed: bool,
    /// 文件是否二进制
    pub is_binary: bool,
    /// Hunk 列表
    pub hunks: Vec<DiffHunk>,
    /// 新增行数
    pub additions: usize,
    /// 删除行数
    pub deletions: usize,
}

/// Diff Hunk (修改块)
#[derive(Debug, Clone)]
pub struct DiffHunk {
    /// 旧文件起始行
    pub old_start: usize,
    /// 旧文件行数
    pub old_count: usize,
    /// 新文件起始行
    pub new_start: usize,
    /// 新文件行数
    pub new_count: usize,
    /// Hunk 标题（函数名等）
    pub header: String,
    /// Hunk 中的行
    pub lines: Vec<DiffLine>,
}

/// Diff 行
#[derive(Debug, Clone)]
pub struct DiffLine {
    /// 行类型
    pub kind: DiffLineKind,
    /// 行内容
    pub content: String,
    /// 旧文件行号
    pub old_lineno: Option<usize>,
    /// 新文件行号
    pub new_lineno: Option<usize>,
}

/// Diff 行类型
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffLineKind {
    Context,
    Added,
    Removed,
    Header,
}

impl DiffParser {
    /// 解析 unified diff 文本
    pub fn parse(diff_text: &str) -> Vec<DiffFile> {
        let mut files = Vec::new();
        let mut current_file: Option<DiffFile> = None;
        let mut current_hunk: Option<DiffHunk> = None;
        let mut old_lineno: usize = 0;
        let mut new_lineno: usize = 0;

        for line in diff_text.lines() {
            // diff --git 文件头
            if line.starts_with("diff --git ") {
                // 提交上一个 hunk 和文件
                if let Some(hunk) = current_hunk.take() {
                    if let Some(ref mut file) = current_file {
                        file.hunks.push(hunk);
                    }
                }
                if let Some(file) = current_file.take() {
                    files.push(file);
                }

                let (old_path, new_path) = Self::parse_diff_header(line);
                current_file = Some(DiffFile {
                    old_path,
                    new_path,
                    is_new: false,
                    is_deleted: false,
                    is_renamed: false,
                    is_binary: false,
                    hunks: Vec::new(),
                    additions: 0,
                    deletions: 0,
                });
                continue;
            }

            // 新文件标志
            if line.starts_with("new file mode") {
                if let Some(ref mut file) = current_file {
                    file.is_new = true;
                }
                continue;
            }

            // 删除文件标志
            if line.starts_with("deleted file mode") {
                if let Some(ref mut file) = current_file {
                    file.is_deleted = true;
                }
                continue;
            }

            // 重命名标志
            if line.starts_with("rename from ") || line.starts_with("rename to ") {
                if let Some(ref mut file) = current_file {
                    file.is_renamed = true;
                }
                continue;
            }

            // 二进制文件
            if line.starts_with("Binary files ") {
                if let Some(ref mut file) = current_file {
                    file.is_binary = true;
                }
                continue;
            }

            // --- / +++ 文件路径行（跳过）
            if line.starts_with("--- ") || line.starts_with("+++ ") {
                continue;
            }

            // index 行（跳过）
            if line.starts_with("index ") {
                continue;
            }

            // @@ hunk 头
            if line.starts_with("@@ ") {
                // 提交上一个 hunk
                if let Some(hunk) = current_hunk.take() {
                    if let Some(ref mut file) = current_file {
                        file.hunks.push(hunk);
                    }
                }

                let (os, oc, ns, nc, header) = Self::parse_hunk_header(line);
                old_lineno = os;
                new_lineno = ns;
                current_hunk = Some(DiffHunk {
                    old_start: os,
                    old_count: oc,
                    new_start: ns,
                    new_count: nc,
                    header,
                    lines: Vec::new(),
                });
                continue;
            }

            // Hunk 内容行
            if let Some(ref mut hunk) = current_hunk {
                if line.starts_with('+') {
                    hunk.lines.push(DiffLine {
                        kind: DiffLineKind::Added,
                        content: line[1..].to_string(),
                        old_lineno: None,
                        new_lineno: Some(new_lineno),
                    });
                    new_lineno += 1;
                    if let Some(ref mut file) = current_file {
                        file.additions += 1;
                    }
                } else if line.starts_with('-') {
                    hunk.lines.push(DiffLine {
                        kind: DiffLineKind::Removed,
                        content: line[1..].to_string(),
                        old_lineno: Some(old_lineno),
                        new_lineno: None,
                    });
                    old_lineno += 1;
                    if let Some(ref mut file) = current_file {
                        file.deletions += 1;
                    }
                } else if line.starts_with(' ') {
                    hunk.lines.push(DiffLine {
                        kind: DiffLineKind::Context,
                        content: line[1..].to_string(),
                        old_lineno: Some(old_lineno),
                        new_lineno: Some(new_lineno),
                    });
                    old_lineno += 1;
                    new_lineno += 1;
                } else if line == "\\ No newline at end of file" {
                    // 忽略 no newline 标记
                }
            }
        }

        // 提交最后一个 hunk 和文件
        if let Some(hunk) = current_hunk {
            if let Some(ref mut file) = current_file {
                file.hunks.push(hunk);
            }
        }
        if let Some(file) = current_file {
            files.push(file);
        }

        files
    }

    /// 解析 diff --git 行
    fn parse_diff_header(line: &str) -> (String, String) {
        // diff --git a/path/to/file b/path/to/file
        let rest = line.strip_prefix("diff --git ").unwrap_or(line);
        let parts: Vec<&str> = rest.splitn(2, " b/").collect();
        if parts.len() == 2 {
            let old = parts[0].strip_prefix("a/").unwrap_or(parts[0]);
            let new = parts[1];
            (old.to_string(), new.to_string())
        } else {
            (rest.to_string(), rest.to_string())
        }
    }

    /// 解析 @@ -old_start,old_count +new_start,new_count @@ header
    fn parse_hunk_header(line: &str) -> (usize, usize, usize, usize, String) {
        let line = line.strip_prefix("@@ ").unwrap_or(line);

        let mut header = String::new();
        let range_end = line.find(" @@").unwrap_or(line.len());
        let range_str = &line[..range_end];

        // 提取 @@ 后面的函数名
        if range_end + 3 < line.len() {
            header = line[range_end + 3..].trim().to_string();
        }

        let parts: Vec<&str> = range_str.split(' ').collect();
        let (old_start, old_count) = Self::parse_range(parts.first().unwrap_or(&""));
        let (new_start, new_count) = Self::parse_range(parts.get(1).unwrap_or(&""));

        (old_start, old_count, new_start, new_count, header)
    }

    /// 解析 -start,count 或 +start,count
    fn parse_range(range: &str) -> (usize, usize) {
        let range = range.trim_start_matches(['-', '+']);
        let parts: Vec<&str> = range.split(',').collect();
        let start = parts.first().and_then(|s| s.parse().ok()).unwrap_or(1);
        let count = parts.get(1).and_then(|s| s.parse().ok()).unwrap_or(1);
        (start, count)
    }

    /// 生成 diff 统计摘要
    pub fn stats_summary(files: &[DiffFile]) -> DiffStats {
        let mut stats = DiffStats::default();
        stats.files_changed = files.len();
        for file in files {
            stats.additions += file.additions;
            stats.deletions += file.deletions;
            if file.is_new {
                stats.files_added += 1;
            }
            if file.is_deleted {
                stats.files_deleted += 1;
            }
        }
        stats
    }

    /// 提取变更的文件路径列表
    pub fn changed_files(files: &[DiffFile]) -> Vec<String> {
        files.iter().map(|f| f.new_path.clone()).collect()
    }
}

/// Diff 统计
#[derive(Debug, Default, Clone)]
pub struct DiffStats {
    pub files_changed: usize,
    pub files_added: usize,
    pub files_deleted: usize,
    pub additions: usize,
    pub deletions: usize,
}

impl std::fmt::Display for DiffStats {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} files changed, {} insertions(+), {} deletions(-)",
            self.files_changed, self.additions, self.deletions,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_DIFF: &str = r#"diff --git a/src/main.rs b/src/main.rs
index abc1234..def5678 100644
--- a/src/main.rs
+++ b/src/main.rs
@@ -1,5 +1,6 @@ fn main() {
     println!("hello");
+    println!("world");
     let x = 42;
-    let y = 0;
+    let y = 1;
     do_stuff();
"#;

    #[test]
    fn test_parse_basic_diff() {
        let files = DiffParser::parse(SAMPLE_DIFF);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].new_path, "src/main.rs");
        assert_eq!(files[0].additions, 2);
        assert_eq!(files[0].deletions, 1);
        assert_eq!(files[0].hunks.len(), 1);
    }

    #[test]
    fn test_parse_hunk_header() {
        let (os, oc, ns, nc, header) = DiffParser::parse_hunk_header("@@ -1,5 +1,6 @@ fn main() {");
        assert_eq!(os, 1);
        assert_eq!(oc, 5);
        assert_eq!(ns, 1);
        assert_eq!(nc, 6);
        assert_eq!(header, "fn main() {");
    }

    #[test]
    fn test_parse_range() {
        assert_eq!(DiffParser::parse_range("-1,5"), (1, 5));
        assert_eq!(DiffParser::parse_range("+10,3"), (10, 3));
        assert_eq!(DiffParser::parse_range("-42"), (42, 1));
    }

    #[test]
    fn test_new_file_diff() {
        let diff = r#"diff --git a/new.txt b/new.txt
new file mode 100644
index 0000000..abc1234
--- /dev/null
+++ b/new.txt
@@ -0,0 +1,3 @@
+line 1
+line 2
+line 3
"#;
        let files = DiffParser::parse(diff);
        assert_eq!(files.len(), 1);
        assert!(files[0].is_new);
        assert_eq!(files[0].additions, 3);
    }

    #[test]
    fn test_deleted_file_diff() {
        let diff = r#"diff --git a/old.txt b/old.txt
deleted file mode 100644
index abc1234..0000000
--- a/old.txt
+++ /dev/null
@@ -1,2 +0,0 @@
-line 1
-line 2
"#;
        let files = DiffParser::parse(diff);
        assert_eq!(files.len(), 1);
        assert!(files[0].is_deleted);
        assert_eq!(files[0].deletions, 2);
    }

    #[test]
    fn test_multi_file_diff() {
        let diff = r#"diff --git a/a.rs b/a.rs
index 1111..2222 100644
--- a/a.rs
+++ b/a.rs
@@ -1,3 +1,3 @@
-old
+new
 same
diff --git a/b.rs b/b.rs
index 3333..4444 100644
--- a/b.rs
+++ b/b.rs
@@ -1,2 +1,3 @@
 existing
+added
"#;
        let files = DiffParser::parse(diff);
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].new_path, "a.rs");
        assert_eq!(files[1].new_path, "b.rs");
    }

    #[test]
    fn test_stats_summary() {
        let files = DiffParser::parse(SAMPLE_DIFF);
        let stats = DiffParser::stats_summary(&files);
        assert_eq!(stats.files_changed, 1);
        assert_eq!(stats.additions, 2);
        assert_eq!(stats.deletions, 1);
    }

    #[test]
    fn test_changed_files() {
        let files = DiffParser::parse(SAMPLE_DIFF);
        let paths = DiffParser::changed_files(&files);
        assert_eq!(paths, vec!["src/main.rs"]);
    }

    #[test]
    fn test_diff_line_kinds() {
        let files = DiffParser::parse(SAMPLE_DIFF);
        let hunk = &files[0].hunks[0];
        let kinds: Vec<_> = hunk.lines.iter().map(|l| l.kind).collect();
        assert!(kinds.contains(&DiffLineKind::Added));
        assert!(kinds.contains(&DiffLineKind::Removed));
        assert!(kinds.contains(&DiffLineKind::Context));
    }

    #[test]
    fn test_empty_diff() {
        let files = DiffParser::parse("");
        assert!(files.is_empty());
    }

    #[test]
    fn test_binary_file() {
        let diff = "diff --git a/image.png b/image.png\nBinary files a/image.png and b/image.png differ\n";
        let files = DiffParser::parse(diff);
        assert_eq!(files.len(), 1);
        assert!(files[0].is_binary);
    }

    #[test]
    fn test_stats_display() {
        let stats = DiffStats {
            files_changed: 3,
            files_added: 1,
            files_deleted: 0,
            additions: 50,
            deletions: 10,
        };
        let s = format!("{}", stats);
        assert!(s.contains("3 files"));
        assert!(s.contains("50 insertions"));
        assert!(s.contains("10 deletions"));
    }
}
