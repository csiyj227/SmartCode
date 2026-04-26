use crossterm::event::{Event, KeyCode, KeyModifiers, EventStream, MouseEventKind};
use futures::StreamExt;
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Paragraph, Clear};
use tokio::sync::mpsc;

use super::chat::ChatView;
use super::input::InputBox;
use super::status::StatusBar;
use super::permission_dialog::PermissionDialog;
use super::theme::Theme;
use super::slash_commands::{handle_slash_command, SlashResult, SlashAction};
use super::search::SearchState;
use super::clipboard::Clipboard;

/// TUI → Agent 引擎的命令
pub enum UserCommand {
    /// 提交用户消息
    Submit(String),
    /// 取消当前操作
    Cancel,
    /// 切换模型
    SwitchModel(String),
    /// 恢复会话
    Resume(String),
    /// 回退对话到指定消息索引
    Rewind(usize),
    /// 循环切换权限模式 (Shift+Tab)
    CyclePermissionMode,
    /// 撤销文件修改（不截断对话）
    Undo,
    /// 插件管理
    PluginList,
    PluginInstall(String),
    PluginUninstall(String),
    PluginEnable(String),
    PluginDisable(String),
    /// 退出
    Quit,
}

/// Agent 引擎 → TUI 的事件
#[derive(Debug, Clone)]
pub enum UiEvent {
    /// 流式文本片段
    TextDelta(String),
    /// 工具调用开始（流阶段，参数还不完整）
    ToolStart { name: String },
    /// 工具调用结束
    ToolEnd,
    /// 工具开始执行（含完整输入）
    ToolExecuting {
        tool_name: String,
        input: serde_json::Value,
    },
    /// 工具执行完成（含结果摘要）
    ToolCompleted {
        tool_name: String,
        result_content: String,
        is_error: bool,
        duration_ms: u64,
    },
    /// 权限确认请求（需要 TUI 弹窗让用户选择）
    PermissionRequest {
        tool_name: String,
        input: serde_json::Value,
        reason: String,
    },
    /// AskUserQuestion 用户输入请求
    UserInputRequest {
        tool_use_id: String,
        questions: serde_json::Value,
    },
    /// 本轮完成
    TurnDone,
    /// 错误
    Error(String),
    /// Token 使用更新
    UsageUpdate {
        input_tokens: u64,
        output_tokens: u64,
        cache_read_tokens: u64,
        cache_creation_tokens: u64,
    },
    /// 模型已切换
    ModelSwitched(String),
    /// 系统消息（用于 shell 命令输出等）
    SystemMessage(String),
    /// 权限模式已切换
    PermissionModeChanged(String),
    /// 文件撤销完成
    UndoCompleted {
        restored_files: Vec<(String, String)>,
    },
    /// 对话已回退，携带恢复的用户消息文本（填入输入框）
    ConversationRewound {
        restored_text: Option<String>,
        remaining_messages: usize,
        /// 恢复的文件列表：(路径, 动作 "Restored"/"Deleted"/"Unchanged")
        restored_files: Vec<(String, String)>,
    },
}

/// TUI → Agent 引擎的权限响应
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionResponse {
    /// 允许执行（一次）
    Allow,
    /// 拒绝执行
    Deny,
    /// 本次会话始终允许同类操作
    AlwaysAllow,
}

/// AskUserQuestion 的用户输入响应
///
/// 复刻 SmartCode 的 AskUserQuestion 交互：
/// 工具发出问题后，TUI 渲染选项列表，用户选择后将答案
/// 通过此通道返回给 agent loop，替换 tool result。
#[derive(Debug, Clone)]
pub struct UserInputResponse {
    /// 每个问题的用户答案（key=问题文本, value=选择的 label 或自定义输入）
    pub answers: std::collections::HashMap<String, String>,
}

/// TUI 侧待处理的用户输入问题
#[derive(Debug, Clone)]
struct PendingUserInput {
    /// 问题列表（从 AskUserQuestion 工具传来）
    questions: Vec<PendingQuestion>,
    /// 当前正在回答的问题索引
    current_question: usize,
    /// 当前选中的选项索引
    selected_option: usize,
    /// 已收集的答案
    answers: std::collections::HashMap<String, String>,
}

/// 单个待回答的问题
#[derive(Debug, Clone)]
struct PendingQuestion {
    text: String,
    header: String,
    options: Vec<(String, String)>, // (label, description)
    multi_select: bool,
    /// 多选模式下已选中的索引
    selected_indices: std::collections::HashSet<usize>,
}

/// Application-wide reactive state tracking
#[derive(Debug, Clone)]
pub struct AppState {
    /// Current application mode
    pub mode: AppMode,
    /// Whether the command palette is visible
    pub command_palette_visible: bool,
    /// Whether the keyboard shortcut overlay is visible
    pub shortcut_overlay_visible: bool,
    /// Current panel layout mode
    pub panel_mode: PanelMode,
    /// Total session cost in USD
    pub session_cost_usd: f64,
    /// Total messages exchanged
    pub total_messages: usize,
    /// Last update timestamp
    pub last_update: std::time::Instant,
    /// Whether status bar is expanded
    pub status_expanded: bool,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            mode: AppMode::Chat,
            command_palette_visible: false,
            shortcut_overlay_visible: false,
            panel_mode: PanelMode::Single,
            session_cost_usd: 0.0,
            total_messages: 0,
            last_update: std::time::Instant::now(),
            status_expanded: false,
        }
    }
}

/// Application mode
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppMode {
    /// Normal chat mode
    Chat,
    /// Command palette is open
    CommandPalette,
    /// Viewing keyboard shortcuts
    ShortcutOverlay,
    /// Diff review mode
    DiffReview,
}

/// Panel layout mode
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelMode {
    /// Single panel (chat only)
    Single,
    /// Two panels (chat + sidebar)
    Split,
    /// Three panels (chat + sidebar + preview)
    Triple,
}

/// Command palette entry
#[derive(Debug, Clone)]
pub struct PaletteEntry {
    /// Display name
    pub name: String,
    /// Keyboard shortcut (if any)
    pub shortcut: Option<String>,
    /// Command to execute
    pub command: String,
    /// Category for grouping
    pub category: String,
}

/// Command palette state
#[derive(Debug, Clone)]
pub struct CommandPalette {
    /// Search query
    pub query: String,
    /// All available commands
    pub entries: Vec<PaletteEntry>,
    /// Filtered entries matching the query
    pub filtered: Vec<usize>,
    /// Selected index in filtered list
    pub selected: usize,
    /// Whether the palette is visible
    pub visible: bool,
}

impl CommandPalette {
    pub fn new() -> Self {
        let entries = vec![
            PaletteEntry {
                name: "Clear Chat".into(),
                shortcut: None,
                command: "/clear".into(),
                category: "Chat".into(),
            },
            PaletteEntry {
                name: "Toggle Theme".into(),
                shortcut: Some("Alt+T".into()),
                command: "/theme".into(),
                category: "Appearance".into(),
            },
            PaletteEntry {
                name: "Show Cost".into(),
                shortcut: None,
                command: "/cost".into(),
                category: "Info".into(),
            },
            PaletteEntry {
                name: "Switch Model".into(),
                shortcut: None,
                command: "/model".into(),
                category: "Config".into(),
            },
            PaletteEntry {
                name: "Compact Context".into(),
                shortcut: None,
                command: "/compact".into(),
                category: "Chat".into(),
            },
            PaletteEntry {
                name: "Export Conversation".into(),
                shortcut: None,
                command: "/export".into(),
                category: "File".into(),
            },
            PaletteEntry {
                name: "Toggle Vim Mode".into(),
                shortcut: None,
                command: "/vim".into(),
                category: "Config".into(),
            },
            PaletteEntry {
                name: "Run Doctor".into(),
                shortcut: None,
                command: "/doctor".into(),
                category: "Debug".into(),
            },
            PaletteEntry {
                name: "Toggle Fast Mode".into(),
                shortcut: None,
                command: "/fast".into(),
                category: "Config".into(),
            },
            PaletteEntry {
                name: "Quit".into(),
                shortcut: Some("Ctrl+C".into()),
                command: "/quit".into(),
                category: "App".into(),
            },
        ];

        let filtered = (0..entries.len()).collect();
        Self {
            query: String::new(),
            entries,
            filtered,
            selected: 0,
            visible: false,
        }
    }

    /// Open the palette
    pub fn open(&mut self) {
        self.visible = true;
        self.query.clear();
        self.selected = 0;
        self.filter();
    }

    /// Close the palette
    pub fn close(&mut self) {
        self.visible = false;
        self.query.clear();
    }

    /// Update the search filter
    pub fn filter(&mut self) {
        let query = self.query.to_lowercase();
        self.filtered = self.entries.iter()
            .enumerate()
            .filter(|(_, e)| {
                query.is_empty()
                    || e.name.to_lowercase().contains(&query)
                    || e.command.to_lowercase().contains(&query)
                    || e.category.to_lowercase().contains(&query)
            })
            .map(|(i, _)| i)
            .collect();
        self.selected = 0;
    }

    /// Move selection up
    pub fn select_prev(&mut self) {
        if self.selected > 0 {
            self.selected -= 1;
        } else if !self.filtered.is_empty() {
            self.selected = self.filtered.len() - 1;
        }
    }

    /// Move selection down
    pub fn select_next(&mut self) {
        if !self.filtered.is_empty() {
            self.selected = (self.selected + 1) % self.filtered.len();
        }
    }

    /// Get the currently selected command
    pub fn selected_command(&self) -> Option<&str> {
        self.filtered.get(self.selected)
            .and_then(|&idx| self.entries.get(idx))
            .map(|e| e.command.as_str())
    }

    /// Type a character into the search query
    pub fn type_char(&mut self, c: char) {
        self.query.push(c);
        self.filter();
    }

    /// Delete last character from query
    pub fn backspace(&mut self) {
        self.query.pop();
        self.filter();
    }

    /// Render the command palette overlay
    pub fn render(&self, frame: &mut Frame, area: Rect) {
        if !self.visible {
            return;
        }

        // Center the palette
        let w = area.width.min(60).max(30);
        let h = (self.filtered.len() as u16 + 4).min(area.height - 4).max(6);
        let x = area.x + (area.width.saturating_sub(w)) / 2;
        let y = area.y + 2;
        let palette_area = Rect::new(x, y, w, h);

        // Clear background
        frame.render_widget(Clear, palette_area);

        let mut lines: Vec<Line> = Vec::new();

        // Search prompt
        let search_line = Line::from(vec![
            Span::styled("> ", Style::default().fg(Color::Yellow)),
            Span::styled(
                if self.query.is_empty() { "Type to search commands..." } else { &self.query },
                if self.query.is_empty() {
                    Style::default().fg(Color::DarkGray)
                } else {
                    Style::default().fg(Color::White)
                },
            ),
        ]);
        lines.push(search_line);
        lines.push(Line::from(""));

        // Entries
        let visible_count = (h as usize).saturating_sub(4);
        let start = if self.selected >= visible_count {
            self.selected - visible_count + 1
        } else {
            0
        };

        for (display_idx, &entry_idx) in self.filtered.iter().enumerate().skip(start).take(visible_count) {
            let entry = &self.entries[entry_idx];
            let is_selected = display_idx == self.selected;
            let prefix = if is_selected { "▸ " } else { "  " };

            let name_style = if is_selected {
                Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::White)
            };

            let mut spans = vec![
                Span::styled(prefix, Style::default().fg(Color::Yellow)),
                Span::styled(entry.name.clone(), name_style),
            ];

            if let Some(ref shortcut) = entry.shortcut {
                spans.push(Span::styled(
                    format!("  [{}]", shortcut),
                    Style::default().fg(Color::DarkGray),
                ));
            }

            lines.push(Line::from(spans));
        }

        let para = Paragraph::new(lines)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" Command Palette (Ctrl+K) ")
                    .border_style(Style::default().fg(Color::Cyan)),
            );

        frame.render_widget(para, palette_area);
    }
}

/// Keyboard shortcut overlay
pub struct ShortcutOverlay;

