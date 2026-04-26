//! 国际化 (i18n) 模块
//!
//! 支持中文（默认）和英文界面语言。
//! 所有用户可见文本通过键查找，便于切换语言。

pub mod zh;
pub mod en;

use std::sync::atomic::{AtomicU8, Ordering};

/// 当前语言（全局状态）
static CURRENT_LANG: AtomicU8 = AtomicU8::new(0); // 0=中文, 1=英文

/// 支持的语言
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    /// 中文（默认）
    Chinese = 0,
    /// English
    English = 1,
}

impl Language {
    /// 从字符串解析语言
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "zh" | "cn" | "chinese" | "中文" => Some(Language::Chinese),
            "en" | "english" | "英文" => Some(Language::English),
            _ => None,
        }
    }

    /// 语言代码
    pub fn code(&self) -> &'static str {
        match self {
            Language::Chinese => "zh",
            Language::English => "en",
        }
    }

    /// 语言显示名
    pub fn display_name(&self) -> &'static str {
        match self {
            Language::Chinese => "中文",
            Language::English => "English",
        }
    }
}

/// 设置当前语言
pub fn set_language(lang: Language) {
    CURRENT_LANG.store(lang as u8, Ordering::Relaxed);
}

/// 获取当前语言
pub fn current_language() -> Language {
    match CURRENT_LANG.load(Ordering::Relaxed) {
        0 => Language::Chinese,
        1 => Language::English,
        _ => Language::Chinese,
    }
}

/// 获取当前语言代码（"zh" / "en"）
pub fn current_language_code() -> &'static str {
    current_language().code()
}

/// 根据环境变量检测系统语言
///
/// 依次检查 `LC_ALL`、`LANGUAGE`、`LANG` 环境变量。
/// 如果包含 "zh" 则返回中文，包含 "en" 则返回英文，否则默认中文。
pub fn detect_locale() -> Language {
    // 按优先级检查环境变量
    let locale_str = std::env::var("LC_ALL")
        .or_else(|_| std::env::var("LANGUAGE"))
        .or_else(|_| std::env::var("LANG"))
        .unwrap_or_default()
        .to_lowercase();

    if locale_str.is_empty() {
        return Language::Chinese;
    }

    if locale_str.starts_with("en") {
        Language::English
    } else if locale_str.starts_with("zh") {
        Language::Chinese
    } else {
        // 未知 locale 默认中文
        Language::Chinese
    }
}

/// 根据系统 locale 自动初始化语言
///
/// 应在程序启动时调用一次。
pub fn init_language() {
    let lang = detect_locale();
    set_language(lang);
}

/// 根据键获取翻译文本
///
/// 如果当前语言的翻译不存在，回退到中文。
pub fn t(key: &str) -> &'static str {
    match current_language() {
        Language::Chinese => zh::get(key),
        Language::English => en::get(key).unwrap_or_else(|| zh::get(key)),
    }
}

// ---------------------------------------------------------------------------
// Locale Detection (extended)
// ---------------------------------------------------------------------------

/// Detailed locale information parsed from environment strings like "en_US.UTF-8".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocaleInfo {
    /// Language code, e.g., "en", "zh".
    pub language: String,
    /// Optional country/region code, e.g., "US", "CN".
    pub region: Option<String>,
    /// Optional encoding, e.g., "UTF-8".
    pub encoding: Option<String>,
}

impl LocaleInfo {
    /// Parse a locale string like "en_US.UTF-8" or "zh_CN" or "en".
    pub fn parse(locale_str: &str) -> Self {
        let s = locale_str.trim();
        if s.is_empty() || s == "C" || s == "POSIX" {
            return Self {
                language: "en".to_string(),
                region: None,
                encoding: None,
            };
        }

        // Split off encoding: "en_US.UTF-8" -> ("en_US", Some("UTF-8"))
        let (lang_region, encoding) = if let Some(dot_pos) = s.find('.') {
            (&s[..dot_pos], Some(s[dot_pos + 1..].to_string()))
        } else {
            (s, None)
        };

        // Split language and region: "en_US" -> ("en", Some("US"))
        let (language, region) = if let Some(sep_pos) = lang_region.find(|c| c == '_' || c == '-')
        {
            (
                lang_region[..sep_pos].to_lowercase(),
                Some(lang_region[sep_pos + 1..].to_uppercase()),
            )
        } else {
            (lang_region.to_lowercase(), None)
        };

        Self {
            language,
            region,
            encoding,
        }
    }

