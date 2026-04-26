//! `/help` command -- display help information
//!
//! Without arguments: list all commands categorized by type.
//! With an argument: display detailed usage for a specific command.

use async_trait::async_trait;
use super::types::*;

/// Help command
pub struct HelpCommand;

/// Command category for grouping in help output
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Category {
    General,
    Model,
    Context,
    Session,
    Development,
    Configuration,
    Advanced,
}

impl Category {
    fn label(&self) -> &'static str {
        match self {
            Category::General => "General",
            Category::Model => "Model & Inference",
            Category::Context => "Context & Memory",
            Category::Session => "Session & History",
            Category::Development => "Development Tools",
            Category::Configuration => "Configuration",
            Category::Advanced => "Advanced",
        }
    }
}

/// Categorize a command by its name
fn categorize(name: &str) -> Category {
    match name {
        "help" | "clear" | "exit" | "copy" | "status" => Category::General,
        "model" | "fast" | "effort" | "plan" => Category::Model,
        "compact" | "context" | "memory" | "usage" => Category::Context,
        "session" | "resume" | "export" | "cost" | "stats" => Category::Session,
        "diff" | "files" | "branch" | "rewind" | "agents" | "tasks" => Category::Development,
        "config" | "permissions" | "doctor" | "theme" | "vim" | "hooks" => Category::Configuration,
        "mcp" | "skills" | "plugin" => Category::Advanced,
        _ => Category::Advanced,
    }
}

/// All known commands with their descriptions, for producing the full help listing.
/// This is a static list so the help command can display help without access to the registry.
const COMMANDS: &[(&str, &str, &str)] = &[
    ("help", "Display help information", "/help [command]"),
    ("clear", "Clear conversation history", "/clear"),
    ("compact", "Compress context window", "/compact [instructions]"),
    ("cost", "Show cost information", "/cost"),
    ("model", "Switch or view current model", "/model [model_name]"),
    ("config", "View or edit configuration", "/config [show|edit|set <key> <value>]"),
    ("doctor", "Run system diagnostics", "/doctor"),
    ("permissions", "Manage permission mode", "/permissions [default|approved|plan]"),
    ("resume", "Resume a previous session", "/resume [session_id]"),
    ("session", "Session management", "/session [list|switch|delete]"),
    ("context", "Context window usage", "/context"),
    ("diff", "Show file changes", "/diff [file_path]"),
    ("export", "Export conversation", "/export [json|md|txt]"),
    ("theme", "Switch theme", "/theme [name]"),
    ("vim", "Toggle vim mode", "/vim"),
    ("fast", "Toggle fast mode", "/fast"),
    ("memory", "View or add memory entries", "/memory [text]"),
    ("plan", "Toggle plan mode", "/plan"),
    ("hooks", "List registered hooks", "/hooks"),
    ("mcp", "MCP server management", "/mcp [enable|disable|reconnect] [server]"),
    ("files", "List tracked files", "/files"),
    ("status", "Git and session status", "/status"),
    ("skills", "List skills", "/skills"),
    ("usage", "Token usage statistics", "/usage"),
    ("branch", "Git branch info", "/branch"),
    ("rewind", "Undo recent changes", "/rewind"),
    ("exit", "Exit the application", "/exit"),
    ("copy", "Copy last response", "/copy"),
    ("plugin", "Plugin management", "/plugin"),
    ("agents", "List agents", "/agents"),
    ("tasks", "View task list", "/tasks"),
    ("effort", "Set reasoning effort", "/effort [low|medium|high]"),
    ("stats", "Session statistics", "/stats"),
];

impl HelpCommand {
    /// Return command metadata
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "help",
            aliases: &["h", "?"],
            description: "Display help information",
            usage: "/help [command]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }

    /// Build the full help text, organized by category
    fn build_full_help() -> String {
        let mut lines = Vec::with_capacity(64);
        lines.push("SmartCode -- Available Commands".to_string());
        lines.push("=".repeat(40));
        lines.push(String::new());

        // Group commands by category
        let mut groups: std::collections::BTreeMap<Category, Vec<(&str, &str, &str)>> =
            std::collections::BTreeMap::new();
        for &(name, desc, usage) in COMMANDS {
            let cat = categorize(name);
            groups.entry(cat).or_default().push((name, desc, usage));
        }

        for (cat, cmds) in &groups {
            lines.push(format!("[{}]", cat.label()));
            for &(name, desc, _usage) in cmds {
                lines.push(format!("  /{:<16} {}", name, desc));
            }
            lines.push(String::new());
        }

        lines.push("Type /help <command> for detailed usage of a specific command.".to_string());
        lines.join("\n")
    }

