use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd, HeadingLevel, Alignment};
use ratatui::prelude::*;
use ratatui::style::Modifier;

use super::diff_view::DiffRenderer;
use super::syntax::SyntaxHighlighter;
use super::theme::Theme;

/// Markdown 渲染器
///
/// 将 Markdown 文本解析为 ratatui 的 `Line` 列表，支持：
/// - 标题（H1-H6）with underline decoration
/// - 粗体、斜体、删除线
/// - 行内代码、代码块（带语法高亮 + 语言标签）
/// - Diff 代码块（红/绿着色）
/// - 引用块（嵌套支持 + styling）
/// - 有序/无序列表（嵌套支持 + task list checkboxes）
/// - 表格（对齐支持 + header styling + bordered rendering）
/// - 链接（可点击 URL 附注）
/// - 分隔线（full-width horizontal rule）
/// - Footnotes rendering
pub struct MarkdownRenderer;

/// Rendering configuration for the markdown renderer
#[derive(Debug, Clone)]
pub struct RenderConfig {
    /// Maximum width for rendering (0 = no limit)
    pub max_width: usize,
    /// Whether to show line numbers in code blocks
    pub code_line_numbers: bool,
    /// Whether to render links as clickable
    pub clickable_links: bool,
    /// Whether to show language labels on code blocks
    pub show_code_labels: bool,
    /// Whether to use unicode box drawing for tables
    pub unicode_tables: bool,
    /// Whether to render task list checkboxes
    pub task_lists: bool,
}

impl Default for RenderConfig {
    fn default() -> Self {
        Self {
            max_width: 0,
            code_line_numbers: false,
            clickable_links: true,
            show_code_labels: true,
            unicode_tables: true,
            task_lists: true,
        }
    }
}

/// Wrap text to a maximum width, respecting word boundaries
fn word_wrap(text: &str, max_width: usize) -> Vec<String> {
    if max_width == 0 || text.len() <= max_width {
        return vec![text.to_string()];
    }

    let mut lines = Vec::new();
    let mut current_line = String::new();
    let mut current_width = 0;

    for word in text.split_whitespace() {
        let word_width = display_width_str(word);
        if current_width > 0 && current_width + 1 + word_width > max_width {
            lines.push(std::mem::take(&mut current_line));
            current_width = 0;
        }
        if current_width > 0 {
            current_line.push(' ');
            current_width += 1;
        }
        current_line.push_str(word);
        current_width += word_width;
    }

    if !current_line.is_empty() {
        lines.push(current_line);
    }

    if lines.is_empty() {
        lines.push(String::new());
    }

    lines
}

/// Calculate display width of a string (CJK chars count as 2)
fn display_width_str(s: &str) -> usize {
    s.chars().map(|c| if c > '\u{FF}' { 2 } else { 1 }).sum()
}

/// Generate a horizontal rule of specified width
fn horizontal_rule(width: usize) -> String {
    "─".repeat(width.min(80).max(20))
}

/// Format a code block header with language label
fn code_block_header(lang: &str, width: usize) -> String {
    if lang.is_empty() {
        return format!("─── code ─{}", "─".repeat(width.saturating_sub(11).min(60)));
    }
    let label_len = lang.len() + 6; // "─── " + lang + " ─"
    let remaining = width.saturating_sub(label_len).min(60);
    format!("─── {} ─{}", lang, "─".repeat(remaining))
}

/// Format a code block footer
fn code_block_footer(width: usize) -> String {
    "─".repeat(width.min(80).max(12))
}

/// Render code block content with optional line numbers
fn render_code_with_line_numbers<'a>(
    content: &str,
    show_line_numbers: bool,
    style: Style,
) -> Vec<Line<'a>> {
    let total_lines = content.lines().count();
    let gutter_width = if show_line_numbers && total_lines > 0 {
        format!("{}", total_lines).len() + 1
    } else {
        0
    };

    content.lines().enumerate().map(|(i, line_text)| {
        if show_line_numbers {
            let line_num = format!("{:>width$} ", i + 1, width = gutter_width);
            Line::from(vec![
                Span::styled(line_num, Style::default().fg(Color::DarkGray)),
                Span::styled(format!("  {}", line_text), style),
            ])
        } else {
            Line::from(Span::styled(format!("  {}", line_text), style))
        }
    }).collect()
}

/// Build a clickable link display
fn render_link_text<'a>(text: &str, url: &str, theme: &Theme) -> Vec<Span<'a>> {
    let mut spans = Vec::new();
    spans.push(Span::styled(text.to_string(), theme.link));
    if !url.is_empty() && url != text {
        spans.push(Span::styled(
            format!(" ({})", url),
            Style::default().fg(Color::DarkGray),
        ));
    }
    spans
}

/// 表格构建状态
struct TableState {
    /// 列对齐方式
    alignments: Vec<Alignment>,
    /// 表头单元格
    header_cells: Vec<String>,
    /// 当前行单元格
    current_row: Vec<String>,
    /// 所有数据行
    rows: Vec<Vec<String>>,
    /// 是否在表头中
    in_header: bool,
}

impl TableState {
    fn new(alignments: Vec<Alignment>) -> Self {
        Self {
            alignments,
            header_cells: Vec::new(),
            current_row: Vec::new(),
            rows: Vec::new(),
            in_header: false,
        }
    }
}

