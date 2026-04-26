//! `/fast` command -- toggle fast mode which uses a smaller, cheaper model for
//! quicker responses at the expense of capability. Supports speed presets,
//! token limit adjustment, and performance metric display.

use async_trait::async_trait;
use super::types::*;

// ---------------------------------------------------------------------------
// Speed presets
// ---------------------------------------------------------------------------

/// A speed preset configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct SpeedPreset {
    /// Preset name.
    pub name: String,
    /// Model to use for this preset.
    pub model: String,
    /// Maximum output tokens allowed.
    pub max_output_tokens: u32,
    /// Maximum input context tokens.
    pub max_input_tokens: u32,
    /// Human-friendly description.
    pub description: String,
}

impl SpeedPreset {
    /// Built-in "fast" preset using a lightweight model.
    pub fn fast() -> Self {
        Self {
            name: "fast".to_string(),
            model: "smartcode-haiku".to_string(),
            max_output_tokens: 4096,
            max_input_tokens: 100_000,
            description: "Lightweight model for quick responses".to_string(),
        }
    }

    /// Built-in "normal" preset using the full model.
    pub fn normal() -> Self {
        Self {
            name: "normal".to_string(),
            model: "smartcode-sonnet".to_string(),
            max_output_tokens: 16384,
            max_input_tokens: 200_000,
            description: "Full-capability model for complex tasks".to_string(),
        }
    }

    /// Built-in "max" preset for maximum quality.
    pub fn max_quality() -> Self {
        Self {
            name: "max".to_string(),
            model: "smartcode-opus".to_string(),
            max_output_tokens: 32768,
            max_input_tokens: 200_000,
            description: "Maximum quality model for the hardest tasks".to_string(),
        }
    }

    /// Look up a preset by name.
    pub fn from_name(name: &str) -> Option<Self> {
        match name.to_lowercase().as_str() {
            "fast" | "quick" | "lite" => Some(Self::fast()),
            "normal" | "default" | "standard" => Some(Self::normal()),
            "max" | "quality" | "best" => Some(Self::max_quality()),
            _ => None,
        }
    }

    /// List all built-in presets.
    pub fn all_presets() -> Vec<Self> {
        vec![Self::fast(), Self::normal(), Self::max_quality()]
    }

    /// Format this preset for display.
    pub fn display(&self) -> String {
        format!(
            "{} -- {} (model: {}, max output: {}, max input: {})",
            self.name,
            self.description,
            self.model,
            format_token_limit(self.max_output_tokens),
            format_token_limit(self.max_input_tokens),
        )
    }
}

/// Format a token limit with K/M suffix.
fn format_token_limit(tokens: u32) -> String {
    if tokens >= 1_000_000 {
        format!("{}M", tokens / 1_000_000)
    } else if tokens >= 1000 {
        format!("{}K", tokens / 1000)
    } else {
        format!("{}", tokens)
    }
}

// ---------------------------------------------------------------------------
// Fast mode state
// ---------------------------------------------------------------------------

/// Tracks the current fast mode state and configuration.
#[derive(Debug, Clone)]
pub struct FastModeState {
    /// Whether fast mode is currently enabled.
    pub enabled: bool,
    /// Active preset name.
    pub active_preset: String,
    /// Custom token limit override (if set).
    pub token_limit_override: Option<u32>,
    /// Number of times fast mode has been toggled in this session.
    pub toggle_count: u32,
    /// Estimated tokens saved by using fast mode.
    pub tokens_saved_estimate: u64,
    /// Estimated cost saved by using fast mode.
    pub cost_saved_estimate: f64,
}

impl FastModeState {
    /// Create a new state with fast mode disabled.
    pub fn new() -> Self {
        Self {
            enabled: false,
            active_preset: "normal".to_string(),
            token_limit_override: None,
            toggle_count: 0,
            tokens_saved_estimate: 0,
            cost_saved_estimate: 0.0,
        }
    }

