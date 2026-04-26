//! `/vim` command -- toggle vim-style key bindings in the input editor.

use async_trait::async_trait;
use super::types::*;

/// Default key bindings description (emacs-style).
pub fn default_bindings() -> &'static str {
    concat!(
        "Default (emacs) bindings:\n",
        "  Ctrl-A  Move to beginning of line\n",
        "  Ctrl-E  Move to end of line\n",
        "  Ctrl-K  Kill to end of line\n",
        "  Ctrl-U  Kill to beginning of line\n",
        "  Ctrl-W  Delete previous word\n",
        "  Ctrl-P  Previous history entry\n",
        "  Ctrl-N  Next history entry",
    )
}

/// Vim key bindings description.
pub fn vim_bindings() -> &'static str {
    concat!(
        "Vim bindings (normal mode):\n",
        "  h/l    Move left/right\n",
        "  w/b    Forward/backward word\n",
        "  0/$    Beginning/end of line\n",
        "  i/a    Enter insert mode / append\n",
        "  dd     Delete line\n",
        "  x      Delete character\n",
        "  u      Undo\n",
        "  Esc    Return to normal mode (from insert)",
    )
}

/// Parse args to decide desired state.
/// Returns `Some(true)` to enable vim, `Some(false)` to disable, `None` to toggle/query.
pub fn parse_vim_args(args: &str) -> Option<bool> {
    match args.trim().to_lowercase().as_str() {
        "on" | "enable" | "true" => Some(true),
        "off" | "disable" | "false" | "reset" | "default" => Some(false),
        _ => None,
    }
}

/// The `/vim` slash command.
pub struct VimCommand;

impl VimCommand {
    /// Return command metadata.
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "vim",
            aliases: &[],
            description: "Toggle vim key bindings",
            usage: "/vim [on|off|reset]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }
}

#[async_trait]
impl CommandHandler for VimCommand {
    async fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let desired = parse_vim_args(args);

        match desired {
            Some(enabled) => {
                let bindings = if enabled {
                    vim_bindings()
                } else {
                    default_bindings()
                };
                let label = if enabled { "Vim mode enabled." } else { "Vim mode disabled. Reset to default bindings." };
                // Return a ModeSwitch so the outer shell can actually flip the
                // readline mode, and attach the bindings summary.
                let msg = format!("{}\n\n{}", label, bindings);
                // We emit the message *and* signal a mode switch.  Since
                // CommandResult only allows one variant, we prefer ModeSwitch
                // so the shell can act on it; the message is side-effected via
                // eprintln.
                eprintln!("{}", msg);
                Ok(CommandResult::ModeSwitch {
                    mode: "vim".to_string(),
                    enabled,
                })
            }
            None => {
                // No explicit flag -- toggle (default to enable).
                if args.trim() == "status" || args.trim() == "?" || args.trim() == "bindings" {
                    let msg = format!(
                        "Current key binding sets:\n\n{}\n\n{}",
                        vim_bindings(),
                        default_bindings()
                    );
                    Ok(CommandResult::Message(msg))
                } else {
                    Ok(CommandResult::ModeSwitch {
                        mode: "vim".to_string(),
                        enabled: true,
                    })
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_vim_args_on() {
        assert_eq!(parse_vim_args("on"), Some(true));
        assert_eq!(parse_vim_args("enable"), Some(true));
    }

    #[test]
    fn test_parse_vim_args_off() {
        assert_eq!(parse_vim_args("off"), Some(false));
        assert_eq!(parse_vim_args("reset"), Some(false));
        assert_eq!(parse_vim_args("default"), Some(false));
    }

    #[test]
    fn test_parse_vim_args_empty_toggles() {
        assert_eq!(parse_vim_args(""), None);
    }

    #[test]
    fn test_vim_bindings_content() {
        let b = vim_bindings();
        assert!(b.contains("h/l"));
        assert!(b.contains("Esc"));
    }

    #[test]
    fn test_default_bindings_content() {
        let b = default_bindings();
        assert!(b.contains("Ctrl-A"));
        assert!(b.contains("Ctrl-E"));
    }

    #[tokio::test]
    async fn test_execute_enable() {
        let cmd = VimCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("on", &mut ctx).await.unwrap();
        match result {
            CommandResult::ModeSwitch { mode, enabled } => {
                assert_eq!(mode, "vim");
                assert!(enabled);
            }
            _ => panic!("expected ModeSwitch"),
        }
    }

    #[tokio::test]
    async fn test_execute_status_shows_bindings() {
        let cmd = VimCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("bindings", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => {
                assert!(msg.contains("Vim bindings"));
                assert!(msg.contains("Default"));
            }
            _ => panic!("expected Message"),
        }
    }
}