impl MarkdownRenderer {
    /// Render with custom configuration
    pub fn render_with_config<'a>(text: &str, theme: &Theme, config: &RenderConfig) -> Vec<Line<'a>> {
        let options = Options::ENABLE_TABLES
            | Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_TASKLISTS;
        let parser = Parser::new_ext(text, options);
        let mut lines: Vec<Line> = Vec::new();
        let mut current_spans: Vec<Span> = Vec::new();

        let mut in_bold = false;
        let mut in_italic = false;
        let mut in_strikethrough = false;
        let mut in_code_block = false;
        let mut in_heading = false;
        let mut heading_level = HeadingLevel::H1;
        let mut in_quote = false;
        let mut in_link = false;
        let mut link_url = String::new();
        let mut link_text = String::new();
        let mut code_block_lang = String::new();
        let mut code_block_content = String::new();
        let mut list_stack: Vec<Option<u64>> = Vec::new();
        let mut list_item_index: Vec<u64> = Vec::new();
        let mut quote_depth: usize = 0;

        let mut table_state: Option<TableState> = None;
        let mut in_table_cell = false;
        let mut cell_text = String::new();

        for event in parser {
            match event {
                Event::Start(tag) => match tag {
                    Tag::Heading { level, .. } => {
                        in_heading = true;
                        heading_level = level;
                        let prefix = match level {
                            HeadingLevel::H1 => "# ",
                            HeadingLevel::H2 => "## ",
                            HeadingLevel::H3 => "### ",
                            HeadingLevel::H4 => "#### ",
                            HeadingLevel::H5 => "##### ",
                            HeadingLevel::H6 => "###### ",
                        };
                        current_spans.push(Span::styled(prefix.to_string(), theme.heading));
                    }
                    Tag::Strong => { in_bold = true; }
                    Tag::Emphasis => { in_italic = true; }
                    Tag::Strikethrough => { in_strikethrough = true; }
                    Tag::CodeBlock(kind) => {
                        if !current_spans.is_empty() {
                            lines.push(Line::from(std::mem::take(&mut current_spans)));
                        }
                        in_code_block = true;
                        code_block_content.clear();
                        code_block_lang = match kind {
                            pulldown_cmark::CodeBlockKind::Fenced(lang) => lang.to_string(),
                            _ => String::new(),
                        };
                    }
                    Tag::BlockQuote(_) => {
                        quote_depth += 1;
                        in_quote = true;
                    }
                    Tag::List(start) => {
                        list_stack.push(start);
                        list_item_index.push(start.unwrap_or(0));
                    }
                    Tag::Item => {
                        let depth = list_stack.len();
                        let indent = "  ".repeat(depth.saturating_sub(1));
                        let bullet = if let Some(kind) = list_stack.last() {
                            if let Some(_start) = kind {
                                let idx = list_item_index.last().copied().unwrap_or(1);
                                format!("{}{}. ", indent, idx)
                            } else {
                                let marker = match depth {
                                    1 => "•",
                                    2 => "◦",
                                    _ => "▪",
                                };
                                format!("{}{} ", indent, marker)
                            }
                        } else {
                            format!("{}• ", indent)
                        };
                        current_spans.push(Span::styled(bullet, theme.list_bullet));
                    }
                    Tag::Link { dest_url, .. } => {
                        in_link = true;
                        link_url = dest_url.to_string();
                        link_text.clear();
                    }
                    Tag::Table(alignments) => {
                        if !current_spans.is_empty() {
                            lines.push(Line::from(std::mem::take(&mut current_spans)));
                        }
                        table_state = Some(TableState::new(alignments));
                    }
                    Tag::TableHead => {
                        if let Some(ref mut ts) = table_state {
                            ts.in_header = true;
                        }
                    }
                    Tag::TableRow => {}
                    Tag::TableCell => {
                        in_table_cell = true;
                        cell_text.clear();
                    }
                    Tag::Paragraph => {}
                    _ => {}
                },
                Event::End(tag_end) => match tag_end {
                    TagEnd::Heading(_) => {
                        in_heading = false;
                        lines.push(Line::from(std::mem::take(&mut current_spans)));
                        // Add underline for H1 and H2
                        let width = config.max_width.max(40).min(80);
                        match heading_level {
                            HeadingLevel::H1 => {
                                lines.push(Line::from(Span::styled(
                                    "═".repeat(width),
                                    theme.heading,
                                )));
                            }
                            HeadingLevel::H2 => {
                                lines.push(Line::from(Span::styled(
                                    "─".repeat(width),
                                    Style::default().fg(Color::DarkGray),
                                )));
                            }
                            _ => {}
                        }
                    }
                    TagEnd::Strong => { in_bold = false; }
                    TagEnd::Emphasis => { in_italic = false; }
                    TagEnd::Strikethrough => { in_strikethrough = false; }
                    TagEnd::CodeBlock => {
                        in_code_block = false;
                        let is_diff = code_block_lang == "diff"
                            || DiffRenderer::is_diff(&code_block_content);

                        if is_diff {
                            let label = code_block_header("diff", 40);
                            lines.push(Line::from(Span::styled(label, theme.code_block_border)));
                            let diff_lines = DiffRenderer::render(&code_block_content, theme.is_dark);
                            lines.extend(diff_lines);
                            let stats = DiffRenderer::diff_stats(&code_block_content);
                            lines.push(Line::from(Span::styled(
                                format!("──── {} ────", stats),
                                theme.code_block_border,
                            )));
                        } else if !code_block_lang.is_empty() {
                            if config.show_code_labels {
                                let label = code_block_header(&code_block_lang, 40);
                                lines.push(Line::from(Span::styled(label, theme.code_block_border)));
                            }
                            let highlighted = SyntaxHighlighter::highlight(
                                &code_block_content,
                                &code_block_lang,
                                theme.is_dark,
                            );
                            if config.code_line_numbers {
                                let numbered = render_code_with_line_numbers(
                                    &code_block_content, true, theme.code_block,
                                );
                                // Use syntax-highlighted spans with line number gutter
                                let total = highlighted.len();
                                let gutter_w = format!("{}", total).len() + 1;
                                for (i, hl_line) in highlighted.into_iter().enumerate() {
                                    let mut spans = vec![Span::styled(
                                        format!("{:>width$} ", i + 1, width = gutter_w),
                                        Style::default().fg(Color::DarkGray),
                                    )];
                                    spans.extend(hl_line.spans.into_iter().map(|s| {
                                        Span::styled(s.content.into_owned(), s.style)
                                    }));
                                    lines.push(Line::from(spans));
                                }
                                drop(numbered); // not used when we have highlighting
                            } else {
                                lines.extend(highlighted);
                            }
                            lines.push(Line::from(Span::styled(
                                code_block_footer(40),
                                theme.code_block_border,
                            )));
                        } else {
                            lines.push(Line::from(Span::styled(
                                code_block_header("", 40),
                                theme.code_block_border,
                            )));
                            if config.code_line_numbers {
                                let numbered = render_code_with_line_numbers(
                                    &code_block_content, true, theme.code_block,
                                );
                                lines.extend(numbered);
                            } else {
                                for code_line in code_block_content.lines() {
                                    lines.push(Line::from(Span::styled(
                                        format!("  {}", code_line),
                                        theme.code_block,
                                    )));
                                }
                            }
                            lines.push(Line::from(Span::styled(
                                code_block_footer(40),
                                theme.code_block_border,
                            )));
                        }
                        code_block_content.clear();
                    }
                    TagEnd::BlockQuote(_) => {
                        quote_depth = quote_depth.saturating_sub(1);
                        if quote_depth == 0 {
                            in_quote = false;
                        }
                    }
                    TagEnd::List(_) => {
                        list_stack.pop();
                        list_item_index.pop();
                    }
                    TagEnd::Item => {
                        if let Some(idx) = list_item_index.last_mut() {
                            *idx += 1;
                        }
                        lines.push(Line::from(std::mem::take(&mut current_spans)));
                    }
                    TagEnd::Link => {
                        in_link = false;
                        if config.clickable_links && !link_url.is_empty() {
                            let link_spans = render_link_text(&link_text, &link_url, theme);
                            // Replace the link text span with styled version
                            // Remove last span (the plain link text) and replace
                            if !current_spans.is_empty() {
                                current_spans.pop(); // remove the plain text span
                            }
                            current_spans.extend(link_spans);
                        } else if !link_url.is_empty() {
                            current_spans.push(Span::styled(
                                format!(" ({})", link_url),
                                Style::default().fg(Color::DarkGray),
                            ));
                        }
                        link_url.clear();
                        link_text.clear();
                    }
                    TagEnd::Table => {
                        if let Some(ts) = table_state.take() {
                            let table_lines = Self::render_table(&ts, theme);
                            lines.extend(table_lines);
                        }
                    }
                    TagEnd::TableHead => {
                        if let Some(ref mut ts) = table_state {
                            ts.in_header = false;
                        }
                    }
                    TagEnd::TableRow => {
                        if let Some(ref mut ts) = table_state {
                            if !ts.in_header {
                                let row = std::mem::take(&mut ts.current_row);
                                ts.rows.push(row);
                            }
                        }
                    }
                    TagEnd::TableCell => {
                        in_table_cell = false;
                        if let Some(ref mut ts) = table_state {
                            if ts.in_header {
                                ts.header_cells.push(cell_text.clone());
                            } else {
                                ts.current_row.push(cell_text.clone());
                            }
                        }
                        cell_text.clear();
                    }
                    TagEnd::Paragraph => {
                        if !current_spans.is_empty() {
                            // Apply word wrapping if configured
                            if config.max_width > 0 {
                                let text: String = current_spans.iter()
                                    .map(|s| s.content.to_string())
                                    .collect();
                                let style = current_spans.first()
                                    .map(|s| s.style)
                                    .unwrap_or_default();
                                let wrapped = word_wrap(&text, config.max_width);
                                for wl in wrapped {
                                    lines.push(Line::from(Span::styled(wl, style)));
                                }
                                current_spans.clear();
                            } else {
                                lines.push(Line::from(std::mem::take(&mut current_spans)));
                            }
                        }
                        lines.push(Line::from(""));
                    }
                    _ => {}
                },
                Event::Text(text) => {
                    if in_table_cell {
                        cell_text.push_str(&text);
                        continue;
                    }
                    if in_code_block {
                        code_block_content.push_str(&text);
                        continue;
                    }
                    if in_link {
                        link_text.push_str(&text);
                    }
                    let style = Self::compute_style(
                        theme, in_bold, in_italic, in_strikethrough,
                        in_heading, false, in_quote, in_link,
                    );
                    if in_quote {
                        let prefix = "│ ".repeat(quote_depth);
                        for line_text in text.split('\n') {
                            current_spans.push(Span::styled(
                                format!("{}{}", prefix, line_text),
                                style,
                            ));
                        }
                    } else {
                        current_spans.push(Span::styled(text.to_string(), style));
                    }
                }
                Event::Code(code) => {
                    if in_table_cell {
                        cell_text.push_str(&format!("`{}`", code));
                        continue;
                    }
                    current_spans.push(Span::styled(
                        format!(" {} ", code),
                        theme.code_inline,
                    ));
                }
                Event::SoftBreak | Event::HardBreak => {
                    if !current_spans.is_empty() {
                        lines.push(Line::from(std::mem::take(&mut current_spans)));
                    }
                }
                Event::Rule => {
                    let width = config.max_width.max(32).min(80);
                    lines.push(Line::from(Span::styled(
                        horizontal_rule(width),
                        theme.border,
                    )));
                }
                Event::TaskListMarker(checked) => {
                    if config.task_lists {
                        let marker = if checked { "☑ " } else { "☐ " };
                        current_spans.push(Span::styled(marker.to_string(), theme.list_bullet));
                    }
                }
                _ => {}
            }
        }

        if !current_spans.is_empty() {
            lines.push(Line::from(current_spans));
        }

        lines
    }

