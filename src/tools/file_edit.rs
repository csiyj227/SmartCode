use async_trait::async_trait;
use serde_json::{json, Value};
use std::io::Write;
use crate::agent::context::ToolUseContext;
use crate::hooks::events::HookEvent;
use crate::hooks::executor::HookExecutor;
use crate::tools::r#trait::Tool;
use crate::tools::result::ToolResult;

pub struct FileEditTool;

/// 文件行尾风格
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LineEnding {
    /// Unix: \n
    Lf,
    /// Windows: \r\n
    CrLf,
    /// Classic Mac: \r
    Cr,
}

/// 检测文件内容的行尾风格
fn detect_line_ending(content: &str) -> LineEnding {
    let crlf_count = content.matches("\r\n").count();
    let lf_count = content.matches('\n').count().saturating_sub(crlf_count);
    let cr_count = content.matches('\r').count().saturating_sub(crlf_count);

    if crlf_count > lf_count && crlf_count > cr_count {
        LineEnding::CrLf
    } else if cr_count > lf_count {
        LineEnding::Cr
    } else {
        LineEnding::Lf
    }
}

/// 规范化行尾为 \n
fn normalize_line_endings(content: &str) -> String {
    content.replace("\r\n", "\n").replace('\r', "\n")
}

/// 将 \n 行尾转换回目标风格
fn restore_line_endings(content: &str, ending: LineEnding) -> String {
    match ending {
        LineEnding::Lf => content.to_string(),
        LineEnding::CrLf => content.replace('\n', "\r\n"),
        LineEnding::Cr => content.replace('\n', "\r"),
    }
}

/// UTF-16 LE 解码的辅助 trait
trait Utf16Decode {
    fn from_utf16le_lossy(bytes: &[u8]) -> String;
    fn from_utf16be_lossy(bytes: &[u8]) -> String;
}

impl Utf16Decode for String {
    fn from_utf16le_lossy(bytes: &[u8]) -> String {
        let u16s: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&u16s)
    }

    fn from_utf16be_lossy(bytes: &[u8]) -> String {
        let u16s: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&u16s)
    }
}

