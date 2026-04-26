//! 系统限制与默认值
//!
//! 定义 SmartCode 运行时的各项上限和默认配置值。

/// 最大文件大小（10 MB）
pub const MAX_FILE_SIZE: usize = 10 * 1024 * 1024;

/// 最大输出长度（100 KB）
pub const MAX_OUTPUT_LENGTH: usize = 100 * 1024;

/// 每轮对话中允许的最大工具调用次数
pub const MAX_TOOL_CALLS_PER_TURN: usize = 50;

/// 最大并发工具执行数
pub const MAX_CONCURRENT_TOOLS: usize = 10;

/// 最大对话轮次
pub const MAX_CONVERSATION_TURNS: usize = 200;

/// 最大会话持续时间（小时）
pub const MAX_SESSION_DURATION_HOURS: u64 = 24;

/// 默认命令超时时间（秒）
pub const DEFAULT_TIMEOUT_SECS: u64 = 120;

/// Grep 搜索结果最大条数
pub const MAX_GREP_RESULTS: usize = 250;

/// Glob 搜索结果最大条数
pub const MAX_GLOB_RESULTS: usize = 1000;

/// 文件读取默认最大行数
pub const MAX_READ_LINES: usize = 2000;

/// 上下文压缩阈值（占上下文窗口的百分比）
///
/// 当上下文使用率达到此阈值时，触发自动压缩。
pub const COMPACT_THRESHOLD_PERCENT: f64 = 90.0;

/// 上下文警告阈值（占上下文窗口的百分比）
///
/// 当上下文使用率达到此阈值时，向用户显示警告。
pub const WARNING_THRESHOLD_PERCENT: f64 = 70.0;

/// 最大重试次数
pub const MAX_RETRIES: usize = 3;

/// 重试基础延迟（毫秒）
pub const RETRY_BASE_DELAY_MS: u64 = 1000;

/// 最大嵌套子 Agent 深度
pub const MAX_SUBAGENT_DEPTH: usize = 5;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_file_size_is_10mb() {
        assert_eq!(MAX_FILE_SIZE, 10_485_760);
    }

    #[test]
    fn test_output_length_is_100kb() {
        assert_eq!(MAX_OUTPUT_LENGTH, 102_400);
    }

    #[test]
    fn test_thresholds_ordering() {
        assert!(
            WARNING_THRESHOLD_PERCENT < COMPACT_THRESHOLD_PERCENT,
            "warning threshold must be lower than compact threshold"
        );
    }

    #[test]
    fn test_limits_are_positive() {
        assert!(MAX_TOOL_CALLS_PER_TURN > 0);
        assert!(MAX_CONCURRENT_TOOLS > 0);
        assert!(MAX_CONVERSATION_TURNS > 0);
        assert!(MAX_SESSION_DURATION_HOURS > 0);
        assert!(DEFAULT_TIMEOUT_SECS > 0);
        assert!(MAX_GREP_RESULTS > 0);
        assert!(MAX_GLOB_RESULTS > 0);
        assert!(MAX_READ_LINES > 0);
        assert!(MAX_RETRIES > 0);
        assert!(MAX_SUBAGENT_DEPTH > 0);
    }

    #[test]
    fn test_concurrent_tools_within_per_turn() {
        assert!(
            MAX_CONCURRENT_TOOLS <= MAX_TOOL_CALLS_PER_TURN,
            "concurrent tools should not exceed per-turn limit"
        );
    }
}
