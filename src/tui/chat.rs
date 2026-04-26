use ratatui::prelude::*;
use ratatui::widgets::{Paragraph, Wrap};

use super::markdown::MarkdownRenderer;
use super::theme::Theme;

/// 消息类型
#[derive(Debug, Clone, PartialEq)]
pub enum MessageKind {
    /// 系统提示
    System,
    /// 用户消息
    User,
    /// 助手回复（Markdown 渲染）
    Assistant,
    /// 工具调用提示
    ToolCall,
    /// 工具结果
    ToolResult,
    /// 错误信息
    Error,
    /// Agent 进度/状态
    AgentProgress,
}

/// 聊天消息
#[derive(Debug, Clone)]
pub struct ChatMessage {
    pub kind: MessageKind,
    pub content: String,
    /// 工具名（仅 ToolCall/ToolResult）
    pub tool_name: Option<String>,
    /// 是否折叠（长工具结果默认折叠）
    pub collapsed: bool,
    /// 执行耗时（毫秒）
    pub duration_ms: Option<u64>,
    /// 消息创建时间戳
    pub timestamp: chrono::DateTime<chrono::Local>,
    /// 消息成本（美元）
    pub cost_usd: Option<f64>,
    /// 父消息索引（用于 agent 子消息线程化）
    pub parent_index: Option<usize>,
    /// 子消息索引列表（agent 子消息线程化）
    pub children: Vec<usize>,
    /// 线程深度（0 = 顶层消息）
    pub thread_depth: usize,
    /// 代码块语法高亮信息缓存标记
    pub highlight_cached: bool,
    /// 工具结果是否为错误
    pub is_error: Option<bool>,
    /// 工具原始输入 JSON（用于富渲染）
    pub raw_input: Option<serde_json::Value>,
    /// 工具完整输出文本（用于富渲染）
    pub raw_result: Option<String>,
}

impl ChatMessage {
    fn new(kind: MessageKind, content: String) -> Self {
        Self {
            kind,
            content,
            tool_name: None,
            collapsed: false,
            duration_ms: None,
            timestamp: chrono::Local::now(),
            cost_usd: None,
            parent_index: None,
            children: Vec::new(),
            thread_depth: 0,
            highlight_cached: false,
            is_error: None,
            raw_input: None,
            raw_result: None,
        }
    }

    /// Create a message with an explicit timestamp (useful for tests)
    #[allow(dead_code)]
    fn with_timestamp(kind: MessageKind, content: String, ts: chrono::DateTime<chrono::Local>) -> Self {
        let mut msg = Self::new(kind, content);
        msg.timestamp = ts;
        msg
    }
}

/// Streaming cursor animation state
#[derive(Debug, Clone)]
pub struct StreamingCursor {
    /// Current cursor character index
    frame: usize,
    /// Cursor animation characters
    chars: Vec<&'static str>,
    /// Whether the cursor is visible (for blink effect)
    visible: bool,
    /// Tick counter for blink timing
    blink_counter: usize,
}

impl StreamingCursor {
    fn new() -> Self {
        Self {
            frame: 0,
            chars: vec!["█", " "],
            visible: true,
            blink_counter: 0,
        }
    }

    fn tick(&mut self) {
        self.frame = (self.frame + 1) % self.chars.len();
        self.blink_counter += 1;
        // Blink every 8 ticks
        if self.blink_counter % 8 == 0 {
            self.visible = !self.visible;
        }
    }

    fn current_char(&self) -> &'static str {
        if self.visible {
            self.chars[self.frame]
        } else {
            " "
        }
    }
}

/// Collapsible section state for inline tool call rendering
#[derive(Debug, Clone)]
pub struct CollapsibleSection {
    /// Section header text
    pub header: String,
    /// Whether the section is expanded
    pub expanded: bool,
    /// Number of content lines when expanded
    pub line_count: usize,
}

impl CollapsibleSection {
    pub fn new(header: String, line_count: usize) -> Self {
        Self {
            header,
            expanded: false,
            line_count,
        }
    }

    pub fn toggle(&mut self) {
        self.expanded = !self.expanded;
    }

    /// Render the section header indicator
    pub fn indicator(&self) -> &'static str {
        if self.expanded { "▼" } else { "▶" }
    }
}

/// Cost tracking for message-level cost display
#[derive(Debug, Clone, Default)]
pub struct MessageCostTracker {
    /// Total cost in USD for the session
    pub total_cost_usd: f64,
    /// Cost per message index
    costs: Vec<(usize, f64)>,
}

impl MessageCostTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record cost for a message at the given index
    pub fn record_cost(&mut self, message_index: usize, cost_usd: f64) {
        self.costs.push((message_index, cost_usd));
        self.total_cost_usd += cost_usd;
    }

    /// Get cost for a specific message index
    pub fn get_cost(&self, message_index: usize) -> Option<f64> {
        self.costs.iter()
            .filter(|(idx, _)| *idx == message_index)
            .map(|(_, cost)| *cost)
            .reduce(|a, b| a + b)
    }

    /// Format cost as a display string
    pub fn format_cost(cost: f64) -> String {
        if cost < 0.001 {
            format!("${:.6}", cost)
        } else if cost < 0.01 {
            format!("${:.4}", cost)
        } else {
            format!("${:.3}", cost)
        }
    }
}

/// Format a timestamp for display in the chat
fn format_timestamp(ts: &chrono::DateTime<chrono::Local>) -> String {
    ts.format("%H:%M:%S").to_string()
}

/// Format a duration in milliseconds for display
fn format_duration_ms(ms: u64) -> String {
    if ms < 1000 {
        format!("{}ms", ms)
    } else if ms < 60_000 {
        format!("{:.1}s", ms as f64 / 1000.0)
    } else {
        let secs = ms / 1000;
        let mins = secs / 60;
        let remaining_secs = secs % 60;
        format!("{}m {}s", mins, remaining_secs)
    }
}

