//! Diff-in-IDE 功能
//!
//! 将文件变更 diff 发送到 IDE 显示在 diff 视图中。
//!
//! 对标 CC: `utils/ide.ts` (diffInIDE)

use super::connection::IdeConnection;
use super::protocol::SmartCodeToIdeMessage;

/// Diff 发送选项
#[derive(Debug, Clone)]
pub struct DiffOptions {
    /// 是否在 IDE 中打开 diff 视图
    pub show_diff_view: bool,
    /// 是否自动应用（不需要用户确认）
    pub auto_apply: bool,
    /// diff 标题
    pub title: Option<String>,
}

impl Default for DiffOptions {
    fn default() -> Self {
        Self {
            show_diff_view: true,
            auto_apply: false,
            title: None,
        }
    }
}

/// 将 diff 发送到 IDE
pub fn send_diff_to_ide(
    connection: &IdeConnection,
    file_path: &str,
    diff: &str,
    options: &DiffOptions,
) -> Result<(), String> {
    connection.send(SmartCodeToIdeMessage::ApplyDiff {
        file_path: file_path.to_string(),
        diff: diff.to_string(),
        show_diff_view: options.show_diff_view,
    })
}

/// 从文件变更生成 unified diff
pub fn generate_unified_diff(
    file_path: &str,
    old_content: &str,
    new_content: &str,
) -> String {
    let mut diff = String::new();
    diff.push_str(&format!("--- a/{}\n", file_path));
    diff.push_str(&format!("+++ b/{}\n", file_path));

    let old_lines: Vec<&str> = old_content.lines().collect();
    let new_lines: Vec<&str> = new_content.lines().collect();

    // 简单的行对比 diff（生产环境应使用 similar crate）
    let max_len = old_lines.len().max(new_lines.len());
    let mut chunk_start = None;
    let mut chunk_old = Vec::new();
    let mut chunk_new = Vec::new();

    for i in 0..=max_len {
        let old = old_lines.get(i);
        let new = new_lines.get(i);

        if old != new {
            if chunk_start.is_none() {
                chunk_start = Some(i);
            }
            if let Some(line) = old {
                chunk_old.push(*line);
            }
            if let Some(line) = new {
                chunk_new.push(*line);
            }
        } else if let Some(start) = chunk_start {
            // 输出当前块
            diff.push_str(&format!(
                "@@ -{},{} +{},{} @@\n",
                start + 1,
                chunk_old.len(),
                start + 1,
                chunk_new.len()
            ));
            for line in &chunk_old {
                diff.push_str(&format!("-{}\n", line));
            }
            for line in &chunk_new {
                diff.push_str(&format!("+{}\n", line));
            }
            chunk_start = None;
            chunk_old.clear();
            chunk_new.clear();
        }
    }

    diff
}

/// 将多个文件的 diff 打包
pub fn bundle_diffs(diffs: &[(&str, &str)]) -> String {
    diffs
        .iter()
        .map(|(path, diff)| format!("=== {} ===\n{}", path, diff))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_unified_diff() {
        let old = "line1\nline2\nline3\n";
        let new = "line1\nmodified\nline3\n";
        let diff = generate_unified_diff("test.rs", old, new);
        assert!(diff.contains("--- a/test.rs"));
        assert!(diff.contains("+++ b/test.rs"));
        assert!(diff.contains("-line2"));
        assert!(diff.contains("+modified"));
    }

    #[test]
    fn test_generate_diff_identical() {
        let content = "same\ncontent\n";
        let diff = generate_unified_diff("test.rs", content, content);
        // No hunks expected for identical content
        assert!(diff.contains("--- a/test.rs"));
        assert!(!diff.contains("@@"));
    }

    #[test]
    fn test_bundle_diffs() {
        let diffs = vec![
            ("a.rs", "diff-a"),
            ("b.rs", "diff-b"),
        ];
        let bundled = bundle_diffs(&diffs);
        assert!(bundled.contains("=== a.rs ==="));
        assert!(bundled.contains("=== b.rs ==="));
    }

    #[test]
    fn test_diff_options_default() {
        let opts = DiffOptions::default();
        assert!(opts.show_diff_view);
        assert!(!opts.auto_apply);
    }
}
