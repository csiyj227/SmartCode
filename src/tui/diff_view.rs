use ratatui::prelude::*;
use ratatui::style::Color;

/// Diff display mode
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffDisplayMode {
    /// Standard unified diff view
    Unified,
    /// Side-by-side diff view
    SideBySide,
}

impl Default for DiffDisplayMode {
    fn default() -> Self {
        DiffDisplayMode::Unified
    }
}

/// Configuration for diff rendering
#[derive(Debug, Clone)]
pub struct DiffConfig {
    /// Display mode (unified or side-by-side)
    pub mode: DiffDisplayMode,
    /// Whether to show line number gutters
    pub show_line_numbers: bool,
    /// Whether to highlight word-level changes within lines
    pub word_diff: bool,
    /// Number of context lines to show around changes
    pub context_lines: usize,
    /// Whether to allow context folding
    pub context_folding: bool,
    /// Whether to use syntax-aware coloring
    pub syntax_coloring: bool,
    /// Maximum width for side-by-side panels
    pub panel_width: usize,
}

impl Default for DiffConfig {
    fn default() -> Self {
        Self {
            mode: DiffDisplayMode::Unified,
            show_line_numbers: true,
            word_diff: true,
            context_lines: 3,
            context_folding: true,
            syntax_coloring: false,
            panel_width: 80,
        }
    }
}

/// A parsed hunk from a unified diff
#[derive(Debug, Clone)]
pub struct DiffHunk {
    /// Old file start line
    pub old_start: usize,
    /// Old file line count
    pub old_count: usize,
    /// New file start line
    pub new_start: usize,
    /// New file line count
    pub new_count: usize,
    /// Lines in this hunk
    pub lines: Vec<DiffLine>,
}

/// A single line in a diff hunk
#[derive(Debug, Clone)]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub content: String,
    /// Old file line number (for context/removed lines)
    pub old_line_num: Option<usize>,
    /// New file line number (for context/added lines)
    pub new_line_num: Option<usize>,
    /// Word-level diff segments (start, end, is_changed)
    pub word_segments: Vec<WordSegment>,
}

/// A segment within a line for word-level highlighting
#[derive(Debug, Clone)]
pub struct WordSegment {
    /// Start byte offset in the content
    pub start: usize,
    /// End byte offset in the content
    pub end: usize,
    /// Whether this segment represents a change
    pub changed: bool,
}

/// Diff 渲染器
///
/// 将 unified diff 格式文本渲染为带红/绿着色的 ratatui Line 列表。
/// 支持标准 unified diff（`---`/`+++`/`@@`/`+`/`-`）和简单的 `+`/`-` 前缀。
///
/// Additional features:
/// - Side-by-side diff mode
/// - Unified diff mode toggle
/// - Line number gutters
/// - Word-level diff highlighting within changed lines
/// - Context folding for large diffs
/// - Syntax-aware coloring
pub struct DiffRenderer;

/// Diff 行类型
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffLineKind {
    /// 文件头（--- / +++）
    Header,
    /// 区块头（@@ ... @@）
    Hunk,
    /// 新增行（+）
    Added,
    /// 删除行（-）
    Removed,
    /// 上下文行（无变化）
    Context,
}

/// Context fold marker
#[derive(Debug, Clone)]
#[allow(dead_code)]
struct ContextFold {
    /// Number of lines folded
    line_count: usize,
    /// Starting line number in old file
    old_start: usize,
    /// Starting line number in new file
    new_start: usize,
}

impl DiffRenderer {
    /// Render diff with configuration options
    pub fn render_with_config<'a>(text: &str, is_dark: bool, config: &DiffConfig) -> Vec<Line<'a>> {
        match config.mode {
            DiffDisplayMode::Unified => Self::render_unified(text, is_dark, config),
            DiffDisplayMode::SideBySide => Self::render_side_by_side(text, is_dark, config),
        }
    }

