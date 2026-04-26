//! File content preview widget.
//!
//! Displays file contents with line numbers, extension-based syntax
//! highlighting hints, scroll support, and a metadata header.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Syntax category inferred from file extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyntaxHint {
    Rust,
    Python,
    JavaScript,
    TypeScript,
    Toml,
    Json,
    Yaml,
    Markdown,
    Shell,
    Html,
    Css,
    Go,
    C,
    Cpp,
    Java,
    Ruby,
    Plain,
}

impl SyntaxHint {
    /// Detect syntax hint from a file extension string.
    pub fn from_extension(ext: &str) -> Self {
        match ext.to_ascii_lowercase().as_str() {
            "rs" => Self::Rust,
            "py" | "pyi" => Self::Python,
            "js" | "mjs" | "cjs" => Self::JavaScript,
            "ts" | "tsx" | "mts" => Self::TypeScript,
            "toml" => Self::Toml,
            "json" | "jsonc" => Self::Json,
            "yml" | "yaml" => Self::Yaml,
            "md" | "markdown" => Self::Markdown,
            "sh" | "bash" | "zsh" | "fish" => Self::Shell,
            "html" | "htm" => Self::Html,
            "css" | "scss" | "less" => Self::Css,
            "go" => Self::Go,
            "c" | "h" => Self::C,
            "cpp" | "cc" | "cxx" | "hpp" => Self::Cpp,
            "java" => Self::Java,
            "rb" => Self::Ruby,
            _ => Self::Plain,
        }
    }

    /// Human-readable language label.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Rust => "Rust",
            Self::Python => "Python",
            Self::JavaScript => "JavaScript",
            Self::TypeScript => "TypeScript",
            Self::Toml => "TOML",
            Self::Json => "JSON",
            Self::Yaml => "YAML",
            Self::Markdown => "Markdown",
            Self::Shell => "Shell",
            Self::Html => "HTML",
            Self::Css => "CSS",
            Self::Go => "Go",
            Self::C => "C",
            Self::Cpp => "C++",
            Self::Java => "Java",
            Self::Ruby => "Ruby",
            Self::Plain => "Plain",
        }
    }
}

/// Metadata about a previewed file.
#[derive(Debug, Clone)]
pub struct FileMetadata {
    /// File name (just the basename).
    pub name: String,
    /// Full path.
    pub path: PathBuf,
    /// File size in bytes.
    pub size: u64,
    /// Last modified time (if available).
    pub modified: Option<SystemTime>,
    /// Detected syntax hint.
    pub syntax: SyntaxHint,
    /// Total line count.
    pub total_lines: usize,
}

impl FileMetadata {
    /// Format the size into a human-readable string.
    pub fn formatted_size(&self) -> String {
        let s = self.size;
        if s < 1024 {
            format!("{} B", s)
        } else if s < 1024 * 1024 {
            format!("{:.1} KB", s as f64 / 1024.0)
        } else if s < 1024 * 1024 * 1024 {
            format!("{:.1} MB", s as f64 / (1024.0 * 1024.0))
        } else {
            format!("{:.1} GB", s as f64 / (1024.0 * 1024.0 * 1024.0))
        }
    }

    /// Format a one-line header string for display.
    pub fn header_line(&self) -> String {
        format!(
            "{} | {} | {} | {} lines",
            self.name,
            self.syntax.label(),
            self.formatted_size(),
            self.total_lines,
        )
    }
}

/// File preview widget state.
///
/// Loads a file's contents and metadata, then provides methods for
/// retrieving only the visible portion of lines (for large files).
pub struct FilePreview {
    /// All lines of the file (loaded on open).
    lines: Vec<String>,
    /// Scroll position (first visible line, 0-indexed).
    scroll: usize,
    /// Number of visible rows.
    visible_rows: usize,
    /// File metadata.
    metadata: Option<FileMetadata>,
}

