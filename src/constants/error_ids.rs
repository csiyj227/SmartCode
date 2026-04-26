//! 结构化错误标识符
//!
//! 统一的错误 ID 常量，用于错误分类、日志记录和用户提示。

/// API 速率限制
pub const ERR_RATE_LIMITED: &str = "rate_limited";
/// 服务端过载
pub const ERR_OVERLOADED: &str = "overloaded";
/// 上下文超出长度限制
pub const ERR_CONTEXT_TOO_LONG: &str = "context_too_long";
/// 认证失败
pub const ERR_AUTH_FAILED: &str = "auth_failed";
/// 预算超限
pub const ERR_BUDGET_EXCEEDED: &str = "budget_exceeded";
/// 工具执行失败
pub const ERR_TOOL_FAILED: &str = "tool_failed";
/// 权限拒绝
pub const ERR_PERMISSION_DENIED: &str = "permission_denied";
/// 钩子阻止操作
pub const ERR_HOOK_BLOCKED: &str = "hook_blocked";
/// MCP 调用失败
pub const ERR_MCP_FAILED: &str = "mcp_failed";
/// 会话数据损坏
pub const ERR_SESSION_CORRUPT: &str = "session_corrupt";
/// 配置文件无效
pub const ERR_CONFIG_INVALID: &str = "config_invalid";
/// 网络错误
pub const ERR_NETWORK: &str = "network_error";
/// 操作超时
pub const ERR_TIMEOUT: &str = "timeout";
/// 操作已取消
pub const ERR_CANCELLED: &str = "cancelled";
/// 文件过大
pub const ERR_FILE_TOO_LARGE: &str = "file_too_large";
/// 不支持的格式
pub const ERR_UNSUPPORTED_FORMAT: &str = "unsupported_format";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_error_ids_are_snake_case() {
        let ids = [
            ERR_RATE_LIMITED, ERR_OVERLOADED, ERR_CONTEXT_TOO_LONG,
            ERR_AUTH_FAILED, ERR_BUDGET_EXCEEDED, ERR_TOOL_FAILED,
            ERR_PERMISSION_DENIED, ERR_HOOK_BLOCKED, ERR_MCP_FAILED,
            ERR_SESSION_CORRUPT, ERR_CONFIG_INVALID, ERR_NETWORK,
            ERR_TIMEOUT, ERR_CANCELLED, ERR_FILE_TOO_LARGE,
            ERR_UNSUPPORTED_FORMAT,
        ];
        for id in ids {
            assert!(!id.is_empty());
            // 确保是 snake_case（只包含小写字母和下划线）
            assert!(
                id.chars().all(|c| c.is_ascii_lowercase() || c == '_'),
                "Error ID '{}' is not snake_case",
                id
            );
        }
    }

    #[test]
    fn test_error_ids_unique() {
        let ids = vec![
            ERR_RATE_LIMITED, ERR_OVERLOADED, ERR_CONTEXT_TOO_LONG,
            ERR_AUTH_FAILED, ERR_BUDGET_EXCEEDED, ERR_TOOL_FAILED,
            ERR_PERMISSION_DENIED, ERR_HOOK_BLOCKED, ERR_MCP_FAILED,
            ERR_SESSION_CORRUPT, ERR_CONFIG_INVALID, ERR_NETWORK,
            ERR_TIMEOUT, ERR_CANCELLED, ERR_FILE_TOO_LARGE,
            ERR_UNSUPPORTED_FORMAT,
        ];
        let mut unique = ids.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(ids.len(), unique.len(), "Duplicate error IDs found");
    }

    #[test]
    fn test_specific_error_values() {
        assert_eq!(ERR_RATE_LIMITED, "rate_limited");
        assert_eq!(ERR_NETWORK, "network_error");
        assert_eq!(ERR_TIMEOUT, "timeout");
    }
}
