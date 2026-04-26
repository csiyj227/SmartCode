//! 键绑定类型定义

use crossterm::event::{KeyCode, KeyModifiers, KeyEvent};

/// 键序列
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KeySequence {
    pub key: KeyCode,
    pub modifiers: KeyModifiers,
}

impl KeySequence {
    /// 创建新的键序列
    pub fn new(key: KeyCode, modifiers: KeyModifiers) -> Self {
        Self { key, modifiers }
    }

    /// 创建无修饰符的键序列
    pub fn simple(key: KeyCode) -> Self {
        Self {
            key,
            modifiers: KeyModifiers::NONE,
        }
    }

    /// 创建 Ctrl+字符 的键序列
    pub fn ctrl(c: char) -> Self {
        Self {
            key: KeyCode::Char(c),
            modifiers: KeyModifiers::CONTROL,
        }
    }

    /// 从 KeyEvent 创建键序列
    pub fn from_key_event(event: &KeyEvent) -> Self {
        Self {
            key: event.code,
            modifiers: event.modifiers,
        }
    }
}

/// 键绑定
#[derive(Debug, Clone)]
pub struct KeyBinding {
    /// 键序列
    pub sequence: KeySequence,
    /// 绑定的操作
    pub action: KeyAction,
    /// 描述
    pub description: String,
    /// 上下文（可选）
    pub context: Option<String>,
}

/// 键盘操作
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyAction {
    /// 提交输入
    Submit,
    /// 取消当前操作
    Cancel,
    /// 清除对话
    Clear,
    /// 压缩上下文
    Compact,
    /// 切换 Vim 模式
    ToggleVim,
    /// 切换主题
    ToggleTheme,
    /// 切换快速模式
    ToggleFast,
    /// 下一条历史
    NextHistory,
    /// 上一条历史
    PrevHistory,
    /// 复制
    Copy,
    /// 粘贴
    Paste,
    /// 退出
    Quit,
    /// 帮助
    Help,
    /// 光标上移
    CursorUp,
    /// 光标下移
    CursorDown,
    /// 光标左移
    CursorLeft,
    /// 光标右移
    CursorRight,
    /// 光标移至行首
    CursorHome,
    /// 光标移至行尾
    CursorEnd,
    /// 删除前一个单词
    DeleteWord,
    /// 删除至行首
    DeleteLine,
    /// 插入换行
    NewLine,
    /// Tab 补全
    Tab,
    /// 斜杠命令
    SlashCommand(String),
    /// 自定义操作
    Custom(String),
}

impl std::fmt::Display for KeyAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            KeyAction::Submit => write!(f, "Submit"),
            KeyAction::Cancel => write!(f, "Cancel"),
            KeyAction::Clear => write!(f, "Clear"),
            KeyAction::Compact => write!(f, "Compact"),
            KeyAction::ToggleVim => write!(f, "ToggleVim"),
            KeyAction::ToggleTheme => write!(f, "ToggleTheme"),
            KeyAction::ToggleFast => write!(f, "ToggleFast"),
            KeyAction::NextHistory => write!(f, "NextHistory"),
            KeyAction::PrevHistory => write!(f, "PrevHistory"),
            KeyAction::Copy => write!(f, "Copy"),
            KeyAction::Paste => write!(f, "Paste"),
            KeyAction::Quit => write!(f, "Quit"),
            KeyAction::Help => write!(f, "Help"),
            KeyAction::CursorUp => write!(f, "CursorUp"),
            KeyAction::CursorDown => write!(f, "CursorDown"),
            KeyAction::CursorLeft => write!(f, "CursorLeft"),
            KeyAction::CursorRight => write!(f, "CursorRight"),
            KeyAction::CursorHome => write!(f, "CursorHome"),
            KeyAction::CursorEnd => write!(f, "CursorEnd"),
            KeyAction::DeleteWord => write!(f, "DeleteWord"),
            KeyAction::DeleteLine => write!(f, "DeleteLine"),
            KeyAction::NewLine => write!(f, "NewLine"),
            KeyAction::Tab => write!(f, "Tab"),
            KeyAction::SlashCommand(cmd) => write!(f, "SlashCommand({})", cmd),
            KeyAction::Custom(name) => write!(f, "Custom({})", name),
        }
    }
}
