//! Comprehensive default keybinding configuration
//!
//! Navigation, editing, mode switching, dialog controls, tab switching,
//! undo/redo, command palette, clipboard, and platform-aware modifier keys.
//! Uses Cmd on macOS, Ctrl on Linux/Windows.

use crossterm::event::{KeyCode, KeyModifiers};
use super::types::*;

/// Check if running on macOS (compile-time)
fn is_macos() -> bool {
    cfg!(target_os = "macos")
}

/// Get the primary modifier (Cmd on macOS, Ctrl elsewhere)
fn primary_modifier() -> KeyModifiers {
    if is_macos() {
        KeyModifiers::SUPER
    } else {
        KeyModifiers::CONTROL
    }
}

/// Secondary modifier -- always Ctrl (even on macOS) for terminal-compatible bindings
fn secondary_modifier() -> KeyModifiers {
    KeyModifiers::CONTROL
}

/// Binding context names
pub const CTX_GLOBAL: &str = "global";
pub const CTX_INPUT: &str = "input";
pub const CTX_DIALOG: &str = "dialog";
pub const CTX_NORMAL: &str = "normal";
pub const CTX_VIM_NORMAL: &str = "vim_normal";
pub const CTX_VIM_INSERT: &str = "vim_insert";
pub const CTX_VIM_VISUAL: &str = "vim_visual";

/// Helper to create a keybinding with context
fn binding(
    key: KeyCode,
    modifiers: KeyModifiers,
    action: KeyAction,
    description: &str,
    context: Option<&str>,
) -> KeyBinding {
    KeyBinding {
        sequence: KeySequence::new(key, modifiers),
        action,
        description: description.into(),
        context: context.map(|s| s.into()),
    }
}

/// Helper to create a binding with the platform-aware primary modifier
fn primary_binding(
    key_char: char,
    action: KeyAction,
    description: &str,
    context: Option<&str>,
) -> KeyBinding {
    binding(
        KeyCode::Char(key_char),
        primary_modifier(),
        action,
        description,
        context,
    )
}

/// Get the full default keybindings list
pub fn default_keybindings() -> Vec<KeyBinding> {
    let mut bindings = Vec::new();
    bindings.extend(global_bindings());
    bindings.extend(input_bindings());
    bindings.extend(navigation_bindings());
    bindings.extend(dialog_bindings());
    bindings.extend(tab_bindings());
    bindings.extend(mode_bindings());
    bindings.extend(editing_bindings());
    bindings.extend(command_palette_bindings());
    bindings.extend(quick_action_bindings());
    bindings.extend(history_bindings());
    bindings
}

/// Global keybindings available in all contexts
fn global_bindings() -> Vec<KeyBinding> {
    vec![
        // Submit input
        binding(
            KeyCode::Enter, KeyModifiers::NONE,
            KeyAction::Submit, "Submit input", Some(CTX_GLOBAL),
        ),
        // Cancel current operation
        binding(
            KeyCode::Char('c'), KeyModifiers::CONTROL,
            KeyAction::Cancel, "Cancel current operation", Some(CTX_GLOBAL),
        ),
        // Quit
        binding(
            KeyCode::Char('d'), KeyModifiers::CONTROL,
            KeyAction::Quit, "Quit application", Some(CTX_GLOBAL),
        ),
        // Clear conversation
        binding(
            KeyCode::Char('l'), KeyModifiers::CONTROL,
            KeyAction::Clear, "Clear conversation", Some(CTX_GLOBAL),
        ),
        // Compact context
        binding(
            KeyCode::Char('k'), KeyModifiers::CONTROL,
            KeyAction::Compact, "Compact context", Some(CTX_GLOBAL),
        ),
        // Help
        binding(
            KeyCode::F(1), KeyModifiers::NONE,
            KeyAction::Help, "Show help", Some(CTX_GLOBAL),
        ),
        // Escape - cancel
        binding(
            KeyCode::Esc, KeyModifiers::NONE,
            KeyAction::Cancel, "Cancel / close", Some(CTX_GLOBAL),
        ),
        // Copy (platform-aware)
        primary_binding('c', KeyAction::Copy, "Copy selection", Some(CTX_GLOBAL)),
        // Paste (platform-aware)
        primary_binding('v', KeyAction::Paste, "Paste from clipboard", Some(CTX_GLOBAL)),
    ]
}