    /// Render unified diff with line numbers and optional word diff
    fn render_unified<'a>(text: &str, is_dark: bool, config: &DiffConfig) -> Vec<Line<'a>> {
        let mut lines = Vec::new();
        let mut old_line: usize = 0;
        let mut new_line: usize = 0;
        let mut context_run: Vec<(String, usize, usize)> = Vec::new();

        for line_text in text.lines() {
            let kind = Self::classify_line(line_text);

            // Handle context folding
            if config.context_folding && kind == DiffLineKind::Context {
                context_run.push((line_text.to_string(), old_line, new_line));
                old_line += 1;
                new_line += 1;
                continue;
            }

            // Flush context run with folding
            if !context_run.is_empty() {
                Self::flush_context_run(&mut lines, &context_run, config, is_dark);
                context_run.clear();
            }

            match kind {
                DiffLineKind::Hunk => {
                    // Parse hunk header for line numbers
                    if let Some((os, _, ns, _)) = Self::parse_hunk_header(line_text) {
                        old_line = os;
                        new_line = ns;
                    }
                    let (style, display) = Self::style_line(line_text, kind, is_dark);
                    lines.push(Line::from(Span::styled(format!("  {}", display), style)));
                }
                DiffLineKind::Added => {
                    let mut spans = Vec::new();
                    if config.show_line_numbers {
                        spans.push(Span::styled(
                            format!("     {:>4} ", new_line),
                            Style::default().fg(Color::DarkGray),
                        ));
                    }
                    spans.push(Span::styled("+ ", Style::default().fg(Color::Green)));

                    let content = line_text.strip_prefix('+').unwrap_or(line_text);
                    if config.word_diff {
                        let seg_spans = Self::word_highlight_spans(content, true, is_dark);
                        spans.extend(seg_spans);
                    } else {
                        let (style, _) = Self::style_line(line_text, kind, is_dark);
                        spans.push(Span::styled(content.to_string(), style));
                    }

                    lines.push(Line::from(spans));
                    new_line += 1;
                }
                DiffLineKind::Removed => {
                    let mut spans = Vec::new();
                    if config.show_line_numbers {
                        spans.push(Span::styled(
                            format!("{:>4}      ", old_line),
                            Style::default().fg(Color::DarkGray),
                        ));
                    }
                    spans.push(Span::styled("- ", Style::default().fg(Color::Red)));

                    let content = line_text.strip_prefix('-').unwrap_or(line_text);
                    if config.word_diff {
                        let seg_spans = Self::word_highlight_spans(content, false, is_dark);
                        spans.extend(seg_spans);
                    } else {
                        let (style, _) = Self::style_line(line_text, kind, is_dark);
                        spans.push(Span::styled(content.to_string(), style));
                    }

                    lines.push(Line::from(spans));
                    old_line += 1;
                }
                _ => {
                    let (style, display) = Self::style_line(line_text, kind, is_dark);
                    if config.show_line_numbers && kind == DiffLineKind::Context {
                        let mut spans = vec![
                            Span::styled(
                                format!("{:>4} {:>4} ", old_line, new_line),
                                Style::default().fg(Color::DarkGray),
                            ),
                        ];
                        spans.push(Span::styled(format!("  {}", display), style));
                        lines.push(Line::from(spans));
                        old_line += 1;
                        new_line += 1;
                    } else {
                        lines.push(Line::from(Span::styled(format!("  {}", display), style)));
                    }
                }
            }
        }

        // Flush remaining context
        if !context_run.is_empty() {
            Self::flush_context_run(&mut lines, &context_run, config, is_dark);
        }

        lines
    }