impl FilePreview {
    /// Create an empty file preview.
    pub fn new() -> Self {
        Self {
            lines: Vec::new(),
            scroll: 0,
            visible_rows: 20,
            metadata: None,
        }
    }

    /// Open and load a file from disk. Returns an error if the file
    /// cannot be read.
    pub fn open(&mut self, path: &Path) -> std::io::Result<()> {
        let content = std::fs::read_to_string(path)?;
        let fs_meta = std::fs::metadata(path)?;

        self.lines = content.lines().map(String::from).collect();
        if self.lines.is_empty() {
            self.lines.push(String::new());
        }
        self.scroll = 0;

        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("");
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown")
            .to_string();

        self.metadata = Some(FileMetadata {
            name,
            path: path.to_path_buf(),
            size: fs_meta.len(),
            modified: fs_meta.modified().ok(),
            syntax: SyntaxHint::from_extension(ext),
            total_lines: self.lines.len(),
        });

        Ok(())
    }

    /// Load content from a string (useful for testing or non-file sources).
    pub fn load_string(&mut self, name: &str, content: &str, ext: &str) {
        self.lines = content.lines().map(String::from).collect();
        if self.lines.is_empty() {
            self.lines.push(String::new());
        }
        self.scroll = 0;
        self.metadata = Some(FileMetadata {
            name: name.to_string(),
            path: PathBuf::from(name),
            size: content.len() as u64,
            modified: None,
            syntax: SyntaxHint::from_extension(ext),
            total_lines: self.lines.len(),
        });
    }

    /// Set the number of visible rows.
    pub fn set_visible_rows(&mut self, rows: usize) {
        self.visible_rows = rows.max(1);
    }

    /// Return the visible lines (only the portion that should be rendered).
    pub fn visible_lines(&self) -> &[String] {
        let start = self.scroll.min(self.lines.len());
        let end = (self.scroll + self.visible_rows).min(self.lines.len());
        &self.lines[start..end]
    }

    /// The 1-based line number of the first visible line.
    pub fn first_visible_line_number(&self) -> usize {
        self.scroll + 1
    }

    /// Scroll down by `n` lines.
    pub fn scroll_down(&mut self, n: usize) {
        let max_scroll = self.lines.len().saturating_sub(self.visible_rows);
        self.scroll = (self.scroll + n).min(max_scroll);
    }

    /// Scroll up by `n` lines.
    pub fn scroll_up(&mut self, n: usize) {
        self.scroll = self.scroll.saturating_sub(n);
    }

    /// Jump to a specific line (0-indexed).
    pub fn scroll_to_line(&mut self, line: usize) {
        let max_scroll = self.lines.len().saturating_sub(self.visible_rows);
        self.scroll = line.min(max_scroll);
    }

    /// Current scroll position.
    pub fn scroll(&self) -> usize {
        self.scroll
    }

    /// Get metadata (if a file is loaded).
    pub fn metadata(&self) -> Option<&FileMetadata> {
        self.metadata.as_ref()
    }

    /// Total line count of the loaded content.
    pub fn total_lines(&self) -> usize {
        self.lines.len()
    }