impl ShortcutOverlay {
    pub fn render(frame: &mut Frame, area: Rect) {
        let shortcuts = vec![
            ("Ctrl+C", "Cancel / Quit"),
            ("Ctrl+D", "Quit (empty input)"),
            ("Ctrl+L", "Scroll to Bottom"),
            ("Ctrl+F", "Search Chat"),
            ("Ctrl+T", "Toggle Tool Output"),
            ("Ctrl+Y", "Copy Code Block"),
            ("Ctrl+K", "Command Palette"),
            ("Ctrl+R", "History Search"),
            ("Ctrl+A", "Line Start"),
            ("Ctrl+E", "Line End"),
            ("Ctrl+W", "Delete Word"),
            ("Ctrl+U", "Clear Before Cursor"),
            ("Ctrl+Z", "Undo"),
            ("Ctrl+O", "Toggle Verbose Output"),
            ("Ctrl+G", "Open External Editor"),
            ("Alt+T", "Toggle Theme"),
            ("Alt+O", "Search Chat"),
            ("Alt+P", "Cycle Panel Mode"),
            ("Alt+←/→", "Word Navigate"),
            ("Shift+Enter", "New Line"),
            ("Shift+Tab", "Cycle Permission Mode"),
            ("Tab", "Auto-Complete"),
            ("@", "File Reference"),
            ("Esc", "Cancel Stream / Close"),
            ("PageUp/Down", "Scroll Half Page"),
            ("Shift+↑/↓", "Scroll Chat"),
            ("Ctrl+Home/End", "Jump Top/Bottom"),
            ("Ctrl+Shift+C", "Copy Selection"),
            ("↑/↓", "History Navigate"),
            ("?", "This Help"),
        ];

        let w = area.width.min(50).max(30);
        let h = (shortcuts.len() as u16 + 3).min(area.height - 2);
        let x = area.x + (area.width.saturating_sub(w)) / 2;
        let y = area.y + (area.height.saturating_sub(h)) / 2;
        let overlay_area = Rect::new(x, y, w, h);

        frame.render_widget(Clear, overlay_area);

        let lines: Vec<Line> = shortcuts.iter().map(|(key, desc)| {
            Line::from(vec![
                Span::styled(
                    format!("{:>16}", key),
                    Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD),
                ),
                Span::styled("  ", Style::default()),
                Span::styled(
                    desc.to_string(),
                    Style::default().fg(Color::White),
                ),
            ])
        }).collect();

        let para = Paragraph::new(lines)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" Keyboard Shortcuts (? to close) ")
                    .border_style(Style::default().fg(Color::Yellow)),
            );

        frame.render_widget(para, overlay_area);
    }
}

/// 顶部状态栏：紧凑格式 — model · tokens · cost · branch
pub fn render_enhanced_status_bar(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    status_bar: &StatusBar,
    waiting: bool,
    theme: &Theme,
) {
    let status_icon = if waiting { "⟳" } else { "●" };
    let dim = Style::default().fg(Color::Rgb(80, 80, 80));

    let mut parts: Vec<Span> = Vec::new();

    // Status icon + model
    parts.push(Span::styled(
        format!(" {} {} ", status_icon, status_bar.model),
        theme.status_bar,
    ));

    parts.push(Span::styled(" · ", dim));

    // Token usage — use distinct color so it stands out from the model name
    let token_style = Style::default().fg(Color::Rgb(140, 180, 220));
    let mut token_str = format!(
        "{}↓ {}↑",
        StatusBar::format_tokens_pub(status_bar.input_tokens),
        StatusBar::format_tokens_pub(status_bar.output_tokens),
    );
    if status_bar.cache_read_tokens > 0 {
        token_str.push_str(&format!(" {}⚡", StatusBar::format_tokens_pub(status_bar.cache_read_tokens)));
    }
    parts.push(Span::styled(token_str, token_style));

    // Context window percentage
    let context_window = crate::commands::context::context_window_for_model(&status_bar.model);
    if context_window > 0 && status_bar.input_tokens > 0 {
        let pct = (status_bar.input_tokens as f64 / context_window as f64 * 100.0).min(100.0);
        let pct_color = if pct > 80.0 {
            Color::Rgb(220, 80, 80) // red when near limit
        } else if pct > 60.0 {
            Color::Rgb(220, 180, 60) // yellow
        } else {
            Color::Rgb(100, 160, 100) // green
        };
        parts.push(Span::styled(
            format!(" ({:.0}%)", pct),
            Style::default().fg(pct_color),
        ));
    }

    // Git branch
    if let Some(ref branch) = status_bar.git_branch {
        parts.push(Span::styled(" · ", dim));
        parts.push(Span::styled(
            format!("⎇ {}", branch),
            Style::default().fg(Color::Rgb(100, 160, 100)),
        ));
    }

    let line = Line::from(parts);
    let para = Paragraph::new(line).style(theme.status_bar);
    frame.render_widget(para, area);
}

/// TUI 应用状态
pub struct App {
    /// 是否退出
    pub should_quit: bool,
    /// 对话视图
    pub chat_view: ChatView,
    /// 输入框
    pub input_box: InputBox,
    /// 状态栏
    pub status_bar: StatusBar,
    /// 权限弹窗
    pub permission_dialog: PermissionDialog,
    /// 主题
    pub theme: Theme,
    /// 是否正在等待 AI 响应
    pub waiting: bool,
    /// 发送命令给引擎的通道
    cmd_tx: mpsc::UnboundedSender<UserCommand>,
    /// 接收引擎事件的通道
    ui_rx: mpsc::UnboundedReceiver<UiEvent>,
    /// 发送 UI 事件的通道（用于 shell 命令回调等）
    ui_tx: mpsc::UnboundedSender<UiEvent>,
    /// Application-wide state
    pub app_state: AppState,
    /// Command palette
    pub command_palette: CommandPalette,
    /// Chat search state (Ctrl+F)
    pub chat_search: SearchState,
    /// Clipboard manager
    clipboard: Clipboard,
    /// 记录聊天区可用高度（扣除底部浮层，用于半屏滚动）
    last_chat_height: u16,
    /// 鼠标滚轮加速：上次滚轮时间
    last_wheel_time: std::time::Instant,
    /// 鼠标滚轮加速：当前倍数
    wheel_accel: f32,
    /// 鼠标文本选区
    selection: super::selection::TextSelection,
    /// 是否启用了鼠标捕获
    mouse_enabled: bool,
    /// 权限响应发送端（TUI → Agent 引擎）
    permission_tx: mpsc::UnboundedSender<PermissionResponse>,
    /// 用户输入响应发送端（AskUserQuestion: TUI → Agent 引擎）
    user_input_tx: mpsc::UnboundedSender<UserInputResponse>,
    /// 当前 AskUserQuestion 的问题数据（用于渲染选项和收集答案）
    pending_user_input: Option<PendingUserInput>,
    /// Agent 轮次开始时间（用于判断是否响铃通知）
    turn_start_time: Option<std::time::Instant>,
    /// 上一轮结束时的累计费用（用于计算每轮费用增量）
    prev_turn_cost_usd: f64,
    /// 上一轮结束时的累计 token 数（用于计算每轮 token 增量）
    prev_turn_input_tokens: u64,
    prev_turn_output_tokens: u64,
    prev_turn_cache_read_tokens: u64,
    /// Flag: need to open external editor (set by Ctrl+G, processed in main_loop)
    needs_external_editor: bool,
}

impl App {
    pub fn new(
        cmd_tx: mpsc::UnboundedSender<UserCommand>,
        ui_tx: mpsc::UnboundedSender<UiEvent>,
        ui_rx: mpsc::UnboundedReceiver<UiEvent>,
        model_name: String,
        permission_tx: mpsc::UnboundedSender<PermissionResponse>,
        user_input_tx: mpsc::UnboundedSender<UserInputResponse>,
    ) -> Self {
        let mut status_bar = StatusBar::new();
        status_bar.model = model_name;

        Self {
            should_quit: false,
            chat_view: ChatView::new(),
            input_box: InputBox::new(),
            status_bar,
            permission_dialog: PermissionDialog::new(),
            theme: Theme::default(),
            waiting: false,
            cmd_tx,
            ui_rx,
            ui_tx,
            app_state: AppState::default(),
            command_palette: CommandPalette::new(),
            chat_search: SearchState::new(),
            clipboard: Clipboard::new(),
            last_chat_height: 20,
            last_wheel_time: std::time::Instant::now(),
            wheel_accel: 1.0,
            selection: super::selection::TextSelection::new(),
            mouse_enabled: std::env::var("SMARTCODE_DISABLE_MOUSE").is_err(),
            permission_tx,
            user_input_tx,
            pending_user_input: None,
            turn_start_time: None,
            prev_turn_cost_usd: 0.0,
            prev_turn_input_tokens: 0,
            prev_turn_output_tokens: 0,
            prev_turn_cache_read_tokens: 0,
            needs_external_editor: false,
        }
    }

    /// 标记进入等待状态并记录开始时间
    fn start_waiting(&mut self) {
        self.waiting = true;
        self.turn_start_time = Some(std::time::Instant::now());
    }

    /// Update reactive state from current UI state
    fn sync_app_state(&mut self) {
        self.app_state.total_messages = self.chat_view.message_count();
        self.app_state.session_cost_usd = self.chat_view.cost_tracker.total_cost_usd;
        self.app_state.last_update = std::time::Instant::now();

        // Update mode based on overlay states
        if self.command_palette.visible {
            self.app_state.mode = AppMode::CommandPalette;
        } else if self.app_state.shortcut_overlay_visible {
            self.app_state.mode = AppMode::ShortcutOverlay;
        } else {
            self.app_state.mode = AppMode::Chat;
        }
    }

    /// Toggle panel mode cycling through Single -> Split -> Triple -> Single
    pub fn cycle_panel_mode(&mut self) {
        self.app_state.panel_mode = match self.app_state.panel_mode {
            PanelMode::Single => PanelMode::Split,
            PanelMode::Split => PanelMode::Triple,
            PanelMode::Triple => PanelMode::Single,
        };
    }

