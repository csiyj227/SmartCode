//! Key binding string parser
//!
//! Parses key binding strings like "ctrl+shift+p", "cmd+k cmd+s" (chords).
//! Supports modifiers, special keys, and key sequences.

use crossterm::event::{KeyCode, KeyModifiers};
use super::types::KeySequence;

/// A chord is a sequence of key combinations that must be pressed in order.
/// For example, "cmd+k cmd+s" is a chord of two key sequences.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KeyChord {
    pub steps: Vec<KeySequence>,
}

impl KeyChord {
    /// Create a single-step chord
    pub fn single(seq: KeySequence) -> Self {
        Self { steps: vec![seq] }
    }

    /// Create a multi-step chord
    pub fn multi(steps: Vec<KeySequence>) -> Self {
        Self { steps }
    }

    /// Number of steps in this chord
    pub fn len(&self) -> usize {
        self.steps.len()
    }

    /// Check if chord is empty
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    /// Check if this is a single key (not a chord)
    pub fn is_single(&self) -> bool {
        self.steps.len() == 1
    }
}

/// Parse a single key binding string (no chords)
///
/// Supported formats:
/// - "ctrl+c", "ctrl+shift+k"
/// - "enter", "esc", "tab", "up", "down"
/// - "f1"..="f12"
/// - "a"..="z" (single character)
/// - "space", "backspace", "delete"
/// - "cmd+k" (cmd/command = Super modifier)
/// - "alt+shift+enter"
pub fn parse_keybinding(s: &str) -> Result<KeySequence, String> {
    let lower = s.to_lowercase();
    let trimmed = lower.trim();

    if trimmed.is_empty() {
        return Err("Empty key binding string".into());
    }

    let parts: Vec<&str> = trimmed.split('+').map(|p| p.trim()).collect();

    let mut modifiers = KeyModifiers::NONE;
    let mut key_part = None;

    for part in &parts {
        match *part {
            "ctrl" | "control" => modifiers |= KeyModifiers::CONTROL,
            "shift" => modifiers |= KeyModifiers::SHIFT,
            "alt" | "meta" | "option" | "opt" => modifiers |= KeyModifiers::ALT,
            "super" | "cmd" | "command" | "win" | "windows" => modifiers |= KeyModifiers::SUPER,
            other => {
                if key_part.is_some() {
                    return Err(format!("Multiple keys specified: {}", s));
                }
                key_part = Some(other);
            }
        }
    }

    let key_str = key_part.ok_or_else(|| format!("No key specified: {}", s))?;
    let key = parse_key_code(key_str)?;

    Ok(KeySequence { key, modifiers })
}

/// Parse a chord string (space-separated key bindings)
///
/// Example: "cmd+k cmd+s" -> two-step chord
pub fn parse_chord(s: &str) -> Result<KeyChord, String> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return Err("Empty chord string".into());
    }

    // Split by spaces, but be careful not to split within a single binding
    let parts: Vec<&str> = trimmed.split_whitespace().collect();

    if parts.is_empty() {
        return Err("Empty chord string".into());
    }

    let mut steps = Vec::new();
    for part in parts {
        steps.push(parse_keybinding(part)?);
    }

    Ok(KeyChord { steps })
}

/// Parse a key code string to KeyCode
fn parse_key_code(s: &str) -> Result<KeyCode, String> {
    match s {
        // Enter/Return
        "enter" | "return" | "cr" => Ok(KeyCode::Enter),
        // Escape
        "esc" | "escape" => Ok(KeyCode::Esc),
        // Tab
        "tab" => Ok(KeyCode::Tab),
        // Backspace
        "backspace" | "bs" | "bksp" => Ok(KeyCode::Backspace),
        // Delete
        "delete" | "del" => Ok(KeyCode::Delete),
        // Arrow keys
        "up" | "arrowup" => Ok(KeyCode::Up),
        "down" | "arrowdown" => Ok(KeyCode::Down),
        "left" | "arrowleft" => Ok(KeyCode::Left),
        "right" | "arrowright" => Ok(KeyCode::Right),
        // Navigation
        "home" => Ok(KeyCode::Home),
        "end" => Ok(KeyCode::End),
        "pageup" | "pgup" => Ok(KeyCode::PageUp),
        "pagedown" | "pgdown" | "pgdn" => Ok(KeyCode::PageDown),
        "insert" | "ins" => Ok(KeyCode::Insert),
        // Space
        "space" | "spc" => Ok(KeyCode::Char(' ')),
        // Plus sign (needs special handling since + is the separator)
        "plus" => Ok(KeyCode::Char('+')),
        // Minus
        "minus" | "dash" => Ok(KeyCode::Char('-')),
        // Function keys: f1 through f12
        s if s.starts_with('f') && s.len() >= 2 && s.len() <= 3 => {
            let num: u8 = s[1..].parse().map_err(|_| format!("Invalid function key: {}", s))?;
            if (1..=12).contains(&num) {
                Ok(KeyCode::F(num))
            } else {
                Err(format!("Function key out of range (F1-F12): F{}", num))
            }
        }
        // Single character
        s if s.len() == 1 => {
            let ch = s.chars().next().unwrap();
            Ok(KeyCode::Char(ch))
        }
        // Bracket keys
        "bracketleft" | "lbracket" => Ok(KeyCode::Char('[')),
        "bracketright" | "rbracket" => Ok(KeyCode::Char(']')),
        // Slash
        "slash" | "fwdslash" => Ok(KeyCode::Char('/')),
        "backslash" | "bslash" => Ok(KeyCode::Char('\\')),
        // Other
        _ => Err(format!("Unknown key: {}", s)),
    }
}

