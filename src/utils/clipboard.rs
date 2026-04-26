//! Clipboard utilities
//!
//! Cross-platform clipboard access using pbcopy/pbpaste (macOS),
//! xclip, or xsel (Linux).

use std::process::{Command, Stdio};
use std::io::Write;

/// Copy text to the system clipboard.
pub fn copy_to_clipboard(text: &str) -> anyhow::Result<()> {
    let (cmd, args) = clipboard_copy_command()?;
    let mut child = Command::new(cmd)
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| anyhow::anyhow!("Failed to spawn clipboard command: {}", e))?;

    if let Some(ref mut stdin) = child.stdin {
        stdin.write_all(text.as_bytes())?;
    }

    let status = child.wait()?;
    if status.success() {
        Ok(())
    } else {
        anyhow::bail!("Clipboard copy command failed")
    }
}

/// Read text from the system clipboard.
pub fn read_from_clipboard() -> anyhow::Result<String> {
    let (cmd, args) = clipboard_paste_command()?;
    let output = Command::new(cmd)
        .args(&args)
        .output()
        .map_err(|e| anyhow::anyhow!("Failed to read clipboard: {}", e))?;

    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    } else {
        anyhow::bail!("Clipboard paste command failed")
    }
}

/// Check whether clipboard commands are available.
pub fn clipboard_available() -> bool {
    clipboard_copy_command().is_ok()
}

/// Determine the copy command for the current platform.
fn clipboard_copy_command() -> anyhow::Result<(&'static str, Vec<&'static str>)> {
    if cfg!(target_os = "macos") {
        Ok(("pbcopy", vec![]))
    } else if cfg!(target_os = "linux") {
        // Try xclip first, then xsel
        if command_exists("xclip") {
            Ok(("xclip", vec!["-selection", "clipboard"]))
        } else if command_exists("xsel") {
            Ok(("xsel", vec!["--clipboard", "--input"]))
        } else {
            anyhow::bail!("No clipboard utility found (install xclip or xsel)")
        }
    } else if cfg!(target_os = "windows") {
        Ok(("clip", vec![]))
    } else {
        anyhow::bail!("Clipboard not supported on this platform")
    }
}

/// Determine the paste command for the current platform.
fn clipboard_paste_command() -> anyhow::Result<(&'static str, Vec<&'static str>)> {
    if cfg!(target_os = "macos") {
        Ok(("pbpaste", vec![]))
    } else if cfg!(target_os = "linux") {
        if command_exists("xclip") {
            Ok(("xclip", vec!["-selection", "clipboard", "-o"]))
        } else if command_exists("xsel") {
            Ok(("xsel", vec!["--clipboard", "--output"]))
        } else {
            anyhow::bail!("No clipboard utility found (install xclip or xsel)")
        }
    } else if cfg!(target_os = "windows") {
        Ok(("powershell", vec!["-command", "Get-Clipboard"]))
    } else {
        anyhow::bail!("Clipboard not supported on this platform")
    }
}

fn command_exists(cmd: &str) -> bool {
    Command::new("which")
        .arg(cmd)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_clipboard_available() {
        // On macOS this should be true, on CI it might not be.
        // Just ensure it does not panic.
        let _ = clipboard_available();
    }

    #[test]
    fn test_clipboard_copy_command_resolved() {
        // Should resolve without panic on macOS/Linux
        let result = clipboard_copy_command();
        if cfg!(target_os = "macos") {
            assert!(result.is_ok());
            assert_eq!(result.unwrap().0, "pbcopy");
        }
    }

    #[test]
    fn test_clipboard_paste_command_resolved() {
        let result = clipboard_paste_command();
        if cfg!(target_os = "macos") {
            assert!(result.is_ok());
            assert_eq!(result.unwrap().0, "pbpaste");
        }
    }

    #[test]
    fn test_clipboard_roundtrip() {
        if !clipboard_available() {
            return; // skip on headless CI
        }
        let text = "smart-code-clipboard-test-42";
        copy_to_clipboard(text).unwrap();
        let read = read_from_clipboard().unwrap();
        assert_eq!(read, text);
    }
}