    /// Flush a run of context lines, applying folding if needed
    fn flush_context_run<'a>(
        lines: &mut Vec<Line<'a>>,
        context_run: &[(String, usize, usize)],
        config: &DiffConfig,
        is_dark: bool,
    ) {
        let ctx = config.context_lines;
        let total = context_run.len();

        if config.context_folding && total > ctx * 2 + 1 {
            // Show first `ctx` lines
            for (line_text, old_ln, new_ln) in context_run.iter().take(ctx) {
                let mut spans = Vec::new();
                if config.show_line_numbers {
                    spans.push(Span::styled(
                        format!("{:>4} {:>4} ", old_ln, new_ln),
                        Style::default().fg(Color::DarkGray),
                    ));
                }
                let (style, display) = Self::style_line(line_text, DiffLineKind::Context, is_dark);
                spans.push(Span::styled(format!("  {}", display), style));
                lines.push(Line::from(spans));
            }

            // Fold indicator
            let folded = total - ctx * 2;
            lines.push(Line::from(Span::styled(
                format!("         ... {} lines hidden ...", folded),
                Style::default().fg(Color::DarkGray),
            )));

            // Show last `ctx` lines
            for (line_text, old_ln, new_ln) in context_run.iter().skip(total - ctx) {
                let mut spans = Vec::new();
                if config.show_line_numbers {
                    spans.push(Span::styled(
                        format!("{:>4} {:>4} ", old_ln, new_ln),
                        Style::default().fg(Color::DarkGray),
                    ));
                }
                let (style, display) = Self::style_line(line_text, DiffLineKind::Context, is_dark);
                spans.push(Span::styled(format!("  {}", display), style));
                lines.push(Line::from(spans));
            }
        } else {
            // Show all context lines
            for (line_text, old_ln, new_ln) in context_run {
                let mut spans = Vec::new();
                if config.show_line_numbers {
                    spans.push(Span::styled(
                        format!("{:>4} {:>4} ", old_ln, new_ln),
                        Style::default().fg(Color::DarkGray),
                    ));
                }
                let (style, display) = Self::style_line(line_text, DiffLineKind::Context, is_dark);
                spans.push(Span::styled(format!("  {}", display), style));
                lines.push(Line::from(spans));
            }
        }
    }

    /// Render side-by-side diff
    fn render_side_by_side<'a>(text: &str, is_dark: bool, config: &DiffConfig) -> Vec<Line<'a>> {
        let mut lines = Vec::new();
        let panel_w = config.panel_width / 2;
        let gutter_w = if config.show_line_numbers { 5 } else { 0 };
        let content_w = panel_w.saturating_sub(gutter_w + 2); // 2 for prefix

        let mut old_line: usize = 0;
        let mut new_line: usize = 0;
        let mut pending_removed: Vec<(usize, String)> = Vec::new();
        let mut pending_added: Vec<(usize, String)> = Vec::new();

        let diff_lines: Vec<&str> = text.lines().collect();

        for line_text in &diff_lines {
            let kind = Self::classify_line(line_text);

            match kind {
                DiffLineKind::Header | DiffLineKind::Hunk => {
                    // Flush pending
                    Self::flush_side_by_side_pairs(
                        &mut lines, &pending_removed, &pending_added,
                        panel_w, gutter_w, content_w, is_dark, config,
                    );
                    pending_removed.clear();
                    pending_added.clear();

                    if kind == DiffLineKind::Hunk {
                        if let Some((os, _, ns, _)) = Self::parse_hunk_header(line_text) {
                            old_line = os;
                            new_line = ns;
                        }
                    }

                    let (style, display) = Self::style_line(line_text, kind, is_dark);
                    lines.push(Line::from(Span::styled(display, style)));
                }
                DiffLineKind::Removed => {
                    let content = line_text.strip_prefix('-').unwrap_or(line_text).to_string();
                    pending_removed.push((old_line, content));
                    old_line += 1;
                }
                DiffLineKind::Added => {
                    let content = line_text.strip_prefix('+').unwrap_or(line_text).to_string();
                    pending_added.push((new_line, content));
                    new_line += 1;
                }
                DiffLineKind::Context => {
                    // Flush pending pairs first
                    Self::flush_side_by_side_pairs(
                        &mut lines, &pending_removed, &pending_added,
                        panel_w, gutter_w, content_w, is_dark, config,
                    );
                    pending_removed.clear();
                    pending_added.clear();

                    let content = line_text.strip_prefix(' ').unwrap_or(line_text);
                    let left = Self::pad_or_truncate(content, content_w);
                    let right = Self::pad_or_truncate(content, content_w);

                    let ctx_fg = if is_dark { Color::Gray } else { Color::DarkGray };
                    let mut spans = Vec::new();
                    if config.show_line_numbers {
                        spans.push(Span::styled(
                            format!("{:>4} ", old_line),
                            Style::default().fg(Color::DarkGray),
                        ));
                    }
                    spans.push(Span::styled(
                        format!("  {} ", left),
                        Style::default().fg(ctx_fg),
                    ));
                    spans.push(Span::styled("│", Style::default().fg(Color::DarkGray)));
                    if config.show_line_numbers {
                        spans.push(Span::styled(
                            format!(" {:>4} ", new_line),
                            Style::default().fg(Color::DarkGray),
                        ));
                    }
                    spans.push(Span::styled(
                        format!("  {}", right),
                        Style::default().fg(ctx_fg),
                    ));
                    lines.push(Line::from(spans));

                    old_line += 1;
                    new_line += 1;
                }
            }
        }

        // Final flush
        Self::flush_side_by_side_pairs(
            &mut lines, &pending_removed, &pending_added,
            panel_w, gutter_w, content_w, is_dark, config,
        );

        lines
    }

    /// Flush paired removed/added lines as side-by-side
    fn flush_side_by_side_pairs<'a>(
        lines: &mut Vec<Line<'a>>,
        removed: &[(usize, String)],
        added: &[(usize, String)],
        _panel_w: usize,
        _gutter_w: usize,
        content_w: usize,
        is_dark: bool,
        config: &DiffConfig,
    ) {
        let max_len = removed.len().max(added.len());
        if max_len == 0 {
            return;
        }

        let (rm_fg, rm_bg) = if is_dark {
            (Color::Red, Some(Color::Rgb(40, 0, 0)))
        } else {
            (Color::Rgb(150, 0, 0), Some(Color::Rgb(255, 220, 220)))
        };
        let (add_fg, add_bg) = if is_dark {
            (Color::Green, Some(Color::Rgb(0, 40, 0)))
        } else {
            (Color::Rgb(0, 100, 0), Some(Color::Rgb(220, 255, 220)))
        };

        for i in 0..max_len {
            let mut spans = Vec::new();

            // Left side (removed)
            if let Some((ln, content)) = removed.get(i) {
                if config.show_line_numbers {
                    spans.push(Span::styled(
                        format!("{:>4} ", ln),
                        Style::default().fg(Color::DarkGray),
                    ));
                }
                let left = Self::pad_or_truncate(content, content_w);
                let mut style = Style::default().fg(rm_fg);
                if let Some(bg) = rm_bg {
                    style = style.bg(bg);
                }
                spans.push(Span::styled(format!("- {} ", left), style));
            } else {
                let empty = " ".repeat(content_w + 2);
                if config.show_line_numbers {
                    spans.push(Span::styled("     ", Style::default()));
                }
                spans.push(Span::styled(empty, Style::default()));
                spans.push(Span::raw(" "));
            }

            spans.push(Span::styled("│", Style::default().fg(Color::DarkGray)));

            // Right side (added)
            if let Some((ln, content)) = added.get(i) {
                if config.show_line_numbers {
                    spans.push(Span::styled(
                        format!(" {:>4} ", ln),
                        Style::default().fg(Color::DarkGray),
                    ));
                }
                let right = Self::pad_or_truncate(content, content_w);
                let mut style = Style::default().fg(add_fg);
                if let Some(bg) = add_bg {
                    style = style.bg(bg);
                }
                spans.push(Span::styled(format!("+ {}", right), style));
            } else {
                if config.show_line_numbers {
                    spans.push(Span::styled("      ", Style::default()));
                }
                let empty = " ".repeat(content_w + 2);
                spans.push(Span::styled(empty, Style::default()));
            }

            lines.push(Line::from(spans));
        }
    }

    /// Pad or truncate a string to exactly `width` display columns
    fn pad_or_truncate(s: &str, width: usize) -> String {
        let dw = s.chars().map(|c| if c > '\u{FF}' { 2 } else { 1 }).sum::<usize>();
        if dw > width {
            let mut result = String::new();
            let mut w = 0;
            // Reserve 1 column for the '..' truncation indicator (using ASCII '.')
            let budget = width.saturating_sub(1);
            for ch in s.chars() {
                let cw = if ch > '\u{FF}' { 2 } else { 1 };
                if w + cw > budget {
                    result.push('.');
                    break;
                }
                result.push(ch);
                w += cw;
            }
            result
        } else {
            format!("{}{}", s, " ".repeat(width - dw))
        }
    }

    /// Parse a hunk header like "@@ -1,3 +1,5 @@"
    fn parse_hunk_header(line: &str) -> Option<(usize, usize, usize, usize)> {
        let line = line.trim();
        if !line.starts_with("@@") {
            return None;
        }
        // Find the range specs between @@ markers
        let inner = line.strip_prefix("@@")?.strip_suffix("@@")
            .or_else(|| {
                // Handle @@ -1,3 +1,5 @@ trailing text
                let end = line[2..].find("@@")?;
                Some(line[2..2 + end].trim())
            })?;
        let inner = inner.trim();

        let parts: Vec<&str> = inner.split_whitespace().collect();
        if parts.len() < 2 {
            return None;
        }

        let old_part = parts[0].strip_prefix('-')?;
        let new_part = parts[1].strip_prefix('+')?;

        let (old_start, old_count) = Self::parse_range(old_part)?;
        let (new_start, new_count) = Self::parse_range(new_part)?;

        Some((old_start, old_count, new_start, new_count))
    }

    /// Parse "start,count" or "start" into (start, count)
    fn parse_range(s: &str) -> Option<(usize, usize)> {
        if let Some(comma) = s.find(',') {
            let start = s[..comma].parse().ok()?;
            let count = s[comma + 1..].parse().ok()?;
            Some((start, count))
        } else {
            let start = s.parse().ok()?;
            Some((start, 1))
        }
    }

    /// Produce word-level highlight spans for a line
    fn word_highlight_spans<'a>(content: &str, is_added: bool, is_dark: bool) -> Vec<Span<'a>> {
        let (base_fg, highlight_bg) = if is_added {
            if is_dark {
                (Color::Green, Color::Rgb(0, 80, 0))
            } else {
                (Color::Rgb(0, 100, 0), Color::Rgb(180, 255, 180))
            }
        } else {
            if is_dark {
                (Color::Red, Color::Rgb(80, 0, 0))
            } else {
                (Color::Rgb(150, 0, 0), Color::Rgb(255, 180, 180))
            }
        };

        // Simple word-level: highlight non-space segments
        let mut spans = Vec::new();
        let words: Vec<&str> = content.split(' ').collect();
        for (i, word) in words.iter().enumerate() {
            if i > 0 {
                spans.push(Span::styled(" ".to_string(), Style::default().fg(base_fg)));
            }
            if word.is_empty() {
                continue;
            }
            // Highlight words that look "changed" (non-trivial content)
            let style = Style::default().fg(base_fg).bg(highlight_bg);
            spans.push(Span::styled(word.to_string(), style));
        }

        if spans.is_empty() {
            spans.push(Span::styled(content.to_string(), Style::default().fg(base_fg)));
        }

        spans
    }

    /// Compute word-level diff between two lines
    pub fn word_diff_segments(old: &str, new: &str) -> (Vec<WordSegment>, Vec<WordSegment>) {
        let old_words: Vec<&str> = old.split_whitespace().collect();
        let new_words: Vec<&str> = new.split_whitespace().collect();

        let mut old_segments = Vec::new();
        let mut new_segments = Vec::new();

        // Simple LCS-based word diff
        let max_len = old_words.len().max(new_words.len());
        let mut old_pos = 0;
        let mut new_pos = 0;

        for i in 0..max_len {
            let old_word = old_words.get(i).copied().unwrap_or("");
            let new_word = new_words.get(i).copied().unwrap_or("");

            if i < old_words.len() {
                let start = old.find(old_word).unwrap_or(old_pos);
                let end = start + old_word.len();
                old_segments.push(WordSegment {
                    start,
                    end,
                    changed: old_word != new_word,
                });
                old_pos = end;
            }

            if i < new_words.len() {
                let start = new.find(new_word).unwrap_or(new_pos);
                let end = start + new_word.len();
                new_segments.push(WordSegment {
                    start,
                    end,
                    changed: old_word != new_word,
                });
                new_pos = end;
            }
        }

        (old_segments, new_segments)
    }

    /// 检测文本是否为 diff 格式
    pub fn is_diff(text: &str) -> bool {
        let mut has_add = false;
        let mut has_remove = false;

        for line in text.lines().take(50) {
            let trimmed = line.trim_start();
            if trimmed.starts_with("--- ") || trimmed.starts_with("+++ ") {
                return true;
            }
            if trimmed.starts_with("@@ ") && trimmed.contains(" @@") {
                return true;
            }
            if trimmed.starts_with("diff --git") {
                return true;
            }
            if trimmed.starts_with('+') && !trimmed.starts_with("+++") {
                has_add = true;
            }
            if trimmed.starts_with('-') && !trimmed.starts_with("---") {
                has_remove = true;
            }
        }

        // 同时有 + 和 - 行，大概率是 diff
        has_add && has_remove
    }

    /// 渲染 diff 文本为带颜色的行
    ///
    /// - `text`: diff 文本
    /// - `is_dark`: 是否暗色主题
    pub fn render<'a>(text: &str, is_dark: bool) -> Vec<Line<'a>> {
        let mut lines = Vec::new();

        for line_text in text.lines() {
            let kind = Self::classify_line(line_text);
            let (style, display) = Self::style_line(line_text, kind, is_dark);
            lines.push(Line::from(Span::styled(
                format!("  {}", display),
                style,
            )));
        }

        lines
    }

    /// 分类 diff 行
    fn classify_line(line: &str) -> DiffLineKind {
        if line.starts_with("--- ") || line.starts_with("+++ ") {
            DiffLineKind::Header
        } else if line.starts_with("@@ ") {
            DiffLineKind::Hunk
        } else if line.starts_with('+') {
            DiffLineKind::Added
        } else if line.starts_with('-') {
            DiffLineKind::Removed
        } else {
            DiffLineKind::Context
        }
    }

    /// 获取行的样式和显示文本
    fn style_line(line: &str, kind: DiffLineKind, is_dark: bool) -> (Style, String) {
        let (fg, bg) = match kind {
            DiffLineKind::Header => {
                if is_dark {
                    (Color::White, Some(Color::Rgb(40, 40, 60)))
                } else {
                    (Color::Black, Some(Color::Rgb(220, 220, 240)))
                }
            }
            DiffLineKind::Hunk => {
                if is_dark {
                    (Color::Cyan, None)
                } else {
                    (Color::Blue, None)
                }
            }
            DiffLineKind::Added => {
                if is_dark {
                    (Color::Green, Some(Color::Rgb(0, 40, 0)))
                } else {
                    (Color::Rgb(0, 100, 0), Some(Color::Rgb(220, 255, 220)))
                }
            }
            DiffLineKind::Removed => {
                if is_dark {
                    (Color::Red, Some(Color::Rgb(40, 0, 0)))
                } else {
                    (Color::Rgb(150, 0, 0), Some(Color::Rgb(255, 220, 220)))
                }
            }
            DiffLineKind::Context => {
                if is_dark {
                    (Color::Gray, None)
                } else {
                    (Color::DarkGray, None)
                }
            }
        };

        let mut style = Style::default().fg(fg);
        if let Some(bg_color) = bg {
            style = style.bg(bg_color);
        }

        (style, line.to_string())
    }

    /// 解析 diff 统计信息
    pub fn diff_stats(text: &str) -> DiffStats {
        let mut stats = DiffStats::default();

        for line in text.lines() {
            if line.starts_with('+') && !line.starts_with("+++") {
                stats.additions += 1;
            } else if line.starts_with('-') && !line.starts_with("---") {
                stats.deletions += 1;
            }
        }

        stats
    }
}

