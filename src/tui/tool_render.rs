//! SmartCode 风格的工具调用富渲染
//!
//! 提供 ToolCall header (⏺ icon) 和 ToolResult (⎿ connector) 的渲染函数，
//! 包括结构化 diff 显示（带行号 gutter）。

use ratatui::prelude::*;
use ratatui::style::{Color, Modifier, Style};
use serde_json::Value;

use super::theme::Theme;

/// Spinner frames for tool call animation
const SPINNER_FRAMES: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

/// 渐变色序列 — 青紫呼吸效果
const SPINNER_COLORS: &[(u8, u8, u8)] = &[
    (80, 200, 255),   // 亮青
    (100, 180, 255),  // 青蓝
    (130, 160, 255),  // 蓝紫
    (160, 140, 255),  // 紫
    (180, 130, 240),  // 亮紫
    (160, 140, 255),  // 紫
    (130, 160, 255),  // 蓝紫
    (100, 180, 255),  // 青蓝
];

/// 渲染工具调用 header — SmartCode 风格
///
/// 格式: `  ⏺ Update src/tui/app.rs` (Edit)
///        `  ⏺ Bash` + `    $ command` (Bash)
pub fn render_tool_call_header<'a>(
    tool_name: &str,
    raw_input: Option<&Value>,
    streaming: bool,
    spinner_frame: usize,
    _theme: &Theme,
) -> Vec<Line<'a>> {
    let icon = if streaming {
        SPINNER_FRAMES[spinner_frame % SPINNER_FRAMES.len()]
    } else {
        "\u{23fa}"  // ⏺
    };

    let icon_color = if streaming {
        let (r, g, b) = SPINNER_COLORS[spinner_frame % SPINNER_COLORS.len()];
        Color::Rgb(r, g, b)
    } else {
        Color::Rgb(100, 100, 100)
    };

    let (display_name, detail) = tool_facing_name_and_detail(tool_name, raw_input);

    let mut lines = Vec::new();

    // Main header line: `  ⏺ DisplayName detail`
    let mut spans = vec![
        Span::styled(format!("  {} ", icon), Style::default().fg(icon_color)),
        Span::styled(
            format!("{} ", display_name),
            Style::default().fg(Color::White).add_modifier(Modifier::BOLD),
        ),
    ];
    if let Some(ref d) = detail {
        spans.push(Span::styled(d.clone(), Style::default().fg(Color::DarkGray)));
    }
    lines.push(Line::from(spans));

    // Bash: show command on next line
    if tool_name == "Bash" {
        if let Some(cmd) = raw_input.and_then(|v| v.get("command")).and_then(|v| v.as_str()) {
            let truncated = safe_truncate(cmd, 120);
            lines.push(Line::from(Span::styled(
                format!("    $ {}", truncated),
                Style::default().fg(Color::DarkGray),
            )));
        }
    }

    lines
}

/// 渲染工具结果 — SmartCode 风格
///
/// 格式: `  ⎿  Added 12 lines, removed 3 lines` (Edit)
///        `  ⎿  output preview...` (Bash)
pub fn render_tool_result<'a>(
    tool_name: &str,
    summary: &str,
    raw_result: Option<&str>,
    is_error: bool,
    duration_ms: Option<u64>,
    collapsed: bool,
    theme: &Theme,
    _area_width: u16,
) -> Vec<Line<'a>> {
    let mut lines = Vec::new();

    let connector_style = Style::default().fg(Color::DarkGray);
    let connector = "  \u{23bf}  "; // ⎿ + spacing

    if is_error {
        // Error: red message
        let err_msg = raw_result
            .and_then(|r| r.lines().next())
            .unwrap_or(summary);
        let truncated = safe_truncate(err_msg, 100);
        let mut spans = vec![
            Span::styled(connector, connector_style),
            Span::styled(format!("Error: {}", truncated), Style::default().fg(Color::Red)),
        ];
        if let Some(ms) = duration_ms {
            spans.push(Span::styled(
                format!(" ({})", format_duration(ms)),
                Style::default().fg(Color::DarkGray),
            ));
        }
        lines.push(Line::from(spans));
        return lines;
    }

    // Summary line
    let result_summary = build_result_summary(tool_name, summary, raw_result);
    let mut spans = vec![
        Span::styled(connector, connector_style),
        Span::styled(result_summary, theme.tool_output),
    ];
    if let Some(ms) = duration_ms {
        spans.push(Span::styled(
            format!(" ({})", format_duration(ms)),
            Style::default().fg(Color::DarkGray),
        ));
    }
    lines.push(Line::from(spans));

    // Collapsed? Show nothing more
    if collapsed {
        if let Some(raw) = raw_result {
            let total = raw.lines().count();
            if total > 0 {
                lines.push(Line::from(Span::styled(
                    format!("      {} lines (collapsed)", total),
                    Style::default().fg(Color::DarkGray),
                )));
            }
        }
        return lines;
    }

    // Structured diff for Edit/Write/Patch tools
    let is_diff_tool = matches!(tool_name, "Edit" | "edit" | "Write" | "write" | "Patch" | "patch");
    if is_diff_tool {
        if let Some(raw) = raw_result {
            let diff_lines = render_structured_diff(raw, theme);
            if !diff_lines.is_empty() {
                lines.extend(diff_lines);
                return lines;
            }
        }
    }

    // Bash: show output preview
    if tool_name == "Bash" {
        if let Some(raw) = raw_result {
            let output_lines: Vec<&str> = raw.lines().collect();
            let max_preview = 5;
            for (i, line_text) in output_lines.iter().enumerate() {
                if i >= max_preview {
                    lines.push(Line::from(Span::styled(
                        format!("      ... {} more lines", output_lines.len() - max_preview),
                        Style::default().fg(Color::DarkGray),
                    )));
                    break;
                }
                lines.push(Line::from(Span::styled(
                    format!("      {}", line_text),
                    theme.tool_output,
                )));
            }
        }
    }

    lines
}

