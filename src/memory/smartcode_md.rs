//! SMARTCODE.md file parser and writer.
//!
//! Parses a SMARTCODE.md file into structured sections (with optional YAML
//! frontmatter) and provides mutation helpers for programmatic editing.

use std::collections::HashMap;

/// The type of a SMARTCODE.md section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SectionType {
    /// Behavioural rules / constraints.
    Rules,
    /// User preferences (style, formatting, etc.).
    Preferences,
    /// Contextual background information.
    Context,
    /// Any other heading that does not map to the above.
    Other,
}

impl SectionType {
    pub fn from_str(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "rules" => Self::Rules,
            "preferences" => Self::Preferences,
            "context" => Self::Context,
            _ => Self::Other,
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            Self::Rules => "Rules",
            Self::Preferences => "Preferences",
            Self::Context => "Context",
            Self::Other => "Other",
        }
    }
}

/// A single section inside a SMARTCODE.md document.
#[derive(Debug, Clone)]
pub struct Section {
    /// The heading text (without the `#` prefix).
    pub title: String,
    /// Inferred section type.
    pub section_type: SectionType,
    /// The body text underneath the heading.
    pub body: String,
}

/// Parsed representation of a SMARTCODE.md file.
#[derive(Debug, Clone)]
pub struct SmartCodeMdDocument {
    /// Optional YAML frontmatter key-value pairs.
    pub frontmatter: HashMap<String, String>,
    /// Ordered list of sections.
    pub sections: Vec<Section>,
}

// ── Parser ───────────────────────────────────────────────────

/// Parser that reads a SMARTCODE.md string into a `SmartCodeMdDocument`.
pub struct SmartCodeMdParser;

impl SmartCodeMdParser {
    /// Parse a raw SMARTCODE.md string.
    pub fn parse(input: &str) -> SmartCodeMdDocument {
        let (frontmatter, body) = Self::split_frontmatter(input);
        let fm = Self::parse_frontmatter(&frontmatter);
        let sections = Self::parse_sections(&body);
        SmartCodeMdDocument {
            frontmatter: fm,
            sections,
        }
    }

    /// Separate YAML frontmatter (between `---` delimiters) from the rest.
    fn split_frontmatter(input: &str) -> (String, String) {
        let trimmed = input.trim_start();
        if !trimmed.starts_with("---") {
            return (String::new(), input.to_string());
        }
        let after_first = &trimmed[3..];
        if let Some(end) = after_first.find("---") {
            let fm = after_first[..end].trim().to_string();
            let body = after_first[end + 3..].to_string();
            (fm, body)
        } else {
            (String::new(), input.to_string())
        }
    }

    /// Parse simple `key: value` YAML frontmatter into a HashMap.
    fn parse_frontmatter(raw: &str) -> HashMap<String, String> {
        let mut map = HashMap::new();
        for line in raw.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            if let Some(colon) = line.find(':') {
                let key = line[..colon].trim().to_string();
                let value = line[colon + 1..].trim().to_string();
                if !key.is_empty() {
                    map.insert(key, value);
                }
            }
        }
        map
    }

    /// Split body text on Markdown headings (`# ...` or `## ...`).
    fn parse_sections(body: &str) -> Vec<Section> {
        let mut sections: Vec<Section> = Vec::new();
        let mut current_title: Option<String> = None;
        let mut current_body = String::new();

        for line in body.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('#') {
                // Flush previous section
                if let Some(title) = current_title.take() {
                    let section_type = Self::infer_type(&title);
                    sections.push(Section {
                        title,
                        section_type,
                        body: current_body.trim().to_string(),
                    });
                    current_body.clear();
                }
                let heading = trimmed.trim_start_matches('#').trim().to_string();
                current_title = Some(heading);
            } else {
                current_body.push_str(line);
                current_body.push('\n');
            }
        }

        // Flush last section
        if let Some(title) = current_title {
            let section_type = Self::infer_type(&title);
            sections.push(Section {
                title,
                section_type,
                body: current_body.trim().to_string(),
            });
        }

        sections
    }

    fn infer_type(title: &str) -> SectionType {
        let lower = title.to_lowercase();
        if lower.contains("rule") {
            SectionType::Rules
        } else if lower.contains("prefer") {
            SectionType::Preferences
        } else if lower.contains("context") {
            SectionType::Context
        } else {
            SectionType::Other
        }
    }
}

// ── Writer ───────────────────────────────────────────────────

/// Mutation helper that operates on a `SmartCodeMdDocument` and can serialize
/// it back to a Markdown string.
pub struct SmartCodeMdWriter;

impl SmartCodeMdWriter {
    /// Append a new section at the end.
    pub fn add_section(doc: &mut SmartCodeMdDocument, title: &str, body: &str, section_type: SectionType) {
        doc.sections.push(Section {
            title: title.to_string(),
            section_type,
            body: body.to_string(),
        });
    }

    /// Update the body of the first section whose title matches (case-insensitive).
    /// Returns `true` if a section was found and updated.
    pub fn update_section(doc: &mut SmartCodeMdDocument, title: &str, new_body: &str) -> bool {
        let lower = title.to_lowercase();
        for section in &mut doc.sections {
            if section.title.to_lowercase() == lower {
                section.body = new_body.to_string();
                return true;
            }
        }
        false
    }

    /// Remove the first section whose title matches (case-insensitive).
    /// Returns `true` if a section was removed.
    pub fn remove_section(doc: &mut SmartCodeMdDocument, title: &str) -> bool {
        let lower = title.to_lowercase();
        if let Some(pos) = doc.sections.iter().position(|s| s.title.to_lowercase() == lower) {
            doc.sections.remove(pos);
            true
        } else {
            false
        }
    }

