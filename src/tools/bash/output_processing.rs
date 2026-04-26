//! Bash 输出处理
//!
//! 处理命令输出的截断、编码检测、二进制检测。

/// 输出处理配置
#[derive(Debug, Clone)]
pub struct OutputConfig {
    /// 最大输出字节数
    pub max_bytes: usize,
    /// 最大行数
    pub max_lines: usize,
    /// 是否截断
    pub truncate: bool,
}

impl Default for OutputConfig {
    fn default() -> Self {
        Self {
            max_bytes: 512 * 1024, // 512KB
            max_lines: 2000,
            truncate: true,
        }
    }
}

/// 处理后的输出
#[derive(Debug)]
pub struct ProcessedOutput {
    /// 处理后的内容
    pub content: String,
    /// 是否被截断
    pub was_truncated: bool,
    /// 原始字节数
    pub original_bytes: usize,
    /// 原始行数
    pub original_lines: usize,
    /// 是否为二进制内容
    pub is_binary: bool,
}

/// 处理命令输出
pub fn process_output(raw: &[u8], config: &OutputConfig) -> ProcessedOutput {
    let original_bytes = raw.len();

    // 检测二进制
    if is_binary(raw) {
        return ProcessedOutput {
            content: format!("[二进制输出, {} 字节]", original_bytes),
            was_truncated: false,
            original_bytes,
            original_lines: 0,
            is_binary: true,
        };
    }

    let text = String::from_utf8_lossy(raw).to_string();
    let original_lines = text.lines().count();

    if !config.truncate {
        return ProcessedOutput {
            content: text,
            was_truncated: false,
            original_bytes,
            original_lines,
            is_binary: false,
        };
    }

    let mut truncated = false;
    let mut result = text;

    // 按字节截断
    if result.len() > config.max_bytes {
        let half = config.max_bytes / 2;

        // 确保在 UTF-8 字符边界截断
        let first_end = find_char_boundary(&result, half);
        let last_start = find_char_boundary_rev(&result, result.len() - half);

        let first = &result[..first_end];
        let last = &result[last_start..];
        result = format!(
            "{}\n\n... [已截断 {} 字节] ...\n\n{}",
            first,
            original_bytes - config.max_bytes,
            last
        );
        truncated = true;
    }

    // 按行截断
    let lines: Vec<&str> = result.lines().collect();
    if lines.len() > config.max_lines {
        let keep_start = config.max_lines / 2;
        let keep_end = config.max_lines / 2;
        let skipped = lines.len() - config.max_lines;

        let mut new_result = String::new();
        for line in &lines[..keep_start] {
            new_result.push_str(line);
            new_result.push('\n');
        }
        new_result.push_str(&format!("\n... [已省略 {} 行] ...\n\n", skipped));
        for line in &lines[lines.len() - keep_end..] {
            new_result.push_str(line);
            new_result.push('\n');
        }
        result = new_result;
        truncated = true;
    }

    ProcessedOutput {
        content: result,
        was_truncated: truncated,
        original_bytes,
        original_lines,
        is_binary: false,
    }
}

/// 向前查找 UTF-8 字符边界
fn find_char_boundary(s: &str, index: usize) -> usize {
    if index >= s.len() {
        return s.len();
    }
    let mut i = index;
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// 向后查找 UTF-8 字符边界
fn find_char_boundary_rev(s: &str, index: usize) -> usize {
    if index >= s.len() {
        return s.len();
    }
    let mut i = index;
    while i < s.len() && !s.is_char_boundary(i) {
        i += 1;
    }
    i
}

/// 检测是否为二进制内容
///
/// 检查前 512 字节中的空字节比例
pub fn is_binary(data: &[u8]) -> bool {
    if data.is_empty() {
        return false;
    }
    let check_len = data.len().min(512);
    let null_count = data[..check_len].iter().filter(|&&b| b == 0).count();
    null_count > check_len / 8
}

/// 检测输出编码
pub fn detect_encoding(data: &[u8]) -> &'static str {
    if data.is_empty() {
        return "utf-8";
    }

    // UTF-8 BOM
    if data.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return "utf-8-bom";
    }
    // UTF-16 LE BOM
    if data.starts_with(&[0xFF, 0xFE]) {
        return "utf-16-le";
    }
    // UTF-16 BE BOM
    if data.starts_with(&[0xFE, 0xFF]) {
        return "utf-16-be";
    }

    // 尝试 UTF-8 解码
    if std::str::from_utf8(data).is_ok() {
        return "utf-8";
    }

    "unknown"
}