    /// 启动 TUI 主循环
    pub async fn run(&mut self) -> anyhow::Result<()> {
        // 设置 panic hook：确保 panic 时恢复终端状态
        let original_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let _ = restore_terminal();
            original_hook(info);
        }));

        // 进入 raw 模式 + 备用屏幕
        crossterm::terminal::enable_raw_mode()?;
        // RAII 守卫：无论后续代码如何退出（错误、panic），都能恢复终端
        let _terminal_guard = TerminalGuard::new(self.mouse_enabled);

        let mut stdout = std::io::stdout();
        if self.mouse_enabled {
            crossterm::execute!(
                stdout,
                crossterm::terminal::EnterAlternateScreen,
                crossterm::event::EnableMouseCapture,
                crossterm::event::EnableBracketedPaste
            )?;
        } else {
            crossterm::execute!(
                stdout,
                crossterm::terminal::EnterAlternateScreen,
                crossterm::event::EnableBracketedPaste
            )?;
        }

        let backend = CrosstermBackend::new(stdout);
        let mut terminal = Terminal::new(backend)?;

        // 加载历史记录
        self.input_box.load_history_from_disk();

        // 欢迎横幅 — 复刻 SmartCode WelcomeV2 风格（皮卡丘 + 环境信息）
        let cwd = std::env::current_dir()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| ".".to_string());
        let model = self.status_bar.model.clone();
        let branch = self.status_bar.git_branch.clone().unwrap_or_default();
        let smartcode_md = if std::path::Path::new("SMARTCODE.md").exists() { "1" } else { "0" };
        // 用 \x01 分隔 key=value 数据，避免与显示文本冲突
        self.chat_view.push_system(&format!(
            "[WELCOME]model={}\x01cwd={}\x01branch={}\x01smartcode_md={}",
            model, cwd, branch, smartcode_md
        ));

        let result = self.main_loop(&mut terminal).await;

        // 保存历史记录
        self.input_box.save_history_to_disk();

        // 恢复终端（显式 drop guard，确保在打印 session summary 前恢复）
        drop(_terminal_guard);
        terminal.show_cursor()?;

        // 打印会话费用摘要（复刻 SmartCode 退出时的 cost summary）
        let sb = &self.status_bar;
        let total_tokens = sb.input_tokens + sb.output_tokens;
        if total_tokens > 0 {
            eprintln!();
            eprintln!("Session summary:");
            eprintln!("  Model: {}", sb.model);
            eprintln!("  Input tokens:  {} (cache read: {}, cache write: {})",
                sb.input_tokens, sb.cache_read_tokens, sb.cache_write_tokens);
            eprintln!("  Output tokens: {}", sb.output_tokens);
            if sb.cache_savings_usd > 0.001 {
                // eprintln!("  Total cost:    ${:.4} (saved ${:.4} via cache)", sb.cost_usd, sb.cache_savings_usd);
            } else {
                // eprintln!("  Total cost:    ${:.4}", sb.cost_usd);
            }
        }

        result
    }

    /// 主事件循环（异步事件驱动，不再 busy-loop）
    async fn main_loop<B: Backend + std::io::Write>(
        &mut self,
        terminal: &mut Terminal<B>,
    ) -> anyhow::Result<()> {
        // 使用 crossterm EventStream 实现真正的异步终端事件
        let mut event_stream = EventStream::new();

        // Cron 调度器定时器（每 30 秒检查一次）
        let mut cron_interval = tokio::time::interval(std::time::Duration::from_secs(30));
        cron_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        // 动画 tick 定时器（80ms — spinner + 光标动画）
        let mut anim_interval = tokio::time::interval(std::time::Duration::from_millis(80));
        anim_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            // 渲染
            terminal.draw(|frame| self.render(frame))?;

            tokio::select! {
                // 异步等待终端事件（不再轮询）
                maybe_event = event_stream.next() => {
                    match maybe_event {
                        Some(Ok(ev)) => self.handle_terminal_event(&ev),
                        Some(Err(e)) => {
                            tracing::warn!("终端事件读取错误: {}", e);
                        }
                        None => {
                            // 终端事件流结束
                            self.should_quit = true;
                        }
                    }
                }
                // 接收引擎事件
                ui_event = self.ui_rx.recv() => {
                    match ui_event {
                        Some(ev) => self.handle_ui_event(ev),
                        None => {
                            // 引擎任务已退出（可能 panic 或异常终止）
                            self.chat_view.push_system("[错误] 引擎任务意外退出，请重启 SmartCode");
                            self.should_quit = true;
                        }
                    }
                }
                // 动画 tick: 推进 spinner 帧（仅在 streaming 时有视觉效果）
                _ = anim_interval.tick() => {
                    if self.waiting || self.chat_view.streaming {
                        self.chat_view.tick_spinner();
                    }
                }
                // Cron 调度器定时检查
                _ = cron_interval.tick() => {
                    self.check_cron_jobs();
                }
            }

            // Ctrl+G: 外部编辑器（需要暂停/恢复终端）
            if self.needs_external_editor {
                self.needs_external_editor = false;
                self.open_external_editor(terminal)?;
            }

            if self.should_quit {
                let _ = self.cmd_tx.send(UserCommand::Quit);
                break;
            }
        }
        Ok(())
    }

    /// 检查 cron 定时任务并触发
    fn check_cron_jobs(&self) {
        if self.waiting {
            // 引擎繁忙时跳过
            return;
        }

        let cmd_tx = self.cmd_tx.clone();
        tokio::spawn(async move {
            let scheduler = crate::tools::cron::global_scheduler();
            let pending = scheduler.tick().await;
            for fire in pending {
                tracing::info!("Cron 触发任务 {}: {}", fire.job_id, fire.prompt);
                let _ = cmd_tx.send(UserCommand::Submit(fire.prompt));
            }
        });
    }

    /// 处理终端按键事件
    fn handle_terminal_event(&mut self, event: &Event) {
        // 调试：记录所有终端事件类型
        match event {
            Event::Paste(t) => tracing::info!("[EVENT] Paste: {} bytes, {} lines", t.len(), t.lines().count()),
            Event::Key(k) => tracing::debug!("[EVENT] Key: {:?}", k),
            Event::Mouse(_) => {},
            other => tracing::debug!("[EVENT] Other: {:?}", other),
        }

        // Mouse events
        if let Event::Mouse(mouse) = event {
            match mouse.kind {
                MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                    // 滚动时清除选区（复刻 SmartCode 行为）
                    self.selection.clear();

                    // 鼠标滚轮加速：40ms 内连续事件递增 0.3，最大 6x
                    let now = std::time::Instant::now();
                    let gap = now.duration_since(self.last_wheel_time).as_millis() as f32;
                    self.last_wheel_time = now;
                    if gap < 40.0 {
                        self.wheel_accel = (self.wheel_accel + 0.3).min(6.0);
                    } else {
                        self.wheel_accel = 1.0;
                    }
                    let base = std::env::var("SMARTCODE_SCROLL_SPEED")
                        .ok().and_then(|s| s.parse::<u16>().ok()).unwrap_or(1);
                    let amount = (base as f32 * self.wheel_accel).round().max(1.0) as u16;

                    match mouse.kind {
                        MouseEventKind::ScrollUp => {
                            self.chat_view.scroll_up(amount);
                        }
                        MouseEventKind::ScrollDown => {
                            self.chat_view.scroll_down(amount);
                        }
                        _ => {}
                    }
                }
                MouseEventKind::Down(crossterm::event::MouseButton::Left) => {
                    self.selection.start(mouse.column, mouse.row);
                }
                MouseEventKind::Drag(crossterm::event::MouseButton::Left) => {
                    self.selection.extend(mouse.column, mouse.row);
                }
                MouseEventKind::Up(crossterm::event::MouseButton::Left) => {
                    if self.selection.finish() {
                        if let Some(text) = self.extract_selected_text() {
                            let _ = self.clipboard.copy(&text);
                        }
                    }
                }
                _ => {}
            }
            return;
        }

        // Bracketed paste event — delegate to InputBox collapsing
        if let Event::Paste(text) = event {
            tracing::info!("收到 BracketedPaste 事件: {} 字符, {} 行", text.len(), text.lines().count());
            if !self.waiting {
                self.input_box.handle_bracketed_paste(text);
            }
            return;
        }

        if let Event::Key(key) = event {
            // 只处理 Press 事件，忽略 Release/Repeat。
            // 部分终端 + IME 组合会对同一按键发送多种 kind，
            // 不过滤会导致字符重复插入、拼音字母污染 content、折行震荡。
            if key.kind != crossterm::event::KeyEventKind::Press {
                return;
            }

            // 权限弹窗模式
            if self.permission_dialog.visible {
                self.permission_dialog.handle_key(key);
                // 用户做出选择后，发送权限响应给 agent 引擎
                if let Some(choice) = self.permission_dialog.take_choice() {
                    let response = match choice {
                        super::permission_dialog::PermissionChoice::Allow => PermissionResponse::Allow,
                        super::permission_dialog::PermissionChoice::AlwaysAllow
                        | super::permission_dialog::PermissionChoice::PermanentAllow => PermissionResponse::AlwaysAllow,
                        super::permission_dialog::PermissionChoice::Deny => PermissionResponse::Deny,
                    };
                    let _ = self.permission_tx.send(response);
                }
                return;
            }

            // AskUserQuestion 用户输入模式
            if self.pending_user_input.is_some() {
                let finished = self.handle_user_input_key(key);
                if finished {
                    // 收集所有答案并发送
                    if let Some(pending) = self.pending_user_input.take() {
                        let _ = self.user_input_tx.send(UserInputResponse {
                            answers: pending.answers,
                        });
                    }
                }
                return;
            }

            // Command palette mode
            if self.command_palette.visible {
                match key.code {
                    KeyCode::Esc => {
                        self.command_palette.close();
                    }
                    KeyCode::Enter => {
                        if let Some(cmd) = self.command_palette.selected_command() {
                            let cmd = cmd.to_string();
                            self.command_palette.close();
                            // Execute the command as if typed
                            self.input_box.content = cmd;
                            self.input_box.cursor_pos = self.input_box.content.len();
                            // Simulate Enter press
                            let content = self.input_box.take_content();
                            if !content.trim().is_empty() {
                                self.input_box.push_history(content.clone());
                                self.execute_input(content);
                            }
                        }
                    }
                    KeyCode::Up => {
                        self.command_palette.select_prev();
                    }
                    KeyCode::Down => {
                        self.command_palette.select_next();
                    }
                    KeyCode::Backspace => {
                        self.command_palette.backspace();
                    }
                    KeyCode::Char(c) => {
                        self.command_palette.type_char(c);
                    }
                    _ => {}
                }
                self.sync_app_state();
                return;
            }

            // Shortcut overlay mode
            if self.app_state.shortcut_overlay_visible {
                match key.code {
                    KeyCode::Esc | KeyCode::Char('?') | KeyCode::Char('q') => {
                        self.app_state.shortcut_overlay_visible = false;
                    }
                    _ => {}
                }
                self.sync_app_state();
                return;
            }

            // Chat search mode (Ctrl+F)
            if self.chat_search.is_active {
                match key.code {
                    KeyCode::Esc => {
                        self.chat_search.deactivate();
                    }
                    KeyCode::Enter if key.modifiers.contains(KeyModifiers::SHIFT) => {
                        // Shift+Enter — previous match
                        if let Some(m) = self.chat_search.prev_match() {
                            let msg_idx = m.message_index;
                            self.chat_view.scroll_to_message(msg_idx);
                        }
                    }
                    KeyCode::Enter => {
                        // Enter — next match
                        if let Some(m) = self.chat_search.next_match() {
                            let msg_idx = m.message_index;
                            self.chat_view.scroll_to_message(msg_idx);
                        }
                    }
                    KeyCode::Backspace => {
                        let mut q = self.chat_search.query.clone();
                        q.pop();
                        let msgs: Vec<&str> = self.chat_view.messages.iter()
                            .map(|m| m.content.as_str()).collect();
                        self.chat_search.set_query(&q, &msgs);
                        // Scroll to first match
                        if let Some(m) = self.chat_search.current_match() {
                            let msg_idx = m.message_index;
                            self.chat_view.scroll_to_message(msg_idx);
                        }
                    }
                    KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                        let mut q = self.chat_search.query.clone();
                        q.push(c);
                        let msgs: Vec<&str> = self.chat_view.messages.iter()
                            .map(|m| m.content.as_str()).collect();
                        self.chat_search.set_query(&q, &msgs);
                        // Scroll to first match
                        if let Some(m) = self.chat_search.current_match() {
                            let msg_idx = m.message_index;
                            self.chat_view.scroll_to_message(msg_idx);
                        }
                    }
                    _ => {}
                }
                return;
            }

            // @ 文件弹窗打开时，优先交给 InputBox 处理（拦截 Enter/↑/↓/Esc/Tab）
            if self.input_box.file_popup.visible {
                match key.code {
                    KeyCode::Enter | KeyCode::Tab | KeyCode::Up | KeyCode::Down
                    | KeyCode::Esc | KeyCode::Backspace | KeyCode::Char(_) => {
                        self.input_box.handle_key(key);
                        return;
                    }
                    _ => {} // Ctrl+C 等仍由 App 处理
                }
            }

            match key.code {
                // Ctrl+K — Command palette
                KeyCode::Char('k') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    self.command_palette.open();
                    self.sync_app_state();
                    return;
                }

                // Ctrl+Shift+C — 复制选区文本
                KeyCode::Char('C') if key.modifiers.contains(KeyModifiers::CONTROL | KeyModifiers::SHIFT) => {
                    if self.selection.has_selection() {
                        if let Some(text) = self.extract_selected_text() {
                            match self.clipboard.copy(&text) {
                                Ok(_) => self.chat_view.push_system("✓ Copied to clipboard"),
                                Err(_) => self.chat_view.push_system("✗ Failed to copy"),
                            }
                        }
                        self.selection.clear();
                    }
                }

                // Ctrl+C
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    if self.waiting {
                        let _ = self.cmd_tx.send(UserCommand::Cancel);
                        self.waiting = false;
                        self.chat_view.push_system("── 已取消 ──");
                    } else if !self.input_box.content.is_empty() {
                        self.input_box.content.clear();
                        self.input_box.cursor_pos = 0;
                    } else {
                        self.should_quit = true;
                    }
                }

                // Ctrl+D — 退出 (Unix EOF)
                KeyCode::Char('d') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    if self.input_box.content.is_empty() {
                        self.should_quit = true;
                    }
                }

                // Ctrl+L — 清屏/滚动到底部
                KeyCode::Char('l') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    self.chat_view.scroll_to_bottom_force();
                }

                // Ctrl+F — Chat search
                KeyCode::Char('f') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    self.chat_search.activate();
                }

                // Ctrl+T — Toggle collapse of last tool result
                KeyCode::Char('t') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    self.chat_view.toggle_last_tool_result();
                }

                // Ctrl+Y — Copy last code block to clipboard
                KeyCode::Char('y') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    if let Some(code) = self.chat_view.last_code_block() {
                        match self.clipboard.copy(&code) {
                            Ok(_) => self.chat_view.push_system("✓ Code block copied to clipboard"),
                            Err(_) => self.chat_view.push_system("✗ Failed to copy to clipboard"),
                        }
                    } else {
                        self.chat_view.push_system("No code block found");
                    }
                }

                // Esc — 中断流式响应 / 关闭弹窗
                KeyCode::Esc => {
                    if self.app_state.shortcut_overlay_visible {
                        self.app_state.shortcut_overlay_visible = false;
                        self.sync_app_state();
                    } else if self.waiting {
                        let _ = self.cmd_tx.send(UserCommand::Cancel);
                        self.waiting = false;
                        self.chat_view.push_system("── 已取消 ──");
                    }
                }

                // Enter 提交
                KeyCode::Enter if !key.modifiers.contains(KeyModifiers::SHIFT) => {
                    if !self.waiting {
                        let content = self.input_box.take_content();
                        if !content.trim().is_empty() {
                            self.input_box.push_history(content.clone());

                            // 尝试解析 slash 命令
                            match handle_slash_command(&content) {
                                SlashResult::Handled(msg) => {
                                    self.chat_view.push_user(&content);
                                    self.chat_view.push_system(&msg);
                                }
                                SlashResult::Action(action) => {
                                    match action {
                                        SlashAction::Quit => {
                                            self.should_quit = true;
                                        }
                                        SlashAction::Clear => {
                                            self.chat_view.clear();
                                            self.chat_view.push_system("── 对话已清空 ──");
                                        }
                                        SlashAction::Compact => {
                                            self.chat_view.push_user(&content);
                                            let msg_count = self.chat_view.message_count();
                                            self.chat_view.push_system(
                                                &format!("⟳ Compacting conversation ({} messages)...", msg_count)
                                            );
                                            self.chat_view.start_assistant_message();
                                            self.start_waiting();
                                            let _ = self.cmd_tx.send(
                                                UserCommand::Submit("/compact".to_string())
                                            );
                                        }
                                        SlashAction::ToggleTheme => {
                                            self.theme = self.theme.toggled();
                                        }
                                        SlashAction::SwitchModel(model) => {
                                            self.chat_view.push_user(&content);
                                            let _ = self.cmd_tx.send(
                                                UserCommand::SwitchModel(model)
                                            );
                                        }
                                        SlashAction::ToggleFast => {
                                            self.status_bar.fast_mode = !self.status_bar.fast_mode;
                                            let mode = if self.status_bar.fast_mode { "ON" } else { "OFF" };
                                            self.chat_view.push_system(
                                                &format!("{}: {}", crate::i18n::t(crate::i18n::keys::TUI_FAST_MODE), mode)
                                            );
                                        }
                                        SlashAction::ShowCost => {
                                            let sb = &self.status_bar;
                                            let total = sb.input_tokens + sb.output_tokens;
                                            let context_window = crate::commands::context::context_window_for_model(&sb.model);
                                            let ctx_pct = if context_window > 0 && sb.input_tokens > 0 {
                                                format!(" ({:.1}% of context)", sb.input_tokens as f64 / context_window as f64 * 100.0)
                                            } else {
                                                String::new()
                                            };
                                            let savings = if sb.cache_savings_usd > 0.001 {
                                                format!("\n                                                 缓存节省 / Cache saved: ${:.4}", sb.cache_savings_usd)
                                            } else {
                                                String::new()
                                            };
                                            let cost_msg = format!(
                                                "─── 会话费用 / Session Cost ───\n\
                                                 模型 / Model: {}\n\
                                                 输入 tokens / Input: {}{}\n\
                                                 输出 tokens / Output: {}\n\
                                                 缓存读取 / Cache read: {}\n\
                                                 缓存写入 / Cache write: {}\n\
                                                 总计 tokens / Total: {}\n\
                                                 预估费用 / Estimated: ${:.6}{}",
                                                sb.model,
                                                sb.input_tokens, ctx_pct,
                                                sb.output_tokens,
                                                sb.cache_read_tokens,
                                                sb.cache_write_tokens,
                                                total,
                                                sb.cost_usd,
                                                savings,
                                            );
                                            self.chat_view.push_system(&cost_msg);
                                        }
                                        SlashAction::Doctor => {
                                            self.chat_view.push_system(&crate::tui::slash_commands::doctor_text_public());
                                        }
                                        SlashAction::Export(format) => {
                                            let export_result = self.export_conversation(&format);
                                            self.chat_view.push_system(&export_result);
                                        }
                                        SlashAction::ToggleVim => {
                                            self.input_box.toggle_vim();
                                            let mode = if self.input_box.vim.enabled { "ON" } else { "OFF" };
                                            self.chat_view.push_system(
                                                &format!("Vim 模式: {} / Vim mode: {}", mode, mode)
                                            );
                                        }
                                        SlashAction::Resume(session_id) => {
                                            self.chat_view.push_system(
                                                &format!("正在恢复会话 {} ...\nResuming session {}...", session_id, session_id)
                                            );
                                            let _ = self.cmd_tx.send(UserCommand::Resume(session_id));
                                            self.start_waiting();
                                        }
                                        SlashAction::Init => {
                                            self.chat_view.push_system("Initializing project...");
                                            let _ = self.cmd_tx.send(UserCommand::Submit("/init".to_string()));
                                            self.start_waiting();
                                        }
                                        SlashAction::Login => {
                                            self.chat_view.push_system("Starting authentication...");
                                            let _ = self.cmd_tx.send(UserCommand::Submit("/login".to_string()));
                                            self.start_waiting();
                                        }
                                        SlashAction::Logout => {
                                            self.chat_view.push_system("Logging out...");
                                            let _ = self.cmd_tx.send(UserCommand::Submit("/logout".to_string()));
                                        }
                                        SlashAction::Status => {
                                            let status = format!(
                                                "Status:\n  Model: {}\n  Messages: {}\n  Cost: ${:.4}\n  CWD: {}",
                                                self.status_bar.model,
                                                self.chat_view.message_count(),
                                                self.app_state.session_cost_usd,
                                                std::env::current_dir().unwrap_or_default().display(),
                                            );
                                            self.chat_view.push_system(&status);
                                        }
                                        SlashAction::Rewind(n) => {
                                            // 回退对话
                                            let _ = self.cmd_tx.send(UserCommand::Rewind(n));
                                        }
                                        SlashAction::Undo => {
                                            let _ = self.cmd_tx.send(UserCommand::Undo);
                                        }
                                        SlashAction::SetPermissionMode(mode) => {
                                            // 通过引擎设置权限模式
                                            if mode == "plan" {
                                                self.chat_view.push_system("Switching to Plan mode...");
                                            }
                                            let _ = self.cmd_tx.send(UserCommand::CyclePermissionMode);
                                        }
                                        SlashAction::PluginList => {
                                            let _ = self.cmd_tx.send(UserCommand::PluginList);
                                        }
                                        SlashAction::PluginInstall(name) => {
                                            self.chat_view.push_system(&format!("Installing plugin '{}'...", name));
                                            let _ = self.cmd_tx.send(UserCommand::PluginInstall(name));
                                        }
                                        SlashAction::PluginUninstall(name) => {
                                            self.chat_view.push_system(&format!("Removing plugin '{}'...", name));
                                            let _ = self.cmd_tx.send(UserCommand::PluginUninstall(name));
                                        }
                                        SlashAction::PluginEnable(name) => {
                                            let _ = self.cmd_tx.send(UserCommand::PluginEnable(name));
                                        }
                                        SlashAction::PluginDisable(name) => {
                                            let _ = self.cmd_tx.send(UserCommand::PluginDisable(name));
                                        }
                                    }
                                }
                                SlashResult::Skill { name, args } => {
                                    // 技能命令：显示用户输入，发送给引擎作为 Skill 调用
                                    self.chat_view.push_user(&content);
                                    self.chat_view.start_assistant_message();
                                    self.start_waiting();
                                    let skill_cmd = if args.is_empty() {
                                        format!("/skill:{}", name)
                                    } else {
                                        format!("/skill:{} {}", name, args)
                                    };
                                    let _ = self.cmd_tx.send(UserCommand::Submit(skill_cmd));
                                }
                                SlashResult::NotSlashCommand => {
                                    // `! command` 前缀：直接在终端执行 shell 命令
                                    if content.starts_with("! ") || content.starts_with("!") && content.len() > 1 && content.as_bytes()[1] != b' ' {
                                        let cmd = if content.starts_with("! ") {
                                            &content[2..]
                                        } else {
                                            &content[1..]
                                        };
                                        self.chat_view.push_user(&content);
                                        self.chat_view.push_system(&format!("正在执行: {}", cmd));
                                        // 在后台执行命令，结果注入对话
                                        let cmd_owned = cmd.to_string();
                                        let ui_tx = self.ui_tx.clone();
                                        tokio::spawn(async move {
                                            let output = tokio::process::Command::new("bash")
                                                .arg("-c")
                                                .arg(&cmd_owned)
                                                .output()
                                                .await;
                                            match output {
                                                Ok(o) => {
                                                    let stdout = String::from_utf8_lossy(&o.stdout);
                                                    let stderr = String::from_utf8_lossy(&o.stderr);
                                                    let mut result = String::new();
                                                    if !stdout.is_empty() {
                                                        result.push_str(&stdout);
                                                    }
                                                    if !stderr.is_empty() {
                                                        if !result.is_empty() {
                                                            result.push('\n');
                                                        }
                                                        result.push_str(&stderr);
                                                    }
                                                    if result.is_empty() {
                                                        result = "(无输出)".to_string();
                                                    }
                                                    let exit_code = o.status.code().unwrap_or(-1);
                                                    let msg = format!(
                                                        "退出码: {}\n{}",
                                                        exit_code,
                                                        if result.len() > 5000 {
                                                            format!("{}...\n(输出截断，共 {} 字符)", crate::utils::truncate::safe_truncate(&result, 5000), result.len())
                                                        } else {
                                                            result
                                                        }
                                                    );
                                                    let _ = ui_tx.send(UiEvent::SystemMessage(msg));
                                                }
                                                Err(e) => {
                                                    let _ = ui_tx.send(UiEvent::SystemMessage(
                                                        format!("命令执行失败: {}", e)
                                                    ));
                                                }
                                            }
                                        });
                                    } else {
                                        // 普通消息，正常提交
                                        self.chat_view.push_user(&content);
                                        self.chat_view.start_assistant_message();
                                        self.start_waiting();
                                        // @ 文件引用注入：扫描 @path 引用，读取文件内容注入上下文
                                        let submit_content = expand_file_references(&content);
                                        let _ = self.cmd_tx.send(UserCommand::Submit(submit_content));
                                    }
                                }
                            }
                        }
                    }
                }

                // ? — Show shortcut overlay (when not typing)
                KeyCode::Char('?') if self.input_box.content.is_empty() && !self.waiting => {
                    self.app_state.shortcut_overlay_visible = true;
                    self.sync_app_state();
                    return;
                }

                // Shift+Tab — 循环权限模式 (复刻 SmartCode)
                KeyCode::BackTab => {
                    let _ = self.cmd_tx.send(UserCommand::CyclePermissionMode);
                }

                // Ctrl+O — 切换详细输出模式
                KeyCode::Char('o') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    self.chat_view.verbose_output = !self.chat_view.verbose_output;
                    let mode = if self.chat_view.verbose_output { "ON" } else { "OFF" };
                    self.chat_view.push_system(&format!("Verbose output: {}", mode));
                }

                // Ctrl+G — 外部编辑器编辑输入 (复刻 SmartCode)
                KeyCode::Char('g') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    self.needs_external_editor = true;
                }

                // Alt+O — 搜索（同 Ctrl+F）
                KeyCode::Char('o') if key.modifiers.contains(KeyModifiers::ALT) => {
                    self.chat_search.activate();
                }

                // Alt+T 切换主题
                KeyCode::Char('t') if key.modifiers.contains(KeyModifiers::ALT) => {
                    self.theme = self.theme.toggled();
                }

                // Alt+P — Cycle panel mode
                KeyCode::Char('p') if key.modifiers.contains(KeyModifiers::ALT) => {
                    self.cycle_panel_mode();
                }

                // Shift+↑↓ 滚动对话
                KeyCode::Up if key.modifiers.contains(KeyModifiers::SHIFT) => {
                    self.chat_view.scroll_up(3);
                }
                KeyCode::Down if key.modifiers.contains(KeyModifiers::SHIFT) => {
                    self.chat_view.scroll_down(3);
                }
                KeyCode::PageUp => {
                    let half = (self.last_chat_height / 2).max(1);
                    self.chat_view.scroll_up(half);
                }
                KeyCode::PageDown => {
                    let half = (self.last_chat_height / 2).max(1);
                    self.chat_view.scroll_down(half);
                }
                // Ctrl+Home = 跳到顶部
                KeyCode::Home if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    self.chat_view.scroll_offset = 0;
                    self.chat_view.auto_scroll = false;
                }
                // Ctrl+End = 跳到底部 + 恢复 sticky scroll
                KeyCode::End if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    self.chat_view.scroll_to_bottom_force();
                }

                // ↑↓ 无修饰符：浏览输入历史
                KeyCode::Up if !self.waiting => {
                    self.input_box.navigate_up();
                }
                KeyCode::Down if !self.waiting => {
                    self.input_box.navigate_down();
                }

                // 其他按键交给输入框
                _ => {
                    let content_before = self.input_box.content.clone();
                    let cursor_before = self.input_box.cursor_pos;
                    self.input_box.handle_key(key);
                    let content_after = &self.input_box.content;
                    let cursor_after = self.input_box.cursor_pos;
                    let content_changed = content_before != *content_after;
                    let term_width = crossterm::terminal::size().map(|(w, _)| w).unwrap_or(80);
                    tracing::info!(
                        "[IME_DEBUG] key={:?} kind={:?} mods={:?} | changed={} cursor={}→{} | len={} tail={:?} | wrapped={}",
                        key.code,
                        key.kind,
                        key.modifiers,
                        content_changed,
                        cursor_before,
                        cursor_after,
                        content_after.len(),
                        content_after.chars().rev().take(10).collect::<String>().chars().rev().collect::<String>(),
                        self.input_box.wrapped_line_count(term_width),
                    );
                }
            }
        }
    }

    /// 从选区屏幕坐标提取文本（使用 chat_view 的渲染缓存）
    fn extract_selected_text(&self) -> Option<String> {
        let (sr, sc, er, ec) = self.selection.sorted_range()?;
        let lines = &self.chat_view.rendered_text_lines;
        if lines.is_empty() {
            return None;
        }
        let mut result = String::new();
        for row in sr..=er {
            let idx = row as usize;
            if idx >= lines.len() { break; }
            let line = &lines[idx];
            let chars: Vec<char> = line.chars().collect();
            let start = if row == sr { sc as usize } else { 0 };
            let end = if row == er { (ec as usize).min(chars.len()) } else { chars.len() };
            let start = start.min(chars.len());
            let selected: String = chars[start..end].iter().collect();
            if !result.is_empty() {
                result.push('\n');
            }
            result.push_str(&selected);
        }
        if result.trim().is_empty() {
            None
        } else {
            Some(result)
        }
    }

    /// Execute an input command (extracted from handle_terminal_event Enter logic)
    fn execute_input(&mut self, content: String) {
        match handle_slash_command(&content) {
            SlashResult::Handled(msg) => {
                self.chat_view.push_user(&content);
                self.chat_view.push_system(&msg);
            }
            SlashResult::Action(action) => {
                match action {
                    SlashAction::Quit => {
                        self.should_quit = true;
                    }
                    SlashAction::Clear => {
                        self.chat_view.clear();
                        self.chat_view.push_system("── Chat cleared ──");
                    }
                    SlashAction::Compact => {
                        self.chat_view.push_user(&content);
                        let msg_count = self.chat_view.message_count();
                        self.chat_view.push_system(
                            &format!("⟳ Compacting conversation ({} messages)...", msg_count)
                        );
                        self.chat_view.start_assistant_message();
                        self.start_waiting();
                        let _ = self.cmd_tx.send(UserCommand::Submit("/compact".to_string()));
                    }
                    SlashAction::ToggleTheme => {
                        self.theme = self.theme.toggled();
                    }
                    SlashAction::SwitchModel(model) => {
                        self.chat_view.push_user(&content);
                        let _ = self.cmd_tx.send(UserCommand::SwitchModel(model));
                    }
                    SlashAction::ToggleFast => {
                        self.status_bar.fast_mode = !self.status_bar.fast_mode;
                        let mode = if self.status_bar.fast_mode { "ON" } else { "OFF" };
                        self.chat_view.push_system(&format!("Fast mode: {}", mode));
                    }
                    SlashAction::ShowCost => {
                        let sb = &self.status_bar;
                        let total = sb.input_tokens + sb.output_tokens;
                        let context_window = crate::commands::context::context_window_for_model(&sb.model);
                        let ctx_pct = if context_window > 0 && sb.input_tokens > 0 {
                            format!(" ({:.1}% of context)", sb.input_tokens as f64 / context_window as f64 * 100.0)
                        } else {
                            String::new()
                        };
                        let savings = if sb.cache_savings_usd > 0.001 {
                            format!("\n  Cache saved: ${:.4}", sb.cache_savings_usd)
                        } else {
                            String::new()
                        };
                        let cost_msg = format!(
                            "--- Session Cost ---\n\
                             Model: {}\n\
                             Input tokens: {}{}\n\
                             Output tokens: {}\n\
                             Cache read: {}\n\
                             Cache write: {}\n\
                             Total tokens: {}\n\
                             Estimated: ${:.6}{}",
                            sb.model, sb.input_tokens, ctx_pct,
                            sb.output_tokens,
                            sb.cache_read_tokens, sb.cache_write_tokens,
                            total, sb.cost_usd, savings,
                        );
                        self.chat_view.push_system(&cost_msg);
                    }
                    SlashAction::Doctor => {
                        self.chat_view.push_system(&crate::tui::slash_commands::doctor_text_public());
                    }
                    SlashAction::Export(format) => {
                        let export_result = self.export_conversation(&format);
                        self.chat_view.push_system(&export_result);
                    }
                    SlashAction::ToggleVim => {
                        self.input_box.toggle_vim();
                        let mode = if self.input_box.vim.enabled { "ON" } else { "OFF" };
                        self.chat_view.push_system(&format!("Vim mode: {}", mode));
                    }
                    SlashAction::Resume(session_id) => {
                        self.chat_view.push_system(&format!("Resuming session {}...", session_id));
                        let _ = self.cmd_tx.send(UserCommand::Resume(session_id));
                        self.start_waiting();
                    }
                    SlashAction::Init => {
                        self.chat_view.push_system("Initializing project...");
                        let _ = self.cmd_tx.send(UserCommand::Submit("/init".to_string()));
                        self.start_waiting();
                    }
                    SlashAction::Login => {
                        self.chat_view.push_system("Starting authentication...");
                        let _ = self.cmd_tx.send(UserCommand::Submit("/login".to_string()));
                        self.start_waiting();
                    }
                    SlashAction::Logout => {
                        self.chat_view.push_system("Logging out...");
                        let _ = self.cmd_tx.send(UserCommand::Submit("/logout".to_string()));
                    }
                    SlashAction::Status => {
                        let status = format!(
                            "Status:\n  Model: {}\n  Messages: {}\n  Cost: ${:.4}\n  CWD: {}",
                            self.status_bar.model,
                            self.chat_view.message_count(),
                            self.app_state.session_cost_usd,
                            std::env::current_dir().unwrap_or_default().display(),
                        );
                        self.chat_view.push_system(&status);
                    }
                    SlashAction::Rewind(n) => {
                        let _ = self.cmd_tx.send(UserCommand::Rewind(n));
                    }
                    SlashAction::Undo => {
                        let _ = self.cmd_tx.send(UserCommand::Undo);
                    }
                    SlashAction::SetPermissionMode(mode) => {
                        if mode == "plan" {
                            self.chat_view.push_system("Switching to Plan mode...");
                        }
                        let _ = self.cmd_tx.send(UserCommand::CyclePermissionMode);
                    }
                    SlashAction::PluginList => {
                        let _ = self.cmd_tx.send(UserCommand::PluginList);
                    }
                    SlashAction::PluginInstall(name) => {
                        self.chat_view.push_system(&format!("Installing plugin '{}'...", name));
                        let _ = self.cmd_tx.send(UserCommand::PluginInstall(name));
                    }
                    SlashAction::PluginUninstall(name) => {
                        self.chat_view.push_system(&format!("Removing plugin '{}'...", name));
                        let _ = self.cmd_tx.send(UserCommand::PluginUninstall(name));
                    }
                    SlashAction::PluginEnable(name) => {
                        let _ = self.cmd_tx.send(UserCommand::PluginEnable(name));
                    }
                    SlashAction::PluginDisable(name) => {
                        let _ = self.cmd_tx.send(UserCommand::PluginDisable(name));
                    }
                }
            }
            SlashResult::Skill { name, args } => {
                self.chat_view.push_user(&content);
                self.chat_view.start_assistant_message();
                self.start_waiting();
                let skill_cmd = if args.is_empty() {
                    format!("/skill:{}", name)
                } else {
                    format!("/skill:{} {}", name, args)
                };
                let _ = self.cmd_tx.send(UserCommand::Submit(skill_cmd));
            }
            SlashResult::NotSlashCommand => {
                if content.starts_with("! ") || (content.starts_with('!') && content.len() > 1) {
                    let cmd = if content.starts_with("! ") { &content[2..] } else { &content[1..] };
                    self.chat_view.push_user(&content);
                    self.chat_view.push_system(&format!("Executing: {}", cmd));
                    let cmd_owned = cmd.to_string();
                    let ui_tx = self.ui_tx.clone();
                    tokio::spawn(async move {
                        let output = tokio::process::Command::new("bash")
                            .arg("-c").arg(&cmd_owned).output().await;
                        match output {
                            Ok(o) => {
                                let stdout = String::from_utf8_lossy(&o.stdout);
                                let stderr = String::from_utf8_lossy(&o.stderr);
                                let mut result = String::new();
                                if !stdout.is_empty() { result.push_str(&stdout); }
                                if !stderr.is_empty() {
                                    if !result.is_empty() { result.push('\n'); }
                                    result.push_str(&stderr);
                                }
                                if result.is_empty() { result = "(no output)".to_string(); }
                                let exit_code = o.status.code().unwrap_or(-1);
                                let msg = format!(
                                    "Exit code: {}\n{}",
                                    exit_code,
                                    if result.len() > 5000 {
                                        format!("{}...\n(truncated, {} chars total)", crate::utils::truncate::safe_truncate(&result, 5000), result.len())
                                    } else {
                                        result
                                    }
                                );
                                let _ = ui_tx.send(UiEvent::SystemMessage(msg));
                            }
                            Err(e) => {
                                let _ = ui_tx.send(UiEvent::SystemMessage(format!("Command failed: {}", e)));
                            }
                        }
                    });
                } else {
                    self.chat_view.push_user(&content);
                    self.chat_view.start_assistant_message();
                    self.start_waiting();
                    let submit_content = expand_file_references(&content);
                    let _ = self.cmd_tx.send(UserCommand::Submit(submit_content));
                }
            }
        }
        self.sync_app_state();
    }

    /// 处理引擎发来的 UI 事件
    /// 处理 AskUserQuestion 模式下的按键
    ///
    /// 返回 true 表示所有问题都已回答完毕
    fn handle_user_input_key(&mut self, key: &crossterm::event::KeyEvent) -> bool {
        use crossterm::event::KeyCode;

        let pending = match self.pending_user_input.as_mut() {
            Some(p) => p,
            None => return false,
        };

        let qi = pending.current_question;
        let num_options = pending.questions[qi].options.len();

        match key.code {
            KeyCode::Up => {
                if pending.selected_option > 0 {
                    pending.selected_option -= 1;
                }
            }
            KeyCode::Down => {
                if pending.selected_option + 1 < num_options {
                    pending.selected_option += 1;
                }
            }
            KeyCode::Enter => {
                let q = &pending.questions[qi];
                let selected = pending.selected_option;
                let (label, _) = &q.options[selected];
                let question_text = q.text.clone();
                let answer = label.clone();

                // 显示用户选择
                self.chat_view.push_system(&format!("  → {}", answer));

                pending.answers.insert(question_text, answer);

                // 前进到下一个问题
                if qi + 1 < pending.questions.len() {
                    pending.current_question += 1;
                    pending.selected_option = 0;

                    // 显示下一个问题
                    let next_q = &pending.questions[qi + 1];
                    let mut display = format!("\n[{}] {}\n", next_q.header, next_q.text);
                    for (i, (label, desc)) in next_q.options.iter().enumerate() {
                        display.push_str(&format!("  {}. {} — {}\n", i + 1, label, desc));
                    }
                    display.push_str("\n使用 ↑↓ 选择，Enter 确认");
                    self.chat_view.push_system(&display);
                    return false;
                } else {
                    // 所有问题已回答
                    return true;
                }
            }
            KeyCode::Esc => {
                // 取消输入 — 发送空答案
                self.chat_view.push_system("  (已取消)");
                return true;
            }
            _ => {}
        }
        false
    }

    fn handle_ui_event(&mut self, event: UiEvent) {
        match event {
            UiEvent::TextDelta(text) => {
                self.chat_view.append_assistant_text(&text);
            }
            UiEvent::ToolStart { name } => {
                // 流阶段工具开始 — 仅在没有后续 ToolExecuting 时使用
                self.chat_view.push_tool_call(&name);
            }
            UiEvent::ToolEnd => {}
            UiEvent::ToolExecuting { tool_name, input } => {
                let summary = crate::tui::tool_display::format_tool_input(&tool_name, &input);
                self.chat_view.push_tool_executing(&tool_name, &summary, Some(input.clone()));
            }
            UiEvent::ToolCompleted { tool_name, result_content, is_error, duration_ms } => {
                let summary = crate::tui::tool_display::format_tool_result(&tool_name, &result_content, is_error);
                self.chat_view.push_tool_completed(&tool_name, &summary, is_error, Some(duration_ms), Some(result_content.clone()));
            }
            UiEvent::PermissionRequest { tool_name, input, reason } => {
                // 构建详细信息用于弹窗
                let cmd_summary = if tool_name == "Bash" {
                    input.get("command").and_then(|v| v.as_str()).map(|s| s.to_string())
                } else {
                    None
                };
                let file_path = input.get("file_path").and_then(|v| v.as_str()).map(|s| s.to_string());
                self.permission_dialog.show_detailed(
                    &tool_name,
                    &reason,
                    file_path,
                    cmd_summary,
                    None,
                    None,
                );
                // 如果 remembered 已记住选择（visible=false），立即发送响应
                // 否则弹窗会等用户按键后在 handle_terminal_event 中处理
                if !self.permission_dialog.visible {
                    if let Some(choice) = self.permission_dialog.take_choice() {
                        let response = match choice {
                            super::permission_dialog::PermissionChoice::Allow => PermissionResponse::Allow,
                            super::permission_dialog::PermissionChoice::AlwaysAllow
                            | super::permission_dialog::PermissionChoice::PermanentAllow => PermissionResponse::AlwaysAllow,
                            super::permission_dialog::PermissionChoice::Deny => PermissionResponse::Deny,
                        };
                        let _ = self.permission_tx.send(response);
                    }
                }
            }
            UiEvent::UserInputRequest { tool_use_id: _, questions } => {
                // 解析问题并构建 PendingUserInput 状态
                let mut pending_questions = Vec::new();
                if let Some(arr) = questions.as_array() {
                    for q in arr {
                        let text = q["question"].as_str().unwrap_or("?").to_string();
                        let header = q["header"].as_str().unwrap_or("").to_string();
                        let multi = q["multiSelect"].as_bool().unwrap_or(false);
                        let mut options = Vec::new();
                        if let Some(opts) = q["options"].as_array() {
                            for opt in opts {
                                let label = opt["label"].as_str().unwrap_or("").to_string();
                                let desc = opt["description"].as_str().unwrap_or("").to_string();
                                options.push((label, desc));
                            }
                        }
                        // 添加 "Other" 选项
                        options.push(("Other".to_string(), crate::i18n::t(crate::i18n::keys::TUI_CUSTOM_INPUT).to_string()));
                        pending_questions.push(PendingQuestion {
                            text,
                            header,
                            options,
                            multi_select: multi,
                            selected_indices: std::collections::HashSet::new(),
                        });
                    }
                }
                if !pending_questions.is_empty() {
                    self.pending_user_input = Some(PendingUserInput {
                        questions: pending_questions,
                        current_question: 0,
                        selected_option: 0,
                        answers: std::collections::HashMap::new(),
                    });
                    // 在聊天区显示问题
                    let q = &self.pending_user_input.as_ref().unwrap().questions[0];
                    let mut display = format!("[{}] {}\n", q.header, q.text);
                    for (i, (label, desc)) in q.options.iter().enumerate() {
                        display.push_str(&format!("  {}. {} — {}\n", i + 1, label, desc));
                    }
                    display.push_str("\n使用 ↑↓ 选择，Enter 确认");
                    self.chat_view.push_system(&display);
                }
            }
            UiEvent::TurnDone => {
                // 长时间任务完成时发送终端铃声通知
                let duration = if let Some(start) = self.turn_start_time.take() {
                    let elapsed = start.elapsed();
                    if elapsed.as_secs() >= 5 {
                        print!("\x07");
                        let _ = std::io::Write::flush(&mut std::io::stdout());
                    }
                    Some(elapsed)
                } else {
                    None
                };

                // 计算本轮 token 增量和费用
                let turn_input = self.status_bar.input_tokens.saturating_sub(self.prev_turn_input_tokens);
                let turn_output = self.status_bar.output_tokens.saturating_sub(self.prev_turn_output_tokens);
                let turn_cache = self.status_bar.cache_read_tokens.saturating_sub(self.prev_turn_cache_read_tokens);
                let turn_cost = self.status_bar.cost_usd - self.prev_turn_cost_usd;

                // 显示本轮 token 使用和费用（复刻 SmartCode 的每轮消耗显示）
                if turn_input > 0 || turn_output > 0 {
                    let duration_str = duration
                        .map(|d| {
                            if d.as_secs() >= 60 {
                                format!("{:.1}m", d.as_secs_f64() / 60.0)
                            } else {
                                format!("{:.1}s", d.as_secs_f64())
                            }
                        })
                        .unwrap_or_default();

                    let mut parts = Vec::new();
                    parts.push(format!("{}↓ {}↑",
                        StatusBar::format_tokens_pub(turn_input),
                        StatusBar::format_tokens_pub(turn_output),
                    ));
                    if turn_cache > 0 {
                        parts.push(format!("{}⚡", StatusBar::format_tokens_pub(turn_cache)));
                    }
                    if !duration_str.is_empty() {
                        parts.push(duration_str);
                    }

                    self.chat_view.push_system(&parts.join(" | "));
                }

                // 记录本轮费用到消息级 cost tracker
                self.prev_turn_cost_usd = self.status_bar.cost_usd;
                self.prev_turn_input_tokens = self.status_bar.input_tokens;
                self.prev_turn_output_tokens = self.status_bar.output_tokens;
                self.prev_turn_cache_read_tokens = self.status_bar.cache_read_tokens;
                self.waiting = false;
                if turn_cost > 0.0 {
                    self.chat_view.finish_assistant_message_with_cost(turn_cost);
                } else {
                    self.chat_view.finish_assistant_message();
                }
            }
            UiEvent::Error(msg) => {
                self.chat_view.push_error(&msg);
                self.waiting = false;
            }
            UiEvent::ModelSwitched(model) => {
                self.status_bar.model = model.clone();
                self.chat_view.push_system(&format!("{}: {}", crate::i18n::t(crate::i18n::keys::TUI_MODEL_SWITCHED), model));
            }
            UiEvent::SystemMessage(msg) => {
                self.chat_view.push_system(&msg);
            }
            UiEvent::UsageUpdate { input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens } => {
                self.status_bar.input_tokens = input_tokens;
                self.status_bar.output_tokens = output_tokens;
                self.status_bar.cache_read_tokens = cache_read_tokens;
                self.status_bar.cache_write_tokens = cache_creation_tokens;

                // 同步到应用状态，供 /usage、状态栏聚合统计使用
                let cost_usd = if let Some(info) = crate::llm::get_model_info(&self.status_bar.model) {
                    let cost = info.estimate_cost(input_tokens, output_tokens, cache_read_tokens);
                    let rates = crate::agent::budget::ModelCostRates::for_model(&self.status_bar.model);
                    self.status_bar.cache_savings_usd = rates.cache_savings_usd(cache_read_tokens);
                    cost
                } else {
                    self.status_bar.cache_savings_usd = cache_read_tokens as f64 * (3.0 - 0.3) / 1_000_000.0;
                    (input_tokens as f64 * 3.0 / 1_000_000.0)
                        + (output_tokens as f64 * 15.0 / 1_000_000.0)
                        + (cache_read_tokens as f64 * 0.3 / 1_000_000.0)
                };
                self.status_bar.cost_usd = cost_usd;

                self.app_state.session_cost_usd = cost_usd;
                self.app_state.last_update = std::time::Instant::now();
            }
            UiEvent::PermissionModeChanged(mode_name) => {
                self.chat_view.push_system(&format!("Permission mode: {}", mode_name));
                self.status_bar.permission_mode = mode_name;
            }
            UiEvent::UndoCompleted { restored_files } => {
                let actionable: Vec<_> = restored_files.iter()
                    .filter(|(_, action)| action != "Unchanged")
                    .collect();
                if actionable.is_empty() {
                    self.chat_view.push_system("No file changes to undo.");
                } else {
                    let mut msg = format!("Undo: {} file(s) restored:", actionable.len());
                    for (path, action) in &actionable {
                        msg.push_str(&format!("\n  {} — {}", path, action));
                    }
                    self.chat_view.push_system(&msg);
                }
            }
            UiEvent::ConversationRewound { restored_text, remaining_messages, restored_files } => {
                // 回退对话视图中的消息
                let mut msg = crate::i18n::t(crate::i18n::keys::TUI_CHAT_REWOUND)
                    .replace("{}", &remaining_messages.to_string());
                // 显示恢复的文件列表
                let actionable: Vec<_> = restored_files.iter()
                    .filter(|(_, action)| action != "Unchanged")
                    .collect();
                if !actionable.is_empty() {
                    msg.push_str(&format!("\n文件恢复 ({} 个):", actionable.len()));
                    for (path, action) in &actionable {
                        msg.push_str(&format!("\n  {} — {}", path, action));
                    }
                }
                self.chat_view.push_system(&msg);
                // 将恢复的文本填入输入框
                if let Some(text) = restored_text {
                    self.input_box.set_text(&text);
                }
                self.waiting = false;
            }
        }
    }

    /// 打开外部编辑器编辑输入框内容 (复刻 SmartCode Ctrl+G)
    fn open_external_editor<B: Backend + std::io::Write>(
        &mut self,
        terminal: &mut Terminal<B>,
    ) -> anyhow::Result<()> {
        let editor = std::env::var("VISUAL")
            .or_else(|_| std::env::var("EDITOR"))
            .unwrap_or_else(|_| "vi".to_string());

        let tmp = std::env::temp_dir().join(format!("smartcode_edit_{}.txt", std::process::id()));
        std::fs::write(&tmp, &self.input_box.content)?;

        // 暂停 TUI
        crossterm::terminal::disable_raw_mode()?;
        crossterm::execute!(
            std::io::stdout(),
            crossterm::terminal::LeaveAlternateScreen
        )?;

        let status = std::process::Command::new(&editor)
            .arg(&tmp)
            .status();

        // 恢复 TUI
        crossterm::execute!(
            std::io::stdout(),
            crossterm::terminal::EnterAlternateScreen
        )?;
        crossterm::terminal::enable_raw_mode()?;
        terminal.clear()?;

        match status {
            Ok(s) if s.success() => {
                let content = std::fs::read_to_string(&tmp).unwrap_or_default();
                let trimmed = content.trim_end().to_string();
                self.input_box.content = trimmed.clone();
                self.input_box.cursor_pos = trimmed.len();
            }
            Ok(_) => {
                self.chat_view.push_system("Editor exited with error, input unchanged.");
            }
            Err(e) => {
                self.chat_view.push_system(&format!("Failed to open editor '{}': {}", editor, e));
            }
        }
        let _ = std::fs::remove_file(&tmp);
        Ok(())
    }

    /// 导出对话到文件
    fn export_conversation(&self, format: &str) -> String {
        use super::chat::MessageKind;

        let messages = &self.chat_view.messages;
        if messages.is_empty() {
            return crate::i18n::t(crate::i18n::keys::TUI_CHAT_EMPTY).to_string();
        }

        let timestamp = chrono::Local::now().format("%Y%m%d_%H%M%S");
        let ext = match format {
            "json" => "json",
            "txt" => "txt",
            _ => "md",
        };
        let filename = format!("smartcode-export-{}.{}", timestamp, ext);

        let content = match format {
            "txt" => {
                messages.iter().map(|msg| {
                    let role = match msg.kind {
                        MessageKind::User => "User",
                        MessageKind::Assistant => "Assistant",
                        MessageKind::System => "System",
                        MessageKind::ToolCall => "Tool",
                        MessageKind::ToolResult => "Result",
                        MessageKind::Error => "Error",
                        MessageKind::AgentProgress => "Progress",
                    };
                    format!("[{}] {}", role, msg.content)
                }).collect::<Vec<_>>().join("\n\n---\n\n")
            }
            "json" => {
                let export: Vec<serde_json::Value> = messages.iter().map(|msg| {
                    let kind = format!("{:?}", msg.kind);
                    serde_json::json!({
                        "kind": kind,
                        "content": msg.content,
                        "tool_name": msg.tool_name,
                    })
                }).collect();
                serde_json::to_string_pretty(&export).unwrap_or_else(|_| "[]".to_string())
            }
            _ => {
                // Markdown format
                let mut md = String::from("# SmartCode Conversation Export\n\n");
                md.push_str(&format!("Date: {}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S")));
                md.push_str(&format!("Model: {}\n\n", self.status_bar.model));
                md.push_str("---\n\n");

                for msg in messages {
                    match msg.kind {
                        MessageKind::User => {
                            md.push_str(&format!("## User\n\n{}\n\n", msg.content));
                        }
                        MessageKind::Assistant => {
                            md.push_str(&format!("## Assistant\n\n{}\n\n", msg.content));
                        }
                        MessageKind::System => {
                            md.push_str(&format!("*System: {}*\n\n", msg.content));
                        }
                        MessageKind::ToolCall => {
                            let tool = msg.tool_name.as_deref().unwrap_or("unknown");
                            md.push_str(&format!("### Tool: {}\n\n```\n{}\n```\n\n", tool, msg.content));
                        }
                        MessageKind::ToolResult => {
                            md.push_str(&format!("<details>\n<summary>Tool Result</summary>\n\n```\n{}\n```\n\n</details>\n\n", msg.content));
                        }
                        MessageKind::Error => {
                            md.push_str(&format!("> **Error:** {}\n\n", msg.content));
                        }
                        MessageKind::AgentProgress => {
                            md.push_str(&format!("*{}*\n\n", msg.content));
                        }
                    }
                }
                md
            }
        };

        match std::fs::write(&filename, &content) {
            Ok(()) => crate::i18n::t(crate::i18n::keys::TUI_EXPORTED).replace("{}", &format!("{} ({} bytes)", filename, content.len())),
            Err(e) => crate::i18n::t(crate::i18n::keys::TUI_EXPORT_FAILED).replace("{}", &e.to_string()),
        }
    }

    /// 渲染完整界面
    fn render(&mut self, frame: &mut Frame) {
        let area = frame.area();

        // Sync state before rendering
        self.sync_app_state();

        // ── 浮动输入框布局（无 soft-wrap，高度只跟随显式 \n）──
        // 输入框不做自动折行，长文本水平滚动。
        // 多行仅通过 Shift+Enter 产生，高度变化完全可预测，不会被 IME 触发。
        let max_input = (area.height / 3).max(3).min(10);
        let input_height = self.input_box.wrapped_line_count(area.width).clamp(1, max_input);
        let float_height = 1 + input_height; // 分隔线(1) + 输入区

        // 固定两段布局：status_bar | chat（占满剩余）
        let base_layout = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(1), // 顶部状态栏
                Constraint::Min(1),   // 聊天区（占满）
            ])
            .split(area);

        let status_area = base_layout[0];
        let chat_area = base_layout[1];

        self.chat_view.set_bottom_inset(float_height);
        self.last_chat_height = chat_area.height.saturating_sub(float_height).max(1);

        // 浮动输入区坐标
        let input_area = Rect::new(
            area.x,
            area.y + area.height - input_height,
            area.width,
            input_height,
        );
        let sep_area = Rect::new(
            area.x,
            input_area.y.saturating_sub(1),
            area.width,
            1,
        );

        // ── 1. 渲染状态栏 ──
        render_enhanced_status_bar(
            frame, status_area, &self.app_state, &self.status_bar, self.waiting, &self.theme,
        );

        // ── 2. 渲染聊天区（固定大小，永不跳动）──
        match self.app_state.panel_mode {
            PanelMode::Single => {
                self.chat_view.render_with_selection(frame, chat_area, &self.theme, &self.selection);
            }
            PanelMode::Split => {
                let hsplit = Layout::default()
                    .direction(Direction::Horizontal)
                    .constraints([
                        Constraint::Percentage(70),
                        Constraint::Percentage(30),
                    ])
                    .split(chat_area);
                self.chat_view.render(frame, hsplit[0], &self.theme);
                let sidebar = Paragraph::new("(Sidebar)")
                    .block(
                        Block::default()
                            .borders(Borders::ALL)
                            .title(" Files ")
                            .border_style(self.theme.border),
                    );
                frame.render_widget(sidebar, hsplit[1]);
            }
            PanelMode::Triple => {
                let hsplit = Layout::default()
                    .direction(Direction::Horizontal)
                    .constraints([
                        Constraint::Percentage(50),
                        Constraint::Percentage(25),
                        Constraint::Percentage(25),
                    ])
                    .split(chat_area);
                self.chat_view.render(frame, hsplit[0], &self.theme);
                let sidebar = Paragraph::new("(Files)")
                    .block(
                        Block::default()
                            .borders(Borders::ALL)
                            .title(" Files ")
                            .border_style(self.theme.border),
                    );
                frame.render_widget(sidebar, hsplit[1]);
                let preview = Paragraph::new("(Preview)")
                    .block(
                        Block::default()
                            .borders(Borders::ALL)
                            .title(" Preview ")
                            .border_style(self.theme.border),
                    );
                frame.render_widget(preview, hsplit[2]);
            }
        }

        // ── 3. 浮动层：分隔线（覆盖聊天区底部）──
        frame.render_widget(Clear, sep_area);
        let sep_width = sep_area.width as usize;
        if !self.chat_view.auto_scroll && self.chat_view.streaming {
            let indicator = " ↓ New messages ";
            let dashes_left = sep_width.saturating_sub(indicator.len()) / 2;
            let dashes_right = sep_width.saturating_sub(indicator.len()).saturating_sub(dashes_left);
            let sep_line = Line::from(vec![
                Span::styled("─".repeat(dashes_left), self.theme.separator),
                Span::styled(indicator, Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)),
                Span::styled("─".repeat(dashes_right), self.theme.separator),
            ]);
            frame.render_widget(Paragraph::new(sep_line), sep_area);
        } else {
            let separator = Paragraph::new(Line::from(Span::styled(
                "─".repeat(sep_width),
                self.theme.separator,
            )));
            frame.render_widget(separator, sep_area);
        }

        // ── 4. 浮动层：输入框（覆盖聊天区底部）──
        frame.render_widget(Clear, input_area);
        self.input_box.render(frame, input_area, self.waiting, &self.theme);

        // @ 文件引用弹窗 overlay
        if self.input_box.file_popup.visible && !self.input_box.file_popup.candidates.is_empty() {
            let popup = &self.input_box.file_popup;
            let candidates = &popup.candidates;
            let selected = popup.selected;
            let scroll_offset = popup.scroll_offset;
            let query = &popup.query;
            let max_visible = crate::tui::input::FILE_POPUP_MAX_VISIBLE;

            let visible_count = candidates.len().min(max_visible);
            let popup_height = (visible_count as u16) + 2;
            let popup_width = 50u16.min(area.width.saturating_sub(4));

            let popup_y = input_area.y.saturating_sub(popup_height);
            let popup_x = input_area.x + 1;

            let popup_area = Rect::new(popup_x, popup_y, popup_width, popup_height);
            frame.render_widget(Clear, popup_area);

            let has_more_above = scroll_offset > 0;
            let has_more_below = scroll_offset + max_visible < candidates.len();
            let title = if query.is_empty() {
                " Files ".to_string()
            } else {
                format!(" Files: {} ", query)
            };

            // 主题适配的颜色
            let border_color = if self.theme.is_dark {
                Color::Rgb(80, 160, 230)
            } else {
                Color::Rgb(0, 90, 180)
            };
            let selected_style = if self.theme.is_dark {
                Style::default().fg(Color::Rgb(100, 200, 255)).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::Rgb(0, 80, 180)).add_modifier(Modifier::BOLD)
            };
            let normal_style = self.theme.assistant_message;
            let dir_style = self.theme.dim_text;
            let scroll_hint_style = self.theme.muted_text;

            let visible_end = (scroll_offset + max_visible).min(candidates.len());
            let mut items: Vec<Line> = candidates[scroll_offset..visible_end]
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    let global_idx = scroll_offset + i;
                    let prefix = if global_idx == selected { "▸ " } else { "  " };
                    let suffix = if c.is_dir { "/" } else { "" };
                    let text = format!("{}{}{}", prefix, c.display, suffix);
                    let style = if global_idx == selected {
                        selected_style
                    } else if c.is_dir {
                        dir_style
                    } else {
                        normal_style
                    };
                    Line::from(Span::styled(text, style))
                })
                .collect();

            // 滚动提示
            if has_more_above {
                if let Some(first) = items.first_mut() {
                    *first = Line::from(vec![
                        Span::styled("  ", scroll_hint_style),
                        Span::styled(format!("↑ {} more", scroll_offset), scroll_hint_style),
                    ]);
                }
            }
            if has_more_below {
                let remaining = candidates.len() - visible_end;
                if let Some(last) = items.last_mut() {
                    *last = Line::from(vec![
                        Span::styled("  ", scroll_hint_style),
                        Span::styled(format!("↓ {} more", remaining), scroll_hint_style),
                    ]);
                }
            }

            let popup_widget = Paragraph::new(items).block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(title)
                    .title_style(Style::default().fg(border_color).add_modifier(Modifier::BOLD))
                    .border_style(Style::default().fg(border_color))
                    .style(self.theme.background),
            );
            frame.render_widget(popup_widget, popup_area);
        }

        // Chat search bar overlay (rendered at top of chat area)
        if self.chat_search.is_active {
            let search_area = Rect::new(chat_area.x, chat_area.y, chat_area.width, 1);
            frame.render_widget(Clear, search_area);
            let match_info = if self.chat_search.total_matches() > 0 {
                format!(
                    " {}/{}",
                    self.chat_search.current_index + 1,
                    self.chat_search.total_matches()
                )
            } else if !self.chat_search.query.is_empty() {
                " 0/0".to_string()
            } else {
                String::new()
            };
            let search_line = Line::from(vec![
                Span::styled(
                    " search: ",
                    Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    self.chat_search.query.clone(),
                    Style::default().fg(Color::White),
                ),
                Span::styled(
                    match_info,
                    Style::default().fg(Color::DarkGray),
                ),
                Span::styled(
                    "  (Enter/Shift+Enter navigate, Esc close)",
                    Style::default().fg(Color::Rgb(80, 80, 80)),
                ),
            ]);
            frame.render_widget(Paragraph::new(search_line), search_area);
        }

        // 权限弹窗覆盖层
        if self.permission_dialog.visible {
            self.permission_dialog.render(frame, area);
        }

        // Command palette overlay
        if self.command_palette.visible {
            self.command_palette.render(frame, area);
        }

        // Keyboard shortcut overlay
        if self.app_state.shortcut_overlay_visible {
            ShortcutOverlay::render(frame, area);
        }
    }
}

