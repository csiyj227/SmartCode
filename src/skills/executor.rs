use super::definition::{SkillDefinition, SkillMode};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Skill execution result
#[derive(Debug, Clone)]
pub struct SkillResult {
    /// The skill that was executed
    pub skill_name: String,
    /// The expanded prompt or output
    pub output: String,
    /// Whether execution was successful
    pub success: bool,
    /// Execution mode used
    pub mode: SkillMode,
    /// Error message if failed
    pub error: Option<String>,
    /// Execution duration in milliseconds
    pub duration_ms: Option<u64>,
}

impl SkillResult {
    /// Create a successful result
    pub fn success(skill_name: &str, output: String, mode: SkillMode) -> Self {
        Self {
            skill_name: skill_name.to_string(),
            output,
            success: true,
            mode,
            error: None,
            duration_ms: None,
        }
    }

    /// Create a failure result
    pub fn failure(skill_name: &str, error: String) -> Self {
        Self {
            skill_name: skill_name.to_string(),
            output: String::new(),
            success: false,
            mode: SkillMode::Inline,
            error: Some(error),
            duration_ms: None,
        }
    }

    /// Set execution duration
    pub fn with_duration(mut self, duration: Duration) -> Self {
        self.duration_ms = Some(duration.as_millis() as u64);
        self
    }

    /// Format result for display
    pub fn format(&self) -> String {
        if self.success {
            let duration_info = self
                .duration_ms
                .map(|ms| format!(" [{}ms]", ms))
                .unwrap_or_default();
            format!(
                "[Skill: {} ({})] Executed successfully.{}\n\n{}",
                self.skill_name,
                match self.mode {
                    SkillMode::Inline => "inline",
                    SkillMode::Fork => "fork",
                },
                duration_info,
                self.output
            )
        } else {
            format!(
                "[Skill: {}] Failed: {}",
                self.skill_name,
                self.error.as_deref().unwrap_or("unknown error")
            )
        }
    }

    /// Format result as a compact single-line summary
    pub fn format_summary(&self) -> String {
        let status = if self.success { "OK" } else { "FAIL" };
        let duration = self
            .duration_ms
            .map(|ms| format!("{}ms", ms))
            .unwrap_or_else(|| "-".to_string());
        let mode = match self.mode {
            SkillMode::Inline => "inline",
            SkillMode::Fork => "fork",
        };
        format!("[{}] {} ({}, {})", status, self.skill_name, mode, duration)
    }
}

/// A record of a single skill execution for history tracking
#[derive(Debug, Clone)]
pub struct SkillExecutionRecord {
    pub skill_name: String,
    pub args: Option<String>,
    pub success: bool,
    pub duration_ms: u64,
    pub mode: SkillMode,
    pub timestamp_epoch_secs: u64,
    pub error: Option<String>,
}

/// Execution history tracker
pub struct SkillHistory {
    records: Vec<SkillExecutionRecord>,
    max_records: usize,
}

impl SkillHistory {
    pub fn new(max_records: usize) -> Self {
        Self {
            records: Vec::new(),
            max_records,
        }
    }

    pub fn record(&mut self, record: SkillExecutionRecord) {
        if self.records.len() >= self.max_records {
            self.records.remove(0);
        }
        self.records.push(record);
    }

    pub fn records(&self) -> &[SkillExecutionRecord] {
        &self.records
    }

    pub fn recent(&self, count: usize) -> &[SkillExecutionRecord] {
        let start = self.records.len().saturating_sub(count);
        &self.records[start..]
    }

    pub fn count_for_skill(&self, name: &str) -> usize {
        self.records.iter().filter(|r| r.skill_name == name).count()
    }

    pub fn success_rate(&self) -> f64 {
        if self.records.is_empty() {
            return 0.0;
        }
        let successes = self.records.iter().filter(|r| r.success).count();
        successes as f64 / self.records.len() as f64
    }

    pub fn average_duration_ms(&self) -> f64 {
        if self.records.is_empty() {
            return 0.0;
        }
        let total: u64 = self.records.iter().map(|r| r.duration_ms).sum();
        total as f64 / self.records.len() as f64
    }

    pub fn clear(&mut self) {
        self.records.clear();
    }

    pub fn format_history(&self, count: usize) -> String {
        let records = self.recent(count);
        if records.is_empty() {
            return "No skill execution history.".to_string();
        }
        let mut lines = vec![
            format!("Skill Execution History (last {} of {})", records.len(), self.records.len()),
            "=".repeat(50),
            String::new(),
        ];
        for record in records.iter().rev() {
            let status = if record.success { "OK  " } else { "FAIL" };
            let mode = match record.mode {
                SkillMode::Inline => "inline",
                SkillMode::Fork => "fork",
            };
            let args_str = record
                .args
                .as_deref()
                .map(|a| format!(" \"{}\"", truncate_string(a, 40)))
                .unwrap_or_default();
            lines.push(format!(
                "  [{}] {}{} ({}, {}ms)",
                status, record.skill_name, args_str, mode, record.duration_ms,
            ));
            if let Some(ref err) = record.error {
                lines.push(format!("       Error: {}", truncate_string(err, 60)));
            }
        }
        lines.push(String::new());
        lines.push(format!(
            "Success rate: {:.0}% | Avg duration: {:.0}ms",
            self.success_rate() * 100.0,
            self.average_duration_ms(),
        ));
        lines.join("\n")
    }
}

