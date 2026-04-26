//! Markdown generation and extraction utilities.

/// Wrap code in a fenced code block.
pub fn render_code_block(code: &str, language: &str) -> String {
    format!("```{}\n{}\n```", language, code)
}

/// Render a markdown table from headers and rows.
pub fn render_table(headers: &[&str], rows: &[Vec<String>]) -> String {
    if headers.is_empty() {
        return String::new();
    }

    // Calculate column widths
    let mut widths: Vec<usize> = headers.iter().map(|h| h.len()).collect();
    for row in rows {
        for (i, cell) in row.iter().enumerate() {
            if i < widths.len() {
                widths[i] = widths[i].max(cell.len());
            }
        }
    }

    let mut output = String::new();

    // Header row
    let header: Vec<String> = headers
        .iter()
        .enumerate()
        .map(|(i, h)| format!("{:<width$}", h, width = widths[i]))
        .collect();
    output.push_str(&format!("| {} |\n", header.join(" | ")));

    // Separator row
    let sep: Vec<String> = widths.iter().map(|w| "-".repeat(*w)).collect();
    output.push_str(&format!("| {} |\n", sep.join(" | ")));

    // Data rows
    for row in rows {
        let cells: Vec<String> = (0..headers.len())
            .map(|i| {
                let cell = row.get(i).map(|s| s.as_str()).unwrap_or("");
                format!("{:<width$}", cell, width = widths[i])
            })
            .collect();
        output.push_str(&format!("| {} |\n", cells.join(" | ")));
    }

    output
}

/// Render a list (ordered or unordered).
pub fn render_list(items: &[&str], ordered: bool) -> String {
    items
        .iter()
        .enumerate()
        .map(|(i, item)| {
            if ordered {
                format!("{}. {}", i + 1, item)
            } else {
                format!("- {}", item)
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Extract code blocks from markdown text. Returns (language, code) pairs.
pub fn extract_code_blocks(markdown: &str) -> Vec<(Option<String>, String)> {
    let mut blocks = Vec::new();
    let mut lines = markdown.lines().peekable();

    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            let lang = trimmed[3..].trim().to_string();
            let language = if lang.is_empty() { None } else { Some(lang) };

            let mut code_lines = Vec::new();
            for inner_line in lines.by_ref() {
                if inner_line.trim().starts_with("```") {
                    break;
                }
                code_lines.push(inner_line);
            }
            blocks.push((language, code_lines.join("\n")));
        }
    }

    blocks
}

/// Strip markdown formatting markers (bold, italic, links, code, headings).
pub fn strip_markdown(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let lines: Vec<&str> = text.lines().collect();
    let mut in_code_block = false;

    for line in &lines {
        let trimmed = line.trim();

        // Skip code block fences
        if trimmed.starts_with("```") {
            in_code_block = !in_code_block;
            continue;
        }

        if in_code_block {
            result.push_str(line);
            result.push('\n');
            continue;
        }

        let mut processed = line.to_string();

        // Strip heading markers
        if processed.starts_with('#') {
            processed = processed.trim_start_matches('#').trim_start().to_string();
        }

        // Strip bold **text** and __text__
        processed = strip_delimiters(&processed, "**");
        processed = strip_delimiters(&processed, "__");

        // Strip italic *text* and _text_
        processed = strip_delimiters(&processed, "*");
        processed = strip_delimiters(&processed, "_");

        // Strip inline code `text`
        processed = strip_delimiters(&processed, "`");

        // Strip links [text](url) -> text
        while let Some(start) = processed.find('[') {
            if let Some(mid) = processed[start..].find("](") {
                if let Some(end) = processed[start + mid..].find(')') {
                    let link_text = &processed[start + 1..start + mid].to_string();
                    let full_end = start + mid + end + 1;
                    processed = format!("{}{}{}", &processed[..start], link_text, &processed[full_end..]);
                    continue;
                }
            }
            break;
        }

        if !result.is_empty() {
            result.push('\n');
        }
        result.push_str(&processed);
    }

    result
}

fn strip_delimiters(s: &str, delimiter: &str) -> String {
    let mut result = s.to_string();
    while let Some(start) = result.find(delimiter) {
        let rest = &result[start + delimiter.len()..];
        if let Some(end) = rest.find(delimiter) {
            let inner = rest[..end].to_string();
            let after = &rest[end + delimiter.len()..];
            result = format!("{}{}{}", &result[..start], inner, after);
        } else {
            break;
        }
    }
    result
}

/// Create a heading.
pub fn heading(level: u8, text: &str) -> String {
    let hashes = "#".repeat(level.min(6) as usize);
    format!("{} {}", hashes, text)
}

/// Bold text.
pub fn bold(text: &str) -> String {
    format!("**{}**", text)
}

/// Italic text.
pub fn italic(text: &str) -> String {
    format!("*{}*", text)
}

/// Markdown link.
pub fn link(text: &str, url: &str) -> String {
    format!("[{}]({})", text, url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_render_code_block() {
        let result = render_code_block("fn main() {}", "rust");
        assert_eq!(result, "```rust\nfn main() {}\n```");
    }

    #[test]
    fn test_render_table() {
        let headers = vec!["Name", "Age"];
        let rows = vec![
            vec!["Alice".to_string(), "30".to_string()],
            vec!["Bob".to_string(), "25".to_string()],
        ];
        let result = render_table(&headers, &rows);
        assert!(result.contains("Alice"));
        assert!(result.contains("---"));
        assert!(result.contains("|"));
    }

    #[test]
    fn test_render_list_unordered() {
        let items = vec!["one", "two", "three"];
        let result = render_list(&items, false);
        assert_eq!(result, "- one\n- two\n- three");
    }

    #[test]
    fn test_render_list_ordered() {
        let items = vec!["one", "two"];
        let result = render_list(&items, true);
        assert_eq!(result, "1. one\n2. two");
    }

    #[test]
    fn test_extract_code_blocks() {
        let md = "text\n```rust\nfn main() {}\n```\nmore\n```\nplain code\n```";
        let blocks = extract_code_blocks(md);
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].0, Some("rust".to_string()));
        assert_eq!(blocks[0].1, "fn main() {}");
        assert_eq!(blocks[1].0, None);
    }

    #[test]
    fn test_strip_markdown() {
        let md = "# Heading\n**bold** and *italic*";
        let stripped = strip_markdown(md);
        assert!(stripped.contains("Heading"));
        assert!(stripped.contains("bold"));
        assert!(!stripped.contains("**"));
        assert!(!stripped.contains('#'));
    }

    #[test]
    fn test_heading() {
        assert_eq!(heading(2, "Title"), "## Title");
    }

    #[test]
    fn test_bold_italic_link() {
        assert_eq!(bold("text"), "**text**");
        assert_eq!(italic("text"), "*text*");
        assert_eq!(link("click", "http://a.com"), "[click](http://a.com)");
    }

    #[test]
    fn test_strip_markdown_links() {
        let md = "see [this](http://example.com) page";
        let stripped = strip_markdown(md);
        assert!(stripped.contains("this"));
        assert!(!stripped.contains("http://example.com"));
    }
}
