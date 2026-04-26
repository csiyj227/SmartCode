//! 工具调用的输入/输出摘要格式化
//!
//! 为每种工具生成简洁的摘要，用于 TUI 和 headless 模式显示。

use serde_json::Value;

/// 格式化工具的输入参数为可读摘要
pub fn format_tool_input(name: &str, input: &Value) -> String {
    match name {
        "Bash" => {
            let cmd = input.get("command")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let truncated = safe_truncate(cmd, 120);
            format!("$ {}", truncated)
        }
        "Read" => {
            let path = input.get("file_path")
                .and_then(|v| v.as_str())
                .unwrap_or("?");
            let short_path = shorten_path(path);
            let mut desc = short_path;
            if let Some(offset) = input.get("offset").and_then(|v| v.as_u64()) {
                if let Some(limit) = input.get("limit").and_then(|v| v.as_u64()) {
                    desc = format!("{} (lines {}-{})", desc, offset, offset + limit);
                }
            }
            desc
        }
        "Write" => {
            let path = input.get("file_path")
                .and_then(|v| v.as_str())
                .unwrap_or("?");
            shorten_path(path)
        }
        "Edit" => {
            let path = input.get("file_path")
                .and_then(|v| v.as_str())
                .unwrap_or("?");
            shorten_path(path)
        }
        "Glob" => {
            let pattern = input.get("pattern")
                .and_then(|v| v.as_str())
                .unwrap_or("?");
            let path = input.get("path")
                .and_then(|v| v.as_str());
            match path {
                Some(p) => format!("{} in {}", pattern, shorten_path(p)),
                None => pattern.to_string(),
            }
        }
        "Grep" => {
            let pattern = input.get("pattern")
                .and_then(|v| v.as_str())
                .unwrap_or("?");
            let path = input.get("path")
                .and_then(|v| v.as_str());
            match path {
                Some(p) => format!("/{}/  in {}", safe_truncate(pattern, 40), shorten_path(p)),
                None => format!("/{}/", safe_truncate(pattern, 60)),
            }
        }
        "WebSearch" => {
            let query = input.get("query")
                .and_then(|v| v.as_str())
                .unwrap_or("?");
            format!("\"{}\"", safe_truncate(query, 60))
        }
        "Agent" => {
            let desc = input.get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("sub-agent");
            safe_truncate(desc, 60).to_string()
        }
        _ => {
            // 通用：取第一个字符串参数
            if let Some(obj) = input.as_object() {
                for (_k, v) in obj.iter().take(1) {
                    if let Some(s) = v.as_str() {
                        return safe_truncate(s, 80).to_string();
                    }
                }
            }
            String::new()
        }
    }
}

/// 格式化工具执行结果为可读摘要
pub fn format_tool_result(name: &str, result: &str, is_error: bool) -> String {
    if is_error {
        let first_line = result.lines().next().unwrap_or(result);
        return format!("Error: {}", safe_truncate(first_line, 100));
    }

    match name {
        "Bash" => {
            let lines: Vec<&str> = result.lines().collect();
            if lines.len() <= 5 {
                result.to_string()
            } else {
                let preview: String = lines[..5].join("\n");
                format!("{}\n  ... ({} more lines)", preview, lines.len() - 5)
            }
        }
        "Read" => {
            let line_count = result.lines().count();
            format!("{} lines", line_count)
        }
        "Write" => {
            // Write result is usually a confirmation
            let line_count = result.lines().count();
            if line_count > 0 {
                format!("Wrote {} lines", line_count)
            } else {
                "Done".to_string()
            }
        }
        "Edit" => {
            // Count +/- from diff-like output
            let added = result.lines().filter(|l| l.starts_with('+')).count();
            let removed = result.lines().filter(|l| l.starts_with('-')).count();
            if added > 0 || removed > 0 {
                format!("+{}/-{} lines", added, removed)
            } else {
                let line_count = result.lines().count();
                format!("{} lines changed", line_count)
            }
        }
        "Glob" => {
            let lines: Vec<&str> = result.lines().collect();
            let count = lines.len();
            if count <= 5 {
                result.to_string()
            } else {
                let preview: String = lines[..5].join("\n");
                format!("{}\n  ... ({} total files)", preview, count)
            }
        }
        "Grep" => {
            let lines: Vec<&str> = result.lines().collect();
            let count = lines.len();
            if count <= 3 {
                result.to_string()
            } else {
                let preview: String = lines[..3].join("\n");
                format!("{}\n  ... ({} total matches)", preview, count)
            }
        }
        "WebSearch" => {
            let lines: Vec<&str> = result.lines().collect();
            let count = lines.len();
            if count <= 3 {
                result.to_string()
            } else {
                let preview: String = lines[..3].join("\n");
                format!("{}\n  ... ({} results)", preview, count)
            }
        }
        _ => {
            let lines: Vec<&str> = result.lines().collect();
            if lines.len() <= 3 {
                result.to_string()
            } else {
                let preview: String = lines[..3].join("\n");
                format!("{}\n  ... ({} lines)", preview, lines.len())
            }
        }
    }
}

/// 安全截断字符串（UTF-8 安全）
fn safe_truncate(s: &str, max_len: usize) -> &str {
    if s.len() <= max_len {
        return s;
    }
    let mut end = max_len;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// 缩短路径：保留文件名和最多2级父目录
fn shorten_path(path: &str) -> String {
    let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if parts.len() <= 3 {
        return path.to_string();
    }
    let tail = &parts[parts.len() - 3..];
    format!(".../{}", tail.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_format_bash_input() {
        let input = json!({"command": "ls -la"});
        assert_eq!(format_tool_input("Bash", &input), "$ ls -la");
    }

    #[test]
    fn test_format_read_input() {
        let input = json!({"file_path": "/Users/test/project/src/main.rs"});
        let result = format_tool_input("Read", &input);
        assert!(result.contains("main.rs"));
    }

    #[test]
    fn test_format_grep_input() {
        let input = json!({"pattern": "fn main", "path": "/tmp"});
        let result = format_tool_input("Grep", &input);
        assert!(result.contains("fn main"));
    }

    #[test]
    fn test_format_bash_result_short() {
        let result = format_tool_result("Bash", "file1.rs\nfile2.rs", false);
        assert_eq!(result, "file1.rs\nfile2.rs");
    }

    #[test]
    fn test_format_bash_result_long() {
        let long_output: String = (0..20).map(|i| format!("line {}", i)).collect::<Vec<_>>().join("\n");
        let result = format_tool_result("Bash", &long_output, false);
        assert!(result.contains("more lines"));
    }

    #[test]
    fn test_format_error_result() {
        let result = format_tool_result("Bash", "command not found: xyz", true);
        assert!(result.starts_with("Error:"));
    }

    #[test]
    fn test_shorten_path_short() {
        assert_eq!(shorten_path("src/main.rs"), "src/main.rs");
    }

    #[test]
    fn test_shorten_path_long() {
        let result = shorten_path("/Users/test/project/deep/nested/src/main.rs");
        assert!(result.starts_with("..."));
        assert!(result.contains("main.rs"));
    }
}