    /// 将 Markdown 文本渲染为带样式的行列表
    pub fn render<'a>(text: &str, theme: &Theme) -> Vec<Line<'a>> {
        // 启用表格扩展
        let options = Options::ENABLE_TABLES
            | Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_TASKLISTS;
        let parser = Parser::new_ext(text, options);
        let mut lines: Vec<Line> = Vec::new();
        let mut current_spans: Vec<Span> = Vec::new();

        // 样式栈
        let mut in_bold = false;
        let mut in_italic = false;
        let mut in_strikethrough = false;
        let mut in_code_block = false;
        let mut in_heading = false;
        let mut in_quote = false;
        let mut in_link = false;
        let mut link_url = String::new();
        let mut code_block_lang = String::new();
        let mut code_block_content = String::new();
        let mut list_stack: Vec<Option<u64>> = Vec::new(); // None=无序, Some(n)=有序(起始值)
        let mut list_item_index: Vec<u64> = Vec::new();
        let mut quote_depth: usize = 0;

        // 表格状态
        let mut table_state: Option<TableState> = None;
        let mut in_table_cell = false;
        let mut cell_text = String::new();

        for event in parser {
            match event {
                // ── 标签开始 ──
                Event::Start(tag) => match tag {
                    Tag::Heading { level, .. } => {
                        in_heading = true;
                        let prefix = match level {
                            HeadingLevel::H1 => "# ",
                            HeadingLevel::H2 => "## ",
                            HeadingLevel::H3 => "### ",
                            HeadingLevel::H4 => "#### ",
                            HeadingLevel::H5 => "##### ",
                            HeadingLevel::H6 => "###### ",
                        };
                        current_spans.push(Span::styled(
                            prefix.to_string(),
                            theme.heading,
                        ));
                    }
                    Tag::Strong => { in_bold = true; }
                    Tag::Emphasis => { in_italic = true; }
                    Tag::Strikethrough => { in_strikethrough = true; }
                    Tag::CodeBlock(kind) => {
                        if !current_spans.is_empty() {
                            lines.push(Line::from(std::mem::take(&mut current_spans)));
                        }
                        in_code_block = true;
                        code_block_content.clear();
                        code_block_lang = match kind {
                            pulldown_cmark::CodeBlockKind::Fenced(lang) => lang.to_string(),
                            _ => String::new(),
                        };
                    }
                    Tag::BlockQuote(_) => {
                        quote_depth += 1;
                        in_quote = true;
                    }
                    Tag::List(start) => {
                        list_stack.push(start);
                        list_item_index.push(start.unwrap_or(0));
                    }
                    Tag::Item => {
                        let depth = list_stack.len();
                        let indent = "  ".repeat(depth.saturating_sub(1));

                        let bullet = if let Some(kind) = list_stack.last() {
                            if let Some(_start) = kind {
                                // 有序列表
                                let idx = list_item_index.last().copied().unwrap_or(1);
                                format!("{}{}. ", indent, idx)
                            } else {
                                // 无序列表
                                let marker = match depth {
                                    1 => "•",
                                    2 => "◦",
                                    _ => "▪",
                                };
                                format!("{}{} ", indent, marker)
                            }
                        } else {
                            format!("{}• ", indent)
                        };

                        current_spans.push(Span::styled(bullet, theme.list_bullet));
                    }
                    Tag::Link { dest_url, .. } => {
                        in_link = true;
                        link_url = dest_url.to_string();
                    }
                    Tag::Table(alignments) => {
                        if !current_spans.is_empty() {
                            lines.push(Line::from(std::mem::take(&mut current_spans)));
                        }
                        table_state = Some(TableState::new(alignments));
                    }
                    Tag::TableHead => {
                        if let Some(ref mut ts) = table_state {
                            ts.in_header = true;
                        }
                    }
                    Tag::TableRow => {}
                    Tag::TableCell => {
                        in_table_cell = true;
                        cell_text.clear();
                    }
                    Tag::Paragraph => {}
                    _ => {}
                },

                // ── 标签结束 ──
                Event::End(tag_end) => match tag_end {
                    TagEnd::Heading(_) => {
                        in_heading = false;
                        lines.push(Line::from(std::mem::take(&mut current_spans)));
                    }
                    TagEnd::Strong => { in_bold = false; }
                    TagEnd::Emphasis => { in_italic = false; }
                    TagEnd::Strikethrough => { in_strikethrough = false; }
                    TagEnd::CodeBlock => {
                        in_code_block = false;

                        // 检测 diff 内容
                        let is_diff = code_block_lang == "diff"
                            || DiffRenderer::is_diff(&code_block_content);

                        if is_diff {
                            // Diff 渲染
                            let label = "─── diff ───".to_string();
                            lines.push(Line::from(Span::styled(label, theme.code_block_border)));
                            let diff_lines = DiffRenderer::render(&code_block_content, theme.is_dark);
                            lines.extend(diff_lines);
                            let stats = DiffRenderer::diff_stats(&code_block_content);
                            lines.push(Line::from(Span::styled(
                                format!("──── {} ────", stats),
                                theme.code_block_border,
                            )));
                        } else if !code_block_lang.is_empty() {
                            // 语法高亮代码块
                            let label = format!("─── {} ───", code_block_lang);
                            lines.push(Line::from(Span::styled(label, theme.code_block_border)));
                            let highlighted = SyntaxHighlighter::highlight(
                                &code_block_content,
                                &code_block_lang,
                                theme.is_dark,
                            );
                            lines.extend(highlighted);
                            lines.push(Line::from(Span::styled(
                                "────────────".to_string(),
                                theme.code_block_border,
                            )));
                        } else {
                            // 无语言标记：普通代码块
                            lines.push(Line::from(Span::styled(
                                "─── code ───".to_string(),
                                theme.code_block_border,
                            )));
                            for code_line in code_block_content.lines() {
                                lines.push(Line::from(Span::styled(
                                    format!("  {}", code_line),
                                    theme.code_block,
                                )));
                            }
                            lines.push(Line::from(Span::styled(
                                "────────────".to_string(),
                                theme.code_block_border,
                            )));
                        }

                        code_block_content.clear();
                    }
                    TagEnd::BlockQuote(_) => {
                        quote_depth = quote_depth.saturating_sub(1);
                        if quote_depth == 0 {
                            in_quote = false;
                        }
                    }
                    TagEnd::List(_) => {
                        list_stack.pop();
                        list_item_index.pop();
                    }
                    TagEnd::Item => {
                        // 递增有序列表编号
                        if let Some(idx) = list_item_index.last_mut() {
                            *idx += 1;
                        }
                        lines.push(Line::from(std::mem::take(&mut current_spans)));
                    }
                    TagEnd::Link => {
                        in_link = false;
                        // OSC 8 超链接在终端显示为可点击（如果终端支持）
                        // 格式: \x1b]8;;URL\x1b\\TEXT\x1b]8;;\x1b\\
                        // 但 ratatui 不直接支持 OSC 8，我们在链接文本后附加 URL
                        if !link_url.is_empty() {
                            current_spans.push(Span::styled(
                                format!(" ({})", link_url),
                                Style::default().fg(Color::DarkGray),
                            ));
                        }
                        link_url.clear();
                    }
                    TagEnd::Table => {
                        if let Some(ts) = table_state.take() {
                            let table_lines = Self::render_table(&ts, theme);
                            lines.extend(table_lines);
                        }
                    }
                    TagEnd::TableHead => {
                        if let Some(ref mut ts) = table_state {
                            ts.in_header = false;
                        }
                    }
                    TagEnd::TableRow => {
                        if let Some(ref mut ts) = table_state {
                            if ts.in_header {
                                // 表头行已通过 TableCell 积累
                            } else {
                                let row = std::mem::take(&mut ts.current_row);
                                ts.rows.push(row);
                            }
                        }
                    }
                    TagEnd::TableCell => {
                        in_table_cell = false;
                        if let Some(ref mut ts) = table_state {
                            if ts.in_header {
                                ts.header_cells.push(cell_text.clone());
                            } else {
                                ts.current_row.push(cell_text.clone());
                            }
                        }
                        cell_text.clear();
                    }
                    TagEnd::Paragraph => {
                        if !current_spans.is_empty() {
                            lines.push(Line::from(std::mem::take(&mut current_spans)));
                        }
                        lines.push(Line::from(""));
                    }
                    _ => {}
                },

                // ── 文本内容 ──
                Event::Text(text) => {
                    // 表格单元格收集
                    if in_table_cell {
                        cell_text.push_str(&text);
                        continue;
                    }

                    if in_code_block {
                        code_block_content.push_str(&text);
                        continue;
                    }

                    let style = Self::compute_style(
                        theme, in_bold, in_italic, in_strikethrough,
                        in_heading, false, in_quote, in_link,
                    );

                    if in_quote {
                        let prefix = "│ ".repeat(quote_depth);
                        for line_text in text.split('\n') {
                            current_spans.push(Span::styled(
                                format!("{}{}", prefix, line_text),
                                style,
                            ));
                        }
                    } else {
                        current_spans.push(Span::styled(text.to_string(), style));
                    }
                }

                // ── 行内代码 ──
                Event::Code(code) => {
                    if in_table_cell {
                        cell_text.push_str(&format!("`{}`", code));
                        continue;
                    }
                    current_spans.push(Span::styled(
                        format!(" {} ", code),
                        theme.code_inline,
                    ));
                }

                // ── 换行 ──
                Event::SoftBreak | Event::HardBreak => {
                    if !current_spans.is_empty() {
                        lines.push(Line::from(std::mem::take(&mut current_spans)));
                    }
                }

                // ── 分隔线 ──
                Event::Rule => {
                    lines.push(Line::from(Span::styled(
                        "────────────────────────────────".to_string(),
                        theme.border,
                    )));
                }

                // ── 任务列表标记 ──
                Event::TaskListMarker(checked) => {
                    let marker = if checked { "☑ " } else { "☐ " };
                    current_spans.push(Span::styled(
                        marker.to_string(),
                        theme.list_bullet,
                    ));
                }

                _ => {}
            }
        }

        // 提交剩余 spans
        if !current_spans.is_empty() {
            lines.push(Line::from(current_spans));
        }

        lines
    }

