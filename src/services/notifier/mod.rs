//! Notification service
//!
//! Sends system notifications and maintains a notification history.
//! Supports platform-native dispatch (macOS osascript, Linux notify-send),
//! notification queue with dedup, rate limiting, priority levels, and
//! sound/visual options.

use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Severity level of a notification.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum NotificationLevel {
    /// Informational
    Info,
    /// Positive result
    Success,
    /// Non-fatal warning
    Warning,
    /// Critical error
    Error,
}

impl std::fmt::Display for NotificationLevel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NotificationLevel::Info => write!(f, "INFO"),
            NotificationLevel::Success => write!(f, "SUCCESS"),
            NotificationLevel::Warning => write!(f, "WARNING"),
            NotificationLevel::Error => write!(f, "ERROR"),
        }
    }
}

impl NotificationLevel {
    /// 返回优先级数值（数值越高优先级越高）
    pub fn priority(&self) -> u8 {
        match self {
            NotificationLevel::Info => 0,
            NotificationLevel::Success => 1,
            NotificationLevel::Warning => 2,
            NotificationLevel::Error => 3,
        }
    }
}

/// 通知发送选项
#[derive(Debug, Clone)]
pub struct NotifyOptions {
    /// 是否播放声音
    pub sound: bool,
    /// 声音名称（macOS）
    pub sound_name: Option<String>,
    /// 是否显示平台原生通知
    pub native: bool,
    /// 是否在终端输出 bell
    pub terminal_bell: bool,
    /// 通知分组标识（相同 group 的通知会被归并）
    pub group: Option<String>,
}

impl Default for NotifyOptions {
    fn default() -> Self {
        Self {
            sound: false,
            sound_name: None,
            native: true,
            terminal_bell: false,
            group: None,
        }
    }
}

impl NotifyOptions {
    pub fn with_sound(mut self) -> Self {
        self.sound = true;
        self
    }

    pub fn with_sound_name(mut self, name: impl Into<String>) -> Self {
        self.sound = true;
        self.sound_name = Some(name.into());
        self
    }

    pub fn with_terminal_bell(mut self) -> Self {
        self.terminal_bell = true;
        self
    }

    pub fn with_group(mut self, group: impl Into<String>) -> Self {
        self.group = Some(group.into());
        self
    }

    pub fn native_only() -> Self {
        Self {
            native: true,
            ..Default::default()
        }
    }

    pub fn silent() -> Self {
        Self {
            sound: false,
            native: false,
            terminal_bell: false,
            group: None,
            sound_name: None,
        }
    }
}

/// A single notification.
#[derive(Debug, Clone)]
pub struct Notification {
    /// Title of the notification
    pub title: String,
    /// Body text
    pub body: String,
    /// Severity level
    pub level: NotificationLevel,
    /// When the notification was created
    pub timestamp: Instant,
    /// 通知是否已经通过平台派发
    pub dispatched: bool,
    /// 去重键
    pub dedup_key: String,
}

impl Notification {
    /// 生成去重键
    fn make_dedup_key(title: &str, body: &str, level: &NotificationLevel) -> String {
        format!("{}:{}:{}", level, title, body)
    }
}

/// 速率限制配置
#[derive(Debug, Clone)]
pub struct RateLimitConfig {
    /// 时间窗口
    pub window: Duration,
    /// 窗口内最大通知数
    pub max_count: usize,
    /// 按级别的独立限制（可选）
    pub per_level_limits: HashMap<NotificationLevel, usize>,
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        Self {
            window: Duration::from_secs(60),
            max_count: 10,
            per_level_limits: HashMap::new(),
        }
    }
}

impl RateLimitConfig {
    pub fn new(window: Duration, max_count: usize) -> Self {
        Self {
            window,
            max_count,
            per_level_limits: HashMap::new(),
        }
    }

    /// 为特定级别设置限制
    pub fn with_level_limit(mut self, level: NotificationLevel, max: usize) -> Self {
        self.per_level_limits.insert(level, max);
        self
    }
}

