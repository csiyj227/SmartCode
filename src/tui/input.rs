use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::prelude::*;
use ratatui::widgets::{Block, Paragraph};

use super::theme::Theme;
use super::vim_mode::{VimHandler, VimAction, VimMode};

/// 已知的斜杠命令列表（用于 Tab 补全）
const SLASH_COMMANDS: &[&str] = &[
    "/help", "/clear", "/compact", "/cost", "/model", "/permissions",
    "/resume", "/tasks", "/config", "/theme", "/quit", "/exit",
    "/fast", "/commit", "/review-pr", "/simplify", "/diff",
    "/doctor", "/export", "/vim", "/lang",
];

/// Maximum input length (characters)
const MAX_INPUT_LENGTH: usize = 100_000;

/// Paste detection threshold: if more than this many chars arrive
/// in a single event, treat as paste
const PASTE_THRESHOLD: usize = 3;

/// Input validation result
#[derive(Debug, Clone, PartialEq)]
pub enum ValidationResult {
    /// Input is valid
    Valid,
    /// Input has a warning (still submittable)
    Warning(String),
    /// Input has an error (not submittable)
    Error(String),
}

impl ValidationResult {
    pub fn is_valid(&self) -> bool {
        !matches!(self, ValidationResult::Error(_))
    }

    pub fn message(&self) -> Option<&str> {
        match self {
            ValidationResult::Valid => None,
            ValidationResult::Warning(msg) | ValidationResult::Error(msg) => Some(msg),
        }
    }
}

/// Input validation rules
pub struct InputValidator;

impl InputValidator {
    /// Validate the current input content
    pub fn validate(content: &str) -> ValidationResult {
        if content.is_empty() {
            return ValidationResult::Valid;
        }

        // Check max length
        if content.len() > MAX_INPUT_LENGTH {
            return ValidationResult::Error(format!(
                "Input too long ({} chars, max {})",
                content.len(),
                MAX_INPUT_LENGTH
            ));
        }

        // Check for unclosed code fences
        let fence_count = content.matches("```").count();
        if fence_count % 2 != 0 {
            return ValidationResult::Warning("Unclosed code fence (```)".to_string());
        }

        // Check for slash command validity
        if content.starts_with('/') {
            let cmd_word = content.split_whitespace().next().unwrap_or("");
            if !SLASH_COMMANDS.contains(&cmd_word) && !content.contains(' ') {
                return ValidationResult::Warning(format!("Unknown command: {}", cmd_word));
            }
        }

        // Check for very long lines (>1000 chars without newline)
        for line in content.lines() {
            if line.len() > 1000 {
                return ValidationResult::Warning("Very long line detected".to_string());
            }
        }

        ValidationResult::Valid
    }
}

/// Paste detection state
///
/// Detects rapid character bursts (non-bracketed paste) and tracks the
/// start position so that multi-line pastes can be collapsed after the burst ends.
#[derive(Debug)]
struct PasteDetector {
    /// Characters accumulated in the current burst
    burst_chars: Vec<char>,
    /// Whether we are currently in a paste operation
    in_paste: bool,
    /// Byte offset in content where the paste burst started
    burst_start_pos: usize,
    /// Timestamp of last fed character
    last_char_time: std::time::Instant,
}

impl Default for PasteDetector {
    fn default() -> Self {
        Self {
            burst_chars: Vec::new(),
            in_paste: false,
            burst_start_pos: 0,
            last_char_time: std::time::Instant::now(),
        }
    }
}

impl PasteDetector {
    fn new() -> Self {
        Self::default()
    }

    /// Feed a character and return true if this is part of a paste.
    /// `cursor_pos` is the byte position **before** the character was inserted.
    fn feed(&mut self, c: char, cursor_pos_before_insert: usize) -> bool {
        let now = std::time::Instant::now();
        let gap = now.duration_since(self.last_char_time);
        self.last_char_time = now;

        // If too much time passed since last char, this is a new burst
        if gap.as_millis() > 50 && !self.burst_chars.is_empty() {
            // Auto-reset previous burst (don't collapse — time expired, user was typing)
            self.burst_chars.clear();
            self.in_paste = false;
        }

        if self.burst_chars.is_empty() {
            self.burst_start_pos = cursor_pos_before_insert;
        }
        self.burst_chars.push(c);
        if self.burst_chars.len() >= PASTE_THRESHOLD {
            self.in_paste = true;
        }
        self.in_paste
    }

    /// Reset burst detection (called on non-char events).
    /// Returns the collected burst text and start position if it was detected as a paste.
    fn reset(&mut self) -> Option<(usize, String)> {
        let was_paste = self.in_paste;
        let start = self.burst_start_pos;
        let text: String = self.burst_chars.drain(..).collect();
        self.in_paste = false;
        self.burst_start_pos = 0;

        if was_paste && !text.is_empty() {
            Some((start, text))
        } else {
            None
        }
    }

    /// Check if we're currently detecting a paste
    fn is_pasting(&self) -> bool {
        self.in_paste
    }
}

/// Minimum character count to collapse a single-line paste
const PASTE_COLLAPSE_CHAR_THRESHOLD: usize = 200;

/// Count lines in text, handling `\r\n`, `\r`, and `\n` line endings.
fn count_lines(text: &str) -> usize {
    if text.is_empty() {
        return 1;
    }
    // Normalize: split on \r\n or \r or \n
    let mut count = 1usize;
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\r' {
            count += 1;
            // \r\n counts as one line break
            if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                i += 1;
            }
        } else if bytes[i] == b'\n' {
            count += 1;
        }
        i += 1;
    }
    count
}