/// Format a KeySequence back to a human-readable string
pub fn format_keybinding(seq: &KeySequence) -> String {
    let mut parts: Vec<String> = Vec::new();

    if seq.modifiers.contains(KeyModifiers::CONTROL) {
        parts.push("Ctrl".into());
    }
    if seq.modifiers.contains(KeyModifiers::SHIFT) {
        parts.push("Shift".into());
    }
    if seq.modifiers.contains(KeyModifiers::ALT) {
        parts.push("Alt".into());
    }
    if seq.modifiers.contains(KeyModifiers::SUPER) {
        parts.push("Super".into());
    }

    let key = format_key_code(&seq.key);
    parts.push(key);
    parts.join("+")
}

/// Format a KeyCode to its string representation
fn format_key_code(key: &KeyCode) -> String {
    match key {
        KeyCode::Enter => "Enter".to_string(),
        KeyCode::Esc => "Esc".to_string(),
        KeyCode::Tab => "Tab".to_string(),
        KeyCode::Backspace => "Backspace".to_string(),
        KeyCode::Delete => "Delete".to_string(),
        KeyCode::Up => "Up".to_string(),
        KeyCode::Down => "Down".to_string(),
        KeyCode::Left => "Left".to_string(),
        KeyCode::Right => "Right".to_string(),
        KeyCode::Home => "Home".to_string(),
        KeyCode::End => "End".to_string(),
        KeyCode::PageUp => "PageUp".to_string(),
        KeyCode::PageDown => "PageDown".to_string(),
        KeyCode::Insert => "Insert".to_string(),
        KeyCode::F(n) => format!("F{}", n),
        KeyCode::Char(' ') => "Space".to_string(),
        KeyCode::Char(c) => c.to_uppercase().to_string(),
        _ => "?".to_string(),
    }
}