/// Input editing keybindings
fn input_bindings() -> Vec<KeyBinding> {
    vec![
        // Shift+Enter - newline
        binding(
            KeyCode::Enter, KeyModifiers::SHIFT,
            KeyAction::NewLine, "Insert newline", Some(CTX_INPUT),
        ),
        // Ctrl+A - beginning of line
        binding(
            KeyCode::Char('a'), KeyModifiers::CONTROL,
            KeyAction::CursorHome, "Move to beginning of line", Some(CTX_INPUT),
        ),
        // Ctrl+E - end of line
        binding(
            KeyCode::Char('e'), KeyModifiers::CONTROL,
            KeyAction::CursorEnd, "Move to end of line", Some(CTX_INPUT),
        ),
        // Ctrl+W - delete word
        binding(
            KeyCode::Char('w'), KeyModifiers::CONTROL,
            KeyAction::DeleteWord, "Delete previous word", Some(CTX_INPUT),
        ),
        // Ctrl+U - delete to start of line
        binding(
            KeyCode::Char('u'), KeyModifiers::CONTROL,
            KeyAction::DeleteLine, "Delete to beginning of line", Some(CTX_INPUT),
        ),
        // Tab - completion
        binding(
            KeyCode::Tab, KeyModifiers::NONE,
            KeyAction::Tab, "Tab completion", Some(CTX_INPUT),
        ),
        // Shift+Tab - reverse completion
        binding(
            KeyCode::BackTab, KeyModifiers::SHIFT,
            KeyAction::Custom("ReverseTab".into()),
            "Reverse tab completion", Some(CTX_INPUT),
        ),
        // Home key
        binding(
            KeyCode::Home, KeyModifiers::NONE,
            KeyAction::CursorHome, "Move to beginning of line", Some(CTX_INPUT),
        ),
        // End key
        binding(
            KeyCode::End, KeyModifiers::NONE,
            KeyAction::CursorEnd, "Move to end of line", Some(CTX_INPUT),
        ),
        // Backspace
        binding(
            KeyCode::Backspace, KeyModifiers::NONE,
            KeyAction::Custom("Backspace".into()),
            "Delete character before cursor", Some(CTX_INPUT),
        ),
        // Delete
        binding(
            KeyCode::Delete, KeyModifiers::NONE,
            KeyAction::Custom("Delete".into()),
            "Delete character at cursor", Some(CTX_INPUT),
        ),
        // Ctrl+K - kill to end of line (emacs style)
        binding(
            KeyCode::Char('k'), secondary_modifier(),
            KeyAction::Custom("KillToEnd".into()),
            "Delete to end of line", Some(CTX_INPUT),
        ),
        // Ctrl+H - same as backspace in many terminals
        binding(
            KeyCode::Char('h'), KeyModifiers::CONTROL,
            KeyAction::Custom("Backspace".into()),
            "Delete character before cursor", Some(CTX_INPUT),
        ),
    ]
}