/// 结构化 diff 渲染 — 带行号 gutter
///
/// 输出格式:
/// ```text
///      42       existing_line
///      43 +     new_added_line
///      44 +     another_new_line
///         ...
///     102 -     old_removed_line
/// ```
fn render_structured_diff<'a>(raw: &str, theme: &Theme) -> Vec<Line<'a>> {
    let mut lines = Vec::new();
    let mut hunks: Vec<DiffHunkData> = Vec::new();
    let mut current_hunk: Option<DiffHunkData> = None;

    // Parse unified diff
    for line_text in raw.lines() {
        if line_text.starts_with("@@") {
            // Parse hunk header
            if let Some(hunk) = current_hunk.take() {
                hunks.push(hunk);
            }
            if let Some((old_start, _, new_start, _)) = parse_hunk_header(line_text) {
                current_hunk = Some(DiffHunkData {
                    old_line: old_start,
                    new_line: new_start,
                    lines: Vec::new(),
                });
            }
            continue;
        }

        if line_text.starts_with("--- ") || line_text.starts_with("+++ ") || line_text.starts_with("diff ") {
            // Skip diff/file headers
            continue;
        }

        if let Some(ref mut hunk) = current_hunk {
            if line_text.starts_with('+') {
                hunk.lines.push(DiffLineData {
                    kind: DiffLineType::Added,
                    content: line_text[1..].to_string(),
                    line_num: hunk.new_line,
                });
                hunk.new_line += 1;
            } else if line_text.starts_with('-') {
                hunk.lines.push(DiffLineData {
                    kind: DiffLineType::Removed,
                    content: line_text[1..].to_string(),
                    line_num: hunk.old_line,
                });
                hunk.old_line += 1;
            } else {
                // Context line (may start with ' ' or have no prefix)
                let content = line_text.strip_prefix(' ').unwrap_or(line_text);
                hunk.lines.push(DiffLineData {
                    kind: DiffLineType::Context,
                    content: content.to_string(),
                    line_num: hunk.new_line,
                });
                hunk.old_line += 1;
                hunk.new_line += 1;
            }
        }
    }

    if let Some(hunk) = current_hunk.take() {
        hunks.push(hunk);
    }

    // If no hunks parsed (not a unified diff), try simple +/- line parsing
    if hunks.is_empty() {
        return render_simple_diff(raw, theme);
    }

    // Compute max line number for gutter width
    let max_line_num = hunks.iter()
        .flat_map(|h| h.lines.iter())
        .map(|l| l.line_num)
        .max()
        .unwrap_or(0);
    let gutter_width = max_line_num.to_string().len();

    // Render hunks
    let max_display_lines = 50;
    let mut displayed = 0;
    let total_lines: usize = hunks.iter().map(|h| h.lines.len()).sum();

    for (hunk_idx, hunk) in hunks.iter().enumerate() {
        // Hunk separator
        if hunk_idx > 0 {
            lines.push(Line::from(Span::styled(
                format!("    {:>width$}   ...", "", width = gutter_width),
                Style::default().fg(Color::DarkGray),
            )));
            displayed += 1;
        }

        for dl in &hunk.lines {
            if displayed >= max_display_lines {
                let remaining = total_lines - displayed;
                if remaining > 0 {
                    lines.push(Line::from(Span::styled(
                        format!("      ... {} more lines", remaining),
                        Style::default().fg(Color::DarkGray),
                    )));
                }
                return lines;
            }

            let (marker, marker_style, content_style) = match dl.kind {
                DiffLineType::Added => (
                    "+",
                    Style::default().fg(Color::Green),
                    theme.diff_added,
                ),
                DiffLineType::Removed => (
                    "-",
                    Style::default().fg(Color::Red),
                    theme.diff_removed,
                ),
                DiffLineType::Context => (
                    " ",
                    Style::default().fg(Color::DarkGray),
                    theme.tool_output,
                ),
            };

            let line_num_str = format!("{:>width$}", dl.line_num, width = gutter_width);
            let spans = vec![
                Span::styled(
                    format!("    {} ", line_num_str),
                    Style::default().fg(Color::DarkGray),
                ),
                Span::styled(format!("{} ", marker), marker_style),
                Span::styled(format!("    {}", dl.content), content_style),
            ];
            lines.push(Line::from(spans));
            displayed += 1;
        }
    }

    lines
}

