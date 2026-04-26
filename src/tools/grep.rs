use async_trait::async_trait;
use serde_json::{json, Value};

use crate::agent::context::ToolUseContext;
use crate::tools::r#trait::Tool;
use crate::tools::result::ToolResult;

/// 文件内容搜索工具
///
/// 使用 ripgrep 搜索文件内容，支持正则表达式、多种输出模式和上下文行显示。
pub struct GrepTool;

/// 默认输出行数限制
const DEFAULT_HEAD_LIMIT: usize = 250;

/// 最大搜索结果大小（字节），防止内存爆炸
const MAX_OUTPUT_BYTES: usize = 512 * 1024; // 512KB

/// 输出模式
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputMode {
    /// 显示匹配行内容
    Content,
    /// 仅显示包含匹配的文件路径
    FilesWithMatches,
    /// 显示每个文件的匹配计数
    Count,
}

impl OutputMode {
    /// 从字符串解析输出模式
    pub fn from_str(s: &str) -> Self {
        match s {
            "content" => Self::Content,
            "count" => Self::Count,
            _ => Self::FilesWithMatches,
        }
    }

    /// 转换为字符串表示
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Content => "content",
            Self::FilesWithMatches => "files_with_matches",
            Self::Count => "count",
        }
    }
}

/// 上下文行配置
#[derive(Debug, Clone, Default)]
pub struct ContextLines {
    /// -A: 匹配行后的行数
    pub after: Option<u64>,
    /// -B: 匹配行前的行数
    pub before: Option<u64>,
    /// -C: 匹配行前后的行数（优先于 A/B）
    pub context: Option<u64>,
}

impl ContextLines {
    /// 从工具输入 JSON 解析上下文行配置
    pub fn from_input(input: &Value) -> Self {
        Self {
            after: input["-A"].as_u64(),
            before: input["-B"].as_u64(),
            context: input["context"].as_u64().or(input["-C"].as_u64()),
        }
    }

    /// 生成对应的 ripgrep 命令行参数
    pub fn to_rg_args(&self) -> Vec<String> {
        let mut args = Vec::new();
        if let Some(ctx) = self.context {
            args.push(format!("-C{}", ctx.min(20)));
        } else {
            if let Some(after) = self.after {
                args.push(format!("-A{}", after.min(20)));
            }
            if let Some(before) = self.before {
                args.push(format!("-B{}", before.min(20)));
            }
        }
        args
    }

    /// 是否有任何上下文配置
    pub fn has_context(&self) -> bool {
        self.after.is_some() || self.before.is_some() || self.context.is_some()
    }
}

/// 分页配置
#[derive(Debug, Clone)]
pub struct Pagination {
    /// 跳过前 N 行
    pub offset: usize,
    /// 最多返回 N 行
    pub limit: usize,
}

impl Pagination {
    /// 从工具输入解析分页参数
    pub fn from_input(input: &Value) -> Self {
        let limit = match input["head_limit"].as_u64() {
            Some(0) => usize::MAX,
            Some(n) => n as usize,
            None => DEFAULT_HEAD_LIMIT,
        };
        Self {
            offset: input["offset"].as_u64().unwrap_or(0) as usize,
            limit,
        }
    }

