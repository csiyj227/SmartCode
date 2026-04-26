//! `/version` command -- display version and build information

use async_trait::async_trait;
use super::types::*;

/// Display SmartCode version information.
pub struct VersionCommand;

impl VersionCommand {
    /// Return command metadata.
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "version",
            aliases: &["v"],
            description: "Display version information",
            usage: "/version",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for VersionCommand {
    async fn execute(&self, _args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let version = env!("CARGO_PKG_VERSION");
        let build_date = option_env!("BUILD_DATE").unwrap_or("unknown");
        let rust_version = option_env!("RUSTC_VERSION").unwrap_or("unknown");
        let os = std::env::consts::OS;
        let arch = std::env::consts::ARCH;

        let msg = format!(
            "SmartCode v{} ({})\nRust: {}\nOS: {} ({})",
            version, build_date, rust_version, os, arch
        );
        Ok(CommandResult::Message(msg))
    }
}
