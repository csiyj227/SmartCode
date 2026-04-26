use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Category that a command belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CommandCategory {
    Navigation,
    Session,
    Model,
    Output,
    Development,
    System,
    Custom,
}

/// Source from which a command was loaded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CommandSource {
    Builtin,
    Skill(String),
    Plugin(String),
    Custom,
}

/// A prompt-based command definition.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptCommand {
    /// The slash-command name (e.g. "help", "compact").
    pub name: String,
    /// Human-readable description of the command.
    pub description: String,
    /// Optional hint text for expected arguments.
    pub args_hint: Option<String>,
    /// Whether users can invoke this command directly.
    pub is_user_invocable: bool,
    /// The category this command belongs to.
    pub category: CommandCategory,
}

/// A fully resolved local command with its origin.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalCommand {
    /// The underlying prompt command definition.
    pub command: PromptCommand,
    /// Where the command was loaded from.
    pub source: CommandSource,
}

/// Runtime context provided when executing a command.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandExecutionContext {
    /// Active session identifier.
    pub session_id: String,
    /// Current working directory.
    pub cwd: String,
    /// Active model name.
    pub model: String,
    /// Raw argument string passed to the command.
    pub args: String,
    /// Additional key-value flags.
    pub flags: HashMap<String, String>,
}

impl PromptCommand {
    /// Create a new PromptCommand with required fields.
    pub fn new(name: &str, description: &str, category: CommandCategory) -> Self {
        Self {
            name: name.to_string(),
            description: description.to_string(),
            args_hint: None,
            is_user_invocable: true,
            category,
        }
    }
}

impl CommandExecutionContext {
    /// Create a minimal execution context.
    pub fn new(session_id: &str, cwd: &str, model: &str) -> Self {
        Self {
            session_id: session_id.to_string(),
            cwd: cwd.to_string(),
            model: model.to_string(),
            args: String::new(),
            flags: HashMap::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_prompt_command_new() {
        let cmd = PromptCommand::new("help", "Show help", CommandCategory::System);
        assert_eq!(cmd.name, "help");
        assert_eq!(cmd.description, "Show help");
        assert!(cmd.is_user_invocable);
        assert!(cmd.args_hint.is_none());
    }

    #[test]
    fn test_local_command_with_source() {
        let cmd = LocalCommand {
            command: PromptCommand::new("deploy", "Deploy project", CommandCategory::Development),
            source: CommandSource::Plugin("my-plugin".to_string()),
        };
        assert_eq!(cmd.source, CommandSource::Plugin("my-plugin".to_string()));
    }

    #[test]
    fn test_command_execution_context() {
        let ctx = CommandExecutionContext::new("sess-1", "/home/user", "smartcode-3");
        assert_eq!(ctx.session_id, "sess-1");
        assert_eq!(ctx.cwd, "/home/user");
        assert!(ctx.flags.is_empty());
    }

    #[test]
    fn test_command_category_serialization() {
        let cat = CommandCategory::Navigation;
        let json = serde_json::to_string(&cat).unwrap();
        let deserialized: CommandCategory = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized, cat);
    }

    #[test]
    fn test_command_source_variants() {
        let sources = vec![
            CommandSource::Builtin,
            CommandSource::Skill("review".to_string()),
            CommandSource::Plugin("linter".to_string()),
            CommandSource::Custom,
        ];
        for source in &sources {
            let json = serde_json::to_string(source).unwrap();
            let back: CommandSource = serde_json::from_str(&json).unwrap();
            assert_eq!(&back, source);
        }
    }

    #[test]
    fn test_execution_context_with_flags() {
        let mut ctx = CommandExecutionContext::new("s1", "/tmp", "model-x");
        ctx.args = "file.rs".to_string();
        ctx.flags.insert("verbose".to_string(), "true".to_string());
        assert_eq!(ctx.flags.get("verbose").unwrap(), "true");
    }
}
