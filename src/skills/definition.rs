use serde::{Deserialize, Serialize};

/// A skill definition parsed from a Markdown file with YAML frontmatter.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillDefinition {
    pub name: String,
    pub description: String,
    /// Whether the skill runs inline or forks a sub-agent.
    pub mode: SkillMode,
    /// The prompt template (Markdown body after frontmatter).
    pub prompt_template: String,
    /// Optional tool allowlist for this skill.
    pub allowed_tools: Option<Vec<String>>,
    /// Source file path.
    pub source_path: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SkillMode {
    /// Inject prompt into current conversation.
    Inline,
    /// Fork a sub-agent with isolated context.
    Fork,
}
