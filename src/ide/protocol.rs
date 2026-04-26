//! IDE ↔ SmartCode 通信协议
//!
//! 定义 JSON 消息格式，支持双向通信。
//!
//! 对标 CC: `hooks/useIDEIntegration.tsx`

use serde::{Deserialize, Serialize};

/// 协议版本
pub const PROTOCOL_VERSION: &str = "1.0";

/// 消息方向
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MessageDirection {
    /// IDE → SmartCode
    ToSmartCode,
    /// SmartCode → IDE
    ToIDE,
}

/// IDE → SmartCode 的消息类型
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum IdeToSmartCodeMessage {
    /// IDE 连接握手
    #[serde(rename = "handshake")]
    Handshake {
        ide_name: String,
        ide_version: String,
        protocol_version: String,
        capabilities: Vec<String>,
    },

    /// 发送选中的文本
    #[serde(rename = "selection")]
    Selection {
        file_path: String,
        start_line: u32,
        end_line: u32,
        text: String,
        language: Option<String>,
    },

    /// @ mention 引用
    #[serde(rename = "at_mention")]
    AtMention {
        mention_type: AtMentionType,
        value: String,
        context: Option<String>,
    },

    /// 文件变更通知
    #[serde(rename = "file_change")]
    FileChange {
        file_path: String,
        change_type: FileChangeType,
    },

    /// 诊断信息（错误/警告）
    #[serde(rename = "diagnostics")]
    Diagnostics {
        file_path: String,
        diagnostics: Vec<Diagnostic>,
    },

    /// 心跳
    #[serde(rename = "ping")]
    Ping { timestamp: u64 },

    /// 命令请求
    #[serde(rename = "command")]
    Command {
        command: String,
        args: Option<serde_json::Value>,
    },

    /// 断开连接
    #[serde(rename = "disconnect")]
    Disconnect { reason: Option<String> },
}

/// SmartCode → IDE 的消息类型
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum SmartCodeToIdeMessage {
    /// 握手确认
    #[serde(rename = "handshake_ack")]
    HandshakeAck {
        smartcode_version: String,
        session_id: String,
    },

    /// 应用 diff
    #[serde(rename = "apply_diff")]
    ApplyDiff {
        file_path: String,
        diff: String,
        /// 是否在 IDE 中打开 diff 视图
        show_diff_view: bool,
    },

    /// 打开文件
    #[serde(rename = "open_file")]
    OpenFile {
        file_path: String,
        line: Option<u32>,
        column: Option<u32>,
    },

    /// 状态更新
    #[serde(rename = "status")]
    Status {
        state: SmartCodeState,
        message: Option<String>,
    },

    /// 心跳回复
    #[serde(rename = "pong")]
    Pong { timestamp: u64 },

    /// 请求选择内容
    #[serde(rename = "request_selection")]
    RequestSelection,

    /// 高亮文件范围
    #[serde(rename = "highlight")]
    Highlight {
        file_path: String,
        ranges: Vec<TextRange>,
    },

    /// 显示通知
    #[serde(rename = "notification")]
    Notification {
        level: NotificationLevel,
        message: String,
    },
}

/// @ mention 类型
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AtMentionType {
    File,
    Symbol,
    Selection,
    Directory,
}

/// 文件变更类型
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileChangeType {
    Created,
    Modified,
    Deleted,
    Renamed,
}

/// 诊断信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Diagnostic {
    pub line: u32,
    pub column: u32,
    pub severity: DiagnosticSeverity,
    pub message: String,
    pub source: Option<String>,
    pub code: Option<String>,
}

/// 诊断级别
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticSeverity {
    Error,
    Warning,
    Info,
    Hint,
}

/// SmartCode 状态
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SmartCodeState {
    Idle,
    Thinking,
    Executing,
    WaitingForInput,
    Error,
}

/// 文本范围
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextRange {
    pub start_line: u32,
    pub start_column: u32,
    pub end_line: u32,
    pub end_column: u32,
}

/// 通知级别
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationLevel {
    Info,
    Warning,
    Error,
}

/// 消息信封（带序列号和时间戳）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageEnvelope<T: Serialize> {
    pub seq: u64,
    pub timestamp: u64,
    pub payload: T,
}

impl<T: Serialize> MessageEnvelope<T> {
    pub fn new(seq: u64, payload: T) -> Self {
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        Self {
            seq,
            timestamp,
            payload,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_handshake_serialization() {
        let msg = IdeToSmartCodeMessage::Handshake {
            ide_name: "VS Code".to_string(),
            ide_version: "1.90.0".to_string(),
            protocol_version: PROTOCOL_VERSION.to_string(),
            capabilities: vec!["selection".to_string(), "diff".to_string()],
        };
        let json = serde_json::to_string(&msg).unwrap();
        assert!(json.contains("handshake"));
        assert!(json.contains("VS Code"));
    }

    #[test]
    fn test_selection_message() {
        let msg = IdeToSmartCodeMessage::Selection {
            file_path: "/src/main.rs".to_string(),
            start_line: 10,
            end_line: 20,
            text: "fn main() {}".to_string(),
            language: Some("rust".to_string()),
        };
        let json = serde_json::to_string(&msg).unwrap();
        let parsed: IdeToSmartCodeMessage = serde_json::from_str(&json).unwrap();
        match parsed {
            IdeToSmartCodeMessage::Selection { start_line, .. } => {
                assert_eq!(start_line, 10);
            }
            _ => panic!("Wrong variant"),
        }
    }

    #[test]
    fn test_apply_diff_message() {
        let msg = SmartCodeToIdeMessage::ApplyDiff {
            file_path: "/src/lib.rs".to_string(),
            diff: "--- a/src/lib.rs\n+++ b/src/lib.rs\n".to_string(),
            show_diff_view: true,
        };
        let json = serde_json::to_string(&msg).unwrap();
        assert!(json.contains("apply_diff"));
    }

    #[test]
    fn test_message_envelope() {
        let envelope = MessageEnvelope::new(
            1,
            SmartCodeToIdeMessage::Pong { timestamp: 12345 },
        );
        assert_eq!(envelope.seq, 1);
        assert!(envelope.timestamp > 0);
    }

    #[test]
    fn test_at_mention_types() {
        let json = serde_json::to_string(&AtMentionType::File).unwrap();
        assert_eq!(json, "\"file\"");
    }
}
