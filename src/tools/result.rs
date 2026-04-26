use serde::{Deserialize, Serialize};

/// Result of a tool execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolResult {
    /// The output content.
    pub output: ToolOutput,
    /// Whether the tool execution resulted in an error.
    pub is_error: bool,
    /// Optional metadata about the execution.
    pub metadata: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ToolOutput {
    /// Plain text output.
    Text(String),
    /// Structured JSON output.
    Json(serde_json::Value),
    /// Output was too large and persisted to disk.
    Persisted {
        /// Preview of the first ~2KB.
        preview: String,
        /// Path to the full output file.
        path: String,
    },
}

impl ToolOutput {
    /// Get the JSON value if this is a Json variant
    pub fn as_json(&self) -> Option<&serde_json::Value> {
        match self {
            ToolOutput::Json(v) => Some(v),
            _ => None,
        }
    }

    /// Get the text if this is a Text variant
    pub fn as_text(&self) -> Option<&str> {
        match self {
            ToolOutput::Text(t) => Some(t.as_str()),
            _ => None,
        }
    }
}

impl ToolResult {
    pub fn success(text: impl Into<String>) -> Self {
        Self {
            output: ToolOutput::Text(text.into()),
            is_error: false,
            metadata: None,
        }
    }

    pub fn error(text: impl Into<String>) -> Self {
        Self {
            output: ToolOutput::Text(text.into()),
            is_error: true,
            metadata: None,
        }
    }

    /// Convert to string for the API response.
    pub fn to_content_string(&self) -> String {
        match &self.output {
            ToolOutput::Text(t) => t.clone(),
            ToolOutput::Json(v) => serde_json::to_string_pretty(v).unwrap_or_default(),
            ToolOutput::Persisted { preview, path } => {
                format!("{}...\n\n<persisted-output path=\"{}\"/>", preview, path)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_success() {
        let r = ToolResult::success("hello");
        assert!(!r.is_error);
        assert!(r.metadata.is_none());
        assert_eq!(r.to_content_string(), "hello");
    }

    #[test]
    fn test_error() {
        let r = ToolResult::error("oops");
        assert!(r.is_error);
        assert_eq!(r.to_content_string(), "oops");
    }

    #[test]
    fn test_json_output() {
        let r = ToolResult {
            output: ToolOutput::Json(serde_json::json!({"key": "val"})),
            is_error: false,
            metadata: None,
        };
        let s = r.to_content_string();
        assert!(s.contains("\"key\""));
        assert!(s.contains("\"val\""));
    }

    #[test]
    fn test_persisted_output() {
        let r = ToolResult {
            output: ToolOutput::Persisted {
                preview: "first 2KB".into(),
                path: "/tmp/out.txt".into(),
            },
            is_error: false,
            metadata: None,
        };
        let s = r.to_content_string();
        assert!(s.contains("first 2KB"));
        assert!(s.contains("/tmp/out.txt"));
    }

    #[test]
    fn test_serde_roundtrip() {
        let r = ToolResult::success("test data");
        let json = serde_json::to_string(&r).unwrap();
        let de: ToolResult = serde_json::from_str(&json).unwrap();
        assert!(!de.is_error);
        assert_eq!(de.to_content_string(), "test data");
    }

    #[test]
    fn test_serde_persisted() {
        let r = ToolResult {
            output: ToolOutput::Persisted {
                preview: "preview".into(),
                path: "/tmp/x".into(),
            },
            is_error: false,
            metadata: Some(serde_json::json!({"size": 1024})),
        };
        let json = serde_json::to_string(&r).unwrap();
        let de: ToolResult = serde_json::from_str(&json).unwrap();
        assert!(de.metadata.is_some());
    }
}