/// 聊天视图组件
///
/// 显示对话历史，支持流式追加文本、滚动、消息折叠。
/// 根据消息类型使用不同的渲染策略：
/// - 助手消息：完整 Markdown 渲染（含语法高亮）
/// - 工具调用：工具名 + 参数摘要，可折叠详情
/// - 工具结果：可折叠的输出
/// - 用户/系统/错误：简单文本
/// - Agent 子消息：线程化缩进显示
///
/// 额外功能：
/// - 流式文本渲染带光标动画
/// - 代码块语法高亮存根
/// - 每条消息的成本显示
/// - 每条消息的时间戳
pub struct ChatView {
    /// 所有消息
    pub messages: Vec<ChatMessage>,
    /// 滚动偏移
    pub scroll_offset: u16,
    /// 是否正在接收助手消息
    pub streaming: bool,
    /// Agent 任务 spinner 帧
    spinner_frame: usize,
    /// Streaming cursor animation state
    streaming_cursor: StreamingCursor,
    /// Collapsible sections for tool calls
    pub collapsible_sections: Vec<CollapsibleSection>,
    /// Message-level cost tracker
    pub cost_tracker: MessageCostTracker,
    /// Whether to show timestamps on messages
    pub show_timestamps: bool,
    /// Whether to show cost per message
    pub show_costs: bool,
    /// Whether to show thread indicators for agent sub-messages
    pub show_threads: bool,
    /// Cached total rendered line count (invalidated on message changes)
    cached_line_count: Option<u16>,
    /// Whether auto-scroll is active (paused when user scrolls up)
    pub auto_scroll: bool,
    /// Height reserved at the bottom by floating overlays (separator + input box)
    bottom_inset: u16,
    /// 渲染后的纯文本行缓存（用于鼠标选区文本提取）
    /// 索引对应屏幕行（滚动后可见区域），内容为 strip 掉样式的文本
    pub rendered_text_lines: Vec<String>,
    /// 是否显示详细工具输出（Ctrl+O 切换）
    pub verbose_output: bool,
    /// 上一次渲染时的 max_scroll 值（用于 scroll_up 归一化）
    last_max_scroll: Option<u16>,
}

/// Thinking spinner: smooth dot animation (SmartCode style)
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

impl ChatView {
    pub fn new() -> Self {
        Self {
            messages: Vec::new(),
            scroll_offset: 0,
            streaming: false,
            spinner_frame: 0,
            streaming_cursor: StreamingCursor::new(),
            collapsible_sections: Vec::new(),
            cost_tracker: MessageCostTracker::new(),
            show_timestamps: false,
            show_costs: false,
            show_threads: true,
            cached_line_count: None,
            auto_scroll: true,
            bottom_inset: 0,
            rendered_text_lines: Vec::new(),
            verbose_output: false,
            last_max_scroll: None,
        }
    }

    /// Invalidate the cached line count when messages change
    fn invalidate_cache(&mut self) {
        self.cached_line_count = None;
    }

    /// 清空所有消息
    pub fn clear(&mut self) {
        self.messages.clear();
        self.scroll_offset = 0;
        self.streaming = false;
        self.collapsible_sections.clear();
        self.cost_tracker = MessageCostTracker::new();
        self.invalidate_cache();
    }

    /// 添加系统消息
    pub fn push_system(&mut self, text: &str) {
        self.messages.push(ChatMessage::new(MessageKind::System, text.to_string()));
        self.invalidate_cache();
        self.scroll_to_bottom();
    }

    /// 添加用户消息
    pub fn push_user(&mut self, text: &str) {
        self.messages.push(ChatMessage::new(MessageKind::User, text.to_string()));
        self.invalidate_cache();
        self.scroll_to_bottom();
    }

    /// 开始一条新的助手消息
    pub fn start_assistant_message(&mut self) {
        self.messages.push(ChatMessage::new(MessageKind::Assistant, String::new()));
        self.streaming = true;
        self.invalidate_cache();
    }

    /// 追加文本到当前助手消息
    ///
    /// 如果最后一条消息不是 Assistant 类型（例如工具调用后的新一轮回复），
    /// 则自动创建一条新的 Assistant 消息。复刻 SmartCode 行为：
    /// 工具执行后模型的回复应显示为新的文本块。
    pub fn append_assistant_text(&mut self, text: &str) {
        let need_new = match self.messages.last() {
            Some(last) => !matches!(last.kind, MessageKind::Assistant),
            None => true,
        };
        if need_new {
            self.start_assistant_message();
        }
        if let Some(last) = self.messages.last_mut() {
            last.content.push_str(text);
            self.invalidate_cache();
            self.scroll_to_bottom();
        }
    }

    /// 结束助手消息
    pub fn finish_assistant_message(&mut self) {
        self.streaming = false;
        self.invalidate_cache();
    }

    /// 结束助手消息并record cost
    pub fn finish_assistant_message_with_cost(&mut self, cost_usd: f64) {
        self.streaming = false;
        let idx = self.messages.len().saturating_sub(1);
        if let Some(msg) = self.messages.last_mut() {
            if matches!(msg.kind, MessageKind::Assistant) {
                msg.cost_usd = Some(cost_usd);
            }
        }
        self.cost_tracker.record_cost(idx, cost_usd);
        self.invalidate_cache();
    }