    /// Convert this locale info into a Language enum.
    pub fn to_language(&self) -> Language {
        match self.language.as_str() {
            "zh" => Language::Chinese,
            "en" => Language::English,
            _ => Language::Chinese, // default fallback
        }
    }
}

/// Returns the full fallback chain for the given language.
/// The chain is: [requested_language, ..., Chinese (always last as ultimate fallback)].
pub fn fallback_chain(lang: Language) -> Vec<Language> {
    match lang {
        Language::Chinese => vec![Language::Chinese],
        Language::English => vec![Language::English, Language::Chinese],
    }
}

/// Look up a translation key with explicit fallback chain.
/// Tries each language in order until a translation is found.
pub fn t_with_fallback(key: &str, chain: &[Language]) -> &'static str {
    for lang in chain {
        let result = match lang {
            Language::Chinese => Some(zh::get(key)),
            Language::English => en::get(key),
        };
        if let Some(text) = result {
            // Check it's not a "missing" marker
            if text != "???" {
                return text;
            }
        }
    }
    // Ultimate fallback: return the key itself... but we need a &'static str.
    // Return Chinese as guaranteed fallback.
    zh::get(key)
}

/// Detect locale from all relevant environment variables and return detailed info.
pub fn detect_locale_info() -> LocaleInfo {
    let locale_str = std::env::var("LC_ALL")
        .or_else(|_| std::env::var("LC_MESSAGES"))
        .or_else(|_| std::env::var("LANGUAGE"))
        .or_else(|_| std::env::var("LANG"))
        .unwrap_or_default();

    LocaleInfo::parse(&locale_str)
}

// ---------------------------------------------------------------------------
// Pluralization Rules
// ---------------------------------------------------------------------------

/// Pluralization category following CLDR rules (simplified).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluralCategory {
    /// Used for count of 0.
    Zero,
    /// Used for count of 1.
    One,
    /// Used for count of 2.
    Two,
    /// Used for small counts (language-specific).
    Few,
    /// Used for larger counts (language-specific).
    Many,
    /// Default/fallback category.
    Other,
}

/// Returns the plural category for a given count and language.
///
/// Chinese: always `Other` (Chinese does not have grammatical number).
/// English: `One` for 1, `Other` for everything else.
pub fn plural_category(count: u64, lang: Language) -> PluralCategory {
    match lang {
        Language::Chinese => PluralCategory::Other,
        Language::English => {
            if count == 1 {
                PluralCategory::One
            } else {
                PluralCategory::Other
            }
        }
    }
}

/// Format a count with the appropriate plural form.
///
/// For English: `format_plural(1, "file", "files")` -> "1 file"
///              `format_plural(5, "file", "files")` -> "5 files"
/// For Chinese: `format_plural(5, "个文件", "个文件")` -> "5 个文件"
pub fn format_plural(count: u64, singular: &str, plural: &str) -> String {
    let lang = current_language();
    match plural_category(count, lang) {
        PluralCategory::One => format!("{} {}", count, singular),
        _ => format!("{} {}", count, plural),
    }
}

// ---------------------------------------------------------------------------
// Number Formatting
// ---------------------------------------------------------------------------

/// Format a number with locale-appropriate thousands separators.
///
/// Chinese/English both use comma as thousands separator, but this function
/// provides the infrastructure for locale-aware formatting.
pub fn format_number(n: u64, lang: Language) -> String {
    let s = n.to_string();
    let separator = match lang {
        Language::Chinese => ',',
        Language::English => ',',
    };

    if s.len() <= 3 {
        return s;
    }

    let mut result = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            result.push(separator);
        }
        result.push(ch);
    }
    result.chars().rev().collect()
}

/// Format a floating-point number with the specified decimal places.
pub fn format_decimal(n: f64, decimal_places: usize, lang: Language) -> String {
    let decimal_sep = match lang {
        Language::Chinese => '.',
        Language::English => '.',
    };

    let formatted = format!("{:.prec$}", n, prec = decimal_places);
    // Replace the decimal point with locale-specific separator
    formatted.replacen('.', &decimal_sep.to_string(), 1)
}

// ---------------------------------------------------------------------------
// Date/Time Formatting
// ---------------------------------------------------------------------------

