//! 团队记忆注入提示词
//!
//! 对标 CC: `memdir/teamMemPrompts.ts`

use super::TeamMemoryEntry;

/// 格式化团队记忆为系统提示词
pub fn format_team_memories(entries: &[&TeamMemoryEntry]) -> String {
    if entries.is_empty() {
        return String::new();
    }

    let mut sections = Vec::new();
    sections.push("# Team Memory\n".to_string());
    sections.push("The following shared memories are from your team:\n".to_string());

    for entry in entries {
        let tags = if entry.tags.is_empty() {
            String::new()
        } else {
            format!(" [{}]", entry.tags.join(", "))
        };
        sections.push(format!(
            "## {} (by {}){}\n\n{}\n",
            entry.id, entry.author, tags, entry.content
        ));
    }

    sections.join("\n")
}

/// 格式化简洁版（只含关键信息）
pub fn format_team_memories_brief(entries: &[&TeamMemoryEntry]) -> String {
    if entries.is_empty() {
        return String::new();
    }

    let mut lines = Vec::new();
    lines.push("Team memories:".to_string());
    for entry in entries {
        let preview = if entry.content.len() > 80 {
            format!("{}...", &entry.content[..80])
        } else {
            entry.content.clone()
        };
        lines.push(format!("- [{}] {}", entry.id, preview));
    }

    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, content: &str, author: &str) -> TeamMemoryEntry {
        TeamMemoryEntry {
            id: id.to_string(),
            content: content.to_string(),
            author: author.to_string(),
            created_at: String::new(),
            updated_at: String::new(),
            version: 1,
            tags: vec!["coding".to_string()],
        }
    }

    #[test]
    fn test_format_empty() {
        assert_eq!(format_team_memories(&[]), "");
    }

    #[test]
    fn test_format_entries() {
        let e1 = entry("m1", "Use snake_case", "alice");
        let e2 = entry("m2", "Run tests before push", "bob");
        let result = format_team_memories(&[&e1, &e2]);
        assert!(result.contains("Team Memory"));
        assert!(result.contains("snake_case"));
        assert!(result.contains("alice"));
        assert!(result.contains("[coding]"));
    }

    #[test]
    fn test_format_brief() {
        let e1 = entry("m1", "Use snake_case", "alice");
        let result = format_team_memories_brief(&[&e1]);
        assert!(result.contains("[m1]"));
        assert!(result.contains("snake_case"));
    }
}