/// Navigation keybindings (cursor movement, scrolling)
fn navigation_bindings() -> Vec<KeyBinding> {
    vec![
        // Arrow keys
        binding(
            KeyCode::Up, KeyModifiers::NONE,
            KeyAction::PrevHistory, "Previous history / move up", Some(CTX_INPUT),
        ),
        binding(
            KeyCode::Down, KeyModifiers::NONE,
            KeyAction::NextHistory, "Next history / move down", Some(CTX_INPUT),
        ),
        binding(
            KeyCode::Left, KeyModifiers::NONE,
            KeyAction::CursorLeft, "Move cursor left", Some(CTX_INPUT),
        ),
        binding(
            KeyCode::Right, KeyModifiers::NONE,
            KeyAction::CursorRight, "Move cursor right", Some(CTX_INPUT),
        ),
        // Ctrl+Left/Right - word jump
        binding(
            KeyCode::Left, KeyModifiers::CONTROL,
            KeyAction::Custom("WordLeft".into()),
            "Move cursor left by word", Some(CTX_INPUT),
        ),
        binding(
            KeyCode::Right, KeyModifiers::CONTROL,
            KeyAction::Custom("WordRight".into()),
            "Move cursor right by word", Some(CTX_INPUT),
        ),
        // Alt+Left/Right - word jump (macOS style)
        binding(
            KeyCode::Left, KeyModifiers::ALT,
            KeyAction::Custom("WordLeft".into()),
            "Move cursor left by word (Alt)", Some(CTX_INPUT),
        ),
        binding(
            KeyCode::Right, KeyModifiers::ALT,
            KeyAction::Custom("WordRight".into()),
            "Move cursor right by word (Alt)", Some(CTX_INPUT),
        ),
        // Scroll: PageUp / PageDown
        binding(
            KeyCode::PageUp, KeyModifiers::NONE,
            KeyAction::Custom("ScrollUp".into()), "Scroll up", Some(CTX_GLOBAL),
        ),
        binding(
            KeyCode::PageDown, KeyModifiers::NONE,
            KeyAction::Custom("ScrollDown".into()), "Scroll down", Some(CTX_GLOBAL),
        ),
        // Ctrl+Home - scroll to top
        binding(
            KeyCode::Home, KeyModifiers::CONTROL,
            KeyAction::Custom("ScrollTop".into()), "Scroll to top", Some(CTX_GLOBAL),
        ),
        // Ctrl+End - scroll to bottom
        binding(
            KeyCode::End, KeyModifiers::CONTROL,
            KeyAction::Custom("ScrollBottom".into()), "Scroll to bottom", Some(CTX_GLOBAL),
        ),
        // Shift+Up/Down - select with shift
        binding(
            KeyCode::Up, KeyModifiers::SHIFT,
            KeyAction::Custom("SelectUp".into()), "Extend selection up", Some(CTX_INPUT),
        ),
        binding(
            KeyCode::Down, KeyModifiers::SHIFT,
            KeyAction::Custom("SelectDown".into()), "Extend selection down", Some(CTX_INPUT),
        ),
        binding(
            KeyCode::Left, KeyModifiers::SHIFT,
            KeyAction::Custom("SelectLeft".into()), "Extend selection left", Some(CTX_INPUT),
        ),
        binding(
            KeyCode::Right, KeyModifiers::SHIFT,
            KeyAction::Custom("SelectRight".into()), "Extend selection right", Some(CTX_INPUT),
        ),
    ]
}

/// Dialog-specific keybindings
fn dialog_bindings() -> Vec<KeyBinding> {
    vec![
        // Navigate up in dialog
        binding(
            KeyCode::Up, KeyModifiers::NONE,
            KeyAction::CursorUp, "Move selection up", Some(CTX_DIALOG),
        ),
        // Navigate down in dialog
        binding(
            KeyCode::Down, KeyModifiers::NONE,
            KeyAction::CursorDown, "Move selection down", Some(CTX_DIALOG),
        ),
        // Confirm dialog selection
        binding(
            KeyCode::Enter, KeyModifiers::NONE,
            KeyAction::Submit, "Confirm selection", Some(CTX_DIALOG),
        ),
        // Cancel dialog
        binding(
            KeyCode::Esc, KeyModifiers::NONE,
            KeyAction::Cancel, "Cancel dialog", Some(CTX_DIALOG),
        ),
        // Tab to switch focus in dialog
        binding(
            KeyCode::Tab, KeyModifiers::NONE,
            KeyAction::Custom("DialogToggleFocus".into()),
            "Switch focus area", Some(CTX_DIALOG),
        ),
        // Y for yes in confirm dialog
        binding(
            KeyCode::Char('y'), KeyModifiers::NONE,
            KeyAction::Custom("DialogYes".into()),
            "Confirm (yes)", Some(CTX_DIALOG),
        ),
        // N for no in confirm dialog
        binding(
            KeyCode::Char('n'), KeyModifiers::NONE,
            KeyAction::Custom("DialogNo".into()),
            "Decline (no)", Some(CTX_DIALOG),
        ),
        // A for always in permission dialog
        binding(
            KeyCode::Char('a'), KeyModifiers::NONE,
            KeyAction::Custom("DialogAlways".into()),
            "Always allow", Some(CTX_DIALOG),
        ),
        // Home / End in dialog list
        binding(
            KeyCode::Home, KeyModifiers::NONE,
            KeyAction::Custom("DialogFirst".into()),
            "Jump to first item", Some(CTX_DIALOG),
        ),
        binding(
            KeyCode::End, KeyModifiers::NONE,
            KeyAction::Custom("DialogLast".into()),
            "Jump to last item", Some(CTX_DIALOG),
        ),
    ]
}