    /// 添加工具调用提示（流阶段，参数还不完整）
    pub fn push_tool_call(&mut self, tool_name: &str) {
        let mut msg = ChatMessage::new(
            MessageKind::ToolCall,
            format!("{} {}", crate::i18n::t(crate::i18n::keys::TUI_CALLING), tool_name),
        );
        msg.tool_name = Some(tool_name.to_string());
        self.messages.push(msg);

        // Create a collapsible section for the tool call
        let section = CollapsibleSection::new(tool_name.to_string(), 0);
        self.collapsible_sections.push(section);

        self.invalidate_cache();
        self.scroll_to_bottom();
    }

    /// 添加工具执行中提示（含输入摘要）
    pub fn push_tool_executing(&mut self, tool_name: &str, input_summary: &str, raw_input: Option<serde_json::Value>) {
        let mut msg = ChatMessage::new(
            MessageKind::ToolCall,
            input_summary.to_string(),
        );
        msg.tool_name = Some(tool_name.to_string());
        msg.raw_input = raw_input;
        self.messages.push(msg);

        let section = CollapsibleSection::new(tool_name.to_string(), 0);
        self.collapsible_sections.push(section);

        self.invalidate_cache();
        self.scroll_to_bottom();
    }

    /// 添加工具执行完成结果
    pub fn push_tool_completed(&mut self, tool_name: &str, result_summary: &str, is_error: bool, duration_ms: Option<u64>, raw_result: Option<String>) {
        let mut msg = ChatMessage::new(
            MessageKind::ToolResult,
            result_summary.to_string(),
        );
        msg.tool_name = Some(tool_name.to_string());
        msg.duration_ms = duration_ms;
        msg.is_error = Some(is_error);
        msg.raw_result = raw_result;
        // 超过 10 行的结果默认折叠
        msg.collapsed = result_summary.lines().count() > 10;
        self.messages.push(msg);
        self.invalidate_cache();
        self.scroll_to_bottom();
    }

    /// 添加详细的工具调用（含参数摘要）with collapsible section
    pub fn push_tool_call_detailed(&mut self, tool_name: &str, params_summary: &str) {
        let mut msg = ChatMessage::new(
            MessageKind::ToolCall,
            format!("{}: {}", tool_name, params_summary),
        );
        msg.tool_name = Some(tool_name.to_string());
        self.messages.push(msg);

        let line_count = params_summary.lines().count();
        let section = CollapsibleSection::new(
            format!("{}: {}", tool_name, &params_summary[..params_summary.len().min(50)]),
            line_count,
        );
        self.collapsible_sections.push(section);

        self.invalidate_cache();
        self.scroll_to_bottom();
    }

    /// 添加工具结果
    pub fn push_tool_result(&mut self, tool_name: &str, output: &str, duration_ms: Option<u64>) {
        let mut msg = ChatMessage::new(MessageKind::ToolResult, output.to_string());
        msg.tool_name = Some(tool_name.to_string());
        msg.duration_ms = duration_ms;
        // 超过 10 行的结果默认折叠
        msg.collapsed = output.lines().count() > 10;
        self.messages.push(msg);
        self.invalidate_cache();
        self.scroll_to_bottom();
    }

    /// 添加错误消息
    pub fn push_error(&mut self, msg: &str) {
        self.messages.push(ChatMessage::new(MessageKind::Error, msg.to_string()));
        self.invalidate_cache();
        self.scroll_to_bottom();
    }

    /// 添加 Agent 进度消息
    pub fn push_agent_progress(&mut self, status: &str) {
        self.messages.push(ChatMessage::new(
            MessageKind::AgentProgress,
            status.to_string(),
        ));
        self.invalidate_cache();
        self.scroll_to_bottom();
    }

    /// Push an agent sub-message as a child of the specified parent
    pub fn push_agent_sub_message(&mut self, parent_idx: usize, kind: MessageKind, content: &str) {
        let child_idx = self.messages.len();
        let parent_depth = self.messages.get(parent_idx)
            .map(|m| m.thread_depth)
            .unwrap_or(0);

        let mut msg = ChatMessage::new(kind, content.to_string());
        msg.parent_index = Some(parent_idx);
        msg.thread_depth = parent_depth + 1;
        self.messages.push(msg);

        // Register child in parent
        if let Some(parent) = self.messages.get_mut(parent_idx) {
            parent.children.push(child_idx);
        }

        self.invalidate_cache();
        self.scroll_to_bottom();
    }

    /// 切换消息折叠状态（根据索引）
    pub fn toggle_collapse(&mut self, index: usize) {
        if let Some(msg) = self.messages.get_mut(index) {
            msg.collapsed = !msg.collapsed;
            self.invalidate_cache();
        }
    }

    /// Toggle a collapsible section by its index
    pub fn toggle_section(&mut self, section_index: usize) {
        if let Some(section) = self.collapsible_sections.get_mut(section_index) {
            section.toggle();
            self.invalidate_cache();
        }
    }

    /// Toggle collapse of the last tool result (for Ctrl+T shortcut)
    pub fn toggle_last_tool_result(&mut self) {
        // Find the last ToolResult message and toggle its collapsed state
        for i in (0..self.messages.len()).rev() {
            if matches!(self.messages[i].kind, MessageKind::ToolResult) {
                self.messages[i].collapsed = !self.messages[i].collapsed;
                self.invalidate_cache();
                return;
            }
        }
    }

    /// Extract the last fenced code block from assistant messages
    pub fn last_code_block(&self) -> Option<String> {
        for msg in self.messages.iter().rev() {
            if !matches!(msg.kind, MessageKind::Assistant) {
                continue;
            }
            // Simple regex-free extraction of last fenced code block
            let mut in_block = false;
            let mut block_lines: Vec<&str> = Vec::new();
            let mut last_block: Option<String> = None;
            for line in msg.content.lines() {
                if line.starts_with("```") {
                    if in_block {
                        last_block = Some(block_lines.join("\n"));
                        block_lines.clear();
                        in_block = false;
                    } else {
                        in_block = true;
                        block_lines.clear();
                    }
                } else if in_block {
                    block_lines.push(line);
                }
            }
            if let Some(block) = last_block {
                return Some(block);
            }
        }
        None
    }