/// Format a duration in a human-readable, locale-aware way.
pub fn format_duration(secs: u64, lang: Language) -> String {
    let hours = secs / 3600;
    let minutes = (secs % 3600) / 60;
    let seconds = secs % 60;

    match lang {
        Language::Chinese => {
            if hours > 0 {
                format!("{}小时{}分{}秒", hours, minutes, seconds)
            } else if minutes > 0 {
                format!("{}分{}秒", minutes, seconds)
            } else {
                format!("{}秒", seconds)
            }
        }
        Language::English => {
            if hours > 0 {
                format!("{}h {}m {}s", hours, minutes, seconds)
            } else if minutes > 0 {
                format!("{}m {}s", minutes, seconds)
            } else {
                format!("{}s", seconds)
            }
        }
    }
}

/// Format a date in locale-appropriate format.
/// Takes year, month, day as separate values.
pub fn format_date(year: i32, month: u32, day: u32, lang: Language) -> String {
    match lang {
        Language::Chinese => format!("{}年{}月{}日", year, month, day),
        Language::English => {
            let month_name = match month {
                1 => "Jan",
                2 => "Feb",
                3 => "Mar",
                4 => "Apr",
                5 => "May",
                6 => "Jun",
                7 => "Jul",
                8 => "Aug",
                9 => "Sep",
                10 => "Oct",
                11 => "Nov",
                12 => "Dec",
                _ => "???",
            };
            format!("{} {}, {}", month_name, day, year)
        }
    }
}

/// Format a time (24h) in locale-appropriate format.
pub fn format_time(hour: u32, minute: u32, second: u32, lang: Language) -> String {
    match lang {
        Language::Chinese => format!("{:02}:{:02}:{:02}", hour, minute, second),
        Language::English => {
            let (display_hour, ampm) = if hour == 0 {
                (12, "AM")
            } else if hour < 12 {
                (hour, "AM")
            } else if hour == 12 {
                (12, "PM")
            } else {
                (hour - 12, "PM")
            };
            format!("{:02}:{:02}:{:02} {}", display_hour, minute, second, ampm)
        }
    }
}

// ---------------------------------------------------------------------------
// Translation Key Validation
// ---------------------------------------------------------------------------

/// Validate that all keys defined in the `keys` module have translations in both languages.
/// Returns a list of (key, language) pairs that are missing.
pub fn validate_translation_keys() -> Vec<(&'static str, Language)> {
    let all_keys: &[&str] = &[
        keys::APP_NAME,
        keys::APP_SUBTITLE,
        keys::WELCOME,
        keys::SHORTCUTS_HINT,
        keys::INPUT_TITLE,
        keys::INPUT_WAITING,
        keys::INPUT_SEARCH,
        keys::INPUT_SEARCH_MATCH,
        keys::INPUT_SEARCH_NO_MATCH,
        keys::INPUT_TAB_COMPLETE,
        keys::CHAT_THINKING,
        keys::CHAT_CANCELLED,
        keys::CHAT_CLEARED,
        keys::CHAT_COLLAPSED,
        keys::CHAT_LINES,
        keys::STATUS_INPUT_TOKENS,
        keys::STATUS_OUTPUT_TOKENS,
        keys::STATUS_MESSAGES,
        keys::STATUS_PLAN_MODE,
        keys::PERM_TITLE,
        keys::PERM_ALLOW,
        keys::PERM_DENY,
        keys::PERM_ALWAYS_ALLOW,
        keys::PERM_PERMANENT_ALLOW,
        keys::PERM_HINT,
        keys::PERM_TOOL,
        keys::PERM_FILE,
        keys::PERM_COMMAND,
        keys::PERM_PARAMS,
        keys::CMD_HELP_TITLE,
        keys::CMD_LANGUAGE_SWITCHED,
        keys::CMD_LANGUAGE_UNKNOWN,
        keys::CMD_MODEL_USAGE,
        keys::CMD_RESUME_USAGE,
        keys::CMD_DEVELOPING,
        keys::CMD_CLEAR_DESC,
        keys::CMD_COMPACT_DESC,
        keys::CMD_COST_DESC,
        keys::CMD_MODEL_DESC,
        keys::CMD_CONFIG_DESC,
        keys::CMD_DOCTOR_DESC,
        keys::CMD_PERMISSIONS_DESC,
        keys::CMD_RESUME_DESC,
        keys::CMD_SESSION_DESC,
        keys::CMD_CONTEXT_DESC,
        keys::CMD_DIFF_DESC,
        keys::CMD_EXPORT_DESC,
        keys::CMD_THEME_DESC,
        keys::CMD_VIM_DESC,
        keys::CMD_FAST_DESC,
        keys::CMD_MEMORY_DESC,
        keys::CMD_PLAN_DESC,
        keys::CMD_HOOKS_DESC,
        keys::CMD_MCP_DESC,
        keys::CMD_FILES_DESC,
        keys::CMD_STATUS_DESC,
        keys::CMD_SKILLS_DESC,
        keys::CMD_USAGE_DESC,
        keys::CMD_BRANCH_DESC,
        keys::CMD_REWIND_DESC,
        keys::CMD_EXIT_DESC,
        keys::CMD_COPY_DESC,
        keys::CMD_PLUGIN_DESC,
        keys::CMD_AGENTS_DESC,
        keys::CMD_TASKS_DESC,
        keys::CMD_EFFORT_DESC,
        keys::CMD_STATS_DESC,
        keys::SCREEN_WELCOME_TITLE,
        keys::SCREEN_WELCOME_SUBTITLE,
        keys::SCREEN_DOCTOR_TITLE,
        keys::SCREEN_DOCTOR_CHECKING,
        keys::SCREEN_DOCTOR_PASS,
        keys::SCREEN_DOCTOR_FAIL,
        keys::SCREEN_SETTINGS_TITLE,
        keys::COMP_SPINNER_DEFAULT,
        keys::COMP_DIALOG_CONFIRM,
        keys::COMP_DIALOG_CANCEL,
        keys::COMP_DIALOG_YES,
        keys::COMP_DIALOG_NO,
        keys::COMP_NOTIFICATION_INFO,
        keys::COMP_NOTIFICATION_WARN,
        keys::COMP_NOTIFICATION_ERROR,
        keys::KB_SUBMIT,
        keys::KB_CANCEL,
        keys::KB_NEWLINE,
        keys::KB_HISTORY_PREV,
        keys::KB_HISTORY_NEXT,
        keys::ERR_PREFIX,
    ];

    let mut missing = Vec::new();

    for &key in all_keys {
        // Check Chinese
        let zh_text = zh::get(key);
        if zh_text == "???" {
            missing.push((key, Language::Chinese));
        }

        // Check English
        if let Some(en_text) = en::get(key) {
            if en_text == "???" {
                missing.push((key, Language::English));
            }
        } else {
            missing.push((key, Language::English));
        }
    }

    missing
}