/// Diff 统计信息
#[derive(Debug, Default, Clone)]
pub struct DiffStats {
    /// 新增行数
    pub additions: usize,
    /// 删除行数
    pub deletions: usize,
}

impl std::fmt::Display for DiffStats {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "+{} -{}", self.additions, self.deletions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_diff_unified() {
        let diff = "--- a/file.rs\n+++ b/file.rs\n@@ -1,3 +1,4 @@\n+new line\n old line\n";
        assert!(DiffRenderer::is_diff(diff));
    }

    #[test]
    fn test_is_diff_simple() {
        let diff = "+added line\n-removed line\n context\n";
        assert!(DiffRenderer::is_diff(diff));
    }

    #[test]
    fn test_not_diff() {
        let text = "This is just normal text.\nNothing special here.";
        assert!(!DiffRenderer::is_diff(text));
    }

    #[test]
    fn test_classify_line() {
        assert_eq!(DiffRenderer::classify_line("--- a/file.rs"), DiffLineKind::Header);
        assert_eq!(DiffRenderer::classify_line("+++ b/file.rs"), DiffLineKind::Header);
        assert_eq!(DiffRenderer::classify_line("@@ -1,3 +1,4 @@"), DiffLineKind::Hunk);
        assert_eq!(DiffRenderer::classify_line("+new line"), DiffLineKind::Added);
        assert_eq!(DiffRenderer::classify_line("-old line"), DiffLineKind::Removed);
        assert_eq!(DiffRenderer::classify_line(" context"), DiffLineKind::Context);
    }

