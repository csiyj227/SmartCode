//! Advanced Vim mode keybindings
//!
//! Provides Normal/Insert/Visual/VisualLine/Replace mode switching with Vim-style operations.
//! Features: text objects, count prefix, dot repeat, yank register, visual line mode,
//! gg/G motions, and comprehensive motion coverage.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// Vim mode state
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VimMode {
    /// Normal mode -- navigation and operators
    Normal,
    /// Insert mode -- direct text input
    Insert,
    /// Replace mode -- overwrite a single character (after `r`)
    Replace,
    /// Visual (character) mode -- select characters
    Visual,
    /// Visual line mode -- select whole lines
    VisualLine,
}

impl Default for VimMode {
    fn default() -> Self {
        VimMode::Insert // friendly default for new users
    }
}

/// Mode indicator string for the status bar
pub fn mode_indicator(mode: VimMode) -> &'static str {
    match mode {
        VimMode::Normal => "-- NORMAL --",
        VimMode::Insert => "-- INSERT --",
        VimMode::Replace => "-- REPLACE --",
        VimMode::Visual => "-- VISUAL --",
        VimMode::VisualLine => "-- VISUAL LINE --",
    }
}

/// Vim handler -- manages mode state, pending operators, count prefix,
/// yank register, dot-repeat buffer, and pending character finds.
pub struct VimHandler {
    /// Current mode
    pub mode: VimMode,
    /// Whether vim mode is enabled at all
    pub enabled: bool,
    /// Pending operator (d / y / c awaiting a motion)
    pending_operator: Option<Operator>,
    /// Numeric count prefix (e.g. 3w)
    count: Option<usize>,
    /// Last f/F/t/T character and direction
    last_find_char: Option<(FindDirection, char)>,
    /// Default yank register contents
    register: String,
    /// Visual mode anchor (selection start)
    pub visual_anchor: Option<usize>,
    /// Awaiting a character after f/F/t/T
    pending_find: Option<FindDirection>,
    /// Awaiting a text-object key after `i` / `a` inside an operator (e.g. `diw`)
    pending_text_object_prefix: Option<TextObjectKind>,
    /// Last executed command for dot-repeat
    last_command: Option<RecordedCommand>,
    /// Whether we are currently awaiting a second key for gg
    pending_g: bool,
}

/// Operator
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Operator {
    Delete,  // d
    Yank,    // y
    Change,  // c
}

/// Find direction for f/F/t/T
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FindDirection {
    Forward,      // f
    Backward,     // F
    TillForward,  // t
    TillBackward, // T
}

/// Text object inner/around discriminator
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TextObjectKind {
    Inner, // i
    Around, // a
}

/// A recorded command for dot-repeat
#[derive(Debug, Clone, PartialEq, Eq)]
struct RecordedCommand {
    action: VimAction,
    count: usize,
}

/// Actions returned to the caller (InputBox) for execution
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VimAction {
    /// No-op
    None,
    /// Enter insert mode at cursor
    EnterInsert,
    /// Enter insert mode after cursor
    EnterInsertAfter,
    /// Enter insert mode at end of line
    EnterInsertEnd,
    /// Enter insert mode at first non-blank of line
    EnterInsertStart,
    /// Enter insert mode with new line below
    EnterInsertNewlineBelow,
    /// Enter insert mode with new line above
    EnterInsertNewlineAbove,
    /// Return to normal mode
    EnterNormal,
    /// Move cursor left n positions
    MoveLeft(usize),
    /// Move cursor right n positions
    MoveRight(usize),
    /// Move to line start (column 0)
    MoveLineStart,
    /// Move to first non-blank character
    MoveFirstNonBlank,
    /// Move to line end
    MoveLineEnd,
    /// Move forward by n words (w)
    MoveWordForward(usize),
    /// Move backward by n words (b)
    MoveWordBackward(usize),
    /// Move to end of n-th word (e)
    MoveWordEnd(usize),
    /// Move forward by n WORDs (W)
    MoveWordForwardBig(usize),
    /// Move backward by n WORDs (B)
    MoveWordBackwardBig(usize),
    /// Move to end of n-th WORD (E)
    MoveWordEndBig(usize),
    /// Move to start of buffer (gg)
    MoveToStart,
    /// Move to end of buffer (G)
    MoveToEnd,
    /// Delete character at cursor
    DeleteCharAtCursor(usize),
    /// Delete character before cursor
    DeleteCharBeforeCursor(usize),
    /// Delete entire line
    DeleteLine,
    /// Delete to end of line
    DeleteToEnd,
    /// Delete a word forward
    DeleteWord,
    /// Yank (copy) entire line
    YankLine,
    /// Paste after cursor
    Paste,
    /// Paste before cursor
    PasteBefore,
    /// Replace character at cursor
    ReplaceChar(char),
    /// Undo
    Undo,
    /// Passthrough to underlying input handler (Insert mode keys)
    Passthrough(KeyEvent),
    /// Submit (Enter in Normal mode)
    Submit,
    /// Enter character-visual mode
    EnterVisual,
    /// Enter line-visual mode
    EnterVisualLine,
    /// Visual: extend selection left
    VisualSelectLeft(usize),
    /// Visual: extend selection right
    VisualSelectRight(usize),
    /// Visual: extend selection by word forward
    VisualSelectWordForward,
    /// Visual: extend selection by word backward
    VisualSelectWordBackward,
    /// Visual: extend selection to line end
    VisualSelectToEnd,
    /// Visual: extend selection to line start
    VisualSelectToStart,
    /// Delete selected text
    DeleteSelection,
    /// Yank selected text
    YankSelection,
    /// Change selected text (delete and enter Insert)
    ChangeSelection,
    /// f -- find char forward
    FindChar(char),
    /// F -- find char backward
    FindCharBackward(char),
    /// t -- till char forward
    TillChar(char),
    /// T -- till char backward
    TillCharBackward(char),
    /// Repeat last find (;)
    RepeatFind,
    /// Reverse repeat last find (,)
    RepeatFindReverse,
    // --- Text object operations ---
    /// Delete inner word (diw)
    DeleteInnerWord,
    /// Delete inner quoted string (di")
    DeleteInnerQuote(char),
    /// Delete inner parens / braces (di( / di{ )
    DeleteInnerBlock(char),
    /// Yank inner word (yiw)
    YankInnerWord,
    /// Yank inner quoted (yi")
    YankInnerQuote(char),
    /// Yank inner block (yi( / yi{ )
    YankInnerBlock(char),
    /// Change inner word (ciw)
    ChangeInnerWord,
    /// Change inner quote (ci")
    ChangeInnerQuote(char),
    /// Change inner block (ci( / ci{ )
    ChangeInnerBlock(char),
    /// Delete around word (daw)
    DeleteAroundWord,
    /// Change around word (caw)
    ChangeAroundWord,
    /// Yank around word (yaw)
    YankAroundWord,
    /// Repeat the last recorded command (.)
    RepeatLastCommand,
    /// Visual: select to buffer start
    VisualSelectToBufferStart,
    /// Visual: select to buffer end
    VisualSelectToBufferEnd,
}