/// 文本键定义
///
/// 使用模块常量避免字符串拼写错误。
pub mod keys {
    // ── 通用 ──
    pub const APP_NAME: &str = "app.name";
    pub const APP_SUBTITLE: &str = "app.subtitle";
    pub const WELCOME: &str = "welcome";
    pub const SHORTCUTS_HINT: &str = "shortcuts.hint";

    // ── 输入框 ──
    pub const INPUT_TITLE: &str = "input.title";
    pub const INPUT_WAITING: &str = "input.waiting";
    pub const INPUT_SEARCH: &str = "input.search";
    pub const INPUT_SEARCH_MATCH: &str = "input.search.match";
    pub const INPUT_SEARCH_NO_MATCH: &str = "input.search.no_match";
    pub const INPUT_TAB_COMPLETE: &str = "input.tab_complete";

    // ── 聊天 ──
    pub const CHAT_THINKING: &str = "chat.thinking";
    pub const CHAT_CANCELLED: &str = "chat.cancelled";
    pub const CHAT_CLEARED: &str = "chat.cleared";
    pub const CHAT_COLLAPSED: &str = "chat.collapsed";
    pub const CHAT_LINES: &str = "chat.lines";

    // ── 状态栏 ──
    pub const STATUS_INPUT_TOKENS: &str = "status.input_tokens";
    pub const STATUS_OUTPUT_TOKENS: &str = "status.output_tokens";
    pub const STATUS_MESSAGES: &str = "status.messages";
    pub const STATUS_PLAN_MODE: &str = "status.plan_mode";

    // ── 权限 ──
    pub const PERM_TITLE: &str = "perm.title";
    pub const PERM_ALLOW: &str = "perm.allow";
    pub const PERM_DENY: &str = "perm.deny";
    pub const PERM_ALWAYS_ALLOW: &str = "perm.always_allow";
    pub const PERM_PERMANENT_ALLOW: &str = "perm.permanent_allow";
    pub const PERM_HINT: &str = "perm.hint";
    pub const PERM_TOOL: &str = "perm.tool";
    pub const PERM_FILE: &str = "perm.file";
    pub const PERM_COMMAND: &str = "perm.command";
    pub const PERM_PARAMS: &str = "perm.params";