/// Tab switching keybindings
fn tab_bindings() -> Vec<KeyBinding> {
    let mod_key = primary_modifier();
    vec![
        // Next tab
        binding(
            KeyCode::Tab, KeyModifiers::CONTROL,
            KeyAction::Custom("NextTab".into()),
            "Switch to next tab", Some(CTX_GLOBAL),
        ),
        // Previous tab
        binding(
            KeyCode::Tab, KeyModifiers::CONTROL | KeyModifiers::SHIFT,
            KeyAction::Custom("PrevTab".into()),
            "Switch to previous tab", Some(CTX_GLOBAL),
        ),
        // New tab
        binding(
            KeyCode::Char('t'), mod_key,
            KeyAction::Custom("NewTab".into()),
            "Open new tab", Some(CTX_GLOBAL),
        ),
        // Close tab
        binding(
            KeyCode::Char('w'), mod_key,
            KeyAction::Custom("CloseTab".into()),
            "Close current tab", Some(CTX_GLOBAL),
        ),
        // Quick switch: Mod+1 through Mod+9
        binding(KeyCode::Char('1'), mod_key, KeyAction::Custom("SwitchTab1".into()), "Switch to tab 1", Some(CTX_GLOBAL)),
        binding(KeyCode::Char('2'), mod_key, KeyAction::Custom("SwitchTab2".into()), "Switch to tab 2", Some(CTX_GLOBAL)),
        binding(KeyCode::Char('3'), mod_key, KeyAction::Custom("SwitchTab3".into()), "Switch to tab 3", Some(CTX_GLOBAL)),
        binding(KeyCode::Char('4'), mod_key, KeyAction::Custom("SwitchTab4".into()), "Switch to tab 4", Some(CTX_GLOBAL)),
        binding(KeyCode::Char('5'), mod_key, KeyAction::Custom("SwitchTab5".into()), "Switch to tab 5", Some(CTX_GLOBAL)),
        binding(KeyCode::Char('6'), mod_key, KeyAction::Custom("SwitchTab6".into()), "Switch to tab 6", Some(CTX_GLOBAL)),
        binding(KeyCode::Char('7'), mod_key, KeyAction::Custom("SwitchTab7".into()), "Switch to tab 7", Some(CTX_GLOBAL)),
        binding(KeyCode::Char('8'), mod_key, KeyAction::Custom("SwitchTab8".into()), "Switch to tab 8", Some(CTX_GLOBAL)),
        binding(KeyCode::Char('9'), mod_key, KeyAction::Custom("SwitchTab9".into()), "Switch to tab 9", Some(CTX_GLOBAL)),
    ]
}

/// Mode switching keybindings
fn mode_bindings() -> Vec<KeyBinding> {
    vec![
        // Toggle vim mode
        binding(
            KeyCode::F(2), KeyModifiers::NONE,
            KeyAction::ToggleVim, "Toggle Vim mode", Some(CTX_GLOBAL),
        ),
        // Toggle theme
        binding(
            KeyCode::F(3), KeyModifiers::NONE,
            KeyAction::ToggleTheme, "Toggle theme", Some(CTX_GLOBAL),
        ),
        // Toggle fast mode
        binding(
            KeyCode::F(4), KeyModifiers::NONE,
            KeyAction::ToggleFast, "Toggle fast mode", Some(CTX_GLOBAL),
        ),
        // Toggle plan mode
        binding(
            KeyCode::Char('p'), KeyModifiers::CONTROL,
            KeyAction::Custom("TogglePlan".into()),
            "Toggle plan mode", Some(CTX_GLOBAL),
        ),
        // Toggle debug panel
        binding(
            KeyCode::F(12), KeyModifiers::NONE,
            KeyAction::Custom("ToggleDebug".into()),
            "Toggle debug panel", Some(CTX_GLOBAL),
        ),
    ]
}

