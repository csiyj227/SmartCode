//! `/color` command -- set prompt bar color for the session

use async_trait::async_trait;
use super::types::*;

/// Set the prompt bar color.
pub struct ColorCommand;

impl ColorCommand {
    /// Return command metadata.
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "color",
            aliases: &[],
            description: "Set prompt bar color",
            usage: "/color <name|#hex>",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

/// Resolve a named color to a hex code, or validate a hex code.
fn resolve_color(input: &str) -> Option<(String, String)> {
    let lower = input.to_lowercase();
    match lower.as_str() {
        "red" => Some(("red".to_string(), "#FF0000".to_string())),
        "green" => Some(("green".to_string(), "#00FF00".to_string())),
        "blue" => Some(("blue".to_string(), "#0000FF".to_string())),
        "yellow" => Some(("yellow".to_string(), "#FFFF00".to_string())),
        "purple" => Some(("purple".to_string(), "#800080".to_string())),
        "cyan" => Some(("cyan".to_string(), "#00FFFF".to_string())),
        "orange" => Some(("orange".to_string(), "#FF8C00".to_string())),
        "white" => Some(("white".to_string(), "#FFFFFF".to_string())),
        "pink" => Some(("pink".to_string(), "#FF69B4".to_string())),
        _ => {
            // Try to parse as hex color
            let hex = if lower.starts_with('#') {
                lower.clone()
            } else {
                format!("#{}", lower)
            };
            if hex.len() == 7 && hex[1..].chars().all(|c| c.is_ascii_hexdigit()) {
                Some((hex.clone(), hex))
            } else {
                None
            }
        }
    }
}

#[async_trait]
impl CommandHandler for ColorCommand {
    async fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let args = args.trim();
        if args.is_empty() {
            let msg = "\
Available colors: red, green, blue, yellow, purple, cyan, orange, white, pink
Or use a hex code: /color #FF5733

Use /color <name|#hex> to set the prompt bar color.";
            return Ok(CommandResult::Message(msg.to_string()));
        }

        match resolve_color(args) {
            Some((name, hex)) => Ok(CommandResult::Message(format!(
                "Prompt bar color set to: {} ({})",
                name, hex
            ))),
            None => Err(format!(
                "Invalid color: '{}'. Use a color name (red, green, blue, ...) or hex code (#FF5733).",
                args
            )),
        }
    }
}