impl VimHandler {
    pub fn new() -> Self {
        Self {
            mode: VimMode::Insert,
            enabled: false,
            pending_operator: None,
            count: None,
            last_find_char: None,
            register: String::new(),
            visual_anchor: None,
            pending_find: None,
            pending_text_object_prefix: None,
            last_command: None,
            pending_g: false,
        }
    }

    /// Enable or disable Vim mode
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if enabled {
            self.mode = VimMode::Normal;
        } else {
            self.mode = VimMode::Insert;
        }
    }

    /// Short mode name for the status bar
    pub fn mode_name(&self) -> &'static str {
        match self.mode {
            VimMode::Normal => "NORMAL",
            VimMode::Insert => "INSERT",
            VimMode::Replace => "REPLACE",
            VimMode::Visual => "VISUAL",
            VimMode::VisualLine => "V-LINE",
        }
    }

    /// Full mode indicator string with dashes
    pub fn mode_indicator(&self) -> &'static str {
        mode_indicator(self.mode)
    }

    /// Read yank register contents
    pub fn register(&self) -> &str {
        &self.register
    }

    /// Set yank register contents
    pub fn set_register(&mut self, text: String) {
        self.register = text;
    }

    /// Get the effective count (defaults to 1)
    pub fn effective_count(&self) -> usize {
        self.count.unwrap_or(1)
    }

    /// Get the last recorded command (for external inspection/testing)
    pub fn last_command(&self) -> Option<&VimAction> {
        self.last_command.as_ref().map(|rc| &rc.action)
    }

    /// Process a key event and return the action the caller should execute
    pub fn handle_key(&mut self, key: &KeyEvent) -> VimAction {
        if !self.enabled {
            return VimAction::Passthrough(*key);
        }

        // If awaiting a character for f/F/t/T
        if let Some(find_dir) = self.pending_find.take() {
            if let KeyCode::Char(c) = key.code {
                self.last_find_char = Some((find_dir, c));
                let action = match find_dir {
                    FindDirection::Forward => VimAction::FindChar(c),
                    FindDirection::Backward => VimAction::FindCharBackward(c),
                    FindDirection::TillForward => VimAction::TillChar(c),
                    FindDirection::TillBackward => VimAction::TillCharBackward(c),
                };
                return action;
            } else {
                return VimAction::None;
            }
        }

        // If awaiting a text-object specifier (e.g. after `di`, `ci`, `yi`, `da`, etc.)
        if let Some(tok) = self.pending_text_object_prefix.take() {
            let op = self.pending_operator.take();
            self.reset_state();
            return self.resolve_text_object(op, tok, key);
        }

        // If awaiting the second `g` in `gg`
        if self.pending_g {
            self.pending_g = false;
            if key.code == KeyCode::Char('g') {
                self.reset_state();
                if self.mode == VimMode::Visual || self.mode == VimMode::VisualLine {
                    return VimAction::VisualSelectToBufferStart;
                }
                return VimAction::MoveToStart;
            } else {
                self.reset_state();
                return VimAction::None;
            }
        }

        match self.mode {
            VimMode::Normal => self.handle_normal(key),
            VimMode::Insert => self.handle_insert(key),
            VimMode::Replace => self.handle_replace(key),
            VimMode::Visual | VimMode::VisualLine => self.handle_visual(key),
        }
    }

    // ── Normal mode ──────────────────────────────────────────────

    fn handle_normal(&mut self, key: &KeyEvent) -> VimAction {
        let count = self.count.unwrap_or(1);

        // Ctrl combos
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            return match key.code {
                KeyCode::Char('c') => VimAction::None,
                _ => VimAction::None,
            };
        }

        match key.code {
            // ── mode switches ──
            KeyCode::Char('i') if self.pending_operator.is_none() => {
                self.reset_state();
                self.mode = VimMode::Insert;
                VimAction::EnterInsert
            }
            KeyCode::Char('a') if self.pending_operator.is_none() => {
                self.reset_state();
                self.mode = VimMode::Insert;
                VimAction::EnterInsertAfter
            }
            KeyCode::Char('A') if self.pending_operator.is_none() => {
                self.reset_state();
                self.mode = VimMode::Insert;
                VimAction::EnterInsertEnd
            }
            KeyCode::Char('I') if self.pending_operator.is_none() => {
                self.reset_state();
                self.mode = VimMode::Insert;
                VimAction::EnterInsertStart
            }
            KeyCode::Char('o') if self.pending_operator.is_none() => {
                self.reset_state();
                self.mode = VimMode::Insert;
                VimAction::EnterInsertNewlineBelow
            }
            KeyCode::Char('O') if self.pending_operator.is_none() => {
                self.reset_state();
                self.mode = VimMode::Insert;
                VimAction::EnterInsertNewlineAbove
            }

            // ── count prefix ──
            KeyCode::Char(c @ '1'..='9') if self.count.is_none() && self.pending_operator.is_none() => {
                self.count = Some((c as u8 - b'0') as usize);
                VimAction::None
            }
            KeyCode::Char(c @ '0'..='9') if self.count.is_some() => {
                let cur = self.count.unwrap_or(0);
                self.count = Some(cur * 10 + (c as u8 - b'0') as usize);
                VimAction::None
            }

            // ── basic motions ──
            KeyCode::Char('h') | KeyCode::Left => {
                self.reset_state();
                VimAction::MoveLeft(count)
            }
            KeyCode::Char('l') | KeyCode::Right => {
                self.reset_state();
                VimAction::MoveRight(count)
            }
            KeyCode::Char('0') if self.count.is_none() => {
                self.reset_state();
                VimAction::MoveLineStart
            }
            KeyCode::Char('^') => {
                self.reset_state();
                VimAction::MoveFirstNonBlank
            }
            KeyCode::Char('$') => {
                self.reset_state();
                VimAction::MoveLineEnd
            }
            KeyCode::Home => {
                self.reset_state();
                VimAction::MoveLineStart
            }
            KeyCode::End => {
                self.reset_state();
                VimAction::MoveLineEnd
            }

            // ── word motions ──
            KeyCode::Char('w') if self.pending_operator.is_none() => {
                self.reset_state();
                VimAction::MoveWordForward(count)
            }
            KeyCode::Char('b') if self.pending_operator.is_none() => {
                self.reset_state();
                VimAction::MoveWordBackward(count)
            }
            KeyCode::Char('e') if self.pending_operator.is_none() => {
                self.reset_state();
                VimAction::MoveWordEnd(count)
            }
            KeyCode::Char('W') if self.pending_operator.is_none() => {
                self.reset_state();
                VimAction::MoveWordForwardBig(count)
            }
            KeyCode::Char('B') if self.pending_operator.is_none() => {
                self.reset_state();
                VimAction::MoveWordBackwardBig(count)
            }
            KeyCode::Char('E') if self.pending_operator.is_none() => {
                self.reset_state();
                VimAction::MoveWordEndBig(count)
            }

            // ── gg / G ──
            KeyCode::Char('g') if self.pending_operator.is_none() => {
                self.pending_g = true;
                VimAction::None
            }
            KeyCode::Char('G') if self.pending_operator.is_none() => {
                self.reset_state();
                VimAction::MoveToEnd
            }

            // ── operators ──
            KeyCode::Char('d') => {
                if self.pending_operator == Some(Operator::Delete) {
                    self.record_command(VimAction::DeleteLine, count);
                    self.reset_state();
                    VimAction::DeleteLine
                } else {
                    self.pending_operator = Some(Operator::Delete);
                    VimAction::None
                }
            }
            KeyCode::Char('y') => {
                if self.pending_operator == Some(Operator::Yank) {
                    self.record_command(VimAction::YankLine, count);
                    self.reset_state();
                    VimAction::YankLine
                } else {
                    self.pending_operator = Some(Operator::Yank);
                    VimAction::None
                }
            }
            KeyCode::Char('c') if self.pending_operator.is_none() => {
                self.pending_operator = Some(Operator::Change);
                VimAction::None
            }
            KeyCode::Char('c') if self.pending_operator == Some(Operator::Change) => {
                self.record_command(VimAction::DeleteLine, count);
                self.reset_state();
                self.mode = VimMode::Insert;
                VimAction::DeleteLine
            }

            // operator + w (dw / cw / yw)
            KeyCode::Char('w') if self.pending_operator.is_some() => {
                let op = self.pending_operator.take();
                self.reset_state();
                match op {
                    Some(Operator::Delete) => {
                        self.record_command(VimAction::DeleteWord, count);
                        VimAction::DeleteWord
                    }
                    Some(Operator::Change) => {
                        self.mode = VimMode::Insert;
                        self.record_command(VimAction::DeleteWord, count);
                        VimAction::DeleteWord
                    }
                    Some(Operator::Yank) => VimAction::YankLine,
                    None => VimAction::None,
                }
            }

            // operator + i/a => text object prefix
            KeyCode::Char('i') if self.pending_operator.is_some() => {
                self.pending_text_object_prefix = Some(TextObjectKind::Inner);
                VimAction::None
            }
            KeyCode::Char('a') if self.pending_operator.is_some() => {
                self.pending_text_object_prefix = Some(TextObjectKind::Around);
                VimAction::None
            }

            // D -- delete to end of line
            KeyCode::Char('D') => {
                self.record_command(VimAction::DeleteToEnd, count);
                self.reset_state();
                VimAction::DeleteToEnd
            }
            // C -- change to end of line
            KeyCode::Char('C') => {
                self.record_command(VimAction::DeleteToEnd, count);
                self.reset_state();
                self.mode = VimMode::Insert;
                VimAction::DeleteToEnd
            }

            // ── single-char ops ──
            KeyCode::Char('x') => {
                self.record_command(VimAction::DeleteCharAtCursor(count), count);
                self.reset_state();
                VimAction::DeleteCharAtCursor(count)
            }
            KeyCode::Char('X') => {
                self.record_command(VimAction::DeleteCharBeforeCursor(count), count);
                self.reset_state();
                VimAction::DeleteCharBeforeCursor(count)
            }
            KeyCode::Char('p') => {
                self.record_command(VimAction::Paste, count);
                self.reset_state();
                VimAction::Paste
            }
            KeyCode::Char('P') => {
                self.record_command(VimAction::PasteBefore, count);
                self.reset_state();
                VimAction::PasteBefore
            }
            KeyCode::Char('r') => {
                self.mode = VimMode::Replace;
                self.reset_state();
                VimAction::None
            }
            KeyCode::Char('u') => {
                self.reset_state();
                VimAction::Undo
            }

            // ── dot repeat ──
            KeyCode::Char('.') if self.pending_operator.is_none() => {
                self.reset_state();
                if let Some(ref cmd) = self.last_command {
                    cmd.action.clone()
                } else {
                    VimAction::None
                }
            }

            // Enter
            KeyCode::Enter => {
                self.reset_state();
                VimAction::Submit
            }

            // ── visual modes ──
            KeyCode::Char('v') if self.pending_operator.is_none() => {
                self.reset_state();
                self.mode = VimMode::Visual;
                self.visual_anchor = None;
                VimAction::EnterVisual
            }
            KeyCode::Char('V') if self.pending_operator.is_none() => {
                self.reset_state();
                self.mode = VimMode::VisualLine;
                self.visual_anchor = None;
                VimAction::EnterVisualLine
            }

            // ── char find f/F/t/T ──
            KeyCode::Char('f') if self.pending_operator.is_none() => {
                self.count = None;
                self.pending_find = Some(FindDirection::Forward);
                VimAction::None
            }
            KeyCode::Char('F') if self.pending_operator.is_none() => {
                self.count = None;
                self.pending_find = Some(FindDirection::Backward);
                VimAction::None
            }
            KeyCode::Char('t') if self.pending_operator.is_none() => {
                self.count = None;
                self.pending_find = Some(FindDirection::TillForward);
                VimAction::None
            }
            KeyCode::Char('T') if self.pending_operator.is_none() => {
                self.count = None;
                self.pending_find = Some(FindDirection::TillBackward);
                VimAction::None
            }

            // ── repeat find ──
            KeyCode::Char(';') if self.pending_operator.is_none() => {
                self.reset_state();
                VimAction::RepeatFind
            }
            KeyCode::Char(',') if self.pending_operator.is_none() => {
                self.reset_state();
                VimAction::RepeatFindReverse
            }

            // Esc clears pending state
            KeyCode::Esc => {
                self.reset_state();
                VimAction::None
            }

            _ => {
                self.reset_state();
                VimAction::None
            }
        }
    }

    // ── Insert mode ──────────────────────────────────────────────

    fn handle_insert(&mut self, key: &KeyEvent) -> VimAction {
        match key.code {
            KeyCode::Esc => {
                self.mode = VimMode::Normal;
                VimAction::EnterNormal
            }
            KeyCode::Char('[') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.mode = VimMode::Normal;
                VimAction::EnterNormal
            }
            _ => VimAction::Passthrough(*key),
        }
    }

    // ── Replace (single char after `r`) ──────────────────────────

    fn handle_replace(&mut self, key: &KeyEvent) -> VimAction {
        self.mode = VimMode::Normal;
        match key.code {
            KeyCode::Char(c) => {
                self.record_command(VimAction::ReplaceChar(c), 1);
                VimAction::ReplaceChar(c)
            }
            KeyCode::Esc => VimAction::None,
            _ => VimAction::None,
        }
    }

    // ── Visual / VisualLine mode ─────────────────────────────────

    fn handle_visual(&mut self, key: &KeyEvent) -> VimAction {
        match key.code {
            // exit visual
            KeyCode::Esc => {
                self.mode = VimMode::Normal;
                self.visual_anchor = None;
                VimAction::EnterNormal
            }
            // toggle between visual char/line
            KeyCode::Char('v') => {
                if self.mode == VimMode::Visual {
                    self.mode = VimMode::Normal;
                    self.visual_anchor = None;
                    VimAction::EnterNormal
                } else {
                    self.mode = VimMode::Visual;
                    VimAction::EnterVisual
                }
            }
            KeyCode::Char('V') => {
                if self.mode == VimMode::VisualLine {
                    self.mode = VimMode::Normal;
                    self.visual_anchor = None;
                    VimAction::EnterNormal
                } else {
                    self.mode = VimMode::VisualLine;
                    VimAction::EnterVisualLine
                }
            }

            // selection motions
            KeyCode::Char('h') | KeyCode::Left => VimAction::VisualSelectLeft(1),
            KeyCode::Char('l') | KeyCode::Right => VimAction::VisualSelectRight(1),
            KeyCode::Char('w') => VimAction::VisualSelectWordForward,
            KeyCode::Char('b') => VimAction::VisualSelectWordBackward,
            KeyCode::Char('e') => VimAction::VisualSelectWordForward,
            KeyCode::Char('$') | KeyCode::End => VimAction::VisualSelectToEnd,
            KeyCode::Char('0') | KeyCode::Home => VimAction::VisualSelectToStart,

            // gg / G in visual
            KeyCode::Char('g') => {
                self.pending_g = true;
                VimAction::None
            }
            KeyCode::Char('G') => VimAction::VisualSelectToBufferEnd,

            // operations on selection
            KeyCode::Char('d') | KeyCode::Char('x') => {
                self.mode = VimMode::Normal;
                self.visual_anchor = None;
                VimAction::DeleteSelection
            }
            KeyCode::Char('y') => {
                self.mode = VimMode::Normal;
                self.visual_anchor = None;
                VimAction::YankSelection
            }
            KeyCode::Char('c') => {
                self.mode = VimMode::Insert;
                self.visual_anchor = None;
                VimAction::ChangeSelection
            }

            _ => VimAction::None,
        }
    }

    // ── Text object resolution ───────────────────────────────────

    fn resolve_text_object(
        &mut self,
        op: Option<Operator>,
        kind: TextObjectKind,
        key: &KeyEvent,
    ) -> VimAction {
        let op = match op {
            Some(o) => o,
            None => return VimAction::None,
        };

        match key.code {
            KeyCode::Char('w') => {
                let action = match (op, kind) {
                    (Operator::Delete, TextObjectKind::Inner) => VimAction::DeleteInnerWord,
                    (Operator::Delete, TextObjectKind::Around) => VimAction::DeleteAroundWord,
                    (Operator::Yank, TextObjectKind::Inner) => VimAction::YankInnerWord,
                    (Operator::Yank, TextObjectKind::Around) => VimAction::YankAroundWord,
                    (Operator::Change, TextObjectKind::Inner) => {
                        self.mode = VimMode::Insert;
                        VimAction::ChangeInnerWord
                    }
                    (Operator::Change, TextObjectKind::Around) => {
                        self.mode = VimMode::Insert;
                        VimAction::ChangeAroundWord
                    }
                };
                self.record_command(action.clone(), 1);
                action
            }
            KeyCode::Char(q @ ('"' | '\'' | '`')) => {
                let action = match (op, kind) {
                    (Operator::Delete, TextObjectKind::Inner) => VimAction::DeleteInnerQuote(q),
                    (Operator::Yank, TextObjectKind::Inner) => VimAction::YankInnerQuote(q),
                    (Operator::Change, TextObjectKind::Inner) => {
                        self.mode = VimMode::Insert;
                        VimAction::ChangeInnerQuote(q)
                    }
                    (Operator::Delete, TextObjectKind::Around) => VimAction::DeleteInnerQuote(q),
                    (Operator::Yank, TextObjectKind::Around) => VimAction::YankInnerQuote(q),
                    (Operator::Change, TextObjectKind::Around) => {
                        self.mode = VimMode::Insert;
                        VimAction::ChangeInnerQuote(q)
                    }
                };
                self.record_command(action.clone(), 1);
                action
            }
            KeyCode::Char(b @ ('(' | ')' | '{' | '}' | '[' | ']' | '<' | '>')) => {
                let open = match b {
                    ')' => '(',
                    '}' => '{',
                    ']' => '[',
                    '>' => '<',
                    other => other,
                };
                let action = match (op, kind) {
                    (Operator::Delete, TextObjectKind::Inner) => VimAction::DeleteInnerBlock(open),
                    (Operator::Yank, TextObjectKind::Inner) => VimAction::YankInnerBlock(open),
                    (Operator::Change, TextObjectKind::Inner) => {
                        self.mode = VimMode::Insert;
                        VimAction::ChangeInnerBlock(open)
                    }
                    (Operator::Delete, TextObjectKind::Around) => VimAction::DeleteInnerBlock(open),
                    (Operator::Yank, TextObjectKind::Around) => VimAction::YankInnerBlock(open),
                    (Operator::Change, TextObjectKind::Around) => {
                        self.mode = VimMode::Insert;
                        VimAction::ChangeInnerBlock(open)
                    }
                };
                self.record_command(action.clone(), 1);
                action
            }
            _ => VimAction::None,
        }
    }

    // ── Helpers ──────────────────────────────────────────────────

    fn reset_state(&mut self) {
        self.pending_operator = None;
        self.count = None;
        self.pending_g = false;
    }

    fn record_command(&mut self, action: VimAction, count: usize) {
        self.last_command = Some(RecordedCommand { action, count });
    }
}