/// 移除 ANSI 转义序列
///
/// 不依赖 regex crate，手动解析 ANSI 转义序列
pub fn strip_ansi(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        if bytes[i] == 0x1b {
            // ESC 字符
            if i + 1 < len {
                match bytes[i + 1] {
                    b'[' => {
                        // CSI 序列: ESC [ ... 终止字符(0x40-0x7E)
                        i += 2;
                        while i < len && !(0x40..=0x7E).contains(&bytes[i]) {
                            i += 1;
                        }
                        if i < len {
                            i += 1; // 跳过终止字符
                        }
                        continue;
                    }
                    b']' => {
                        // OSC 序列: ESC ] ... BEL(0x07) 或 ST(ESC \)
                        i += 2;
                        while i < len {
                            if bytes[i] == 0x07 {
                                i += 1;
                                break;
                            }
                            if bytes[i] == 0x1b && i + 1 < len && bytes[i + 1] == b'\\' {
                                i += 2;
                                break;
                            }
                            i += 1;
                        }
                        continue;
                    }
                    _ => {
                        // 其他 ESC 序列（单字符）
                        i += 2;
                        continue;
                    }
                }
            }
        }

        // 普通字符，直接追加
        // 确保正确处理 UTF-8 多字节字符
        if let Some(ch) = text[i..].chars().next() {
            result.push(ch);
            i += ch.len_utf8();
        } else {
            i += 1;
        }
    }

    result
}

/// 压缩连续空行
pub fn collapse_blank_lines(text: &str, max_consecutive: usize) -> String {
    let mut result = String::with_capacity(text.len());
    let mut blank_count = 0;

    for line in text.lines() {
        if line.trim().is_empty() {
            blank_count += 1;
            if blank_count <= max_consecutive {
                result.push('\n');
            }
        } else {
            blank_count = 0;
            result.push_str(line);
            result.push('\n');
        }
    }

    result
}

/// 计算文本的行数（不分配新内存）
pub fn count_lines(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
    let mut count = 0;
    for byte in text.bytes() {
        if byte == b'\n' {
            count += 1;
        }
    }
    // 如果最后一行没有换行符，也算一行
    if !text.ends_with('\n') {
        count += 1;
    }
    count
}

/// 按 head + tail 模式截断文本
///
/// 保留前 `head_lines` 行和后 `tail_lines` 行，中间用截断标记替代。
/// 如果总行数不超过 head_lines + tail_lines，则原样返回。
pub fn truncate_head_tail(text: &str, head_lines: usize, tail_lines: usize) -> (String, bool) {
    let lines: Vec<&str> = text.lines().collect();
    let total = lines.len();
    if total <= head_lines + tail_lines {
        return (text.to_string(), false);
    }
    let skipped = total - head_lines - tail_lines;
    let mut result = String::with_capacity(text.len() / 2);
    for line in &lines[..head_lines] {
        result.push_str(line);
        result.push('\n');
    }
    result.push_str(&format!("\n... [truncated {} lines] ...\n\n", skipped));
    for line in &lines[total - tail_lines..] {
        result.push_str(line);
        result.push('\n');
    }
    (result, true)
}

/// 检测内容是否可能包含二进制数据（含字节统计）
///
/// 返回 (is_binary, null_byte_count, check_len)
pub fn detect_binary_detailed(data: &[u8]) -> (bool, usize, usize) {
    if data.is_empty() {
        return (false, 0, 0);
    }
    let check_len = data.len().min(512);
    let null_count = data[..check_len].iter().filter(|&&b| b == 0).count();
    (null_count > check_len / 8, null_count, check_len)
}

/// 检测输出是否包含常见的非文本控制字符
///
/// 与 is_binary 不同，这里检查的是除了常见空白符以外的控制字符
pub fn has_control_chars(text: &str) -> bool {
    text.bytes().any(|b| {
        b < 0x20
            && b != b'\n'
            && b != b'\r'
            && b != b'\t'
            && b != 0x1b // ESC (ANSI escape)
    })
}