    /// 应用分页到文本行
    pub fn apply<'a>(&self, lines: &'a [&'a str]) -> (&'a [&'a str], bool) {
        let total = lines.len();
        if self.offset >= total {
            return (&[], false);
        }
        let end = (self.offset + self.limit).min(total);
        let has_more = end < total;
        (&lines[self.offset..end], has_more)
    }

    /// 计算 rg 需要的 max-count 估算值
    pub fn estimated_max_count(&self) -> Option<usize> {
        if self.limit < usize::MAX {
            Some(((self.offset + self.limit) * 2 + 100).min(10000))
        } else {
            None
        }
    }
}

/// Maximum file size to search (skip very large files)
#[allow(dead_code)]
const MAX_SEARCH_FILE_SIZE: u64 = 10 * 1024 * 1024; // 10MB

/// Multiline match result
#[derive(Debug, Clone)]
pub struct MultilineMatch {
    /// File path
    pub file: String,
    /// Starting line number (1-based)
    pub start_line: usize,
    /// Ending line number (1-based)
    pub end_line: usize,
    /// Matched text
    pub matched_text: String,
    /// Context before the match
    pub context_before: Vec<String>,
    /// Context after the match
    pub context_after: Vec<String>,
}

/// Perform multiline pattern matching on a single file's content.
///
/// Searches for regex patterns that can span multiple lines.
/// Returns all matches with their line ranges.
pub fn multiline_search(content: &str, pattern: &str, case_insensitive: bool) -> Vec<MultilineMatch> {
    let _re_pattern = if case_insensitive {
        format!("(?si){}", pattern)
    } else {
        format!("(?s){}", pattern)
    };

    // We cannot use the `regex` crate directly since it may not be in deps,
    // but this function implements a simple multiline search using string scanning.
    // For the actual tool, we delegate to ripgrep with -U flag.
    // This function is for internal/testing use.
    let mut matches = Vec::new();

    // Simple approach: search for literal patterns across lines
    let _lines: Vec<&str> = content.lines().collect();
    let joined = content;

    // Find literal occurrences (simplified; real impl uses rg -U)
    let search_pattern = if case_insensitive {
        pattern.to_lowercase()
    } else {
        pattern.to_string()
    };
    let search_content = if case_insensitive {
        joined.to_lowercase()
    } else {
        joined.to_string()
    };

    let mut search_from = 0;
    while let Some(pos) = search_content[search_from..].find(&search_pattern) {
        let abs_pos = search_from + pos;
        let match_end = abs_pos + search_pattern.len();

        // Calculate line numbers (1-based)
        // Count newlines before the match position, then add 1
        let newlines_before = content[..abs_pos].bytes().filter(|&b| b == b'\n').count();
        let start_line = newlines_before + 1;
        let newlines_before_end = content[..match_end].bytes().filter(|&b| b == b'\n').count();
        let end_line = newlines_before_end + 1;
        let matched_text = &content[abs_pos..match_end];

        matches.push(MultilineMatch {
            file: String::new(),
            start_line,
            end_line,
            matched_text: matched_text.to_string(),
            context_before: Vec::new(),
            context_after: Vec::new(),
        });

        search_from = match_end;
    }

    matches
}

/// Add context lines to multiline matches
pub fn add_context_to_matches(
    content: &str,
    matches: &mut [MultilineMatch],
    before: usize,
    after: usize,
) {
    let lines: Vec<&str> = content.lines().collect();
    for m in matches.iter_mut() {
        let ctx_start = m.start_line.saturating_sub(before + 1);
        let ctx_end = (m.end_line + after).min(lines.len());

        m.context_before = lines[ctx_start..m.start_line.saturating_sub(1)]
            .iter()
            .map(|s| s.to_string())
            .collect();
        m.context_after = if m.end_line < lines.len() {
            lines[m.end_line..(ctx_end).min(lines.len())]
                .iter()
                .map(|s| s.to_string())
                .collect()
        } else {
            Vec::new()
        };
    }
}

/// Format grep results with line numbers and separators between file groups.
///
/// Groups results by file path and formats them with consistent separators.
pub fn format_grep_results(raw_output: &str, _show_line_numbers: bool) -> String {
    let mut result = String::new();
    let mut current_file = "";
    let mut first_file = true;

    for line in raw_output.lines() {
        // ripgrep output format: file:line:content or file-line-content (for context)
        if let Some(colon_pos) = line.find(':') {
            let file_part = &line[..colon_pos];
            if file_part != current_file && !file_part.is_empty() {
                if !first_file {
                    result.push_str("--\n");
                }
                current_file = file_part;
                first_file = false;
            }
        }
        result.push_str(line);
        result.push('\n');
    }

    result
}

/// Check if a file should be skipped based on size
pub fn should_skip_file(path: &std::path::Path, max_size: u64) -> bool {
    match std::fs::metadata(path) {
        Ok(meta) => meta.len() > max_size,
        Err(_) => false,
    }
}

/// Map file extension to ripgrep type filter glob patterns
pub fn extension_globs_for_type(file_type: &str) -> Vec<String> {
    match file_type {
        "js" | "javascript" => vec!["*.js".into(), "*.mjs".into(), "*.cjs".into()],
        "ts" | "typescript" => vec!["*.ts".into(), "*.tsx".into(), "*.mts".into()],
        "py" | "python" => vec!["*.py".into(), "*.pyi".into()],
        "rs" | "rust" => vec!["*.rs".into()],
        "go" | "golang" => vec!["*.go".into()],
        "java" => vec!["*.java".into()],
        "cpp" | "c++" => vec!["*.cpp".into(), "*.cc".into(), "*.cxx".into(), "*.hpp".into(), "*.h".into()],
        "c" => vec!["*.c".into(), "*.h".into()],
        "rb" | "ruby" => vec!["*.rb".into()],
        "php" => vec!["*.php".into()],
        "swift" => vec!["*.swift".into()],
        "kotlin" | "kt" => vec!["*.kt".into(), "*.kts".into()],
        "scala" => vec!["*.scala".into()],
        "shell" | "bash" | "sh" => vec!["*.sh".into(), "*.bash".into()],
        "yaml" | "yml" => vec!["*.yaml".into(), "*.yml".into()],
        "toml" => vec!["*.toml".into()],
        "json" => vec!["*.json".into()],
        "xml" => vec!["*.xml".into()],
        "html" => vec!["*.html".into(), "*.htm".into()],
        "css" => vec!["*.css".into()],
        "sql" => vec!["*.sql".into()],
        "md" | "markdown" => vec!["*.md".into(), "*.markdown".into()],
        _ => vec![format!("*.{}", file_type)],
    }
}

/// Parse count output from ripgrep (format: "file:count")
pub fn parse_count_output(raw: &str) -> Vec<(String, usize)> {
    let mut results = Vec::new();
    for line in raw.lines() {
        if let Some(colon_pos) = line.rfind(':') {
            let file = &line[..colon_pos];
            if let Ok(count) = line[colon_pos + 1..].trim().parse::<usize>() {
                results.push((file.to_string(), count));
            }
        }
    }
    results
}

/// Sort count results by count descending
pub fn sort_counts_descending(counts: &mut [(String, usize)]) {
    counts.sort_by(|a, b| b.1.cmp(&a.1));
}

/// 文件类型到 ripgrep type 名称的映射
///
/// 提供常见文件类型的快捷别名
pub fn resolve_type_alias(input_type: &str) -> &str {
    match input_type {
        "typescript" | "ts" => "ts",
        "javascript" | "js" => "js",
        "python" | "py" => "py",
        "rust" | "rs" => "rust",
        "golang" | "go" => "go",
        "java" => "java",
        "cpp" | "c++" => "cpp",
        "csharp" | "c#" => "cs",
        "ruby" | "rb" => "ruby",
        "php" => "php",
        "swift" => "swift",
        "kotlin" | "kt" => "kotlin",
        "scala" => "scala",
        "shell" | "bash" | "sh" => "sh",
        "yaml" | "yml" => "yaml",
        "toml" => "toml",
        "json" => "json",
        "xml" => "xml",
        "html" => "html",
        "css" => "css",
        "sql" => "sql",
        "markdown" | "md" => "md",
        other => other,
    }
}

#[async_trait]
impl Tool for GrepTool {
    fn name(&self) -> &str { "Grep" }