/// Truncate a string to max length, adding "..." if truncated
fn truncate_string(s: &str, max_len: usize) -> String {
    if s.len() <= max_len {
        s.to_string()
    } else {
        format!("{}...", &s[..max_len.saturating_sub(3)])
    }
}

/// Skill chain: a sequence of skills to execute in order
#[derive(Debug, Clone)]
pub struct SkillChain {
    pub steps: Vec<SkillChainStep>,
    pub stop_on_failure: bool,
}

/// A single step in a skill chain
#[derive(Debug, Clone)]
pub struct SkillChainStep {
    pub skill_name: String,
    pub args: Option<String>,
    pub vars: HashMap<String, String>,
}

impl SkillChainStep {
    pub fn new(skill_name: &str) -> Self {
        Self {
            skill_name: skill_name.to_string(),
            args: None,
            vars: HashMap::new(),
        }
    }

    pub fn with_args(mut self, args: &str) -> Self {
        self.args = Some(args.to_string());
        self
    }

    pub fn with_var(mut self, key: &str, value: &str) -> Self {
        self.vars.insert(key.to_string(), value.to_string());
        self
    }
}

impl SkillChain {
    pub fn new() -> Self {
        Self {
            steps: Vec::new(),
            stop_on_failure: true,
        }
    }

    pub fn add_step(&mut self, step: SkillChainStep) {
        self.steps.push(step);
    }

    pub fn with_continue_on_failure(mut self) -> Self {
        self.stop_on_failure = false;
        self
    }

    pub fn len(&self) -> usize {
        self.steps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }
}

/// Result of executing a skill chain
#[derive(Debug)]
pub struct SkillChainResult {
    pub results: Vec<SkillResult>,
    pub completed_steps: usize,
    pub total_steps: usize,
    pub total_duration: Duration,
}

impl SkillChainResult {
    pub fn all_succeeded(&self) -> bool {
        self.results.iter().all(|r| r.success)
    }

    pub fn format(&self) -> String {
        let mut lines = vec![
            format!(
                "Chain Result: {}/{} steps completed in {}ms",
                self.completed_steps,
                self.total_steps,
                self.total_duration.as_millis()
            ),
            "-".repeat(40),
        ];
        for (i, result) in self.results.iter().enumerate() {
            lines.push(format!("  Step {}: {}", i + 1, result.format_summary()));
        }
        if self.all_succeeded() {
            lines.push("All steps completed successfully.".to_string());
        } else {
            let failed = self.results.iter().filter(|r| !r.success).count();
            lines.push(format!("{} step(s) failed.", failed));
        }
        lines.join("\n")
    }
}

/// Output formatting options for skill results
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    /// Full output with headers
    Full,
    /// Compact single-line summary
    Summary,
    /// Raw output only (no headers)
    Raw,
    /// Markdown formatted
    Markdown,
}

/// YAML frontmatter parsed from a skill file
#[derive(Debug, Clone, Default)]
pub struct SkillFrontmatter {
    /// Skill name override
    pub name: Option<String>,
    /// Description override
    pub description: Option<String>,
    /// Execution mode
    pub mode: Option<String>,
    /// Allowed tools list
    pub allowed_tools: Option<Vec<String>>,
    /// Timeout in seconds
    pub timeout_secs: Option<u64>,
}

/// Parse YAML frontmatter from a skill file content.
///
/// Expects content in the format:
/// ```text
/// ---
/// name: my-skill
/// description: Does something
/// mode: inline
/// ---
/// Prompt content here
/// ```
pub fn parse_frontmatter(content: &str) -> (SkillFrontmatter, String) {
    let trimmed = content.trim();
    if !trimmed.starts_with("---") {
        return (SkillFrontmatter::default(), content.to_string());
    }

    // Find the closing ---
    let after_start = &trimmed[3..];
    let end_pos = after_start.find("\n---");
    if end_pos.is_none() {
        return (SkillFrontmatter::default(), content.to_string());
    }
    let end_pos = end_pos.unwrap();

    let yaml_block = &after_start[..end_pos].trim();
    let body = after_start[end_pos + 4..].trim().to_string();

    let mut fm = SkillFrontmatter::default();

    for line in yaml_block.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once(':') {
            let key = key.trim();
            let value = value.trim().trim_matches('"').trim_matches('\'');
            match key {
                "name" => fm.name = Some(value.to_string()),
                "description" => fm.description = Some(value.to_string()),
                "mode" => fm.mode = Some(value.to_string()),
                "timeout" => fm.timeout_secs = value.parse().ok(),
                "allowed_tools" => {
                    let tools: Vec<String> = value
                        .trim_matches(|c| c == '[' || c == ']')
                        .split(',')
                        .map(|s| s.trim().trim_matches('"').trim_matches('\'').to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    if !tools.is_empty() {
                        fm.allowed_tools = Some(tools);
                    }
                }
                _ => {} // ignore unknown keys
            }
        }
    }

    (fm, body)
}

/// Skill execution engine
///
/// Supports two execution modes:
/// - Inline: expand the prompt and inject into the current conversation
/// - Fork: run in a sub-agent with isolated context
///
/// Also supports skill chaining, execution timeouts, output formatting,
/// error recovery, and execution history.
pub struct SkillExecutor {
    /// Default timeout for skill execution
    default_timeout: Duration,
    /// Execution history
    history: SkillHistory,
    /// Maximum retries on recoverable errors
    max_retries: usize,
}

impl Default for SkillExecutor {
    fn default() -> Self {
        Self::new()
    }
}