/// 格式化字节大小为人类可读格式
pub fn format_byte_size(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{} B", bytes)
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

/// 提取输出中的文件路径
pub fn extract_file_paths(text: &str) -> Vec<String> {
    let mut paths = Vec::new();

    for line in text.lines() {
        let trimmed = line.trim();
        // 简单的路径检测：以 / 或 ./ 开头
        if trimmed.starts_with('/')
            || trimmed.starts_with("./")
            || trimmed.starts_with("../")
        {
            // 取第一个空白符之前的部分作为路径
            let path = trimmed.split_whitespace().next().unwrap_or(trimmed);
            if !path.is_empty() {
                paths.push(path.to_string());
            }
        }
    }

    paths
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_process_small_output() {
        let output = process_output(b"hello world\n", &OutputConfig::default());
        assert!(!output.was_truncated);
        assert!(!output.is_binary);
        assert_eq!(output.content, "hello world\n");
    }

    #[test]
    fn test_process_binary_output() {
        // 大量空字节，确保超过 1/8 阈值
        let data: Vec<u8> = vec![0u8; 100];
        let output = process_output(&data, &OutputConfig::default());
        assert!(output.is_binary);
        assert!(output.content.contains("二进制"));
    }

    #[test]
    fn test_process_truncate_by_bytes() {
        let large = "x".repeat(1024 * 1024);
        let config = OutputConfig {
            max_bytes: 1000,
            max_lines: 10000,
            truncate: true,
        };
        let output = process_output(large.as_bytes(), &config);
        assert!(output.was_truncated);
        assert!(output.content.contains("已截断"));
    }

    #[test]
    fn test_process_truncate_by_lines() {
        let many_lines: String = (0..5000).map(|i| format!("line {}\n", i)).collect();
        let config = OutputConfig {
            max_bytes: 10_000_000,
            max_lines: 100,
            truncate: true,
        };
        let output = process_output(many_lines.as_bytes(), &config);
        assert!(output.was_truncated);
        assert!(output.content.contains("已省略"));
    }

    #[test]
    fn test_is_binary_text() {
        assert!(!is_binary(b"hello world"));
    }

    #[test]
    fn test_is_binary_nulls() {
        let data: Vec<u8> = vec![0; 100];
        assert!(is_binary(&data));
    }

    #[test]
    fn test_is_binary_empty() {
        assert!(!is_binary(b""));
    }

    #[test]
    fn test_detect_encoding_utf8() {
        assert_eq!(detect_encoding(b"hello"), "utf-8");
    }

    #[test]
    fn test_detect_encoding_utf8_bom() {
        assert_eq!(detect_encoding(&[0xEF, 0xBB, 0xBF, b'h']), "utf-8-bom");
    }

    #[test]
    fn test_detect_encoding_utf16_le() {
        assert_eq!(detect_encoding(&[0xFF, 0xFE, 0x00, 0x00]), "utf-16-le");
    }

    #[test]
    fn test_detect_encoding_utf16_be() {
        assert_eq!(detect_encoding(&[0xFE, 0xFF, 0x00, 0x00]), "utf-16-be");
    }

    #[test]
    fn test_detect_encoding_unknown() {
        assert_eq!(detect_encoding(&[0xFF, 0xFD, 0x80, 0x81]), "unknown");
    }

    #[test]
    fn test_detect_encoding_empty() {
        assert_eq!(detect_encoding(b""), "utf-8");
    }

    #[test]
    fn test_strip_ansi_csi() {
        let input = "\x1b[31mred\x1b[0m normal";
        assert_eq!(strip_ansi(input), "red normal");
    }

    #[test]
    fn test_strip_ansi_osc() {
        let input = "\x1b]0;title\x07text";
        assert_eq!(strip_ansi(input), "text");
    }

    #[test]
    fn test_strip_ansi_no_escape() {
        assert_eq!(strip_ansi("no escape"), "no escape");
    }

    #[test]
    fn test_strip_ansi_multiple() {
        let input = "\x1b[1m\x1b[32mbold green\x1b[0m";
        assert_eq!(strip_ansi(input), "bold green");
    }

    #[test]
    fn test_strip_ansi_unicode() {
        let input = "\x1b[31m你好\x1b[0m世界";
        assert_eq!(strip_ansi(input), "你好世界");
    }

    #[test]
    fn test_process_no_truncate() {
        let config = OutputConfig {
            max_bytes: 10,
            max_lines: 1,
            truncate: false,
        };
        let output = process_output(b"hello\nworld\n", &config);
        assert!(!output.was_truncated);
    }

    #[test]
    fn test_collapse_blank_lines() {
        let input = "a\n\n\n\n\nb\n";
        let result = collapse_blank_lines(input, 2);
        // 应该最多保留2个连续空行
        let blank_count = result
            .lines()
            .collect::<Vec<_>>()
            .windows(3)
            .filter(|w| w.iter().all(|l| l.trim().is_empty()))
            .count();
        assert_eq!(blank_count, 0);
    }

    #[test]
    fn test_extract_file_paths() {
        let text = "/usr/bin/ls\n./src/main.rs\n../Cargo.toml\nnot a path\n";
        let paths = extract_file_paths(text);
        assert_eq!(paths.len(), 3);
        assert_eq!(paths[0], "/usr/bin/ls");
        assert_eq!(paths[1], "./src/main.rs");
        assert_eq!(paths[2], "../Cargo.toml");
    }

    #[test]
    fn test_extract_file_paths_with_spaces() {
        let text = "/usr/bin/ls -la\n";
        let paths = extract_file_paths(text);
        assert_eq!(paths.len(), 1);
        assert_eq!(paths[0], "/usr/bin/ls");
    }

    #[test]
    fn test_find_char_boundary() {
        let s = "hello";
        assert_eq!(find_char_boundary(s, 3), 3);
    }

    #[test]
    fn test_find_char_boundary_unicode() {
        let s = "你好世界";
        // 每个中文字符3字节，在字节4处应回退到字节3
        assert_eq!(find_char_boundary(s, 4), 3);
    }

    #[test]
    fn test_original_lines_counted() {
        let output = process_output(b"a\nb\nc\n", &OutputConfig::default());
        assert_eq!(output.original_lines, 3);
    }

    #[test]
    fn test_original_bytes_counted() {
        let data = b"hello world";
        let output = process_output(data, &OutputConfig::default());
        assert_eq!(output.original_bytes, 11);
    }

    // ── count_lines ──

    #[test]
    fn test_count_lines_empty() {
        assert_eq!(count_lines(""), 0);
    }

    #[test]
    fn test_count_lines_single_no_newline() {
        assert_eq!(count_lines("hello"), 1);
    }

    #[test]
    fn test_count_lines_with_trailing_newline() {
        assert_eq!(count_lines("a\nb\nc\n"), 3);
    }

    #[test]
    fn test_count_lines_without_trailing_newline() {
        assert_eq!(count_lines("a\nb\nc"), 3);
    }

    #[test]
    fn test_count_lines_blank_lines() {
        assert_eq!(count_lines("a\n\n\nb"), 4);
    }

    // ── truncate_head_tail ──

    #[test]
    fn test_truncate_head_tail_small() {
        let text = "line1\nline2\nline3\n";
        let (result, truncated) = truncate_head_tail(text, 5, 5);
        assert!(!truncated);
        assert_eq!(result, text);
    }

    #[test]
    fn test_truncate_head_tail_large() {
        let text: String = (0..100).map(|i| format!("line {}\n", i)).collect();
        let (result, truncated) = truncate_head_tail(&text, 3, 3);
        assert!(truncated);
        assert!(result.contains("line 0"));
        assert!(result.contains("line 1"));
        assert!(result.contains("line 2"));
        assert!(result.contains("truncated 94 lines"));
        assert!(result.contains("line 97"));
        assert!(result.contains("line 98"));
        assert!(result.contains("line 99"));
    }

    #[test]
    fn test_truncate_head_tail_exact_boundary() {
        let text = "a\nb\nc\nd\n";
        let (_, truncated) = truncate_head_tail(text, 2, 2);
        assert!(!truncated); // 4 lines == 2+2, no truncation
    }

    #[test]
    fn test_truncate_head_tail_one_over() {
        let text = "a\nb\nc\nd\ne\n";
        let (result, truncated) = truncate_head_tail(text, 2, 2);
        assert!(truncated);
        assert!(result.contains("truncated 1 lines"));
    }

    // ── detect_binary_detailed ──

    #[test]
    fn test_detect_binary_detailed_text() {
        let (is_bin, null_count, _) = detect_binary_detailed(b"hello world");
        assert!(!is_bin);
        assert_eq!(null_count, 0);
    }

    #[test]
    fn test_detect_binary_detailed_binary() {
        let data = vec![0u8; 100];
        let (is_bin, null_count, check_len) = detect_binary_detailed(&data);
        assert!(is_bin);
        assert_eq!(null_count, 100);
        assert_eq!(check_len, 100);
    }

    #[test]
    fn test_detect_binary_detailed_empty() {
        let (is_bin, null_count, check_len) = detect_binary_detailed(b"");
        assert!(!is_bin);
        assert_eq!(null_count, 0);
        assert_eq!(check_len, 0);
    }

    // ── has_control_chars ──

    #[test]
    fn test_has_control_chars_plain() {
        assert!(!has_control_chars("hello world\n"));
    }

    #[test]
    fn test_has_control_chars_with_tab() {
        assert!(!has_control_chars("hello\tworld"));
    }

    #[test]
    fn test_has_control_chars_with_ansi() {
        assert!(!has_control_chars("\x1b[31mred\x1b[0m"));
    }

    #[test]
    fn test_has_control_chars_with_null() {
        assert!(has_control_chars("hello\x00world"));
    }

    #[test]
    fn test_has_control_chars_with_bell() {
        assert!(has_control_chars("hello\x07world"));
    }

    // ── format_byte_size ──

    #[test]
    fn test_format_byte_size_bytes() {
        assert_eq!(format_byte_size(100), "100 B");
    }

    #[test]
    fn test_format_byte_size_kb() {
        assert_eq!(format_byte_size(2048), "2.0 KB");
    }

    #[test]
    fn test_format_byte_size_mb() {
        assert_eq!(format_byte_size(5 * 1024 * 1024), "5.0 MB");
    }

    #[test]
    fn test_format_byte_size_gb() {
        assert_eq!(format_byte_size(2 * 1024 * 1024 * 1024), "2.00 GB");
    }

    #[test]
    fn test_format_byte_size_zero() {
        assert_eq!(format_byte_size(0), "0 B");
    }
}