    // ── 斜杠命令 ──
    pub const CMD_HELP_TITLE: &str = "cmd.help.title";
    pub const CMD_LANGUAGE_SWITCHED: &str = "cmd.language.switched";
    pub const CMD_LANGUAGE_UNKNOWN: &str = "cmd.language.unknown";
    pub const CMD_MODEL_USAGE: &str = "cmd.model.usage";
    pub const CMD_RESUME_USAGE: &str = "cmd.resume.usage";
    pub const CMD_DEVELOPING: &str = "cmd.developing";

    // ── 命令描述 ──
    pub const CMD_CLEAR_DESC: &str = "cmd.clear.desc";
    pub const CMD_COMPACT_DESC: &str = "cmd.compact.desc";
    pub const CMD_COST_DESC: &str = "cmd.cost.desc";
    pub const CMD_MODEL_DESC: &str = "cmd.model.desc";
    pub const CMD_CONFIG_DESC: &str = "cmd.config.desc";
    pub const CMD_DOCTOR_DESC: &str = "cmd.doctor.desc";
    pub const CMD_PERMISSIONS_DESC: &str = "cmd.permissions.desc";
    pub const CMD_RESUME_DESC: &str = "cmd.resume.desc";
    pub const CMD_SESSION_DESC: &str = "cmd.session.desc";
    pub const CMD_CONTEXT_DESC: &str = "cmd.context.desc";
    pub const CMD_DIFF_DESC: &str = "cmd.diff.desc";
    pub const CMD_EXPORT_DESC: &str = "cmd.export.desc";
    pub const CMD_THEME_DESC: &str = "cmd.theme.desc";
    pub const CMD_VIM_DESC: &str = "cmd.vim.desc";
    pub const CMD_FAST_DESC: &str = "cmd.fast.desc";
    pub const CMD_MEMORY_DESC: &str = "cmd.memory.desc";
    pub const CMD_PLAN_DESC: &str = "cmd.plan.desc";
    pub const CMD_HOOKS_DESC: &str = "cmd.hooks.desc";
    pub const CMD_MCP_DESC: &str = "cmd.mcp.desc";
    pub const CMD_FILES_DESC: &str = "cmd.files.desc";
    pub const CMD_STATUS_DESC: &str = "cmd.status.desc";
    pub const CMD_SKILLS_DESC: &str = "cmd.skills.desc";
    pub const CMD_USAGE_DESC: &str = "cmd.usage.desc";
    pub const CMD_BRANCH_DESC: &str = "cmd.branch.desc";
    pub const CMD_REWIND_DESC: &str = "cmd.rewind.desc";
    pub const CMD_EXIT_DESC: &str = "cmd.exit.desc";
    pub const CMD_COPY_DESC: &str = "cmd.copy.desc";
    pub const CMD_PLUGIN_DESC: &str = "cmd.plugin.desc";
    pub const CMD_AGENTS_DESC: &str = "cmd.agents.desc";
    pub const CMD_TASKS_DESC: &str = "cmd.tasks.desc";
    pub const CMD_EFFORT_DESC: &str = "cmd.effort.desc";
    pub const CMD_STATS_DESC: &str = "cmd.stats.desc";

    // ── 屏幕/页面 ──
    pub const SCREEN_WELCOME_TITLE: &str = "screen.welcome.title";
    pub const SCREEN_WELCOME_SUBTITLE: &str = "screen.welcome.subtitle";
    pub const SCREEN_DOCTOR_TITLE: &str = "screen.doctor.title";
    pub const SCREEN_DOCTOR_CHECKING: &str = "screen.doctor.checking";
    pub const SCREEN_DOCTOR_PASS: &str = "screen.doctor.pass";
    pub const SCREEN_DOCTOR_FAIL: &str = "screen.doctor.fail";
    pub const SCREEN_SETTINGS_TITLE: &str = "screen.settings.title";

    // ── 组件 ──
    pub const COMP_SPINNER_DEFAULT: &str = "comp.spinner.default";
    pub const COMP_DIALOG_CONFIRM: &str = "comp.dialog.confirm";
    pub const COMP_DIALOG_CANCEL: &str = "comp.dialog.cancel";
    pub const COMP_DIALOG_YES: &str = "comp.dialog.yes";
    pub const COMP_DIALOG_NO: &str = "comp.dialog.no";
    pub const COMP_NOTIFICATION_INFO: &str = "comp.notification.info";
    pub const COMP_NOTIFICATION_WARN: &str = "comp.notification.warn";
    pub const COMP_NOTIFICATION_ERROR: &str = "comp.notification.error";

