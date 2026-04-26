//! Agent creation wizard for TUI
//!
//! A step-by-step wizard that guides the user through creating a new agent
//! configuration: Type -> Name -> Description -> Model -> Tools -> System Prompt -> Confirm.

use crossterm::event::{KeyCode, KeyEvent};

/// Wizard step identifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WizardStep {
    SelectType,
    EnterName,
    EnterDescription,
    SelectModel,
    SelectTools,
    EnterSystemPrompt,
    Confirm,
}

impl WizardStep {
    pub fn label(&self) -> &str {
        match self {
            WizardStep::SelectType => "Agent Type",
            WizardStep::EnterName => "Name",
            WizardStep::EnterDescription => "Description",
            WizardStep::SelectModel => "Model",
            WizardStep::SelectTools => "Tools",
            WizardStep::EnterSystemPrompt => "System Prompt",
            WizardStep::Confirm => "Confirm",
        }
    }

    fn all() -> &'static [WizardStep] {
        &[
            WizardStep::SelectType,
            WizardStep::EnterName,
            WizardStep::EnterDescription,
            WizardStep::SelectModel,
            WizardStep::SelectTools,
            WizardStep::EnterSystemPrompt,
            WizardStep::Confirm,
        ]
    }

    fn index(&self) -> usize {
        WizardStep::all().iter().position(|s| s == self).unwrap_or(0)
    }

    fn next(&self) -> Option<WizardStep> {
        let all = WizardStep::all();
        let idx = self.index();
        if idx + 1 < all.len() {
            Some(all[idx + 1])
        } else {
            None
        }
    }

    fn prev(&self) -> Option<WizardStep> {
        let all = WizardStep::all();
        let idx = self.index();
        if idx > 0 {
            Some(all[idx - 1])
        } else {
            None
        }
    }
}

/// Agent types matching SubAgentType enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentType {
    GeneralPurpose,
    Explore,
    Plan,
    SmartCodeGuide,
    StatuslineSetup,
    Verification,
}

impl AgentType {
    pub fn label(&self) -> &str {
        match self {
            AgentType::GeneralPurpose => "General Purpose",
            AgentType::Explore => "Explore",
            AgentType::Plan => "Plan",
            AgentType::SmartCodeGuide => "SmartCode Guide",
            AgentType::StatuslineSetup => "Statusline Setup",
            AgentType::Verification => "Verification",
        }
    }

    pub fn description(&self) -> &str {
        match self {
            AgentType::GeneralPurpose => "Full tool access for general tasks",
            AgentType::Explore => "Read-only tools for code exploration",
            AgentType::Plan => "Read-only + planning for design work",
            AgentType::SmartCodeGuide => "Answer SmartCode usage questions",
            AgentType::StatuslineSetup => "Configure statusline",
            AgentType::Verification => "Verify code changes",
        }
    }

    pub fn all() -> &'static [AgentType] {
        &[
            AgentType::GeneralPurpose,
            AgentType::Explore,
            AgentType::Plan,
            AgentType::SmartCodeGuide,
            AgentType::StatuslineSetup,
            AgentType::Verification,
        ]
    }
}

/// A tool entry for the tool selection step.
#[derive(Debug, Clone)]
pub struct ToolEntry {
    pub name: String,
    pub selected: bool,
}

/// The collected agent configuration from the wizard.
#[derive(Debug, Clone)]
pub struct AgentConfig {
    pub agent_type: AgentType,
    pub name: String,
    pub description: String,
    pub model: String,
    pub tools: Vec<String>,
    pub system_prompt: String,
}

/// Actions emitted by the wizard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WizardAction {
    /// Wizard completed, agent config ready.
    Complete,
    /// Wizard cancelled.
    Cancel,
}

/// Agent creation wizard.
///
/// Guides the user through a multi-step process to configure a new agent.
pub struct AgentWizard {
    step: WizardStep,
    // Type selection
    agent_types: Vec<AgentType>,
    type_index: usize,
    // Text inputs
    name_buffer: String,
    description_buffer: String,
    system_prompt_buffer: String,
    // Model selection
    available_models: Vec<String>,
    model_index: usize,
    // Tool selection
    tools: Vec<ToolEntry>,
    tool_index: usize,
}

