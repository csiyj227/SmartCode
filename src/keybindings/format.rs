//! 键绑定格式化显示

use crossterm::event::{KeyCode, KeyModifiers};
use super::types::*;
use super::parser;

/// 格式化键绑定为显示字符串（平台感知）
pub fn format_display(binding: &KeyBinding) -> String {
    let key_str = format_key_platform(&binding.sequence);
    format!("{:15} — {}", key_str, binding.description)
}

/// 平台感知的键格式化
pub fn format_key_platform(seq: &KeySequence) -> String {
    if cfg!(target_os = "macos") {
        format_key_macos(seq)
    } else {
        parser::format_keybinding(seq)
    }
}

/// macOS 风格格式化（使用符号）
fn format_key_macos(seq: &KeySequence) -> String {
    let mut parts: Vec<String> = Vec::new();

    if seq.modifiers.contains(KeyModifiers::CONTROL) {
        parts.push("\u{2303}".into());
    }
    if seq.modifiers.contains(KeyModifiers::ALT) {
        parts.push("\u{2325}".into());
    }
    if seq.modifiers.contains(KeyModifiers::SHIFT) {
        parts.push("\u{21E7}".into());
    }
    if seq.modifiers.contains(KeyModifiers::SUPER) {
        parts.push("\u{2318}".into());
    }

    let key = match seq.key {
        KeyCode::Enter => "\u{21B5}".to_string(),
        KeyCode::Esc => "\u{238B}".to_string(),
        KeyCode::Tab => "\u{21E5}".to_string(),
        KeyCode::Backspace => "\u{232B}".to_string(),
        KeyCode::Delete => "\u{2326}".to_string(),
        KeyCode::Up => "\u{2191}".to_string(),
        KeyCode::Down => "\u{2193}".to_string(),
        KeyCode::Left => "\u{2190}".to_string(),
        KeyCode::Right => "\u{2192}".to_string(),
        KeyCode::Char(c) => c.to_uppercase().to_string(),
        KeyCode::F(n) => format!("F{}", n),
        _ => "?".to_string(),
    };
    parts.push(key);

    parts.join("")
}

/// 格式化所有键绑定为帮助文本
pub fn format_help(bindings: &[&KeyBinding]) -> String {
    let mut output = String::from("\u{952E}\u{76D8}\u{5FEB}\u{6377}\u{952E}:\n\n");
    for binding in bindings {
        output.push_str(&format!("  {}\n", format_display(binding)));
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyCode;

    #[test]
    fn test_format_display() {
        let binding = KeyBinding {
            sequence: KeySequence::ctrl('c'),
            action: KeyAction::Cancel,
            description: "\u{53D6}\u{6D88}".into(),
            context: None,
        };
        let display = format_display(&binding);
        assert!(display.contains("\u{53D6}\u{6D88}"));
    }

    #[test]
    fn test_format_help() {
        let binding = KeyBinding {
            sequence: KeySequence::simple(KeyCode::Enter),
            action: KeyAction::Submit,
            description: "\u{63D0}\u{4EA4}".into(),
            context: None,
        };
        let help = format_help(&[&binding]);
        assert!(help.contains("\u{952E}\u{76D8}\u{5FEB}\u{6377}\u{952E}"));
        assert!(help.contains("\u{63D0}\u{4EA4}"));
    }
}