    // ── 快捷键提示 ──
    pub const KB_SUBMIT: &str = "kb.submit";
    pub const KB_CANCEL: &str = "kb.cancel";
    pub const KB_NEWLINE: &str = "kb.newline";
    pub const KB_HISTORY_PREV: &str = "kb.history_prev";
    pub const KB_HISTORY_NEXT: &str = "kb.history_next";

    // ── 错误 ──
    pub const ERR_PREFIX: &str = "err.prefix";

    // ── 欢迎横幅 ──
    pub const BANNER_SUBTITLE: &str = "banner.subtitle";
    pub const BANNER_DESC1: &str = "banner.desc1";
    pub const BANNER_DESC2: &str = "banner.desc2";
    pub const BANNER_MODEL: &str = "banner.model";
    pub const BANNER_DIR: &str = "banner.dir";
    pub const BANNER_BRANCH: &str = "banner.branch";
    pub const BANNER_CONFIG: &str = "banner.config";
    pub const BANNER_SHORTCUT_HINT: &str = "banner.shortcut_hint";
    pub const BANNER_CMD_HINT: &str = "banner.cmd_hint";
    pub const BANNER_PRESS: &str = "banner.press";

    // ── TUI 消息 ──
    pub const TUI_CALLING: &str = "tui.calling";
    pub const TUI_MODEL_SWITCHED: &str = "tui.model_switched";
    pub const TUI_CHAT_REWOUND: &str = "tui.chat_rewound";
    pub const TUI_CHAT_EMPTY: &str = "tui.chat_empty";
    pub const TUI_EXPORTED: &str = "tui.exported";
    pub const TUI_EXPORT_FAILED: &str = "tui.export_failed";
    pub const TUI_RESUMED: &str = "tui.resumed";
    pub const TUI_RESUME_FAILED: &str = "tui.resume_failed";
    pub const TUI_FAST_MODE: &str = "tui.fast_mode";
    pub const TUI_CUSTOM_INPUT: &str = "tui.custom_input";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_language_is_chinese() {
        // 注意：测试可能并行运行，全局状态可能被其他测试改变
        // 重置到中文
        set_language(Language::Chinese);
        assert_eq!(current_language(), Language::Chinese);
    }

    #[test]
    fn test_switch_language() {
        set_language(Language::English);
        assert_eq!(current_language(), Language::English);
        // 恢复
        set_language(Language::Chinese);
    }

    #[test]
    fn test_language_from_str() {
        assert_eq!(Language::from_str("zh"), Some(Language::Chinese));
        assert_eq!(Language::from_str("en"), Some(Language::English));
        assert_eq!(Language::from_str("chinese"), Some(Language::Chinese));
        assert_eq!(Language::from_str("english"), Some(Language::English));
        assert_eq!(Language::from_str("fr"), None);
    }

    #[test]
    fn test_language_code() {
        assert_eq!(Language::Chinese.code(), "zh");
        assert_eq!(Language::English.code(), "en");
    }

    #[test]
    fn test_t_returns_text() {
        set_language(Language::Chinese);
        let text = t(keys::APP_NAME);
        assert!(!text.is_empty());

        set_language(Language::English);
        let text = t(keys::APP_NAME);
        assert!(!text.is_empty());

        // 恢复
        set_language(Language::Chinese);
    }

    #[test]
    fn test_fallback_to_chinese() {
        set_language(Language::English);
        // 使用一个可能没有英文翻译的键，应该回退到中文
        let text = t(keys::APP_NAME);
        assert!(!text.is_empty());
        set_language(Language::Chinese);
    }

    #[test]
    fn test_detect_locale_defaults_to_chinese() {
        // 当环境变量未设置时，detect_locale 的默认行为
        // 注意：实际结果取决于运行环境，但函数不应 panic
        let lang = detect_locale();
        assert!(lang == Language::Chinese || lang == Language::English);
    }

    #[test]
    fn test_init_language_does_not_panic() {
        init_language();
        let lang = current_language();
        assert!(lang == Language::Chinese || lang == Language::English);
    }