impl AgentWizard {
    /// Create a new wizard with default available models and tools.
    pub fn new() -> Self {
        Self {
            step: WizardStep::SelectType,
            agent_types: AgentType::all().to_vec(),
            type_index: 0,
            name_buffer: String::new(),
            description_buffer: String::new(),
            system_prompt_buffer: String::new(),
            available_models: vec![
                "smartcode-opus-4-20250514".to_string(),
                "smartcode-sonnet-4-20250514".to_string(),
                "smartcode-haiku-35-20241022".to_string(),
            ],
            model_index: 0,
            tools: Vec::new(),
            tool_index: 0,
        }
    }

    /// Set available models.
    pub fn set_models(&mut self, models: Vec<String>) {
        self.available_models = models;
        self.model_index = 0;
    }

    /// Set available tools.
    pub fn set_tools(&mut self, tool_names: Vec<String>) {
        self.tools = tool_names
            .into_iter()
            .map(|name| ToolEntry {
                name,
                selected: false,
            })
            .collect();
        self.tool_index = 0;
    }

    /// Get the current wizard step.
    pub fn current_step(&self) -> WizardStep {
        self.step
    }

    /// Get step progress as (current, total).
    pub fn progress(&self) -> (usize, usize) {
        (self.step.index() + 1, WizardStep::all().len())
    }

    /// Build the final agent config (only valid on Confirm step).
    pub fn build_config(&self) -> AgentConfig {
        AgentConfig {
            agent_type: self.agent_types.get(self.type_index).copied().unwrap_or(AgentType::GeneralPurpose),
            name: self.name_buffer.clone(),
            description: self.description_buffer.clone(),
            model: self.available_models.get(self.model_index).cloned().unwrap_or_default(),
            tools: self
                .tools
                .iter()
                .filter(|t| t.selected)
                .map(|t| t.name.clone())
                .collect(),
            system_prompt: self.system_prompt_buffer.clone(),
        }
    }

    /// Render the wizard content as a string.
    pub fn render(&self) -> String {
        let (current, total) = self.progress();
        let mut lines = vec![
            format!("Agent Wizard - Step {} of {}: {}", current, total, self.step.label()),
            "=".repeat(60),
            String::new(),
        ];

        match self.step {
            WizardStep::SelectType => {
                lines.push("Select agent type:".to_string());
                lines.push(String::new());
                for (i, at) in self.agent_types.iter().enumerate() {
                    let indicator = if i == self.type_index { "> " } else { "  " };
                    lines.push(format!("{}{}", indicator, at.label()));
                    lines.push(format!("    {}", at.description()));
                }
            }
            WizardStep::EnterName => {
                lines.push("Enter agent name:".to_string());
                lines.push(String::new());
                lines.push(format!("  > {}_", self.name_buffer));
            }
            WizardStep::EnterDescription => {
                lines.push("Enter agent description:".to_string());
                lines.push(String::new());
                lines.push(format!("  > {}_", self.description_buffer));
            }
            WizardStep::SelectModel => {
                lines.push("Select model:".to_string());
                lines.push(String::new());
                for (i, model) in self.available_models.iter().enumerate() {
                    let indicator = if i == self.model_index { "> " } else { "  " };
                    lines.push(format!("{}{}", indicator, model));
                }
            }
            WizardStep::SelectTools => {
                lines.push("Select tools (Space to toggle):".to_string());
                lines.push(String::new());
                if self.tools.is_empty() {
                    lines.push("  No tools available.".to_string());
                } else {
                    for (i, tool) in self.tools.iter().enumerate() {
                        let indicator = if i == self.tool_index { "> " } else { "  " };
                        let checkbox = if tool.selected { "[x]" } else { "[ ]" };
                        lines.push(format!("{}{} {}", indicator, checkbox, tool.name));
                    }
                }
            }
            WizardStep::EnterSystemPrompt => {
                lines.push("Enter system prompt:".to_string());
                lines.push(String::new());
                lines.push(format!("  > {}_", self.system_prompt_buffer));
            }
            WizardStep::Confirm => {
                let config = self.build_config();
                lines.push("Review agent configuration:".to_string());
                lines.push(String::new());
                lines.push(format!("  Type:          {}", config.agent_type.label()));
                lines.push(format!("  Name:          {}", config.name));
                lines.push(format!("  Description:   {}", config.description));
                lines.push(format!("  Model:         {}", config.model));
                lines.push(format!("  Tools:         {}", config.tools.join(", ")));
                lines.push(format!(
                    "  System Prompt: {}",
                    if config.system_prompt.len() > 40 {
                        format!("{}...", &config.system_prompt[..40])
                    } else {
                        config.system_prompt.clone()
                    }
                ));
            }
        }

        lines.push(String::new());
        match self.step {
            WizardStep::SelectType | WizardStep::SelectModel => {
                lines.push(
                    "  [Up/Down] Navigate  [Enter] Next  [Esc] Cancel".to_string(),
                );
            }
            WizardStep::SelectTools => {
                lines.push(
                    "  [Up/Down] Navigate  [Space] Toggle  [Enter] Next  [Esc] Cancel".to_string(),
                );
            }
            WizardStep::Confirm => {
                lines.push(
                    "  [Enter] Create Agent  [Backspace] Go Back  [Esc] Cancel".to_string(),
                );
            }
            _ => {
                lines.push(
                    "  [Enter] Next  [Esc] Cancel".to_string(),
                );
            }
        }

        lines.join("\n")
    }

