//! Custom output style loading from config
//!
//! Supports loading user-defined output styles with template strings
//! for different output types (messages, tool calls, errors).

use std::collections::HashMap;
use std::path::Path;

use super::formatter::OutputFormatter;

/// A custom output style loaded from configuration.
///
/// Uses template strings with placeholder substitution for
/// formatting different kinds of output.
#[derive(Debug, Clone)]
pub struct CustomStyle {
    /// Name of this custom style
    pub name: String,
    /// Template for assistant messages. `{message}` is replaced with content.
    pub message_template: String,
    /// Template for tool calls. `{tool}` and `{args}` are replaced.
    pub tool_call_template: String,
    /// Template for errors. `{error}` is replaced with the error text.
    pub error_template: String,
}

impl Default for CustomStyle {
    fn default() -> Self {
        Self {
            name: "custom".to_string(),
            message_template: "{message}".to_string(),
            tool_call_template: "[{tool}] {args}".to_string(),
            error_template: "ERROR: {error}".to_string(),
        }
    }
}

impl CustomStyle {
    /// Create a new custom style with the given name.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Default::default()
        }
    }

    /// Set the message template.
    pub fn with_message_template(mut self, template: impl Into<String>) -> Self {
        self.message_template = template.into();
        self
    }

    /// Set the tool call template.
    pub fn with_tool_call_template(mut self, template: impl Into<String>) -> Self {
        self.tool_call_template = template.into();
        self
    }

    /// Set the error template.
    pub fn with_error_template(mut self, template: impl Into<String>) -> Self {
        self.error_template = template.into();
        self
    }

    /// Apply a template by replacing placeholders.
    fn apply_template(template: &str, vars: &[(&str, &str)]) -> String {
        let mut result = template.to_string();
        for (key, value) in vars {
            result = result.replace(&format!("{{{}}}", key), value);
        }
        result
    }
}

impl OutputFormatter for CustomStyle {
    fn format_message(&self, message: &str) -> String {
        CustomStyle::apply_template(&self.message_template, &[("message", message)])
    }

    fn format_tool_call(&self, tool_name: &str, args: &HashMap<String, String>) -> String {
        let args_str = args
            .iter()
            .map(|(k, v)| format!("{}={}", k, v))
            .collect::<Vec<_>>()
            .join(", ");
        CustomStyle::apply_template(
            &self.tool_call_template,
            &[("tool", tool_name), ("args", &args_str)],
        )
    }

    fn format_error(&self, error: &str) -> String {
        CustomStyle::apply_template(&self.error_template, &[("error", error)])
    }

    fn style_name(&self) -> &str {
        &self.name
    }
}

/// Load a custom style from a TOML config file.
///
/// Expected format:
/// ```toml
/// name = "my-style"
/// message_template = ">> {message}"
/// tool_call_template = "[TOOL:{tool}] {args}"
/// error_template = "!!! {error}"
/// ```
pub fn load_custom_style(path: &Path) -> anyhow::Result<CustomStyle> {
    let content = std::fs::read_to_string(path)?;
    let table: toml::Table = content.parse()?;

    let name = table
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or_else(|| {
            path.file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("unnamed")
        })
        .to_string();

    let message_template = table
        .get("message_template")
        .and_then(|v| v.as_str())
        .unwrap_or("{message}")
        .to_string();

    let tool_call_template = table
        .get("tool_call_template")
        .and_then(|v| v.as_str())
        .unwrap_or("[{tool}] {args}")
        .to_string();

    let error_template = table
        .get("error_template")
        .and_then(|v| v.as_str())
        .unwrap_or("ERROR: {error}")
        .to_string();

    Ok(CustomStyle {
        name,
        message_template,
        tool_call_template,
        error_template,
    })
}

