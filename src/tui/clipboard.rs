//! Cross-platform clipboard support.
//!
//! Provides a `Clipboard` struct with `copy()`, `paste()`, and `has_content()`
//! methods. Uses platform-native tools (pbcopy/pbpaste on macOS,
//! xclip/xsel/wl-copy on Linux) with an internal buffer fallback.

/// Cross-platform clipboard manager.
///
/// Attempts to use system clipboard tools. If none are available,
/// falls back to an in-process buffer (lost on exit).
pub struct Clipboard {
    /// Internal fallback buffer when system clipboard is unavailable.
    internal_buffer: String,
    /// Whether to prefer the internal buffer (e.g. after a system tool failure).
    use_internal: bool,
}

impl Clipboard {
    /// Create a new clipboard manager.
    pub fn new() -> Self {
        Self {
            internal_buffer: String::new(),
            use_internal: false,
        }
    }

    /// Copy text to the clipboard.
    ///
    /// Tries system clipboard first, falls back to internal buffer.
    pub fn copy(&mut self, text: &str) -> Result<(), ClipboardError> {
        // Always update internal buffer as fallback.
        self.internal_buffer = text.to_string();

        if self.use_internal {
            return Ok(());
        }

        match copy_system(text) {
            Ok(()) => Ok(()),
            Err(e) => {
                // System clipboard failed; use internal buffer silently.
                tracing::debug!("System clipboard unavailable, using internal buffer: {}", e);
                self.use_internal = true;
                Ok(())
            }
        }
    }

    /// Paste text from the clipboard.
    ///
    /// Tries system clipboard first, falls back to internal buffer.
    pub fn paste(&self) -> Result<String, ClipboardError> {
        if self.use_internal {
            return Ok(self.internal_buffer.clone());
        }

        match paste_system() {
            Ok(text) => Ok(text),
            Err(_) => {
                // Fallback to internal.
                Ok(self.internal_buffer.clone())
            }
        }
    }

    /// Check if the clipboard has any content.
    pub fn has_content(&self) -> bool {
        if self.use_internal {
            return !self.internal_buffer.is_empty();
        }
        match paste_system() {
            Ok(text) => !text.is_empty(),
            Err(_) => !self.internal_buffer.is_empty(),
        }
    }

    /// Force use of internal buffer only (for testing or restricted envs).
    pub fn force_internal(&mut self) {
        self.use_internal = true;
    }

    /// Get a reference to the internal buffer.
    pub fn internal_buffer(&self) -> &str {
        &self.internal_buffer
    }
}

/// Clipboard errors.
#[derive(Debug)]
pub enum ClipboardError {
    /// No clipboard tool found on this platform.
    NoTool(String),
    /// I/O or process error.
    Io(std::io::Error),
}

impl std::fmt::Display for ClipboardError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoTool(msg) => write!(f, "No clipboard tool: {}", msg),
            Self::Io(e) => write!(f, "Clipboard I/O error: {}", e),
        }
    }
}

impl std::error::Error for ClipboardError {}

impl From<std::io::Error> for ClipboardError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

/// Copy text to the system clipboard.
pub fn copy_to_clipboard(text: &str) -> anyhow::Result<()> {
    copy_system(text).map_err(|e| anyhow::anyhow!("{}", e))
}

/// Read text from the system clipboard.
pub fn read_from_clipboard() -> anyhow::Result<String> {
    paste_system().map_err(|e| anyhow::anyhow!("{}", e))
}

// ── Platform implementations ──

fn copy_system(text: &str) -> Result<(), ClipboardError> {
    #[cfg(target_os = "macos")]
    {
        use std::io::Write;
        use std::process::{Command, Stdio};
        let mut child = Command::new("pbcopy")
            .stdin(Stdio::piped())
            .spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(text.as_bytes())?;
        }
        child.wait()?;
        return Ok(());
    }

    #[cfg(target_os = "linux")]
    {
        use std::io::Write;
        use std::process::{Command, Stdio};
        let commands: &[(&str, &[&str])] = &[
            ("xclip", &["-selection", "clipboard"]),
            ("xsel", &["--clipboard", "--input"]),
            ("wl-copy", &[]),
        ];
        for (cmd, args) in commands {
            if let Ok(mut child) = Command::new(cmd)
                .args(*args)
                .stdin(Stdio::piped())
                .spawn()
            {
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = stdin.write_all(text.as_bytes());
                }
                let _ = child.wait();
                return Ok(());
            }
        }
        return Err(ClipboardError::NoTool(
            "No clipboard tool found (need xclip, xsel, or wl-copy)".into(),
        ));
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        Err(ClipboardError::NoTool(
            "Clipboard not supported on this platform".into(),
        ))
    }
}

fn paste_system() -> Result<String, ClipboardError> {
    #[cfg(target_os = "macos")]
    {
        let output = std::process::Command::new("pbpaste").output()?;
        return Ok(String::from_utf8_lossy(&output.stdout).to_string());
    }

    #[cfg(target_os = "linux")]
    {
        let commands: &[(&str, &[&str])] = &[
            ("xclip", &["-selection", "clipboard", "-o"]),
            ("xsel", &["--clipboard", "--output"]),
            ("wl-paste", &[]),
        ];
        for (cmd, args) in commands {
            if let Ok(output) = std::process::Command::new(cmd).args(*args).output() {
                if output.status.success() {
                    return Ok(String::from_utf8_lossy(&output.stdout).to_string());
                }
            }
        }
        return Err(ClipboardError::NoTool(
            "No clipboard tool found".into(),
        ));
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        Err(ClipboardError::NoTool(
            "Clipboard not supported on this platform".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_clipboard_functions_exist() {
        // Verify the public free functions compile.
        let _ = copy_to_clipboard as fn(&str) -> anyhow::Result<()>;
        let _ = read_from_clipboard as fn() -> anyhow::Result<String>;
    }

    #[test]
    fn test_internal_clipboard_copy_paste() {
        let mut cb = Clipboard::new();
        cb.force_internal();
        cb.copy("hello clipboard").unwrap();
        assert_eq!(cb.paste().unwrap(), "hello clipboard");
    }

    #[test]
    fn test_internal_clipboard_has_content() {
        let mut cb = Clipboard::new();
        cb.force_internal();
        assert!(!cb.has_content());
        cb.copy("data").unwrap();
        assert!(cb.has_content());
    }

    #[test]
    fn test_internal_clipboard_overwrite() {
        let mut cb = Clipboard::new();
        cb.force_internal();
        cb.copy("first").unwrap();
        cb.copy("second").unwrap();
        assert_eq!(cb.paste().unwrap(), "second");
    }

    #[test]
    fn test_internal_clipboard_empty_string() {
        let mut cb = Clipboard::new();
        cb.force_internal();
        cb.copy("").unwrap();
        assert!(!cb.has_content());
        assert_eq!(cb.paste().unwrap(), "");
    }

    #[test]
    fn test_clipboard_error_display() {
        let err = ClipboardError::NoTool("test".into());
        assert!(format!("{}", err).contains("test"));

        let io_err = ClipboardError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "not found",
        ));
        assert!(format!("{}", io_err).contains("not found"));
    }

    #[test]
    fn test_internal_buffer_accessor() {
        let mut cb = Clipboard::new();
        cb.force_internal();
        cb.copy("peek").unwrap();
        assert_eq!(cb.internal_buffer(), "peek");
    }
}