    /// Handle a key event and return an optional action.
    pub fn handle_input(&mut self, key: KeyEvent) -> Option<WizardAction> {
        match self.step {
            WizardStep::SelectType => self.handle_type_input(key),
            WizardStep::EnterName => self.handle_text_input(key, TextTarget::Name),
            WizardStep::EnterDescription => self.handle_text_input(key, TextTarget::Description),
            WizardStep::SelectModel => self.handle_model_input(key),
            WizardStep::SelectTools => self.handle_tools_input(key),
            WizardStep::EnterSystemPrompt => self.handle_text_input(key, TextTarget::SystemPrompt),
            WizardStep::Confirm => self.handle_confirm_input(key),
        }
    }

    fn handle_type_input(&mut self, key: KeyEvent) -> Option<WizardAction> {
        match key.code {
            KeyCode::Down | KeyCode::Char('j') => {
                if !self.agent_types.is_empty() {
                    self.type_index = (self.type_index + 1) % self.agent_types.len();
                }
                None
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if !self.agent_types.is_empty() {
                    self.type_index = if self.type_index == 0 {
                        self.agent_types.len() - 1
                    } else {
                        self.type_index - 1
                    };
                }
                None
            }
            KeyCode::Enter => {
                self.step = self.step.next().unwrap_or(self.step);
                None
            }
            KeyCode::Esc => Some(WizardAction::Cancel),
            _ => None,
        }
    }

    fn handle_text_input(&mut self, key: KeyEvent, target: TextTarget) -> Option<WizardAction> {
        let buffer = match target {
            TextTarget::Name => &mut self.name_buffer,
            TextTarget::Description => &mut self.description_buffer,
            TextTarget::SystemPrompt => &mut self.system_prompt_buffer,
        };

        match key.code {
            KeyCode::Enter => {
                self.step = self.step.next().unwrap_or(self.step);
                None
            }
            KeyCode::Esc => Some(WizardAction::Cancel),
            KeyCode::Backspace => {
                buffer.pop();
                None
            }
            KeyCode::Char(c) => {
                buffer.push(c);
                None
            }
            _ => None,
        }
    }

    fn handle_model_input(&mut self, key: KeyEvent) -> Option<WizardAction> {
        match key.code {
            KeyCode::Down | KeyCode::Char('j') => {
                if !self.available_models.is_empty() {
                    self.model_index = (self.model_index + 1) % self.available_models.len();
                }
                None
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if !self.available_models.is_empty() {
                    self.model_index = if self.model_index == 0 {
                        self.available_models.len() - 1
                    } else {
                        self.model_index - 1
                    };
                }
                None
            }
            KeyCode::Enter => {
                self.step = self.step.next().unwrap_or(self.step);
                None
            }
            KeyCode::Esc => Some(WizardAction::Cancel),
            _ => None,
        }
    }

    fn handle_tools_input(&mut self, key: KeyEvent) -> Option<WizardAction> {
        match key.code {
            KeyCode::Down | KeyCode::Char('j') => {
                if !self.tools.is_empty() {
                    self.tool_index = (self.tool_index + 1) % self.tools.len();
                }
                None
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if !self.tools.is_empty() {
                    self.tool_index = if self.tool_index == 0 {
                        self.tools.len() - 1
                    } else {
                        self.tool_index - 1
                    };
                }
                None
            }
            KeyCode::Char(' ') => {
                if let Some(tool) = self.tools.get_mut(self.tool_index) {
                    tool.selected = !tool.selected;
                }
                None
            }
            KeyCode::Enter => {
                self.step = self.step.next().unwrap_or(self.step);
                None
            }
            KeyCode::Esc => Some(WizardAction::Cancel),
            _ => None,
        }
    }

