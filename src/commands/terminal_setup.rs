//! `/terminal-setup` command -- detect terminal and show setup instructions

use async_trait::async_trait;
use super::types::*;

/// Detect terminal and show recommended setup.
pub struct TerminalSetupCommand;

impl TerminalSetupCommand {
    /// Return command metadata.
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "terminal-setup",
            aliases: &["terminal"],
            description: "Show terminal setup recommendations",
            usage: "/terminal-setup",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for TerminalSetupCommand {
    async fn execute(&self, _args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let term = std::env::var("TERM").unwrap_or_else(|_| "unknown".to_string());
        let term_program = std::env::var("TERM_PROGRAM").unwrap_or_else(|_| "unknown".to_string());

        let mut lines = Vec::new();
        lines.push("Terminal Setup".to_string());
        lines.push("--------------".to_string());
        lines.push(format!("TERM: {}", term));
        lines.push(format!("TERM_PROGRAM: {}", term_program));
        lines.push(String::new());

        match term_program.as_str() {
            "iTerm.app" | "iTerm2" => {
                lines.push("iTerm2 Recommended Setup:".to_string());
                lines.push("  Preferences > Keys > Key Bindings:".to_string());
                lines.push("    - Option+Left  -> Send Escape Sequence 'b' (word back)".to_string());
                lines.push("    - Option+Right -> Send Escape Sequence 'f' (word forward)".to_string());
                lines.push("    - Cmd+K        -> Send Hex Code 0x0c (clear screen)".to_string());
                lines.push(String::new());
                lines.push("  Preferences > Profiles > Terminal:".to_string());
                lines.push("    - Enable 'Unlimited scrollback'".to_string());
            }
            "Apple_Terminal" => {
                lines.push("Terminal.app Recommended Setup:".to_string());
                lines.push("  Preferences > Profiles > Keyboard:".to_string());
                lines.push("    - Check 'Use Option as Meta key'".to_string());
                lines.push(String::new());
                lines.push("  Note: Consider switching to iTerm2 for a better experience.".to_string());
            }
            "WezTerm" => {
                lines.push("WezTerm Recommended Setup:".to_string());
                lines.push("  Add to ~/.wezterm.lua:".to_string());
                lines.push("    config.enable_tab_bar = true".to_string());
                lines.push("    config.use_fancy_tab_bar = false".to_string());
            }
            _ => {
                lines.push("General Terminal Recommendations:".to_string());
                lines.push("  - Ensure UTF-8 encoding is enabled".to_string());
                lines.push("  - Use a Nerd Font for icon support".to_string());
                lines.push("  - Enable true color (24-bit) support if available".to_string());
            }
        }

        Ok(CommandResult::Message(lines.join("\n")))
    }
}