/// 计算文件内容的快速 hash（用于过期检测）
fn content_hash(content: &[u8]) -> u64 {
    // FNV-1a hash
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in content {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

/// 生成 unified diff 格式的差异
fn generate_unified_diff(old: &str, new: &str, path: &str) -> String {
    let old_lines: Vec<&str> = old.lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();

    let mut result = String::new();
    result.push_str(&format!("--- a/{}\n", path));
    result.push_str(&format!("+++ b/{}\n", path));

    // 简单的逐行 diff（找到第一个和最后一个不同的行）
    let max_len = old_lines.len().max(new_lines.len());
    let mut first_diff = None;
    let mut last_diff = 0;

    for i in 0..max_len {
        let old_line = old_lines.get(i);
        let new_line = new_lines.get(i);
        if old_line != new_line {
            if first_diff.is_none() {
                first_diff = Some(i);
            }
            last_diff = i;
        }
    }

    if let Some(start) = first_diff {
        // 显示上下文（前后 3 行）
        let ctx_start = start.saturating_sub(3);
        let ctx_end = (last_diff + 4).min(max_len);

        let old_end = ctx_end.min(old_lines.len());
        let new_end = ctx_end.min(new_lines.len());

        result.push_str(&format!(
            "@@ -{},{} +{},{} @@\n",
            ctx_start + 1,
            old_end - ctx_start,
            ctx_start + 1,
            new_end - ctx_start,
        ));

        for i in ctx_start..ctx_end {
            let old_line = old_lines.get(i);
            let new_line = new_lines.get(i);

            match (old_line, new_line) {
                (Some(o), Some(n)) if o == n => {
                    result.push_str(&format!(" {}\n", o));
                }
                (Some(o), Some(n)) => {
                    result.push_str(&format!("-{}\n", o));
                    result.push_str(&format!("+{}\n", n));
                }
                (Some(o), None) => {
                    result.push_str(&format!("-{}\n", o));
                }
                (None, Some(n)) => {
                    result.push_str(&format!("+{}\n", n));
                }
                (None, None) => {}
            }
        }
    }

    result
}

#[async_trait]
impl Tool for FileEditTool {
    fn name(&self) -> &str { "Edit" }
    fn aliases(&self) -> Vec<&str> { vec!["FileEdit"] }
    fn description(&self) -> &str { "Performs exact string replacements in files." }

    fn prompt(&self) -> String {
        r#"Performs exact string replacements in files.

Usage:
- You must use your Read tool at least once in the conversation before editing. This tool will error if you attempt an edit without reading the file.
- When editing text from Read tool output, ensure you preserve the exact indentation (tabs/spaces) as it appears AFTER the line number prefix. The line number prefix format is: spaces + line number + tab. Everything after that tab is the actual file content to match. Never include any part of the line number prefix in the old_string or new_string.
- ALWAYS prefer editing existing files in the codebase. NEVER write new files unless explicitly required.
- Only use emojis if the user explicitly requests it. Avoid adding emojis to files unless asked.
- The edit will FAIL if `old_string` is not unique in the file. Either provide a larger string with more surrounding context to make it unique or use `replace_all` to change every instance of `old_string`.
- Use `replace_all` for replacing and renaming strings across the file. This parameter is useful if you want to rename a variable for instance."#.to_string()
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "file_path": { "type": "string" },
                "old_string": { "type": "string" },
                "new_string": { "type": "string" },
                "replace_all": { "type": "boolean", "default": false }
            },
            "required": ["file_path", "old_string", "new_string"]
        })
    }

    fn max_result_size_chars(&self) -> usize { 100_000 }
    fn is_destructive(&self, _input: &Value) -> bool { false }

    async fn validate_input(
        &self,
        input: &Value,
        _context: &ToolUseContext,
    ) -> anyhow::Result<()> {
        if input.get("file_path").and_then(|v| v.as_str()).unwrap_or("").is_empty() {
            anyhow::bail!("'file_path' is required");
        }
        if !input.get("old_string").map_or(false, |v| v.is_string()) {
            anyhow::bail!("'old_string' is required");
        }
        if !input.get("new_string").map_or(false, |v| v.is_string()) {
            anyhow::bail!("'new_string' is required");
        }
        // old_string and new_string must differ
        if input["old_string"].as_str() == input["new_string"].as_str() {
            anyhow::bail!("'old_string' and 'new_string' must be different");
        }
        Ok(())
    }

    async fn call(&self, input: Value, context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let path = input["file_path"].as_str()
            .ok_or_else(|| anyhow::anyhow!("Missing 'file_path'"))?;
        let old = input["old_string"].as_str()
            .ok_or_else(|| anyhow::anyhow!("Missing 'old_string'"))?;
        let new = input["new_string"].as_str()
            .ok_or_else(|| anyhow::anyhow!("Missing 'new_string'"))?;
        let replace_all = input["replace_all"].as_bool().unwrap_or(false);

        // 路径安全检查（写操作）
        let validated = match super::file_security::FilePathValidator::validate(path, &context.cwd, true) {
            Ok(p) => p,
            Err(e) => return Ok(ToolResult::error(e)),
        };

        // 触发 BeforeFileEdit hook
        if let Some(ref hooks) = context.hooks {
            let blocked = HookExecutor::trigger(
                hooks,
                HookEvent::BeforeFileEdit,
                &json!({ "file_path": path }),
            ).await;
            if blocked {
                return Ok(ToolResult::error("Hook 阻断: BeforeFileEdit"));
            }
        }

        // 编辑前必须先读取过文件（防止盲改）
        if !context.has_read_file(path) {
            return Ok(ToolResult::error(format!(
                "文件 {} 尚未被读取。编辑前必须先使用 Read 工具读取文件内容。\n\
                 This edit will fail because the file has not been read yet. \
                 Use the Read tool first to read the file's contents.",
                path
            )));
        }

        // 检查文件是否在读取后被外部修改（过期检测）
        if context.is_file_stale(path) {
            return Ok(ToolResult::error(format!(
                "文件 {} 在上次读取后已被外部修改。请重新使用 Read 工具读取最新内容后再编辑。\n\
                 The file has been modified since it was last read. \
                 Please use the Read tool to get the latest content before editing.",
                path
            )));
        }

        // 读取原始字节（支持编码检测）
        let raw_bytes = tokio::fs::read(&validated).await?;

        // 检测编码并解码为 UTF-8
        // 首先尝试 BOM 检测
        let (content, encoding_name) = if raw_bytes.starts_with(&[0xFF, 0xFE]) {
            // UTF-16 LE
            #[allow(unstable_name_collisions)]
            let decoded = String::from_utf16le_lossy(&raw_bytes[2..]);
            (decoded, "UTF-16LE")
        } else if raw_bytes.starts_with(&[0xFE, 0xFF]) {
            // UTF-16 BE
            #[allow(unstable_name_collisions)]
            let decoded = String::from_utf16be_lossy(&raw_bytes[2..]);
            (decoded, "UTF-16BE")
        } else if raw_bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
            // UTF-8 with BOM
            (String::from_utf8_lossy(&raw_bytes[3..]).into_owned(), "UTF-8-BOM")
        } else {
            // 默认 UTF-8
            (String::from_utf8_lossy(&raw_bytes).into_owned(), "UTF-8")
        };

        // 检测行尾风格，以便写回时保持一致
        let line_ending = detect_line_ending(&content);

        // 计算原始内容 hash（用于更精确的过期检测）
        let _original_hash = content_hash(&raw_bytes);

        // old_string 和 new_string 不能相同
        if old == new {
            return Ok(ToolResult::error("old_string 和 new_string 相同，无需修改"));
        }

        // 检测并剥离行号前缀（模型可能从 Read 结果中复制了行号）
        let old_cleaned = strip_line_number_prefix(old);
        let new_cleaned = strip_line_number_prefix(new);
        let (old_effective, new_effective) = if old_cleaned != old && content.contains(&old_cleaned) && !content.contains(old) {
            // old_string 包含行号前缀，用剥离后的版本
            tracing::info!("检测到行号前缀，已自动剥离");
            (old_cleaned.as_str(), new_cleaned.as_str())
        } else {
            (old, new)
        };

        let count = content.matches(old_effective).count();

        if count == 0 {
            // 尝试规范化行尾后再匹配
            let normalized = normalize_line_endings(&content);
            let normalized_old = normalize_line_endings(old_effective);
            let norm_count = normalized.matches(&normalized_old).count();
            if norm_count > 0 {
                return Ok(ToolResult::error(format!(
                    "'old_string' 在 {} 中未找到。但规范化行尾后找到 {} 处匹配。\
                    文件使用 {:?} 行尾，请确保 old_string 的行尾匹配。",
                    path, norm_count, line_ending
                )));
            }
            return Ok(ToolResult::error(format!(
                "'old_string' 在 {} 中未找到。请确认内容和缩进是否完全匹配。", path
            )));
        }
        if count > 1 && !replace_all {
            // 显示重复出现的位置以帮助精确定位
            let positions: Vec<usize> = content.match_indices(old_effective)
                .map(|(pos, _)| content[..pos].lines().count() + 1)
                .collect();
            return Ok(ToolResult::error(format!(
                "找到 {} 处匹配（行 {:?}）。请提供更多上下文使其唯一，或使用 replace_all=true 替换全部。",
                count, positions
            )));
        }

        let new_content = if replace_all {
            content.replace(old_effective, new_effective)
        } else {
            content.replacen(old_effective, new_effective, 1)
        };

        // 如果原始文件使用 CRLF，确保写回时也使用 CRLF
        let write_content = if line_ending != LineEnding::Lf {
            restore_line_endings(&new_content, line_ending)
        } else {
            new_content.clone()
        };

        // Checkpoint: 编辑文件前备份当前内容（复刻 SmartCode 的 fileHistoryTrackEdit）
        if let Ok(mut cm) = context.checkpoint_manager.lock() {
            if let Err(e) = cm.track_file(&validated) {
                tracing::warn!("checkpoint track_file 失败: {}", e);
            }
        }

        // 原子写入：写入临时文件 → fsync → rename
        atomic_write(&validated, write_content.as_bytes()).await?;

        // 记录文件变更
        context.file_tracker.record_change(
            &validated,
            Some(&content),
            &new_content,
            crate::utils::file_tracker::ChangeType::Modified,
        );

        // 生成简要 diff 摘要
        let diff_summary = generate_diff_summary_brief(&content, &new_content, path);
        // 生成 unified diff（附在结果中方便审查）
        let unified_diff = generate_unified_diff(&content, &new_content, path);

        // 更新文件读取状态（编辑后视为已读取最新版本）
        context.record_file_read(path);

        // 触发 AfterFileEdit hook
        if let Some(ref hooks) = context.hooks {
            let _ = HookExecutor::trigger(
                hooks,
                HookEvent::AfterFileEdit,
                &json!({ "file_path": path, "replacements": count }),
            ).await;
        }

        // 格式化编码信息（仅非 UTF-8 时显示）
        let encoding_note = if encoding_name != "UTF-8" {
            format!(" [encoding: {}]", encoding_name)
        } else {
            String::new()
        };

        Ok(ToolResult::success(format!(
            "Replaced {} occurrence(s) in {}{}\n{}\n{}",
            count, path, encoding_note, diff_summary, unified_diff
        )))
    }
}