impl SkillExecutor {
    /// Create a new executor with default settings
    pub fn new() -> Self {
        Self {
            default_timeout: Duration::from_secs(300), // 5 minutes
            history: SkillHistory::new(100),
            max_retries: 2,
        }
    }

    /// Create an executor with a custom default timeout
    pub fn with_timeout(timeout: Duration) -> Self {
        Self {
            default_timeout: timeout,
            history: SkillHistory::new(100),
            max_retries: 2,
        }
    }

    /// Get the configured default timeout
    pub fn default_timeout(&self) -> Duration {
        self.default_timeout
    }

    /// Get execution history
    pub fn history(&self) -> &SkillHistory {
        &self.history
    }

    /// Get mutable execution history
    pub fn history_mut(&mut self) -> &mut SkillHistory {
        &mut self.history
    }

    /// Validate arguments for a skill
    ///
    /// Checks that required arguments are present and valid.
    pub fn validate_args(skill: &SkillDefinition, args: Option<&str>) -> Result<(), String> {
        let template = &skill.prompt_template;
        let has_args_placeholder = template.contains("{{args}}");

        if has_args_placeholder {
            return Ok(());
        }

        if let Some(a) = args {
            if !a.trim().is_empty() {
                return Err(format!(
                    "Skill '{}' does not accept arguments, but received: '{}'",
                    skill.name,
                    a.trim()
                ));
            }
        }

        Ok(())
    }

    /// Perform variable substitution in a prompt template
    ///
    /// Supported variables:
    /// - `{{args}}` - user-provided arguments
    /// - `{{skill_name}}` - the skill's name
    /// - `{{date}}` - current date (YYYY-MM-DD)
    /// - `{{cwd}}` - current working directory
    /// - `{{shell}}` - current shell
    /// - Custom variables from the `vars` map
    pub fn substitute_variables(
        template: &str,
        skill_name: &str,
        args: Option<&str>,
        vars: &HashMap<String, String>,
    ) -> String {
        let mut result = template.to_string();

        // Built-in substitutions
        result = result.replace("{{args}}", args.unwrap_or(""));
        result = result.replace("{{skill_name}}", skill_name);

        // Date placeholder
        let date = chrono_free_date();
        result = result.replace("{{date}}", &date);

        // Environment-based substitutions
        let cwd = std::env::current_dir()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| ".".to_string());
        result = result.replace("{{cwd}}", &cwd);

        let shell = std::env::var("SHELL").unwrap_or_else(|_| "sh".to_string());
        result = result.replace("{{shell}}", &shell);

        // Custom variable substitution
        for (key, value) in vars {
            let placeholder = format!("{{{{{}}}}}", key);
            result = result.replace(&placeholder, value);
        }