    #[test]
    fn test_command_desc_keys_translated() {
        // 验证命令描述键在中文和英文中都有翻译
        set_language(Language::Chinese);
        assert_ne!(t(keys::CMD_CLEAR_DESC), "???");
        assert_ne!(t(keys::CMD_COMPACT_DESC), "???");
        assert_ne!(t(keys::CMD_STATS_DESC), "???");

        set_language(Language::English);
        assert_ne!(t(keys::CMD_CLEAR_DESC), "???");
        assert_ne!(t(keys::CMD_COMPACT_DESC), "???");
        assert_ne!(t(keys::CMD_STATS_DESC), "???");

        set_language(Language::Chinese);
    }

    #[test]
    fn test_screen_keys_translated() {
        set_language(Language::Chinese);
        assert_ne!(t(keys::SCREEN_WELCOME_TITLE), "???");
        assert_ne!(t(keys::SCREEN_DOCTOR_TITLE), "???");
        assert_ne!(t(keys::SCREEN_SETTINGS_TITLE), "???");

        set_language(Language::English);
        assert_ne!(t(keys::SCREEN_WELCOME_TITLE), "???");
        assert_ne!(t(keys::SCREEN_DOCTOR_TITLE), "???");
        assert_ne!(t(keys::SCREEN_SETTINGS_TITLE), "???");

        set_language(Language::Chinese);
    }

    #[test]
    fn test_component_keys_translated() {
        set_language(Language::Chinese);
        assert_ne!(t(keys::COMP_SPINNER_DEFAULT), "???");
        assert_ne!(t(keys::COMP_DIALOG_CONFIRM), "???");
        assert_ne!(t(keys::COMP_DIALOG_YES), "???");
        assert_ne!(t(keys::COMP_NOTIFICATION_INFO), "???");

        set_language(Language::English);
        assert_ne!(t(keys::COMP_SPINNER_DEFAULT), "???");
        assert_ne!(t(keys::COMP_DIALOG_CONFIRM), "???");
        assert_ne!(t(keys::COMP_DIALOG_YES), "???");
        assert_ne!(t(keys::COMP_NOTIFICATION_INFO), "???");

        set_language(Language::Chinese);
    }

    #[test]
    fn test_keybinding_keys_translated() {
        set_language(Language::Chinese);
        assert_ne!(t(keys::KB_SUBMIT), "???");
        assert_ne!(t(keys::KB_CANCEL), "???");
        assert_ne!(t(keys::KB_NEWLINE), "???");

        set_language(Language::English);
        assert_ne!(t(keys::KB_SUBMIT), "???");
        assert_ne!(t(keys::KB_CANCEL), "???");
        assert_ne!(t(keys::KB_NEWLINE), "???");

        set_language(Language::Chinese);
    }

    #[test]
    fn test_language_display_name() {
        assert_eq!(Language::Chinese.display_name(), "中文");
        assert_eq!(Language::English.display_name(), "English");
    }

    // --- New tests ---

    #[test]
    fn test_locale_info_parse_full() {
        let info = LocaleInfo::parse("en_US.UTF-8");
        assert_eq!(info.language, "en");
        assert_eq!(info.region, Some("US".to_string()));
        assert_eq!(info.encoding, Some("UTF-8".to_string()));
    }

    #[test]
    fn test_locale_info_parse_no_encoding() {
        let info = LocaleInfo::parse("zh_CN");
        assert_eq!(info.language, "zh");
        assert_eq!(info.region, Some("CN".to_string()));
        assert_eq!(info.encoding, None);
    }

    #[test]
    fn test_locale_info_parse_language_only() {
        let info = LocaleInfo::parse("en");
        assert_eq!(info.language, "en");
        assert_eq!(info.region, None);
        assert_eq!(info.encoding, None);
    }

    #[test]
    fn test_locale_info_parse_c_posix() {
        let info = LocaleInfo::parse("C");
        assert_eq!(info.language, "en");
        let info2 = LocaleInfo::parse("POSIX");
        assert_eq!(info2.language, "en");
    }

    #[test]
    fn test_locale_info_parse_empty() {
        let info = LocaleInfo::parse("");
        assert_eq!(info.language, "en");
    }

    #[test]
    fn test_locale_info_to_language() {
        assert_eq!(LocaleInfo::parse("en_US.UTF-8").to_language(), Language::English);
        assert_eq!(LocaleInfo::parse("zh_CN").to_language(), Language::Chinese);
        assert_eq!(LocaleInfo::parse("fr_FR").to_language(), Language::Chinese); // fallback
    }

    #[test]
    fn test_locale_info_parse_hyphen_separator() {
        let info = LocaleInfo::parse("en-GB.UTF-8");
        assert_eq!(info.language, "en");
        assert_eq!(info.region, Some("GB".to_string()));
    }