/// 原子写入：先写入临时文件，fsync 后 rename 覆盖目标文件
///
/// 防止写入过程中断导致文件损坏
async fn atomic_write(target: &std::path::Path, data: &[u8]) -> anyhow::Result<()> {
    let parent = target.parent()
        .ok_or_else(|| anyhow::anyhow!("无法获取父目录"))?;

    // 在同一目录创建临时文件（确保同一文件系统，rename 是原子的）
    let temp_path = parent.join(format!(
        ".smartcode-edit-{}.tmp",
        uuid::Uuid::new_v4().as_simple()
    ));

    // 同步写入+fsync（在 spawn_blocking 中执行）
    let temp_path_clone = temp_path.clone();
    let data_owned = data.to_vec();
    tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
        let mut file = std::fs::File::create(&temp_path_clone)?;
        file.write_all(&data_owned)?;
        file.sync_all()?; // fsync 确保数据落盘
        Ok(())
    }).await??;

    // 原子 rename
    tokio::fs::rename(&temp_path, target).await?;

    Ok(())
}

/// 检测并剥离 Read 工具输出的行号前缀
///
/// Read 输出格式: "     1\t实际内容"（空格 + 行号 + tab）
fn strip_line_number_prefix(s: &str) -> String {
    s.lines()
        .map(|line| {
            // 匹配 "空格* + 数字+ + tab" 前缀
            if let Some(tab_pos) = line.find('\t') {
                let prefix = &line[..tab_pos];
                if prefix.trim().chars().all(|c| c.is_ascii_digit()) && !prefix.is_empty() {
                    return &line[tab_pos + 1..];
                }
            }
            line
        })
        .collect::<Vec<_>>()
        .join("\n")
}