/// Format a KeyChord to a human-readable string
pub fn format_chord(chord: &KeyChord) -> String {
    chord
        .steps
        .iter()
        .map(|s| format_keybinding(s))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Normalize a key binding string (parse and re-format for consistency)
pub fn normalize_keybinding(s: &str) -> Result<String, String> {
    let seq = parse_keybinding(s)?;
    Ok(format_keybinding(&seq))
}

/// Normalize a chord string
pub fn normalize_chord(s: &str) -> Result<String, String> {
    let chord = parse_chord(s)?;
    Ok(format_chord(&chord))
}

/// Check if a string looks like a valid keybinding (basic validation)
pub fn is_valid_keybinding(s: &str) -> bool {
    parse_keybinding(s).is_ok()
}

/// Check if a string looks like a valid chord
pub fn is_valid_chord(s: &str) -> bool {
    parse_chord(s).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_simple_char() {
        let seq = parse_keybinding("a").unwrap();
        assert_eq!(seq.key, KeyCode::Char('a'));
        assert_eq!(seq.modifiers, KeyModifiers::NONE);
    }

    #[test]
    fn test_parse_ctrl_c() {
        let seq = parse_keybinding("ctrl+c").unwrap();
        assert_eq!(seq.key, KeyCode::Char('c'));
        assert!(seq.modifiers.contains(KeyModifiers::CONTROL));
    }

    #[test]
    fn test_parse_ctrl_shift() {
        let seq = parse_keybinding("ctrl+shift+k").unwrap();
        assert!(seq.modifiers.contains(KeyModifiers::CONTROL));
        assert!(seq.modifiers.contains(KeyModifiers::SHIFT));
        assert_eq!(seq.key, KeyCode::Char('k'));
    }

    #[test]
    fn test_parse_enter() {
        let seq = parse_keybinding("enter").unwrap();
        assert_eq!(seq.key, KeyCode::Enter);
    }

    #[test]
    fn test_parse_f1() {
        let seq = parse_keybinding("f1").unwrap();
        assert_eq!(seq.key, KeyCode::F(1));
    }

    #[test]
    fn test_parse_f12() {
        let seq = parse_keybinding("f12").unwrap();
        assert_eq!(seq.key, KeyCode::F(12));
    }

    #[test]
    fn test_parse_invalid_no_key() {
        assert!(parse_keybinding("ctrl+shift").is_err());
    }

    #[test]
    fn test_parse_invalid_empty() {
        assert!(parse_keybinding("").is_err());
    }

    #[test]
    fn test_parse_cmd_modifier() {
        let seq = parse_keybinding("cmd+k").unwrap();
        assert!(seq.modifiers.contains(KeyModifiers::SUPER));
        assert_eq!(seq.key, KeyCode::Char('k'));
    }

    #[test]
    fn test_parse_alt_modifier() {
        let seq = parse_keybinding("alt+x").unwrap();
        assert!(seq.modifiers.contains(KeyModifiers::ALT));
    }

    #[test]
    fn test_parse_option_as_alt() {
        let seq = parse_keybinding("option+a").unwrap();
        assert!(seq.modifiers.contains(KeyModifiers::ALT));
    }

    #[test]
    fn test_parse_space() {
        let seq = parse_keybinding("space").unwrap();
        assert_eq!(seq.key, KeyCode::Char(' '));
    }

    #[test]
    fn test_parse_special_keys() {
        assert_eq!(parse_keybinding("home").unwrap().key, KeyCode::Home);
        assert_eq!(parse_keybinding("end").unwrap().key, KeyCode::End);
        assert_eq!(parse_keybinding("pgup").unwrap().key, KeyCode::PageUp);
        assert_eq!(parse_keybinding("pgdown").unwrap().key, KeyCode::PageDown);
        assert_eq!(parse_keybinding("insert").unwrap().key, KeyCode::Insert);
        assert_eq!(parse_keybinding("backspace").unwrap().key, KeyCode::Backspace);
        assert_eq!(parse_keybinding("delete").unwrap().key, KeyCode::Delete);
    }

    #[test]
    fn test_format_roundtrip() {
        let original = "Ctrl+C";
        let seq = parse_keybinding(original).unwrap();
        let formatted = format_keybinding(&seq);
        assert_eq!(formatted, original);
    }

    #[test]
    fn test_format_simple() {
        let seq = KeySequence::simple(KeyCode::Enter);
        assert_eq!(format_keybinding(&seq), "Enter");
    }

    #[test]
    fn test_parse_chord_single() {
        let chord = parse_chord("ctrl+k").unwrap();
        assert!(chord.is_single());
        assert_eq!(chord.len(), 1);
    }

    #[test]
    fn test_parse_chord_multi() {
        let chord = parse_chord("ctrl+k ctrl+s").unwrap();
        assert_eq!(chord.len(), 2);
        assert!(!chord.is_single());
        assert_eq!(chord.steps[0].key, KeyCode::Char('k'));
        assert_eq!(chord.steps[1].key, KeyCode::Char('s'));
    }

    #[test]
    fn test_format_chord() {
        let chord = parse_chord("ctrl+k ctrl+s").unwrap();
        let formatted = format_chord(&chord);
        assert_eq!(formatted, "Ctrl+K Ctrl+S");
    }

    #[test]
    fn test_normalize_keybinding() {
        assert_eq!(normalize_keybinding("CTRL+c").unwrap(), "Ctrl+C");
        assert_eq!(normalize_keybinding("Control+Enter").unwrap(), "Ctrl+Enter");
    }

    #[test]
    fn test_is_valid_keybinding() {
        assert!(is_valid_keybinding("ctrl+c"));
        assert!(is_valid_keybinding("enter"));
        assert!(!is_valid_keybinding(""));
        assert!(!is_valid_keybinding("ctrl+shift"));
    }

    #[test]
    fn test_parse_bracket_keys() {
        assert_eq!(parse_keybinding("lbracket").unwrap().key, KeyCode::Char('['));
        assert_eq!(parse_keybinding("rbracket").unwrap().key, KeyCode::Char(']'));
    }

    #[test]
    fn test_parse_case_insensitive() {
        let seq1 = parse_keybinding("CTRL+C").unwrap();
        let seq2 = parse_keybinding("ctrl+c").unwrap();
        assert_eq!(seq1.key, seq2.key);
        assert_eq!(seq1.modifiers, seq2.modifiers);
    }

    #[test]
    fn test_parse_f_key_out_of_range() {
        assert!(parse_keybinding("f0").is_err());
        assert!(parse_keybinding("f13").is_err());
    }
}