    /// Whether content is loaded.
    pub fn is_loaded(&self) -> bool {
        self.metadata.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_syntax_hint_from_extension() {
        assert_eq!(SyntaxHint::from_extension("rs"), SyntaxHint::Rust);
        assert_eq!(SyntaxHint::from_extension("py"), SyntaxHint::Python);
        assert_eq!(SyntaxHint::from_extension("JS"), SyntaxHint::JavaScript);
        assert_eq!(SyntaxHint::from_extension("unknown"), SyntaxHint::Plain);
        assert_eq!(SyntaxHint::from_extension("go"), SyntaxHint::Go);
    }

    #[test]
    fn test_syntax_hint_label() {
        assert_eq!(SyntaxHint::Rust.label(), "Rust");
        assert_eq!(SyntaxHint::Plain.label(), "Plain");
        assert_eq!(SyntaxHint::TypeScript.label(), "TypeScript");
    }

    #[test]
    fn test_file_metadata_formatted_size() {
        let meta = FileMetadata {
            name: "test.rs".into(),
            path: PathBuf::from("test.rs"),
            size: 512,
            modified: None,
            syntax: SyntaxHint::Rust,
            total_lines: 10,
        };
        assert_eq!(meta.formatted_size(), "512 B");

        let meta_kb = FileMetadata { size: 2048, ..meta.clone() };
        assert_eq!(meta_kb.formatted_size(), "2.0 KB");

        let meta_mb = FileMetadata { size: 5 * 1024 * 1024, ..meta.clone() };
        assert_eq!(meta_mb.formatted_size(), "5.0 MB");
    }

    #[test]
    fn test_file_metadata_header_line() {
        let meta = FileMetadata {
            name: "main.rs".into(),
            path: PathBuf::from("src/main.rs"),
            size: 1500,
            modified: None,
            syntax: SyntaxHint::Rust,
            total_lines: 42,
        };
        let header = meta.header_line();
        assert!(header.contains("main.rs"));
        assert!(header.contains("Rust"));
        assert!(header.contains("42 lines"));
    }

    #[test]
    fn test_load_string_and_visible_lines() {
        let mut preview = FilePreview::new();
        let content = "line1\nline2\nline3\nline4\nline5";
        preview.load_string("test.txt", content, "txt");
        preview.set_visible_rows(3);

        assert!(preview.is_loaded());
        assert_eq!(preview.total_lines(), 5);
        assert_eq!(preview.visible_lines().len(), 3);
        assert_eq!(preview.visible_lines()[0], "line1");
        assert_eq!(preview.first_visible_line_number(), 1);
    }

    #[test]
    fn test_scroll_down_and_up() {
        let mut preview = FilePreview::new();
        let content = (1..=20).map(|i| format!("line{}", i)).collect::<Vec<_>>().join("\n");
        preview.load_string("big.txt", &content, "txt");
        preview.set_visible_rows(5);

        preview.scroll_down(3);
        assert_eq!(preview.scroll(), 3);
        assert_eq!(preview.first_visible_line_number(), 4);
        assert_eq!(preview.visible_lines()[0], "line4");

        preview.scroll_up(2);
        assert_eq!(preview.scroll(), 1);
        assert_eq!(preview.visible_lines()[0], "line2");
    }

    #[test]
    fn test_scroll_bounds() {
        let mut preview = FilePreview::new();
        preview.load_string("small.txt", "a\nb\nc", "txt");
        preview.set_visible_rows(5);

        // Scroll down beyond content should clamp.
        preview.scroll_down(100);
        assert_eq!(preview.scroll(), 0); // 3 lines, 5 visible -> max_scroll = 0

        preview.scroll_up(100);
        assert_eq!(preview.scroll(), 0);
    }

    #[test]
    fn test_scroll_to_line() {
        let mut preview = FilePreview::new();
        let content = (0..50).map(|i| format!("L{}", i)).collect::<Vec<_>>().join("\n");
        preview.load_string("test.txt", &content, "txt");
        preview.set_visible_rows(10);

        preview.scroll_to_line(25);
        assert_eq!(preview.scroll(), 25);
        assert_eq!(preview.visible_lines()[0], "L25");

        // Beyond max.
        preview.scroll_to_line(999);
        assert_eq!(preview.scroll(), 40); // 50 - 10
    }

    #[test]
    fn test_empty_preview() {
        let preview = FilePreview::new();
        assert!(!preview.is_loaded());
        assert_eq!(preview.total_lines(), 0);
        assert!(preview.metadata().is_none());
    }

    #[test]
    fn test_load_empty_content() {
        let mut preview = FilePreview::new();
        preview.load_string("empty.txt", "", "txt");
        assert!(preview.is_loaded());
        assert_eq!(preview.total_lines(), 1); // One empty line.
    }
}