/// Editing keybindings (undo/redo, cut, select all)
fn editing_bindings() -> Vec<KeyBinding> {
    let mod_key = primary_modifier();
    vec![
        // Undo
        binding(
            KeyCode::Char('z'), mod_key,
            KeyAction::Custom("Undo".into()),
            "Undo last action", Some(CTX_INPUT),
        ),
        // Redo (Cmd+Shift+Z or Ctrl+Shift+Z)
        binding(
            KeyCode::Char('z'), mod_key | KeyModifiers::SHIFT,
            KeyAction::Custom("Redo".into()),
            "Redo last undone action", Some(CTX_INPUT),
        ),
        // Redo alternative (Ctrl+Y)
        binding(
            KeyCode::Char('y'), KeyModifiers::CONTROL,
            KeyAction::Custom("Redo".into()),
            "Redo last undone action", Some(CTX_INPUT),
        ),
        // Cut (Cmd+X / Ctrl+X)
        binding(
            KeyCode::Char('x'), mod_key,
            KeyAction::Custom("Cut".into()),
            "Cut selection", Some(CTX_INPUT),
        ),
        // Select all (Cmd+A / Ctrl+A on non-macOS)
        binding(
            KeyCode::Char('a'), mod_key,
            KeyAction::Custom("SelectAll".into()),
            "Select all text", Some(CTX_INPUT),
        ),
    ]
}

/// Command palette bindings
fn command_palette_bindings() -> Vec<KeyBinding> {
    vec![
        // Open command palette (Ctrl+Shift+P -- VS Code style)
        binding(
            KeyCode::Char('p'), KeyModifiers::CONTROL | KeyModifiers::SHIFT,
            KeyAction::Custom("CommandPalette".into()),
            "Open command palette", Some(CTX_GLOBAL),
        ),
        // Slash command shortcut
        binding(
            KeyCode::Char('/'), KeyModifiers::NONE,
            KeyAction::Custom("SlashPrompt".into()),
            "Start slash command", Some(CTX_NORMAL),
        ),
    ]
}

/// Quick action bindings
fn quick_action_bindings() -> Vec<KeyBinding> {
    vec![
        // Ctrl+R - retry last message
        binding(
            KeyCode::Char('r'), KeyModifiers::CONTROL,
            KeyAction::Custom("Retry".into()),
            "Retry last request", Some(CTX_GLOBAL),
        ),
        // Ctrl+S - save conversation / export
        binding(
            KeyCode::Char('s'), KeyModifiers::CONTROL,
            KeyAction::Custom("Save".into()),
            "Save / export conversation", Some(CTX_GLOBAL),
        ),
        // Ctrl+N - new conversation
        binding(
            KeyCode::Char('n'), KeyModifiers::CONTROL,
            KeyAction::Custom("NewConversation".into()),
            "Start new conversation", Some(CTX_GLOBAL),
        ),
        // F5 - refresh / reload
        binding(
            KeyCode::F(5), KeyModifiers::NONE,
            KeyAction::Custom("Refresh".into()),
            "Refresh current view", Some(CTX_GLOBAL),
        ),
    ]
}

/// History navigation bindings
fn history_bindings() -> Vec<KeyBinding> {
    vec![
        // Ctrl+P - previous history (emacs style)
        binding(
            KeyCode::Char('p'), KeyModifiers::CONTROL,
            KeyAction::PrevHistory,
            "Previous history entry", Some(CTX_INPUT),
        ),
        // Ctrl+N - next history (emacs style, overridden in global by NewConversation)
        binding(
            KeyCode::Char('n'), KeyModifiers::CONTROL,
            KeyAction::NextHistory,
            "Next history entry", Some(CTX_INPUT),
        ),
        // Ctrl+R - reverse search history
        binding(
            KeyCode::Char('r'), KeyModifiers::CONTROL,
            KeyAction::Custom("HistorySearch".into()),
            "Search command history", Some(CTX_INPUT),
        ),
    ]
}