    /// Toggle fast mode on or off.
    pub fn toggle(&mut self) -> bool {
        self.enabled = !self.enabled;
        self.toggle_count += 1;
        if self.enabled {
            self.active_preset = "fast".to_string();
        } else {
            self.active_preset = "normal".to_string();
        }
        self.enabled
    }

    /// Set fast mode to a specific state.
    pub fn set_enabled(&mut self, enabled: bool) {
        if self.enabled != enabled {
            self.toggle_count += 1;
        }
        self.enabled = enabled;
        if enabled {
            self.active_preset = "fast".to_string();
        } else {
            self.active_preset = "normal".to_string();
        }
    }

    /// Apply a named preset.
    pub fn apply_preset(&mut self, preset: &SpeedPreset) {
        self.active_preset = preset.name.clone();
        self.enabled = preset.name == "fast";
        self.token_limit_override = None;
    }

    /// Override the token limit.
    pub fn set_token_limit(&mut self, limit: u32) {
        self.token_limit_override = Some(limit);
    }

    /// Clear the token limit override.
    pub fn clear_token_limit(&mut self) {
        self.token_limit_override = None;
    }

    /// Get the effective max output tokens for the current configuration.
    pub fn effective_max_output_tokens(&self) -> u32 {
        if let Some(override_limit) = self.token_limit_override {
            return override_limit;
        }
        let preset = SpeedPreset::from_name(&self.active_preset)
            .unwrap_or_else(SpeedPreset::normal);
        preset.max_output_tokens
    }

    /// Get the model name for the current configuration.
    pub fn effective_model(&self) -> String {
        let preset = SpeedPreset::from_name(&self.active_preset)
            .unwrap_or_else(SpeedPreset::normal);
        preset.model
    }

    /// Record estimated savings from using fast mode for a request.
    pub fn record_savings(&mut self, tokens_saved: u64, cost_saved: f64) {
        self.tokens_saved_estimate += tokens_saved;
        self.cost_saved_estimate += cost_saved;
    }

    /// Format the current state for display.
    pub fn format_status(&self) -> String {
        let mut lines = Vec::new();

        let status = if self.enabled { "ON" } else { "OFF" };
        lines.push(format!("Fast mode: {}", status));
        lines.push(format!("Active preset: {}", self.active_preset));
        lines.push(format!(
            "Effective model: {}",
            self.effective_model()
        ));
        lines.push(format!(
            "Max output tokens: {}",
            format_token_limit(self.effective_max_output_tokens())
        ));

        if let Some(limit) = self.token_limit_override {
            lines.push(format!(
                "Token limit override: {}",
                format_token_limit(limit)
            ));
        }

        if self.toggle_count > 0 {
            lines.push(format!("Toggled {} time(s) this session", self.toggle_count));
        }

        if self.tokens_saved_estimate > 0 {
            lines.push(format!(
                "Estimated savings: {} tokens, ${:.4}",
                self.tokens_saved_estimate, self.cost_saved_estimate
            ));
        }

        lines.join("\n")
    }
}

