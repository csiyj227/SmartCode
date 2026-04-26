//! 可点击文件路径
//!
//! 对标 CC: `components/messages/FilePathLink`

use ratatui::prelude::*;

/// 文件路径引用
#[derive(Debug, Clone)]
pub struct FilePathRef {
    pub path: String,
    pub line: Option<usize>,
    pub column: Option<usize>,
}

impl FilePathRef {
    pub fn new(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            line: None,
            column: None,
        }
    }

    pub fn with_line(mut self, line: usize) -> Self {
        self.line = Some(line);
        self
    }

    pub fn with_column(mut self, col: usize) -> Self {
        self.column = Some(col);
        self
    }

    /// 格式化为 path:line:col 格式
    pub fn format(&self) -> String {
        match (self.line, self.column) {
            (Some(l), Some(c)) => format!("{}:{}:{}", self.path, l, c),
            (Some(l), None) => format!("{}:{}", self.path, l),
            _ => self.path.clone(),
        }
    }

    /// 生成 OSC 8 超链接 (终端支持)
    pub fn as_osc8_link(&self) -> String {
        let uri = format!("file://{}", self.path);
        format!("\x1b]8;;{}\x07{}\x1b]8;;\x07", uri, self.format())
    }

    /// 渲染为带样式的 Span
    pub fn as_span(&self) -> Span<'static> {
        Span::styled(
            self.format(),
            Style::default()
                .fg(Color::Blue)
                .add_modifier(Modifier::UNDERLINED),
        )
    }
}

/// 从文本中提取文件路径引用
pub fn extract_file_refs(text: &str) -> Vec<FilePathRef> {
    let mut refs = Vec::new();

    // 匹配 path:line:col 或 path:line 模式
    for word in text.split_whitespace() {
        let parts: Vec<&str> = word.split(':').collect();
        if parts.len() >= 2 {
            let path = parts[0];
            // 检查是否像文件路径
            if path.contains('/') || path.contains('\\') || path.ends_with(".rs") || path.ends_with(".ts") || path.ends_with(".py") {
                if let Ok(line) = parts[1].parse::<usize>() {
                    let mut file_ref = FilePathRef::new(path).with_line(line);
                    if parts.len() >= 3 {
                        if let Ok(col) = parts[2].parse::<usize>() {
                            file_ref = file_ref.with_column(col);
                        }
                    }
                    refs.push(file_ref);
                }
            }
        }
    }

    refs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format() {
        let r = FilePathRef::new("src/main.rs").with_line(42);
        assert_eq!(r.format(), "src/main.rs:42");

        let r = FilePathRef::new("src/main.rs").with_line(42).with_column(5);
        assert_eq!(r.format(), "src/main.rs:42:5");

        let r = FilePathRef::new("src/main.rs");
        assert_eq!(r.format(), "src/main.rs");
    }

    #[test]
    fn test_extract() {
        let text = "Error at src/main.rs:42:5 and src/lib.rs:10";
        let refs = extract_file_refs(text);
        assert_eq!(refs.len(), 2);
        assert_eq!(refs[0].path, "src/main.rs");
        assert_eq!(refs[0].line, Some(42));
        assert_eq!(refs[0].column, Some(5));
        assert_eq!(refs[1].path, "src/lib.rs");
        assert_eq!(refs[1].line, Some(10));
    }

    #[test]
    fn test_no_refs() {
        let refs = extract_file_refs("just some text");
        assert!(refs.is_empty());
    }
}