/// Get keybindings filtered by context (includes global)
pub fn bindings_for_context(context: &str) -> Vec<KeyBinding> {
    default_keybindings()
        .into_iter()
        .filter(|b| {
            b.context.as_deref() == Some(context)
                || b.context.as_deref() == Some(CTX_GLOBAL)
        })
        .collect()
}

/// Get a textual description of all default bindings, grouped by category
pub fn describe_all_bindings() -> String {
    let mut output = String::new();

    let sections: Vec<(&str, Vec<KeyBinding>)> = vec![
        ("Global", global_bindings()),
        ("Input Editing", input_bindings()),
        ("Navigation", navigation_bindings()),
        ("Dialog", dialog_bindings()),
        ("Tabs", tab_bindings()),
        ("Mode Switching", mode_bindings()),
        ("Editing", editing_bindings()),
        ("Command Palette", command_palette_bindings()),
        ("Quick Actions", quick_action_bindings()),
        ("History", history_bindings()),
    ];

    for (name, bindings) in sections {
        output.push_str(&format!("=== {} ===\n", name));
        for b in bindings {
            output.push_str(&format!(
                "  {:20} {}\n",
                super::parser::format_keybinding(&b.sequence),
                b.description
            ));
        }
        output.push('\n');
    }

    output
}

/// Returns a short cheatsheet string for the most common bindings
pub fn cheatsheet() -> String {
    let mut out = String::new();
    out.push_str("Ctrl+C  Cancel    |  Ctrl+D  Quit\n");
    out.push_str("Enter   Submit    |  Shift+Enter  Newline\n");
    out.push_str("Tab     Complete  |  Up/Down  History\n");
    out.push_str("F1      Help      |  F2  Vim mode\n");
    if is_macos() {
        out.push_str("Cmd+C   Copy      |  Cmd+V  Paste\n");
        out.push_str("Cmd+Z   Undo      |  Cmd+Shift+Z  Redo\n");
    } else {
        out.push_str("Ctrl+C  Copy      |  Ctrl+V  Paste\n");
        out.push_str("Ctrl+Z  Undo      |  Ctrl+Shift+Z  Redo\n");
    }
    out
}