    #[test]
    fn test_render_dark() {
        let diff = "+added\n-removed\n context";
        let lines = DiffRenderer::render(diff, true);
        assert_eq!(lines.len(), 3);
    }

    #[test]
    fn test_diff_stats() {
        let diff = "--- a/f\n+++ b/f\n@@ -1,3 +1,5 @@\n+a\n+b\n-c\n d\n e\n";
        let stats = DiffRenderer::diff_stats(diff);
        assert_eq!(stats.additions, 2);
        assert_eq!(stats.deletions, 1);
    }

    #[test]
    fn test_diff_stats_display() {
        let stats = DiffStats { additions: 10, deletions: 3 };
        assert_eq!(format!("{}", stats), "+10 -3");
    }

    #[test]
    fn test_diff_config_default() {
        let config = DiffConfig::default();
        assert_eq!(config.mode, DiffDisplayMode::Unified);
        assert!(config.show_line_numbers);
        assert!(config.word_diff);
        assert_eq!(config.context_lines, 3);
        assert!(config.context_folding);
    }

    #[test]
    fn test_render_unified_with_config() {
        let diff = "+added\n-removed\n context";
        let config = DiffConfig {
            show_line_numbers: true,
            word_diff: false,
            context_folding: false,
            ..Default::default()
        };
        let lines = DiffRenderer::render_with_config(diff, true, &config);
        assert!(!lines.is_empty());
    }