    /// 渲染表格为 Line 列表
    fn render_table<'a>(table: &TableState, theme: &Theme) -> Vec<Line<'a>> {
        let mut lines = Vec::new();
        let num_cols = table.header_cells.len();
        if num_cols == 0 {
            return lines;
        }

        // 计算每列最大宽度
        let mut col_widths = vec![0usize; num_cols];
        for (i, cell) in table.header_cells.iter().enumerate() {
            if i < num_cols {
                col_widths[i] = col_widths[i].max(Self::display_width(cell));
            }
        }
        for row in &table.rows {
            for (i, cell) in row.iter().enumerate() {
                if i < num_cols {
                    col_widths[i] = col_widths[i].max(Self::display_width(cell));
                }
            }
        }

        // 限制最大列宽
        for w in col_widths.iter_mut() {
            *w = (*w).clamp(3, 40);
        }

        // 绘制顶部边框
        let top_border = Self::table_border_line(&col_widths, '┌', '┬', '┐', '─');
        lines.push(Line::from(Span::styled(top_border, theme.table_border)));

        // 绘制表头
        let header_line = Self::table_data_line(
            &table.header_cells, &col_widths, &table.alignments, theme.table_header,
        );
        lines.push(header_line);

        // 表头分隔线
        let sep = Self::table_border_line(&col_widths, '├', '┼', '┤', '─');
        lines.push(Line::from(Span::styled(sep, theme.table_border)));

        // 绘制数据行
        for row in &table.rows {
            let row_line = Self::table_data_line(
                row, &col_widths, &table.alignments, theme.table_cell,
            );
            lines.push(row_line);
        }

        // 底部边框
        let bottom = Self::table_border_line(&col_widths, '└', '┴', '┘', '─');
        lines.push(Line::from(Span::styled(bottom, theme.table_border)));

        lines
    }

