//! 分析事件
//!
//! 定义分析事件类型和本地文件事件记录器。

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tracing;

/// 分析事件
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalyticsEvent {
    /// 事件类型
    pub event_type: EventType,
    /// 时间戳 (ISO 8601)
    pub timestamp: String,
    /// 会话 ID
    pub session_id: String,
    /// 附加数据
    pub data: serde_json::Value,
}

impl AnalyticsEvent {
    /// 创建新事件
    pub fn new(event_type: EventType, session_id: String) -> Self {
        Self {
            event_type,
            timestamp: chrono::Utc::now().to_rfc3339(),
            session_id,
            data: serde_json::Value::Null,
        }
    }

    /// 带附加数据创建事件
    pub fn with_data(
        event_type: EventType,
        session_id: String,
        data: serde_json::Value,
    ) -> Self {
        Self {
            event_type,
            timestamp: chrono::Utc::now().to_rfc3339(),
            session_id,
            data,
        }
    }
}

/// 事件类型
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum EventType {
    /// 会话开始
    SessionStart,
    /// 会话结束
    SessionEnd,
    /// 工具使用
    ToolUse { name: String },
    /// 模型切换
    ModelSwitch { from: String, to: String },
    /// 错误
    Error { kind: String },
    /// 压缩触发
    CompactTriggered,
    /// 记忆创建
    MemoryCreated,
    /// 命令执行
    CommandExecuted { name: String },
}

impl std::fmt::Display for EventType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EventType::SessionStart => write!(f, "session_start"),
            EventType::SessionEnd => write!(f, "session_end"),
            EventType::ToolUse { name } => write!(f, "tool_use:{}", name),
            EventType::ModelSwitch { from, to } => {
                write!(f, "model_switch:{}>{}", from, to)
            }
            EventType::Error { kind } => write!(f, "error:{}", kind),
            EventType::CompactTriggered => write!(f, "compact_triggered"),
            EventType::MemoryCreated => write!(f, "memory_created"),
            EventType::CommandExecuted { name } => write!(f, "command:{}", name),
        }
    }
}

/// 事件记录器（本地文件）
///
/// 将事件以 JSON Lines 格式追加写入日志文件。
pub struct EventLogger {
    /// 日志文件路径
    log_path: PathBuf,
}

impl EventLogger {
    /// 创建新的事件记录器
    ///
    /// # 参数
    /// - `log_dir`: 日志文件所在目录
    pub fn new(log_dir: PathBuf) -> Self {
        Self {
            log_path: log_dir.join("events.jsonl"),
        }
    }

    /// 获取日志文件路径
    pub fn log_path(&self) -> &PathBuf {
        &self.log_path
    }

    /// 记录事件
    pub fn log(&self, event: AnalyticsEvent) -> anyhow::Result<()> {
        use std::io::Write;

        // 确保目录存在
        if let Some(parent) = self.log_path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let line = serde_json::to_string(&event)?;
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.log_path)?;
        writeln!(file, "{}", line)?;

        tracing::trace!(event_type = %event.event_type, "事件已记录");
        Ok(())
    }

    /// 读取最近的事件
    pub fn recent_events(&self, count: usize) -> anyhow::Result<Vec<AnalyticsEvent>> {
        if !self.log_path.exists() {
            return Ok(Vec::new());
        }

        let content = std::fs::read_to_string(&self.log_path)?;
        let events: Vec<AnalyticsEvent> = content
            .lines()
            .rev()
            .take(count)
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect();

        Ok(events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_event_creation() {
        let event = AnalyticsEvent::new(EventType::SessionStart, "sess-1".into());
        assert_eq!(event.session_id, "sess-1");
        assert!(!event.timestamp.is_empty());
    }

    #[test]
    fn test_event_with_data() {
        let event = AnalyticsEvent::with_data(
            EventType::ToolUse {
                name: "bash".into(),
            },
            "sess-1".into(),
            json!({"command": "ls"}),
        );
        assert_eq!(event.data, json!({"command": "ls"}));
    }

    #[test]
    fn test_event_type_display() {
        assert_eq!(EventType::SessionStart.to_string(), "session_start");
        assert_eq!(
            EventType::ToolUse {
                name: "read".into()
            }
            .to_string(),
            "tool_use:read"
        );
        assert_eq!(
            EventType::ModelSwitch {
                from: "haiku".into(),
                to: "sonnet".into()
            }
            .to_string(),
            "model_switch:haiku>sonnet"
        );
    }

    #[test]
    fn test_event_serialization() {
        let event = AnalyticsEvent::new(EventType::CompactTriggered, "sess-1".into());
        let json = serde_json::to_string(&event).unwrap();
        let deserialized: AnalyticsEvent = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized.session_id, "sess-1");
    }

    #[test]
    fn test_log_and_read() {
        let dir = tempfile::tempdir().unwrap();
        let logger = EventLogger::new(dir.path().to_path_buf());

        logger
            .log(AnalyticsEvent::new(
                EventType::SessionStart,
                "s1".into(),
            ))
            .unwrap();
        logger
            .log(AnalyticsEvent::new(
                EventType::ToolUse {
                    name: "bash".into(),
                },
                "s1".into(),
            ))
            .unwrap();
        logger
            .log(AnalyticsEvent::new(EventType::SessionEnd, "s1".into()))
            .unwrap();

        let events = logger.recent_events(2).unwrap();
        assert_eq!(events.len(), 2);
    }

    #[test]
    fn test_recent_events_empty() {
        let dir = tempfile::tempdir().unwrap();
        let logger = EventLogger::new(dir.path().to_path_buf());
        let events = logger.recent_events(10).unwrap();
        assert!(events.is_empty());
    }
}
