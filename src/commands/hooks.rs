//! `/hooks` command -- hook management
//!
//! List, inspect, and manage registered hooks (pre/post compaction, tool use, etc.).

use async_trait::async_trait;
use super::types::*;

/// Hook management command
pub struct HooksCommand;

/// Hook trigger types
#[derive(Debug, Clone, Copy, PartialEq)]
enum HookType {
    PreCompact,
    PostCompact,
    PreToolUse,
    PostToolUse,
    Notification,
}

impl HookType {
    fn label(&self) -> &'static str {
        match self {
            Self::PreCompact => "PreCompact",
            Self::PostCompact => "PostCompact",
            Self::PreToolUse => "PreToolUse",
            Self::PostToolUse => "PostToolUse",
            Self::Notification => "Notification",
        }
    }

    fn description(&self) -> &'static str {
        match self {
            Self::PreCompact => "Runs before context compaction",
            Self::PostCompact => "Runs after context compaction",
            Self::PreToolUse => "Runs before a tool is executed",
            Self::PostToolUse => "Runs after a tool completes",
            Self::Notification => "Runs when a notification is triggered",
        }
    }
}

const ALL_HOOK_TYPES: &[HookType] = &[
    HookType::PreCompact,
    HookType::PostCompact,
    HookType::PreToolUse,
    HookType::PostToolUse,
    HookType::Notification,
];

/// A registered hook instance
#[derive(Debug, Clone)]
struct HookEntry {
    hook_type: HookType,
    source: String,
    command: String,
    enabled: bool,
}

impl HookEntry {
    fn format(&self) -> String {
        let _status = if self.enabled { "enabled" } else { "disabled" };
        format!(
            "  [{}] {:<14} cmd: {} (source: {})",
            if self.enabled { "+" } else { "x" },
            self.hook_type.label(),
            self.command,
            self.source,
        )
    }
}

/// Discover hooks from config files
fn discover_hooks(cwd: &str) -> Vec<HookEntry> {
    let mut hooks = Vec::new();

    // Check global config
    let global_config = dirs::config_dir()
        .map(|p| p.join("smart-code").join("hooks.json"));

    if let Some(path) = &global_config {
        if path.exists() {
            if let Ok(content) = std::fs::read_to_string(path) {
                if let Ok(json) = serde_json::from_str::<serde_json::Value>(&content) {
                    parse_hooks_json(&json, "global config", &mut hooks);
                }
            }
        }
    }

    // Check project-level config
    let project_config = std::path::Path::new(cwd).join(".smartcode").join("hooks.json");
    if project_config.exists() {
        if let Ok(content) = std::fs::read_to_string(&project_config) {
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&content) {
                parse_hooks_json(&json, "project config", &mut hooks);
            }
        }
    }

    hooks
}

/// Parse hooks from a JSON value
fn parse_hooks_json(json: &serde_json::Value, source: &str, hooks: &mut Vec<HookEntry>) {
    if let Some(obj) = json.as_object() {
        for (hook_name, config) in obj {
            let hook_type = match hook_name.as_str() {
                "pre_compact" | "preCompact" => Some(HookType::PreCompact),
                "post_compact" | "postCompact" => Some(HookType::PostCompact),
                "pre_tool_use" | "preToolUse" => Some(HookType::PreToolUse),
                "post_tool_use" | "postToolUse" => Some(HookType::PostToolUse),
                "notification" => Some(HookType::Notification),
                _ => None,
            };

            if let Some(ht) = hook_type {
                if let Some(arr) = config.as_array() {
                    for entry in arr {
                        let cmd = entry
                            .get("command")
                            .and_then(|c| c.as_str())
                            .unwrap_or("unknown");
                        let enabled = entry
                            .get("enabled")
                            .and_then(|e| e.as_bool())
                            .unwrap_or(true);
                        hooks.push(HookEntry {
                            hook_type: ht,
                            source: source.to_string(),
                            command: cmd.to_string(),
                            enabled,
                        });
                    }
                }
            }
        }
    }
}

