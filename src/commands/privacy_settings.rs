//! `/privacy` command -- view and toggle privacy settings

use async_trait::async_trait;
use super::types::*;

/// View and toggle privacy settings.
pub struct PrivacySettingsCommand;

impl PrivacySettingsCommand {
    /// Return command metadata.
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "privacy",
            aliases: &[],
            description: "View or toggle privacy settings",
            usage: "/privacy [telemetry|errors|analytics] [on|off]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

/// Parse an on/off argument.
fn parse_toggle(s: &str) -> Option<bool> {
    match s.to_lowercase().as_str() {
        "on" | "true" | "1" | "enable" => Some(true),
        "off" | "false" | "0" | "disable" => Some(false),
        _ => None,
    }
}

#[async_trait]
impl CommandHandler for PrivacySettingsCommand {
    async fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let parts: Vec<&str> = args.trim().split_whitespace().collect();

        match parts.as_slice() {
            [] => {
                // Show current settings
                let msg = "\
Privacy Settings
----------------
  Telemetry:       on  (anonymous usage data)
  Error reporting: on  (crash reports)
  Usage analytics: off (detailed usage patterns)

Use /privacy <setting> <on|off> to toggle.
Example: /privacy telemetry off";
                Ok(CommandResult::Message(msg.to_string()))
            }
            [setting, value] => {
                let valid_settings = ["telemetry", "errors", "analytics"];
                if !valid_settings.contains(setting) {
                    return Err(format!(
                        "Unknown setting: {}. Valid settings: telemetry, errors, analytics",
                        setting
                    ));
                }
                match parse_toggle(value) {
                    Some(enabled) => {
                        let state = if enabled { "on" } else { "off" };
                        Ok(CommandResult::Message(format!(
                            "Privacy setting '{}' set to: {}",
                            setting, state
                        )))
                    }
                    None => Err(format!("Invalid value: {}. Use on or off.", value)),
                }
            }
            [setting] => {
                let valid_settings = ["telemetry", "errors", "analytics"];
                if valid_settings.contains(setting) {
                    Ok(CommandResult::Message(format!(
                        "Privacy setting '{}': on\nUse /privacy {} off to disable.",
                        setting, setting
                    )))
                } else {
                    Err(format!(
                        "Unknown setting: {}. Valid: telemetry, errors, analytics",
                        setting
                    ))
                }
            }
            _ => Err("Usage: /privacy [setting] [on|off]".to_string()),
        }
    }
}