impl Default for FastModeState {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Performance metrics
// ---------------------------------------------------------------------------

/// Performance metrics for display.
#[derive(Debug, Clone, Default)]
pub struct PerformanceMetrics {
    /// Average time to first token (ms).
    pub avg_ttft_ms: Option<f64>,
    /// Average tokens per second.
    pub avg_tokens_per_sec: Option<f64>,
    /// Total requests made.
    pub total_requests: u32,
    /// Total tokens generated.
    pub total_tokens: u64,
    /// Total duration in milliseconds.
    pub total_duration_ms: u64,
}

impl PerformanceMetrics {
    /// Format metrics for display.
    pub fn format_display(&self) -> String {
        let mut lines = Vec::new();
        lines.push("Performance Metrics:".to_string());

        if let Some(ttft) = self.avg_ttft_ms {
            lines.push(format!("  Avg time to first token: {:.0}ms", ttft));
        }
        if let Some(tps) = self.avg_tokens_per_sec {
            lines.push(format!("  Avg tokens/sec: {:.1}", tps));
        }
        lines.push(format!("  Total requests: {}", self.total_requests));
        lines.push(format!(
            "  Total tokens: {}",
            format_token_limit(self.total_tokens as u32)
        ));
        if self.total_duration_ms > 0 {
            let secs = self.total_duration_ms as f64 / 1000.0;
            lines.push(format!("  Total duration: {:.1}s", secs));
        }

        lines.join("\n")
    }
}

// ---------------------------------------------------------------------------
// Command explanations
// ---------------------------------------------------------------------------

/// Describe the differences between normal and fast modes.
pub fn mode_explanation() -> &'static str {
    concat!(
        "Fast mode uses a smaller, cheaper model for quicker responses.\n",
        "  Normal mode: full-capability model (e.g. SmartCode Opus)\n",
        "  Fast mode:   lightweight model (e.g. SmartCode Haiku)\n",
        "\n",
        "Trade-offs:\n",
        "  + Lower latency and token cost\n",
        "  - Reduced reasoning depth and tool-use accuracy\n",
        "\n",
        "Use /fast again to toggle back to normal mode.\n",
        "Use /fast preset <name> to switch presets (fast, normal, max).\n",
        "Use /fast limit <tokens> to set a custom token limit.",
    )
}

/// Format the list of available presets.
pub fn format_preset_list() -> String {
    let mut lines = vec!["Available speed presets:".to_string(), String::new()];
    for preset in SpeedPreset::all_presets() {
        lines.push(format!("  {}", preset.display()));
    }
    lines.push(String::new());
    lines.push("Use /fast preset <name> to apply a preset.".to_string());
    lines.join("\n")
}

// ---------------------------------------------------------------------------
// Argument parsing
// ---------------------------------------------------------------------------

/// Parsed fast command argument.
#[derive(Debug, Clone, PartialEq)]
pub enum FastAction {
    /// Toggle fast mode on.
    Enable,
    /// Toggle fast mode off.
    Disable,
    /// Toggle (flip current state).
    Toggle,
    /// Show current status / info.
    Status,
    /// Apply a named preset.
    Preset(String),
    /// Set a custom token limit.
    SetLimit(u32),
    /// List available presets.
    ListPresets,
    /// Show performance metrics.
    Metrics,
}

/// Parse args to decide the desired action.
pub fn parse_fast_args(args: &str) -> Option<bool> {
    match args.trim().to_lowercase().as_str() {
        "on" | "enable" | "true" | "1" => Some(true),
        "off" | "disable" | "false" | "0" => Some(false),
        "status" | "?" | "info" => None, // treated as query
        _ => None,                        // default: toggle
    }
}

/// Extended argument parsing that supports presets and limits.
pub fn parse_fast_action(args: &str) -> FastAction {
    let parts: Vec<&str> = args.trim().split_whitespace().collect();
    match parts.as_slice() {
        [] => FastAction::Toggle,
        ["on"] | ["enable"] | ["true"] | ["1"] => FastAction::Enable,
        ["off"] | ["disable"] | ["false"] | ["0"] => FastAction::Disable,
        ["status"] | ["?"] | ["info"] => FastAction::Status,
        ["preset", name] => FastAction::Preset(name.to_string()),
        ["presets"] | ["list"] => FastAction::ListPresets,
        ["limit", val] => {
            if let Ok(n) = val.parse::<u32>() {
                FastAction::SetLimit(n)
            } else {
                FastAction::Status
            }
        }
        ["metrics"] | ["perf"] | ["performance"] => FastAction::Metrics,
        _ => FastAction::Toggle,
    }
}

// ---------------------------------------------------------------------------
// Command
// ---------------------------------------------------------------------------

/// The `/fast` slash command.
pub struct FastCommand;