impl Default for VimHandler {
    fn default() -> Self {
        Self::new()
    }
}

// ═══════════════════════════════════════════════════════════════
// Tests
// ═══════════════════════════════════════════════════════════════

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn ctrl_key(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
    }

    fn vim() -> VimHandler {
        let mut h = VimHandler::new();
        h.set_enabled(true);
        h
    }

    // ── basics ──

    #[test]
    fn test_default_mode() {
        let handler = VimHandler::new();
        assert_eq!(handler.mode, VimMode::Insert);
        assert!(!handler.enabled);
    }

    #[test]
    fn test_enable_vim() {
        let mut handler = VimHandler::new();
        handler.set_enabled(true);
        assert!(handler.enabled);
        assert_eq!(handler.mode, VimMode::Normal);
    }

    #[test]
    fn test_disabled_passthrough() {
        let mut handler = VimHandler::new();
        let action = handler.handle_key(&key(KeyCode::Char('j')));
        assert_eq!(action, VimAction::Passthrough(key(KeyCode::Char('j'))));
    }

    #[test]
    fn test_mode_name() {
        let mut h = vim();
        assert_eq!(h.mode_name(), "NORMAL");
        h.mode = VimMode::Insert;
        assert_eq!(h.mode_name(), "INSERT");
        h.mode = VimMode::Replace;
        assert_eq!(h.mode_name(), "REPLACE");
        h.mode = VimMode::Visual;
        assert_eq!(h.mode_name(), "VISUAL");
        h.mode = VimMode::VisualLine;
        assert_eq!(h.mode_name(), "V-LINE");
    }

    #[test]
    fn test_mode_indicator_strings() {
        assert_eq!(mode_indicator(VimMode::Normal), "-- NORMAL --");
        assert_eq!(mode_indicator(VimMode::Insert), "-- INSERT --");
        assert_eq!(mode_indicator(VimMode::Visual), "-- VISUAL --");
        assert_eq!(mode_indicator(VimMode::VisualLine), "-- VISUAL LINE --");
        assert_eq!(mode_indicator(VimMode::Replace), "-- REPLACE --");
    }

    // ── mode switches ──

    #[test]
    fn test_normal_to_insert_i() {
        let mut h = vim();
        let action = h.handle_key(&key(KeyCode::Char('i')));
        assert_eq!(action, VimAction::EnterInsert);
        assert_eq!(h.mode, VimMode::Insert);
    }

    #[test]
    fn test_normal_to_insert_a() {
        let mut h = vim();
        assert_eq!(h.handle_key(&key(KeyCode::Char('a'))), VimAction::EnterInsertAfter);
        assert_eq!(h.mode, VimMode::Insert);
    }

    #[test]
    fn test_big_a_insert_end() {
        let mut h = vim();
        assert_eq!(h.handle_key(&key(KeyCode::Char('A'))), VimAction::EnterInsertEnd);
    }

    #[test]
    fn test_big_i_insert_start() {
        let mut h = vim();
        assert_eq!(h.handle_key(&key(KeyCode::Char('I'))), VimAction::EnterInsertStart);
    }

    #[test]
    fn test_o_newline_below() {
        let mut h = vim();
        assert_eq!(h.handle_key(&key(KeyCode::Char('o'))), VimAction::EnterInsertNewlineBelow);
    }

    #[test]
    fn test_big_o_newline_above() {
        let mut h = vim();
        assert_eq!(h.handle_key(&key(KeyCode::Char('O'))), VimAction::EnterInsertNewlineAbove);
    }

    #[test]
    fn test_insert_to_normal_esc() {
        let mut h = vim();
        h.mode = VimMode::Insert;
        assert_eq!(h.handle_key(&key(KeyCode::Esc)), VimAction::EnterNormal);
        assert_eq!(h.mode, VimMode::Normal);
    }

    #[test]
    fn test_insert_to_normal_ctrl_bracket() {
        let mut h = vim();
        h.mode = VimMode::Insert;
        assert_eq!(h.handle_key(&ctrl_key('[')), VimAction::EnterNormal);
    }

    #[test]
    fn test_insert_passthrough() {
        let mut h = vim();
        h.mode = VimMode::Insert;
        let action = h.handle_key(&key(KeyCode::Char('x')));
        assert_eq!(action, VimAction::Passthrough(key(KeyCode::Char('x'))));
    }

    // ── motions ──

    #[test]
    fn test_h_l_movement() {
        let mut h = vim();
        assert_eq!(h.handle_key(&key(KeyCode::Char('h'))), VimAction::MoveLeft(1));
        assert_eq!(h.handle_key(&key(KeyCode::Char('l'))), VimAction::MoveRight(1));
    }

    #[test]
    fn test_0_dollar_movement() {
        let mut h = vim();
        assert_eq!(h.handle_key(&key(KeyCode::Char('0'))), VimAction::MoveLineStart);
        assert_eq!(h.handle_key(&key(KeyCode::Char('$'))), VimAction::MoveLineEnd);
    }

    #[test]
    fn test_w_b_e_movement() {
        let mut h = vim();
        assert_eq!(h.handle_key(&key(KeyCode::Char('w'))), VimAction::MoveWordForward(1));
        assert_eq!(h.handle_key(&key(KeyCode::Char('b'))), VimAction::MoveWordBackward(1));
        assert_eq!(h.handle_key(&key(KeyCode::Char('e'))), VimAction::MoveWordEnd(1));
    }

    #[test]
    fn test_big_w_b_e_movement() {
        let mut h = vim();
        assert_eq!(h.handle_key(&key(KeyCode::Char('W'))), VimAction::MoveWordForwardBig(1));
        assert_eq!(h.handle_key(&key(KeyCode::Char('B'))), VimAction::MoveWordBackwardBig(1));
        assert_eq!(h.handle_key(&key(KeyCode::Char('E'))), VimAction::MoveWordEndBig(1));
    }

    #[test]
    fn test_gg_motion() {
        let mut h = vim();
        assert_eq!(h.handle_key(&key(KeyCode::Char('g'))), VimAction::None);
        assert_eq!(h.handle_key(&key(KeyCode::Char('g'))), VimAction::MoveToStart);
    }

    #[test]
    fn test_big_g_motion() {
        let mut h = vim();
        assert_eq!(h.handle_key(&key(KeyCode::Char('G'))), VimAction::MoveToEnd);
    }

    #[test]
    fn test_g_then_non_g_cancels() {
        let mut h = vim();
        h.handle_key(&key(KeyCode::Char('g')));
        assert_eq!(h.handle_key(&key(KeyCode::Char('x'))), VimAction::None);
    }

    // ── count prefix ──

    #[test]
    fn test_count_prefix() {
        let mut h = vim();
        h.handle_key(&key(KeyCode::Char('3')));
        assert_eq!(h.effective_count(), 3);
        let action = h.handle_key(&key(KeyCode::Char('w')));
        assert_eq!(action, VimAction::MoveWordForward(3));
    }

    #[test]
    fn test_multi_digit_count() {
        let mut h = vim();
        h.handle_key(&key(KeyCode::Char('1')));
        h.handle_key(&key(KeyCode::Char('2')));
        assert_eq!(h.effective_count(), 12);
        let action = h.handle_key(&key(KeyCode::Char('l')));
        assert_eq!(action, VimAction::MoveRight(12));
    }

    // ── operators ──

    #[test]
    fn test_dd_delete_line() {
        let mut h = vim();
        h.handle_key(&key(KeyCode::Char('d')));
        assert_eq!(h.handle_key(&key(KeyCode::Char('d'))), VimAction::DeleteLine);
    }

    #[test]
    fn test_yy_yank_line() {
        let mut h = vim();
        h.handle_key(&key(KeyCode::Char('y')));
        assert_eq!(h.handle_key(&key(KeyCode::Char('y'))), VimAction::YankLine);
    }

    #[test]
    fn test_dw_delete_word() {
        let mut h = vim();
        h.handle_key(&key(KeyCode::Char('d')));
        assert_eq!(h.handle_key(&key(KeyCode::Char('w'))), VimAction::DeleteWord);
    }

    #[test]
    fn test_cc_change_line() {
        let mut h = vim();
        h.handle_key(&key(KeyCode::Char('c')));
        assert_eq!(h.handle_key(&key(KeyCode::Char('c'))), VimAction::DeleteLine);
        assert_eq!(h.mode, VimMode::Insert);
    }

    #[test]
    fn test_cw_change_word() {
        let mut h = vim();
        h.handle_key(&key(KeyCode::Char('c')));
        assert_eq!(h.handle_key(&key(KeyCode::Char('w'))), VimAction::DeleteWord);
        assert_eq!(h.mode, VimMode::Insert);
    }

    #[test]
    fn test_big_d_delete_to_end() {
        let mut h = vim();
        assert_eq!(h.handle_key(&key(KeyCode::Char('D'))), VimAction::DeleteToEnd);
    }

    #[test]
    fn test_big_c_change_to_end() {
        let mut h = vim();
        assert_eq!(h.handle_key(&key(KeyCode::Char('C'))), VimAction::DeleteToEnd);
        assert_eq!(h.mode, VimMode::Insert);
    }

    // ── single char ops ──

    #[test]
    fn test_x_delete_char() {
        let mut h = vim();
        assert_eq!(h.handle_key(&key(KeyCode::Char('x'))), VimAction::DeleteCharAtCursor(1));
    }

    #[test]
    fn test_big_x_delete_before() {
        let mut h = vim();
        assert_eq!(h.handle_key(&key(KeyCode::Char('X'))), VimAction::DeleteCharBeforeCursor(1));
    }

    #[test]
    fn test_p_paste() {
        let mut h = vim();
        assert_eq!(h.handle_key(&key(KeyCode::Char('p'))), VimAction::Paste);
    }

    #[test]
    fn test_big_p_paste_before() {
        let mut h = vim();
        assert_eq!(h.handle_key(&key(KeyCode::Char('P'))), VimAction::PasteBefore);
    }

    #[test]
    fn test_r_replace_char() {
        let mut h = vim();
        h.handle_key(&key(KeyCode::Char('r')));
        assert_eq!(h.mode, VimMode::Replace);
        assert_eq!(h.handle_key(&key(KeyCode::Char('z'))), VimAction::ReplaceChar('z'));
        assert_eq!(h.mode, VimMode::Normal);
    }

    #[test]
    fn test_r_replace_esc_cancels() {
        let mut h = vim();
        h.handle_key(&key(KeyCode::Char('r')));
        assert_eq!(h.handle_key(&key(KeyCode::Esc)), VimAction::None);
        assert_eq!(h.mode, VimMode::Normal);
    }

    #[test]
    fn test_u_undo() {
        let mut h = vim();
        assert_eq!(h.handle_key(&key(KeyCode::Char('u'))), VimAction::Undo);
    }

    #[test]
    fn test_enter_submit() {
        let mut h = vim();
        assert_eq!(h.handle_key(&key(KeyCode::Enter)), VimAction::Submit);
    }

    // ── register ──

    #[test]
    fn test_register_get_set() {
        let mut h = VimHandler::new();
        assert_eq!(h.register(), "");
        h.set_register("hello world".into());
        assert_eq!(h.register(), "hello world");
    }

    // ── visual mode ──

    #[test]
    fn test_enter_visual_mode() {
        let mut h = vim();
        assert_eq!(h.handle_key(&key(KeyCode::Char('v'))), VimAction::EnterVisual);
        assert_eq!(h.mode, VimMode::Visual);
    }

    #[test]
    fn test_enter_visual_line_mode() {
        let mut h = vim();
        assert_eq!(h.handle_key(&key(KeyCode::Char('V'))), VimAction::EnterVisualLine);
        assert_eq!(h.mode, VimMode::VisualLine);
    }

    #[test]
    fn test_visual_exit_esc() {
        let mut h = vim();
        h.mode = VimMode::Visual;
        h.visual_anchor = Some(5);
        assert_eq!(h.handle_key(&key(KeyCode::Esc)), VimAction::EnterNormal);
        assert_eq!(h.mode, VimMode::Normal);
        assert_eq!(h.visual_anchor, None);
    }

    #[test]
    fn test_visual_exit_v() {
        let mut h = vim();
        h.mode = VimMode::Visual;
        assert_eq!(h.handle_key(&key(KeyCode::Char('v'))), VimAction::EnterNormal);
        assert_eq!(h.mode, VimMode::Normal);
    }

    #[test]
    fn test_visual_line_exit_big_v() {
        let mut h = vim();
        h.mode = VimMode::VisualLine;
        assert_eq!(h.handle_key(&key(KeyCode::Char('V'))), VimAction::EnterNormal);
        assert_eq!(h.mode, VimMode::Normal);
    }

    #[test]
    fn test_visual_toggle_to_line() {
        let mut h = vim();
        h.mode = VimMode::Visual;
        assert_eq!(h.handle_key(&key(KeyCode::Char('V'))), VimAction::EnterVisualLine);
        assert_eq!(h.mode, VimMode::VisualLine);
    }

    #[test]
    fn test_visual_select_motions() {
        let mut h = vim();
        h.mode = VimMode::Visual;
        assert_eq!(h.handle_key(&key(KeyCode::Char('h'))), VimAction::VisualSelectLeft(1));
        assert_eq!(h.handle_key(&key(KeyCode::Char('l'))), VimAction::VisualSelectRight(1));
        assert_eq!(h.handle_key(&key(KeyCode::Char('w'))), VimAction::VisualSelectWordForward);
        assert_eq!(h.handle_key(&key(KeyCode::Char('b'))), VimAction::VisualSelectWordBackward);
        assert_eq!(h.handle_key(&key(KeyCode::Char('$'))), VimAction::VisualSelectToEnd);
        assert_eq!(h.handle_key(&key(KeyCode::Char('0'))), VimAction::VisualSelectToStart);
    }

    #[test]
    fn test_visual_delete_selection() {
        let mut h = vim();
        h.mode = VimMode::Visual;
        assert_eq!(h.handle_key(&key(KeyCode::Char('d'))), VimAction::DeleteSelection);
        assert_eq!(h.mode, VimMode::Normal);
    }

    #[test]
    fn test_visual_yank_selection() {
        let mut h = vim();
        h.mode = VimMode::Visual;
        assert_eq!(h.handle_key(&key(KeyCode::Char('y'))), VimAction::YankSelection);
        assert_eq!(h.mode, VimMode::Normal);
    }

    #[test]
    fn test_visual_change_selection() {
        let mut h = vim();
        h.mode = VimMode::Visual;
        assert_eq!(h.handle_key(&key(KeyCode::Char('c'))), VimAction::ChangeSelection);
        assert_eq!(h.mode, VimMode::Insert);
    }

    #[test]
    fn test_visual_x_deletes() {
        let mut h = vim();
        h.mode = VimMode::Visual;
        assert_eq!(h.handle_key(&key(KeyCode::Char('x'))), VimAction::DeleteSelection);
    }

    #[test]
    fn test_visual_gg() {
        let mut h = vim();
        h.mode = VimMode::Visual;
        h.handle_key(&key(KeyCode::Char('g')));
        assert_eq!(h.handle_key(&key(KeyCode::Char('g'))), VimAction::VisualSelectToBufferStart);
    }

    #[test]
    fn test_visual_big_g() {
        let mut h = vim();
        h.mode = VimMode::Visual;
        assert_eq!(h.handle_key(&key(KeyCode::Char('G'))), VimAction::VisualSelectToBufferEnd);
    }

    // ── f/F/t/T ──

    #[test]
    fn test_f_find_char() {
        let mut h = vim();
        h.handle_key(&key(KeyCode::Char('f')));
        assert_eq!(h.handle_key(&key(KeyCode::Char('x'))), VimAction::FindChar('x'));
    }

    #[test]
    fn test_big_f_find_backward() {
        let mut h = vim();
        h.handle_key(&key(KeyCode::Char('F')));
        assert_eq!(h.handle_key(&key(KeyCode::Char('a'))), VimAction::FindCharBackward('a'));
    }

    #[test]
    fn test_t_till_char() {
        let mut h = vim();
        h.handle_key(&key(KeyCode::Char('t')));
        assert_eq!(h.handle_key(&key(KeyCode::Char('z'))), VimAction::TillChar('z'));
    }

    #[test]
    fn test_big_t_till_backward() {
        let mut h = vim();
        h.handle_key(&key(KeyCode::Char('T')));
        assert_eq!(h.handle_key(&key(KeyCode::Char('m'))), VimAction::TillCharBackward('m'));
    }

    #[test]
    fn test_f_cancel_on_esc() {
        let mut h = vim();
        h.handle_key(&key(KeyCode::Char('f')));
        assert_eq!(h.handle_key(&key(KeyCode::Esc)), VimAction::None);
        assert!(h.pending_find.is_none());
    }

    #[test]
    fn test_semicolon_repeat_find() {
        let mut h = vim();
        assert_eq!(h.handle_key(&key(KeyCode::Char(';'))), VimAction::RepeatFind);
    }

    #[test]
    fn test_comma_repeat_find_reverse() {
        let mut h = vim();
        assert_eq!(h.handle_key(&key(KeyCode::Char(','))), VimAction::RepeatFindReverse);
    }

    #[test]
    fn test_find_stores_last_char() {
        let mut h = vim();
        h.handle_key(&key(KeyCode::Char('f')));
        h.handle_key(&key(KeyCode::Char('q')));
        assert!(h.last_find_char.is_some());
    }

    // ── text objects ──

    #[test]
    fn test_diw_delete_inner_word() {
        let mut h = vim();
        h.handle_key(&key(KeyCode::Char('d')));
        h.handle_key(&key(KeyCode::Char('i')));
        assert_eq!(h.handle_key(&key(KeyCode::Char('w'))), VimAction::DeleteInnerWord);
    }

    #[test]
    fn test_daw_delete_around_word() {
        let mut h = vim();
        h.handle_key(&key(KeyCode::Char('d')));
        h.handle_key(&key(KeyCode::Char('a')));
        assert_eq!(h.handle_key(&key(KeyCode::Char('w'))), VimAction::DeleteAroundWord);
    }

    #[test]
    fn test_ciw_change_inner_word() {
        let mut h = vim();
        h.handle_key(&key(KeyCode::Char('c')));
        h.handle_key(&key(KeyCode::Char('i')));
        assert_eq!(h.handle_key(&key(KeyCode::Char('w'))), VimAction::ChangeInnerWord);
        assert_eq!(h.mode, VimMode::Insert);
    }

    #[test]
    fn test_yiw_yank_inner_word() {
        let mut h = vim();
        h.handle_key(&key(KeyCode::Char('y')));
        h.handle_key(&key(KeyCode::Char('i')));
        assert_eq!(h.handle_key(&key(KeyCode::Char('w'))), VimAction::YankInnerWord);
    }

    #[test]
    fn test_di_quote_delete_inner_quote() {
        let mut h = vim();
        h.handle_key(&key(KeyCode::Char('d')));
        h.handle_key(&key(KeyCode::Char('i')));
        assert_eq!(h.handle_key(&key(KeyCode::Char('"'))), VimAction::DeleteInnerQuote('"'));
    }

    #[test]
    fn test_di_paren_delete_inner_block() {
        let mut h = vim();
        h.handle_key(&key(KeyCode::Char('d')));
        h.handle_key(&key(KeyCode::Char('i')));
        assert_eq!(h.handle_key(&key(KeyCode::Char('('))), VimAction::DeleteInnerBlock('('));
    }

    #[test]
    fn test_di_brace_delete_inner_block() {
        let mut h = vim();
        h.handle_key(&key(KeyCode::Char('d')));
        h.handle_key(&key(KeyCode::Char('i')));
        assert_eq!(h.handle_key(&key(KeyCode::Char('{'))), VimAction::DeleteInnerBlock('{'));
    }

    #[test]
    fn test_ci_paren_normalizes_close() {
        let mut h = vim();
        h.handle_key(&key(KeyCode::Char('c')));
        h.handle_key(&key(KeyCode::Char('i')));
        // `)` should normalize to `(`
        assert_eq!(h.handle_key(&key(KeyCode::Char(')'))), VimAction::ChangeInnerBlock('('));
        assert_eq!(h.mode, VimMode::Insert);
    }

    // ── dot repeat ──

    #[test]
    fn test_dot_repeat_last_command() {
        let mut h = vim();
        // perform dd
        h.handle_key(&key(KeyCode::Char('d')));
        h.handle_key(&key(KeyCode::Char('d')));
        // dot should repeat
        assert_eq!(h.handle_key(&key(KeyCode::Char('.'))), VimAction::DeleteLine);
    }

    #[test]
    fn test_dot_with_no_prior_command() {
        let mut h = vim();
        assert_eq!(h.handle_key(&key(KeyCode::Char('.'))), VimAction::None);
    }

    #[test]
    fn test_dot_repeats_x() {
        let mut h = vim();
        h.handle_key(&key(KeyCode::Char('x')));
        assert_eq!(h.handle_key(&key(KeyCode::Char('.'))), VimAction::DeleteCharAtCursor(1));
    }

    #[test]
    fn test_dot_repeats_diw() {
        let mut h = vim();
        h.handle_key(&key(KeyCode::Char('d')));
        h.handle_key(&key(KeyCode::Char('i')));
        h.handle_key(&key(KeyCode::Char('w')));
        assert_eq!(h.handle_key(&key(KeyCode::Char('.'))), VimAction::DeleteInnerWord);
    }

    // ── esc clears pending ──

    #[test]
    fn test_esc_clears_pending_operator() {
        let mut h = vim();
        h.handle_key(&key(KeyCode::Char('d')));
        h.handle_key(&key(KeyCode::Esc));
        // should be back to normal idle
        assert_eq!(h.handle_key(&key(KeyCode::Char('l'))), VimAction::MoveRight(1));
    }

    // ── arrow and special keys ──

    #[test]
    fn test_arrow_left_right() {
        let mut h = vim();
        assert_eq!(h.handle_key(&key(KeyCode::Left)), VimAction::MoveLeft(1));
        assert_eq!(h.handle_key(&key(KeyCode::Right)), VimAction::MoveRight(1));
    }

    #[test]
    fn test_home_end_keys() {
        let mut h = vim();
        assert_eq!(h.handle_key(&key(KeyCode::Home)), VimAction::MoveLineStart);
        assert_eq!(h.handle_key(&key(KeyCode::End)), VimAction::MoveLineEnd);
    }

    #[test]
    fn test_caret_first_non_blank() {
        let mut h = vim();
        assert_eq!(h.handle_key(&key(KeyCode::Char('^'))), VimAction::MoveFirstNonBlank);
    }

    // ── visual arrow keys ──

    #[test]
    fn test_visual_arrow_keys() {
        let mut h = vim();
        h.mode = VimMode::Visual;
        assert_eq!(h.handle_key(&key(KeyCode::Left)), VimAction::VisualSelectLeft(1));
        assert_eq!(h.handle_key(&key(KeyCode::Right)), VimAction::VisualSelectRight(1));
    }

    #[test]
    fn test_visual_home_end() {
        let mut h = vim();
        h.mode = VimMode::Visual;
        assert_eq!(h.handle_key(&key(KeyCode::End)), VimAction::VisualSelectToEnd);
        assert_eq!(h.handle_key(&key(KeyCode::Home)), VimAction::VisualSelectToStart);
    }

    // ── last_command accessor ──

    #[test]
    fn test_last_command_accessor() {
        let mut h = vim();
        assert!(h.last_command().is_none());
        h.handle_key(&key(KeyCode::Char('x')));
        assert_eq!(h.last_command(), Some(&VimAction::DeleteCharAtCursor(1)));
    }

    // ── yaw / caw ──

    #[test]
    fn test_yaw_yank_around_word() {
        let mut h = vim();
        h.handle_key(&key(KeyCode::Char('y')));
        h.handle_key(&key(KeyCode::Char('a')));
        assert_eq!(h.handle_key(&key(KeyCode::Char('w'))), VimAction::YankAroundWord);
    }

    #[test]
    fn test_caw_change_around_word() {
        let mut h = vim();
        h.handle_key(&key(KeyCode::Char('c')));
        h.handle_key(&key(KeyCode::Char('a')));
        assert_eq!(h.handle_key(&key(KeyCode::Char('w'))), VimAction::ChangeAroundWord);
        assert_eq!(h.mode, VimMode::Insert);
    }

    // ── visual e acts as w ──

    #[test]
    fn test_visual_e_selects_forward() {
        let mut h = vim();
        h.mode = VimMode::Visual;
        assert_eq!(h.handle_key(&key(KeyCode::Char('e'))), VimAction::VisualSelectWordForward);
    }

    // ── ci' single quote ──

    #[test]
    fn test_ci_single_quote() {
        let mut h = vim();
        h.handle_key(&key(KeyCode::Char('c')));
        h.handle_key(&key(KeyCode::Char('i')));
        assert_eq!(h.handle_key(&key(KeyCode::Char('\''))), VimAction::ChangeInnerQuote('\''));
        assert_eq!(h.mode, VimMode::Insert);
    }

    // ── di[ normalizes ] to [ ──

    #[test]
    fn test_di_bracket_normalizes() {
        let mut h = vim();
        h.handle_key(&key(KeyCode::Char('d')));
        h.handle_key(&key(KeyCode::Char('i')));
        assert_eq!(h.handle_key(&key(KeyCode::Char(']'))), VimAction::DeleteInnerBlock('['));
    }
}