    /// Build help text for a specific command
    fn build_command_help(cmd_name: &str) -> Result<String, String> {
        let cmd_name = cmd_name.trim_start_matches('/');
        for &(name, desc, usage) in COMMANDS {
            if name == cmd_name {
                let mut lines = vec![
                    format!("Command: /{}", name),
                    format!("Description: {}", desc),
                    format!("Usage: {}", usage),
                ];
                // Add category
                let cat = categorize(name);
                lines.push(format!("Category: {}", cat.label()));
                return Ok(lines.join("\n"));
            }
        }
        Err(format!(
            "Unknown command: '{}'. Type /help to see all available commands.",
            cmd_name
        ))
    }
}

#[async_trait]
impl CommandHandler for HelpCommand {
    async fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let args = args.trim();
        if args.is_empty() {
            Ok(CommandResult::Message(Self::build_full_help()))
        } else {
            match Self::build_command_help(args) {
                Ok(msg) => Ok(CommandResult::Message(msg)),
                Err(e) => Err(e),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = HelpCommand::meta();
        assert_eq!(meta.name, "help");
        assert!(meta.aliases.contains(&"h"));
        assert!(meta.aliases.contains(&"?"));
        assert!(!meta.hidden);
    }

    #[test]
    fn test_full_help_contains_categories() {
        let help = HelpCommand::build_full_help();
        assert!(help.contains("[General]"));
        assert!(help.contains("[Model & Inference]"));
        assert!(help.contains("[Context & Memory]"));
        assert!(help.contains("[Session & History]"));
        assert!(help.contains("[Development Tools]"));
        assert!(help.contains("[Configuration]"));
    }

    #[test]
    fn test_full_help_contains_all_commands() {
        let help = HelpCommand::build_full_help();
        for &(name, _, _) in COMMANDS {
            assert!(
                help.contains(&format!("/{}", name)),
                "Help should contain /{}",
                name
            );
        }
    }

    #[test]
    fn test_command_help_found() {
        let result = HelpCommand::build_command_help("model");
        assert!(result.is_ok());
        let text = result.unwrap();
        assert!(text.contains("/model"));
        assert!(text.contains("model_name"));
    }

    #[test]
    fn test_command_help_with_slash_prefix() {
        let result = HelpCommand::build_command_help("/help");
        assert!(result.is_ok());
        assert!(result.unwrap().contains("/help"));
    }

    #[test]
    fn test_command_help_not_found() {
        let result = HelpCommand::build_command_help("nonexistent");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Unknown command"));
    }

    #[tokio::test]
    async fn test_execute_no_args() {
        let cmd = HelpCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "smartcode-3".into(), "anthropic".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("SmartCode"));
                assert!(msg.contains("/help"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_specific_command() {
        let cmd = HelpCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "smartcode-3".into(), "anthropic".into());
        let result = cmd.execute("exit", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("/exit"));
                assert!(msg.contains("Exit"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_unknown_command() {
        let cmd = HelpCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "smartcode-3".into(), "anthropic".into());
        let result = cmd.execute("foobar", &mut ctx).await;
        assert!(result.is_err());
    }

    #[test]
    fn test_categorize() {
        assert_eq!(categorize("help"), Category::General);
        assert_eq!(categorize("model"), Category::Model);
        assert_eq!(categorize("compact"), Category::Context);
        assert_eq!(categorize("session"), Category::Session);
        assert_eq!(categorize("diff"), Category::Development);
        assert_eq!(categorize("config"), Category::Configuration);
        assert_eq!(categorize("mcp"), Category::Advanced);
    }

    #[test]
    fn test_category_label() {
        assert_eq!(Category::General.label(), "General");
        assert_eq!(Category::Advanced.label(), "Advanced");
    }
}