/// 扫描消息中的 @path 文件引用，将引用文件的内容注入到消息中
fn expand_file_references(content: &str) -> String {
    use regex::Regex;

    // 匹配 @path 模式（路径中允许字母、数字、./_-/中文等）
    let re = match Regex::new(r"@([\w./\-\u{4e00}-\u{9fff}]+)") {
        Ok(r) => r,
        Err(_) => return content.to_string(),
    };

    let mut file_contents = Vec::new();
    for cap in re.captures_iter(content) {
        let path_str = &cap[1];
        // Try the path as-is, then relative to CWD
        let path = std::path::Path::new(path_str);
        let full_path = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir().unwrap_or_default().join(path)
        };

        if full_path.is_file() {
            match std::fs::read_to_string(&full_path) {
                Ok(file_text) => {
                    // Limit file content to avoid huge context
                    let truncated = if file_text.len() > 50_000 {
                        format!("{}...\n(truncated, {} bytes total)", &file_text[..50_000], file_text.len())
                    } else {
                        file_text
                    };
                    file_contents.push(format!(
                        "<file-content path=\"{}\">\n{}\n</file-content>",
                        path_str, truncated
                    ));
                }
                Err(_) => {}
            }
        }
    }

    if file_contents.is_empty() {
        content.to_string()
    } else {
        format!("{}\n\n{}", file_contents.join("\n\n"), content)
    }
}

