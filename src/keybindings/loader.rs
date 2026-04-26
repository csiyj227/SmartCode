//! 键绑定配置加载器

use std::collections::HashMap;
use super::types::*;
use super::parser;

/// 从配置文件加载用户键绑定
pub fn load_user_keybindings(config: &serde_json::Value) -> Vec<KeyBinding> {
    let mut bindings = Vec::new();

    let obj = match config.as_object() {
        Some(o) => o,
        None => return bindings,
    };

    for (key_str, action_val) in obj {
        let action_str = match action_val.as_str() {
            Some(s) => s,
            None => continue,
        };

        let sequence = match parser::parse_keybinding(key_str) {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!("跳过无效键绑定 '{}': {}", key_str, e);
                continue;
            }
        };

        let action = parse_action(action_str);

        bindings.push(KeyBinding {
            sequence,
            action,
            description: format!("用户自定义: {}", action_str),
            context: None,
        });
    }

    bindings
}

/// 合并默认和用户键绑定（用户覆盖默认）
pub fn merge_keybindings(defaults: Vec<KeyBinding>, user: Vec<KeyBinding>) -> Vec<KeyBinding> {
    let mut map: HashMap<KeySequence, KeyBinding> = HashMap::new();

    for binding in defaults {
        map.insert(binding.sequence.clone(), binding);
    }

    for binding in user {
        map.insert(binding.sequence.clone(), binding);
    }

    let mut result: Vec<_> = map.into_values().collect();
    result.sort_by(|a, b| format!("{:?}", a.sequence).cmp(&format!("{:?}", b.sequence)));
    result
}

/// 解析 action 字符串为 KeyAction
fn parse_action(s: &str) -> KeyAction {
    match s.to_lowercase().as_str() {
        "submit" => KeyAction::Submit,
        "cancel" => KeyAction::Cancel,
        "clear" => KeyAction::Clear,
        "compact" => KeyAction::Compact,
        "toggle_vim" | "vim" => KeyAction::ToggleVim,
        "toggle_theme" | "theme" => KeyAction::ToggleTheme,
        "toggle_fast" | "fast" => KeyAction::ToggleFast,
        "next_history" => KeyAction::NextHistory,
        "prev_history" => KeyAction::PrevHistory,
        "copy" => KeyAction::Copy,
        "paste" => KeyAction::Paste,
        "quit" | "exit" => KeyAction::Quit,
        "help" => KeyAction::Help,
        "tab" => KeyAction::Tab,
        "new_line" => KeyAction::NewLine,
        "home" => KeyAction::CursorHome,
        "end" => KeyAction::CursorEnd,
        "delete_word" => KeyAction::DeleteWord,
        "delete_line" => KeyAction::DeleteLine,
        _ if s.starts_with('/') => KeyAction::SlashCommand(s.to_string()),
        other => KeyAction::Custom(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_load_empty_config() {
        let config = serde_json::json!({});
        let bindings = load_user_keybindings(&config);
        assert!(bindings.is_empty());
    }

    #[test]
    fn test_load_valid_binding() {
        let config = serde_json::json!({ "ctrl+k": "compact" });
        let bindings = load_user_keybindings(&config);
        assert_eq!(bindings.len(), 1);
        assert_eq!(bindings[0].action, KeyAction::Compact);
    }

    #[test]
    fn test_load_invalid_key_skipped() {
        let config = serde_json::json!({ "invalid!!!": "submit" });
        let bindings = load_user_keybindings(&config);
        assert!(bindings.is_empty());
    }

    #[test]
    fn test_merge_user_overrides_default() {
        let defaults = vec![KeyBinding {
            sequence: KeySequence::ctrl('k'),
            action: KeyAction::Compact,
            description: "default".into(),
            context: None,
        }];
        let user = vec![KeyBinding {
            sequence: KeySequence::ctrl('k'),
            action: KeyAction::Clear,
            description: "user override".into(),
            context: None,
        }];
        let merged = merge_keybindings(defaults, user);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].action, KeyAction::Clear);
    }

    #[test]
    fn test_parse_action() {
        assert_eq!(parse_action("submit"), KeyAction::Submit);
        assert_eq!(parse_action("quit"), KeyAction::Quit);
        assert_eq!(
            parse_action("/help"),
            KeyAction::SlashCommand("/help".into())
        );
        assert_eq!(
            parse_action("custom_thing"),
            KeyAction::Custom("custom_thing".into())
        );
    }
}