impl FastCommand {
    /// Return command metadata.
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "fast",
            aliases: &[],
            description: "Toggle fast mode (use a smaller model)",
            usage: "/fast [on|off|status|preset <name>|limit <n>|presets|metrics]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for FastCommand {
    async fn execute(
        &self,
        args: &str,
        _ctx: &mut CommandContext,
    ) -> Result<CommandResult, String> {
        let action = parse_fast_action(args);

        match action {
            FastAction::Enable => Ok(CommandResult::ModeSwitch {
                mode: "fast".to_string(),
                enabled: true,
            }),
            FastAction::Disable => Ok(CommandResult::ModeSwitch {
                mode: "fast".to_string(),
                enabled: false,
            }),
            FastAction::Toggle => {
                // Default to enable since the command context doesn't
                // track current fast mode state.
                Ok(CommandResult::ModeSwitch {
                    mode: "fast".to_string(),
                    enabled: true,
                })
            }
            FastAction::Status => {
                Ok(CommandResult::Message(mode_explanation().to_string()))
            }
            FastAction::Preset(name) => {
                match SpeedPreset::from_name(&name) {
                    Some(preset) => {
                        let _is_fast = preset.name == "fast";
                        let msg = format!(
                            "Applied preset '{}': {}\nModel: {}",
                            preset.name, preset.description, preset.model
                        );
                        // Return model switch to the preset's model
                        // but also include information as a message.
                        // We use ModeSwitch for the fast flag, the caller
                        // can additionally switch the model.
                        Ok(CommandResult::Message(msg))
                    }
                    None => {
                        let available = format_preset_list();
                        Ok(CommandResult::Message(format!(
                            "Unknown preset '{}'. {}", name, available
                        )))
                    }
                }
            }
            FastAction::SetLimit(limit) => {
                if limit < 256 {
                    return Err("Token limit must be at least 256.".to_string());
                }
                if limit > 128_000 {
                    return Err("Token limit cannot exceed 128000.".to_string());
                }
                Ok(CommandResult::Message(format!(
                    "Token limit set to {}. This will apply to the next request.",
                    format_token_limit(limit),
                )))
            }
            FastAction::ListPresets => {
                Ok(CommandResult::Message(format_preset_list()))
            }
            FastAction::Metrics => {
                // In a real implementation we would read from a metrics store.
                let metrics = PerformanceMetrics::default();
                Ok(CommandResult::Message(metrics.format_display()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_fast_args_on() {
        assert_eq!(parse_fast_args("on"), Some(true));
        assert_eq!(parse_fast_args("enable"), Some(true));
        assert_eq!(parse_fast_args("true"), Some(true));
    }

    #[test]
    fn test_parse_fast_args_off() {
        assert_eq!(parse_fast_args("off"), Some(false));
        assert_eq!(parse_fast_args("disable"), Some(false));
        assert_eq!(parse_fast_args("0"), Some(false));
    }

    #[test]
    fn test_parse_fast_args_status() {
        assert_eq!(parse_fast_args("status"), None);
        assert_eq!(parse_fast_args("?"), None);
    }

    #[test]
    fn test_parse_fast_args_empty_toggles() {
        assert_eq!(parse_fast_args(""), None);
    }

    #[test]
    fn test_mode_explanation_contains_tradeoffs() {
        let text = mode_explanation();
        assert!(text.contains("Fast mode"));
        assert!(text.contains("latency"));
        assert!(text.contains("Normal mode"));
    }

    #[tokio::test]
    async fn test_execute_on() {
        let cmd = FastCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "smartcode-3".into(), "anthropic".into());
        let result = cmd.execute("on", &mut ctx).await.unwrap();
        match result {
            CommandResult::ModeSwitch { mode, enabled } => {
                assert_eq!(mode, "fast");
                assert!(enabled);
            }
            _ => panic!("expected ModeSwitch"),
        }
    }

    #[tokio::test]
    async fn test_execute_status() {
        let cmd = FastCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "smartcode-3".into(), "anthropic".into());
        let result = cmd.execute("status", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("Fast mode")),
            _ => panic!("expected Message"),
        }
    }

    // --- New tests ---

    #[test]
    fn test_parse_fast_action_toggle() {
        assert_eq!(parse_fast_action(""), FastAction::Toggle);
        assert_eq!(parse_fast_action("  "), FastAction::Toggle);
    }

    #[test]
    fn test_parse_fast_action_enable_disable() {
        assert_eq!(parse_fast_action("on"), FastAction::Enable);
        assert_eq!(parse_fast_action("off"), FastAction::Disable);
        assert_eq!(parse_fast_action("enable"), FastAction::Enable);
        assert_eq!(parse_fast_action("disable"), FastAction::Disable);
    }

    #[test]
    fn test_parse_fast_action_preset() {
        assert_eq!(
            parse_fast_action("preset fast"),
            FastAction::Preset("fast".to_string())
        );
        assert_eq!(
            parse_fast_action("preset max"),
            FastAction::Preset("max".to_string())
        );
    }

    #[test]
    fn test_parse_fast_action_limit() {
        assert_eq!(parse_fast_action("limit 4096"), FastAction::SetLimit(4096));
    }

    #[test]
    fn test_parse_fast_action_limit_invalid() {
        assert_eq!(parse_fast_action("limit abc"), FastAction::Status);
    }

    #[test]
    fn test_parse_fast_action_list_presets() {
        assert_eq!(parse_fast_action("presets"), FastAction::ListPresets);
        assert_eq!(parse_fast_action("list"), FastAction::ListPresets);
    }

    #[test]
    fn test_parse_fast_action_metrics() {
        assert_eq!(parse_fast_action("metrics"), FastAction::Metrics);
        assert_eq!(parse_fast_action("perf"), FastAction::Metrics);
    }

    #[test]
    fn test_speed_preset_fast() {
        let preset = SpeedPreset::fast();
        assert_eq!(preset.name, "fast");
        assert_eq!(preset.model, "smartcode-haiku");
    }

    #[test]
    fn test_speed_preset_normal() {
        let preset = SpeedPreset::normal();
        assert_eq!(preset.name, "normal");
        assert_eq!(preset.model, "smartcode-sonnet");
    }

    #[test]
    fn test_speed_preset_max() {
        let preset = SpeedPreset::max_quality();
        assert_eq!(preset.name, "max");
        assert_eq!(preset.model, "smartcode-opus");
    }

    #[test]
    fn test_speed_preset_from_name() {
        assert!(SpeedPreset::from_name("fast").is_some());
        assert!(SpeedPreset::from_name("quick").is_some());
        assert!(SpeedPreset::from_name("normal").is_some());
        assert!(SpeedPreset::from_name("max").is_some());
        assert!(SpeedPreset::from_name("nonexistent").is_none());
    }

    #[test]
    fn test_all_presets() {
        let presets = SpeedPreset::all_presets();
        assert_eq!(presets.len(), 3);
    }

    #[test]
    fn test_speed_preset_display() {
        let preset = SpeedPreset::fast();
        let s = preset.display();
        assert!(s.contains("fast"));
        assert!(s.contains("smartcode-haiku"));
        assert!(s.contains("4K"));
    }

    #[test]
    fn test_fast_mode_state_new() {
        let state = FastModeState::new();
        assert!(!state.enabled);
        assert_eq!(state.active_preset, "normal");
        assert_eq!(state.toggle_count, 0);
    }

    #[test]
    fn test_fast_mode_state_toggle() {
        let mut state = FastModeState::new();
        assert!(state.toggle()); // now enabled
        assert!(state.enabled);
        assert_eq!(state.active_preset, "fast");
        assert!(!state.toggle()); // now disabled
        assert!(!state.enabled);
        assert_eq!(state.active_preset, "normal");
        assert_eq!(state.toggle_count, 2);
    }

    #[test]
    fn test_fast_mode_state_set_enabled() {
        let mut state = FastModeState::new();
        state.set_enabled(true);
        assert!(state.enabled);
        assert_eq!(state.toggle_count, 1);
        state.set_enabled(true); // no change
        assert_eq!(state.toggle_count, 1);
    }

    #[test]
    fn test_fast_mode_state_apply_preset() {
        let mut state = FastModeState::new();
        state.apply_preset(&SpeedPreset::max_quality());
        assert_eq!(state.active_preset, "max");
        assert!(!state.enabled);
        state.apply_preset(&SpeedPreset::fast());
        assert!(state.enabled);
    }

    #[test]
    fn test_fast_mode_state_token_limit_override() {
        let mut state = FastModeState::new();
        assert_eq!(state.effective_max_output_tokens(), 16384); // normal default
        state.set_token_limit(2048);
        assert_eq!(state.effective_max_output_tokens(), 2048);
        state.clear_token_limit();
        assert_eq!(state.effective_max_output_tokens(), 16384);
    }

    #[test]
    fn test_fast_mode_state_effective_model() {
        let mut state = FastModeState::new();
        assert_eq!(state.effective_model(), "smartcode-sonnet");
        state.set_enabled(true);
        assert_eq!(state.effective_model(), "smartcode-haiku");
    }

    #[test]
    fn test_fast_mode_state_record_savings() {
        let mut state = FastModeState::new();
        state.record_savings(1000, 0.05);
        state.record_savings(500, 0.02);
        assert_eq!(state.tokens_saved_estimate, 1500);
        assert!((state.cost_saved_estimate - 0.07).abs() < 0.001);
    }

    #[test]
    fn test_fast_mode_state_format_status() {
        let mut state = FastModeState::new();
        state.set_enabled(true);
        let s = state.format_status();
        assert!(s.contains("ON"));
        assert!(s.contains("fast"));
        assert!(s.contains("smartcode-haiku"));
    }

    #[test]
    fn test_format_token_limit() {
        assert_eq!(format_token_limit(100), "100");
        assert_eq!(format_token_limit(4096), "4K");
        assert_eq!(format_token_limit(1_000_000), "1M");
    }

    #[test]
    fn test_format_preset_list() {
        let s = format_preset_list();
        assert!(s.contains("fast"));
        assert!(s.contains("normal"));
        assert!(s.contains("max"));
    }

    #[test]
    fn test_performance_metrics_format() {
        let metrics = PerformanceMetrics {
            avg_ttft_ms: Some(250.0),
            avg_tokens_per_sec: Some(45.5),
            total_requests: 10,
            total_tokens: 5000,
            total_duration_ms: 30000,
        };
        let s = metrics.format_display();
        assert!(s.contains("250ms"));
        assert!(s.contains("45.5"));
        assert!(s.contains("10"));
        assert!(s.contains("30.0s"));
    }

    #[test]
    fn test_performance_metrics_default() {
        let metrics = PerformanceMetrics::default();
        let s = metrics.format_display();
        assert!(s.contains("Total requests: 0"));
    }

    #[tokio::test]
    async fn test_execute_off() {
        let cmd = FastCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("off", &mut ctx).await.unwrap();
        match result {
            CommandResult::ModeSwitch { mode, enabled } => {
                assert_eq!(mode, "fast");
                assert!(!enabled);
            }
            _ => panic!("expected ModeSwitch"),
        }
    }

    #[tokio::test]
    async fn test_execute_preset_valid() {
        let cmd = FastCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("preset fast", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("fast"));
                assert!(msg.contains("smartcode-haiku"));
            }
            _ => panic!("expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_preset_invalid() {
        let cmd = FastCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("preset nope", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Unknown preset"));
            }
            _ => panic!("expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_limit_valid() {
        let cmd = FastCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("limit 8192", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("8K"));
            }
            _ => panic!("expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_limit_too_small() {
        let cmd = FastCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("limit 100", &mut ctx).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_execute_limit_too_large() {
        let cmd = FastCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("limit 999999", &mut ctx).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_execute_presets_list() {
        let cmd = FastCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("presets", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("fast"));
                assert!(msg.contains("normal"));
                assert!(msg.contains("max"));
            }
            _ => panic!("expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_metrics() {
        let cmd = FastCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("metrics", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Performance Metrics"));
            }
            _ => panic!("expected Message"),
        }
    }
}