    fn handle_confirm_input(&mut self, key: KeyEvent) -> Option<WizardAction> {
        match key.code {
            KeyCode::Enter => Some(WizardAction::Complete),
            KeyCode::Backspace => {
                if let Some(prev) = self.step.prev() {
                    self.step = prev;
                }
                None
            }
            KeyCode::Esc => Some(WizardAction::Cancel),
            _ => None,
        }
    }
}

/// Internal enum to select which text buffer to modify.
enum TextTarget {
    Name,
    Description,
    SystemPrompt,
}

impl Default for AgentWizard {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    fn make_key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn test_new_wizard() {
        let wizard = AgentWizard::new();
        assert_eq!(wizard.current_step(), WizardStep::SelectType);
        assert_eq!(wizard.progress(), (1, 7));
    }

    #[test]
    fn test_type_navigation() {
        let mut wizard = AgentWizard::new();
        assert_eq!(wizard.type_index, 0);
        wizard.handle_input(make_key(KeyCode::Down));
        assert_eq!(wizard.type_index, 1);
        wizard.handle_input(make_key(KeyCode::Up));
        assert_eq!(wizard.type_index, 0);
        // wrap
        wizard.handle_input(make_key(KeyCode::Up));
        assert_eq!(wizard.type_index, 5);
    }

    #[test]
    fn test_step_progression() {
        let mut wizard = AgentWizard::new();
        // Type -> Name
        wizard.handle_input(make_key(KeyCode::Enter));
        assert_eq!(wizard.current_step(), WizardStep::EnterName);
        // Name -> Description
        wizard.handle_input(make_key(KeyCode::Enter));
        assert_eq!(wizard.current_step(), WizardStep::EnterDescription);
        // Description -> Model
        wizard.handle_input(make_key(KeyCode::Enter));
        assert_eq!(wizard.current_step(), WizardStep::SelectModel);
        // Model -> Tools
        wizard.handle_input(make_key(KeyCode::Enter));
        assert_eq!(wizard.current_step(), WizardStep::SelectTools);
        // Tools -> System Prompt
        wizard.handle_input(make_key(KeyCode::Enter));
        assert_eq!(wizard.current_step(), WizardStep::EnterSystemPrompt);
        // System Prompt -> Confirm
        wizard.handle_input(make_key(KeyCode::Enter));
        assert_eq!(wizard.current_step(), WizardStep::Confirm);
    }

    #[test]
    fn test_confirm_complete() {
        let mut wizard = AgentWizard::new();
        // Fast-forward to Confirm
        for _ in 0..6 {
            wizard.handle_input(make_key(KeyCode::Enter));
        }
        assert_eq!(wizard.current_step(), WizardStep::Confirm);
        let action = wizard.handle_input(make_key(KeyCode::Enter));
        assert_eq!(action, Some(WizardAction::Complete));
    }

    #[test]
    fn test_confirm_go_back() {
        let mut wizard = AgentWizard::new();
        for _ in 0..6 {
            wizard.handle_input(make_key(KeyCode::Enter));
        }
        assert_eq!(wizard.current_step(), WizardStep::Confirm);
        wizard.handle_input(make_key(KeyCode::Backspace));
        assert_eq!(wizard.current_step(), WizardStep::EnterSystemPrompt);
    }

    #[test]
    fn test_cancel_any_step() {
        let mut wizard = AgentWizard::new();
        let action = wizard.handle_input(make_key(KeyCode::Esc));
        assert_eq!(action, Some(WizardAction::Cancel));

        // Also works on other steps
        wizard.handle_input(make_key(KeyCode::Enter)); // go to Name
        let action = wizard.handle_input(make_key(KeyCode::Esc));
        assert_eq!(action, Some(WizardAction::Cancel));
    }

    #[test]
    fn test_text_input_name() {
        let mut wizard = AgentWizard::new();
        wizard.handle_input(make_key(KeyCode::Enter)); // go to Name
        wizard.handle_input(make_key(KeyCode::Char('M')));
        wizard.handle_input(make_key(KeyCode::Char('y')));
        assert_eq!(wizard.name_buffer, "My");
        wizard.handle_input(make_key(KeyCode::Backspace));
        assert_eq!(wizard.name_buffer, "M");
    }

    #[test]
    fn test_model_selection() {
        let mut wizard = AgentWizard::new();
        // go to Model step
        for _ in 0..3 {
            wizard.handle_input(make_key(KeyCode::Enter));
        }
        assert_eq!(wizard.current_step(), WizardStep::SelectModel);
        assert_eq!(wizard.model_index, 0);
        wizard.handle_input(make_key(KeyCode::Down));
        assert_eq!(wizard.model_index, 1);
    }