    /// 向上滚动 — pauses auto-scroll
    pub fn scroll_up(&mut self, lines: u16) {
        // Normalize: if scroll_offset is u16::MAX (auto-scroll sentinel),
        // replace it with actual max_scroll so subtraction works correctly.
        if self.scroll_offset > 10000 {
            self.scroll_offset = self.last_max_scroll.unwrap_or(0);
        }
        self.scroll_offset = self.scroll_offset.saturating_sub(lines);
        self.auto_scroll = false;
    }

    /// 向下滚动
    pub fn scroll_down(&mut self, lines: u16) {
        // Normalize sentinel before adding
        if self.scroll_offset > 10000 {
            self.scroll_offset = self.last_max_scroll.unwrap_or(0);
        }
        self.scroll_offset = self.scroll_offset.saturating_add(lines);
        // Resume auto-scroll when reaching bottom
        if let Some(max) = self.last_max_scroll {
            if self.scroll_offset >= max {
                self.auto_scroll = true;
                self.scroll_offset = u16::MAX;
            }
        }
    }

    /// 滚动到底部（仅在 auto_scroll 开启时生效，用于新消息追加）
    pub fn scroll_to_bottom(&mut self) {
        if self.auto_scroll {
            self.scroll_offset = u16::MAX;
        }
    }

    /// 强制滚动到底部并恢复 auto-scroll（用于 Ctrl+L）
    pub fn scroll_to_bottom_force(&mut self) {
        self.auto_scroll = true;
        self.scroll_offset = u16::MAX;
    }

    /// 滚动到指定消息（粗略定位）
    pub fn scroll_to_message(&mut self, msg_idx: usize) {
        // Estimate: each message takes ~3 rendered lines (content + prefix + blank)
        let estimated_line = (msg_idx as u16).saturating_mul(3);
        self.scroll_offset = estimated_line;
    }

    /// 设置底部浮层保留高度（输入框/分隔线 overlay）。
    pub fn set_bottom_inset(&mut self, bottom_inset: u16) {
        self.bottom_inset = bottom_inset;
    }

    /// 推进 spinner 动画帧
    pub fn tick_spinner(&mut self) {
        self.spinner_frame = (self.spinner_frame + 1) % SPINNER_FRAMES.len();
        self.streaming_cursor.tick();
    }

    /// Get the message count
    pub fn message_count(&self) -> usize {
        self.messages.len()
    }

    /// Get the top-level messages (no parent)
    pub fn top_level_messages(&self) -> Vec<usize> {
        self.messages.iter()
            .enumerate()
            .filter(|(_, m)| m.parent_index.is_none())
            .map(|(i, _)| i)
            .collect()
    }

    /// Render thread indentation prefix for a message
    fn render_thread_prefix(&self, depth: usize) -> String {
        if !self.show_threads || depth == 0 {
            return String::new();
        }
        let mut prefix = String::new();
        for i in 0..depth {
            if i == depth - 1 {
                prefix.push_str("├─ ");
            } else {
                prefix.push_str("│  ");
            }
        }
        prefix
    }

    /// Render the metadata line (timestamp + cost) for a message
    fn render_metadata_spans<'a>(&self, msg: &ChatMessage, msg_index: usize, theme: &Theme) -> Vec<Span<'a>> {
        let mut spans = Vec::new();

        if self.show_timestamps {
            spans.push(Span::styled(
                format!("[{}] ", format_timestamp(&msg.timestamp)),
                theme.muted_text,
            ));
        }

        if self.show_costs {
            if let Some(cost) = msg.cost_usd.or_else(|| self.cost_tracker.get_cost(msg_index)) {
                spans.push(Span::styled(
                    format!("{} ", MessageCostTracker::format_cost(cost)),
                    Style::default().fg(Color::Yellow),
                ));
            }
        }

        if let Some(ms) = msg.duration_ms {
            spans.push(Span::styled(
                format!("({}) ", format_duration_ms(ms)),
                theme.muted_text,
            ));
        }

        spans
    }