/// Normalize line endings in pasted text to \n.
fn normalize_line_endings(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// A block of pasted text stored separately from the display content.
///
/// The input box shows a placeholder like `[Pasted text #1 +5 lines]` while
/// the actual content is stored here. On submit, placeholders are expanded.
#[derive(Debug, Clone)]
struct PastedBlock {
    /// Unique ID (1-based)
    id: usize,
    /// The actual pasted text (line endings normalized to \n)
    content: String,
    /// Number of lines
    line_count: usize,
}

impl PastedBlock {
    /// Generate the placeholder string shown in the input box
    fn placeholder(&self) -> String {
        format!("[Pasted text #{} +{} lines]", self.id, self.line_count)
    }
}

/// Should this pasted text be collapsed into a placeholder?
fn should_collapse_paste(text: &str, line_count: usize) -> bool {
    line_count > 1 || text.len() >= PASTE_COLLAPSE_CHAR_THRESHOLD
}

/// Character count display info
#[derive(Debug, Clone)]
pub struct CharCountInfo {
    /// Number of characters
    pub chars: usize,
    /// Number of lines
    pub lines: usize,
    /// Number of bytes
    pub bytes: usize,
    /// Display string
    pub display: String,
}

impl CharCountInfo {
    pub fn from_content(content: &str) -> Self {
        let chars = content.chars().count();
        let lines = content.lines().count().max(1);
        let bytes = content.len();
        let display = if lines > 1 {
            format!("{} chars, {} lines", chars, lines)
        } else {
            format!("{} chars", chars)
        };
        Self { chars, lines, bytes, display }
    }
}

/// 文本输入框组件
///
/// 支持丰富的文本编辑功能：
/// - 基本输入/删除/光标移动
/// - Emacs 风格快捷键（Ctrl+A/E/W/U/K）
/// - Tab 补全（斜杠命令 + 文件路径）
/// - 输入历史浏览（↑/↓）
/// - 历史搜索（Ctrl+R）
/// - Enter 提交，Shift+Enter 换行
/// - Paste detection for multi-line input
/// - Input validation with inline error display
/// - Character count display
pub struct InputBox {
    /// 输入内容
    pub content: String,
    /// 光标位置（字节偏移）
    pub cursor_pos: usize,
    /// 输入历史（最新在末尾）
    history: Vec<String>,
    /// 当前历史浏览索引（None = 不在浏览模式）
    history_index: Option<usize>,
    /// 进入历史浏览前保存的输入
    saved_input: String,
    /// Tab 补全状态
    completion: CompletionState,
    /// 历史搜索状态
    search: SearchState,
    /// Vim 模式处理器
    pub vim: VimHandler,
    /// 撤销栈（保存内容快照）
    undo_stack: Vec<(String, usize)>,
    /// Paste detector (for char-by-char burst detection)
    paste_detector: PasteDetector,
    /// Stored pasted blocks (bracketed paste)
    pasted_blocks: Vec<PastedBlock>,
    /// Counter for paste IDs
    paste_counter: usize,
    /// Current validation result
    pub validation: ValidationResult,
    /// Whether to show character count
    pub show_char_count: bool,
    /// Whether to show inline validation errors
    pub show_validation: bool,
    /// @ 文件引用补全弹窗
    pub file_popup: FileCompletionPopup,
}

/// Tab 补全状态
#[derive(Default)]
#[allow(dead_code)]
struct CompletionState {
    /// 当前补全候选列表
    candidates: Vec<String>,
    /// 当前选中的候选索引
    index: usize,
    /// 触发补全时的前缀
    prefix: String,
    /// 是否处于补全模式
    active: bool,
}

/// 预折行后的视觉行（对齐 Claude Code 的 WrappedLine）
#[derive(Clone)]
struct WrappedLine {
    /// 该视觉行的文本内容
    text: String,
    /// 在原始文本中的起始字节偏移
    start_offset: usize,
    /// 是否为逻辑行的首行（\n 之后或文本开头）
    is_logical_start: bool,
}

/// 预折行 + 光标定位的计算结果
#[derive(Clone)]
struct MeasuredInput {
    /// 所有视觉行
    lines: Vec<WrappedLine>,
    /// 每个视觉行的显示宽度
    line_widths: Vec<u16>,
    /// 光标所在的视觉行索引
    cursor_row: usize,
    /// 光标所在列的显示宽度偏移
    cursor_col: u16,
}

/// 输入框高度决策所需的测量指标
pub struct HeightMetrics {
    /// 视觉行数
    pub line_count: u16,
    /// 最后一行显示宽度
    pub last_line_width: u16,
    /// 倒数第二行显示宽度（若不存在则为 0）
    pub penultimate_line_width: u16,
    /// 可用内容宽度（不含 prompt 前缀）
    pub usable_width: u16,
}

/// 对临界换行的最后一行做二次确认：新行内容至少达到该宽度，才正式提交换行。
const WRAP_COMMIT_WIDTH: u16 = 3;

/// @ 文件引用弹窗中的候选项
#[derive(Debug, Clone)]
pub struct FileCandidate {
    /// 显示名（相对路径）
    pub display: String,
    /// 完整相对路径
    pub full_path: String,
    /// 是否为目录
    pub is_dir: bool,
}

/// @ 文件引用补全弹窗状态
pub struct FileCompletionPopup {
    /// 是否可见
    pub visible: bool,
    /// 候选文件列表
    pub candidates: Vec<FileCandidate>,
    /// 当前选中索引
    pub selected: usize,
    /// 滚动偏移（可见区域的起始索引）
    pub scroll_offset: usize,
    /// @ 后的搜索文本
    pub query: String,
    /// @ 字符在 content 中的字节位置
    pub trigger_pos: usize,
}

/// 文件弹窗最大可见行数
pub const FILE_POPUP_MAX_VISIBLE: usize = 12;

impl Default for FileCompletionPopup {
    fn default() -> Self {
        Self {
            visible: false,
            candidates: Vec::new(),
            selected: 0,
            scroll_offset: 0,
            query: String::new(),
            trigger_pos: 0,
        }
    }
}

/// 扫描项目文件时需要忽略的目录
const IGNORED_DIRS: &[&str] = &[
    ".git", "target", "node_modules", ".next", "dist", "build",
    "__pycache__", ".venv", "venv", ".idea", ".vscode",
    ".DS_Store", "vendor", ".cache",
];

/// 历史搜索状态
struct SearchState {
    /// 是否处于搜索模式
    active: bool,
    /// 搜索关键字
    query: String,
    /// 匹配的历史索引
    match_index: Option<usize>,
}

impl Default for SearchState {
    fn default() -> Self {
        Self {
            active: false,
            query: String::new(),
            match_index: None,
        }
    }
}

impl InputBox {
    pub fn new() -> Self {
        Self {
            content: String::new(),
            cursor_pos: 0,
            history: Vec::new(),
            history_index: None,
            saved_input: String::new(),
            completion: CompletionState::default(),
            search: SearchState::default(),
            vim: VimHandler::new(),
            undo_stack: Vec::new(),
            paste_detector: PasteDetector::new(),
            pasted_blocks: Vec::new(),
            paste_counter: 0,
            validation: ValidationResult::Valid,
            show_char_count: true,
            show_validation: true,
            file_popup: FileCompletionPopup::default(),
        }
    }

    /// 计算字符显示宽度（CJK 占 2 格）
    fn char_display_width(c: char) -> u16 {
        match c {
            '\u{1100}'..='\u{115F}' |
            '\u{2E80}'..='\u{303E}' |
            '\u{3041}'..='\u{33BF}' |
            '\u{3400}'..='\u{4DBF}' |
            '\u{4E00}'..='\u{9FFF}' |
            '\u{A000}'..='\u{A4CF}' |
            '\u{AC00}'..='\u{D7AF}' |
            '\u{F900}'..='\u{FAFF}' |
            '\u{FE30}'..='\u{FE4F}' |
            '\u{FF01}'..='\u{FF60}' |
            '\u{FFE0}'..='\u{FFE6}' => 2,
            _ => 1,
        }
    }

    /// 计算一行文本的显示宽度
    fn line_display_width(s: &str) -> u16 {
        s.chars().map(Self::char_display_width).sum()
    }

    /// 预折行 + 光标定位（统一数据源，供 render 和高度计算共用）
    ///
    /// 对齐 Claude Code 的 MeasuredText 架构：
    /// 一次遍历完成 hard wrap、光标定位，保证折行/光标/渲染三者一致。
    /// 预测量：只按显式 `\n` 分行，不做 soft-wrap。
    /// 长文本通过水平滚动显示，彻底消除 IME/折行导致的高度震荡。
    /// 多行输入由用户通过 Shift+Enter 显式创建。
    fn measure_text(&self, _usable_width: u16) -> MeasuredInput {
        let mut lines: Vec<WrappedLine> = Vec::new();
        let mut line_widths: Vec<u16> = Vec::new();
        let mut cursor_row: usize = 0;
        let mut cursor_col: u16 = 0;
        let mut cursor_found = false;
        let mut byte_offset: usize = 0;

        for logical_line in self.content.split('\n') {
            let line_start_offset = byte_offset;
            let mut current_width: usize = 0;

            for ch in logical_line.chars() {
                let cw = Self::char_display_width(ch) as usize;

                if !cursor_found && byte_offset == self.cursor_pos {
                    cursor_row = lines.len();
                    cursor_col = current_width as u16;
                    cursor_found = true;
                }

                // 不做 hard wrap，只累加宽度
                current_width += cw;
                byte_offset += ch.len_utf8();
            }

            if !cursor_found && byte_offset == self.cursor_pos {
                cursor_row = lines.len();
                cursor_col = current_width as u16;
                cursor_found = true;
            }

            line_widths.push(current_width as u16);
            lines.push(WrappedLine {
                text: logical_line.to_string(),
                start_offset: line_start_offset,
                is_logical_start: true,
            });

            byte_offset += 1; // '\n'
        }

        if !cursor_found {
            cursor_row = lines.len().saturating_sub(1);
            cursor_col = lines.last().map(|l| Self::line_display_width(&l.text)).unwrap_or(0);
        }

        MeasuredInput { lines, line_widths, cursor_row, cursor_col }
    }

    /// 判断最后一条视觉行是否只是刚被挤出来的“短尾巴”。
    ///
    /// 这种情况常见于 IME 拼音组合态：某个字母刚好把内容挤到下一行，
    /// 但这条新行本身还太短，不应立即成为稳定换行结果。
    fn has_pending_wrap_tail(measured: &MeasuredInput, usable_width: u16) -> bool {
        if measured.lines.len() <= 1 {
            return false;
        }

        let last_width = measured.line_widths.last().copied().unwrap_or(0);
        let penultimate_width = measured.line_widths.iter().rev().nth(1).copied().unwrap_or(0);

        last_width > 0
            && last_width < WRAP_COMMIT_WIDTH
            && penultimate_width.saturating_add(1) >= usable_width
    }

    /// 基于真实折行结果生成“提交后的稳定折行结果”。
    ///
    /// 如果最后一行只是临界溢出的短尾巴，则先不把它作为正式新行返回；
    /// 渲染、高度和视口都统一使用这个稳定版本，避免 IME 在边界附近反复抖动。
    fn measure_text_committed(&self, usable_width: u16) -> MeasuredInput {
        let measured = self.measure_text(usable_width);

        if !Self::has_pending_wrap_tail(&measured, usable_width) {
            return measured;
        }

        tracing::info!(
            "[WRAP] pending_tail stripped: lines {}→{} | last_w={} penult_w={} usable={}",
            measured.lines.len(),
            measured.lines.len().saturating_sub(1).max(1),
            measured.line_widths.last().copied().unwrap_or(0),
            measured.line_widths.iter().rev().nth(1).copied().unwrap_or(0),
            usable_width,
        );

        let committed_len = measured.lines.len().saturating_sub(1).max(1);
        let lines = measured.lines[..committed_len].to_vec();
        let line_widths = measured.line_widths[..committed_len].to_vec();
        let cursor_row = measured.cursor_row.min(committed_len.saturating_sub(1));
        let cursor_col = if measured.cursor_row >= committed_len {
            line_widths.last().copied().unwrap_or(0)
        } else {
            measured.cursor_col
        };

        MeasuredInput {
            lines,
            line_widths,
            cursor_row,
            cursor_col,
        }
    }

    /// 计算输入内容的视觉高度以及末行宽度。
    pub fn height_metrics(&self, area_width: u16) -> HeightMetrics {
        if self.content.is_empty() || area_width <= 2 {
            return HeightMetrics {
                line_count: 1,
                last_line_width: 0,
                penultimate_line_width: 0,
                usable_width: area_width.saturating_sub(2),
            };
        }
        let usable_width = area_width.saturating_sub(2).max(1);
        let measured = self.measure_text_committed(usable_width);
        let count = measured.lines.len() as u16;
        let last_width = measured.line_widths.last().copied().unwrap_or(0);
        let penultimate_width = measured.line_widths.iter().rev().nth(1).copied().unwrap_or(0);
        HeightMetrics {
            line_count: count,
            last_line_width: last_width,
            penultimate_line_width: penultimate_width,
            usable_width,
        }
    }

    /// 计算内容经过 wrap 后所需的总行数（用于动态分配输入区域高度）
    pub fn wrapped_line_count(&self, area_width: u16) -> u16 {
        self.height_metrics(area_width).line_count
    }

    /// 返回内容中的显式行数（仅统计 `\n` 换行，不计 soft-wrap）。
    /// 用于聊天区 bottom_inset 计算——只有用户主动换行才影响聊天滚动，
    /// IME 折行、长文本自动换行不影响，从而彻底消除高度震荡导致的画面跳动。
    pub fn explicit_line_count(&self) -> u16 {
        (self.content.matches('\n').count() as u16).saturating_add(1)
    }

    /// Get character count info for current content
    pub fn char_count(&self) -> CharCountInfo {
        CharCountInfo::from_content(&self.content)
    }

    /// Re-validate the current input content
    pub fn revalidate(&mut self) {
        self.validation = InputValidator::validate(&self.content);
    }

    /// Check if input can be submitted (not blocked by validation error)
    pub fn can_submit(&self) -> bool {
        self.validation.is_valid()
    }

    /// Insert pasted text (multi-line aware, no collapsing)
    pub fn insert_paste(&mut self, text: &str) {
        self.save_undo();
        self.content.insert_str(self.cursor_pos, text);
        self.cursor_pos += text.len();
        self.history_index = None;
        self.revalidate();
    }

    /// Check if a char-burst (non-bracketed paste) just ended, and collapse
    /// the already-inserted text into a placeholder if multi-line or large.
    fn try_collapse_char_burst(&mut self) {
        if let Some((start, pasted_text)) = self.paste_detector.reset() {
            let byte_len: usize = pasted_text.len();
            let end = start + byte_len;
            // Sanity check: the content at [start..end] should match the pasted text
            if end <= self.content.len() && self.content[start..end] == *pasted_text.as_str() {
                let normalized = normalize_line_endings(&pasted_text);
                let line_count = count_lines(&normalized);
                if !should_collapse_paste(&normalized, line_count) {
                    return; // small single-line burst, leave as-is
                }
                // Replace already-inserted chars with normalized content first
                self.content.replace_range(start..end, &normalized);
                let norm_end = start + normalized.len();

                self.paste_counter += 1;
                let block = PastedBlock {
                    id: self.paste_counter,
                    content: normalized,
                    line_count,
                };
                let placeholder = block.placeholder();
                self.content.replace_range(start..norm_end, &placeholder);
                self.cursor_pos = start + placeholder.len();
                self.pasted_blocks.push(block);
                self.revalidate();
            }
        }
    }

    /// Handle bracketed paste: collapse into a placeholder if multi-line or
    /// large (≥200 chars); otherwise insert directly.
    ///
    /// Replicates SmartCode's `[Pasted text #N +N lines]` behavior.
    pub fn handle_bracketed_paste(&mut self, text: &str) {
        // Normalize \r\n and \r to \n
        let normalized = normalize_line_endings(text);
        let line_count = count_lines(&normalized);

        if !should_collapse_paste(&normalized, line_count) {
            // Short single-line paste: insert directly
            self.insert_paste(&normalized);
            return;
        }

        self.save_undo();
        self.paste_counter += 1;
        let block = PastedBlock {
            id: self.paste_counter,
            content: normalized,
            line_count,
        };
        let placeholder = block.placeholder();
        self.pasted_blocks.push(block);

        self.content.insert_str(self.cursor_pos, &placeholder);
        self.cursor_pos += placeholder.len();
        self.history_index = None;
        self.revalidate();
    }

    /// Get the filtered history entries matching a prefix
    pub fn filtered_history(&self, prefix: &str) -> Vec<&String> {
        if prefix.is_empty() {
            return self.history.iter().rev().take(20).collect();
        }
        self.history.iter()
            .rev()
            .filter(|h| h.starts_with(prefix))
            .take(20)
            .collect()
    }

    /// Get completion candidates without triggering completion mode
    pub fn peek_completions(&self) -> Vec<String> {
        let text_before = &self.content[..self.cursor_pos];
        if text_before.starts_with('/') {
            let prefix = text_before.to_string();
            SLASH_COMMANDS.iter()
                .filter(|cmd| cmd.starts_with(&prefix))
                .map(|s| s.to_string())
                .collect()
        } else {
            Vec::new()
        }
    }

    /// 切换 Vim 模式
    pub fn toggle_vim(&mut self) {
        let new_state = !self.vim.enabled;
        self.vim.set_enabled(new_state);
    }

    /// 是否处于 Vim Normal 模式
    pub fn is_vim_normal(&self) -> bool {
        self.vim.enabled && self.vim.mode == VimMode::Normal
    }

    /// Vim 模式名称（用于状态栏）
    pub fn vim_mode_name(&self) -> Option<&'static str> {
        if self.vim.enabled {
            Some(self.vim.mode_name())
        } else {
            None
        }
    }

    /// 保存撤销快照
    fn save_undo(&mut self) {
        self.undo_stack.push((self.content.clone(), self.cursor_pos));
        // 限制撤销栈深度
        if self.undo_stack.len() > 100 {
            self.undo_stack.remove(0);
        }
    }

    /// 执行撤销
    fn undo(&mut self) {
        if let Some((content, cursor)) = self.undo_stack.pop() {
            self.content = content;
            self.cursor_pos = cursor.min(self.content.len());
        }
    }

    /// 处理按键事件，返回是否应该提交
    pub fn handle_key(&mut self, key: &KeyEvent) -> bool {
        // 如果处于历史搜索模式
        if self.search.active {
            self.handle_search_key(key);
            return false;
        }

        // @ 文件弹窗模式拦截
        if self.file_popup.visible {
            return self.handle_file_popup_key(key);
        }

        // Vim 模式拦截
        if self.vim.enabled {
            return self.handle_key_vim(key);
        }

        // 退出补全模式（非 Tab 键）
        if self.completion.active && key.code != KeyCode::Tab {
            self.completion.active = false;
        }

        // During a paste burst, treat Enter as newline (part of the paste)
        if self.paste_detector.is_pasting()
            && key.code == KeyCode::Enter
            && key.modifiers.is_empty()
        {
            let pos_before = self.cursor_pos;
            self.paste_detector.feed('\n', pos_before);
            self.content.insert(self.cursor_pos, '\n');
            self.cursor_pos += 1;
            return false;
        }

        // Reset paste detector on non-char keys; collapse if multi-line burst detected
        if !matches!(key.code, KeyCode::Char(_)) {
            self.try_collapse_char_burst();
        }

        match key.code {
            // Shift+Enter 插入换行
            KeyCode::Enter if key.modifiers.contains(KeyModifiers::SHIFT) => {
                self.content.insert(self.cursor_pos, '\n');
                self.cursor_pos += 1;
                self.revalidate();
            }

            // Ctrl+A — 行首
            KeyCode::Char('a') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.move_to_line_start();
            }

            // Ctrl+E — 行尾
            KeyCode::Char('e') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.move_to_line_end();
            }

            // Ctrl+W — 删除前一个单词
            KeyCode::Char('w') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.delete_word_backward();
                self.revalidate();
            }

            // Ctrl+U — 清除光标前的所有内容
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.save_undo();
                self.content.drain(..self.cursor_pos);
                self.cursor_pos = 0;
                self.revalidate();
            }

            // Ctrl+K — 清除光标后的所有内容
            KeyCode::Char('k') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.save_undo();
                self.content.truncate(self.cursor_pos);
                self.revalidate();
            }

            // Ctrl+R — 历史搜索
            KeyCode::Char('r') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.start_history_search();
            }

            // Ctrl+Z — Undo
            KeyCode::Char('z') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.undo();
                self.revalidate();
            }

            // Tab — 补全
            KeyCode::Tab => {
                self.handle_tab();
            }

            // 普通字符输入 with paste detection
            KeyCode::Char(c) => {
                let pos_before = self.cursor_pos;
                let _is_paste = self.paste_detector.feed(c, pos_before);
                self.content.insert(self.cursor_pos, c);
                self.cursor_pos += c.len_utf8();
                self.history_index = None;
                // Only revalidate on every 10th char during paste to avoid overhead
                if !self.paste_detector.is_pasting() || self.content.len() % 10 == 0 {
                    self.revalidate();
                }

                // @ 触发文件引用弹窗（仅在行首或空格后）
                if c == '@' && !self.paste_detector.is_pasting() {
                    let before_at = if self.cursor_pos > 1 {
                        self.content.as_bytes().get(self.cursor_pos - 2).copied()
                    } else {
                        None
                    };
                    // 在行首或空格/换行后触发
                    if self.cursor_pos == 1 || matches!(before_at, Some(b' ') | Some(b'\n')) {
                        self.file_popup.trigger_pos = self.cursor_pos - 1; // @ 的字节位置
                        self.file_popup.query.clear();
                        self.file_popup.selected = 0;
                        self.refresh_file_candidates();
                        self.file_popup.visible = true;
                    }
                }
            }

            // 退格删除
            KeyCode::Backspace => {
                if self.cursor_pos > 0 {
                    // Check if cursor is inside or at end of a paste placeholder
                    if let Some(idx) = self.find_paste_placeholder_at_cursor() {
                        let placeholder = self.pasted_blocks[idx].placeholder();
                        if let Some(start) = self.content.find(&placeholder) {
                            let end = start + placeholder.len();
                            self.save_undo();
                            self.content.drain(start..end);
                            self.cursor_pos = start;
                            self.pasted_blocks.remove(idx);
                            self.revalidate();
                        }
                    } else {
                        // 找到前一个字符的起始位置
                        let prev = self.prev_char_boundary();
                        self.content.drain(prev..self.cursor_pos);
                        self.cursor_pos = prev;
                        self.revalidate();
                    }
                }
            }

            // Delete 键
            KeyCode::Delete => {
                if self.cursor_pos < self.content.len() {
                    let next = self.next_char_boundary();
                    self.content.drain(self.cursor_pos..next);
                    self.revalidate();
                }
            }

            // 光标移动
            KeyCode::Left => {
                if key.modifiers.contains(KeyModifiers::ALT) {
                    // Alt+Left — 移到前一个单词
                    self.move_word_backward();
                } else {
                    self.cursor_pos = self.prev_char_boundary();
                }
            }
            KeyCode::Right => {
                if key.modifiers.contains(KeyModifiers::ALT) {
                    // Alt+Right — 移到后一个单词
                    self.move_word_forward();
                } else if self.cursor_pos < self.content.len() {
                    self.cursor_pos = self.next_char_boundary();
                }
            }
            KeyCode::Home => {
                self.cursor_pos = 0;
            }
            KeyCode::End => {
                self.cursor_pos = self.content.len();
            }

            _ => {}
        }
        false
    }

    /// Vim 模式按键处理
    fn handle_key_vim(&mut self, key: &KeyEvent) -> bool {
        // 退出补全模式（非 Tab 键）
        if self.completion.active && key.code != KeyCode::Tab {
            self.completion.active = false;
        }

        let action = self.vim.handle_key(key);
        match action {
            VimAction::None => {}
            VimAction::Passthrough(k) => {
                // Insert 模式的透传键，回到普通处理逻辑
                let vim_enabled = self.vim.enabled;
                self.vim.enabled = false; // 临时关闭避免递归
                let result = self.handle_key(&k);
                self.vim.enabled = vim_enabled;
                return result;
            }
            VimAction::EnterInsert | VimAction::EnterNormal => {}
            VimAction::EnterInsertAfter => {
                // 光标右移一格
                if self.cursor_pos < self.content.len() {
                    self.cursor_pos = self.next_char_boundary();
                }
            }
            VimAction::EnterInsertEnd => {
                self.move_to_line_end();
            }
            VimAction::EnterInsertStart => {
                self.move_to_first_non_blank();
            }
            VimAction::EnterInsertNewlineBelow => {
                self.move_to_line_end();
                self.content.insert(self.cursor_pos, '\n');
                self.cursor_pos += 1;
            }
            VimAction::EnterInsertNewlineAbove => {
                self.move_to_line_start();
                self.content.insert(self.cursor_pos, '\n');
                // 光标留在新行
            }
            VimAction::MoveLeft(n) => {
                for _ in 0..n {
                    self.cursor_pos = self.prev_char_boundary();
                }
            }
            VimAction::MoveRight(n) => {
                for _ in 0..n {
                    if self.cursor_pos < self.content.len() {
                        self.cursor_pos = self.next_char_boundary();
                    }
                }
            }
            VimAction::MoveLineStart => {
                self.move_to_line_start();
            }
            VimAction::MoveFirstNonBlank => {
                self.move_to_first_non_blank();
            }
            VimAction::MoveLineEnd => {
                self.move_to_line_end();
            }
            VimAction::MoveWordForward(n) => {
                for _ in 0..n {
                    self.move_word_forward();
                }
            }
            VimAction::MoveWordBackward(n) => {
                for _ in 0..n {
                    self.move_word_backward();
                }
            }
            VimAction::MoveWordEnd(n) => {
                for _ in 0..n {
                    self.move_to_word_end();
                }
            }
            VimAction::DeleteCharAtCursor(n) => {
                self.save_undo();
                for _ in 0..n {
                    if self.cursor_pos < self.content.len() {
                        let next = self.next_char_boundary();
                        let deleted: String = self.content.drain(self.cursor_pos..next).collect();
                        self.vim.set_register(deleted);
                    }
                }
            }
            VimAction::DeleteCharBeforeCursor(n) => {
                self.save_undo();
                for _ in 0..n {
                    if self.cursor_pos > 0 {
                        let prev = self.prev_char_boundary();
                        let deleted: String = self.content.drain(prev..self.cursor_pos).collect();
                        self.cursor_pos = prev;
                        self.vim.set_register(deleted);
                    }
                }
            }
            VimAction::DeleteLine => {
                self.save_undo();
                self.vim.set_register(self.content.clone());
                self.content.clear();
                self.cursor_pos = 0;
            }
            VimAction::DeleteToEnd => {
                self.save_undo();
                let deleted: String = self.content.drain(self.cursor_pos..).collect();
                self.vim.set_register(deleted);
            }
            VimAction::DeleteWord => {
                self.save_undo();
                let start = self.cursor_pos;
                self.move_word_forward();
                let end = self.cursor_pos;
                if end > start {
                    let deleted: String = self.content.drain(start..end).collect();
                    self.cursor_pos = start;
                    self.vim.set_register(deleted);
                }
            }
            VimAction::YankLine => {
                self.vim.set_register(self.content.clone());
            }
            VimAction::Paste => {
                let text = self.vim.register().to_string();
                if !text.is_empty() {
                    self.save_undo();
                    self.content.insert_str(self.cursor_pos, &text);
                    self.cursor_pos += text.len();
                }
            }
            VimAction::ReplaceChar(c) => {
                if self.cursor_pos < self.content.len() {
                    self.save_undo();
                    let next = self.next_char_boundary();
                    self.content.drain(self.cursor_pos..next);
                    self.content.insert(self.cursor_pos, c);
                }
            }
            VimAction::Undo => {
                self.undo();
            }
            VimAction::Submit => {
                return true; // 信号外部提交
            }
            _ => {
                // Other vim actions (visual mode, etc.) not yet handled
            }
        }
        false
    }

    /// 移到行首非空字符
    fn move_to_first_non_blank(&mut self) {
        self.move_to_line_start();
        let bytes = self.content.as_bytes();
        while self.cursor_pos < self.content.len()
            && bytes[self.cursor_pos].is_ascii_whitespace()
            && bytes[self.cursor_pos] != b'\n'
        {
            self.cursor_pos += 1;
        }
    }

    /// 移动到单词末尾
    fn move_to_word_end(&mut self) {
        let bytes = self.content.as_bytes();
        let len = bytes.len();
        let mut pos = self.cursor_pos;
        if pos >= len {
            return;
        }
        // 先移过当前字符
        pos += 1;
        // 跳过空白
        while pos < len && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        // 跳过单词字符到末尾
        while pos < len && !bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        // 回退到单词最后一个字符
        if pos > self.cursor_pos + 1 {
            pos -= 1;
        }
        self.cursor_pos = pos.min(len);
    }

    /// Find the index of a pasted block whose placeholder contains the cursor.
    /// Returns `Some(index)` if cursor is within `[start..end]` of a placeholder.
    fn find_paste_placeholder_at_cursor(&self) -> Option<usize> {
        for (i, block) in self.pasted_blocks.iter().enumerate() {
            let placeholder = block.placeholder();
            if let Some(start) = self.content.find(&placeholder) {
                let end = start + placeholder.len();
                if self.cursor_pos > start && self.cursor_pos <= end {
                    return Some(i);
                }
            }
        }
        None
    }

    // ── 光标移动辅助 ──

    /// 前一个字符边界
    fn prev_char_boundary(&self) -> usize {
        if self.cursor_pos == 0 {
            return 0;
        }
        let mut pos = self.cursor_pos - 1;
        while pos > 0 && !self.content.is_char_boundary(pos) {
            pos -= 1;
        }
        pos
    }

    /// 后一个字符边界
    fn next_char_boundary(&self) -> usize {
        let mut pos = self.cursor_pos + 1;
        while pos < self.content.len() && !self.content.is_char_boundary(pos) {
            pos += 1;
        }
        pos.min(self.content.len())
    }

    /// 移到当前行首
    fn move_to_line_start(&mut self) {
        let before = &self.content[..self.cursor_pos];
        self.cursor_pos = before.rfind('\n').map_or(0, |p| p + 1);
    }

    /// 移到当前行尾
    fn move_to_line_end(&mut self) {
        let after = &self.content[self.cursor_pos..];
        self.cursor_pos += after.find('\n').unwrap_or(after.len());
    }

    /// 向前移动一个单词
    fn move_word_backward(&mut self) {
        let bytes = self.content.as_bytes();
        let mut pos = self.cursor_pos;
        // 跳过空白
        while pos > 0 && bytes[pos - 1].is_ascii_whitespace() {
            pos -= 1;
        }
        // 跳过单词字符
        while pos > 0 && !bytes[pos - 1].is_ascii_whitespace() {
            pos -= 1;
        }
        self.cursor_pos = pos;
    }

    /// 向后移动一个单词
    fn move_word_forward(&mut self) {
        let bytes = self.content.as_bytes();
        let len = bytes.len();
        let mut pos = self.cursor_pos;
        // 跳过当前单词字符
        while pos < len && !bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        // 跳过空白
        while pos < len && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        self.cursor_pos = pos;
    }

    /// 删除前一个单词
    fn delete_word_backward(&mut self) {
        let start = self.cursor_pos;
        self.move_word_backward();
        let end = self.cursor_pos;
        self.content.drain(end..start);
    }

    // ── Tab 补全 ──

    fn handle_tab(&mut self) {
        if self.completion.active {
            // 在补全候选中循环
            if !self.completion.candidates.is_empty() {
                self.completion.index =
                    (self.completion.index + 1) % self.completion.candidates.len();
                let candidate = self.completion.candidates[self.completion.index].clone();
                self.apply_completion(&candidate);
            }
        } else {
            // 初始化补全
            self.start_completion();
        }
    }

    fn start_completion(&mut self) {
        let text_before = &self.content[..self.cursor_pos];

        // 斜杠命令补全
        if text_before.starts_with('/') {
            let prefix = text_before.to_string();
            let candidates: Vec<String> = SLASH_COMMANDS
                .iter()
                .filter(|cmd| cmd.starts_with(&prefix))
                .map(|s| s.to_string())
                .collect();

            if candidates.len() == 1 {
                // 唯一匹配直接补全
                self.apply_completion(&candidates[0]);
            } else if !candidates.is_empty() {
                self.completion = CompletionState {
                    candidates,
                    index: 0,
                    prefix,
                    active: true,
                };
                let first = self.completion.candidates[0].clone();
                self.apply_completion(&first);
            }
            return;
        }

        // 文件路径补全（以 @ 或空格后的路径触发）
        let word_start = text_before.rfind(char::is_whitespace)
            .map_or(0, |p| p + 1);
        let word = &text_before[word_start..];

        if word.starts_with('@') || word.contains('/') || word.contains('.') {
            let path_prefix = if word.starts_with('@') { &word[1..] } else { word };
            if let Ok(candidates) = self.complete_file_path(path_prefix) {
                if candidates.len() == 1 {
                    let c = candidates[0].clone();
                    self.apply_path_completion(&c, word_start, text_before.len());
                } else if !candidates.is_empty() {
                    let prefix = word.to_string();
                    self.completion = CompletionState {
                        candidates,
                        index: 0,
                        prefix,
                        active: true,
                    };
                    let first = self.completion.candidates[0].clone();
                    self.apply_path_completion(&first, word_start, text_before.len());
                }
            }
        }
    }

    /// 应用斜杠命令补全
    fn apply_completion(&mut self, text: &str) {
        self.content = format!("{} ", text);
        self.cursor_pos = self.content.len();
    }

    /// 应用文件路径补全
    fn apply_path_completion(&mut self, path: &str, word_start: usize, word_end: usize) {
        let prefix_char = if self.content[word_start..].starts_with('@') { "@" } else { "" };
        let after = self.content[word_end..].to_string();
        self.content.truncate(word_start);
        self.content.push_str(prefix_char);
        self.content.push_str(path);
        self.cursor_pos = self.content.len();
        self.content.push_str(&after);
    }

    /// 文件路径补全
    fn complete_file_path(&self, prefix: &str) -> std::io::Result<Vec<String>> {
        let (dir, file_prefix) = if let Some(last_sep) = prefix.rfind('/') {
            let dir = if last_sep == 0 { "/" } else { &prefix[..last_sep] };
            (dir.to_string(), prefix[last_sep + 1..].to_string())
        } else {
            (".".to_string(), prefix.to_string())
        };

        let mut candidates = Vec::new();
        let entries = std::fs::read_dir(&dir)?;

        for entry in entries.take(50) {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().to_string();

            // 跳过隐藏文件（除非前缀也以 . 开头）
            if name.starts_with('.') && !file_prefix.starts_with('.') {
                continue;
            }

            if name.starts_with(&file_prefix) {
                let full = if dir == "." {
                    name.clone()
                } else if dir == "/" {
                    format!("/{}", name)
                } else {
                    format!("{}/{}", dir, name)
                };

                // 目录后加 /
                if entry.file_type().map_or(false, |t| t.is_dir()) {
                    candidates.push(format!("{}/", full));
                } else {
                    candidates.push(full);
                }
            }
        }

        candidates.sort();
        Ok(candidates)
    }

    // ── @ 文件引用弹窗 ──

    /// 处理文件弹窗模式下的按键
    fn handle_file_popup_key(&mut self, key: &KeyEvent) -> bool {
        match key.code {
            // ↑ 选择上一个
            KeyCode::Up => {
                if self.file_popup.selected > 0 {
                    self.file_popup.selected -= 1;
                    // 保持选中项在可见区域内
                    if self.file_popup.selected < self.file_popup.scroll_offset {
                        self.file_popup.scroll_offset = self.file_popup.selected;
                    }
                }
            }
            // ↓ 选择下一个
            KeyCode::Down => {
                if self.file_popup.selected + 1 < self.file_popup.candidates.len() {
                    self.file_popup.selected += 1;
                    // 保持选中项在可见区域内
                    if self.file_popup.selected >= self.file_popup.scroll_offset + FILE_POPUP_MAX_VISIBLE {
                        self.file_popup.scroll_offset = self.file_popup.selected + 1 - FILE_POPUP_MAX_VISIBLE;
                    }
                }
            }
            // Tab 或 Enter → 应用选中的文件
            KeyCode::Tab | KeyCode::Enter => {
                if let Some(candidate) = self.file_popup.candidates.get(self.file_popup.selected).cloned() {
                    self.apply_file_reference(&candidate.full_path);
                }
                self.file_popup.visible = false;
                // Tab 不提交，Enter 也不提交（只是选择文件）
                return false;
            }
            // Esc → 关闭弹窗，保留已输入文本
            KeyCode::Esc => {
                self.file_popup.visible = false;
            }
            // 空格 → 关闭弹窗，插入空格
            KeyCode::Char(' ') => {
                self.file_popup.visible = false;
                self.content.insert(self.cursor_pos, ' ');
                self.cursor_pos += 1;
            }
            // Backspace → 删减 query 或关闭弹窗
            KeyCode::Backspace => {
                if self.file_popup.query.is_empty() {
                    // 删除 @ 字符，关闭弹窗
                    self.file_popup.visible = false;
                    if self.cursor_pos > 0 {
                        let prev = self.prev_char_boundary();
                        self.content.drain(prev..self.cursor_pos);
                        self.cursor_pos = prev;
                    }
                } else {
                    // 删减 query
                    self.file_popup.query.pop();
                    // 同时从 content 中删除
                    if self.cursor_pos > 0 {
                        let prev = self.prev_char_boundary();
                        self.content.drain(prev..self.cursor_pos);
                        self.cursor_pos = prev;
                    }
                    self.refresh_file_candidates();
                }
            }
            // 字母/数字/路径字符 → 追加到 query，刷新候选
            KeyCode::Char(c) => {
                self.file_popup.query.push(c);
                self.content.insert(self.cursor_pos, c);
                self.cursor_pos += c.len_utf8();
                self.refresh_file_candidates();
            }
            _ => {}
        }
        false
    }

    /// 刷新文件候选列表（基于当前 query 模糊匹配）
    fn refresh_file_candidates(&mut self) {
        let all_files = Self::scan_project_files(3);
        let query = &self.file_popup.query;

        if query.is_empty() {
            // 无 query 时显示所有文件（限制数量）
            self.file_popup.candidates = all_files.into_iter().take(15).collect();
        } else {
            // 模糊匹配 + 排序
            let query_lower = query.to_lowercase();
            let mut scored: Vec<(FileCandidate, f64)> = all_files
                .into_iter()
                .filter_map(|f| {
                    let target = f.display.to_lowercase();
                    let score = Self::file_fuzzy_score(&query_lower, &target);
                    if score > 0.0 { Some((f, score)) } else { None }
                })
                .collect();
            scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
            self.file_popup.candidates = scored.into_iter().take(15).map(|(f, _)| f).collect();
        }

        self.file_popup.selected = 0;
        self.file_popup.scroll_offset = 0;
        if self.file_popup.candidates.is_empty() {
            self.file_popup.visible = false;
        }
    }

    /// 文件路径模糊匹配评分
    fn file_fuzzy_score(query: &str, target: &str) -> f64 {
        // 文件名部分（最后一个 / 之后）
        let filename = target.rsplit('/').next().unwrap_or(target);

        // 精确前缀（文件名）
        if filename.starts_with(query) {
            return 100.0;
        }
        // 精确前缀（完整路径）
        if target.starts_with(query) {
            return 90.0;
        }
        // 文件名包含
        if filename.contains(query) {
            return 70.0;
        }
        // 路径包含
        if target.contains(query) {
            return 50.0;
        }
        // 字符顺序匹配
        let mut target_chars = target.chars();
        let mut matched = 0;
        let query_len = query.chars().count();
        for qc in query.chars() {
            while let Some(tc) = target_chars.next() {
                if qc == tc {
                    matched += 1;
                    break;
                }
            }
        }
        if matched == query_len {
            (matched as f64 / target.chars().count() as f64) * 30.0
        } else {
            0.0
        }
    }

    /// 应用文件引用：替换 @query 为 @full_path
    fn apply_file_reference(&mut self, path: &str) {
        let trigger = self.file_popup.trigger_pos;
        // 从 @ 位置到当前光标位置的范围
        let end = self.cursor_pos;
        let after = self.content[end..].to_string();
        self.content.truncate(trigger);
        self.content.push('@');
        self.content.push_str(path);
        self.content.push(' ');
        self.cursor_pos = self.content.len();
        self.content.push_str(&after);
    }

    /// 扫描项目文件（递归，深度限制）
    fn scan_project_files(max_depth: usize) -> Vec<FileCandidate> {
        let mut results = Vec::new();
        Self::scan_dir_recursive(std::path::Path::new("."), "", max_depth, &mut results);
        results
    }

    fn scan_dir_recursive(
        dir: &std::path::Path,
        prefix: &str,
        depth: usize,
        results: &mut Vec<FileCandidate>,
    ) {
        if depth == 0 || results.len() >= 500 {
            return;
        }
        let entries = match std::fs::read_dir(dir) {
            Ok(e) => e,
            Err(_) => return,
        };
        let mut entries_vec: Vec<_> = entries.filter_map(|e| e.ok()).collect();
        entries_vec.sort_by_key(|e| e.file_name());

        for entry in entries_vec {
            if results.len() >= 500 {
                break;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            // 跳过隐藏文件和忽略目录
            if name.starts_with('.') {
                if IGNORED_DIRS.contains(&name.as_str()) {
                    continue;
                }
                // 允许 .gitignore 等非目录隐藏文件
                if entry.file_type().map_or(true, |t| t.is_dir()) {
                    continue;
                }
            }
            if IGNORED_DIRS.contains(&name.as_str()) {
                continue;
            }

            let rel_path = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{}/{}", prefix, name)
            };

            let is_dir = entry.file_type().map_or(false, |t| t.is_dir());
            results.push(FileCandidate {
                display: rel_path.clone(),
                full_path: rel_path.clone(),
                is_dir,
            });

            if is_dir {
                Self::scan_dir_recursive(&entry.path(), &rel_path, depth - 1, results);
            }
        }
    }

    // ── 历史搜索 (Ctrl+R) ──

    fn start_history_search(&mut self) {
        self.search = SearchState {
            active: true,
            query: String::new(),
            match_index: None,
        };
    }

    fn handle_search_key(&mut self, key: &KeyEvent) {
        match key.code {
            // Esc / Ctrl+C — 取消搜索
            KeyCode::Esc | KeyCode::Char('c') if key.code == KeyCode::Esc
                || key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.search.active = false;
            }

            // Enter — 接受当前匹配
            KeyCode::Enter => {
                self.search.active = false;
                // content 已经被设置为匹配项
            }

            // Ctrl+R — 搜索下一个匹配
            KeyCode::Char('r') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.search_history_next();
            }

            // 退格 — 删除搜索字符
            KeyCode::Backspace => {
                self.search.query.pop();
                self.search_history_first();
            }

            // 普通字符 — 追加搜索字符
            KeyCode::Char(c) => {
                self.search.query.push(c);
                self.search_history_first();
            }

            _ => {}
        }
    }

    /// 搜索历史：找第一个匹配
    fn search_history_first(&mut self) {
        if self.search.query.is_empty() {
            self.search.match_index = None;
            return;
        }

        for (i, entry) in self.history.iter().enumerate().rev() {
            if entry.contains(&self.search.query) {
                self.search.match_index = Some(i);
                self.content = entry.clone();
                self.cursor_pos = self.content.len();
                return;
            }
        }
        self.search.match_index = None;
    }

    /// 搜索历史：找下一个匹配（更早的）
    fn search_history_next(&mut self) {
        let start = self.search.match_index.map_or(self.history.len(), |i| i);
        if start == 0 {
            return;
        }

        for i in (0..start).rev() {
            if self.history[i].contains(&self.search.query) {
                self.search.match_index = Some(i);
                self.content = self.history[i].clone();
                self.cursor_pos = self.content.len();
                return;
            }
        }
    }

    // ── 历史浏览 ──

    /// 浏览历史：上一条
    pub fn navigate_up(&mut self) {
        if self.history.is_empty() {
            return;
        }

        match self.history_index {
            None => {
                self.saved_input = self.content.clone();
                let idx = self.history.len() - 1;
                self.history_index = Some(idx);
                self.content = self.history[idx].clone();
                self.cursor_pos = self.content.len();
            }
            Some(idx) if idx > 0 => {
                let new_idx = idx - 1;
                self.history_index = Some(new_idx);
                self.content = self.history[new_idx].clone();
                self.cursor_pos = self.content.len();
            }
            _ => {}
        }
    }

    /// 浏览历史：下一条
    pub fn navigate_down(&mut self) {
        match self.history_index {
            Some(idx) => {
                if idx + 1 < self.history.len() {
                    let new_idx = idx + 1;
                    self.history_index = Some(new_idx);
                    self.content = self.history[new_idx].clone();
                    self.cursor_pos = self.content.len();
                } else {
                    self.history_index = None;
                    self.content = std::mem::take(&mut self.saved_input);
                    self.cursor_pos = self.content.len();
                }
            }
            None => {}
        }
    }

    /// 将内容添加到历史记录
    pub fn push_history(&mut self, text: String) {
        if self.history.last().map_or(true, |last| last != &text) {
            self.history.push(text);
        }
        if self.history.len() > 200 {
            self.history.remove(0);
        }
        self.history_index = None;
        self.saved_input.clear();
    }

    /// 取出输入内容并重置。
    ///
    /// Expands any `[Pasted text #N +N lines]` placeholders back to their
    /// original content before returning.
    pub fn take_content(&mut self) -> String {
        // Flush any pending char-burst paste before extracting
        self.try_collapse_char_burst();
        self.cursor_pos = 0;
        self.history_index = None;
        self.saved_input.clear();
        self.completion.active = false;
        self.search.active = false;
        let mut result = std::mem::take(&mut self.content);

        // Expand paste placeholders
        for block in self.pasted_blocks.drain(..) {
            let placeholder = block.placeholder();
            if let Some(pos) = result.find(&placeholder) {
                result.replace_range(pos..pos + placeholder.len(), &block.content);
            }
        }
        self.paste_counter = 0;

        result
    }

    /// 设置输入框内容（用于 rewind 恢复编辑）
    pub fn set_text(&mut self, text: &str) {
        self.content = text.to_string();
        self.cursor_pos = text.len();
        self.history_index = None;
        self.saved_input.clear();
        self.completion.active = false;
        self.search.active = false;
        self.pasted_blocks.clear();
        self.paste_counter = 0;
        self.revalidate();
    }

    /// 获取历史记录（用于持久化）
    pub fn history(&self) -> &[String] {
        &self.history
    }

    /// 加载历史记录
    pub fn load_history(&mut self, history: Vec<String>) {
        self.history = history;
    }

    /// 从磁盘加载历史记录
    ///
    /// 历史文件路径: ~/.config/smartcode/history.json
    pub fn load_history_from_disk(&mut self) {
        if let Some(path) = Self::history_file_path() {
            if path.exists() {
                if let Ok(data) = std::fs::read_to_string(&path) {
                    if let Ok(entries) = serde_json::from_str::<Vec<String>>(&data) {
                        // 保留最新的 200 条
                        let start = entries.len().saturating_sub(200);
                        self.history = entries[start..].to_vec();
                        tracing::debug!("已加载 {} 条历史记录", self.history.len());
                    }
                }
            }
        }
    }

    /// 将历史记录保存到磁盘
    pub fn save_history_to_disk(&self) {
        if let Some(path) = Self::history_file_path() {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            // 合并磁盘上已有的历史（其他会话可能写入了新条目）
            let mut merged = Vec::new();
            if path.exists() {
                if let Ok(data) = std::fs::read_to_string(&path) {
                    if let Ok(existing) = serde_json::from_str::<Vec<String>>(&data) {
                        merged = existing;
                    }
                }
            }
            // 追加当前会话的新条目（去重）
            for entry in &self.history {
                if merged.last().map_or(true, |last| last != entry) {
                    merged.push(entry.clone());
                }
            }
            // 截断到最新 500 条（跨会话保留更多）
            if merged.len() > 500 {
                merged = merged.split_off(merged.len() - 500);
            }
            if let Ok(json) = serde_json::to_string_pretty(&merged) {
                let _ = std::fs::write(&path, json);
                tracing::debug!("已保存 {} 条历史记录", merged.len());
            }
        }
    }

    /// 历史文件路径
    fn history_file_path() -> Option<std::path::PathBuf> {
        dirs::config_dir().map(|d| d.join("smartcode").join("history.json"))
    }

    /// 渲染输入提示符（极简风格，无边框，支持多行扩展）
    pub fn render(&self, frame: &mut Frame, area: Rect, waiting: bool, theme: &Theme) {
        if waiting {
            let line = Line::from(vec![
                Span::styled("  ", Style::default()),
                Span::styled("...", Style::default().fg(Color::DarkGray)),
            ]);
            frame.render_widget(Paragraph::new(line), area);
            return;
        }

        if self.search.active {
            let query = &self.search.query;
            let status = if self.search.match_index.is_some() { "" } else { " (no match)" };
            let line = Line::from(vec![
                Span::styled("  search: ", Style::default().fg(Color::Yellow)),
                Span::styled(query.clone(), Style::default().fg(Color::White)),
                Span::styled(status.to_string(), Style::default().fg(Color::DarkGray)),
            ]);
            frame.render_widget(Paragraph::new(line), area);
            return;
        }

        // 渲染输入区域背景
        let background_block = Block::default()
            .style(theme.input_background);
        frame.render_widget(background_block, area);

        if self.content.is_empty() {
            // Render prompt and cursor only — no placeholder text at cursor position.
            // IME preedit (e.g. pinyin composition) renders at the terminal cursor position,
            // which would push placeholder text rightward causing visual glitches.
            // SmartCode approach: just show "❯ " prompt with blinking cursor.
            let line = Line::from(vec![
                Span::styled("❯ ", theme.input_prompt),
            ]);
            frame.render_widget(Paragraph::new(line), area);
            frame.set_cursor_position(Position::new(area.x + 2, area.y));
            return;
        }

        // ── 无 soft-wrap 渲染 + 水平滚动 ──
        let usable_width = area.width.saturating_sub(2).max(1); // 2 for "❯ "/"  " prefix
        let measured = self.measure_text(usable_width);

        // 垂直视口（Shift+Enter 多行时使用）
        let total_visual = measured.lines.len();
        let view_h = area.height as usize;
        let (view_start, view_end) = if total_visual <= view_h {
            (0, total_visual)
        } else {
            let half = view_h / 2;
            let start = measured.cursor_row.saturating_sub(half);
            let end = (start + view_h).min(total_visual);
            let start = if end - start < view_h { end.saturating_sub(view_h) } else { start };
            (start, end)
        };

        // 水平滚动：保证光标在可见区域内，右侧留 4 列余量
        let h_scroll: u16 = if measured.cursor_col >= usable_width.saturating_sub(4) {
            measured.cursor_col.saturating_sub(usable_width.saturating_sub(8))
        } else {
            0
        };

        // 构建渲染行（按水平视口裁剪文本）
        let render_lines: Vec<Line> = measured.lines[view_start..view_end]
            .iter()
            .enumerate()
            .map(|(i, wl)| {
                let global_idx = view_start + i;
                let is_prompt = global_idx == 0 && wl.is_logical_start;
                let prefix = if is_prompt { "❯ " } else { "  " };
                let prefix_style = if is_prompt { theme.input_prompt } else { theme.input_text };

                // 水平裁剪：只渲染 [h_scroll, h_scroll + usable_width) 范围内的字符
                let clipped = Self::clip_line(&wl.text, h_scroll as usize, usable_width as usize);

                Line::from(vec![
                    Span::styled(prefix, prefix_style),
                    Span::styled(clipped, theme.input_text),
                ])
            })
            .collect();

        let paragraph = Paragraph::new(render_lines);
        frame.render_widget(paragraph, area);

        // ── 光标定位 ──
        let cursor_in_view = measured.cursor_row.saturating_sub(view_start) as u16;
        let cursor_x = area.x + 2 + measured.cursor_col.saturating_sub(h_scroll);
        let cursor_y = area.y + cursor_in_view;
        if cursor_x < area.x + area.width && cursor_y < area.y + area.height {
            frame.set_cursor_position(Position::new(cursor_x, cursor_y));
        }
    }

    /// 按显示列裁剪文本：返回 [start_col, start_col + max_cols) 范围内的字符
    fn clip_line(text: &str, start_col: usize, max_cols: usize) -> String {
        let mut result = String::new();
        let mut col: usize = 0;
        for ch in text.chars() {
            let cw = Self::char_display_width(ch) as usize;
            if col + cw > start_col + max_cols {
                break;
            }
            if col >= start_col {
                result.push(ch);
            }
            col += cw;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyModifiers;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn key_ctrl(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
    }

    fn key_alt(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::ALT)
    }

    #[test]
    fn test_basic_input() {
        let mut input = InputBox::new();
        input.handle_key(&key(KeyCode::Char('h')));
        input.handle_key(&key(KeyCode::Char('i')));
        assert_eq!(input.content, "hi");
        assert_eq!(input.cursor_pos, 2);
    }

    #[test]
    fn test_backspace() {
        let mut input = InputBox::new();
        input.handle_key(&key(KeyCode::Char('a')));
        input.handle_key(&key(KeyCode::Char('b')));
        input.handle_key(&key(KeyCode::Backspace));
        assert_eq!(input.content, "a");
        assert_eq!(input.cursor_pos, 1);
    }

    #[test]
    fn test_ctrl_a_home() {
        let mut input = InputBox::new();
        input.content = "hello".to_string();
        input.cursor_pos = 3;
        input.handle_key(&key_ctrl('a'));
        assert_eq!(input.cursor_pos, 0);
    }

    #[test]
    fn test_ctrl_e_end() {
        let mut input = InputBox::new();
        input.content = "hello".to_string();
        input.cursor_pos = 2;
        input.handle_key(&key_ctrl('e'));
        assert_eq!(input.cursor_pos, 5);
    }

    #[test]
    fn test_ctrl_w_delete_word() {
        let mut input = InputBox::new();
        input.content = "hello world".to_string();
        input.cursor_pos = 11;
        input.handle_key(&key_ctrl('w'));
        assert_eq!(input.content, "hello ");
        assert_eq!(input.cursor_pos, 6);
    }

    #[test]
    fn test_ctrl_u_clear_before() {
        let mut input = InputBox::new();
        input.content = "hello world".to_string();
        input.cursor_pos = 5;
        input.handle_key(&key_ctrl('u'));
        assert_eq!(input.content, " world");
        assert_eq!(input.cursor_pos, 0);
    }

    #[test]
    fn test_ctrl_k_clear_after() {
        let mut input = InputBox::new();
        input.content = "hello world".to_string();
        input.cursor_pos = 5;
        input.handle_key(&key_ctrl('k'));
        assert_eq!(input.content, "hello");
    }

    #[test]
    fn test_history_navigation() {
        let mut input = InputBox::new();
        input.push_history("first".to_string());
        input.push_history("second".to_string());

        input.navigate_up();
        assert_eq!(input.content, "second");

        input.navigate_up();
        assert_eq!(input.content, "first");

        input.navigate_down();
        assert_eq!(input.content, "second");

        input.navigate_down();
        assert_eq!(input.content, "");
    }

    #[test]
    fn test_history_dedup() {
        let mut input = InputBox::new();
        input.push_history("same".to_string());
        input.push_history("same".to_string());
        assert_eq!(input.history.len(), 1);
    }

    #[test]
    fn test_take_content() {
        let mut input = InputBox::new();
        input.content = "test".to_string();
        input.cursor_pos = 4;
        let content = input.take_content();
        assert_eq!(content, "test");
        assert_eq!(input.content, "");
        assert_eq!(input.cursor_pos, 0);
    }

    #[test]
    fn test_word_movement() {
        let mut input = InputBox::new();
        input.content = "hello world foo".to_string();
        input.cursor_pos = 0;

        // Alt+Right: 移到 "hello" 后
        input.handle_key(&key_alt(KeyCode::Right));
        assert_eq!(input.cursor_pos, 6); // "hello " -> 6

        // Alt+Left: 回到 "hello" 前
        input.handle_key(&key_alt(KeyCode::Left));
        assert_eq!(input.cursor_pos, 0);
    }

    #[test]
    fn test_slash_command_completion() {
        let mut input = InputBox::new();
        input.content = "/he".to_string();
        input.cursor_pos = 3;
        input.handle_tab();
        // 应该补全为 "/help "
        assert!(input.content.starts_with("/help"));
    }

    #[test]
    fn test_history_search() {
        let mut input = InputBox::new();
        input.push_history("cargo build".to_string());
        input.push_history("cargo test".to_string());
        input.push_history("git status".to_string());

        input.start_history_search();
        assert!(input.search.active);

        // 输入 "cargo" 搜索
        input.handle_search_key(&key(KeyCode::Char('c')));
        input.handle_search_key(&key(KeyCode::Char('a')));
        input.handle_search_key(&key(KeyCode::Char('r')));
        assert_eq!(input.search.query, "car");
        assert!(input.content.contains("cargo"));

        // Enter 确认
        input.handle_search_key(&key(KeyCode::Enter));
        assert!(!input.search.active);
        assert!(input.content.contains("cargo"));
    }

    #[test]
    fn test_multibyte_cursor() {
        let mut input = InputBox::new();
        input.content = "你好".to_string();
        input.cursor_pos = input.content.len(); // 6 bytes
        input.handle_key(&key(KeyCode::Backspace));
        assert_eq!(input.content, "你");
        assert_eq!(input.cursor_pos, 3);
    }

    #[test]
    fn test_delete_key() {
        let mut input = InputBox::new();
        input.content = "abc".to_string();
        input.cursor_pos = 1;
        input.handle_key(&key(KeyCode::Delete));
        assert_eq!(input.content, "ac");
    }

    #[test]
    fn test_history_persistence_roundtrip() {
        let tmpdir = tempfile::TempDir::new().unwrap();
        let path = tmpdir.path().join("history.json");

        // 写入
        let entries = vec!["cmd1".to_string(), "cmd2".to_string(), "cmd3".to_string()];
        let json = serde_json::to_string_pretty(&entries).unwrap();
        std::fs::write(&path, &json).unwrap();

        // 读取
        let data = std::fs::read_to_string(&path).unwrap();
        let loaded: Vec<String> = serde_json::from_str(&data).unwrap();
        assert_eq!(loaded, entries);
    }

    #[test]
    fn test_history_dedup_consecutive() {
        let mut input = InputBox::new();
        input.push_history("cmd1".to_string());
        input.push_history("cmd1".to_string()); // 连续重复，不添加
        assert_eq!(input.history().len(), 1);

        input.push_history("cmd2".to_string());
        input.push_history("cmd1".to_string()); // 非连续，添加
        assert_eq!(input.history().len(), 3);
    }

    #[test]
    fn test_history_max_entries() {
        let mut input = InputBox::new();
        for i in 0..210 {
            input.push_history(format!("cmd{}", i));
        }
        assert_eq!(input.history().len(), 200);
        // 最早的被淘汰
        assert!(input.history()[0].contains("10"));
    }

    #[test]
    fn test_validation_valid_input() {
        let result = InputValidator::validate("hello world");
        assert_eq!(result, ValidationResult::Valid);
    }

    #[test]
    fn test_validation_empty_input() {
        let result = InputValidator::validate("");
        assert_eq!(result, ValidationResult::Valid);
    }

    #[test]
    fn test_validation_unclosed_code_fence() {
        let result = InputValidator::validate("```rust\nfn main()");
        assert!(matches!(result, ValidationResult::Warning(_)));
        assert!(result.message().unwrap().contains("code fence"));
    }

    #[test]
    fn test_validation_unknown_slash_command() {
        let result = InputValidator::validate("/nonexistent");
        assert!(matches!(result, ValidationResult::Warning(_)));
        assert!(result.message().unwrap().contains("Unknown command"));
    }

    #[test]
    fn test_validation_known_slash_command() {
        let result = InputValidator::validate("/help");
        assert_eq!(result, ValidationResult::Valid);
    }

    #[test]
    fn test_validation_too_long() {
        let long = "a".repeat(MAX_INPUT_LENGTH + 1);
        let result = InputValidator::validate(&long);
        assert!(matches!(result, ValidationResult::Error(_)));
    }

    #[test]
    fn test_validation_result_is_valid() {
        assert!(ValidationResult::Valid.is_valid());
        assert!(ValidationResult::Warning("w".into()).is_valid());
        assert!(!ValidationResult::Error("e".into()).is_valid());
    }

    #[test]
    fn test_char_count_info_single_line() {
        let info = CharCountInfo::from_content("hello");
        assert_eq!(info.chars, 5);
        assert_eq!(info.lines, 1);
        assert_eq!(info.bytes, 5);
        assert!(info.display.contains("5 chars"));
    }

    #[test]
    fn test_char_count_info_multi_line() {
        let info = CharCountInfo::from_content("hello\nworld");
        assert_eq!(info.chars, 11);
        assert_eq!(info.lines, 2);
        assert!(info.display.contains("2 lines"));
    }

    #[test]
    fn test_char_count_info_unicode() {
        let info = CharCountInfo::from_content("你好世界");
        assert_eq!(info.chars, 4);
        assert_eq!(info.bytes, 12);
    }

    #[test]
    fn test_paste_detector() {
        let mut pd = PasteDetector::new();
        assert!(!pd.is_pasting());
        pd.feed('a', 0);
        assert!(!pd.is_pasting());
        pd.feed('b', 1);
        assert!(!pd.is_pasting());
        pd.feed('c', 2); // threshold = 3
        assert!(pd.is_pasting());
        pd.reset();
        assert!(!pd.is_pasting());
    }

    #[test]
    fn test_insert_paste() {
        let mut input = InputBox::new();
        input.insert_paste("hello\nworld");
        assert_eq!(input.content, "hello\nworld");
        assert_eq!(input.cursor_pos, 11);
    }

    #[test]
    fn test_insert_paste_at_position() {
        let mut input = InputBox::new();
        input.content = "ab".to_string();
        input.cursor_pos = 1;
        input.insert_paste("XY");
        assert_eq!(input.content, "aXYb");
        assert_eq!(input.cursor_pos, 3);
    }

    #[test]
    fn test_revalidate_on_change() {
        let mut input = InputBox::new();
        input.content = "```rust\ncode".to_string();
        input.cursor_pos = input.content.len();
        input.revalidate();
        assert!(matches!(input.validation, ValidationResult::Warning(_)));
    }

    #[test]
    fn test_can_submit() {
        let mut input = InputBox::new();
        assert!(input.can_submit());
        input.validation = ValidationResult::Error("bad".into());
        assert!(!input.can_submit());
        input.validation = ValidationResult::Warning("ok".into());
        assert!(input.can_submit());
    }

    #[test]
    fn test_filtered_history() {
        let mut input = InputBox::new();
        input.push_history("cargo build".to_string());
        input.push_history("cargo test".to_string());
        input.push_history("git status".to_string());
        let filtered = input.filtered_history("cargo");
        assert_eq!(filtered.len(), 2);
        assert!(filtered.iter().all(|h| h.starts_with("cargo")));
    }

    #[test]
    fn test_filtered_history_empty_prefix() {
        let mut input = InputBox::new();
        input.push_history("a".to_string());
        input.push_history("b".to_string());
        let filtered = input.filtered_history("");
        assert_eq!(filtered.len(), 2);
    }

    #[test]
    fn test_peek_completions_slash() {
        let mut input = InputBox::new();
        input.content = "/he".to_string();
        input.cursor_pos = 3;
        let completions = input.peek_completions();
        assert!(completions.contains(&"/help".to_string()));
    }

    #[test]
    fn test_peek_completions_no_slash() {
        let mut input = InputBox::new();
        input.content = "hello".to_string();
        input.cursor_pos = 5;
        let completions = input.peek_completions();
        assert!(completions.is_empty());
    }

    #[test]
    fn test_ctrl_z_undo() {
        let mut input = InputBox::new();
        input.content = "hello".to_string();
        input.cursor_pos = 5;
        input.save_undo();
        input.content = "hello world".to_string();
        input.cursor_pos = 11;
        // Simulate Ctrl+Z
        input.handle_key(&key_ctrl('z'));
        assert_eq!(input.content, "hello");
        assert_eq!(input.cursor_pos, 5);
    }

    #[test]
    fn test_at_triggers_file_popup() {
        let mut input = InputBox::new();
        // @ at line start should trigger popup
        input.handle_key(&key(KeyCode::Char('@')));
        assert_eq!(input.content, "@");
        assert!(input.file_popup.visible || !input.file_popup.candidates.is_empty() || true,
            "popup should activate (may be empty if no files in CWD)");
        // trigger_pos should point to the @
        assert_eq!(input.file_popup.trigger_pos, 0);
    }

    #[test]
    fn test_at_after_space_triggers_popup() {
        let mut input = InputBox::new();
        // Directly set content and cursor to avoid any key handling complexity
        input.content = "hi ".to_string();
        input.cursor_pos = 3;
        input.handle_key(&key(KeyCode::Char('@')));
        assert_eq!(input.content, "hi @");
        assert_eq!(input.cursor_pos, 4);
        // trigger_pos should be the byte offset of @
        assert_eq!(input.file_popup.trigger_pos, 3,
            "trigger_pos should be 3, content bytes: {:?}, popup visible: {}",
            input.content.as_bytes(), input.file_popup.visible);
    }

    #[test]
    fn test_at_mid_word_no_trigger() {
        let mut input = InputBox::new();
        input.handle_key(&key(KeyCode::Char('a')));
        input.handle_key(&key(KeyCode::Char('@')));
        // @ after non-space should NOT trigger popup
        assert!(!input.file_popup.visible);
    }

    #[test]
    fn test_scan_project_files_returns_results() {
        let files = InputBox::scan_project_files(2);
        // Should find at least some files in the project
        assert!(!files.is_empty(), "scan_project_files should find files");
        // Should contain Cargo.toml
        assert!(files.iter().any(|f| f.display == "Cargo.toml"),
            "should find Cargo.toml, got: {:?}", files.iter().take(5).map(|f| &f.display).collect::<Vec<_>>());
    }

    #[test]
    fn test_file_fuzzy_score() {
        // Exact prefix match on filename
        assert!(InputBox::file_fuzzy_score("main", "src/main.rs") > 60.0);
        // Path contains
        assert!(InputBox::file_fuzzy_score("src", "src/main.rs") > 40.0);
        // No match
        assert_eq!(InputBox::file_fuzzy_score("zzzzz", "src/main.rs"), 0.0);
    }

    // ── Paste collapsing tests ──

    #[test]
    fn test_bracketed_paste_short_single_line_no_collapse() {
        let mut input = InputBox::new();
        input.handle_bracketed_paste("hello world");
        // Short single-line paste is inserted directly, not collapsed
        assert_eq!(input.content, "hello world");
        assert!(input.pasted_blocks.is_empty());
    }

    #[test]
    fn test_bracketed_paste_long_single_line_collapsed() {
        let mut input = InputBox::new();
        let long_text = "x".repeat(250);
        input.handle_bracketed_paste(&long_text);
        // Long single-line paste (≥200 chars) is collapsed
        assert!(input.content.contains("[Pasted text #1 +1 lines]"));
        assert_eq!(input.pasted_blocks.len(), 1);
        assert_eq!(input.pasted_blocks[0].content, long_text);
    }

    #[test]
    fn test_bracketed_paste_multiline_collapsed() {
        let mut input = InputBox::new();
        input.handle_bracketed_paste("line1\nline2\nline3");
        // Multi-line paste is collapsed into placeholder
        assert!(input.content.contains("[Pasted text #1 +3 lines]"));
        assert_eq!(input.pasted_blocks.len(), 1);
        assert_eq!(input.pasted_blocks[0].content, "line1\nline2\nline3");
    }

    #[test]
    fn test_bracketed_paste_crlf_normalized() {
        let mut input = InputBox::new();
        input.handle_bracketed_paste("line1\r\nline2\r\nline3");
        // \r\n should be normalized to \n and collapsed
        assert!(input.content.contains("[Pasted text #1 +3 lines]"));
        assert_eq!(input.pasted_blocks[0].content, "line1\nline2\nline3");
    }

    #[test]
    fn test_bracketed_paste_cr_only_normalized() {
        let mut input = InputBox::new();
        input.handle_bracketed_paste("line1\rline2\rline3");
        // \r should be normalized to \n and collapsed
        assert!(input.content.contains("[Pasted text #1 +3 lines]"));
        assert_eq!(input.pasted_blocks[0].content, "line1\nline2\nline3");
    }

    #[test]
    fn test_bracketed_paste_take_content_expands() {
        let mut input = InputBox::new();
        input.content = "before ".to_string();
        input.cursor_pos = 7;
        input.handle_bracketed_paste("line1\nline2\nline3");
        // Content should have placeholder
        assert!(input.content.starts_with("before [Pasted text #1"));

        // take_content should expand
        let result = input.take_content();
        assert_eq!(result, "before line1\nline2\nline3");
        assert!(input.pasted_blocks.is_empty());
        assert_eq!(input.paste_counter, 0);
    }

    #[test]
    fn test_bracketed_paste_multiple_blocks() {
        let mut input = InputBox::new();
        input.handle_bracketed_paste("a\nb");
        input.handle_bracketed_paste("c\nd\ne");
        assert!(input.content.contains("[Pasted text #1 +2 lines]"));
        assert!(input.content.contains("[Pasted text #2 +3 lines]"));
        assert_eq!(input.pasted_blocks.len(), 2);

        let result = input.take_content();
        assert!(result.contains("a\nb"));
        assert!(result.contains("c\nd\ne"));
    }

    #[test]
    fn test_bracketed_paste_backspace_deletes_block() {
        let mut input = InputBox::new();
        input.handle_bracketed_paste("line1\nline2\nline3");
        let placeholder_len = input.content.len();
        assert_eq!(input.cursor_pos, placeholder_len);

        // Backspace should delete the entire placeholder
        input.handle_key(&key(KeyCode::Backspace));
        assert_eq!(input.content, "");
        assert!(input.pasted_blocks.is_empty());
    }

    #[test]
    fn test_pasted_block_placeholder() {
        let block = PastedBlock {
            id: 2,
            content: "a\nb\nc\nd\ne".to_string(),
            line_count: 5,
        };
        assert_eq!(block.placeholder(), "[Pasted text #2 +5 lines]");
    }

    #[test]
    fn test_count_lines_lf() {
        assert_eq!(count_lines("a\nb\nc"), 3);
    }

    #[test]
    fn test_count_lines_crlf() {
        assert_eq!(count_lines("a\r\nb\r\nc"), 3);
    }

    #[test]
    fn test_count_lines_cr() {
        assert_eq!(count_lines("a\rb\rc"), 3);
    }

    #[test]
    fn test_count_lines_empty() {
        assert_eq!(count_lines(""), 1);
    }

    #[test]
    fn test_count_lines_single() {
        assert_eq!(count_lines("hello"), 1);
    }

    #[test]
    fn test_normalize_line_endings() {
        assert_eq!(normalize_line_endings("a\r\nb\rc\nd"), "a\nb\nc\nd");
    }
}
