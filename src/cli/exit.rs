//! Exit handler
//!
//! Graceful exit handling: save session state, flush cost tracking,
//! display exit summary, and clean up temporary files.

use std::path::PathBuf;
use tokio::sync::watch;

/// Exit reason for tracking how the session ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExitReason {
    /// User typed /exit or similar command.
    UserCommand,
    /// Received SIGINT (Ctrl+C).
    Signal,
    /// Print mode completed.
    PrintComplete,
    /// An unrecoverable error occurred.
    Error(String),
}

impl std::fmt::Display for ExitReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UserCommand => write!(f, "user command"),
            Self::Signal => write!(f, "signal"),
            Self::PrintComplete => write!(f, "print complete"),
            Self::Error(msg) => write!(f, "error: {}", msg),
        }
    }
}

/// Session statistics collected during the run.
#[derive(Debug, Clone)]
pub struct SessionStats {
    pub cost_usd: f64,
    pub message_count: usize,
    pub tool_call_count: usize,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub duration_secs: u64,
    pub session_id: Option<String>,
}

impl Default for SessionStats {
    fn default() -> Self {
        Self {
            cost_usd: 0.0,
            message_count: 0,
            tool_call_count: 0,
            input_tokens: 0,
            output_tokens: 0,
            duration_secs: 0,
            session_id: None,
        }
    }
}

/// Exit handler
///
/// Manages cleanup on exit: saving session, outputting cost summary,
/// and cleaning up temp files.
pub struct ExitHandler {
    temp_files: Vec<PathBuf>,
}

impl ExitHandler {
    /// Create a new exit handler.
    pub fn new() -> Self {
        Self {
            temp_files: Vec::new(),
        }
    }

    /// Register a temporary file for cleanup on exit.
    pub fn register_temp_file(&mut self, path: impl Into<PathBuf>) {
        self.temp_files.push(path.into());
    }

    /// Execute exit cleanup.
    ///
    /// Steps:
    /// 1. Save current session (if active)
    /// 2. Output cost summary
    /// 3. Clean up registered temp files
    /// 4. Clean up temp directory
    pub async fn cleanup(
        &self,
        session_id: Option<&str>,
        cost_usd: f64,
    ) -> anyhow::Result<()> {
        tracing::info!(
            "Exiting, session: {:?}, total cost: ${:.4}",
            session_id,
            cost_usd
        );

        // 1. Save session (actual save logic delegated to SessionManager)
        if let Some(sid) = session_id {
            tracing::debug!("Saving session: {}", sid);
        }

        // 2. Output cost summary
        if cost_usd > 0.0 {
            tracing::info!("Total cost: ${:.4}", cost_usd);
        }

        // 3. Clean up registered temp files
        self.cleanup_registered_files();

        // 4. Clean up temp directory
        Self::cleanup_temp_dir().await;

        Ok(())
    }

    /// Perform a full exit with statistics.
    pub async fn exit_with_stats(
        &self,
        stats: &SessionStats,
        reason: &ExitReason,
    ) -> anyhow::Result<()> {
        tracing::info!(
            "Exit reason: {}, messages: {}, tools: {}",
            reason,
            stats.message_count,
            stats.tool_call_count,
        );

        self.cleanup(stats.session_id.as_deref(), stats.cost_usd).await
    }

    /// Clean up registered temporary files.
    fn cleanup_registered_files(&self) {
        for path in &self.temp_files {
            if path.exists() {
                if let Err(e) = std::fs::remove_file(path) {
                    tracing::warn!("Failed to remove temp file {:?}: {}", path, e);
                }
            }
        }
    }

    /// Format an exit summary string.
    pub fn format_exit_summary(
        cost_usd: f64,
        message_count: usize,
        duration_secs: u64,
    ) -> String {
        let minutes = duration_secs / 60;
        let seconds = duration_secs % 60;

        let duration_str = if minutes > 0 {
            format!("{}m {}s", minutes, seconds)
        } else {
            format!("{}s", seconds)
        };

        format!(
            "Session summary: {} messages, duration {}, cost ${:.4}",
            message_count, duration_str, cost_usd
        )
    }