/// Load all custom styles from a directory of TOML files.
pub fn load_custom_styles_from_dir(dir: &Path) -> Vec<CustomStyle> {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return Vec::new(),
    };

    let mut styles = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("toml") {
            match load_custom_style(&path) {
                Ok(style) => styles.push(style),
                Err(e) => {
                    tracing::warn!("Failed to load custom style {:?}: {}", path, e);
                }
            }
        }
    }
    styles
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_custom_style_default() {
        let style = CustomStyle::default();
        assert_eq!(style.name, "custom");
        assert!(style.message_template.contains("{message}"));
    }

    #[test]
    fn test_custom_style_builder() {
        let style = CustomStyle::new("test")
            .with_message_template(">> {message}")
            .with_error_template("!! {error}");
        assert_eq!(style.name, "test");
        assert_eq!(style.message_template, ">> {message}");
        assert_eq!(style.error_template, "!! {error}");
    }

    #[test]
    fn test_format_message() {
        let style = CustomStyle::new("test").with_message_template("AI: {message}");
        let result = style.format_message("hello world");
        assert_eq!(result, "AI: hello world");
    }

    #[test]
    fn test_format_error() {
        let style = CustomStyle::new("test").with_error_template("[ERR] {error}");
        let result = style.format_error("something broke");
        assert_eq!(result, "[ERR] something broke");
    }

    #[test]
    fn test_format_tool_call() {
        let style =
            CustomStyle::new("test").with_tool_call_template("TOOL({tool}): {args}");
        let mut args = HashMap::new();
        args.insert("file".into(), "test.rs".into());
        let result = style.format_tool_call("read", &args);
        assert!(result.contains("TOOL(read)"));
        assert!(result.contains("file=test.rs"));
    }

    #[test]
    fn test_format_tool_call_empty_args() {
        let style = CustomStyle::default();
        let args = HashMap::new();
        let result = style.format_tool_call("noop", &args);
        assert!(result.contains("noop"));
    }

    #[test]
    fn test_apply_template_no_placeholders() {
        let result = CustomStyle::apply_template("static text", &[]);
        assert_eq!(result, "static text");
    }

    #[test]
    fn test_apply_template_multiple_placeholders() {
        let result = CustomStyle::apply_template(
            "{a} and {b}",
            &[("a", "first"), ("b", "second")],
        );
        assert_eq!(result, "first and second");
    }

    #[test]
    fn test_load_custom_style_from_file() {
        let tmp = tempfile::TempDir::new().unwrap();
        let style_file = tmp.path().join("my_style.toml");
        std::fs::write(
            &style_file,
            r#"
name = "fancy"
message_template = ">>> {message}"
tool_call_template = "TOOL[{tool}]: {args}"
error_template = "!!! {error}"
"#,
        )
        .unwrap();

        let style = load_custom_style(&style_file).unwrap();
        assert_eq!(style.name, "fancy");
        assert_eq!(style.message_template, ">>> {message}");
    }

    #[test]
    fn test_load_custom_style_missing_file() {
        let result = load_custom_style(Path::new("/nonexistent/style.toml"));
        assert!(result.is_err());
    }

    #[test]
    fn test_load_custom_styles_from_dir() {
        let tmp = tempfile::TempDir::new().unwrap();
        std::fs::write(
            tmp.path().join("a.toml"),
            "name = \"alpha\"\n",
        )
        .unwrap();
        std::fs::write(
            tmp.path().join("b.toml"),
            "name = \"beta\"\n",
        )
        .unwrap();
        // Non-toml should be ignored
        std::fs::write(tmp.path().join("c.json"), "{}").unwrap();

        let styles = load_custom_styles_from_dir(tmp.path());
        assert_eq!(styles.len(), 2);
    }

    #[test]
    fn test_load_custom_styles_nonexistent_dir() {
        let styles = load_custom_styles_from_dir(Path::new("/no/such/dir"));
        assert!(styles.is_empty());
    }

    #[test]
    fn test_custom_style_as_formatter() {
        let style = CustomStyle::new("boxed")
            .with_message_template("[{message}]");
        let formatter: &dyn OutputFormatter = &style;
        assert_eq!(formatter.format_message("hi"), "[hi]");
        assert_eq!(formatter.style_name(), "boxed");
    }
}