/// 启动引擎后台任务
///
/// 接收用户命令 → 调用 AgentEngine → 将流事件发送给 TUI
pub async fn run_engine_task(
    mut engine: crate::agent::AgentEngine,
    mut cmd_rx: mpsc::UnboundedReceiver<UserCommand>,
    ui_tx: mpsc::UnboundedSender<UiEvent>,
    mut permission_rx: mpsc::UnboundedReceiver<PermissionResponse>,
    mut user_input_rx: mpsc::UnboundedReceiver<UserInputResponse>,
) {
    tracing::info!("引擎后台任务已启动，等待用户命令...");
    while let Some(cmd) = cmd_rx.recv().await {
        match cmd {
            UserCommand::Submit(text) => {
                tracing::info!("收到用户消息提交: {} 字符", text.len());
                let tx = ui_tx.clone();

                // Reset abort token first, then clone — ensures we get the SAME
                // token that submit_message_with_permission will use internally.
                engine.reset_abort();
                let abort_token = engine.abort_token();

                let submit_fut = engine
                    .submit_message_with_permission(text, |event| {
                        match event {
                            crate::llm::types::AgentEvent::Stream(stream_ev) => {
                                match stream_ev {
                                    crate::llm::types::StreamEvent::TextDelta { text } => {
                                        let _ = tx.send(UiEvent::TextDelta(text.clone()));
                                    }
                                    crate::llm::types::StreamEvent::ToolUseStart { name, .. } => {
                                        let _ = tx.send(UiEvent::ToolStart { name: name.clone() });
                                    }
                                    crate::llm::types::StreamEvent::BlockStop { .. } => {
                                        let _ = tx.send(UiEvent::ToolEnd);
                                    }
                                    crate::llm::types::StreamEvent::MessageStop { usage, .. } => {
                                        // 流式阶段先把本轮 usage 推到 UI。这里发送的是“本轮增量”，
                                        // TurnDone 时会再用 engine.total_usage() 发送累计值进行最终校准。
                                        let _ = tx.send(UiEvent::UsageUpdate {
                                            input_tokens: usage.input_tokens,
                                            output_tokens: usage.output_tokens,
                                            cache_read_tokens: usage.cache_read_input_tokens,
                                            cache_creation_tokens: usage.cache_creation_input_tokens,
                                        });
                                    }
                                    crate::llm::types::StreamEvent::Error { error } => {
                                        let _ = tx.send(UiEvent::Error(error.clone()));
                                    }
                                    _ => {}
                                }
                            }
                            crate::llm::types::AgentEvent::ToolExecuting { tool_name, input, .. } => {
                                let _ = tx.send(UiEvent::ToolExecuting {
                                    tool_name: tool_name.clone(),
                                    input: input.clone(),
                                });
                            }
                            crate::llm::types::AgentEvent::ToolCompleted { tool_name, result_content, is_error, duration_ms, .. } => {
                                let _ = tx.send(UiEvent::ToolCompleted {
                                    tool_name: tool_name.clone(),
                                    result_content: result_content.clone(),
                                    is_error: *is_error,
                                    duration_ms: *duration_ms,
                                });
                            }
                            crate::llm::types::AgentEvent::PermissionRequest { tool_name, input, reason, .. } => {
                                let _ = tx.send(UiEvent::PermissionRequest {
                                    tool_name: tool_name.clone(),
                                    input: input.clone(),
                                    reason: reason.clone(),
                                });
                            }
                            crate::llm::types::AgentEvent::UserInputRequest { tool_use_id, questions } => {
                                let _ = tx.send(UiEvent::UserInputRequest {
                                    tool_use_id: tool_use_id.clone(),
                                    questions: questions.clone(),
                                });
                            }
                        }
                    }, Some(&mut permission_rx), Some(&mut user_input_rx));

                // Concurrently run the submit and listen for Cancel commands
                let result = {
                    tokio::pin!(submit_fut);
                    loop {
                        tokio::select! {
                            res = &mut submit_fut => {
                                break res;
                            }
                            Some(inter_cmd) = cmd_rx.recv() => {
                                match inter_cmd {
                                    UserCommand::Cancel => {
                                        tracing::info!("收到取消命令，正在中断当前操作...");
                                        abort_token.cancel();
                                        // Continue waiting for submit to finish (it should exit quickly)
                                    }
                                    UserCommand::Quit => {
                                        abort_token.cancel();
                                        return; // Exit engine task immediately
                                    }
                                    _ => {
                                        // Ignore other commands during submit
                                        tracing::debug!("忽略 submit 期间的命令");
                                    }
                                }
                            }
                        }
                    }
                };

                match result {
                    Ok(_) => {
                        let usage = engine.total_usage();
                        let _ = ui_tx.send(UiEvent::UsageUpdate {
                            input_tokens: usage.input_tokens,
                            output_tokens: usage.output_tokens,
                            cache_read_tokens: usage.cache_read_input_tokens,
                            cache_creation_tokens: usage.cache_creation_input_tokens,
                        });
                        let _ = ui_tx.send(UiEvent::TurnDone);
                    }
                    Err(e) => {
                        let _ = ui_tx.send(UiEvent::Error(e.to_string()));
                    }
                }
            }
            UserCommand::Cancel => {
                // Cancel outside of submit — just cancel the token in case
                engine.cancel();
            }
            UserCommand::SwitchModel(model) => {
                engine.set_model(model.clone());
                let _ = ui_tx.send(UiEvent::ModelSwitched(model));
            }
            UserCommand::Resume(session_id) => {
                match engine.resume_session(&session_id).await {
                    Ok(count) => {
                        let _ = ui_tx.send(UiEvent::SystemMessage(
                            crate::i18n::t(crate::i18n::keys::TUI_RESUMED).replace("{}", &count.to_string())
                        ));
                    }
                    Err(e) => {
                        let _ = ui_tx.send(UiEvent::Error(
                            crate::i18n::t(crate::i18n::keys::TUI_RESUME_FAILED).replace("{}", &e.to_string())
                        ));
                    }
                }
            }
            UserCommand::CyclePermissionMode => {
                let new_mode = engine.cycle_permission_mode();
                let _ = ui_tx.send(UiEvent::PermissionModeChanged(new_mode));
            }
            UserCommand::Undo => {
                let restored_files = engine.undo_last_changes();
                let _ = ui_tx.send(UiEvent::UndoCompleted { restored_files });
            }
            UserCommand::Rewind(target_index) => {
                // target_index == 0 means "rewind to last user message"
                let actual_index = if target_index == 0 {
                    // 找到最后一条用户消息的索引
                    engine.user_message_indices().last().map(|(i, _)| *i).unwrap_or(0)
                } else {
                    target_index
                };
                let result = engine.rewind_to(actual_index);
                let _ = ui_tx.send(UiEvent::ConversationRewound {
                    restored_text: result.restored_text,
                    remaining_messages: result.remaining_messages,
                    restored_files: result.restored_files,
                });
            }
            UserCommand::PluginList => {
                let plugins = engine.plugin_list().await;
                if plugins.is_empty() {
                    let _ = ui_tx.send(UiEvent::SystemMessage(
                        "No plugins installed.\nUse /plugin install <name> to install.".to_string()
                    ));
                } else {
                    let mut msg = format!("Installed plugins ({}):\n", plugins.len());
                    for (name, version, active) in &plugins {
                        let status = if *active { "✓" } else { "✗" };
                        msg.push_str(&format!("  {} {} v{}\n", status, name, version));
                    }
                    let _ = ui_tx.send(UiEvent::SystemMessage(msg));
                }
            }
            UserCommand::PluginInstall(name) => {
                match engine.plugin_install(&name).await {
                    Ok(msg) => { let _ = ui_tx.send(UiEvent::SystemMessage(msg)); }
                    Err(msg) => { let _ = ui_tx.send(UiEvent::Error(msg)); }
                }
            }
            UserCommand::PluginUninstall(name) => {
                match engine.plugin_uninstall(&name).await {
                    Ok(msg) => { let _ = ui_tx.send(UiEvent::SystemMessage(msg)); }
                    Err(msg) => { let _ = ui_tx.send(UiEvent::Error(msg)); }
                }
            }
            UserCommand::PluginEnable(name) => {
                match engine.plugin_enable(&name).await {
                    Ok(msg) => { let _ = ui_tx.send(UiEvent::SystemMessage(msg)); }
                    Err(msg) => { let _ = ui_tx.send(UiEvent::Error(msg)); }
                }
            }
            UserCommand::PluginDisable(name) => {
                match engine.plugin_disable(&name).await {
                    Ok(msg) => { let _ = ui_tx.send(UiEvent::SystemMessage(msg)); }
                    Err(msg) => { let _ = ui_tx.send(UiEvent::Error(msg)); }
                }
            }
            UserCommand::Quit => {
                // 触发 SessionEnd hook
                if let Some(ref hooks) = engine.hooks() {
                    let _ = crate::hooks::executor::HookExecutor::trigger(
                        hooks,
                        crate::hooks::events::HookEvent::SessionEnd,
                        &serde_json::json!({ "session_id": engine.session_id() }),
                    ).await;
                }
                break;
            }
        }
    }
}