// ── Fuzzy line matching ──

/// Normalize a string for fuzzy comparison by collapsing whitespace.
///
/// Reduces all runs of whitespace to a single space, and trims leading/trailing.
pub fn normalize_whitespace(s: &str) -> String {
    let mut result = String::with_capacity(s.len());
    let mut prev_was_space = true; // treat start as space to trim leading
    for c in s.chars() {
        if c.is_whitespace() {
            if !prev_was_space {
                result.push(' ');
                prev_was_space = true;
            }
        } else {
            result.push(c);
            prev_was_space = false;
        }
    }
    // trim trailing space
    if result.ends_with(' ') {
        result.pop();
    }
    result
}

/// Attempt fuzzy matching of old_string in content.
///
/// Returns the byte range of the best match if whitespace-normalized
/// versions match. Returns None if no match found.
pub fn fuzzy_find_match(content: &str, old_string: &str) -> Option<(usize, usize)> {
    let normalized_old = normalize_whitespace(old_string);
    if normalized_old.is_empty() {
        return None;
    }

    // Try to find the old_string with normalized whitespace
    let old_lines: Vec<&str> = old_string.lines().collect();
    let content_lines: Vec<&str> = content.lines().collect();

    if old_lines.is_empty() || content_lines.is_empty() {
        return None;
    }

    let normalized_old_lines: Vec<String> = old_lines.iter()
        .map(|l| normalize_whitespace(l))
        .collect();

    // Sliding window search
    for i in 0..=content_lines.len().saturating_sub(old_lines.len()) {
        let window = &content_lines[i..i + old_lines.len()];
        let normalized_window: Vec<String> = window.iter()
            .map(|l| normalize_whitespace(l))
            .collect();

        if normalized_window == normalized_old_lines {
            // Calculate byte offsets
            let start_byte: usize = content_lines[..i]
                .iter()
                .map(|l| l.len() + 1) // +1 for newline
                .sum();
            let end_byte: usize = start_byte + window.iter()
                .enumerate()
                .map(|(j, l)| l.len() + if i + j + 1 < content_lines.len() { 1 } else { 0 })
                .sum::<usize>();
            return Some((start_byte, end_byte));
        }
    }

    None
}