/// 通知队列中的条目
#[derive(Debug, Clone)]
#[allow(dead_code)]
struct QueueEntry {
    title: String,
    body: String,
    level: NotificationLevel,
    options: NotifyOptions,
    queued_at: Instant,
}

/// 平台检测结果
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Platform {
    MacOS,
    Linux,
    Other,
}

/// 通知派发结果
#[derive(Debug, Clone)]
pub struct DispatchResult {
    /// 是否成功派发
    pub success: bool,
    /// 平台
    pub platform: Platform,
    /// 错误信息（如果失败）
    pub error: Option<String>,
}

/// Service that manages sending and tracking notifications.
pub struct Notifier {
    /// History of sent notifications
    history: Vec<Notification>,
    /// Maximum history size (0 = unlimited)
    max_history: usize,
    /// 去重窗口：在此时间内相同内容的通知会被忽略
    dedup_window: Duration,
    /// 速率限制配置
    rate_limit: RateLimitConfig,
    /// 通知队列（等待派发的通知）
    queue: Vec<QueueEntry>,
    /// 最大队列长度
    max_queue_size: usize,
    /// 最低派发级别（低于此级别的通知只记录不派发）
    min_dispatch_level: NotificationLevel,
    /// 是否启用平台通知（测试时可以禁用）
    platform_enabled: bool,
}

impl Notifier {
    /// Create a new notifier with the given history limit.
    pub fn new(max_history: usize) -> Self {
        Self {
            history: Vec::new(),
            max_history,
            dedup_window: Duration::from_secs(5),
            rate_limit: RateLimitConfig::default(),
            queue: Vec::new(),
            max_queue_size: 100,
            min_dispatch_level: NotificationLevel::Info,
            platform_enabled: true,
        }
    }

    /// 设置去重窗口
    pub fn with_dedup_window(mut self, window: Duration) -> Self {
        self.dedup_window = window;
        self
    }

    /// 设置速率限制
    pub fn with_rate_limit(mut self, config: RateLimitConfig) -> Self {
        self.rate_limit = config;
        self
    }

    /// 设置最大队列长度
    pub fn with_max_queue(mut self, size: usize) -> Self {
        self.max_queue_size = size;
        self
    }

    /// 设置最低派发级别
    pub fn with_min_dispatch_level(mut self, level: NotificationLevel) -> Self {
        self.min_dispatch_level = level;
        self
    }

    /// 禁用平台通知（用于测试）
    pub fn with_platform_disabled(mut self) -> Self {
        self.platform_enabled = false;
        self
    }

    /// Send a platform notification (stub — logs to history only).
    ///
    /// In a production build this would call into platform-specific
    /// notification APIs (e.g., `notify-send`, `osascript`).
    pub fn notify(
        &mut self,
        title: impl Into<String>,
        body: impl Into<String>,
        level: NotificationLevel,
    ) {
        let title = title.into();
        let body = body.into();
        self.notify_with_options(title, body, level, NotifyOptions::default());
    }

    /// 发送通知（带选项）
    pub fn notify_with_options(
        &mut self,
        title: impl Into<String>,
        body: impl Into<String>,
        level: NotificationLevel,
        options: NotifyOptions,
    ) {
        let title = title.into();
        let body = body.into();
        let dedup_key = Notification::make_dedup_key(&title, &body, &level);

        // 去重检查
        if self.is_duplicate(&dedup_key) {
            return;
        }

        // 速率限制检查
        if self.is_rate_limited(&level) {
            // 加入队列等待
            self.enqueue(title, body, level, options);
            return;
        }

        // 派发通知
        let dispatched = self.dispatch(&title, &body, &level, &options);

        let notification = Notification {
            title,
            body,
            level,
            timestamp: Instant::now(),
            dispatched,
            dedup_key,
        };
        self.push_history(notification);
    }