        result
    }

    /// Extract all placeholder names from a template
    pub fn extract_placeholders(template: &str) -> Vec<String> {
        let mut placeholders = Vec::new();
        let mut remaining = template;
        while let Some(start) = remaining.find("{{") {
            if let Some(end) = remaining[start + 2..].find("}}") {
                let name = &remaining[start + 2..start + 2 + end];
                if !name.is_empty() && !placeholders.contains(&name.to_string()) {
                    placeholders.push(name.to_string());
                }
                remaining = &remaining[start + 2 + end + 2..];
            } else {
                break;
            }
        }
        placeholders
    }

    /// Check if a template has any unresolved placeholders
    pub fn has_unresolved_placeholders(output: &str) -> Vec<String> {
        let mut unresolved = Vec::new();
        let mut remaining = output;
        while let Some(start) = remaining.find("{{") {
            if let Some(end) = remaining[start + 2..].find("}}") {
                let name = &remaining[start + 2..start + 2 + end];
                if !name.is_empty() {
                    unresolved.push(name.to_string());
                }
                remaining = &remaining[start + 2 + end + 2..];
            } else {
                break;
            }
        }
        unresolved
    }

    /// Execute a skill definition with the given arguments
    pub async fn execute_skill(
        &mut self,
        skill: &SkillDefinition,
        args: Option<&str>,
    ) -> SkillResult {
        self.execute_skill_with_vars(skill, args, &HashMap::new()).await
    }

    /// Execute a skill with custom variable substitutions
    pub async fn execute_skill_with_vars(
        &mut self,
        skill: &SkillDefinition,
        args: Option<&str>,
        vars: &HashMap<String, String>,
    ) -> SkillResult {
        let start = Instant::now();

        // Validate arguments
        if let Err(e) = Self::validate_args(skill, args) {
            let result = SkillResult::failure(&skill.name, e);
            self.record_execution(&result, args, start.elapsed());
            return result;
        }

        // Perform variable substitution
        let expanded = Self::substitute_variables(
            &skill.prompt_template,
            &skill.name,
            args,
            vars,
        );

        let result = match skill.mode {
            SkillMode::Inline => {
                SkillResult::success(&skill.name, expanded, SkillMode::Inline)
            }
            SkillMode::Fork => {
                let fork_prompt = format!(
                    "[Skill: {} (fork mode)]\n\n{}\n\n[Skill end]",
                    skill.name, expanded
                );
                SkillResult::success(&skill.name, fork_prompt, SkillMode::Fork)
            }
        };

        let duration = start.elapsed();
        let result = result.with_duration(duration);
        self.record_execution(&result, args, duration);
        result
    }

    /// Record an execution in history
    fn record_execution(&mut self, result: &SkillResult, args: Option<&str>, duration: Duration) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        self.history.record(SkillExecutionRecord {
            skill_name: result.skill_name.clone(),
            args: args.map(|a| a.to_string()),
            success: result.success,
            duration_ms: duration.as_millis() as u64,
            mode: result.mode,
            timestamp_epoch_secs: now,
            error: result.error.clone(),
        });
    }

    /// Execute a chain of skills in sequence
    pub async fn execute_chain(
        &mut self,
        skills: &[SkillDefinition],
        chain: &SkillChain,
    ) -> SkillChainResult {
        let start = Instant::now();
        let mut results = Vec::new();
        let mut completed = 0;

        // Accumulate outputs from previous steps as a variable for subsequent steps
        let mut previous_output = String::new();

        for step in &chain.steps {
            let skill = match skills.iter().find(|s| s.name == step.skill_name) {
                Some(s) => s,
                None => {
                    results.push(SkillResult::failure(
                        &step.skill_name,
                        format!("Skill '{}' not found.", step.skill_name),
                    ));
                    completed += 1;
                    if chain.stop_on_failure {
                        break;
                    }
                    continue;
                }
            };

            // Merge step-level vars with chain context
            let mut vars = step.vars.clone();
            if !previous_output.is_empty() {
                vars.insert("previous_output".to_string(), previous_output.clone());
            }

            let result = self
                .execute_skill_with_vars(skill, step.args.as_deref(), &vars)
                .await;

            if result.success {
                previous_output = result.output.clone();
            }

            let failed = !result.success;
            results.push(result);
            completed += 1;

            if failed && chain.stop_on_failure {
                break;
            }
        }

        SkillChainResult {
            results,
            completed_steps: completed,
            total_steps: chain.steps.len(),
            total_duration: start.elapsed(),
        }
    }

    /// Execute a skill with retry on failure
    pub async fn execute_with_retry(
        &mut self,
        skill: &SkillDefinition,
        args: Option<&str>,
        max_retries: Option<usize>,
    ) -> SkillResult {
        let retries = max_retries.unwrap_or(self.max_retries);
        let mut last_result = self.execute_skill(skill, args).await;

        for attempt in 1..=retries {
            if last_result.success {
                return last_result;
            }

            // Check if the error is potentially recoverable
            let error_msg = last_result.error.as_deref().unwrap_or("");
            if !Self::is_recoverable_error(error_msg) {
                return last_result;
            }

            tracing::debug!(
                "Retrying skill '{}' (attempt {}/{}): {}",
                skill.name,
                attempt,
                retries,
                error_msg,
            );

            last_result = self.execute_skill(skill, args).await;
        }

        last_result
    }

    /// Determine if an error might be recoverable (e.g., transient failures)
    fn is_recoverable_error(error: &str) -> bool {
        let recoverable_patterns = [
            "timeout",
            "connection refused",
            "temporarily unavailable",
            "rate limit",
            "retry",
            "transient",
        ];
        let lower = error.to_lowercase();
        recoverable_patterns.iter().any(|p| lower.contains(p))
    }

    /// Find and execute a skill by name from a list
    pub async fn find_and_execute(
        &mut self,
        skills: &[SkillDefinition],
        name: &str,
        args: Option<&str>,
    ) -> SkillResult {
        match skills.iter().find(|s| s.name == name) {
            Some(skill) => self.execute_skill(skill, args).await,
            None => SkillResult::failure(name, format!("Skill '{}' not found.", name)),
        }
    }

    /// Get the effective timeout for a skill
    pub fn effective_timeout(&self, frontmatter: &SkillFrontmatter) -> Duration {
        frontmatter
            .timeout_secs
            .map(Duration::from_secs)
            .unwrap_or(self.default_timeout)
    }

    /// Format a skill result based on output format
    pub fn format_result_with_style(result: &SkillResult, format: OutputFormat) -> String {
        match format {
            OutputFormat::Full => result.format(),
            OutputFormat::Summary => result.format_summary(),
            OutputFormat::Raw => result.output.clone(),
            OutputFormat::Markdown => {
                if result.success {
                    format!(
                        "## Skill: {}\n\n**Mode:** {}\n**Status:** Success\n\n{}\n",
                        result.skill_name,
                        match result.mode {
                            SkillMode::Inline => "inline",
                            SkillMode::Fork => "fork",
                        },
                        result.output,
                    )
                } else {
                    format!(
                        "## Skill: {}\n\n**Status:** Failed\n**Error:** {}\n",
                        result.skill_name,
                        result.error.as_deref().unwrap_or("unknown"),
                    )
                }
            }
        }
    }

    /// Format a skill result for user display
    pub fn format_result(result: &SkillResult) -> String {
        result.format()
    }
}