/// Total number of default bindings
pub fn binding_count() -> usize {
    default_keybindings().len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_keybindings_not_empty() {
        let bindings = default_keybindings();
        assert!(bindings.len() > 30, "Expected at least 30 bindings, got {}", bindings.len());
    }

    #[test]
    fn test_ctrl_c_is_cancel() {
        let bindings = default_keybindings();
        let ctrl_c = bindings.iter().find(|b| {
            b.sequence.key == KeyCode::Char('c')
                && b.sequence.modifiers.contains(KeyModifiers::CONTROL)
                && b.action == KeyAction::Cancel
        });
        assert!(ctrl_c.is_some(), "Ctrl+C should be bound to Cancel");
    }

    #[test]
    fn test_ctrl_d_is_quit() {
        let bindings = default_keybindings();
        let found = bindings.iter().any(|b| {
            b.sequence.key == KeyCode::Char('d')
                && b.sequence.modifiers.contains(KeyModifiers::CONTROL)
                && b.action == KeyAction::Quit
        });
        assert!(found, "Ctrl+D should be bound to Quit");
    }

    #[test]
    fn test_dialog_bindings_exist() {
        let bindings = bindings_for_context(CTX_DIALOG);
        assert!(!bindings.is_empty());
        let has_up = bindings.iter().any(|b| b.action == KeyAction::CursorUp);
        assert!(has_up, "Dialog context should have CursorUp");
    }

    #[test]
    fn test_dialog_yes_no_always() {
        let bindings = bindings_for_context(CTX_DIALOG);
        let has_yes = bindings.iter().any(|b| matches!(&b.action, KeyAction::Custom(s) if s == "DialogYes"));
        let has_no = bindings.iter().any(|b| matches!(&b.action, KeyAction::Custom(s) if s == "DialogNo"));
        let has_always = bindings.iter().any(|b| matches!(&b.action, KeyAction::Custom(s) if s == "DialogAlways"));
        assert!(has_yes, "Dialog should have yes");
        assert!(has_no, "Dialog should have no");
        assert!(has_always, "Dialog should have always");
    }

    #[test]
    fn test_tab_bindings_exist() {
        let bindings = default_keybindings();
        let tab_bindings: Vec<_> = bindings
            .iter()
            .filter(|b| matches!(&b.action, KeyAction::Custom(s) if s.starts_with("SwitchTab") || s == "NextTab"))
            .collect();
        assert!(tab_bindings.len() >= 9, "Should have at least 9 tab switching bindings, got {}", tab_bindings.len());
    }

    #[test]
    fn test_mode_bindings_exist() {
        let bindings = default_keybindings();
        let has_vim = bindings.iter().any(|b| b.action == KeyAction::ToggleVim);
        let has_theme = bindings.iter().any(|b| b.action == KeyAction::ToggleTheme);
        let has_fast = bindings.iter().any(|b| b.action == KeyAction::ToggleFast);
        assert!(has_vim);
        assert!(has_theme);
        assert!(has_fast);
    }

    #[test]
    fn test_all_bindings_have_descriptions() {
        let bindings = default_keybindings();
        for b in &bindings {
            assert!(!b.description.is_empty(), "Binding for {:?} has empty description", b.action);
        }
    }

    #[test]
    fn test_all_bindings_have_context() {
        let bindings = default_keybindings();
        for b in &bindings {
            assert!(b.context.is_some(), "Binding for {:?} has no context", b.action);
        }
    }

    #[test]
    fn test_describe_all_bindings() {
        let desc = describe_all_bindings();
        assert!(desc.contains("Global"));
        assert!(desc.contains("Input Editing"));
        assert!(desc.contains("Navigation"));
        assert!(desc.contains("Dialog"));
        assert!(desc.contains("Tabs"));
        assert!(desc.contains("Editing"));
        assert!(desc.contains("Command Palette"));
        assert!(desc.contains("Quick Actions"));
        assert!(desc.contains("History"));
    }

    #[test]
    fn test_bindings_for_input_context() {
        let bindings = bindings_for_context(CTX_INPUT);
        assert!(bindings.len() > 10, "Input context should have many bindings, got {}", bindings.len());
    }

    #[test]
    fn test_editing_undo_redo_exist() {
        let bindings = default_keybindings();
        let has_undo = bindings.iter().any(|b| matches!(&b.action, KeyAction::Custom(s) if s == "Undo"));
        let has_redo = bindings.iter().any(|b| matches!(&b.action, KeyAction::Custom(s) if s == "Redo"));
        assert!(has_undo, "Should have Undo binding");
        assert!(has_redo, "Should have Redo binding");
    }

    #[test]
    fn test_editing_cut_select_all() {
        let bindings = default_keybindings();
        let has_cut = bindings.iter().any(|b| matches!(&b.action, KeyAction::Custom(s) if s == "Cut"));
        let has_select_all = bindings.iter().any(|b| matches!(&b.action, KeyAction::Custom(s) if s == "SelectAll"));
        assert!(has_cut, "Should have Cut binding");
        assert!(has_select_all, "Should have SelectAll binding");
    }

    #[test]
    fn test_command_palette_binding() {
        let bindings = default_keybindings();
        let found = bindings.iter().any(|b| matches!(&b.action, KeyAction::Custom(s) if s == "CommandPalette"));
        assert!(found, "Should have CommandPalette binding");
    }

    #[test]
    fn test_quick_action_retry() {
        let bindings = default_keybindings();
        let found = bindings.iter().any(|b| matches!(&b.action, KeyAction::Custom(s) if s == "Retry"));
        assert!(found, "Should have Retry binding");
    }

    #[test]
    fn test_quick_action_save() {
        let bindings = default_keybindings();
        let found = bindings.iter().any(|b| matches!(&b.action, KeyAction::Custom(s) if s == "Save"));
        assert!(found, "Should have Save binding");
    }

    #[test]
    fn test_history_emacs_bindings() {
        let bindings = bindings_for_context(CTX_INPUT);
        let has_prev = bindings.iter().any(|b| b.action == KeyAction::PrevHistory);
        let has_next = bindings.iter().any(|b| b.action == KeyAction::NextHistory);
        assert!(has_prev, "Input should have PrevHistory");
        assert!(has_next, "Input should have NextHistory");
    }

    #[test]
    fn test_navigation_word_jump() {
        let bindings = default_keybindings();
        let word_left = bindings.iter().any(|b| matches!(&b.action, KeyAction::Custom(s) if s == "WordLeft"));
        let word_right = bindings.iter().any(|b| matches!(&b.action, KeyAction::Custom(s) if s == "WordRight"));
        assert!(word_left, "Should have WordLeft binding");
        assert!(word_right, "Should have WordRight binding");
    }

    #[test]
    fn test_shift_selection_bindings() {
        let bindings = default_keybindings();
        let select_left = bindings.iter().any(|b| matches!(&b.action, KeyAction::Custom(s) if s == "SelectLeft"));
        let select_right = bindings.iter().any(|b| matches!(&b.action, KeyAction::Custom(s) if s == "SelectRight"));
        assert!(select_left, "Should have SelectLeft");
        assert!(select_right, "Should have SelectRight");
    }

    #[test]
    fn test_cheatsheet_not_empty() {
        let cs = cheatsheet();
        assert!(cs.contains("Cancel"));
        assert!(cs.contains("Quit"));
        assert!(cs.contains("Submit"));
        assert!(cs.contains("Undo"));
    }

    #[test]
    fn test_binding_count() {
        let count = binding_count();
        assert!(count > 40, "Expected at least 40 bindings, got {}", count);
    }

    #[test]
    fn test_scroll_bindings() {
        let bindings = default_keybindings();
        let scroll_up = bindings.iter().any(|b| matches!(&b.action, KeyAction::Custom(s) if s == "ScrollUp"));
        let scroll_down = bindings.iter().any(|b| matches!(&b.action, KeyAction::Custom(s) if s == "ScrollDown"));
        let scroll_top = bindings.iter().any(|b| matches!(&b.action, KeyAction::Custom(s) if s == "ScrollTop"));
        let scroll_bottom = bindings.iter().any(|b| matches!(&b.action, KeyAction::Custom(s) if s == "ScrollBottom"));
        assert!(scroll_up);
        assert!(scroll_down);
        assert!(scroll_top);
        assert!(scroll_bottom);
    }

    #[test]
    fn test_debug_toggle_binding() {
        let bindings = default_keybindings();
        let found = bindings.iter().any(|b| matches!(&b.action, KeyAction::Custom(s) if s == "ToggleDebug"));
        assert!(found, "Should have ToggleDebug binding on F12");
    }

    #[test]
    fn test_new_conversation_binding() {
        let bindings = default_keybindings();
        let found = bindings.iter().any(|b| matches!(&b.action, KeyAction::Custom(s) if s == "NewConversation"));
        assert!(found, "Should have NewConversation binding");
    }

    #[test]
    fn test_backspace_delete_bindings() {
        let bindings = bindings_for_context(CTX_INPUT);
        let has_bs = bindings.iter().any(|b| matches!(&b.action, KeyAction::Custom(s) if s == "Backspace"));
        let has_del = bindings.iter().any(|b| matches!(&b.action, KeyAction::Custom(s) if s == "Delete"));
        assert!(has_bs, "Input should have Backspace");
        assert!(has_del, "Input should have Delete");
    }

    #[test]
    fn test_reverse_tab() {
        let bindings = default_keybindings();
        let found = bindings.iter().any(|b| matches!(&b.action, KeyAction::Custom(s) if s == "ReverseTab"));
        assert!(found, "Should have ReverseTab binding");
    }
}