// ── File snapshot for undo ──

/// A snapshot of a file before editing, enabling undo.
#[derive(Debug, Clone)]
pub struct FileSnapshot {
    /// File path
    pub path: String,
    /// Original content before edit
    pub content: Vec<u8>,
    /// Timestamp when snapshot was taken
    pub timestamp: std::time::SystemTime,
    /// Content hash for verification
    pub content_hash: u64,
}

impl FileSnapshot {
    /// Create a snapshot from file bytes
    pub fn new(path: &str, content: &[u8]) -> Self {
        Self {
            path: path.to_string(),
            content: content.to_vec(),
            timestamp: std::time::SystemTime::now(),
            content_hash: content_hash(content),
        }
    }

    /// Check if the file on disk still matches this snapshot
    pub fn is_current(&self, current_content: &[u8]) -> bool {
        content_hash(current_content) == self.content_hash
    }

    /// Get the age of this snapshot in seconds
    pub fn age_secs(&self) -> u64 {
        self.timestamp
            .elapsed()
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }
}

// ── Line number tracking ──

/// Describes which lines were affected by an edit
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditLineInfo {
    /// First line that changed (1-based)
    pub first_changed_line: usize,
    /// Last line that changed in the old content (1-based)
    pub last_old_line: usize,
    /// Last line that changed in the new content (1-based)
    pub last_new_line: usize,
    /// Net line count change
    pub line_delta: i64,
}

/// Compute which lines were affected by replacing old_string with new_string
pub fn compute_edit_lines(content: &str, old_string: &str, new_string: &str) -> Option<EditLineInfo> {
    let pos = content.find(old_string)?;
    let before = &content[..pos];
    let first_line = before.lines().count() + if before.is_empty() { 1 } else { 1 };

    let old_line_count = old_string.lines().count().max(1);
    let new_line_count = new_string.lines().count().max(1);

    Some(EditLineInfo {
        first_changed_line: first_line,
        last_old_line: first_line + old_line_count - 1,
        last_new_line: first_line + new_line_count - 1,
        line_delta: new_line_count as i64 - old_line_count as i64,
    })
}

// ── Indentation preservation ──

/// Detect the indentation of the first line of a string
pub fn detect_indentation(s: &str) -> &str {
    let first_line = s.lines().next().unwrap_or("");
    let trimmed = first_line.trim_start();
    &first_line[..first_line.len() - trimmed.len()]
}

/// Re-indent new_string to match the indentation of old_string.
///
/// Adjusts each line of new_string by the difference in indentation
/// between old_string and new_string's first lines.
pub fn reindent(old_string: &str, new_string: &str) -> String {
    let old_indent = detect_indentation(old_string);
    let new_indent = detect_indentation(new_string);

    if old_indent == new_indent {
        return new_string.to_string();
    }

    let new_lines: Vec<&str> = new_string.lines().collect();
    let mut result = String::new();

    for (i, line) in new_lines.iter().enumerate() {
        if i > 0 {
            result.push('\n');
        }
        if line.is_empty() {
            continue;
        }
        // Strip new_string's base indent, apply old_string's base indent
        if let Some(stripped) = line.strip_prefix(new_indent) {
            result.push_str(old_indent);
            result.push_str(stripped);
        } else {
            result.push_str(line);
        }
    }

    result
}

// ── Edit conflict detection ──

/// Check if a file has been modified since a given timestamp
pub fn file_modified_since(path: &std::path::Path, since: std::time::SystemTime) -> bool {
    match std::fs::metadata(path) {
        Ok(meta) => {
            if let Ok(modified) = meta.modified() {
                modified > since
            } else {
                false
            }
        }
        Err(_) => false,
    }
}

// ── Atomic write with temp file (enhanced) ──

/// Generate a unique temp file name for atomic writes
pub fn temp_file_name(target: &std::path::Path) -> std::path::PathBuf {
    let parent = target.parent().unwrap_or(std::path::Path::new("."));
    parent.join(format!(
        ".smartcode-edit-{}.tmp",
        uuid::Uuid::new_v4().as_simple()
    ))
}

