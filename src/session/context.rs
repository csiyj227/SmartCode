//! Session context tracking — capture and display runtime session metadata.
//!
//! `SessionContext` collects information about the current session such as
//! project root, git branch, model, timing, and usage counters.
//! `SessionSummary` provides a formatted view suitable for display.

use std::path::PathBuf;

/// Runtime context for the active session.
#[derive(Debug, Clone)]
pub struct SessionContext {
    /// Unique session identifier.
    pub session_id: String,
    /// Absolute path to the project root, if known.
    pub project_root: Option<PathBuf>,
    /// Current git branch, if inside a repository.
    pub git_branch: Option<String>,
    /// Model name used for this session.
    pub model: String,
    /// Unix timestamp (seconds) when the session started.
    pub start_time: u64,
    /// Total number of user messages sent.
    pub message_count: u64,
    /// Total number of tool calls executed.
    pub tool_call_count: u64,
    /// Accumulated cost in USD.
    pub cost_usd: f64,
    /// Optional human-readable title.
    pub title: Option<String>,
    /// Working directory at session start.
    pub cwd: Option<PathBuf>,
}

impl SessionContext {
    /// Create a new context with sensible defaults.
    pub fn new(session_id: String, model: String) -> Self {
        Self {
            session_id,
            project_root: None,
            git_branch: None,
            model,
            start_time: chrono::Utc::now().timestamp() as u64,
            message_count: 0,
            tool_call_count: 0,
            cost_usd: 0.0,
            title: None,
            cwd: std::env::current_dir().ok(),
        }
    }

    /// Record a user message.
    pub fn record_message(&mut self) {
        self.message_count += 1;
    }

    /// Record a tool call.
    pub fn record_tool_call(&mut self) {
        self.tool_call_count += 1;
    }

    /// Add cost.
    pub fn add_cost(&mut self, amount: f64) {
        self.cost_usd += amount;
    }

    /// Duration of the session in seconds from start until now.
    pub fn elapsed_secs(&self) -> u64 {
        let now = chrono::Utc::now().timestamp() as u64;
        now.saturating_sub(self.start_time)
    }

    /// Detect the current git branch by reading `.git/HEAD`.
    pub fn detect_git_branch(project_root: &std::path::Path) -> Option<String> {
        let head_path = project_root.join(".git").join("HEAD");
        let content = std::fs::read_to_string(head_path).ok()?;
        let trimmed = content.trim();
        if let Some(branch) = trimmed.strip_prefix("ref: refs/heads/") {
            Some(branch.to_string())
        } else if trimmed.len() >= 7 {
            // Detached HEAD — return short SHA
            Some(trimmed[..7].to_string())
        } else {
            None
        }
    }

    /// Try to auto-populate `project_root` and `git_branch` from `cwd`.
    pub fn detect_project(&mut self) {
        if let Some(ref cwd) = self.cwd {
            let mut dir = cwd.clone();
            loop {
                if dir.join(".git").exists() {
                    self.project_root = Some(dir.clone());
                    self.git_branch = Self::detect_git_branch(&dir);
                    return;
                }
                if !dir.pop() {
                    break;
                }
            }
        }
    }

    /// Build a `SessionSummary` from the current state.
    pub fn summary(&self) -> SessionSummary {
        SessionSummary {
            session_id: self.session_id.clone(),
            title: self.title.clone(),
            model: self.model.clone(),
            project_root: self.project_root.as_ref().map(|p| p.display().to_string()),
            git_branch: self.git_branch.clone(),
            elapsed_secs: self.elapsed_secs(),
            message_count: self.message_count,
            tool_call_count: self.tool_call_count,
            cost_usd: self.cost_usd,
        }
    }
}

/// A read-only snapshot of session metadata for display purposes.
#[derive(Debug, Clone)]
pub struct SessionSummary {
    pub session_id: String,
    pub title: Option<String>,
    pub model: String,
    pub project_root: Option<String>,
    pub git_branch: Option<String>,
    pub elapsed_secs: u64,
    pub message_count: u64,
    pub tool_call_count: u64,
    pub cost_usd: f64,
}

impl SessionSummary {
    /// Format the elapsed time as a human-readable string (e.g. "2m 30s").
    pub fn elapsed_display(&self) -> String {
        let secs = self.elapsed_secs;
        if secs < 60 {
            format!("{}s", secs)
        } else if secs < 3600 {
            format!("{}m {}s", secs / 60, secs % 60)
        } else {
            format!("{}h {}m {}s", secs / 3600, (secs % 3600) / 60, secs % 60)
        }
    }