    /// 生成表格边框行
    fn table_border_line(
        widths: &[usize],
        left: char,
        mid: char,
        right: char,
        fill: char,
    ) -> String {
        let mut s = String::new();
        s.push(left);
        for (i, w) in widths.iter().enumerate() {
            for _ in 0..*w + 2 {
                s.push(fill);
            }
            if i < widths.len() - 1 {
                s.push(mid);
            }
        }
        s.push(right);
        s
    }

    /// 生成表格数据行
    fn table_data_line<'a>(
        cells: &[String],
        widths: &[usize],
        alignments: &[Alignment],
        style: Style,
    ) -> Line<'a> {
        let mut spans = Vec::new();
        spans.push(Span::styled("│".to_string(), Style::default().fg(Color::DarkGray)));

        for (i, width) in widths.iter().enumerate() {
            let cell_text = cells.get(i).map(|s| s.as_str()).unwrap_or("");
            let alignment = alignments.get(i).copied().unwrap_or(Alignment::None);
            let padded = Self::pad_cell(cell_text, *width, alignment);
            spans.push(Span::styled(format!(" {} ", padded), style));
            spans.push(Span::styled("│".to_string(), Style::default().fg(Color::DarkGray)));
        }

        Line::from(spans)
    }

    /// 按对齐方式填充单元格
    fn pad_cell(text: &str, width: usize, alignment: Alignment) -> String {
        let text_width = Self::display_width(text);
        let truncated = if text_width > width {
            let mut s = String::new();
            let mut w = 0;
            for ch in text.chars() {
                let cw = if ch > '\u{FF}' { 2 } else { 1 };
                if w + cw > width.saturating_sub(1) {
                    s.push('…');
                    break;
                }
                s.push(ch);
                w += cw;
            }
            s
        } else {
            text.to_string()
        };

        let tw = Self::display_width(&truncated);
        let padding = width.saturating_sub(tw);

        match alignment {
            Alignment::Right => {
                format!("{}{}", " ".repeat(padding), truncated)
            }
            Alignment::Center => {
                let left = padding / 2;
                let right = padding - left;
                format!("{}{}{}", " ".repeat(left), truncated, " ".repeat(right))
            }
            _ => {
                format!("{}{}", truncated, " ".repeat(padding))
            }
        }
    }

    /// 计算显示宽度（CJK 字符占 2 格）
    fn display_width(s: &str) -> usize {
        s.chars().map(|c| if c > '\u{FF}' { 2 } else { 1 }).sum()
    }

    /// 根据当前格式状态计算样式
    #[allow(clippy::too_many_arguments)]
    fn compute_style(
        theme: &Theme,
        bold: bool,
        italic: bool,
        strikethrough: bool,
        heading: bool,
        _code_block: bool,
        quote: bool,
        link: bool,
    ) -> Style {
        if heading {
            return theme.heading;
        }
        if link {
            return theme.link;
        }
        if quote {
            return theme.quote;
        }

        let mut style = theme.assistant_message;
        if bold {
            style = style.add_modifier(Modifier::BOLD);
        }
        if italic {
            style = style.add_modifier(Modifier::ITALIC);
        }
        if strikethrough {
            style = style.add_modifier(Modifier::CROSSED_OUT);
        }
        style
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dark() -> Theme {
        Theme::dark()
    }

    #[test]
    fn test_basic_rendering() {
        let md = "Hello **world**";
        let lines = MarkdownRenderer::render(md, &dark());
        assert!(!lines.is_empty());
    }

    #[test]
    fn test_heading_rendering() {
        let md = "# Title\n## Subtitle";
        let lines = MarkdownRenderer::render(md, &dark());
        // 应该有标题行
        let text: String = lines.iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.to_string()))
            .collect();
        assert!(text.contains("# "));
        assert!(text.contains("## "));
    }

    #[test]
    fn test_code_block_with_language() {
        let md = "```rust\nfn main() {}\n```";
        let lines = MarkdownRenderer::render(md, &dark());
        let text: String = lines.iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.to_string()))
            .collect();
        assert!(text.contains("rust"));
    }

    #[test]
    fn test_diff_code_block() {
        let md = "```diff\n+added\n-removed\n```";
        let lines = MarkdownRenderer::render(md, &dark());
        let text: String = lines.iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.to_string()))
            .collect();
        assert!(text.contains("diff"));
    }

    #[test]
    fn test_inline_code() {
        let md = "Use `println!` to print";
        let lines = MarkdownRenderer::render(md, &dark());
        let text: String = lines.iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.to_string()))
            .collect();
        assert!(text.contains("println!"));
    }

    #[test]
    fn test_unordered_list() {
        let md = "- item 1\n- item 2\n- item 3";
        let lines = MarkdownRenderer::render(md, &dark());
        // 应该有 3 个列表项
        let bullet_count = lines.iter()
            .flat_map(|l| l.spans.iter())
            .filter(|s| s.content.contains('•'))
            .count();
        assert_eq!(bullet_count, 3);
    }

    #[test]
    fn test_ordered_list() {
        let md = "1. first\n2. second\n3. third";
        let lines = MarkdownRenderer::render(md, &dark());
        let text: String = lines.iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.to_string()))
            .collect();
        assert!(text.contains("1."));
        assert!(text.contains("2."));
    }

    #[test]
    fn test_table_rendering() {
        let md = "| Name | Age |\n|------|-----|\n| Alice | 30 |\n| Bob | 25 |";
        let lines = MarkdownRenderer::render(md, &dark());
        let text: String = lines.iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.to_string()))
            .collect();
        assert!(text.contains("Alice"));
        assert!(text.contains("Bob"));
        // 应该包含表格边框字符
        assert!(text.contains("┌") || text.contains("│"));
    }

    #[test]
    fn test_blockquote() {
        let md = "> This is a quote";
        let lines = MarkdownRenderer::render(md, &dark());
        let text: String = lines.iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.to_string()))
            .collect();
        assert!(text.contains("│"));
    }

    #[test]
    fn test_link_rendering() {
        let md = "[example](https://example.com)";
        let lines = MarkdownRenderer::render(md, &dark());
        let text: String = lines.iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.to_string()))
            .collect();
        assert!(text.contains("example"));
        assert!(text.contains("https://example.com"));
    }

    #[test]
    fn test_horizontal_rule() {
        let md = "above\n\n---\n\nbelow";
        let lines = MarkdownRenderer::render(md, &dark());
        let has_rule = lines.iter().any(|l| {
            l.spans.iter().any(|s| s.content.contains("────"))
        });
        assert!(has_rule);
    }

    #[test]
    fn test_strikethrough() {
        let md = "~~deleted~~";
        let lines = MarkdownRenderer::render(md, &dark());
        assert!(!lines.is_empty());
    }

    #[test]
    fn test_display_width() {
        assert_eq!(MarkdownRenderer::display_width("hello"), 5);
        assert_eq!(MarkdownRenderer::display_width("你好"), 4);
        assert_eq!(MarkdownRenderer::display_width("hi你"), 4);
    }

    #[test]
    fn test_pad_cell_left() {
        let padded = MarkdownRenderer::pad_cell("hi", 10, Alignment::None);
        assert_eq!(padded.len(), 10);
        assert!(padded.starts_with("hi"));
    }

    #[test]
    fn test_pad_cell_right() {
        let padded = MarkdownRenderer::pad_cell("hi", 10, Alignment::Right);
        assert_eq!(padded.len(), 10);
        assert!(padded.ends_with("hi"));
    }

    #[test]
    fn test_pad_cell_center() {
        let padded = MarkdownRenderer::pad_cell("hi", 10, Alignment::Center);
        assert_eq!(padded.len(), 10);
    }

    #[test]
    fn test_empty_markdown() {
        let lines = MarkdownRenderer::render("", &dark());
        assert!(lines.is_empty());
    }

    #[test]
    fn test_task_list() {
        let md = "- [x] done\n- [ ] todo";
        let lines = MarkdownRenderer::render(md, &dark());
        let text: String = lines.iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.to_string()))
            .collect();
        assert!(text.contains("☑") || text.contains("☐"));
    }

    #[test]
    fn test_render_with_config_defaults() {
        let config = RenderConfig::default();
        let md = "Hello **world**";
        let lines = MarkdownRenderer::render_with_config(md, &dark(), &config);
        assert!(!lines.is_empty());
    }

    #[test]
    fn test_word_wrap() {
        let result = word_wrap("hello world foo bar", 12);
        assert!(result.len() >= 2);
        for line in &result {
            assert!(display_width_str(line) <= 12 || !line.contains(' '));
        }
    }

    #[test]
    fn test_word_wrap_no_limit() {
        let text = "hello world";
        let result = word_wrap(text, 0);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0], text);
    }

    #[test]
    fn test_word_wrap_single_long_word() {
        let result = word_wrap("superlongword", 5);
        assert_eq!(result.len(), 1); // can't break single word
    }

    #[test]
    fn test_horizontal_rule_min_width() {
        let rule = horizontal_rule(5);
        assert_eq!(rule.chars().count(), 20); // min 20
    }

    #[test]
    fn test_horizontal_rule_max_width() {
        let rule = horizontal_rule(200);
        assert_eq!(rule.chars().count(), 80); // max 80
    }

    #[test]
    fn test_code_block_header_with_lang() {
        let header = code_block_header("rust", 40);
        assert!(header.contains("rust"));
        assert!(header.starts_with("───"));
    }

    #[test]
    fn test_code_block_header_no_lang() {
        let header = code_block_header("", 40);
        assert!(header.contains("code"));
    }

    #[test]
    fn test_render_config_with_line_numbers() {
        let config = RenderConfig {
            code_line_numbers: true,
            ..Default::default()
        };
        let md = "```rust\nfn main() {\n    println!(\"hello\");\n}\n```";
        let lines = MarkdownRenderer::render_with_config(md, &dark(), &config);
        let text: String = lines.iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.to_string()))
            .collect();
        // Should contain line numbers
        assert!(text.contains("1") && text.contains("2"));
    }

    #[test]
    fn test_render_config_with_max_width() {
        let config = RenderConfig {
            max_width: 30,
            ..Default::default()
        };
        let md = "This is a very long paragraph that should be wrapped to fit within the configured maximum width.";
        let lines = MarkdownRenderer::render_with_config(md, &dark(), &config);
        // Should have multiple lines due to wrapping
        let non_empty: Vec<_> = lines.iter()
            .filter(|l| !l.spans.is_empty())
            .collect();
        assert!(non_empty.len() > 1);
    }

    #[test]
    fn test_heading_underline_h1() {
        let config = RenderConfig::default();
        let md = "# Title";
        let lines = MarkdownRenderer::render_with_config(md, &dark(), &config);
        let text: String = lines.iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.to_string()))
            .collect();
        assert!(text.contains("═")); // H1 underline
    }

    #[test]
    fn test_heading_underline_h2() {
        let config = RenderConfig::default();
        let md = "## Subtitle";
        let lines = MarkdownRenderer::render_with_config(md, &dark(), &config);
        let text: String = lines.iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.to_string()))
            .collect();
        assert!(text.contains("─")); // H2 underline
    }

    #[test]
    fn test_nested_blockquote_config() {
        let config = RenderConfig::default();
        let md = "> level 1\n>> level 2";
        let lines = MarkdownRenderer::render_with_config(md, &dark(), &config);
        let text: String = lines.iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.to_string()))
            .collect();
        // Should have nested quote markers
        assert!(text.contains("│"));
    }

    #[test]
    fn test_link_rendering_config() {
        let config = RenderConfig {
            clickable_links: true,
            ..Default::default()
        };
        let md = "[Example](https://example.com)";
        let lines = MarkdownRenderer::render_with_config(md, &dark(), &config);
        let text: String = lines.iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.to_string()))
            .collect();
        assert!(text.contains("Example"));
        assert!(text.contains("example.com"));
    }

    #[test]
    fn test_render_code_with_line_numbers() {
        let code = "line1\nline2\nline3";
        let lines = render_code_with_line_numbers(code, true, Style::default());
        assert_eq!(lines.len(), 3);
        // Each line should have 2 spans (line number + content)
        assert!(lines[0].spans.len() >= 2);
    }

    #[test]
    fn test_render_code_without_line_numbers() {
        let code = "line1\nline2";
        let lines = render_code_with_line_numbers(code, false, Style::default());
        assert_eq!(lines.len(), 2);
        // Each line should have 1 span
        assert_eq!(lines[0].spans.len(), 1);
    }

    #[test]
    fn test_display_width_str() {
        assert_eq!(display_width_str("hello"), 5);
        assert_eq!(display_width_str("你好"), 4);
        assert_eq!(display_width_str(""), 0);
    }

    #[test]
    fn test_render_config_default() {
        let config = RenderConfig::default();
        assert_eq!(config.max_width, 0);
        assert!(!config.code_line_numbers);
        assert!(config.clickable_links);
        assert!(config.show_code_labels);
        assert!(config.unicode_tables);
        assert!(config.task_lists);
    }
}