/// 生成简要 diff 摘要（显示变更的行数和范围）
fn generate_diff_summary_brief(old: &str, new: &str, path: &str) -> String {
    let old_lines: Vec<&str> = old.lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();

    let old_count = old_lines.len();
    let new_count = new_lines.len();
    let diff = new_count as i64 - old_count as i64;

    let diff_indicator = if diff > 0 {
        format!("+{} 行", diff)
    } else if diff < 0 {
        format!("{} 行", diff)
    } else {
        "行数不变".to_string()
    };

    // 找到第一个不同的行
    let first_diff_line = old_lines.iter().zip(new_lines.iter())
        .position(|(a, b)| a != b)
        .unwrap_or(old_count.min(new_count));

    format!(
        "{}:{} ({})",
        path,
        first_diff_line + 1,
        diff_indicator
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_strip_line_number_prefix_basic() {
        let input = "     1\tfn main() {\n     2\t    println!(\"hello\");\n     3\t}";
        let result = strip_line_number_prefix(input);
        assert_eq!(result, "fn main() {\n    println!(\"hello\");\n}");
    }

    #[test]
    fn test_strip_line_number_prefix_no_prefix() {
        let input = "fn main() {\n    println!(\"hello\");\n}";
        let result = strip_line_number_prefix(input);
        assert_eq!(result, input);
    }

    #[test]
    fn test_strip_line_number_prefix_mixed() {
        // Only lines with digit-tab prefix get stripped
        let input = "     1\tline one\nno prefix here\n     3\tline three";
        let result = strip_line_number_prefix(input);
        assert_eq!(result, "line one\nno prefix here\nline three");
    }

    #[test]
    fn test_strip_line_number_prefix_empty() {
        assert_eq!(strip_line_number_prefix(""), "");
    }

    #[test]
    fn test_generate_diff_summary_added_lines() {
        let old = "line1\nline2";
        let new = "line1\nline2\nline3\nline4";
        let summary = generate_diff_summary_brief(old, new, "test.rs");
        assert!(summary.contains("+2 行"));
        assert!(summary.contains("test.rs:3"));
    }

    #[test]
    fn test_generate_diff_summary_removed_lines() {
        let old = "line1\nline2\nline3";
        let new = "line1";
        let summary = generate_diff_summary_brief(old, new, "test.rs");
        assert!(summary.contains("-2 行"));
    }

    #[test]
    fn test_generate_diff_summary_same_count() {
        let old = "line1\nline2";
        let new = "line1\nmodified";
        let summary = generate_diff_summary_brief(old, new, "test.rs");
        assert!(summary.contains("行数不变"));
        assert!(summary.contains("test.rs:2"));
    }

    #[test]
    fn test_generate_diff_summary_first_line_changed() {
        let old = "old first\nline2";
        let new = "new first\nline2";
        let summary = generate_diff_summary_brief(old, new, "file.rs");
        assert!(summary.contains("file.rs:1"));
    }

    #[test]
    fn test_tool_properties() {
        let tool = FileEditTool;
        assert_eq!(tool.name(), "Edit");
        assert_eq!(tool.aliases(), vec!["FileEdit"]);
        assert!(!tool.is_destructive(&json!({})));
    }

    #[test]
    fn test_input_schema() {
        let tool = FileEditTool;
        let schema = tool.input_schema();
        let required = schema["required"].as_array().unwrap();
        assert!(required.iter().any(|v| v == "file_path"));
        assert!(required.iter().any(|v| v == "old_string"));
        assert!(required.iter().any(|v| v == "new_string"));
    }

    // ── 行尾检测 ──

    #[test]
    fn test_detect_line_ending_lf() {
        assert_eq!(detect_line_ending("line1\nline2\nline3"), LineEnding::Lf);
    }

    #[test]
    fn test_detect_line_ending_crlf() {
        assert_eq!(detect_line_ending("line1\r\nline2\r\nline3"), LineEnding::CrLf);
    }

    #[test]
    fn test_detect_line_ending_cr() {
        assert_eq!(detect_line_ending("line1\rline2\rline3"), LineEnding::Cr);
    }

    #[test]
    fn test_detect_line_ending_mixed_prefers_majority() {
        // 2 CRLF, 1 LF → CRLF wins
        assert_eq!(detect_line_ending("a\r\nb\r\nc\n"), LineEnding::CrLf);
    }

    // ── 行尾转换 ──

    #[test]
    fn test_normalize_line_endings() {
        assert_eq!(normalize_line_endings("a\r\nb\r\nc"), "a\nb\nc");
        assert_eq!(normalize_line_endings("a\rb\rc"), "a\nb\nc");
        assert_eq!(normalize_line_endings("a\nb\nc"), "a\nb\nc");
    }

    #[test]
    fn test_restore_line_endings() {
        let content = "a\nb\nc";
        assert_eq!(restore_line_endings(content, LineEnding::CrLf), "a\r\nb\r\nc");
        assert_eq!(restore_line_endings(content, LineEnding::Cr), "a\rb\rc");
        assert_eq!(restore_line_endings(content, LineEnding::Lf), "a\nb\nc");
    }

    // ── 内容 hash ──

    #[test]
    fn test_content_hash_different() {
        let h1 = content_hash(b"hello world");
        let h2 = content_hash(b"hello world!");
        assert_ne!(h1, h2);
    }

    #[test]
    fn test_content_hash_same() {
        let h1 = content_hash(b"hello world");
        let h2 = content_hash(b"hello world");
        assert_eq!(h1, h2);
    }

    // ── Unified diff ──

    #[test]
    fn test_unified_diff_basic() {
        let old = "line1\nline2\nline3";
        let new = "line1\nmodified\nline3";
        let diff = generate_unified_diff(old, new, "test.rs");
        assert!(diff.contains("--- a/test.rs"));
        assert!(diff.contains("+++ b/test.rs"));
        assert!(diff.contains("-line2"));
        assert!(diff.contains("+modified"));
        assert!(diff.contains(" line1"));
    }

    #[test]
    fn test_unified_diff_added() {
        let old = "line1\nline2";
        let new = "line1\nline2\nline3";
        let diff = generate_unified_diff(old, new, "test.rs");
        assert!(diff.contains("+line3"));
    }

    #[test]
    fn test_unified_diff_no_change() {
        let content = "same\ncontent";
        let diff = generate_unified_diff(content, content, "test.rs");
        // No @@ hunk when nothing changed
        assert!(!diff.contains("@@"));
    }

    // ── UTF-16 解码 ──

    #[test]
    fn test_utf16le_decode() {
        let text = "Hello";
        let mut bytes: Vec<u8> = Vec::new();
        for c in text.encode_utf16() {
            bytes.extend_from_slice(&c.to_le_bytes());
        }
        let decoded = String::from_utf16le_lossy(&bytes);
        assert_eq!(decoded, "Hello");
    }

    #[test]
    fn test_utf16be_decode() {
        let text = "Hello";
        let mut bytes: Vec<u8> = Vec::new();
        for c in text.encode_utf16() {
            bytes.extend_from_slice(&c.to_be_bytes());
        }
        let decoded = String::from_utf16be_lossy(&bytes);
        assert_eq!(decoded, "Hello");
    }

    // ── Fuzzy whitespace matching ──

    #[test]
    fn test_normalize_whitespace_basic() {
        assert_eq!(normalize_whitespace("  hello   world  "), "hello world");
    }

    #[test]
    fn test_normalize_whitespace_tabs() {
        assert_eq!(normalize_whitespace("\thello\t\tworld"), "hello world");
    }

    #[test]
    fn test_normalize_whitespace_empty() {
        assert_eq!(normalize_whitespace(""), "");
        assert_eq!(normalize_whitespace("   "), "");
    }

    #[test]
    fn test_normalize_whitespace_no_change() {
        assert_eq!(normalize_whitespace("hello world"), "hello world");
    }

    #[test]
    fn test_fuzzy_find_match_exact() {
        let content = "fn main() {\n    println!(\"hello\");\n}";
        let old = "fn main() {\n    println!(\"hello\");\n}";
        let result = fuzzy_find_match(content, old);
        assert!(result.is_some());
    }

    #[test]
    fn test_fuzzy_find_match_whitespace_diff() {
        let content = "fn main() {\n    let x = 1;\n}";
        let old = "fn main() {\n  let x = 1;\n}";  // different indent
        let result = fuzzy_find_match(content, old);
        assert!(result.is_some());
    }

    #[test]
    fn test_fuzzy_find_match_no_match() {
        let content = "fn main() {\n    let x = 1;\n}";
        let old = "fn foo() {\n    let y = 2;\n}";
        let result = fuzzy_find_match(content, old);
        assert!(result.is_none());
    }

    #[test]
    fn test_fuzzy_find_match_empty() {
        assert!(fuzzy_find_match("content", "").is_none());
        assert!(fuzzy_find_match("", "search").is_none());
    }

    // ── File snapshot ──

    #[test]
    fn test_file_snapshot_new() {
        let snap = FileSnapshot::new("/test/file.rs", b"hello world");
        assert_eq!(snap.path, "/test/file.rs");
        assert_eq!(snap.content, b"hello world");
        assert!(snap.age_secs() < 2);
    }

    #[test]
    fn test_file_snapshot_is_current() {
        let snap = FileSnapshot::new("/test/file.rs", b"hello world");
        assert!(snap.is_current(b"hello world"));
        assert!(!snap.is_current(b"modified"));
    }

    // ── Edit line info ──

    #[test]
    fn test_compute_edit_lines_basic() {
        let content = "line1\nline2\nline3\nline4";
        let info = compute_edit_lines(content, "line2", "modified2").unwrap();
        assert_eq!(info.first_changed_line, 2);
        assert_eq!(info.last_old_line, 2);
        assert_eq!(info.last_new_line, 2);
        assert_eq!(info.line_delta, 0);
    }

    #[test]
    fn test_compute_edit_lines_add_lines() {
        let content = "line1\nline2\nline3";
        let info = compute_edit_lines(content, "line2", "line2a\nline2b\nline2c").unwrap();
        assert_eq!(info.first_changed_line, 2);
        assert_eq!(info.line_delta, 2); // added 2 lines
    }

    #[test]
    fn test_compute_edit_lines_remove_lines() {
        let content = "line1\nline2\nline3\nline4";
        let info = compute_edit_lines(content, "line2\nline3", "merged").unwrap();
        assert_eq!(info.first_changed_line, 2);
        assert_eq!(info.line_delta, -1); // removed 1 line
    }

    #[test]
    fn test_compute_edit_lines_not_found() {
        let content = "line1\nline2";
        assert!(compute_edit_lines(content, "xyz", "abc").is_none());
    }

    // ── Indentation ──

    #[test]
    fn test_detect_indentation_spaces() {
        assert_eq!(detect_indentation("    hello"), "    ");
    }

    #[test]
    fn test_detect_indentation_tabs() {
        assert_eq!(detect_indentation("\t\thello"), "\t\t");
    }

    #[test]
    fn test_detect_indentation_no_indent() {
        assert_eq!(detect_indentation("hello"), "");
    }

    #[test]
    fn test_detect_indentation_empty() {
        assert_eq!(detect_indentation(""), "");
    }

    #[test]
    fn test_reindent_basic() {
        let old = "    fn foo() {\n        bar();\n    }";
        let new = "fn foo() {\n    baz();\n}";
        let result = reindent(old, new);
        assert!(result.starts_with("    fn foo()"));
        assert!(result.contains("        baz()"));
    }

    #[test]
    fn test_reindent_same_indent() {
        let old = "    hello";
        let new = "    world";
        assert_eq!(reindent(old, new), "    world");
    }

    // ── Conflict detection ──

    #[test]
    fn test_file_modified_since_nonexistent() {
        assert!(!file_modified_since(
            std::path::Path::new("/nonexistent"),
            std::time::SystemTime::now()
        ));
    }

    #[test]
    fn test_file_modified_since_existing() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(tmp.path(), "content").unwrap();
        let past = std::time::SystemTime::UNIX_EPOCH;
        assert!(file_modified_since(tmp.path(), past));
    }

    // ── Temp file name ──

    #[test]
    fn test_temp_file_name() {
        let target = std::path::Path::new("/tmp/test.rs");
        let tmp = temp_file_name(target);
        assert!(tmp.to_string_lossy().contains(".smartcode-edit-"));
        assert!(tmp.to_string_lossy().ends_with(".tmp"));
        assert!(tmp.parent().unwrap().to_string_lossy() == "/tmp");
    }

    #[test]
    fn test_temp_file_name_unique() {
        let target = std::path::Path::new("/tmp/test.rs");
        let a = temp_file_name(target);
        let b = temp_file_name(target);
        assert_ne!(a, b);
    }
}