    /// Format cost as a dollar string (e.g. "$0.05").
    pub fn cost_display(&self) -> String {
        format!("${:.4}", self.cost_usd)
    }

    /// One-line summary for display in a session list.
    pub fn one_line(&self) -> String {
        let title = self.title.as_deref().unwrap_or("(untitled)");
        let branch = self.git_branch.as_deref().unwrap_or("-");
        format!(
            "{} | {} | {} | {} msgs | {} | {}",
            &self.session_id[..8.min(self.session_id.len())],
            title,
            self.model,
            self.message_count,
            branch,
            self.cost_display(),
        )
    }
}

impl std::fmt::Display for SessionSummary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "Session: {}", self.session_id)?;
        if let Some(ref t) = self.title {
            writeln!(f, "Title:   {}", t)?;
        }
        writeln!(f, "Model:   {}", self.model)?;
        if let Some(ref root) = self.project_root {
            writeln!(f, "Project: {}", root)?;
        }
        if let Some(ref branch) = self.git_branch {
            writeln!(f, "Branch:  {}", branch)?;
        }
        writeln!(f, "Elapsed: {}", self.elapsed_display())?;
        writeln!(f, "Messages: {}", self.message_count)?;
        writeln!(f, "Tool calls: {}", self.tool_call_count)?;
        write!(f, "Cost: {}", self.cost_display())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_ctx() -> SessionContext {
        SessionContext::new("test-session-123".into(), "smartcode-sonnet".into())
    }

    #[test]
    fn test_new_context_defaults() {
        let ctx = make_ctx();
        assert_eq!(ctx.session_id, "test-session-123");
        assert_eq!(ctx.model, "smartcode-sonnet");
        assert!(ctx.project_root.is_none());
        assert!(ctx.git_branch.is_none());
        assert_eq!(ctx.message_count, 0);
        assert_eq!(ctx.tool_call_count, 0);
        assert_eq!(ctx.cost_usd, 0.0);
        assert!(ctx.start_time > 0);
    }

    #[test]
    fn test_record_message() {
        let mut ctx = make_ctx();
        ctx.record_message();
        ctx.record_message();
        ctx.record_message();
        assert_eq!(ctx.message_count, 3);
    }

    #[test]
    fn test_record_tool_call() {
        let mut ctx = make_ctx();
        ctx.record_tool_call();
        assert_eq!(ctx.tool_call_count, 1);
    }

    #[test]
    fn test_add_cost() {
        let mut ctx = make_ctx();
        ctx.add_cost(0.01);
        ctx.add_cost(0.02);
        assert!((ctx.cost_usd - 0.03).abs() < 1e-10);
    }

    #[test]
    fn test_elapsed_secs() {
        let ctx = make_ctx();
        // Just created, elapsed should be very small
        assert!(ctx.elapsed_secs() < 2);
    }

    #[test]
    fn test_summary_generation() {
        let mut ctx = make_ctx();
        ctx.title = Some("Fix bug".into());
        ctx.git_branch = Some("main".into());
        ctx.message_count = 5;
        ctx.tool_call_count = 3;
        ctx.cost_usd = 0.123;

        let summary = ctx.summary();
        assert_eq!(summary.session_id, "test-session-123");
        assert_eq!(summary.title, Some("Fix bug".into()));
        assert_eq!(summary.model, "smartcode-sonnet");
        assert_eq!(summary.git_branch, Some("main".into()));
        assert_eq!(summary.message_count, 5);
        assert_eq!(summary.tool_call_count, 3);
        assert!((summary.cost_usd - 0.123).abs() < 1e-10);
    }

    #[test]
    fn test_elapsed_display_seconds() {
        let summary = SessionSummary {
            session_id: "x".into(),
            title: None,
            model: "m".into(),
            project_root: None,
            git_branch: None,
            elapsed_secs: 45,
            message_count: 0,
            tool_call_count: 0,
            cost_usd: 0.0,
        };
        assert_eq!(summary.elapsed_display(), "45s");
    }

    #[test]
    fn test_elapsed_display_minutes() {
        let summary = SessionSummary {
            session_id: "x".into(),
            title: None,
            model: "m".into(),
            project_root: None,
            git_branch: None,
            elapsed_secs: 150,
            message_count: 0,
            tool_call_count: 0,
            cost_usd: 0.0,
        };
        assert_eq!(summary.elapsed_display(), "2m 30s");
    }

    #[test]
    fn test_elapsed_display_hours() {
        let summary = SessionSummary {
            session_id: "x".into(),
            title: None,
            model: "m".into(),
            project_root: None,
            git_branch: None,
            elapsed_secs: 3661,
            message_count: 0,
            tool_call_count: 0,
            cost_usd: 0.0,
        };
        assert_eq!(summary.elapsed_display(), "1h 1m 1s");
    }

    #[test]
    fn test_cost_display() {
        let summary = SessionSummary {
            session_id: "x".into(),
            title: None,
            model: "m".into(),
            project_root: None,
            git_branch: None,
            elapsed_secs: 0,
            message_count: 0,
            tool_call_count: 0,
            cost_usd: 0.0567,
        };
        assert_eq!(summary.cost_display(), "$0.0567");
    }

    #[test]
    fn test_one_line_summary() {
        let summary = SessionSummary {
            session_id: "abcdefgh-1234".into(),
            title: Some("Debug crash".into()),
            model: "gpt-4".into(),
            project_root: None,
            git_branch: Some("feat/x".into()),
            elapsed_secs: 60,
            message_count: 10,
            tool_call_count: 5,
            cost_usd: 0.05,
        };
        let line = summary.one_line();
        assert!(line.contains("abcdefgh"));
        assert!(line.contains("Debug crash"));
        assert!(line.contains("gpt-4"));
        assert!(line.contains("10 msgs"));
        assert!(line.contains("feat/x"));
    }

    #[test]
    fn test_one_line_untitled() {
        let summary = SessionSummary {
            session_id: "short".into(),
            title: None,
            model: "m".into(),
            project_root: None,
            git_branch: None,
            elapsed_secs: 0,
            message_count: 0,
            tool_call_count: 0,
            cost_usd: 0.0,
        };
        let line = summary.one_line();
        assert!(line.contains("(untitled)"));
        assert!(line.contains("-")); // no branch
    }

    #[test]
    fn test_display_format() {
        let summary = SessionSummary {
            session_id: "abc123".into(),
            title: Some("Test".into()),
            model: "smartcode".into(),
            project_root: Some("/tmp/project".into()),
            git_branch: Some("main".into()),
            elapsed_secs: 90,
            message_count: 3,
            tool_call_count: 1,
            cost_usd: 0.01,
        };
        let text = format!("{}", summary);
        assert!(text.contains("Session: abc123"));
        assert!(text.contains("Title:   Test"));
        assert!(text.contains("Model:   smartcode"));
        assert!(text.contains("Project: /tmp/project"));
        assert!(text.contains("Branch:  main"));
        assert!(text.contains("1m 30s"));
    }

    #[test]
    fn test_detect_git_branch_no_git() {
        let dir = tempfile::TempDir::new().unwrap();
        assert!(SessionContext::detect_git_branch(dir.path()).is_none());
    }

    #[test]
    fn test_detect_git_branch_with_ref() {
        let dir = tempfile::TempDir::new().unwrap();
        let git_dir = dir.path().join(".git");
        std::fs::create_dir_all(&git_dir).unwrap();
        std::fs::write(git_dir.join("HEAD"), "ref: refs/heads/feature/cool\n").unwrap();

        let branch = SessionContext::detect_git_branch(dir.path());
        assert_eq!(branch, Some("feature/cool".into()));
    }

    #[test]
    fn test_detect_git_branch_detached() {
        let dir = tempfile::TempDir::new().unwrap();
        let git_dir = dir.path().join(".git");
        std::fs::create_dir_all(&git_dir).unwrap();
        std::fs::write(git_dir.join("HEAD"), "abc1234def5678\n").unwrap();

        let branch = SessionContext::detect_git_branch(dir.path());
        assert_eq!(branch, Some("abc1234".into()));
    }

    #[test]
    fn test_detect_project_finds_git() {
        let dir = tempfile::TempDir::new().unwrap();
        let git_dir = dir.path().join(".git");
        std::fs::create_dir_all(&git_dir).unwrap();
        std::fs::write(git_dir.join("HEAD"), "ref: refs/heads/main\n").unwrap();

        let sub = dir.path().join("src").join("deep");
        std::fs::create_dir_all(&sub).unwrap();

        let mut ctx = make_ctx();
        ctx.cwd = Some(sub);
        ctx.detect_project();

        assert_eq!(ctx.project_root, Some(dir.path().to_path_buf()));
        assert_eq!(ctx.git_branch, Some("main".into()));
    }

    #[test]
    fn test_detect_project_no_git() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut ctx = make_ctx();
        ctx.cwd = Some(dir.path().to_path_buf());
        ctx.detect_project();
        assert!(ctx.project_root.is_none());
        assert!(ctx.git_branch.is_none());
    }
}
