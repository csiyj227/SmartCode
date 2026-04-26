/// SmartCode 统一错误类型
///
/// 所有模块共用的错误枚举，使用 thiserror 自动实现
/// `std::error::Error` 和 `Display`。
#[derive(thiserror::Error, Debug)]
pub enum SmartCodeError {
    /// LLM API 调用或响应解析错误
    #[error("LLM 错误: {0}")]
    Llm(String),

    /// 工具执行失败
    #[error("工具错误 [{tool}]: {message}")]
    Tool {
        tool: String,
        message: String,
    },

    /// 权限被拒绝
    #[error("权限被拒绝: {0}")]
    PermissionDenied(String),

    /// 配置加载或解析错误
    #[error("配置错误: {0}")]
    Config(String),

    /// 会话持久化错误
    #[error("会话错误: {0}")]
    Session(String),

    /// MCP 通信错误
    #[error("MCP 错误 [{server}]: {message}")]
    Mcp {
        server: String,
        message: String,
    },

    /// Hook 执行错误
    #[error("Hook 错误 [{event}]: {message}")]
    Hook {
        event: String,
        message: String,
    },

    /// 预算超限
    #[error("预算超限: 已花费 ${spent:.4} / 预算 ${budget:.4}")]
    BudgetExceeded {
        spent: f64,
        budget: f64,
    },

    /// 状态管理错误
    #[error("状态错误: {0}")]
    State(String),

    /// 校验错误
    #[error("校验错误: {0}")]
    Validation(String),

    /// 命令执行错误
    #[error("命令错误 [{command}]: {message}")]
    Command {
        command: String,
        message: String,
    },

    /// 迁移错误
    #[error("迁移错误: {0}")]
    Migration(String),

    /// 文件 IO 错误
    #[error("IO 错误: {0}")]
    Io(#[from] std::io::Error),

    /// JSON 序列化/反序列化错误
    #[error("JSON 错误: {0}")]
    Json(#[from] serde_json::Error),

    /// 通用错误（其他未分类的错误）
    #[error("{0}")]
    Other(String),
}

/// 便捷转换：从字符串创建
impl From<String> for SmartCodeError {
    fn from(s: String) -> Self {
        Self::Other(s)
    }
}

/// 便捷转换：从 &str 创建
impl From<&str> for SmartCodeError {
    fn from(s: &str) -> Self {
        Self::Other(s.to_string())
    }
}

/// 便捷转换：从 anyhow::Error 创建
impl From<anyhow::Error> for SmartCodeError {
    fn from(e: anyhow::Error) -> Self {
        Self::Other(e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_llm_error_display() {
        let e = SmartCodeError::Llm("rate limited".into());
        assert_eq!(e.to_string(), "LLM 错误: rate limited");
    }

    #[test]
    fn test_tool_error_display() {
        let e = SmartCodeError::Tool {
            tool: "Bash".into(),
            message: "command failed".into(),
        };
        assert_eq!(e.to_string(), "工具错误 [Bash]: command failed");
    }

    #[test]
    fn test_permission_denied_display() {
        let e = SmartCodeError::PermissionDenied("rm -rf /".into());
        assert!(e.to_string().contains("rm -rf /"));
    }

    #[test]
    fn test_config_error_display() {
        let e = SmartCodeError::Config("invalid JSON".into());
        assert!(e.to_string().contains("invalid JSON"));
    }

    #[test]
    fn test_mcp_error_display() {
        let e = SmartCodeError::Mcp {
            server: "my-server".into(),
            message: "timeout".into(),
        };
        assert_eq!(e.to_string(), "MCP 错误 [my-server]: timeout");
    }

    #[test]
    fn test_hook_error_display() {
        let e = SmartCodeError::Hook {
            event: "before_tool_call".into(),
            message: "hook crashed".into(),
        };
        assert!(e.to_string().contains("before_tool_call"));
    }

    #[test]
    fn test_from_string() {
        let e: SmartCodeError = "something went wrong".to_string().into();
        assert_eq!(e.to_string(), "something went wrong");
    }

    #[test]
    fn test_from_str() {
        let e: SmartCodeError = "oops".into();
        assert_eq!(e.to_string(), "oops");
    }

    #[test]
    fn test_from_io_error() {
        let io_err = std::io::Error::new(std::io::ErrorKind::NotFound, "file missing");
        let e: SmartCodeError = io_err.into();
        assert!(e.to_string().contains("file missing"));
    }

    #[test]
    fn test_from_json_error() {
        let json_err = serde_json::from_str::<serde_json::Value>("{{bad}").unwrap_err();
        let e: SmartCodeError = json_err.into();
        assert!(e.to_string().contains("JSON"));
    }

    #[test]
    fn test_session_error_display() {
        let e = SmartCodeError::Session("corrupt file".into());
        assert!(e.to_string().contains("corrupt file"));
    }

    #[test]
    fn test_other_error_display() {
        let e = SmartCodeError::Other("misc".into());
        assert_eq!(e.to_string(), "misc");
    }

    #[test]
    fn test_budget_exceeded_display() {
        let e = SmartCodeError::BudgetExceeded {
            spent: 12.3456,
            budget: 10.0,
        };
        let msg = e.to_string();
        assert!(msg.contains("预算超限"));
        assert!(msg.contains("$12.3456"));
        assert!(msg.contains("$10.0000"));
    }

    #[test]
    fn test_state_error_display() {
        let e = SmartCodeError::State("invalid transition".into());
        assert_eq!(e.to_string(), "状态错误: invalid transition");
    }

    #[test]
    fn test_validation_error_display() {
        let e = SmartCodeError::Validation("missing field 'name'".into());
        assert_eq!(e.to_string(), "校验错误: missing field 'name'");
    }

    #[test]
    fn test_command_error_display() {
        let e = SmartCodeError::Command {
            command: "git status".into(),
            message: "not a git repo".into(),
        };
        assert_eq!(e.to_string(), "命令错误 [git status]: not a git repo");
    }

    #[test]
    fn test_migration_error_display() {
        let e = SmartCodeError::Migration("schema v2 incompatible".into());
        assert_eq!(e.to_string(), "迁移错误: schema v2 incompatible");
    }
}