    /// Send a terminal bell notification ('\x07').
    pub fn notify_terminal(&mut self, title: &str, body: &str, level: NotificationLevel) {
        // Ring the terminal bell
        print!("\x07");
        // Also record in history
        let dedup_key = Notification::make_dedup_key(title, body, &level);
        let notification = Notification {
            title: title.to_string(),
            body: body.to_string(),
            level,
            timestamp: Instant::now(),
            dispatched: true,
            dedup_key,
        };
        self.push_history(notification);
    }

    /// 派发通知到平台
    fn dispatch(
        &self,
        title: &str,
        body: &str,
        level: &NotificationLevel,
        options: &NotifyOptions,
    ) -> bool {
        if !self.platform_enabled {
            return false;
        }

        // 低于最低派发级别的不派发
        if level.priority() < self.min_dispatch_level.priority() {
            return false;
        }

        if options.terminal_bell {
            print!("\x07");
        }

        if options.native {
            let result = Self::dispatch_platform(title, body, options);
            return result.success;
        }

        false
    }

    /// 平台原生通知派发
    pub fn dispatch_platform(
        title: &str,
        body: &str,
        options: &NotifyOptions,
    ) -> DispatchResult {
        let platform = Self::detect_platform();

        match platform {
            Platform::MacOS => Self::dispatch_macos(title, body, options),
            Platform::Linux => Self::dispatch_linux(title, body, options),
            Platform::Other => DispatchResult {
                success: false,
                platform: Platform::Other,
                error: Some("Unsupported platform".into()),
            },
        }
    }

    /// 检测当前平台
    pub fn detect_platform() -> Platform {
        if cfg!(target_os = "macos") {
            Platform::MacOS
        } else if cfg!(target_os = "linux") {
            Platform::Linux
        } else {
            Platform::Other
        }
    }

    /// macOS 通知：使用 osascript
    fn dispatch_macos(title: &str, body: &str, options: &NotifyOptions) -> DispatchResult {
        let mut script = format!(
            "display notification \"{}\" with title \"{}\"",
            Self::escape_applescript(body),
            Self::escape_applescript(title),
        );

        if options.sound {
            let sound = options
                .sound_name
                .as_deref()
                .unwrap_or("default");
            script.push_str(&format!(" sound name \"{}\"", sound));
        }

        match std::process::Command::new("osascript")
            .args(["-e", &script])
            .output()
        {
            Ok(output) if output.status.success() => DispatchResult {
                success: true,
                platform: Platform::MacOS,
                error: None,
            },
            Ok(output) => {
                let stderr = String::from_utf8_lossy(&output.stderr);
                DispatchResult {
                    success: false,
                    platform: Platform::MacOS,
                    error: Some(format!("osascript failed: {}", stderr.trim())),
                }
            }
            Err(e) => DispatchResult {
                success: false,
                platform: Platform::MacOS,
                error: Some(format!("osascript not available: {}", e)),
            },
        }
    }

    /// Linux 通知：使用 notify-send
    fn dispatch_linux(title: &str, body: &str, options: &NotifyOptions) -> DispatchResult {
        let mut cmd = std::process::Command::new("notify-send");
        cmd.arg(title).arg(body);

        // 添加分组 hint
        if let Some(ref group) = options.group {
            cmd.arg("--hint")
                .arg(format!("string:x-canonical-private-synchronous:{}", group));
        }

        match cmd.output() {
            Ok(output) if output.status.success() => DispatchResult {
                success: true,
                platform: Platform::Linux,
                error: None,
            },
            Ok(output) => {
                let stderr = String::from_utf8_lossy(&output.stderr);
                DispatchResult {
                    success: false,
                    platform: Platform::Linux,
                    error: Some(format!("notify-send failed: {}", stderr.trim())),
                }
            }
            Err(e) => DispatchResult {
                success: false,
                platform: Platform::Linux,
                error: Some(format!("notify-send not available: {}", e)),
            },
        }
    }

    /// AppleScript 字符串转义
    fn escape_applescript(s: &str) -> String {
        s.replace('\\', "\\\\").replace('"', "\\\"")
    }