/// Render simple +/- diff without hunk headers (fallback)
fn render_simple_diff<'a>(raw: &str, theme: &Theme) -> Vec<Line<'a>> {
    let mut lines = Vec::new();
    let max_display = 30;
    let total = raw.lines().count();

    for (i, line_text) in raw.lines().enumerate() {
        if i >= max_display {
            lines.push(Line::from(Span::styled(
                format!("      ... {} more lines", total - max_display),
                Style::default().fg(Color::DarkGray),
            )));
            break;
        }

        let (marker, style) = if line_text.starts_with('+') {
            ("+", theme.diff_added)
        } else if line_text.starts_with('-') {
            ("-", theme.diff_removed)
        } else {
            (" ", theme.tool_output)
        };

        let content = if line_text.starts_with('+') || line_text.starts_with('-') {
            &line_text[1..]
        } else {
            line_text
        };

        lines.push(Line::from(vec![
            Span::styled(
                format!("    {} ", marker),
                if marker == "+" {
                    Style::default().fg(Color::Green)
                } else if marker == "-" {
                    Style::default().fg(Color::Red)
                } else {
                    Style::default().fg(Color::DarkGray)
                },
            ),
            Span::styled(format!("    {}", content), style),
        ]));
    }

    lines
}

// ── Helper types ──

struct DiffHunkData {
    old_line: usize,
    new_line: usize,
    lines: Vec<DiffLineData>,
}

struct DiffLineData {
    kind: DiffLineType,
    content: String,
    line_num: usize,
}

#[derive(Clone, Copy)]
enum DiffLineType {
    Added,
    Removed,
    Context,
}

// ── Helper functions ──