    fn description(&self) -> &str {
        "使用正则表达式搜索文件内容（基于 ripgrep）。支持文件类型过滤、上下文行、多行匹配等。"
    }

    fn prompt(&self) -> String {
        r#"A powerful search tool built on ripgrep.

Usage:
- ALWAYS use Grep for search tasks. NEVER invoke `grep` or `rg` as a Bash command. The Grep tool has been optimized for correct permissions and access.
- Supports full regex syntax (e.g., "log.*Error", "function\s+\w+")
- Filter files with glob parameter (e.g., "*.js", "**/*.tsx") or type parameter (e.g., "js", "py", "rust")
- Output modes: "content" shows matching lines, "files_with_matches" shows only file paths (default), "count" shows match counts
- Use Agent tool for open-ended searches requiring multiple rounds
- Pattern syntax: Uses ripgrep (not grep) - literal braces need escaping
- Multiline matching: By default patterns match within single lines only. For cross-line patterns, use `multiline: true`"#.to_string()
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "pattern": {
                    "type": "string",
                    "description": "正则表达式模式"
                },
                "path": {
                    "type": "string",
                    "description": "搜索的文件或目录（默认当前工作目录）"
                },
                "glob": {
                    "type": "string",
                    "description": "文件过滤 glob 模式（如 *.rs、*.{ts,tsx}）— 映射到 rg --glob"
                },
                "type": {
                    "type": "string",
                    "description": "文件类型过滤（如 js、py、rust、go）— 映射到 rg --type"
                },
                "output_mode": {
                    "type": "string",
                    "enum": ["content", "files_with_matches", "count"],
                    "description": "输出模式：content 显示匹配行，files_with_matches 仅显示文件名（默认），count 显示匹配计数"
                },
                "context": {
                    "type": "integer",
                    "description": "匹配行前后的上下文行数（-C）"
                },
                "-A": {
                    "type": "integer",
                    "description": "匹配行后显示的行数"
                },
                "-B": {
                    "type": "integer",
                    "description": "匹配行前显示的行数"
                },
                "-C": {
                    "type": "integer",
                    "description": "上下文行数（同 context）"
                },
                "-i": {
                    "type": "boolean",
                    "description": "不区分大小写"
                },
                "-n": {
                    "type": "boolean",
                    "description": "显示行号（默认 true，仅 content 模式）"
                },
                "multiline": {
                    "type": "boolean",
                    "description": "启用多行匹配模式（. 匹配换行符，模式可跨行）"
                },
                "head_limit": {
                    "type": "integer",
                    "description": "限制输出行数/条目数（默认 250，传 0 表示不限制）"
                },
                "offset": {
                    "type": "integer",
                    "description": "跳过前 N 行/条目"
                }
            },
            "required": ["pattern"]
        })
    }

    fn is_read_only(&self, _input: &Value) -> bool { true }
    fn is_concurrency_safe(&self, _input: &Value) -> bool { true }

    async fn call(&self, input: Value, context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let pattern = input["pattern"].as_str()
            .ok_or_else(|| anyhow::anyhow!("缺少 'pattern' 字段"))?;

        // 空模式检查
        if pattern.is_empty() {
            return Ok(ToolResult::error("搜索模式不能为空"));
        }

        let path = input["path"].as_str().unwrap_or(&context.cwd);
        let output_mode = input["output_mode"].as_str().unwrap_or("files_with_matches");
        let head_limit_raw = input["head_limit"].as_u64();
        let head_limit = match head_limit_raw {
            Some(0) => usize::MAX, // 0 = unlimited
            Some(n) => n as usize,
            None => DEFAULT_HEAD_LIMIT,
        };
        let offset = input["offset"].as_u64().unwrap_or(0) as usize;

        // 构建 ripgrep 命令参数
        let mut args: Vec<String> = Vec::new();

        // 不跟踪符号链接到目录外（安全）
        args.push("--no-follow".to_string());

        // 不搜索隐藏文件（默认行为）
        // 但搜索 .gitignore 中未忽略的文件

        match output_mode {
            "files_with_matches" => {
                args.push("--files-with-matches".to_string());
            }
            "count" => {
                args.push("--count".to_string());
            }
            _ => {
                // content 模式
                let show_line_numbers = input["-n"].as_bool().unwrap_or(true);
                if show_line_numbers {
                    args.push("-n".to_string());
                }
            }
        }

        // 上下文行数（仅 content 模式有效）
        if output_mode == "content" || output_mode != "files_with_matches" && output_mode != "count" {
            if let Some(ctx) = input["context"].as_u64().or(input["-C"].as_u64()) {
                args.push(format!("-C{}", ctx.min(20))); // 限制最大上下文行
            } else {
                if let Some(after) = input["-A"].as_u64() {
                    args.push(format!("-A{}", after.min(20)));
                }
                if let Some(before) = input["-B"].as_u64() {
                    args.push(format!("-B{}", before.min(20)));
                }
            }
        }

        // 不区分大小写
        if input["-i"].as_bool().unwrap_or(false) {
            args.push("-i".to_string());
        }

        // 多行匹配
        if input["multiline"].as_bool().unwrap_or(false) {
            args.push("-U".to_string());
            args.push("--multiline-dotall".to_string());
        }

        // glob 文件过滤
        if let Some(glob_pattern) = input["glob"].as_str() {
            args.push("--glob".to_string());
            args.push(glob_pattern.to_string());
        }

        // 文件类型过滤
        if let Some(file_type) = input["type"].as_str() {
            args.push("--type".to_string());
            args.push(file_type.to_string());
        }

        // 限制最大匹配数（防止搜索太慢）
        // 按照 head_limit + offset 计算需要的最大行数，再加余量
        if head_limit < usize::MAX {
            let max_count = (offset + head_limit) * 2 + 100; // 给上下文行留余量
            args.push(format!("--max-count={}", max_count.min(10000)));
        }

        // 模式和搜索路径
        args.push("--".to_string()); // 防止 pattern 被解释为参数
        args.push(pattern.to_string());
        args.push(path.to_string());

        let output = tokio::process::Command::new("rg")
            .args(&args)
            .output()
            .await;

        match output {
            Ok(out) => {
                // rg exit codes: 0 = match found, 1 = no match, 2 = error
                if out.status.code() == Some(2) {
                    let stderr = String::from_utf8_lossy(&out.stderr);
                    return Ok(ToolResult::error(format!(
                        "搜索错误: {}", stderr.trim()
                    )));
                }

                let raw = out.stdout;
                if raw.is_empty() {
                    return Ok(ToolResult::success("No matches found"));
                }

                // 防止输出过大
                let result = if raw.len() > MAX_OUTPUT_BYTES {
                    let truncated = String::from_utf8_lossy(&raw[..MAX_OUTPUT_BYTES]);
                    format!(
                        "{}\n\n... [输出已截断，原始大小 {} bytes。请使用更精确的模式或 head_limit 参数]",
                        truncated, raw.len()
                    )
                } else {
                    String::from_utf8_lossy(&raw).to_string()
                };

                // 应用 offset + head_limit 分页
                let lines: Vec<&str> = result.lines().collect();
                let total = lines.len();

                if offset >= total {
                    return Ok(ToolResult::success(format!(
                        "offset {} 超出结果总行数 {}",
                        offset, total
                    )));
                }

                let end = (offset + head_limit).min(total);
                let mut text = lines[offset..end].join("\n");

                if end < total {
                    text.push_str(&format!(
                        "\n\n... [显示 {}-{} / 共 {} 行，使用 offset={} 查看更多]",
                        offset + 1, end, total, end
                    ));
                }

                Ok(ToolResult::success(text))
            }
            Err(e) => {
                // rg 未安装时的友好提示
                let err_str = e.to_string();
                if err_str.contains("not found") || err_str.contains("No such file") {
                    Ok(ToolResult::error(
                        "ripgrep (rg) 未安装。请安装:\n  macOS: brew install ripgrep\n  Linux: apt install ripgrep\n  cargo: cargo install ripgrep"
                    ))
                } else {
                    Ok(ToolResult::error(format!(
                        "ripgrep (rg) 执行失败: {}", err_str
                    )))
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tool_properties() {
        let tool = GrepTool;
        assert_eq!(tool.name(), "Grep");
        assert!(tool.is_read_only(&json!({})));
        assert!(tool.is_concurrency_safe(&json!({})));
    }

    #[test]
    fn test_input_schema() {
        let tool = GrepTool;
        let schema = tool.input_schema();
        let required = schema["required"].as_array().unwrap();
        assert_eq!(required.len(), 1);
        assert_eq!(required[0], "pattern");

        let props = schema["properties"].as_object().unwrap();
        assert!(props.contains_key("pattern"));
        assert!(props.contains_key("path"));
        assert!(props.contains_key("glob"));
        assert!(props.contains_key("type"));
        assert!(props.contains_key("output_mode"));
        assert!(props.contains_key("context"));
        assert!(props.contains_key("-A"));
        assert!(props.contains_key("-B"));
        assert!(props.contains_key("-C"));
        assert!(props.contains_key("-i"));
        assert!(props.contains_key("-n"));
        assert!(props.contains_key("multiline"));
        assert!(props.contains_key("head_limit"));
        assert!(props.contains_key("offset"));
    }

    #[test]
    fn test_output_mode_enum() {
        let schema = GrepTool.input_schema();
        let output_mode = &schema["properties"]["output_mode"];
        let modes = output_mode["enum"].as_array().unwrap();
        assert_eq!(modes.len(), 3);
        assert!(modes.contains(&json!("content")));
        assert!(modes.contains(&json!("files_with_matches")));
        assert!(modes.contains(&json!("count")));
    }

    #[test]
    fn test_schema_descriptions() {
        let schema = GrepTool.input_schema();
        let props = schema["properties"].as_object().unwrap();
        // All properties should have descriptions
        for (key, val) in props {
            assert!(
                val["description"].is_string(),
                "Property '{}' missing description",
                key
            );
        }
    }

    #[test]
    fn test_default_constants() {
        assert_eq!(DEFAULT_HEAD_LIMIT, 250);
        assert_eq!(MAX_OUTPUT_BYTES, 512 * 1024);
    }

    // ── OutputMode ──

    #[test]
    fn test_output_mode_from_str() {
        assert_eq!(OutputMode::from_str("content"), OutputMode::Content);
        assert_eq!(OutputMode::from_str("files_with_matches"), OutputMode::FilesWithMatches);
        assert_eq!(OutputMode::from_str("count"), OutputMode::Count);
        assert_eq!(OutputMode::from_str("anything_else"), OutputMode::FilesWithMatches);
    }

    #[test]
    fn test_output_mode_as_str() {
        assert_eq!(OutputMode::Content.as_str(), "content");
        assert_eq!(OutputMode::FilesWithMatches.as_str(), "files_with_matches");
        assert_eq!(OutputMode::Count.as_str(), "count");
    }

    // ── ContextLines ──

    #[test]
    fn test_context_lines_from_input_empty() {
        let input = json!({});
        let ctx = ContextLines::from_input(&input);
        assert!(ctx.after.is_none());
        assert!(ctx.before.is_none());
        assert!(ctx.context.is_none());
        assert!(!ctx.has_context());
    }

    #[test]
    fn test_context_lines_from_input_c() {
        let input = json!({"-C": 3});
        let ctx = ContextLines::from_input(&input);
        assert_eq!(ctx.context, Some(3));
        assert!(ctx.has_context());
    }

    #[test]
    fn test_context_lines_from_input_context_alias() {
        let input = json!({"context": 5});
        let ctx = ContextLines::from_input(&input);
        assert_eq!(ctx.context, Some(5));
    }

    #[test]
    fn test_context_lines_from_input_a_b() {
        let input = json!({"-A": 2, "-B": 4});
        let ctx = ContextLines::from_input(&input);
        assert_eq!(ctx.after, Some(2));
        assert_eq!(ctx.before, Some(4));
        assert!(ctx.has_context());
    }

    #[test]
    fn test_context_lines_to_rg_args_context() {
        let ctx = ContextLines { after: None, before: None, context: Some(5) };
        let args = ctx.to_rg_args();
        assert_eq!(args, vec!["-C5"]);
    }

    #[test]
    fn test_context_lines_to_rg_args_a_b() {
        let ctx = ContextLines { after: Some(3), before: Some(2), context: None };
        let args = ctx.to_rg_args();
        assert!(args.contains(&"-A3".to_string()));
        assert!(args.contains(&"-B2".to_string()));
    }

    #[test]
    fn test_context_lines_to_rg_args_capped_at_20() {
        let ctx = ContextLines { after: None, before: None, context: Some(100) };
        let args = ctx.to_rg_args();
        assert_eq!(args, vec!["-C20"]);
    }

    #[test]
    fn test_context_lines_to_rg_args_empty() {
        let ctx = ContextLines { after: None, before: None, context: None };
        let args = ctx.to_rg_args();
        assert!(args.is_empty());
    }

    // ── Pagination ──

    #[test]
    fn test_pagination_from_input_defaults() {
        let p = Pagination::from_input(&json!({}));
        assert_eq!(p.offset, 0);
        assert_eq!(p.limit, DEFAULT_HEAD_LIMIT);
    }

    #[test]
    fn test_pagination_from_input_custom() {
        let p = Pagination::from_input(&json!({"head_limit": 50, "offset": 10}));
        assert_eq!(p.offset, 10);
        assert_eq!(p.limit, 50);
    }

    #[test]
    fn test_pagination_from_input_unlimited() {
        let p = Pagination::from_input(&json!({"head_limit": 0}));
        assert_eq!(p.limit, usize::MAX);
    }

    #[test]
    fn test_pagination_apply() {
        let lines: Vec<&str> = vec!["a", "b", "c", "d", "e"];
        let p = Pagination { offset: 1, limit: 2 };
        let (result, has_more) = p.apply(&lines);
        assert_eq!(result, &["b", "c"]);
        assert!(has_more);
    }

    #[test]
    fn test_pagination_apply_no_more() {
        let lines: Vec<&str> = vec!["a", "b", "c"];
        let p = Pagination { offset: 0, limit: 10 };
        let (result, has_more) = p.apply(&lines);
        assert_eq!(result, &["a", "b", "c"]);
        assert!(!has_more);
    }

    #[test]
    fn test_pagination_apply_offset_past_end() {
        let lines: Vec<&str> = vec!["a", "b"];
        let p = Pagination { offset: 10, limit: 5 };
        let (result, _) = p.apply(&lines);
        assert!(result.is_empty());
    }

    #[test]
    fn test_pagination_estimated_max_count() {
        let p = Pagination { offset: 0, limit: 250 };
        let mc = p.estimated_max_count();
        assert!(mc.is_some());
        assert!(mc.unwrap() <= 10000);
    }

    #[test]
    fn test_pagination_estimated_max_count_unlimited() {
        let p = Pagination { offset: 0, limit: usize::MAX };
        assert!(p.estimated_max_count().is_none());
    }

    // ── resolve_type_alias ──

    #[test]
    fn test_resolve_type_alias_known() {
        assert_eq!(resolve_type_alias("typescript"), "ts");
        assert_eq!(resolve_type_alias("ts"), "ts");
        assert_eq!(resolve_type_alias("python"), "py");
        assert_eq!(resolve_type_alias("py"), "py");
        assert_eq!(resolve_type_alias("rust"), "rust");
        assert_eq!(resolve_type_alias("rs"), "rust");
        assert_eq!(resolve_type_alias("golang"), "go");
        assert_eq!(resolve_type_alias("go"), "go");
        assert_eq!(resolve_type_alias("shell"), "sh");
        assert_eq!(resolve_type_alias("bash"), "sh");
        assert_eq!(resolve_type_alias("yaml"), "yaml");
        assert_eq!(resolve_type_alias("yml"), "yaml");
        assert_eq!(resolve_type_alias("markdown"), "md");
        assert_eq!(resolve_type_alias("md"), "md");
    }

    #[test]
    fn test_resolve_type_alias_unknown() {
        assert_eq!(resolve_type_alias("haskell"), "haskell");
        assert_eq!(resolve_type_alias("zig"), "zig");
    }

    #[test]
    fn test_resolve_type_alias_csharp() {
        assert_eq!(resolve_type_alias("csharp"), "cs");
        assert_eq!(resolve_type_alias("c#"), "cs");
    }

    #[test]
    fn test_resolve_type_alias_cpp() {
        assert_eq!(resolve_type_alias("cpp"), "cpp");
        assert_eq!(resolve_type_alias("c++"), "cpp");
    }

    // ── Multiline search ──

    #[test]
    fn test_multiline_search_simple() {
        let content = "hello world\nfoo bar\nbaz qux";
        let matches = multiline_search(content, "foo", false);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].start_line, 2);
        assert_eq!(matches[0].matched_text, "foo");
    }

    #[test]
    fn test_multiline_search_case_insensitive() {
        let content = "Hello World\nFOO bar";
        let matches = multiline_search(content, "foo", true);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].start_line, 2);
    }

    #[test]
    fn test_multiline_search_no_match() {
        let content = "hello world\nfoo bar";
        let matches = multiline_search(content, "xyz", false);
        assert!(matches.is_empty());
    }

    #[test]
    fn test_multiline_search_multiple_matches() {
        let content = "aaa\nbbb\naaa\nccc";
        let matches = multiline_search(content, "aaa", false);
        assert_eq!(matches.len(), 2);
    }

    #[test]
    fn test_multiline_search_spanning_lines() {
        let content = "hello\nworld";
        let matches = multiline_search(content, "hello\nworld", false);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].start_line, 1);
        assert_eq!(matches[0].end_line, 2);
    }

    // ── Context lines on matches ──

    #[test]
    fn test_add_context_to_matches() {
        let content = "line1\nline2\nline3\nline4\nline5";
        let mut matches = vec![MultilineMatch {
            file: String::new(),
            start_line: 3,
            end_line: 3,
            matched_text: "line3".to_string(),
            context_before: Vec::new(),
            context_after: Vec::new(),
        }];
        add_context_to_matches(content, &mut matches, 1, 1);
        assert_eq!(matches[0].context_before, vec!["line2"]);
        assert_eq!(matches[0].context_after, vec!["line4"]);
    }

    // ── Format grep results ──

    #[test]
    fn test_format_grep_results_basic() {
        let raw = "file1.rs:10:fn main()\nfile1.rs:11:}\nfile2.rs:5:let x = 1;";
        let formatted = format_grep_results(raw, true);
        assert!(formatted.contains("file1.rs"));
        assert!(formatted.contains("file2.rs"));
        assert!(formatted.contains("--")); // separator between file groups
    }

    #[test]
    fn test_format_grep_results_single_file() {
        let raw = "main.rs:1:hello\nmain.rs:2:world";
        let formatted = format_grep_results(raw, true);
        assert!(!formatted.contains("--")); // no separator for single file
    }

    // ── Should skip file ──

    #[test]
    fn test_should_skip_file_nonexistent() {
        assert!(!should_skip_file(std::path::Path::new("/nonexistent"), MAX_SEARCH_FILE_SIZE));
    }

    #[test]
    fn test_should_skip_file_small() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(tmp.path(), "small content").unwrap();
        assert!(!should_skip_file(tmp.path(), MAX_SEARCH_FILE_SIZE));
    }

    #[test]
    fn test_should_skip_file_threshold() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(tmp.path(), "x").unwrap();
        // Should not skip a 1-byte file even with tiny threshold
        assert!(!should_skip_file(tmp.path(), 10));
        // But should skip when threshold is 0
        assert!(should_skip_file(tmp.path(), 0));
    }

    // ── Extension globs ──

    #[test]
    fn test_extension_globs_for_type_js() {
        let globs = extension_globs_for_type("js");
        assert!(globs.contains(&"*.js".to_string()));
        assert!(globs.contains(&"*.mjs".to_string()));
    }

    #[test]
    fn test_extension_globs_for_type_rust() {
        let globs = extension_globs_for_type("rust");
        assert_eq!(globs, vec!["*.rs"]);
    }

    #[test]
    fn test_extension_globs_for_type_unknown() {
        let globs = extension_globs_for_type("zig");
        assert_eq!(globs, vec!["*.zig"]);
    }

    #[test]
    fn test_extension_globs_for_type_python() {
        let globs = extension_globs_for_type("python");
        assert!(globs.contains(&"*.py".to_string()));
        assert!(globs.contains(&"*.pyi".to_string()));
    }

    #[test]
    fn test_extension_globs_for_type_cpp() {
        let globs = extension_globs_for_type("cpp");
        assert!(globs.contains(&"*.cpp".to_string()));
        assert!(globs.contains(&"*.hpp".to_string()));
        assert!(globs.contains(&"*.h".to_string()));
    }

    // ── Parse count output ──

    #[test]
    fn test_parse_count_output_basic() {
        let raw = "src/main.rs:5\nsrc/lib.rs:3\n";
        let counts = parse_count_output(raw);
        assert_eq!(counts.len(), 2);
        assert_eq!(counts[0], ("src/main.rs".to_string(), 5));
        assert_eq!(counts[1], ("src/lib.rs".to_string(), 3));
    }

    #[test]
    fn test_parse_count_output_empty() {
        let counts = parse_count_output("");
        assert!(counts.is_empty());
    }

    #[test]
    fn test_parse_count_output_windows_paths() {
        // Windows paths have colons in drive letters: C:\path:5
        let raw = "C:\\src\\main.rs:10\n";
        let counts = parse_count_output(raw);
        assert_eq!(counts.len(), 1);
        assert_eq!(counts[0].1, 10);
    }

    // ── Sort counts ──

    #[test]
    fn test_sort_counts_descending() {
        let mut counts = vec![
            ("a.rs".to_string(), 3),
            ("b.rs".to_string(), 10),
            ("c.rs".to_string(), 1),
        ];
        sort_counts_descending(&mut counts);
        assert_eq!(counts[0].1, 10);
        assert_eq!(counts[1].1, 3);
        assert_eq!(counts[2].1, 1);
    }

    // ── Max file size constant ──

    #[test]
    fn test_max_search_file_size() {
        assert_eq!(MAX_SEARCH_FILE_SIZE, 10 * 1024 * 1024);
    }
}