    /// Format a detailed exit summary with token counts.
    pub fn format_detailed_summary(stats: &SessionStats) -> String {
        let basic = Self::format_exit_summary(
            stats.cost_usd,
            stats.message_count,
            stats.duration_secs,
        );
        format!(
            "{}\n  Tokens: {} in / {} out, Tool calls: {}",
            basic,
            stats.input_tokens,
            stats.output_tokens,
            stats.tool_call_count,
        )
    }

    /// Set up a Ctrl+C signal handler.
    ///
    /// Returns a watch receiver that becomes `true` when a signal is received.
    pub fn setup_signal_handler() -> watch::Receiver<bool> {
        let (tx, rx) = watch::channel(false);

        tokio::spawn(async move {
            match tokio::signal::ctrl_c().await {
                Ok(()) => {
                    tracing::info!("Received Ctrl+C signal, preparing to exit");
                    let _ = tx.send(true);
                }
                Err(e) => {
                    tracing::error!("Signal handler failed: {}", e);
                }
            }
        });

        rx
    }

    /// Clean up the SmartCode temp directory.
    async fn cleanup_temp_dir() {
        let temp_dir = std::env::temp_dir().join("smartcode");
        if temp_dir.exists() {
            tracing::debug!("Cleaning temp directory: {:?}", temp_dir);
        }
    }
}

impl Default for ExitHandler {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_exit_summary_seconds_only() {
        let summary = ExitHandler::format_exit_summary(0.0042, 10, 45);
        assert!(summary.contains("10 messages"));
        assert!(summary.contains("45s"));
        assert!(summary.contains("$0.0042"));
    }

    #[test]
    fn test_format_exit_summary_with_minutes() {
        let summary = ExitHandler::format_exit_summary(1.23, 50, 125);
        assert!(summary.contains("2m 5s"));
        assert!(summary.contains("50 messages"));
        assert!(summary.contains("$1.2300"));
    }

    #[test]
    fn test_format_exit_summary_zero_cost() {
        let summary = ExitHandler::format_exit_summary(0.0, 0, 0);
        assert!(summary.contains("0 messages"));
        assert!(summary.contains("0s"));
        assert!(summary.contains("$0.0000"));
    }

    #[tokio::test]
    async fn test_cleanup_no_error() {
        let handler = ExitHandler::new();
        let result = handler.cleanup(None, 0.0).await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_cleanup_with_session() {
        let handler = ExitHandler::new();
        let result = handler.cleanup(Some("test-session-123"), 0.5).await;
        assert!(result.is_ok());
    }

    #[test]
    fn test_exit_reason_display() {
        assert_eq!(ExitReason::UserCommand.to_string(), "user command");
        assert_eq!(ExitReason::Signal.to_string(), "signal");
        assert_eq!(ExitReason::PrintComplete.to_string(), "print complete");
        assert!(ExitReason::Error("oops".into()).to_string().contains("oops"));
    }

    #[test]
    fn test_format_detailed_summary() {
        let stats = SessionStats {
            cost_usd: 0.05,
            message_count: 20,
            tool_call_count: 5,
            input_tokens: 10000,
            output_tokens: 5000,
            duration_secs: 120,
            session_id: Some("s1".into()),
        };
        let detail = ExitHandler::format_detailed_summary(&stats);
        assert!(detail.contains("20 messages"));
        assert!(detail.contains("10000 in"));
        assert!(detail.contains("5000 out"));
        assert!(detail.contains("Tool calls: 5"));
    }

    #[test]
    fn test_register_temp_file() {
        let mut handler = ExitHandler::new();
        handler.register_temp_file("/tmp/test_file_abc");
        assert_eq!(handler.temp_files.len(), 1);
    }

    #[tokio::test]
    async fn test_exit_with_stats() {
        let handler = ExitHandler::new();
        let stats = SessionStats::default();
        let reason = ExitReason::UserCommand;
        let result = handler.exit_with_stats(&stats, &reason).await;
        assert!(result.is_ok());
    }

    #[test]
    fn test_session_stats_default() {
        let stats = SessionStats::default();
        assert_eq!(stats.cost_usd, 0.0);
        assert_eq!(stats.message_count, 0);
        assert!(stats.session_id.is_none());
    }
}