/// Map tool_name to SmartCode-style display name and detail string
fn tool_facing_name_and_detail(tool_name: &str, raw_input: Option<&Value>) -> (String, Option<String>) {
    match tool_name {
        "Edit" | "edit" => {
            let path = raw_input
                .and_then(|v| v.get("file_path"))
                .and_then(|v| v.as_str())
                .map(|p| shorten_path(p))
                .unwrap_or_default();
            ("Update".to_string(), if path.is_empty() { None } else { Some(path) })
        }
        "Write" | "write" => {
            let path = raw_input
                .and_then(|v| v.get("file_path"))
                .and_then(|v| v.as_str())
                .map(|p| shorten_path(p))
                .unwrap_or_default();
            ("Create".to_string(), if path.is_empty() { None } else { Some(path) })
        }
        "Read" | "read" => {
            let path = raw_input
                .and_then(|v| v.get("file_path"))
                .and_then(|v| v.as_str())
                .map(|p| shorten_path(p))
                .unwrap_or_default();
            let mut detail = path;
            if let Some(offset) = raw_input.and_then(|v| v.get("offset")).and_then(|v| v.as_u64()) {
                if let Some(limit) = raw_input.and_then(|v| v.get("limit")).and_then(|v| v.as_u64()) {
                    detail = format!("{} (lines {}-{})", detail, offset, offset + limit);
                }
            }
            ("Read".to_string(), if detail.is_empty() { None } else { Some(detail) })
        }
        "Bash" => {
            // Detail shown on next line, not in header
            ("Bash".to_string(), None)
        }
        "Grep" | "grep" => {
            let pattern = raw_input
                .and_then(|v| v.get("pattern"))
                .and_then(|v| v.as_str())
                .unwrap_or("?");
            let path = raw_input
                .and_then(|v| v.get("path"))
                .and_then(|v| v.as_str());
            let detail = match path {
                Some(p) => format!("/{}/  in {}", safe_truncate(pattern, 40), shorten_path(p)),
                None => format!("/{}/", safe_truncate(pattern, 60)),
            };
            ("Search".to_string(), Some(detail))
        }
        "Glob" | "glob" => {
            let pattern = raw_input
                .and_then(|v| v.get("pattern"))
                .and_then(|v| v.as_str())
                .unwrap_or("?");
            let path = raw_input
                .and_then(|v| v.get("path"))
                .and_then(|v| v.as_str());
            let detail = match path {
                Some(p) => format!("{} in {}", pattern, shorten_path(p)),
                None => pattern.to_string(),
            };
            ("List".to_string(), Some(detail))
        }
        "Agent" | "agent" => {
            let desc = raw_input
                .and_then(|v| v.get("description"))
                .and_then(|v| v.as_str())
                .unwrap_or("sub-agent");
            ("Agent".to_string(), Some(safe_truncate(desc, 60).to_string()))
        }
        _ => {
            (tool_name.to_string(), None)
        }
    }
}

/// Build result summary line for the ⎿ connector
fn build_result_summary(tool_name: &str, summary: &str, raw_result: Option<&str>) -> String {
    match tool_name {
        "Edit" | "edit" | "Patch" | "patch" => {
            // Count added/removed from raw result
            if let Some(raw) = raw_result {
                let added = raw.lines().filter(|l| l.starts_with('+')).count();
                let removed = raw.lines().filter(|l| l.starts_with('-')).count();
                if added > 0 || removed > 0 {
                    let mut parts = Vec::new();
                    if added > 0 {
                        parts.push(format!("Added {} lines", added));
                    }
                    if removed > 0 {
                        parts.push(format!("removed {} lines", removed));
                    }
                    return parts.join(", ");
                }
            }
            summary.to_string()
        }
        "Write" | "write" => {
            if let Some(raw) = raw_result {
                let line_count = raw.lines().count();
                if line_count > 0 {
                    return format!("Wrote {} lines", line_count);
                }
            }
            summary.to_string()
        }
        "Read" | "read" => {
            if let Some(raw) = raw_result {
                let line_count = raw.lines().count();
                return format!("{} lines", line_count);
            }
            summary.to_string()
        }
        "Grep" | "grep" => {
            if let Some(raw) = raw_result {
                let total_lines = raw.lines().count();
                // Rough count: each file appears as a path line
                return format!("Found {} results", total_lines);
            }
            summary.to_string()
        }
        "Glob" | "glob" => {
            if let Some(raw) = raw_result {
                let file_count = raw.lines().count();
                return format!("Found {} files", file_count);
            }
            summary.to_string()
        }
        _ => summary.to_string(),
    }
}

/// Parse @@ -old_start,old_count +new_start,new_count @@ header
fn parse_hunk_header(line: &str) -> Option<(usize, usize, usize, usize)> {
    let line = line.trim();
    if !line.starts_with("@@") {
        return None;
    }
    // Find the range specs between @@ markers
    let inner_end = line[2..].find("@@")?;
    let inner = line[2..2 + inner_end].trim();

    let parts: Vec<&str> = inner.split_whitespace().collect();
    if parts.len() < 2 {
        return None;
    }

    let old_part = parts[0].strip_prefix('-')?;
    let new_part = parts[1].strip_prefix('+')?;

    let (old_start, old_count) = parse_range(old_part)?;
    let (new_start, new_count) = parse_range(new_part)?;

    Some((old_start, old_count, new_start, new_count))
}

fn parse_range(s: &str) -> Option<(usize, usize)> {
    if let Some((start, count)) = s.split_once(',') {
        Some((start.parse().ok()?, count.parse().ok()?))
    } else {
        Some((s.parse().ok()?, 1))
    }
}