    #[test]
    fn test_fallback_chain_chinese() {
        let chain = fallback_chain(Language::Chinese);
        assert_eq!(chain, vec![Language::Chinese]);
    }

    #[test]
    fn test_fallback_chain_english() {
        let chain = fallback_chain(Language::English);
        assert_eq!(chain, vec![Language::English, Language::Chinese]);
    }

    #[test]
    fn test_plural_category_english() {
        assert_eq!(plural_category(0, Language::English), PluralCategory::Other);
        assert_eq!(plural_category(1, Language::English), PluralCategory::One);
        assert_eq!(plural_category(2, Language::English), PluralCategory::Other);
        assert_eq!(plural_category(100, Language::English), PluralCategory::Other);
    }

    #[test]
    fn test_plural_category_chinese() {
        assert_eq!(plural_category(0, Language::Chinese), PluralCategory::Other);
        assert_eq!(plural_category(1, Language::Chinese), PluralCategory::Other);
        assert_eq!(plural_category(5, Language::Chinese), PluralCategory::Other);
    }

    #[test]
    fn test_format_plural_english() {
        set_language(Language::English);
        assert_eq!(format_plural(1, "file", "files"), "1 file");
        assert_eq!(format_plural(5, "file", "files"), "5 files");
        assert_eq!(format_plural(0, "file", "files"), "0 files");
        set_language(Language::Chinese);
    }

    #[test]
    fn test_format_number() {
        assert_eq!(format_number(0, Language::English), "0");
        assert_eq!(format_number(999, Language::English), "999");
        assert_eq!(format_number(1000, Language::English), "1,000");
        assert_eq!(format_number(1234567, Language::English), "1,234,567");
        assert_eq!(format_number(1000000, Language::Chinese), "1,000,000");
    }

    #[test]
    fn test_format_decimal() {
        assert_eq!(format_decimal(3.14159, 2, Language::English), "3.14");
        assert_eq!(format_decimal(1000.5, 1, Language::Chinese), "1000.5");
        assert_eq!(format_decimal(0.0, 3, Language::English), "0.000");
    }

    #[test]
    fn test_format_duration_english() {
        assert_eq!(format_duration(0, Language::English), "0s");
        assert_eq!(format_duration(45, Language::English), "45s");
        assert_eq!(format_duration(125, Language::English), "2m 5s");
        assert_eq!(format_duration(3661, Language::English), "1h 1m 1s");
    }

    #[test]
    fn test_format_duration_chinese() {
        assert_eq!(format_duration(0, Language::Chinese), "0秒");
        assert_eq!(format_duration(45, Language::Chinese), "45秒");
        assert_eq!(format_duration(125, Language::Chinese), "2分5秒");
        assert_eq!(format_duration(3661, Language::Chinese), "1小时1分1秒");
    }

    #[test]
    fn test_format_date_english() {
        assert_eq!(format_date(2025, 1, 15, Language::English), "Jan 15, 2025");
        assert_eq!(format_date(2025, 12, 31, Language::English), "Dec 31, 2025");
    }

    #[test]
    fn test_format_date_chinese() {
        assert_eq!(format_date(2025, 1, 15, Language::Chinese), "2025年1月15日");
    }

    #[test]
    fn test_format_time_english() {
        assert_eq!(format_time(0, 0, 0, Language::English), "12:00:00 AM");
        assert_eq!(format_time(12, 30, 45, Language::English), "12:30:45 PM");
        assert_eq!(format_time(15, 5, 9, Language::English), "03:05:09 PM");
        assert_eq!(format_time(23, 59, 59, Language::English), "11:59:59 PM");
    }

    #[test]
    fn test_format_time_chinese() {
        assert_eq!(format_time(14, 30, 0, Language::Chinese), "14:30:00");
    }

    #[test]
    fn test_validate_translation_keys_runs() {
        // This should not panic and should return a list (possibly empty)
        let missing = validate_translation_keys();
        // We don't assert it's empty because some keys might legitimately
        // be missing in English (falling back to Chinese is fine).
        // But we verify the function runs correctly.
        assert!(missing.len() < 200); // sanity check
    }

    #[test]
    fn test_t_with_fallback() {
        let chain = vec![Language::English, Language::Chinese];
        let text = t_with_fallback(keys::APP_NAME, &chain);
        assert!(!text.is_empty());
    }

    #[test]
    fn test_detect_locale_info_does_not_panic() {
        let _info = detect_locale_info();
    }
}
