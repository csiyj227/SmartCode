/// ANSI escape code handling utilities.

/// Regex-free ANSI escape sequence stripping.
/// Handles CSI sequences (ESC [ ... final_byte) and OSC sequences (ESC ] ... ST).
pub fn strip_ansi(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            match chars.peek() {
                Some('[') => {
                    chars.next(); // consume '['
                    // CSI: skip until 0x40..=0x7E
                    while let Some(&c) = chars.peek() {
                        chars.next();
                        if ('@'..='~').contains(&c) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next(); // consume ']'
                    // OSC: skip until BEL or ST (ESC \)
                    while let Some(c) = chars.next() {
                        if c == '\x07' {
                            break;
                        }
                        if c == '\x1b' {
                            if chars.peek() == Some(&'\\') {
                                chars.next();
                            }
                            break;
                        }
                    }
                }
                _ => {
                    // Other escape -- skip next char
                    chars.next();
                }
            }
        } else {
            result.push(ch);
        }
    }
    result
}

/// Returns true if the text contains ANSI escape sequences.
pub fn has_ansi(text: &str) -> bool {
    text.contains('\x1b')
}

/// Returns the visible length of a string (excluding ANSI escape codes).
pub fn ansi_visible_len(text: &str) -> usize {
    if !has_ansi(text) {
        return text.len();
    }
    strip_ansi(text).len()
}

/// Heuristic check for binary content.
/// Returns true if the content has a high proportion of non-text bytes.
pub fn is_binary_content(data: &[u8]) -> bool {
    if data.is_empty() {
        return false;
    }
    // Check first 8KB at most
    let check_len = data.len().min(8192);
    let sample = &data[..check_len];
    let null_count = sample.iter().filter(|&&b| b == 0).count();
    if null_count > 0 {
        return true;
    }
    let non_text = sample
        .iter()
        .filter(|&&b| b < 0x08 || (b > 0x0d && b < 0x20 && b != 0x1b))
        .count();
    (non_text as f64 / sample.len() as f64) > 0.1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_strip_ansi_no_codes() {
        assert_eq!(strip_ansi("hello world"), "hello world");
    }

    #[test]
    fn test_strip_ansi_color() {
        assert_eq!(strip_ansi("\x1b[31mred\x1b[0m"), "red");
    }

    #[test]
    fn test_strip_ansi_multiple() {
        let input = "\x1b[1m\x1b[32mbold green\x1b[0m normal";
        assert_eq!(strip_ansi(input), "bold green normal");
    }

    #[test]
    fn test_has_ansi() {
        assert!(has_ansi("\x1b[31mred\x1b[0m"));
        assert!(!has_ansi("plain text"));
    }

    #[test]
    fn test_ansi_visible_len() {
        assert_eq!(ansi_visible_len("\x1b[31mred\x1b[0m"), 3);
        assert_eq!(ansi_visible_len("hello"), 5);
    }

    #[test]
    fn test_is_binary_content_text() {
        assert!(!is_binary_content(b"Hello, world!\nThis is text."));
    }

    #[test]
    fn test_is_binary_content_binary() {
        assert!(is_binary_content(b"\x00\x01\x02\x03\x04"));
    }

    #[test]
    fn test_is_binary_content_empty() {
        assert!(!is_binary_content(b""));
    }
}