    /// 去重检查：在 dedup_window 内是否有相同 key 的通知
    fn is_duplicate(&self, dedup_key: &str) -> bool {
        let now = Instant::now();
        self.history.iter().rev().any(|n| {
            n.dedup_key == dedup_key
                && now.duration_since(n.timestamp) < self.dedup_window
        })
    }

    /// 速率限制检查
    fn is_rate_limited(&self, level: &NotificationLevel) -> bool {
        let now = Instant::now();

        // 全局限制
        let recent_count = self
            .history
            .iter()
            .rev()
            .take_while(|n| now.duration_since(n.timestamp) < self.rate_limit.window)
            .count();

        if recent_count >= self.rate_limit.max_count {
            return true;
        }

        // 按级别限制
        if let Some(&max) = self.rate_limit.per_level_limits.get(level) {
            let level_count = self
                .history
                .iter()
                .rev()
                .take_while(|n| now.duration_since(n.timestamp) < self.rate_limit.window)
                .filter(|n| &n.level == level)
                .count();
            if level_count >= max {
                return true;
            }
        }

        false
    }

    /// 将通知加入队列
    fn enqueue(
        &mut self,
        title: String,
        body: String,
        level: NotificationLevel,
        options: NotifyOptions,
    ) {
        if self.queue.len() >= self.max_queue_size {
            // 移除最旧的低优先级通知
            if let Some(pos) = self
                .queue
                .iter()
                .enumerate()
                .min_by_key(|(_, e)| e.level.priority())
                .map(|(i, _)| i)
            {
                self.queue.remove(pos);
            }
        }
        self.queue.push(QueueEntry {
            title,
            body,
            level,
            options,
            queued_at: Instant::now(),
        });
    }

    /// 处理队列中待派发的通知
    pub fn flush_queue(&mut self) {
        let queue = std::mem::take(&mut self.queue);
        for entry in queue {
            if !self.is_rate_limited(&entry.level) {
                let dispatched = self.dispatch(&entry.title, &entry.body, &entry.level, &entry.options);
                let dedup_key =
                    Notification::make_dedup_key(&entry.title, &entry.body, &entry.level);
                let notification = Notification {
                    title: entry.title,
                    body: entry.body,
                    level: entry.level,
                    timestamp: Instant::now(),
                    dispatched,
                    dedup_key,
                };
                self.push_history(notification);
            } else {
                // 仍然受限，放回队列
                self.queue.push(entry);
            }
        }
    }

    /// 获取队列长度
    pub fn queue_len(&self) -> usize {
        self.queue.len()
    }

    /// 清空队列
    pub fn clear_queue(&mut self) {
        self.queue.clear();
    }

    /// Return a reference to the notification history.
    pub fn history(&self) -> &[Notification] {
        &self.history
    }

    /// 获取指定级别的通知历史
    pub fn history_by_level(&self, level: &NotificationLevel) -> Vec<&Notification> {
        self.history.iter().filter(|n| &n.level == level).collect()
    }

    /// 获取已派发的通知
    pub fn dispatched_history(&self) -> Vec<&Notification> {
        self.history.iter().filter(|n| n.dispatched).collect()
    }

    /// Clear all notification history.
    pub fn clear_history(&mut self) {
        self.history.clear();
    }

