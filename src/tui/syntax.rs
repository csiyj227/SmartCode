use ratatui::prelude::*;
use ratatui::style::Color;
use syntect::easy::HighlightLines;
use syntect::highlighting::{self, ThemeSet};
use syntect::parsing::SyntaxSet;
use std::sync::OnceLock;

/// 全局语法集和主题集（懒加载）
static SYNTAX_SET: OnceLock<SyntaxSet> = OnceLock::new();
static THEME_SET: OnceLock<ThemeSet> = OnceLock::new();

fn syntax_set() -> &'static SyntaxSet {
    SYNTAX_SET.get_or_init(SyntaxSet::load_defaults_newlines)
}

fn theme_set() -> &'static ThemeSet {
    THEME_SET.get_or_init(ThemeSet::load_defaults)
}

/// 语法高亮引擎
///
/// 使用 syntect 对代码块进行语法高亮，返回 ratatui 可渲染的 Line 列表。
/// 支持 200+ 语言的语法定义和多种配色主题。
pub struct SyntaxHighlighter;

impl SyntaxHighlighter {
    /// 高亮一段代码，返回带颜色的 Line 列表
    ///
    /// - `code`: 源代码文本
    /// - `language`: 语言标识（如 "rust", "python", "js"）
    /// - `is_dark`: 是否使用暗色主题
    pub fn highlight<'a>(code: &str, language: &str, is_dark: bool) -> Vec<Line<'a>> {
        let ss = syntax_set();
        let ts = theme_set();

        let theme_name = if is_dark {
            "base16-ocean.dark"
        } else {
            "base16-ocean.light"
        };
        let theme = &ts.themes[theme_name];

        // 查找语法定义
        let syntax = Self::find_syntax(ss, language);

        let mut highlighter = HighlightLines::new(syntax, theme);
        let mut lines = Vec::new();

        for line_text in code.lines() {
            let ranges = highlighter
                .highlight_line(line_text, ss)
                .unwrap_or_default();

            let spans: Vec<Span> = ranges
                .iter()
                .map(|(style, text)| {
                    Span::styled(
                        format!("  {}", text),
                        Self::syntect_to_ratatui(style),
                    )
                })
                .collect();

            // 如果只有一个 span，前面已加了缩进；多个 span 只在第一个加
            if spans.is_empty() {
                lines.push(Line::from(Span::raw("  ")));
            } else if spans.len() == 1 {
                lines.push(Line::from(spans));
            } else {
                let mut fixed: Vec<Span> = Vec::with_capacity(spans.len());
                for (i, span) in spans.into_iter().enumerate() {
                    if i == 0 {
                        fixed.push(span);
                    } else {
                        // 后续 span 不需要缩进前缀
                        let text = span.content.trim_start_matches("  ").to_string();
                        fixed.push(Span::styled(text, span.style));
                    }
                }
                lines.push(Line::from(fixed));
            }
        }

        lines
    }

    /// 查找语言对应的语法定义
    fn find_syntax<'a>(
        ss: &'a SyntaxSet,
        language: &str,
    ) -> &'a syntect::parsing::SyntaxReference {
        let lang = language.trim().to_lowercase();

        // 常见别名映射
        let mapped = match lang.as_str() {
            "js" | "jsx" => "javascript",
            "ts" | "tsx" => "typescript",
            "py" => "python",
            "rb" => "ruby",
            "rs" => "rust",
            "sh" | "bash" | "zsh" => "bash",
            "yml" => "yaml",
            "md" | "markdown" => "markdown",
            "dockerfile" => "dockerfile",
            "tf" => "terraform",
            "cs" => "c#",
            "cpp" | "cc" | "cxx" => "c++",
            other => other,
        };

        ss.find_syntax_by_token(mapped)
            .or_else(|| ss.find_syntax_by_extension(mapped))
            .unwrap_or_else(|| ss.find_syntax_plain_text())
    }

    /// 将 syntect 颜色转换为 ratatui 样式
    fn syntect_to_ratatui(style: &highlighting::Style) -> Style {
        let fg = Color::Rgb(
            style.foreground.r,
            style.foreground.g,
            style.foreground.b,
        );
        Style::default().fg(fg)
    }

    /// 检查是否支持指定语言的高亮
    pub fn supports_language(language: &str) -> bool {
        let ss = syntax_set();
        let lang = language.trim().to_lowercase();
        ss.find_syntax_by_token(&lang).is_some()
            || ss.find_syntax_by_extension(&lang).is_some()
    }

    /// 获取支持的语言列表
    pub fn supported_languages() -> Vec<String> {
        let ss = syntax_set();
        ss.syntaxes()
            .iter()
            .map(|s| s.name.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_highlight_rust() {
        let code = "fn main() {\n    println!(\"hello\");\n}";
        let lines = SyntaxHighlighter::highlight(code, "rust", true);
        assert_eq!(lines.len(), 3);
        // 每行应该有 spans
        assert!(!lines[0].spans.is_empty());
    }

    #[test]
    fn test_highlight_unknown_language() {
        let code = "some text here";
        let lines = SyntaxHighlighter::highlight(code, "nonexistent_lang_xyz", true);
        assert_eq!(lines.len(), 1);
    }

    #[test]
    fn test_language_aliases() {
        let ss = syntax_set();
        // js → javascript
        let syn = SyntaxHighlighter::find_syntax(ss, "js");
        assert!(syn.name.to_lowercase().contains("javascript") || syn.name.to_lowercase().contains("js"));

        // py → python
        let syn = SyntaxHighlighter::find_syntax(ss, "py");
        assert!(syn.name.to_lowercase().contains("python"));

        // rs → rust
        let syn = SyntaxHighlighter::find_syntax(ss, "rs");
        assert!(syn.name.to_lowercase().contains("rust"));
    }

    #[test]
    fn test_supports_language() {
        assert!(SyntaxHighlighter::supports_language("rust"));
        assert!(SyntaxHighlighter::supports_language("python"));
        assert!(!SyntaxHighlighter::supports_language("nonexistent_xyz_lang"));
    }

    #[test]
    fn test_highlight_light_theme() {
        let code = "let x = 42;";
        let lines = SyntaxHighlighter::highlight(code, "rust", false);
        assert_eq!(lines.len(), 1);
    }

    #[test]
    fn test_empty_code() {
        let lines = SyntaxHighlighter::highlight("", "rust", true);
        // 空字符串 lines() 返回空迭代器
        assert!(lines.is_empty());
    }
}