    #[test]
    fn test_tool_selection() {
        let mut wizard = AgentWizard::new();
        wizard.set_tools(vec!["Read".to_string(), "Write".to_string(), "Bash".to_string()]);
        // go to Tools step
        for _ in 0..4 {
            wizard.handle_input(make_key(KeyCode::Enter));
        }
        assert_eq!(wizard.current_step(), WizardStep::SelectTools);
        assert!(!wizard.tools[0].selected);
        wizard.handle_input(make_key(KeyCode::Char(' ')));
        assert!(wizard.tools[0].selected);
        wizard.handle_input(make_key(KeyCode::Down));
        wizard.handle_input(make_key(KeyCode::Char(' ')));
        assert!(wizard.tools[1].selected);

        let config = wizard.build_config();
        assert_eq!(config.tools, vec!["Read".to_string(), "Write".to_string()]);
    }

    #[test]
    fn test_build_config() {
        let mut wizard = AgentWizard::new();
        wizard.set_tools(vec!["Read".to_string()]);
        // Type
        wizard.handle_input(make_key(KeyCode::Down)); // Explore
        wizard.handle_input(make_key(KeyCode::Enter));
        // Name
        wizard.handle_input(make_key(KeyCode::Char('T')));
        wizard.handle_input(make_key(KeyCode::Enter));
        // Description
        wizard.handle_input(make_key(KeyCode::Char('D')));
        wizard.handle_input(make_key(KeyCode::Enter));
        // Model
        wizard.handle_input(make_key(KeyCode::Enter));
        // Tools
        wizard.handle_input(make_key(KeyCode::Char(' '))); // select Read
        wizard.handle_input(make_key(KeyCode::Enter));
        // System prompt
        wizard.handle_input(make_key(KeyCode::Char('S')));
        wizard.handle_input(make_key(KeyCode::Enter));

        let config = wizard.build_config();
        assert_eq!(config.agent_type, AgentType::Explore);
        assert_eq!(config.name, "T");
        assert_eq!(config.description, "D");
        assert_eq!(config.model, "smartcode-opus-4-20250514");
        assert_eq!(config.tools, vec!["Read"]);
        assert_eq!(config.system_prompt, "S");
    }

    #[test]
    fn test_set_models() {
        let mut wizard = AgentWizard::new();
        wizard.set_models(vec!["model-a".to_string(), "model-b".to_string()]);
        assert_eq!(wizard.available_models.len(), 2);
        assert_eq!(wizard.model_index, 0);
    }

    #[test]
    fn test_render_type_step() {
        let wizard = AgentWizard::new();
        let output = wizard.render();
        assert!(output.contains("Agent Wizard"));
        assert!(output.contains("Step 1 of 7"));
        assert!(output.contains("General Purpose"));
        assert!(output.contains("> "));
    }

    #[test]
    fn test_render_name_step() {
        let mut wizard = AgentWizard::new();
        wizard.handle_input(make_key(KeyCode::Enter));
        let output = wizard.render();
        assert!(output.contains("Step 2 of 7"));
        assert!(output.contains("Enter agent name"));
    }

    #[test]
    fn test_render_confirm_step() {
        let mut wizard = AgentWizard::new();
        for _ in 0..6 {
            wizard.handle_input(make_key(KeyCode::Enter));
        }
        let output = wizard.render();
        assert!(output.contains("Review agent configuration"));
        assert!(output.contains("Create Agent"));
    }

    #[test]
    fn test_render_tools_empty() {
        let mut wizard = AgentWizard::new();
        for _ in 0..4 {
            wizard.handle_input(make_key(KeyCode::Enter));
        }
        let output = wizard.render();
        assert!(output.contains("No tools available"));
    }

    #[test]
    fn test_default_impl() {
        let wizard = AgentWizard::default();
        assert_eq!(wizard.current_step(), WizardStep::SelectType);
    }

    #[test]
    fn test_wizard_step_labels() {
        assert_eq!(WizardStep::SelectType.label(), "Agent Type");
        assert_eq!(WizardStep::Confirm.label(), "Confirm");
    }

    #[test]
    fn test_agent_type_all() {
        let all = AgentType::all();
        assert_eq!(all.len(), 6);
    }

    #[test]
    fn test_agent_type_descriptions() {
        assert!(!AgentType::GeneralPurpose.description().is_empty());
        assert!(!AgentType::Explore.description().is_empty());
    }
}