    /// Push a notification into history, respecting the max size.
    fn push_history(&mut self, notification: Notification) {
        self.history.push(notification);
        if self.max_history > 0 && self.history.len() > self.max_history {
            self.history.remove(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_notify_adds_to_history() {
        let mut notifier = Notifier::new(100);
        notifier.notify("Title", "Body", NotificationLevel::Info);
        assert_eq!(notifier.history().len(), 1);
        assert_eq!(notifier.history()[0].title, "Title");
        assert_eq!(notifier.history()[0].level, NotificationLevel::Info);
    }

    #[test]
    fn test_clear_history() {
        let mut notifier = Notifier::new(100);
        notifier.notify("A", "B", NotificationLevel::Success);
        notifier.notify("C", "D", NotificationLevel::Warning);
        assert_eq!(notifier.history().len(), 2);
        notifier.clear_history();
        assert!(notifier.history().is_empty());
    }

    #[test]
    fn test_max_history_eviction() {
        let mut notifier = Notifier::new(2);
        notifier.notify("A", "", NotificationLevel::Info);
        notifier.notify("B", "", NotificationLevel::Info);
        notifier.notify("C", "", NotificationLevel::Info);
        assert_eq!(notifier.history().len(), 2);
        assert_eq!(notifier.history()[0].title, "B");
        assert_eq!(notifier.history()[1].title, "C");
    }

    #[test]
    fn test_notification_level_display() {
        assert_eq!(NotificationLevel::Info.to_string(), "INFO");
        assert_eq!(NotificationLevel::Success.to_string(), "SUCCESS");
        assert_eq!(NotificationLevel::Warning.to_string(), "WARNING");
        assert_eq!(NotificationLevel::Error.to_string(), "ERROR");
    }

    #[test]
    fn test_notify_terminal_records_history() {
        let mut notifier = Notifier::new(100);
        notifier.notify_terminal("Alert", "Something happened", NotificationLevel::Error);
        assert_eq!(notifier.history().len(), 1);
        assert_eq!(notifier.history()[0].level, NotificationLevel::Error);
    }

    // --- 新增测试 ---

    #[test]
    fn test_notification_level_priority() {
        assert!(NotificationLevel::Error.priority() > NotificationLevel::Warning.priority());
        assert!(NotificationLevel::Warning.priority() > NotificationLevel::Success.priority());
        assert!(NotificationLevel::Success.priority() > NotificationLevel::Info.priority());
    }

    #[test]
    fn test_dedup_window() {
        let mut notifier = Notifier::new(100)
            .with_dedup_window(Duration::from_secs(60));
        notifier.notify("Same", "Content", NotificationLevel::Info);
        notifier.notify("Same", "Content", NotificationLevel::Info);
        // 第二条应该被去重
        assert_eq!(notifier.history().len(), 1);
    }

    #[test]
    fn test_dedup_different_content() {
        let mut notifier = Notifier::new(100)
            .with_dedup_window(Duration::from_secs(60));
        notifier.notify("Title", "Body1", NotificationLevel::Info);
        notifier.notify("Title", "Body2", NotificationLevel::Info);
        // 内容不同，不应去重
        assert_eq!(notifier.history().len(), 2);
    }

    #[test]
    fn test_rate_limiting() {
        let mut notifier = Notifier::new(100)
            .with_rate_limit(RateLimitConfig::new(Duration::from_secs(60), 2))
            .with_platform_disabled();

        notifier.notify("A", "1", NotificationLevel::Info);
        notifier.notify("B", "2", NotificationLevel::Info);
        notifier.notify("C", "3", NotificationLevel::Info);
        // 前两条进入 history，第三条被限流进入队列
        assert_eq!(notifier.history().len(), 2);
        assert_eq!(notifier.queue_len(), 1);
    }

    #[test]
    fn test_per_level_rate_limit() {
        let config = RateLimitConfig::new(Duration::from_secs(60), 100)
            .with_level_limit(NotificationLevel::Info, 1);
        let mut notifier = Notifier::new(100)
            .with_rate_limit(config)
            .with_platform_disabled();

        notifier.notify("A", "1", NotificationLevel::Info);
        notifier.notify("B", "2", NotificationLevel::Info);
        // 第二条 Info 被限流
        assert_eq!(notifier.history().len(), 1);
        assert_eq!(notifier.queue_len(), 1);

        // Warning 不受 Info 限制
        notifier.notify("C", "3", NotificationLevel::Warning);
        assert_eq!(notifier.history().len(), 2);
    }

    #[test]
    fn test_notify_with_options_silent() {
        let mut notifier = Notifier::new(100).with_platform_disabled();
        notifier.notify_with_options("Test", "Body", NotificationLevel::Info, NotifyOptions::silent());
        assert_eq!(notifier.history().len(), 1);
        assert!(!notifier.history()[0].dispatched);
    }

    #[test]
    fn test_min_dispatch_level() {
        let mut notifier = Notifier::new(100)
            .with_min_dispatch_level(NotificationLevel::Warning)
            .with_platform_disabled();
        notifier.notify("Info", "low priority", NotificationLevel::Info);
        assert_eq!(notifier.history().len(), 1);
        // Info 低于 Warning，不应被派发
        assert!(!notifier.history()[0].dispatched);
    }

    #[test]
    fn test_queue_management() {
        let mut notifier = Notifier::new(100)
            .with_max_queue(2)
            .with_rate_limit(RateLimitConfig::new(Duration::from_secs(60), 0))
            .with_platform_disabled();

        // 所有通知被限流进队列
        notifier.notify("A", "1", NotificationLevel::Info);
        notifier.notify("B", "2", NotificationLevel::Warning);
        notifier.notify("C", "3", NotificationLevel::Error);
        // 队列最大为 2，最低优先级的会被移除
        assert_eq!(notifier.queue_len(), 2);
    }

    #[test]
    fn test_clear_queue() {
        let mut notifier = Notifier::new(100)
            .with_rate_limit(RateLimitConfig::new(Duration::from_secs(60), 0));
        notifier.notify("A", "1", NotificationLevel::Info);
        assert!(notifier.queue_len() > 0);
        notifier.clear_queue();
        assert_eq!(notifier.queue_len(), 0);
    }

    #[test]
    fn test_history_by_level() {
        let mut notifier = Notifier::new(100);
        notifier.notify("A", "1", NotificationLevel::Info);
        notifier.notify("B", "2", NotificationLevel::Error);
        notifier.notify("C", "3", NotificationLevel::Info);
        let info_history = notifier.history_by_level(&NotificationLevel::Info);
        assert_eq!(info_history.len(), 2);
        let error_history = notifier.history_by_level(&NotificationLevel::Error);
        assert_eq!(error_history.len(), 1);
    }

    #[test]
    fn test_dispatched_history() {
        let mut notifier = Notifier::new(100).with_platform_disabled();
        notifier.notify("A", "1", NotificationLevel::Info);
        // platform_enabled = false 时 dispatched 应该为 false
        assert!(notifier.dispatched_history().is_empty());
    }

    #[test]
    fn test_escape_applescript() {
        assert_eq!(Notifier::escape_applescript(r#"say "hello""#), r#"say \"hello\""#);
        assert_eq!(Notifier::escape_applescript(r"back\slash"), r"back\\slash");
    }

    #[test]
    fn test_detect_platform() {
        let platform = Notifier::detect_platform();
        if cfg!(target_os = "macos") {
            assert_eq!(platform, Platform::MacOS);
        } else if cfg!(target_os = "linux") {
            assert_eq!(platform, Platform::Linux);
        } else {
            assert_eq!(platform, Platform::Other);
        }
    }

    #[test]
    fn test_notify_options_builder() {
        let opts = NotifyOptions::default()
            .with_sound()
            .with_sound_name("Ping")
            .with_terminal_bell()
            .with_group("build");
        assert!(opts.sound);
        assert_eq!(opts.sound_name.as_deref(), Some("Ping"));
        assert!(opts.terminal_bell);
        assert_eq!(opts.group.as_deref(), Some("build"));
    }

    #[test]
    fn test_dedup_key_generation() {
        let key1 = Notification::make_dedup_key("title", "body", &NotificationLevel::Info);
        let key2 = Notification::make_dedup_key("title", "body", &NotificationLevel::Info);
        let key3 = Notification::make_dedup_key("title", "body", &NotificationLevel::Error);
        assert_eq!(key1, key2);
        assert_ne!(key1, key3);
    }

    #[test]
    fn test_rate_limit_config_default() {
        let config = RateLimitConfig::default();
        assert_eq!(config.window, Duration::from_secs(60));
        assert_eq!(config.max_count, 10);
        assert!(config.per_level_limits.is_empty());
    }
}