/// RAII 终端状态守卫 — Drop 时自动恢复终端
///
/// 确保无论 TUI 如何退出（正常、错误、panic），终端都能恢复到正常状态。
/// 避免残留 raw mode / alternate screen / mouse capture 导致鼠标逃逸码泄露。
struct TerminalGuard {
    mouse_enabled: bool,
}

impl TerminalGuard {
    fn new(mouse_enabled: bool) -> Self {
        Self { mouse_enabled }
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        // 忽略所有错误 — 尽力恢复，不因单个失败而跳过其他步骤
        let _ = crossterm::terminal::disable_raw_mode();
        if self.mouse_enabled {
            let _ = crossterm::execute!(
                std::io::stdout(),
                crossterm::terminal::LeaveAlternateScreen,
                crossterm::event::DisableMouseCapture,
                crossterm::event::DisableBracketedPaste
            );
        } else {
            let _ = crossterm::execute!(
                std::io::stdout(),
                crossterm::terminal::LeaveAlternateScreen,
                crossterm::event::DisableBracketedPaste
            );
        }
    }
}

/// 恢复终端状态（用于正常退出和 panic 恢复）
fn restore_terminal() -> anyhow::Result<()> {
    // 分别执行，不因单个失败而跳过其他
    let r1 = crossterm::terminal::disable_raw_mode();
    let r2 = crossterm::execute!(
        std::io::stdout(),
        crossterm::terminal::LeaveAlternateScreen,
        crossterm::event::DisableMouseCapture,
        crossterm::event::DisableBracketedPaste
    );
    r1?;
    r2?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_app_state_default() {
        let state = AppState::default();
        assert_eq!(state.mode, AppMode::Chat);
        assert!(!state.command_palette_visible);
        assert!(!state.shortcut_overlay_visible);
        assert_eq!(state.panel_mode, PanelMode::Single);
        assert_eq!(state.session_cost_usd, 0.0);
        assert_eq!(state.total_messages, 0);
    }

    #[test]
    fn test_command_palette_new() {
        let palette = CommandPalette::new();
        assert!(!palette.visible);
        assert!(!palette.entries.is_empty());
        assert_eq!(palette.filtered.len(), palette.entries.len());
        assert_eq!(palette.selected, 0);
    }

    #[test]
    fn test_command_palette_open_close() {
        let mut palette = CommandPalette::new();
        palette.open();
        assert!(palette.visible);
        assert!(palette.query.is_empty());
        palette.close();
        assert!(!palette.visible);
    }

    #[test]
    fn test_command_palette_filter() {
        let mut palette = CommandPalette::new();
        palette.open();
        // All entries visible initially
        let initial_count = palette.filtered.len();
        assert!(initial_count > 0);

        // Type to filter
        palette.type_char('q');
        palette.type_char('u');
        palette.type_char('i');
        palette.type_char('t');
        // Should filter to just "Quit"
        assert!(palette.filtered.len() < initial_count);
        assert!(palette.filtered.len() >= 1);

        let cmd = palette.selected_command().unwrap();
        assert_eq!(cmd, "/quit");

        // Backspace
        palette.backspace();
        assert_eq!(palette.query, "qui");
    }

    #[test]
    fn test_command_palette_navigation() {
        let mut palette = CommandPalette::new();
        palette.open();
        assert_eq!(palette.selected, 0);

        palette.select_next();
        assert_eq!(palette.selected, 1);

        palette.select_prev();
        assert_eq!(palette.selected, 0);

        // Wrap around on prev
        palette.select_prev();
        assert_eq!(palette.selected, palette.filtered.len() - 1);
    }

    #[test]
    fn test_command_palette_selected_command() {
        let mut palette = CommandPalette::new();
        palette.open();
        let cmd = palette.selected_command();
        assert!(cmd.is_some());
        assert!(cmd.unwrap().starts_with('/'));
    }

    #[test]
    fn test_panel_mode_cycle() {
        let mut state = AppState::default();
        assert_eq!(state.panel_mode, PanelMode::Single);

        // Simulate cycling
        state.panel_mode = match state.panel_mode {
            PanelMode::Single => PanelMode::Split,
            PanelMode::Split => PanelMode::Triple,
            PanelMode::Triple => PanelMode::Single,
        };
        assert_eq!(state.panel_mode, PanelMode::Split);

        state.panel_mode = match state.panel_mode {
            PanelMode::Single => PanelMode::Split,
            PanelMode::Split => PanelMode::Triple,
            PanelMode::Triple => PanelMode::Single,
        };
        assert_eq!(state.panel_mode, PanelMode::Triple);

        state.panel_mode = match state.panel_mode {
            PanelMode::Single => PanelMode::Split,
            PanelMode::Split => PanelMode::Triple,
            PanelMode::Triple => PanelMode::Single,
        };
        assert_eq!(state.panel_mode, PanelMode::Single);
    }

    #[test]
    fn test_app_mode_variants() {
        assert_eq!(AppMode::Chat, AppMode::Chat);
        assert_ne!(AppMode::Chat, AppMode::CommandPalette);
        assert_ne!(AppMode::CommandPalette, AppMode::ShortcutOverlay);
        assert_ne!(AppMode::ShortcutOverlay, AppMode::DiffReview);
    }

    #[test]
    fn test_palette_entry_structure() {
        let entry = PaletteEntry {
            name: "Test".into(),
            shortcut: Some("Ctrl+T".into()),
            command: "/test".into(),
            category: "Testing".into(),
        };
        assert_eq!(entry.name, "Test");
        assert_eq!(entry.shortcut, Some("Ctrl+T".into()));
        assert_eq!(entry.command, "/test");
        assert_eq!(entry.category, "Testing");
    }
}