/// Get current date in YYYY-MM-DD format without chrono dependency
fn chrono_free_date() -> String {
    let now = std::time::SystemTime::now();
    let since_epoch = now
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let days = since_epoch.as_secs() / 86400;
    let year = 1970 + (days / 365);
    let remaining = days % 365;
    let month = remaining / 30 + 1;
    let day = remaining % 30 + 1;
    format!("{:04}-{:02}-{:02}", year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_skill(name: &str, template: &str, mode: SkillMode) -> SkillDefinition {
        SkillDefinition {
            name: name.to_string(),
            description: format!("Test skill {}", name),
            mode,
            prompt_template: template.to_string(),
            allowed_tools: None,
            source_path: None,
        }
    }

    #[test]
    fn test_skill_result_success_format() {
        let result = SkillResult::success("test", "output text".to_string(), SkillMode::Inline);
        assert!(result.success);
        assert!(result.error.is_none());
        let formatted = result.format();
        assert!(formatted.contains("test"));
        assert!(formatted.contains("inline"));
        assert!(formatted.contains("output text"));
    }

    #[test]
    fn test_skill_result_failure_format() {
        let result = SkillResult::failure("broken", "something went wrong".to_string());
        assert!(!result.success);
        assert!(result.error.is_some());
        let formatted = result.format();
        assert!(formatted.contains("Failed"));
        assert!(formatted.contains("something went wrong"));
    }

    #[test]
    fn test_parse_frontmatter_basic() {
        let content = "---\nname: my-skill\ndescription: A test skill\nmode: inline\n---\nHello {{args}}";
        let (fm, body) = parse_frontmatter(content);
        assert_eq!(fm.name.as_deref(), Some("my-skill"));
        assert_eq!(fm.description.as_deref(), Some("A test skill"));
        assert_eq!(fm.mode.as_deref(), Some("inline"));
        assert_eq!(body, "Hello {{args}}");
    }

    #[test]
    fn test_parse_frontmatter_with_tools() {
        let content = "---\nname: tool-skill\nallowed_tools: [Bash, Read, Edit]\n---\nDo stuff";
        let (fm, body) = parse_frontmatter(content);
        assert_eq!(fm.name.as_deref(), Some("tool-skill"));
        let tools = fm.allowed_tools.unwrap();
        assert_eq!(tools.len(), 3);
        assert!(tools.contains(&"Bash".to_string()));
        assert_eq!(body, "Do stuff");
    }

    #[test]
    fn test_parse_frontmatter_with_timeout() {
        let content = "---\ntimeout: 60\n---\nContent";
        let (fm, _body) = parse_frontmatter(content);
        assert_eq!(fm.timeout_secs, Some(60));
    }

    #[test]
    fn test_parse_frontmatter_no_frontmatter() {
        let content = "Just plain text";
        let (fm, body) = parse_frontmatter(content);
        assert!(fm.name.is_none());
        assert_eq!(body, "Just plain text");
    }

    #[test]
    fn test_parse_frontmatter_unclosed() {
        let content = "---\nname: test\nNo closing marker";
        let (fm, body) = parse_frontmatter(content);
        assert!(fm.name.is_none());
        assert_eq!(body, content);
    }

    #[test]
    fn test_validate_args_with_placeholder() {
        let skill = make_skill("s", "Do {{args}}", SkillMode::Inline);
        assert!(SkillExecutor::validate_args(&skill, Some("stuff")).is_ok());
        assert!(SkillExecutor::validate_args(&skill, None).is_ok());
    }

    #[test]
    fn test_validate_args_no_placeholder_with_args() {
        let skill = make_skill("s", "Do something fixed", SkillMode::Inline);
        let result = SkillExecutor::validate_args(&skill, Some("unexpected"));
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("does not accept arguments"));
    }

    #[test]
    fn test_validate_args_no_placeholder_empty_args() {
        let skill = make_skill("s", "Do something fixed", SkillMode::Inline);
        assert!(SkillExecutor::validate_args(&skill, None).is_ok());
        assert!(SkillExecutor::validate_args(&skill, Some("  ")).is_ok());
    }

    #[test]
    fn test_substitute_variables_basic() {
        let result = SkillExecutor::substitute_variables(
            "Hello {{args}} from {{skill_name}}",
            "greeter",
            Some("world"),
            &HashMap::new(),
        );
        assert_eq!(result, "Hello world from greeter");
    }

    #[test]
    fn test_substitute_variables_no_args() {
        let result = SkillExecutor::substitute_variables(
            "Hello {{args}}!",
            "test",
            None,
            &HashMap::new(),
        );
        assert_eq!(result, "Hello !");
    }

    #[test]
    fn test_substitute_variables_custom_vars() {
        let mut vars = HashMap::new();
        vars.insert("lang".to_string(), "Rust".to_string());
        vars.insert("version".to_string(), "1.75".to_string());
        let result = SkillExecutor::substitute_variables(
            "Using {{lang}} v{{version}}",
            "test",
            None,
            &vars,
        );
        assert_eq!(result, "Using Rust v1.75");
    }

    #[test]
    fn test_substitute_variables_date() {
        let result = SkillExecutor::substitute_variables(
            "Today is {{date}}",
            "test",
            None,
            &HashMap::new(),
        );
        assert!(result.starts_with("Today is "));
        assert!(result.len() > 15); // "Today is " + date
    }

    #[tokio::test]
    async fn test_execute_skill_inline() {
        let mut executor = SkillExecutor::new();
        let skill = make_skill("hello", "Say {{args}}", SkillMode::Inline);
        let result = executor.execute_skill(&skill, Some("hi")).await;
        assert!(result.success);
        assert_eq!(result.mode, SkillMode::Inline);
        assert!(result.output.contains("Say hi"));
    }

    #[tokio::test]
    async fn test_execute_skill_fork() {
        let mut executor = SkillExecutor::new();
        let skill = make_skill("forked", "Do {{args}}", SkillMode::Fork);
        let result = executor.execute_skill(&skill, Some("stuff")).await;
        assert!(result.success);
        assert_eq!(result.mode, SkillMode::Fork);
        assert!(result.output.contains("[Skill: forked (fork mode)]"));
        assert!(result.output.contains("Do stuff"));
    }

    #[tokio::test]
    async fn test_execute_skill_validation_failure() {
        let mut executor = SkillExecutor::new();
        let skill = make_skill("strict", "No args here", SkillMode::Inline);
        let result = executor.execute_skill(&skill, Some("unexpected")).await;
        assert!(!result.success);
        assert!(result.error.is_some());
    }

    #[tokio::test]
    async fn test_find_and_execute_found() {
        let mut executor = SkillExecutor::new();
        let skills = vec![
            make_skill("a", "Skill A {{args}}", SkillMode::Inline),
            make_skill("b", "Skill B {{args}}", SkillMode::Inline),
        ];
        let result = executor.find_and_execute(&skills, "b", Some("test")).await;
        assert!(result.success);
        assert!(result.output.contains("Skill B test"));
    }

    #[tokio::test]
    async fn test_find_and_execute_not_found() {
        let mut executor = SkillExecutor::new();
        let skills = vec![make_skill("a", "A", SkillMode::Inline)];
        let result = executor.find_and_execute(&skills, "missing", None).await;
        assert!(!result.success);
        assert!(result.error.unwrap().contains("not found"));
    }

    #[test]
    fn test_effective_timeout_default() {
        let executor = SkillExecutor::new();
        let fm = SkillFrontmatter::default();
        assert_eq!(executor.effective_timeout(&fm), Duration::from_secs(300));
    }

    #[test]
    fn test_effective_timeout_custom() {
        let executor = SkillExecutor::new();
        let fm = SkillFrontmatter {
            timeout_secs: Some(60),
            ..Default::default()
        };
        assert_eq!(executor.effective_timeout(&fm), Duration::from_secs(60));
    }

    #[test]
    fn test_executor_with_custom_timeout() {
        let executor = SkillExecutor::with_timeout(Duration::from_secs(120));
        assert_eq!(executor.default_timeout(), Duration::from_secs(120));
    }

    #[test]
    fn test_format_result() {
        let result = SkillResult::success("test", "output".to_string(), SkillMode::Inline);
        let formatted = SkillExecutor::format_result(&result);
        assert!(formatted.contains("test"));
        assert!(formatted.contains("output"));
    }

    #[tokio::test]
    async fn test_execute_skill_with_vars() {
        let mut executor = SkillExecutor::new();
        let skill = make_skill("custom", "Hello {{user}} - {{args}}", SkillMode::Inline);
        let mut vars = HashMap::new();
        vars.insert("user".to_string(), "Alice".to_string());
        let result = executor.execute_skill_with_vars(&skill, Some("world"), &vars).await;
        assert!(result.success);
        assert!(result.output.contains("Hello Alice - world"));
    }

    #[test]
    fn test_chrono_free_date() {
        let date = chrono_free_date();
        assert!(date.len() >= 10); // YYYY-MM-DD
        assert!(date.contains('-'));
    }

    // --- New tests ---

    #[test]
    fn test_skill_result_with_duration() {
        let result = SkillResult::success("test", "out".to_string(), SkillMode::Inline)
            .with_duration(Duration::from_millis(150));
        assert_eq!(result.duration_ms, Some(150));
        let formatted = result.format();
        assert!(formatted.contains("150ms"));
    }

    #[test]
    fn test_skill_result_format_summary() {
        let result = SkillResult::success("test", "out".to_string(), SkillMode::Inline)
            .with_duration(Duration::from_millis(42));
        let summary = result.format_summary();
        assert!(summary.contains("[OK]"));
        assert!(summary.contains("test"));
        assert!(summary.contains("42ms"));
    }

    #[test]
    fn test_skill_result_format_summary_failure() {
        let result = SkillResult::failure("bad", "error".to_string());
        let summary = result.format_summary();
        assert!(summary.contains("[FAIL]"));
        assert!(summary.contains("bad"));
    }

    #[test]
    fn test_skill_history_record_and_query() {
        let mut history = SkillHistory::new(10);
        history.record(SkillExecutionRecord {
            skill_name: "commit".to_string(),
            args: Some("fix bug".to_string()),
            success: true,
            duration_ms: 100,
            mode: SkillMode::Inline,
            timestamp_epoch_secs: 1000,
            error: None,
        });
        history.record(SkillExecutionRecord {
            skill_name: "review".to_string(),
            args: None,
            success: false,
            duration_ms: 200,
            mode: SkillMode::Fork,
            timestamp_epoch_secs: 1001,
            error: Some("timeout".to_string()),
        });

        assert_eq!(history.records().len(), 2);
        assert_eq!(history.count_for_skill("commit"), 1);
        assert_eq!(history.count_for_skill("review"), 1);
        assert_eq!(history.count_for_skill("missing"), 0);
    }

    #[test]
    fn test_skill_history_success_rate() {
        let mut history = SkillHistory::new(10);
        for i in 0..4 {
            history.record(SkillExecutionRecord {
                skill_name: "test".to_string(),
                args: None,
                success: i < 3, // 3 successes, 1 failure
                duration_ms: 100,
                mode: SkillMode::Inline,
                timestamp_epoch_secs: i as u64,
                error: if i >= 3 { Some("err".to_string()) } else { None },
            });
        }
        assert!((history.success_rate() - 0.75).abs() < 0.01);
    }

    #[test]
    fn test_skill_history_average_duration() {
        let mut history = SkillHistory::new(10);
        history.record(SkillExecutionRecord {
            skill_name: "a".to_string(),
            args: None,
            success: true,
            duration_ms: 100,
            mode: SkillMode::Inline,
            timestamp_epoch_secs: 0,
            error: None,
        });
        history.record(SkillExecutionRecord {
            skill_name: "b".to_string(),
            args: None,
            success: true,
            duration_ms: 200,
            mode: SkillMode::Inline,
            timestamp_epoch_secs: 1,
            error: None,
        });
        assert!((history.average_duration_ms() - 150.0).abs() < 0.01);
    }

    #[test]
    fn test_skill_history_max_records() {
        let mut history = SkillHistory::new(3);
        for i in 0..5 {
            history.record(SkillExecutionRecord {
                skill_name: format!("skill-{}", i),
                args: None,
                success: true,
                duration_ms: 10,
                mode: SkillMode::Inline,
                timestamp_epoch_secs: i as u64,
                error: None,
            });
        }
        assert_eq!(history.records().len(), 3);
        assert_eq!(history.records()[0].skill_name, "skill-2");
    }

    #[test]
    fn test_skill_history_recent() {
        let mut history = SkillHistory::new(10);
        for i in 0..5 {
            history.record(SkillExecutionRecord {
                skill_name: format!("s{}", i),
                args: None,
                success: true,
                duration_ms: 10,
                mode: SkillMode::Inline,
                timestamp_epoch_secs: i as u64,
                error: None,
            });
        }
        let recent = history.recent(2);
        assert_eq!(recent.len(), 2);
        assert_eq!(recent[0].skill_name, "s3");
        assert_eq!(recent[1].skill_name, "s4");
    }

    #[test]
    fn test_skill_history_format() {
        let mut history = SkillHistory::new(10);
        history.record(SkillExecutionRecord {
            skill_name: "commit".to_string(),
            args: Some("my args".to_string()),
            success: true,
            duration_ms: 55,
            mode: SkillMode::Inline,
            timestamp_epoch_secs: 0,
            error: None,
        });
        let formatted = history.format_history(5);
        assert!(formatted.contains("commit"));
        assert!(formatted.contains("55ms"));
        assert!(formatted.contains("Success rate"));
    }

    #[test]
    fn test_skill_history_clear() {
        let mut history = SkillHistory::new(10);
        history.record(SkillExecutionRecord {
            skill_name: "a".to_string(),
            args: None,
            success: true,
            duration_ms: 10,
            mode: SkillMode::Inline,
            timestamp_epoch_secs: 0,
            error: None,
        });
        history.clear();
        assert!(history.records().is_empty());
    }

    #[test]
    fn test_skill_chain_step_builder() {
        let step = SkillChainStep::new("commit")
            .with_args("fix bug")
            .with_var("branch", "main");
        assert_eq!(step.skill_name, "commit");
        assert_eq!(step.args.as_deref(), Some("fix bug"));
        assert_eq!(step.vars.get("branch"), Some(&"main".to_string()));
    }

    #[test]
    fn test_skill_chain_build() {
        let mut chain = SkillChain::new();
        chain.add_step(SkillChainStep::new("a"));
        chain.add_step(SkillChainStep::new("b"));
        assert_eq!(chain.len(), 2);
        assert!(!chain.is_empty());
        assert!(chain.stop_on_failure);
    }

    #[test]
    fn test_skill_chain_continue_on_failure() {
        let chain = SkillChain::new().with_continue_on_failure();
        assert!(!chain.stop_on_failure);
    }

    #[tokio::test]
    async fn test_execute_chain_success() {
        let mut executor = SkillExecutor::new();
        let skills = vec![
            make_skill("a", "Step A {{args}}", SkillMode::Inline),
            make_skill("b", "Step B {{args}}", SkillMode::Inline),
        ];
        let mut chain = SkillChain::new();
        chain.add_step(SkillChainStep::new("a").with_args("hello"));
        chain.add_step(SkillChainStep::new("b").with_args("world"));

        let result = executor.execute_chain(&skills, &chain).await;
        assert_eq!(result.completed_steps, 2);
        assert_eq!(result.total_steps, 2);
        assert!(result.all_succeeded());
    }

    #[tokio::test]
    async fn test_execute_chain_stop_on_failure() {
        let mut executor = SkillExecutor::new();
        let skills = vec![
            make_skill("a", "Step A {{args}}", SkillMode::Inline),
            make_skill("b", "Step B {{args}}", SkillMode::Inline),
        ];
        let mut chain = SkillChain::new();
        chain.add_step(SkillChainStep::new("missing_skill"));
        chain.add_step(SkillChainStep::new("b").with_args("world"));

        let result = executor.execute_chain(&skills, &chain).await;
        assert_eq!(result.completed_steps, 1);
        assert!(!result.all_succeeded());
    }

    #[tokio::test]
    async fn test_execute_chain_continue_on_failure() {
        let mut executor = SkillExecutor::new();
        let skills = vec![
            make_skill("b", "Step B {{args}}", SkillMode::Inline),
        ];
        let mut chain = SkillChain::new().with_continue_on_failure();
        chain.add_step(SkillChainStep::new("missing"));
        chain.add_step(SkillChainStep::new("b").with_args("ok"));

        let result = executor.execute_chain(&skills, &chain).await;
        assert_eq!(result.completed_steps, 2);
        assert_eq!(result.results.len(), 2);
        assert!(!result.results[0].success);
        assert!(result.results[1].success);
    }

    #[tokio::test]
    async fn test_execute_chain_passes_previous_output() {
        let mut executor = SkillExecutor::new();
        let skills = vec![
            make_skill("a", "first output", SkillMode::Inline),
            make_skill("b", "prev: {{previous_output}}", SkillMode::Inline),
        ];
        let mut chain = SkillChain::new();
        chain.add_step(SkillChainStep::new("a"));
        chain.add_step(SkillChainStep::new("b"));

        let result = executor.execute_chain(&skills, &chain).await;
        assert!(result.all_succeeded());
        assert!(result.results[1].output.contains("prev: first output"));
    }

    #[test]
    fn test_chain_result_format() {
        let result = SkillChainResult {
            results: vec![
                SkillResult::success("a", "out".to_string(), SkillMode::Inline),
                SkillResult::failure("b", "err".to_string()),
            ],
            completed_steps: 2,
            total_steps: 2,
            total_duration: Duration::from_millis(100),
        };
        let formatted = result.format();
        assert!(formatted.contains("2/2 steps"));
        assert!(formatted.contains("Step 1"));
        assert!(formatted.contains("Step 2"));
        assert!(formatted.contains("1 step(s) failed"));
    }

    #[test]
    fn test_extract_placeholders() {
        let placeholders = SkillExecutor::extract_placeholders(
            "Hello {{name}}, today is {{date}}. Use {{args}} with {{name}}.",
        );
        assert_eq!(placeholders, vec!["name", "date", "args"]);
    }

    #[test]
    fn test_extract_placeholders_empty() {
        let placeholders = SkillExecutor::extract_placeholders("No placeholders here.");
        assert!(placeholders.is_empty());
    }

    #[test]
    fn test_has_unresolved_placeholders() {
        let unresolved = SkillExecutor::has_unresolved_placeholders("Hello {{name}}, bye.");
        assert_eq!(unresolved, vec!["name"]);

        let none = SkillExecutor::has_unresolved_placeholders("All resolved.");
        assert!(none.is_empty());
    }

    #[test]
    fn test_is_recoverable_error() {
        assert!(SkillExecutor::is_recoverable_error("connection refused"));
        assert!(SkillExecutor::is_recoverable_error("Request timeout"));
        assert!(SkillExecutor::is_recoverable_error("rate limit exceeded"));
        assert!(!SkillExecutor::is_recoverable_error("invalid arguments"));
        assert!(!SkillExecutor::is_recoverable_error("skill not found"));
    }

    #[tokio::test]
    async fn test_execute_with_retry_immediate_success() {
        let mut executor = SkillExecutor::new();
        let skill = make_skill("ok", "Hello {{args}}", SkillMode::Inline);
        let result = executor.execute_with_retry(&skill, Some("world"), Some(3)).await;
        assert!(result.success);
    }

    #[test]
    fn test_format_result_with_style_full() {
        let result = SkillResult::success("test", "output".to_string(), SkillMode::Inline);
        let formatted = SkillExecutor::format_result_with_style(&result, OutputFormat::Full);
        assert!(formatted.contains("[Skill: test"));
    }

    #[test]
    fn test_format_result_with_style_raw() {
        let result = SkillResult::success("test", "raw output".to_string(), SkillMode::Inline);
        let formatted = SkillExecutor::format_result_with_style(&result, OutputFormat::Raw);
        assert_eq!(formatted, "raw output");
    }

    #[test]
    fn test_format_result_with_style_markdown() {
        let result = SkillResult::success("test", "content".to_string(), SkillMode::Inline);
        let formatted = SkillExecutor::format_result_with_style(&result, OutputFormat::Markdown);
        assert!(formatted.contains("## Skill: test"));
        assert!(formatted.contains("**Mode:** inline"));
        assert!(formatted.contains("content"));
    }

    #[test]
    fn test_format_result_with_style_markdown_failure() {
        let result = SkillResult::failure("test", "bad thing".to_string());
        let formatted = SkillExecutor::format_result_with_style(&result, OutputFormat::Markdown);
        assert!(formatted.contains("**Status:** Failed"));
        assert!(formatted.contains("bad thing"));
    }

    #[test]
    fn test_truncate_string() {
        assert_eq!(truncate_string("short", 10), "short");
        let truncated = truncate_string("a very long string here", 10);
        assert!(truncated.len() <= 10);
        assert!(truncated.ends_with("..."));
    }

    #[tokio::test]
    async fn test_execution_records_history() {
        let mut executor = SkillExecutor::new();
        let skill = make_skill("tracked", "Do {{args}}", SkillMode::Inline);
        executor.execute_skill(&skill, Some("thing")).await;
        executor.execute_skill(&skill, Some("other")).await;

        assert_eq!(executor.history().records().len(), 2);
        assert_eq!(executor.history().count_for_skill("tracked"), 2);
    }

    #[test]
    fn test_substitute_variables_cwd() {
        let result = SkillExecutor::substitute_variables(
            "Dir: {{cwd}}",
            "test",
            None,
            &HashMap::new(),
        );
        assert!(result.starts_with("Dir: "));
        assert!(!result.contains("{{cwd}}"));
    }

    #[test]
    fn test_substitute_variables_shell() {
        let result = SkillExecutor::substitute_variables(
            "Shell: {{shell}}",
            "test",
            None,
            &HashMap::new(),
        );
        assert!(result.starts_with("Shell: "));
        assert!(!result.contains("{{shell}}"));
    }
}