    /// Render tool call header — SmartCode style (⏺ Update path)
    ///
    /// `is_pending`: true = 该工具还在执行中（显示 spinner），false = 已完成（显示静态图标）
    fn render_tool_call_inline<'a>(
        &self,
        msg: &ChatMessage,
        is_pending: bool,
        theme: &Theme,
    ) -> Vec<Line<'a>> {
        let tool_name = msg.tool_name.as_deref().unwrap_or("?");
        super::tool_render::render_tool_call_header(
            tool_name,
            msg.raw_input.as_ref(),
            is_pending,
            self.spinner_frame,
            theme,
        )
    }

    /// 渲染聊天视图
    pub fn render(&mut self, frame: &mut Frame, area: Rect, theme: &Theme) {
        let mut lines: Vec<Line> = Vec::new();
        let mut tool_section_idx: usize = 0;

        for (msg_idx, msg) in self.messages.iter().enumerate() {
            // Thread indentation
            let thread_prefix = self.render_thread_prefix(msg.thread_depth);
            let indent = if msg.thread_depth > 0 {
                thread_prefix.clone()
            } else {
                String::new()
            };

            // Metadata line (timestamp, cost, duration)
            let meta_spans = self.render_metadata_spans(msg, msg_idx, theme);
            if !meta_spans.is_empty() {
                let mut meta_line_spans = Vec::new();
                if !indent.is_empty() {
                    meta_line_spans.push(Span::styled(
                        indent.clone(),
                        theme.muted_text,
                    ));
                }
                meta_line_spans.extend(meta_spans);
                lines.push(Line::from(meta_line_spans));
            }

            match msg.kind {
                MessageKind::Assistant => {
                    // Assistant prefix label
                    lines.push(Line::from(Span::styled(
                        format!("{}◆ Assistant", indent),
                        Style::default().fg(Color::Rgb(160, 160, 160)).add_modifier(Modifier::BOLD),
                    )));

                    // Thinking indicator: show animated spinner when streaming and content is empty
                    if self.streaming && msg.content.is_empty() && msg_idx == self.messages.len() - 1 {
                        let frame = self.spinner_frame;
                        let spinner = SPINNER_FRAMES[frame % SPINNER_FRAMES.len()];
                        let (r, g, b) = SPINNER_COLORS[frame % SPINNER_COLORS.len()];

                        // 动态文本：Thinking 后面的点数随帧变化
                        let dots = match (frame / 3) % 4 {
                            0 => "",
                            1 => ".",
                            2 => "..",
                            _ => "...",
                        };

                        lines.push(Line::from(vec![
                            Span::styled(
                                format!("{}  {} ", indent, spinner),
                                Style::default().fg(Color::Rgb(r, g, b)),
                            ),
                            Span::styled(
                                format!("Thinking{}", dots),
                                Style::default().fg(Color::Rgb(r, g, b)),
                            ),
                        ]));
                    } else {
                        let md_lines = MarkdownRenderer::render(&msg.content, theme);
                        if !indent.is_empty() {
                            for md_line in md_lines {
                                let mut new_spans = vec![Span::styled(
                                    indent.clone(),
                                    theme.muted_text,
                                )];
                                new_spans.extend(md_line.spans.into_iter().map(|s| {
                                    Span::styled(s.content.into_owned(), s.style)
                                }));
                                lines.push(Line::from(new_spans));
                            }
                        } else {
                            lines.extend(md_lines);
                        }
                    }
                }
                MessageKind::ToolCall => {
                    // 判断该工具是否仍在执行：检查后续消息中是否有对应的 ToolResult
                    let is_pending = !self.messages[msg_idx + 1..].iter().any(|m| {
                        matches!(m.kind, MessageKind::ToolResult)
                            && m.tool_name == msg.tool_name
                    });
                    let tool_lines = self.render_tool_call_inline(
                        msg,
                        is_pending && self.streaming,
                        theme,
                    );
                    if !indent.is_empty() {
                        for tl in tool_lines {
                            let mut new_spans = vec![Span::styled(
                                indent.clone(),
                                theme.muted_text,
                            )];
                            new_spans.extend(tl.spans.into_iter().map(|s| {
                                Span::styled(s.content.into_owned(), s.style)
                            }));
                            lines.push(Line::from(new_spans));
                        }
                    } else {
                        lines.extend(tool_lines);
                    }
                    tool_section_idx += 1;
                }
                MessageKind::ToolResult => {
                    let tool_name = msg.tool_name.as_deref().unwrap_or("result");
                    let result_lines = super::tool_render::render_tool_result(
                        tool_name,
                        &msg.content,
                        msg.raw_result.as_deref(),
                        msg.is_error.unwrap_or(false),
                        msg.duration_ms,
                        msg.collapsed,
                        theme,
                        area.width,
                    );

                    if !indent.is_empty() {
                        for rl in result_lines {
                            let mut new_spans = vec![Span::styled(
                                indent.clone(),
                                theme.muted_text,
                            )];
                            new_spans.extend(rl.spans.into_iter().map(|s| {
                                Span::styled(s.content.into_owned(), s.style)
                            }));
                            lines.push(Line::from(new_spans));
                        }
                    } else {
                        lines.extend(result_lines);
                    }
                }
                MessageKind::Error => {
                    lines.push(Line::from(vec![
                        Span::styled(format!("{}  ✗ ", indent), Style::default().fg(Color::Red)),
                        Span::styled(msg.content.clone(), theme.error),
                    ]));
                }
                MessageKind::AgentProgress => {
                    let frame = self.spinner_frame;
                    let spinner = SPINNER_FRAMES[frame % SPINNER_FRAMES.len()];
                    let (r, g, b) = SPINNER_COLORS[frame % SPINNER_COLORS.len()];
                    lines.push(Line::from(vec![
                        Span::styled(
                            format!("{}  {} ", indent, spinner),
                            Style::default().fg(Color::Rgb(r, g, b)),
                        ),
                        Span::styled(
                            msg.content.clone(),
                            Style::default().fg(Color::Magenta),
                        ),
                    ]));
                }
                _ => {
                    match msg.kind {
                        MessageKind::User => {
                            for line_str in msg.content.split('\n') {
                                lines.push(Line::from(vec![
                                    Span::styled(
                                        format!("{}❯ ", indent),
                                        Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD),
                                    ),
                                    Span::styled(line_str.to_string(), theme.user_message),
                                ]));
                            }
                        }
                        MessageKind::System => {
                            if msg.content.starts_with("[WELCOME]") {
                                let banner = render_welcome_banner(
                                    &msg.content,
                                    area.width,
                                    theme,
                                );
                                lines.extend(banner);
                            } else {
                                for line_str in msg.content.split('\n') {
                                    lines.push(Line::from(Span::styled(
                                        format!("{}{}", indent, line_str),
                                        theme.dim_text,
                                    )));
                                }
                            }
                        }
                        _ => {
                            let text = format!("{}{}", indent, msg.content);
                            for line_str in text.split('\n') {
                                lines.push(Line::from(Span::styled(line_str.to_string(), theme.tool_output)));
                            }
                        }
                    }
                }
            }
            // 消息间空行
            lines.push(Line::from(""));
        }

        // 流式打字光标 with animation
        // 仅在有实际内容时显示（Thinking 阶段已有自己的动画，不需要额外光标）
        if self.streaming {
            let has_content = self.messages.last()
                .map(|m| !m.content.is_empty())
                .unwrap_or(false);
            if has_content {
                if let Some(last_line) = lines.last_mut() {
                    let mut spans = last_line.spans.clone();
                    let cursor_char = self.streaming_cursor.current_char();
                    spans.push(Span::styled(
                        cursor_char.to_string(),
                        Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD),
                    ));
                    *last_line = Line::from(spans);
                }
            }
        }

        // 计算 wrap 后的实际渲染行数（Paragraph 启用了 wrap，逻辑行可能被折成多行）
        let width = area.width as usize;
        let total_lines: u16 = if width == 0 {
            lines.len() as u16
        } else {
            lines.iter().map(|line| {
                let line_width: usize = line.spans.iter()
                    .map(|s| s.content.chars().map(|c| if c > '\u{FF}' { 2 } else { 1 }).sum::<usize>())
                    .sum();
                if line_width == 0 { 1u16 } else { ((line_width as u16).saturating_sub(1)) / (width as u16) + 1 }
            }).sum()
        };
        let visible_height = area.height.saturating_sub(self.bottom_inset.min(area.height.saturating_sub(1)));
        let max_scroll = total_lines.saturating_sub(visible_height);
        self.last_max_scroll = Some(max_scroll);
        let scroll = self.scroll_offset.min(max_scroll);

        // 缓存纯文本行（用于鼠标选区文本提取）
        // 索引 0 对应 area.y 行，即可见区域第一行
        let scroll_usize = scroll as usize;
        self.rendered_text_lines.clear();
        for i in scroll_usize..(scroll_usize + visible_height as usize).min(lines.len()) {
            let plain: String = lines[i].spans.iter().map(|s| s.content.as_ref()).collect();
            self.rendered_text_lines.push(plain);
        }

        // 先填充整个聊天区域的背景色（确保不依赖终端默认背景）
        frame.render_widget(
            ratatui::widgets::Block::default().style(theme.background),
            area,
        );

        let paragraph = Paragraph::new(lines)
            .style(theme.background)
            .wrap(Wrap { trim: false })
            .scroll((scroll, 0));

        frame.render_widget(paragraph, area);
    }

    /// 渲染聊天视图 + 选区高亮
    pub fn render_with_selection(
        &mut self,
        frame: &mut Frame,
        area: Rect,
        theme: &Theme,
        selection: &super::selection::TextSelection,
    ) {
        self.render(frame, area, theme);

        // 渲染选区高亮
        if let Some((sr, sc, er, ec)) = selection.sorted_range() {
            for row in sr..=er {
                if row < area.y || row >= area.y + area.height {
                    continue;
                }
                let start_col = if row == sr { sc.max(area.x) } else { area.x };
                let end_col = if row == er {
                    ec.min(area.x + area.width)
                } else {
                    area.x + area.width
                };
                if end_col <= start_col {
                    continue;
                }
                let highlight = Rect::new(start_col, row, end_col - start_col, 1);
                frame.render_widget(
                    ratatui::widgets::Block::default()
                        .style(theme.selection),
                    highlight,
                );
            }
        }
    }
}

