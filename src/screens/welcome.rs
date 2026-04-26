//! First-run welcome screen
//!
//! Displays ASCII art logo, feature highlights, quick start guide,
//! and API key prompt flow on first run. Includes API key setup wizard,
//! model selection, permission mode selection, quick tutorial, config
//! file generation, and environment detection summary.

use crate::constants::product;

/// ASCII art logo for SmartCode.
const ASCII_LOGO: &str = r#"
   ____                       _    ____          _
  / ___| _ __ ___   __ _ _ __| |_ / ___|___   __| | ___
  \___ \| '_ ` _ \ / _` | '__| __| |   / _ \ / _` |/ _ \
   ___) | | | | | | (_| | |  | |_| |__| (_) | (_| |  __/
  |____/|_| |_| |_|\__,_|_|   \__|\____\___/ \__,_|\___|
"#;

/// Feature highlights shown on the welcome screen.
const FEATURE_HIGHLIGHTS: &[(&str, &str)] = &[
    ("AI-Powered Coding", "Intelligent code generation and editing"),
    ("Multi-Provider", "Works with Anthropic, OpenAI, and more"),
    ("Tool Integration", "Git, shell, file operations built in"),
    ("Memory System", "Persistent context across sessions"),
    ("Plugin Support", "Extend with custom plugins and skills"),
];

/// Quick start commands shown to new users.
const QUICK_START_COMMANDS: &[(&str, &str)] = &[
    ("smart-code init", "Initialize a new project"),
    ("smart-code chat", "Start an interactive chat session"),
    ("smart-code doctor", "Run diagnostics"),
    ("/help", "Show available commands in chat"),
    ("/settings", "Configure settings interactively"),
];

/// Available model providers for selection.
const MODEL_PROVIDERS: &[(&str, &str, &str)] = &[
    ("anthropic", "SmartCode Compatible", "ANTHROPIC_API_KEY"),
    ("openai", "OpenAI (GPT)", "OPENAI_API_KEY"),
    ("custom", "Custom/Local", "SMARTCODE_API_KEY"),
];

/// Permission modes for the application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PermissionMode {
    /// Ask before every tool use.
    Ask,
    /// Auto-approve safe operations (read, search), ask for writes.
    Balanced,
    /// Auto-approve all operations (for advanced users).
    YoloSwag,
}

impl PermissionMode {
    /// Parse from a string identifier.
    pub fn from_str_id(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "ask" | "safe" | "strict" => Some(Self::Ask),
            "balanced" | "default" | "normal" => Some(Self::Balanced),
            "yolo" | "auto" | "trust" => Some(Self::YoloSwag),
            _ => None,
        }
    }

    /// Label for display.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Ask => "Ask (safest)",
            Self::Balanced => "Balanced (recommended)",
            Self::YoloSwag => "Auto-approve (advanced)",
        }
    }

    /// Short description.
    pub fn description(&self) -> &'static str {
        match self {
            Self::Ask => "Prompt before every file write and shell command",
            Self::Balanced => "Auto-approve reads, prompt for writes and shell commands",
            Self::YoloSwag => "Auto-approve all operations without prompting",
        }
    }

    /// Return all permission modes.
    pub fn all() -> &'static [PermissionMode] {
        &[Self::Ask, Self::Balanced, Self::YoloSwag]
    }
}

impl std::fmt::Display for PermissionMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

/// Model selection entry.
#[derive(Debug, Clone)]
pub struct ModelSelection {
    pub provider_id: String,
    pub provider_name: String,
    pub env_var: String,
    pub api_key_set: bool,
}

/// Detected environment information.
#[derive(Debug, Clone)]
pub struct EnvironmentInfo {
    pub os: String,
    pub shell: String,
    pub home_dir: String,
    pub working_dir: String,
    pub git_available: bool,
    pub node_available: bool,
    pub cargo_available: bool,
    pub python_available: bool,
    pub editor: String,
    pub term: String,
}

impl EnvironmentInfo {
    /// Detect the current environment.
    pub fn detect() -> Self {
        let os = std::env::consts::OS.to_string();
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "unknown".to_string());
        let home_dir = std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .unwrap_or_else(|_| "unknown".to_string());
        let working_dir = std::env::current_dir()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| "unknown".to_string());

        let git_available = check_command("git", &["--version"]);
        let node_available = check_command("node", &["--version"]);
        let cargo_available = check_command("cargo", &["--version"]);
        let python_available =
            check_command("python3", &["--version"]) || check_command("python", &["--version"]);
        let editor = std::env::var("EDITOR")
            .or_else(|_| std::env::var("VISUAL"))
            .unwrap_or_else(|_| "none".to_string());
        let term = std::env::var("TERM").unwrap_or_else(|_| "unknown".to_string());

        Self {
            os,
            shell,
            home_dir,
            working_dir,
            git_available,
            node_available,
            cargo_available,
            python_available,
            editor,
            term,
        }
    }

    /// Format as a summary string for display.
    pub fn format_summary(&self) -> String {
        let mut out = String::from("  Environment:\n");
        out.push_str(&format!("    OS:          {}\n", self.os));
        out.push_str(&format!("    Shell:       {}\n", self.shell));
        out.push_str(&format!("    Home:        {}\n", self.home_dir));
        out.push_str(&format!("    Working Dir: {}\n", self.working_dir));
        out.push_str(&format!("    Editor:      {}\n", self.editor));
        out.push_str(&format!("    Terminal:    {}\n", self.term));
        out.push_str("    Tools:       ");
        let mut tools = Vec::new();
        if self.git_available {
            tools.push("git");
        }
        if self.node_available {
            tools.push("node");
        }
        if self.cargo_available {
            tools.push("cargo");
        }
        if self.python_available {
            tools.push("python");
        }
        if tools.is_empty() {
            out.push_str("none detected");
        } else {
            out.push_str(&tools.join(", "));
        }
        out.push('\n');
        out
    }
}

/// Generated configuration from the setup wizard.
#[derive(Debug, Clone)]
pub struct GeneratedConfig {
    pub provider: String,
    pub api_key_env: String,
    pub permission_mode: PermissionMode,
    pub project_name: String,
    pub settings_json: String,
    pub smartcode_md: String,
}

impl GeneratedConfig {
    /// Generate a configuration from wizard selections.
    pub fn from_wizard(
        provider: &str,
        permission_mode: PermissionMode,
        project_name: &str,
    ) -> Self {
        let api_key_env = MODEL_PROVIDERS
            .iter()
            .find(|(id, _, _)| *id == provider)
            .map(|(_, _, env)| env.to_string())
            .unwrap_or_else(|| "SMARTCODE_API_KEY".to_string());

        let perm_str = match &permission_mode {
            PermissionMode::Ask => "ask",
            PermissionMode::Balanced => "balanced",
            PermissionMode::YoloSwag => "auto",
        };

        let settings_json = format!(
            r#"{{
  "provider": "{}",
  "permission_mode": "{}",
  "project_name": "{}",
  "auto_compact": true,
  "max_turns": 50
}}"#,
            provider, perm_str, project_name
        );

        let smartcode_md = format!(
            "# {}\n\n\
             ## Project Overview\n\
             This project uses SmartCode as an AI coding assistant.\n\n\
             ## Guidelines\n\
             - Follow existing code patterns\n\
             - Write tests for new features\n\
             - Keep commits focused and well-described\n",
            project_name
        );

        Self {
            provider: provider.to_string(),
            api_key_env,
            permission_mode,
            project_name: project_name.to_string(),
            settings_json,
            smartcode_md,
        }
    }

    /// Validate the generated config for completeness.
    pub fn validate(&self) -> Result<(), Vec<String>> {
        let mut errors = Vec::new();
        if self.provider.is_empty() {
            errors.push("provider is required".to_string());
        }
        if self.project_name.is_empty() {
            errors.push("project_name is required".to_string());
        }
        if self.settings_json.is_empty() {
            errors.push("settings_json is empty".to_string());
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

/// Tutorial step shown during the quick tutorial.
#[derive(Debug, Clone)]
pub struct TutorialStep {
    pub title: String,
    pub description: String,
    pub example: Option<String>,
}

/// The quick tutorial content.
pub struct QuickTutorial;

impl QuickTutorial {
    /// Generate the tutorial steps.
    pub fn steps() -> Vec<TutorialStep> {
        vec![
            TutorialStep {
                title: "Starting a Chat".to_string(),
                description: "Run `smart-code chat` to begin an interactive session. \
                    Type your question or instruction and press Enter."
                    .to_string(),
                example: Some("$ smart-code chat\n> Explain how this function works".to_string()),
            },
            TutorialStep {
                title: "Using Tools".to_string(),
                description: "SmartCode can read files, run commands, and edit code. \
                    It will ask for permission before making changes."
                    .to_string(),
                example: Some(
                    "> Read src/main.rs and explain the entry point".to_string(),
                ),
            },
            TutorialStep {
                title: "Slash Commands".to_string(),
                description: "Use slash commands for quick actions: \
                    /help, /settings, /clear, /compact."
                    .to_string(),
                example: Some("> /help".to_string()),
            },
            TutorialStep {
                title: "Memory Files".to_string(),
                description: "Create a SMARTCODE.md file in your project root to give \
                    SmartCode persistent context about your project."
                    .to_string(),
                example: Some(
                    "$ echo '# My Project\\n\\nRust CLI tool' > SMARTCODE.md".to_string(),
                ),
            },
            TutorialStep {
                title: "Plugins".to_string(),
                description: "Extend SmartCode with plugins. Browse the marketplace \
                    with `smart-code plugin search` or install with \
                    `smart-code plugin install <name>`."
                    .to_string(),
                example: None,
            },
        ]
    }

    /// Render the tutorial as a formatted string.
    pub fn render() -> String {
        let steps = Self::steps();
        let mut output = String::from("\n  Quick Tutorial\n  ==============\n\n");

        for (i, step) in steps.iter().enumerate() {
            output.push_str(&format!("  {}. {}\n", i + 1, step.title));
            output.push_str(&format!("     {}\n", step.description));
            if let Some(example) = &step.example {
                output.push_str(&format!("     Example: {}\n", example));
            }
            output.push('\n');
        }

        output
    }
}

/// Welcome screen content and logic.
pub struct WelcomeScreen;

/// Welcome information displayed to the user.
#[derive(Debug)]
pub struct WelcomeInfo {
    pub product_name: String,
    pub version: String,
    pub setup_steps: Vec<SetupStep>,
}

/// A single setup step with name, description, and completion status.
#[derive(Debug)]
pub struct SetupStep {
    pub name: String,
    pub description: String,
    pub status: SetupStatus,
    pub fix_hint: Option<String>,
}

/// Status of a setup step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetupStatus {
    Complete,
    Incomplete,
    Skipped,
}

/// Input events the welcome screen can handle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WelcomeInput {
    /// User pressed Enter to continue
    Continue,
    /// User wants to set an API key
    SetApiKey(String),
    /// User wants to skip setup
    Skip,
    /// User pressed quit
    Quit,
    /// User selected a model provider
    SelectProvider(String),
    /// User selected a permission mode
    SelectPermissionMode(String),
    /// User wants to see the tutorial
    ShowTutorial,
    /// User wants to generate config files
    GenerateConfig { provider: String, project_name: String },
}

/// Result of handling an input event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WelcomeAction {
    /// Proceed to main application
    Proceed,
    /// Show a message and stay on welcome screen
    ShowMessage(String),
    /// Exit the application
    Exit,
    /// Show the tutorial
    ShowTutorial(String),
    /// Show generated config
    ConfigGenerated(String),
}

impl WelcomeScreen {
    /// Determine whether the welcome screen should be shown.
    ///
    /// Returns true if this appears to be a first run (no config directory
    /// and no prior session markers).
    pub fn should_show() -> bool {
        let markers = [".smartcode", "SMARTCODE.md", ".smartcode/settings.json"];
        !markers.iter().any(|m| std::path::Path::new(m).exists())
    }

    /// Generate welcome information including setup step status.
    pub fn generate() -> WelcomeInfo {
        let steps = vec![
            Self::check_api_key(),
            Self::check_config_dir(),
            Self::check_git(),
            Self::check_node(),
            Self::check_cargo(),
        ];

        WelcomeInfo {
            product_name: product::PRODUCT_NAME.to_string(),
            version: product::PRODUCT_VERSION.to_string(),
            setup_steps: steps,
        }
    }

    /// Detect available model providers and their API key status.
    pub fn detect_providers() -> Vec<ModelSelection> {
        MODEL_PROVIDERS
            .iter()
            .map(|(id, name, env_var)| ModelSelection {
                provider_id: id.to_string(),
                provider_name: name.to_string(),
                env_var: env_var.to_string(),
                api_key_set: std::env::var(env_var).is_ok(),
            })
            .collect()
    }

    /// Render the model selection screen.
    pub fn render_provider_selection() -> String {
        let providers = Self::detect_providers();
        let mut output = String::from("\n  Model Provider Selection\n  =======================\n\n");

        for (i, provider) in providers.iter().enumerate() {
            let status = if provider.api_key_set {
                "[CONFIGURED]"
            } else {
                "[NOT SET]   "
            };
            output.push_str(&format!(
                "    {}. {} {} (env: {})\n",
                i + 1,
                status,
                provider.provider_name,
                provider.env_var
            ));
        }
        output.push('\n');
        output.push_str("  Set your API key with: export <ENV_VAR>=<your-key>\n");
        output
    }

    /// Render the permission mode selection screen.
    pub fn render_permission_selection() -> String {
        let mut output =
            String::from("\n  Permission Mode Selection\n  ========================\n\n");

        for (i, mode) in PermissionMode::all().iter().enumerate() {
            output.push_str(&format!("    {}. {}\n", i + 1, mode.label()));
            output.push_str(&format!("       {}\n\n", mode.description()));
        }

        output
    }

    /// Render the full welcome screen as a string.
    pub fn render() -> String {
        let info = Self::generate();
        let mut output = String::new();

        // ASCII logo
        output.push_str(ASCII_LOGO);
        output.push('\n');

        // Version line
        output.push_str(&format!(
            "  {} v{}\n\n",
            info.product_name, info.version
        ));

        // Feature highlights
        output.push_str("  Features:\n");
        for (name, desc) in FEATURE_HIGHLIGHTS {
            output.push_str(&format!("    * {} - {}\n", name, desc));
        }
        output.push('\n');

        // Setup status
        output.push_str("  Setup Status:\n");
        for step in &info.setup_steps {
            let icon = match step.status {
                SetupStatus::Complete => "[PASS]",
                SetupStatus::Incomplete => "[TODO]",
                SetupStatus::Skipped => "[SKIP]",
            };
            output.push_str(&format!("    {} {} - {}\n", icon, step.name, step.description));
            if let Some(hint) = &step.fix_hint {
                output.push_str(&format!("         Hint: {}\n", hint));
            }
        }
        output.push('\n');

        // Quick start guide
        output.push_str("  Quick Start:\n");
        for (cmd, desc) in QUICK_START_COMMANDS {
            output.push_str(&format!("    {:24} {}\n", cmd, desc));
        }
        output.push('\n');

        // Final prompt
        let all_complete = info.setup_steps.iter().all(|s| s.status == SetupStatus::Complete);
        if all_complete {
            output.push_str("  All set! Press Enter to start.\n");
        } else {
            output.push_str("  Complete the setup steps above, then press Enter to continue.\n");
            output.push_str("  Or type 'skip' to proceed anyway.\n");
        }

        output
    }

    /// Render the full welcome screen with environment detection summary.
    pub fn render_full() -> String {
        let mut output = Self::render();
        output.push('\n');
        let env_info = EnvironmentInfo::detect();
        output.push_str(&env_info.format_summary());
        output
    }

    /// Format welcome info (legacy interface compatible with existing callers).
    pub fn format(info: &WelcomeInfo) -> String {
        let mut output = format!(
            "\n  Welcome to {} v{}\n\n",
            info.product_name, info.version
        );

        output.push_str("  Setup Status:\n");
        for step in &info.setup_steps {
            let icon = match step.status {
                SetupStatus::Complete => "[PASS]",
                SetupStatus::Incomplete => "[TODO]",
                SetupStatus::Skipped => "[SKIP]",
            };
            output.push_str(&format!("  {} {} - {}\n", icon, step.name, step.description));
        }

        let all_complete = info.setup_steps.iter().all(|s| s.status == SetupStatus::Complete);
        if all_complete {
            output.push_str("\n  All setup complete! Type /help for available commands.\n");
        } else {
            output.push_str("\n  Please complete the above configuration to get started.\n");
        }

        output
    }

    /// Handle a user input event on the welcome screen.
    pub fn handle_input(input: WelcomeInput) -> WelcomeAction {
        match input {
            WelcomeInput::Continue => WelcomeAction::Proceed,
            WelcomeInput::Skip => WelcomeAction::Proceed,
            WelcomeInput::Quit => WelcomeAction::Exit,
            WelcomeInput::SetApiKey(key) => {
                if key.trim().is_empty() {
                    WelcomeAction::ShowMessage("API key cannot be empty.".into())
                } else if key.len() < 10 {
                    WelcomeAction::ShowMessage("API key appears too short.".into())
                } else {
                    // In a real implementation this would persist the key
                    // API keys are typically ASCII, but use safe truncation defensively.
                    let key_start = crate::utils::truncate::safe_truncate(&key, 4);
                    let key_end_start = {
                        let mut i = key.len().saturating_sub(4);
                        while i < key.len() && !key.is_char_boundary(i) {
                            i += 1;
                        }
                        i
                    };
                    WelcomeAction::ShowMessage(format!(
                        "API key set ({}...{}). Press Enter to continue.",
                        key_start,
                        &key[key_end_start..]
                    ))
                }
            }
            WelcomeInput::SelectProvider(provider) => {
                let valid = MODEL_PROVIDERS.iter().any(|(id, _, _)| *id == provider.as_str());
                if valid {
                    WelcomeAction::ShowMessage(format!("Provider '{}' selected.", provider))
                } else {
                    WelcomeAction::ShowMessage(format!(
                        "Unknown provider '{}'. Choose from: {}",
                        provider,
                        MODEL_PROVIDERS
                            .iter()
                            .map(|(id, _, _)| *id)
                            .collect::<Vec<_>>()
                            .join(", ")
                    ))
                }
            }
            WelcomeInput::SelectPermissionMode(mode) => {
                match PermissionMode::from_str_id(&mode) {
                    Some(pm) => WelcomeAction::ShowMessage(format!(
                        "Permission mode set to: {}",
                        pm.label()
                    )),
                    None => WelcomeAction::ShowMessage(format!(
                        "Unknown permission mode '{}'. Choose: ask, balanced, or yolo.",
                        mode
                    )),
                }
            }
            WelcomeInput::ShowTutorial => {
                WelcomeAction::ShowTutorial(QuickTutorial::render())
            }
            WelcomeInput::GenerateConfig {
                provider,
                project_name,
            } => {
                let config = GeneratedConfig::from_wizard(
                    &provider,
                    PermissionMode::Balanced,
                    &project_name,
                );
                match config.validate() {
                    Ok(()) => {
                        let msg = format!(
                            "Config generated for '{}' with provider '{}'.\n\
                             settings.json and SMARTCODE.md ready to write.",
                            config.project_name, config.provider
                        );
                        WelcomeAction::ConfigGenerated(msg)
                    }
                    Err(errors) => WelcomeAction::ShowMessage(format!(
                        "Config generation failed: {}",
                        errors.join("; ")
                    )),
                }
            }
        }
    }

    fn check_api_key() -> SetupStep {
        let has_key = std::env::var("ANTHROPIC_API_KEY").is_ok()
            || std::env::var("OPENAI_API_KEY").is_ok()
            || std::env::var("SMARTCODE_API_KEY").is_ok();
        SetupStep {
            name: "API Key".to_string(),
            description: if has_key {
                "Configured".to_string()
            } else {
                "Not set (set ANTHROPIC_API_KEY or OPENAI_API_KEY)".to_string()
            },
            status: if has_key {
                SetupStatus::Complete
            } else {
                SetupStatus::Incomplete
            },
            fix_hint: if has_key {
                None
            } else {
                Some("export ANTHROPIC_API_KEY=sk-ant-...".to_string())
            },
        }
    }

    fn check_config_dir() -> SetupStep {
        let has_config =
            std::path::Path::new(".smartcode").exists() || std::path::Path::new("SMARTCODE.md").exists();
        SetupStep {
            name: "Project Config".to_string(),
            description: if has_config {
                "Initialized".to_string()
            } else {
                "Run smart-code init to initialize".to_string()
            },
            status: if has_config {
                SetupStatus::Complete
            } else {
                SetupStatus::Incomplete
            },
            fix_hint: if has_config {
                None
            } else {
                Some("smart-code init".to_string())
            },
        }
    }

    fn check_git() -> SetupStep {
        let has_git = std::process::Command::new("git")
            .args(["rev-parse", "--is-inside-work-tree"])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        SetupStep {
            name: "Git".to_string(),
            description: if has_git {
                "Git repository detected".to_string()
            } else {
                "Not inside a git repository".to_string()
            },
            status: if has_git {
                SetupStatus::Complete
            } else {
                SetupStatus::Skipped
            },
            fix_hint: if has_git {
                None
            } else {
                Some("git init".to_string())
            },
        }
    }

    fn check_node() -> SetupStep {
        let has_node = std::process::Command::new("node")
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        SetupStep {
            name: "Node.js".to_string(),
            description: if has_node {
                "Available".to_string()
            } else {
                "Not found (optional)".to_string()
            },
            status: if has_node {
                SetupStatus::Complete
            } else {
                SetupStatus::Skipped
            },
            fix_hint: None,
        }
    }

    fn check_cargo() -> SetupStep {
        let has_cargo = std::process::Command::new("cargo")
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        SetupStep {
            name: "Cargo".to_string(),
            description: if has_cargo {
                "Available".to_string()
            } else {
                "Not found (optional)".to_string()
            },
            status: if has_cargo {
                SetupStatus::Complete
            } else {
                SetupStatus::Skipped
            },
            fix_hint: None,
        }
    }
}

/// Helper to check if a command is available.
fn check_command(cmd: &str, args: &[&str]) -> bool {
    std::process::Command::new(cmd)
        .args(args)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_welcome_generate() {
        let info = WelcomeScreen::generate();
        assert!(!info.product_name.is_empty());
        assert!(!info.version.is_empty());
        assert_eq!(info.setup_steps.len(), 5);
    }

    #[test]
    fn test_welcome_format() {
        let info = WelcomeScreen::generate();
        let formatted = WelcomeScreen::format(&info);
        assert!(formatted.contains(&info.product_name));
        assert!(formatted.contains("Setup Status"));
    }

    #[test]
    fn test_welcome_render_contains_logo() {
        let rendered = WelcomeScreen::render();
        assert!(rendered.contains("SmartCode"));
        assert!(rendered.contains("Features"));
        assert!(rendered.contains("Quick Start"));
    }

    #[test]
    fn test_setup_step_status_equality() {
        assert_eq!(SetupStatus::Complete, SetupStatus::Complete);
        assert_ne!(SetupStatus::Complete, SetupStatus::Incomplete);
        assert_ne!(SetupStatus::Incomplete, SetupStatus::Skipped);
    }

    #[test]
    fn test_handle_input_continue() {
        assert_eq!(
            WelcomeScreen::handle_input(WelcomeInput::Continue),
            WelcomeAction::Proceed
        );
    }

    #[test]
    fn test_handle_input_skip() {
        assert_eq!(
            WelcomeScreen::handle_input(WelcomeInput::Skip),
            WelcomeAction::Proceed
        );
    }

    #[test]
    fn test_handle_input_quit() {
        assert_eq!(
            WelcomeScreen::handle_input(WelcomeInput::Quit),
            WelcomeAction::Exit
        );
    }

    #[test]
    fn test_handle_input_empty_api_key() {
        let action = WelcomeScreen::handle_input(WelcomeInput::SetApiKey("".into()));
        match action {
            WelcomeAction::ShowMessage(msg) => assert!(msg.contains("empty")),
            _ => panic!("Expected ShowMessage"),
        }
    }

    #[test]
    fn test_handle_input_short_api_key() {
        let action = WelcomeScreen::handle_input(WelcomeInput::SetApiKey("short".into()));
        match action {
            WelcomeAction::ShowMessage(msg) => assert!(msg.contains("too short")),
            _ => panic!("Expected ShowMessage"),
        }
    }

    #[test]
    fn test_handle_input_valid_api_key() {
        let action =
            WelcomeScreen::handle_input(WelcomeInput::SetApiKey("sk-abcdefghij1234567890".into()));
        match action {
            WelcomeAction::ShowMessage(msg) => assert!(msg.contains("API key set")),
            _ => panic!("Expected ShowMessage"),
        }
    }

    #[test]
    fn test_ascii_logo_not_empty() {
        assert!(!ASCII_LOGO.is_empty());
        assert!(ASCII_LOGO.contains("____"));
    }

    #[test]
    fn test_feature_highlights_populated() {
        assert!(FEATURE_HIGHLIGHTS.len() >= 3);
    }

    // ---- New tests ----

    #[test]
    fn test_permission_mode_from_str() {
        assert_eq!(
            PermissionMode::from_str_id("ask"),
            Some(PermissionMode::Ask)
        );
        assert_eq!(
            PermissionMode::from_str_id("balanced"),
            Some(PermissionMode::Balanced)
        );
        assert_eq!(
            PermissionMode::from_str_id("yolo"),
            Some(PermissionMode::YoloSwag)
        );
        assert_eq!(
            PermissionMode::from_str_id("safe"),
            Some(PermissionMode::Ask)
        );
        assert_eq!(
            PermissionMode::from_str_id("default"),
            Some(PermissionMode::Balanced)
        );
        assert_eq!(PermissionMode::from_str_id("unknown"), None);
    }

    #[test]
    fn test_permission_mode_display() {
        assert_eq!(format!("{}", PermissionMode::Ask), "Ask (safest)");
        assert_eq!(
            format!("{}", PermissionMode::Balanced),
            "Balanced (recommended)"
        );
        assert!(format!("{}", PermissionMode::YoloSwag).contains("advanced"));
    }

    #[test]
    fn test_permission_mode_all() {
        let modes = PermissionMode::all();
        assert_eq!(modes.len(), 3);
    }

    #[test]
    fn test_detect_providers() {
        let providers = WelcomeScreen::detect_providers();
        assert_eq!(providers.len(), 3);
        assert_eq!(providers[0].provider_id, "anthropic");
        assert_eq!(providers[1].provider_id, "openai");
        assert_eq!(providers[2].provider_id, "custom");
    }

    #[test]
    fn test_render_provider_selection() {
        let output = WelcomeScreen::render_provider_selection();
        assert!(output.contains("Model Provider Selection"));
        assert!(output.contains("Anthropic"));
        assert!(output.contains("OpenAI"));
    }

    #[test]
    fn test_render_permission_selection() {
        let output = WelcomeScreen::render_permission_selection();
        assert!(output.contains("Permission Mode"));
        assert!(output.contains("Ask"));
        assert!(output.contains("Balanced"));
    }

    #[test]
    fn test_environment_info_detect() {
        let info = EnvironmentInfo::detect();
        assert!(!info.os.is_empty());
        // Shell might be "unknown" in CI, but should not panic
    }

    #[test]
    fn test_environment_info_format_summary() {
        let info = EnvironmentInfo {
            os: "linux".to_string(),
            shell: "/bin/bash".to_string(),
            home_dir: "/home/test".to_string(),
            working_dir: "/tmp".to_string(),
            git_available: true,
            node_available: false,
            cargo_available: true,
            python_available: false,
            editor: "vim".to_string(),
            term: "xterm-256color".to_string(),
        };
        let summary = info.format_summary();
        assert!(summary.contains("linux"));
        assert!(summary.contains("/bin/bash"));
        assert!(summary.contains("git"));
        assert!(summary.contains("cargo"));
        assert!(!summary.contains("node"));
    }

    #[test]
    fn test_generated_config_from_wizard() {
        let config = GeneratedConfig::from_wizard("anthropic", PermissionMode::Balanced, "my-app");
        assert_eq!(config.provider, "anthropic");
        assert_eq!(config.api_key_env, "ANTHROPIC_API_KEY");
        assert_eq!(config.project_name, "my-app");
        assert!(config.settings_json.contains("anthropic"));
        assert!(config.settings_json.contains("balanced"));
        assert!(config.smartcode_md.contains("my-app"));
    }

    #[test]
    fn test_generated_config_validate_ok() {
        let config = GeneratedConfig::from_wizard("openai", PermissionMode::Ask, "test-proj");
        assert!(config.validate().is_ok());
    }

    #[test]
    fn test_generated_config_validate_empty_provider() {
        let config = GeneratedConfig {
            provider: "".to_string(),
            api_key_env: "KEY".to_string(),
            permission_mode: PermissionMode::Ask,
            project_name: "test".to_string(),
            settings_json: "{}".to_string(),
            smartcode_md: "# test".to_string(),
        };
        assert!(config.validate().is_err());
    }

    #[test]
    fn test_quick_tutorial_steps() {
        let steps = QuickTutorial::steps();
        assert!(steps.len() >= 4);
        assert!(steps[0].title.contains("Chat"));
    }

    #[test]
    fn test_quick_tutorial_render() {
        let rendered = QuickTutorial::render();
        assert!(rendered.contains("Quick Tutorial"));
        assert!(rendered.contains("Starting a Chat"));
        assert!(rendered.contains("Slash Commands"));
    }

    #[test]
    fn test_handle_input_select_valid_provider() {
        let action =
            WelcomeScreen::handle_input(WelcomeInput::SelectProvider("anthropic".into()));
        match action {
            WelcomeAction::ShowMessage(msg) => assert!(msg.contains("anthropic")),
            _ => panic!("Expected ShowMessage"),
        }
    }

    #[test]
    fn test_handle_input_select_invalid_provider() {
        let action =
            WelcomeScreen::handle_input(WelcomeInput::SelectProvider("invalid".into()));
        match action {
            WelcomeAction::ShowMessage(msg) => assert!(msg.contains("Unknown provider")),
            _ => panic!("Expected ShowMessage"),
        }
    }

    #[test]
    fn test_handle_input_select_permission_mode() {
        let action =
            WelcomeScreen::handle_input(WelcomeInput::SelectPermissionMode("balanced".into()));
        match action {
            WelcomeAction::ShowMessage(msg) => assert!(msg.contains("Balanced")),
            _ => panic!("Expected ShowMessage"),
        }
    }

    #[test]
    fn test_handle_input_show_tutorial() {
        let action = WelcomeScreen::handle_input(WelcomeInput::ShowTutorial);
        match action {
            WelcomeAction::ShowTutorial(content) => {
                assert!(content.contains("Tutorial"));
            }
            _ => panic!("Expected ShowTutorial"),
        }
    }

    #[test]
    fn test_handle_input_generate_config() {
        let action = WelcomeScreen::handle_input(WelcomeInput::GenerateConfig {
            provider: "anthropic".to_string(),
            project_name: "my-project".to_string(),
        });
        match action {
            WelcomeAction::ConfigGenerated(msg) => {
                assert!(msg.contains("my-project"));
                assert!(msg.contains("anthropic"));
            }
            _ => panic!("Expected ConfigGenerated"),
        }
    }

    #[test]
    fn test_handle_input_generate_config_empty_fails() {
        let action = WelcomeScreen::handle_input(WelcomeInput::GenerateConfig {
            provider: "".to_string(),
            project_name: "".to_string(),
        });
        match action {
            WelcomeAction::ShowMessage(msg) => {
                assert!(msg.contains("failed"));
            }
            _ => panic!("Expected ShowMessage with failure"),
        }
    }

    #[test]
    fn test_render_full_includes_environment() {
        let rendered = WelcomeScreen::render_full();
        assert!(rendered.contains("Environment"));
        assert!(rendered.contains("OS:"));
    }
}