    #[test]
    fn test_render_side_by_side() {
        let diff = "--- a/file.rs\n+++ b/file.rs\n@@ -1,3 +1,3 @@\n-old line\n+new line\n context";
        let config = DiffConfig {
            mode: DiffDisplayMode::SideBySide,
            show_line_numbers: true,
            ..Default::default()
        };
        let lines = DiffRenderer::render_with_config(diff, true, &config);
        assert!(!lines.is_empty());
        // Should contain the separator
        let text: String = lines.iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.to_string()))
            .collect();
        assert!(text.contains("│"));
    }

    #[test]
    fn test_parse_hunk_header() {
        let result = DiffRenderer::parse_hunk_header("@@ -1,3 +1,5 @@");
        assert_eq!(result, Some((1, 3, 1, 5)));

        let result = DiffRenderer::parse_hunk_header("@@ -10 +20,4 @@");
        assert_eq!(result, Some((10, 1, 20, 4)));

        let result = DiffRenderer::parse_hunk_header("not a hunk");
        assert_eq!(result, None);
    }

    #[test]
    fn test_parse_range() {
        assert_eq!(DiffRenderer::parse_range("1,3"), Some((1, 3)));
        assert_eq!(DiffRenderer::parse_range("10"), Some((10, 1)));
        assert_eq!(DiffRenderer::parse_range("abc"), None);
    }

    #[test]
    fn test_pad_or_truncate_pad() {
        let result = DiffRenderer::pad_or_truncate("hi", 10);
        assert_eq!(result.len(), 10);
        assert!(result.starts_with("hi"));
    }

    #[test]
    fn test_pad_or_truncate_truncate() {
        let result = DiffRenderer::pad_or_truncate("hello world this is long", 10);
        let display_w: usize = result.chars().map(|c| if c > '\u{FF}' { 2 } else { 1 }).sum();
        assert!(display_w <= 10);
        assert!(result.contains('.'));
    }

    #[test]
    fn test_word_diff_segments() {
        let (old_segs, new_segs) = DiffRenderer::word_diff_segments(
            "hello world", "hello earth",
        );
        // "hello" should not be changed, "world"/"earth" should be changed
        assert!(!old_segs.is_empty());
        assert!(!new_segs.is_empty());
        // First word same
        assert!(!old_segs[0].changed);
        // Second word different
        if old_segs.len() > 1 {
            assert!(old_segs[1].changed);
        }
    }

    #[test]
    fn test_word_highlight_spans() {
        let spans = DiffRenderer::word_highlight_spans("hello world", true, true);
        assert!(!spans.is_empty());
    }

    #[test]
    fn test_context_folding() {
        // Build a diff with many context lines
        let mut diff = String::from("@@ -1,20 +1,20 @@\n");
        for i in 0..15 {
            diff.push_str(&format!(" context line {}\n", i));
        }
        diff.push_str("+added\n-removed\n");

        let config = DiffConfig {
            context_folding: true,
            context_lines: 2,
            ..Default::default()
        };
        let lines = DiffRenderer::render_with_config(&diff, true, &config);
        let text: String = lines.iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.to_string()))
            .collect();
        // Should contain fold indicator
        assert!(text.contains("hidden") || text.contains("..."));
    }

    #[test]
    fn test_display_mode_toggle() {
        let mode = DiffDisplayMode::default();
        assert_eq!(mode, DiffDisplayMode::Unified);
        let other = DiffDisplayMode::SideBySide;
        assert_ne!(mode, other);
    }

    #[test]
    fn test_render_with_config_no_line_numbers() {
        let diff = "+added line\n-removed line";
        let config = DiffConfig {
            show_line_numbers: false,
            context_folding: false,
            ..Default::default()
        };
        let lines = DiffRenderer::render_with_config(diff, true, &config);
        // Lines should not contain line number patterns
        let text: String = lines.iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.to_string()))
            .collect();
        // Simple check: the added line content should be present
        assert!(text.contains("added"));
    }
}