fn format_duration(ms: u64) -> String {
    if ms < 1000 {
        format!("{}ms", ms)
    } else if ms < 60_000 {
        format!("{:.1}s", ms as f64 / 1000.0)
    } else {
        let secs = ms / 1000;
        let mins = secs / 60;
        let remaining = secs % 60;
        format!("{}m {}s", mins, remaining)
    }
}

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

    #[test]
    fn test_tool_facing_name_edit() {
        let input = serde_json::json!({"file_path": "/Users/test/project/src/main.rs"});
        let (name, detail) = tool_facing_name_and_detail("Edit", Some(&input));
        assert_eq!(name, "Update");
        assert!(detail.unwrap().contains("main.rs"));
    }

    #[test]
    fn test_tool_facing_name_bash() {
        let (name, detail) = tool_facing_name_and_detail("Bash", None);
        assert_eq!(name, "Bash");
        assert!(detail.is_none());
    }

    #[test]
    fn test_tool_facing_name_grep() {
        let input = serde_json::json!({"pattern": "fn main", "path": "/tmp"});
        let (name, detail) = tool_facing_name_and_detail("Grep", Some(&input));
        assert_eq!(name, "Search");
        assert!(detail.unwrap().contains("fn main"));
    }

    #[test]
    fn test_build_result_summary_edit() {
        let raw = "+new line 1\n+new line 2\n-old line\n context\n";
        let result = build_result_summary("Edit", "", Some(raw));
        assert!(result.contains("Added 2 lines"));
        assert!(result.contains("removed 1 lines"));
    }

    #[test]
    fn test_build_result_summary_read() {
        let raw = "line 1\nline 2\nline 3\n";
        let result = build_result_summary("Read", "", Some(raw));
        assert_eq!(result, "3 lines");
    }

    #[test]
    fn test_parse_hunk_header() {
        let result = parse_hunk_header("@@ -10,5 +12,8 @@ fn main");
        assert_eq!(result, Some((10, 5, 12, 8)));
    }

    #[test]
    fn test_parse_hunk_header_single_line() {
        let result = parse_hunk_header("@@ -1 +1,3 @@");
        assert_eq!(result, Some((1, 1, 1, 3)));
    }

    #[test]
    fn test_render_tool_call_header_edit() {
        let theme = Theme::dark();
        let input = serde_json::json!({"file_path": "src/main.rs"});
        let lines = render_tool_call_header("Edit", Some(&input), false, 0, &theme);
        assert!(!lines.is_empty());
        // Should contain "Update" and "src/main.rs"
        let text: String = lines[0].spans.iter().map(|s| s.content.to_string()).collect();
        assert!(text.contains("Update"));
        assert!(text.contains("src/main.rs"));
    }

    #[test]
    fn test_render_tool_call_header_bash() {
        let theme = Theme::dark();
        let input = serde_json::json!({"command": "ls -la"});
        let lines = render_tool_call_header("Bash", Some(&input), false, 0, &theme);
        assert!(lines.len() >= 2); // header + command line
        let cmd_text: String = lines[1].spans.iter().map(|s| s.content.to_string()).collect();
        assert!(cmd_text.contains("$ ls -la"));
    }

    #[test]
    fn test_render_tool_result_error() {
        let theme = Theme::dark();
        let lines = render_tool_result("Bash", "Error: not found", Some("command not found: xyz"), true, Some(100), false, &theme, 80);
        assert!(!lines.is_empty());
        let text: String = lines[0].spans.iter().map(|s| s.content.to_string()).collect();
        assert!(text.contains("Error"));
    }

    #[test]
    fn test_render_structured_diff() {
        let theme = Theme::dark();
        let raw = "@@ -10,3 +10,5 @@ fn main\n context before\n+new line 1\n+new line 2\n context after\n";
        let lines = render_structured_diff(raw, &theme);
        assert!(!lines.is_empty());
        // Should have line numbers
        let all_text: String = lines.iter()
            .flat_map(|l| l.spans.iter())
            .map(|s| s.content.to_string())
            .collect();
        assert!(all_text.contains("10"));
        assert!(all_text.contains("+"));
    }

    #[test]
    fn test_format_duration() {
        assert_eq!(format_duration(500), "500ms");
        assert_eq!(format_duration(1500), "1.5s");
        assert_eq!(format_duration(90000), "1m 30s");
    }

    #[test]
    fn test_shorten_path() {
        assert_eq!(shorten_path("src/main.rs"), "src/main.rs");
        let result = shorten_path("/Users/test/project/deep/nested/src/main.rs");
        assert!(result.starts_with("..."));
        assert!(result.contains("main.rs"));
    }
}