/// 渲染欢迎横幅 — SmartCode 简介 + 环境信息
fn render_welcome_banner<'a>(content: &str, width: u16, theme: &Theme) -> Vec<Line<'a>> {
    // 解析 [WELCOME] 后的 key=value 数据
    let data = content.strip_prefix("[WELCOME]").unwrap_or("");
    let mut model = "";
    let mut cwd = "";
    let mut branch = "";
    let mut has_smartcode_md = false;
    for part in data.split('\x01') {
        if let Some(v) = part.strip_prefix("model=") { model = v; }
        if let Some(v) = part.strip_prefix("cwd=") { cwd = v; }
        if let Some(v) = part.strip_prefix("branch=") { branch = v; }
        if part == "smartcode_md=1" { has_smartcode_md = true; }
    }

    let w = width as usize;
    let dim = theme.dim_text;
    let border_style = theme.border;
    let accent = Style::default().fg(Color::Cyan);
    let bold_white = Style::default().fg(Color::White).add_modifier(Modifier::BOLD);

    // 构建横幅内容行
    let mut content_lines: Vec<Vec<Span>> = Vec::new();

    use crate::i18n;

    // 标题
    content_lines.push(vec![
        Span::styled("SmartCode", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
        Span::styled(i18n::t(i18n::keys::BANNER_SUBTITLE).to_string(), dim),
    ]);
    content_lines.push(vec![Span::styled("", dim)]);

    // 简介
    content_lines.push(vec![
        Span::styled(i18n::t(i18n::keys::BANNER_DESC1).to_string(), Style::default().fg(Color::White)),
    ]);
    content_lines.push(vec![
        Span::styled(i18n::t(i18n::keys::BANNER_DESC2).to_string(), dim),
    ]);
    content_lines.push(vec![Span::styled("", dim)]);

    // 环境信息
    if !model.is_empty() {
        content_lines.push(vec![
            Span::styled(i18n::t(i18n::keys::BANNER_MODEL).to_string(), dim),
            Span::styled(model.to_string(), bold_white),
        ]);
    }
    if !cwd.is_empty() {
        let short_cwd = if cwd.len() > 50 {
            let parts: Vec<&str> = cwd.split('/').filter(|s| !s.is_empty()).collect();
            if parts.len() > 3 {
                format!("~/{}", parts[parts.len()-2..].join("/"))
            } else {
                cwd.to_string()
            }
        } else {
            cwd.to_string()
        };
        content_lines.push(vec![
            Span::styled(i18n::t(i18n::keys::BANNER_DIR).to_string(), dim),
            Span::styled(short_cwd, theme.muted_text),
        ]);
    }
    if !branch.is_empty() {
        content_lines.push(vec![
            Span::styled(i18n::t(i18n::keys::BANNER_BRANCH).to_string(), dim),
            Span::styled(format!("⎇ {}", branch), Style::default().fg(Color::Cyan)),
        ]);
    }
    if has_smartcode_md {
        content_lines.push(vec![
            Span::styled(i18n::t(i18n::keys::BANNER_CONFIG).to_string(), dim),
            Span::styled("SMARTCODE.md ", theme.muted_text),
            Span::styled("✓", Style::default().fg(Color::Green)),
        ]);
    }

    content_lines.push(vec![Span::styled("", dim)]);
    content_lines.push(vec![
        Span::styled(i18n::t(i18n::keys::BANNER_PRESS).to_string(), dim),
        Span::styled("?", bold_white),
        Span::styled(i18n::t(i18n::keys::BANNER_SHORTCUT_HINT).to_string(), dim),
        Span::styled("/help", accent),
        Span::styled(i18n::t(i18n::keys::BANNER_CMD_HINT).to_string(), dim),
    ]);

    // 渲染带边框的盒子
    let box_width = w.min(72);
    let top_border = "─".repeat(box_width.saturating_sub(2));
    let bot_border = "─".repeat(box_width.saturating_sub(2));

    let mut result: Vec<Line> = Vec::new();

    result.push(Line::from(Span::styled(
        format!("╭{}╮", top_border),
        border_style,
    )));

    // 计算显示宽度（CJK / 全角字符占 2 格，其余 1 格）
    let char_width = |c: char| -> usize {
        match c {
            '\u{1100}'..='\u{115F}' |  // Hangul Jamo
            '\u{2E80}'..='\u{303E}' |  // CJK Radicals, Kangxi, Symbols
            '\u{3041}'..='\u{33BF}' |  // Hiragana, Katakana, Bopomofo, CJK Compat
            '\u{3400}'..='\u{4DBF}' |  // CJK Extension A
            '\u{4E00}'..='\u{9FFF}' |  // CJK Unified Ideographs
            '\u{A000}'..='\u{A4CF}' |  // Yi
            '\u{AC00}'..='\u{D7AF}' |  // Hangul Syllables
            '\u{F900}'..='\u{FAFF}' |  // CJK Compat Ideographs
            '\u{FE30}'..='\u{FE4F}' |  // CJK Compat Forms
            '\u{FF01}'..='\u{FF60}' |  // Fullwidth Forms
            '\u{FFE0}'..='\u{FFE6}' |  // Fullwidth Signs
            '\u{20000}'..='\u{2FA1F}' => 2, // CJK Extensions B-F
            _ => 1,
        }
    };
    let display_width = |s: &str| -> usize {
        s.chars().map(|c| char_width(c)).sum()
    };

    for line_spans in &content_lines {
        let mut spans: Vec<Span> = Vec::new();
        spans.push(Span::styled("│ ", border_style));
        spans.extend(line_spans.iter().cloned());

        let text_width: usize = line_spans.iter().map(|s| display_width(&s.content)).sum();
        let pad = box_width.saturating_sub(text_width + 4);
        if pad > 0 {
            spans.push(Span::styled(" ".repeat(pad), dim));
        }
        spans.push(Span::styled(" │", border_style));
        result.push(Line::from(spans));
    }

    result.push(Line::from(Span::styled(
        format!("╰{}╯", bot_border),
        border_style,
    )));

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_chat_view_new() {
        let view = ChatView::new();
        assert!(view.messages.is_empty());
        assert!(!view.streaming);
        assert_eq!(view.scroll_offset, 0);
        // Timestamps off, costs off by default
        assert!(!view.show_timestamps);
        assert!(!view.show_costs);
    }

    #[test]
    fn test_push_messages() {
        let mut view = ChatView::new();
        view.push_system("sys");
        view.push_user("usr");
        view.push_error("err");
        view.push_agent_progress("prog");
        assert_eq!(view.messages.len(), 4);
        assert_eq!(view.messages[0].kind, MessageKind::System);
        assert_eq!(view.messages[1].kind, MessageKind::User);
        assert_eq!(view.messages[2].kind, MessageKind::Error);
        assert_eq!(view.messages[3].kind, MessageKind::AgentProgress);
    }

    #[test]
    fn test_streaming_lifecycle() {
        let mut view = ChatView::new();
        view.start_assistant_message();
        assert!(view.streaming);
        view.append_assistant_text("hello ");
        view.append_assistant_text("world");
        assert_eq!(view.messages.last().unwrap().content, "hello world");
        view.finish_assistant_message();
        assert!(!view.streaming);
    }

    #[test]
    fn test_finish_with_cost() {
        let mut view = ChatView::new();
        view.start_assistant_message();
        view.append_assistant_text("response");
        view.finish_assistant_message_with_cost(0.005);
        assert_eq!(view.messages.last().unwrap().cost_usd, Some(0.005));
        assert!((view.cost_tracker.total_cost_usd - 0.005).abs() < f64::EPSILON);
    }

    #[test]
    fn test_tool_call_collapsible() {
        let mut view = ChatView::new();
        view.push_tool_call("ReadFile");
        assert_eq!(view.collapsible_sections.len(), 1);
        assert!(!view.collapsible_sections[0].expanded);
        view.toggle_section(0);
        assert!(view.collapsible_sections[0].expanded);
        view.toggle_section(0);
        assert!(!view.collapsible_sections[0].expanded);
    }

    #[test]
    fn test_tool_result_collapse_toggle() {
        let mut view = ChatView::new();
        let long_output = (0..20).map(|i| format!("line {}", i)).collect::<Vec<_>>().join("\n");
        view.push_tool_result("exec", &long_output, Some(150));
        assert!(view.messages[0].collapsed); // >10 lines
        view.toggle_collapse(0);
        assert!(!view.messages[0].collapsed);
    }

    #[test]
    fn test_agent_sub_message_threading() {
        let mut view = ChatView::new();
        view.start_assistant_message();
        view.append_assistant_text("parent");
        view.finish_assistant_message();
        let parent_idx = 0;

        view.push_agent_sub_message(parent_idx, MessageKind::ToolCall, "sub tool");
        assert_eq!(view.messages[1].thread_depth, 1);
        assert_eq!(view.messages[1].parent_index, Some(0));
        assert_eq!(view.messages[0].children, vec![1]);

        view.push_agent_sub_message(1, MessageKind::ToolResult, "result");
        assert_eq!(view.messages[2].thread_depth, 2);
        assert_eq!(view.messages[2].parent_index, Some(1));
    }

    #[test]
    fn test_top_level_messages() {
        let mut view = ChatView::new();
        view.push_user("msg1");
        view.start_assistant_message();
        view.finish_assistant_message();
        view.push_agent_sub_message(1, MessageKind::ToolCall, "sub");
        let top = view.top_level_messages();
        assert_eq!(top.len(), 2); // msg1 and assistant, not the sub
    }

    #[test]
    fn test_clear_resets_everything() {
        let mut view = ChatView::new();
        view.push_user("msg");
        view.push_tool_call("tool");
        view.cost_tracker.record_cost(0, 0.01);
        view.clear();
        assert!(view.messages.is_empty());
        assert!(view.collapsible_sections.is_empty());
        assert!((view.cost_tracker.total_cost_usd).abs() < f64::EPSILON);
    }

    #[test]
    fn test_scroll_operations() {
        let mut view = ChatView::new();
        // Simulate a rendered state with known max_scroll
        view.last_max_scroll = Some(100);
        view.scroll_to_bottom();
        assert_eq!(view.scroll_offset, u16::MAX);
        // scroll_up normalizes u16::MAX → last_max_scroll (100), then subtracts
        view.scroll_up(10);
        assert_eq!(view.scroll_offset, 90);
        view.scroll_down(5);
        assert_eq!(view.scroll_offset, 95);
    }

    #[test]
    fn test_message_timestamps() {
        let mut view = ChatView::new();
        view.push_user("hello");
        let msg = &view.messages[0];
        let ts_str = format_timestamp(&msg.timestamp);
        assert_eq!(ts_str.len(), 8); // HH:MM:SS
    }

    #[test]
    fn test_streaming_cursor_tick() {
        let mut cursor = StreamingCursor::new();
        let c1 = cursor.current_char();
        cursor.tick();
        // After tick, frame advances
        assert_eq!(cursor.frame, 1);
        let c2 = cursor.current_char();
        // Characters should cycle between "█" and " "
        assert!(c1 == "█" || c1 == " ");
        assert!(c2 == "█" || c2 == " ");
    }

    #[test]
    fn test_collapsible_section() {
        let mut section = CollapsibleSection::new("test".into(), 5);
        assert!(!section.expanded);
        assert_eq!(section.indicator(), "▶");
        section.toggle();
        assert!(section.expanded);
        assert_eq!(section.indicator(), "▼");
    }

    #[test]
    fn test_cost_tracker() {
        let mut tracker = MessageCostTracker::new();
        tracker.record_cost(0, 0.001);
        tracker.record_cost(1, 0.002);
        tracker.record_cost(0, 0.0005); // second cost for same message
        assert_eq!(tracker.get_cost(0), Some(0.0015));
        assert_eq!(tracker.get_cost(1), Some(0.002));
        assert_eq!(tracker.get_cost(99), None);
        assert!((tracker.total_cost_usd - 0.0035).abs() < 1e-10);
    }

    #[test]
    fn test_format_cost() {
        assert_eq!(MessageCostTracker::format_cost(0.000001), "$0.000001");
        assert_eq!(MessageCostTracker::format_cost(0.005), "$0.0050");
        assert_eq!(MessageCostTracker::format_cost(0.15), "$0.150");
    }

    #[test]
    fn test_format_duration_ms() {
        assert_eq!(format_duration_ms(50), "50ms");
        assert_eq!(format_duration_ms(1500), "1.5s");
        assert_eq!(format_duration_ms(90000), "1m 30s");
    }

    #[test]
    fn test_format_timestamp() {
        use chrono::TimeZone;
        let ts = chrono::Local.with_ymd_and_hms(2025, 1, 1, 14, 30, 45).unwrap();
        assert_eq!(format_timestamp(&ts), "14:30:45");
    }

    #[test]
    fn test_thread_prefix_rendering() {
        let view = ChatView::new();
        assert_eq!(view.render_thread_prefix(0), "");
        assert_eq!(view.render_thread_prefix(1), "├─ ");
        assert_eq!(view.render_thread_prefix(2), "│  ├─ ");
    }

    #[test]
    fn test_message_count() {
        let mut view = ChatView::new();
        assert_eq!(view.message_count(), 0);
        view.push_user("a");
        view.push_system("b");
        assert_eq!(view.message_count(), 2);
    }

    #[test]
    fn test_tool_call_detailed() {
        let mut view = ChatView::new();
        view.push_tool_call_detailed("WriteFile", "path=/tmp/test.rs content=fn main() {}");
        assert_eq!(view.messages.len(), 1);
        assert_eq!(view.collapsible_sections.len(), 1);
        assert!(view.messages[0].content.contains("WriteFile"));
    }

    #[test]
    fn test_spinner_tick() {
        let mut view = ChatView::new();
        let initial = view.spinner_frame;
        view.tick_spinner();
        assert_eq!(view.spinner_frame, (initial + 1) % SPINNER_FRAMES.len());
    }
}