impl HooksCommand {
    /// Return command metadata
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "hooks",
            aliases: &[],
            description: "List registered hooks",
            usage: "/hooks [list|types]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for HooksCommand {
    async fn execute(&self, args: &str, ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let args = args.trim();

        if args == "types" {
            let mut lines = vec![
                "Available Hook Types:".to_string(),
                "=".repeat(30),
                String::new(),
            ];
            for ht in ALL_HOOK_TYPES {
                lines.push(format!("  {:<14} {}", ht.label(), ht.description()));
            }
            lines.push(String::new());
            lines.push("Hooks are configured in:".to_string());
            lines.push("  Global: ~/.config/smart-code/hooks.json".to_string());
            lines.push("  Project: .smartcode/hooks.json".to_string());
            return Ok(CommandResult::Message(lines.join("\n")));
        }

        // Default: list hooks
        let hooks = discover_hooks(&ctx.cwd);

        let mut lines = vec![
            "Registered Hooks".to_string(),
            "=".repeat(30),
            String::new(),
        ];

        if hooks.is_empty() {
            lines.push("No hooks registered.".to_string());
            lines.push(String::new());
            lines.push("Hooks allow you to run custom commands at key points.".to_string());
            lines.push("Use /hooks types to see available hook types.".to_string());
            lines.push(String::new());
            lines.push("Example hooks.json:".to_string());
            lines.push(r#"  {"#.to_string());
            lines.push(r#"    "pre_compact": [{"command": "echo compacting", "enabled": true}],"#.to_string());
            lines.push(r#"    "post_tool_use": [{"command": "notify-send done", "enabled": true}]"#.to_string());
            lines.push(r#"  }"#.to_string());
        } else {
            let enabled_count = hooks.iter().filter(|h| h.enabled).count();
            lines.push(format!(
                "{} hook(s) registered, {} enabled:",
                hooks.len(),
                enabled_count,
            ));
            lines.push(String::new());

            for hook in &hooks {
                lines.push(hook.format());
            }
        }

        Ok(CommandResult::Message(lines.join("\n")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = HooksCommand::meta();
        assert_eq!(meta.name, "hooks");
    }

    #[test]
    fn test_hook_type_label() {
        assert_eq!(HookType::PreCompact.label(), "PreCompact");
        assert_eq!(HookType::PostToolUse.label(), "PostToolUse");
    }

    #[test]
    fn test_hook_type_description() {
        for ht in ALL_HOOK_TYPES {
            assert!(!ht.description().is_empty());
        }
    }

    #[test]
    fn test_hook_entry_format() {
        let entry = HookEntry {
            hook_type: HookType::PreCompact,
            source: "global".to_string(),
            command: "echo hello".to_string(),
            enabled: true,
        };
        let formatted = entry.format();
        assert!(formatted.contains("[+]"));
        assert!(formatted.contains("PreCompact"));
        assert!(formatted.contains("echo hello"));
    }

    #[test]
    fn test_hook_entry_format_disabled() {
        let entry = HookEntry {
            hook_type: HookType::PostToolUse,
            source: "project".to_string(),
            command: "test".to_string(),
            enabled: false,
        };
        let formatted = entry.format();
        assert!(formatted.contains("[x]"));
    }

    #[test]
    fn test_parse_hooks_json() {
        let json: serde_json::Value = serde_json::json!({
            "pre_compact": [
                {"command": "echo pre", "enabled": true}
            ],
            "post_compact": [
                {"command": "echo post", "enabled": false}
            ]
        });
        let mut hooks = Vec::new();
        parse_hooks_json(&json, "test", &mut hooks);
        assert_eq!(hooks.len(), 2);
        // JSON object iteration order is non-deterministic, so check by finding
        let pre = hooks.iter().find(|h| h.hook_type == HookType::PreCompact).unwrap();
        let post = hooks.iter().find(|h| h.hook_type == HookType::PostCompact).unwrap();
        assert!(pre.enabled);
        assert!(!post.enabled);
    }

    #[tokio::test]
    async fn test_execute_default() {
        let cmd = HooksCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Hooks") || msg.contains("hook"));
            }
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_types() {
        let cmd = HooksCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("types", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("PreCompact"));
                assert!(msg.contains("PostToolUse"));
            }
            _ => panic!("Expected Message"),
        }
    }
}