    /// Set a frontmatter key.
    pub fn set_frontmatter(doc: &mut SmartCodeMdDocument, key: &str, value: &str) {
        doc.frontmatter.insert(key.to_string(), value.to_string());
    }

    /// Serialize the document back to a Markdown string.
    pub fn to_string(doc: &SmartCodeMdDocument) -> String {
        let mut out = String::new();

        // Frontmatter
        if !doc.frontmatter.is_empty() {
            out.push_str("---\n");
            let mut keys: Vec<&String> = doc.frontmatter.keys().collect();
            keys.sort();
            for key in keys {
                out.push_str(&format!("{}: {}\n", key, doc.frontmatter[key]));
            }
            out.push_str("---\n\n");
        }

        // Sections
        for section in &doc.sections {
            out.push_str(&format!("# {}\n\n", section.title));
            if !section.body.is_empty() {
                out.push_str(&section.body);
                out.push_str("\n\n");
            }
        }

        out.trim_end().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"---
version: 1
author: test
---

# Rules

Do not use emojis.
Always use English.

# Preferences

Dark theme preferred.

# Context

This is a Rust project.
"#;

    #[test]
    fn test_parse_frontmatter() {
        let doc = SmartCodeMdParser::parse(SAMPLE);
        assert_eq!(doc.frontmatter.get("version"), Some(&"1".to_string()));
        assert_eq!(doc.frontmatter.get("author"), Some(&"test".to_string()));
    }

    #[test]
    fn test_parse_sections_count() {
        let doc = SmartCodeMdParser::parse(SAMPLE);
        assert_eq!(doc.sections.len(), 3);
    }

    #[test]
    fn test_parse_section_types() {
        let doc = SmartCodeMdParser::parse(SAMPLE);
        assert_eq!(doc.sections[0].section_type, SectionType::Rules);
        assert_eq!(doc.sections[1].section_type, SectionType::Preferences);
        assert_eq!(doc.sections[2].section_type, SectionType::Context);
    }

    #[test]
    fn test_parse_section_body() {
        let doc = SmartCodeMdParser::parse(SAMPLE);
        assert!(doc.sections[0].body.contains("Do not use emojis"));
        assert!(doc.sections[1].body.contains("Dark theme"));
    }

    #[test]
    fn test_parse_no_frontmatter() {
        let input = "# Rules\n\nSome rules here.\n";
        let doc = SmartCodeMdParser::parse(input);
        assert!(doc.frontmatter.is_empty());
        assert_eq!(doc.sections.len(), 1);
        assert_eq!(doc.sections[0].title, "Rules");
    }

    #[test]
    fn test_add_section() {
        let mut doc = SmartCodeMdParser::parse(SAMPLE);
        assert_eq!(doc.sections.len(), 3);
        SmartCodeMdWriter::add_section(&mut doc, "Notes", "Some notes.", SectionType::Other);
        assert_eq!(doc.sections.len(), 4);
        assert_eq!(doc.sections[3].title, "Notes");
    }

    #[test]
    fn test_update_section() {
        let mut doc = SmartCodeMdParser::parse(SAMPLE);
        let found = SmartCodeMdWriter::update_section(&mut doc, "Rules", "New rules body.");
        assert!(found);
        assert_eq!(doc.sections[0].body, "New rules body.");
    }

    #[test]
    fn test_update_section_not_found() {
        let mut doc = SmartCodeMdParser::parse(SAMPLE);
        let found = SmartCodeMdWriter::update_section(&mut doc, "Nonexistent", "body");
        assert!(!found);
    }

    #[test]
    fn test_remove_section() {
        let mut doc = SmartCodeMdParser::parse(SAMPLE);
        assert_eq!(doc.sections.len(), 3);
        let removed = SmartCodeMdWriter::remove_section(&mut doc, "Preferences");
        assert!(removed);
        assert_eq!(doc.sections.len(), 2);
    }

    #[test]
    fn test_remove_section_not_found() {
        let mut doc = SmartCodeMdParser::parse(SAMPLE);
        let removed = SmartCodeMdWriter::remove_section(&mut doc, "Missing");
        assert!(!removed);
        assert_eq!(doc.sections.len(), 3);
    }

    #[test]
    fn test_to_string_roundtrip() {
        let doc = SmartCodeMdParser::parse(SAMPLE);
        let output = SmartCodeMdWriter::to_string(&doc);
        // Re-parse the output and check structural equivalence
        let doc2 = SmartCodeMdParser::parse(&output);
        assert_eq!(doc2.sections.len(), doc.sections.len());
        assert_eq!(doc2.frontmatter.len(), doc.frontmatter.len());
        for (i, s) in doc.sections.iter().enumerate() {
            assert_eq!(doc2.sections[i].title, s.title);
        }
    }

    #[test]
    fn test_set_frontmatter() {
        let mut doc = SmartCodeMdParser::parse(SAMPLE);
        SmartCodeMdWriter::set_frontmatter(&mut doc, "new_key", "new_value");
        assert_eq!(doc.frontmatter.get("new_key"), Some(&"new_value".to_string()));
    }

    #[test]
    fn test_section_type_roundtrip() {
        for st in &[SectionType::Rules, SectionType::Preferences, SectionType::Context, SectionType::Other] {
            let s = st.as_str();
            assert_eq!(SectionType::from_str(s), *st);
        }
    }
}
