use std::collections::HashMap;
use std::path::{Path, PathBuf};
use super::builtin::BuiltinSkills;
use super::definition::{SkillDefinition, SkillMode};

/// Source layer for a skill, determining its priority
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SkillSource {
    /// Built-in skills (lowest priority)
    Builtin,
    /// User-level skills from ~/.config/smart-code/skills/
    User,
    /// Project-level skills from <project>/.smart-code/skills/
    Project,
    /// Workspace-level skills from <project>/.smart-code/workspace-skills/
    Workspace,
}

impl SkillSource {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Builtin => "builtin",
            Self::User => "user",
            Self::Project => "project",
            Self::Workspace => "workspace",
        }
    }
}

/// Metadata about a loaded skill including its origin
#[derive(Debug, Clone)]
pub struct SkillEntry {
    pub definition: SkillDefinition,
    pub source: SkillSource,
    pub file_modified: Option<u64>,
}

/// Frontmatter validation result
#[derive(Debug, Clone)]
pub struct FrontmatterValidation {
    pub valid: bool,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

impl FrontmatterValidation {
    fn ok() -> Self {
        Self { valid: true, errors: Vec::new(), warnings: Vec::new() }
    }

    fn with_error(mut self, err: &str) -> Self {
        self.valid = false;
        self.errors.push(err.to_string());
        self
    }

    fn with_warning(mut self, warn: &str) -> Self {
        self.warnings.push(warn.to_string());
        self
    }
}

/// Dependency declaration for a skill
#[derive(Debug, Clone)]
pub struct SkillDependency {
    pub skill_name: String,
    pub optional: bool,
}

/// Skill discovery and loading engine
///
/// Discovers Markdown skill definition files from multiple directories,
/// parses YAML frontmatter and template body, handles deduplication by
/// priority, validates frontmatter, resolves dependencies, and supports
/// hot-reload detection.
pub struct SkillLoader;

impl SkillLoader {
    /// Discover all available skills from all sources
    ///
    /// Sources (priority from low to high, same-name overrides):
    /// 0. Built-in skills (commit, review-pr, simplify, loop, etc.)
    /// 1. `~/.config/smart-code/skills/` -- user-level
    /// 2. `<project>/.smart-code/skills/` -- project-level
    /// 3. `<project>/.smart-code/workspace-skills/` -- workspace-level
    pub async fn discover(project_root: &Path) -> anyhow::Result<Vec<SkillDefinition>> {
        let mut skills = BuiltinSkills::all();

        // User-level skills directory
        if let Some(config_dir) = dirs::config_dir() {
            let user_skills_dir = config_dir.join("smart-code").join("skills");
            if user_skills_dir.exists() {
                Self::load_from_dir(&user_skills_dir, &mut skills).await?;
            }
        }

        // Project-level skills directory
        let project_skills_dir = project_root.join(".smart-code").join("skills");
        if project_skills_dir.exists() {
            Self::load_from_dir(&project_skills_dir, &mut skills).await?;
        }

        // Workspace-level skills directory
        let workspace_skills_dir = project_root.join(".smart-code").join("workspace-skills");
        if workspace_skills_dir.exists() {
            Self::load_from_dir(&workspace_skills_dir, &mut skills).await?;
        }

        // Dedup: same-name skill loaded later overrides earlier
        Self::dedup_by_name(&mut skills);

        tracing::debug!("Discovered {} skills", skills.len());
        Ok(skills)
    }

    /// Discover skills with full metadata (source tracking, modification times)
    pub async fn discover_with_metadata(project_root: &Path) -> anyhow::Result<Vec<SkillEntry>> {
        let mut entries: Vec<SkillEntry> = Vec::new();

        // Built-in skills
        for skill in BuiltinSkills::all() {
            entries.push(SkillEntry {
                definition: skill,
                source: SkillSource::Builtin,
                file_modified: None,
            });
        }

        // User-level skills
        if let Some(config_dir) = dirs::config_dir() {
            let user_skills_dir = config_dir.join("smart-code").join("skills");
            if user_skills_dir.exists() {
                Self::load_entries_from_dir(&user_skills_dir, SkillSource::User, &mut entries).await?;
            }
        }

        // Project-level skills
        let project_skills_dir = project_root.join(".smart-code").join("skills");
        if project_skills_dir.exists() {
            Self::load_entries_from_dir(&project_skills_dir, SkillSource::Project, &mut entries).await?;
        }

        // Workspace-level skills
        let workspace_skills_dir = project_root.join(".smart-code").join("workspace-skills");
        if workspace_skills_dir.exists() {
            Self::load_entries_from_dir(&workspace_skills_dir, SkillSource::Workspace, &mut entries).await?;
        }

        // Dedup by name, keeping highest priority (latest in the list)
        Self::dedup_entries_by_name(&mut entries);

        Ok(entries)
    }

    /// Dedup entries by name, preserving the last occurrence (highest priority)
    fn dedup_entries_by_name(entries: &mut Vec<SkillEntry>) {
        let mut seen = std::collections::HashSet::new();
        let mut i = entries.len();
        while i > 0 {
            i -= 1;
            if !seen.insert(entries[i].definition.name.clone()) {
                entries.remove(i);
            }
        }
    }

    /// Dedup by name, preserving the last occurrence (highest priority)
    fn dedup_by_name(skills: &mut Vec<SkillDefinition>) {
        let mut seen = std::collections::HashSet::new();
        let mut i = skills.len();
        while i > 0 {
            i -= 1;
            if !seen.insert(skills[i].name.clone()) {
                skills.remove(i);
            }
        }
    }

    /// Load all .md files from a directory as skills
    async fn load_from_dir(dir: &Path, skills: &mut Vec<SkillDefinition>) -> anyhow::Result<()> {
        let mut entries = tokio::fs::read_dir(dir).await?;

        while let Some(entry) = entries.next_entry().await? {
            let path = entry.path();
            if path.extension().map_or(true, |e| e != "md") {
                continue;
            }

            match tokio::fs::read_to_string(&path).await {
                Ok(content) => {
                    match Self::parse(&content) {
                        Ok(mut skill) => {
                            skill.source_path = Some(path.display().to_string());
                            skills.push(skill);
                        }
                        Err(e) => {
                            tracing::warn!("Failed to parse skill file {}: {}", path.display(), e);
                        }
                    }
                }
                Err(e) => {
                    tracing::warn!("Failed to read skill file {}: {}", path.display(), e);
                }
            }
        }

        Ok(())
    }

    /// Load entries with full metadata from a directory
    async fn load_entries_from_dir(
        dir: &Path,
        source: SkillSource,
        entries: &mut Vec<SkillEntry>,
    ) -> anyhow::Result<()> {
        let mut dir_entries = tokio::fs::read_dir(dir).await?;

        while let Some(entry) = dir_entries.next_entry().await? {
            let path = entry.path();
            if path.extension().map_or(true, |e| e != "md") {
                continue;
            }

            let modified = entry
                .metadata()
                .await
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs());

            match tokio::fs::read_to_string(&path).await {
                Ok(content) => {
                    match Self::parse(&content) {
                        Ok(mut skill) => {
                            skill.source_path = Some(path.display().to_string());
                            entries.push(SkillEntry {
                                definition: skill,
                                source,
                                file_modified: modified,
                            });
                        }
                        Err(e) => {
                            tracing::warn!("Failed to parse skill file {}: {}", path.display(), e);
                        }
                    }
                }
                Err(e) => {
                    tracing::warn!("Failed to read skill file {}: {}", path.display(), e);
                }
            }
        }

        Ok(())
    }

    /// Get all skill search directories for a given project
    pub fn skill_directories(project_root: &Path) -> Vec<(PathBuf, SkillSource)> {
        let mut dirs = Vec::new();

        if let Some(config_dir) = dirs::config_dir() {
            dirs.push((
                config_dir.join("smart-code").join("skills"),
                SkillSource::User,
            ));
        }

        dirs.push((
            project_root.join(".smart-code").join("skills"),
            SkillSource::Project,
        ));

        dirs.push((
            project_root.join(".smart-code").join("workspace-skills"),
            SkillSource::Workspace,
        ));

        dirs
    }

    /// Parse a single skill file
    ///
    /// Format: YAML frontmatter (wrapped in `---`) + Markdown body
    ///
    /// ```markdown
    /// ---
    /// name: commit
    /// description: Generate git commit
    /// mode: inline
    /// allowed_tools: ["Bash", "Read"]
    /// ---
    ///
    /// Analyze current git changes and generate a commit message...
    /// ```
    pub fn parse(content: &str) -> anyhow::Result<SkillDefinition> {
        let trimmed = content.trim_start();

        if !trimmed.starts_with("---") {
            anyhow::bail!("Skill file must start with --- frontmatter");
        }

        // Find the closing ---
        let after_first = &trimmed[3..];
        let end = after_first.find("---")
            .ok_or_else(|| anyhow::anyhow!("Missing closing --- for frontmatter"))?;

        let frontmatter = after_first[..end].trim();
        let body = after_first[end + 3..].trim();

        // Parse frontmatter fields
        let name = Self::extract_field(frontmatter, "name")
            .ok_or_else(|| anyhow::anyhow!("Skill missing required 'name' field"))?;
        let description = Self::extract_field(frontmatter, "description")
            .unwrap_or_default();
        let mode_str = Self::extract_field(frontmatter, "mode")
            .unwrap_or_else(|| "inline".to_string());
        let mode = match mode_str.as_str() {
            "fork" => SkillMode::Fork,
            _ => SkillMode::Inline,
        };

        // Parse allowed_tools (simple JSON array)
        let allowed_tools = Self::extract_field(frontmatter, "allowed_tools")
            .and_then(|v| serde_json::from_str::<Vec<String>>(&v).ok());

        Ok(SkillDefinition {
            name,
            description,
            mode,
            prompt_template: body.to_string(),
            allowed_tools,
            source_path: None,
        })
    }

    /// Validate frontmatter content thoroughly
    pub fn validate_frontmatter(content: &str) -> FrontmatterValidation {
        let trimmed = content.trim_start();
        if !trimmed.starts_with("---") {
            return FrontmatterValidation::ok()
                .with_error("File must start with --- frontmatter");
        }

        let after_first = &trimmed[3..];
        let end = match after_first.find("---") {
            Some(e) => e,
            None => {
                return FrontmatterValidation::ok()
                    .with_error("Missing closing --- for frontmatter");
            }
        };

        let frontmatter = after_first[..end].trim();
        let body = after_first[end + 3..].trim();

        let mut validation = FrontmatterValidation::ok();

        // Required field: name
        let name = Self::extract_field(frontmatter, "name");
        if name.is_none() {
            validation = validation.with_error("Missing required field 'name'");
        } else {
            let n = name.unwrap();
            if n.is_empty() {
                validation = validation.with_error("Field 'name' cannot be empty");
            }
            if n.contains(' ') {
                validation = validation.with_warning("Field 'name' contains spaces; use hyphens instead");
            }
            if n.len() > 64 {
                validation = validation.with_warning("Field 'name' is very long (>64 chars)");
            }
        }

        // Optional: description
        if Self::extract_field(frontmatter, "description").is_none() {
            validation = validation.with_warning("Missing 'description' field");
        }

        // Optional: mode
        if let Some(mode) = Self::extract_field(frontmatter, "mode") {
            if mode != "inline" && mode != "fork" {
                validation = validation.with_error(&format!(
                    "Invalid mode '{}'; must be 'inline' or 'fork'",
                    mode
                ));
            }
        }

        // Optional: allowed_tools
        if let Some(tools_str) = Self::extract_field(frontmatter, "allowed_tools") {
            match serde_json::from_str::<Vec<String>>(&tools_str) {
                Ok(tools) => {
                    if tools.is_empty() {
                        validation = validation.with_warning("allowed_tools is empty");
                    }
                    let known_tools = ["Bash", "Read", "Edit", "Write", "Glob", "Grep",
                                       "WebSearch", "NotebookEdit", "Skill"];
                    for tool in &tools {
                        if !known_tools.contains(&tool.as_str()) {
                            validation = validation.with_warning(&format!(
                                "Unknown tool '{}' in allowed_tools",
                                tool
                            ));
                        }
                    }
                }
                Err(_) => {
                    validation = validation.with_error("Invalid JSON in allowed_tools field");
                }
            }
        }

        // Optional: timeout
        if let Some(timeout_str) = Self::extract_field(frontmatter, "timeout") {
            match timeout_str.parse::<u64>() {
                Ok(t) => {
                    if t == 0 {
                        validation = validation.with_warning("Timeout of 0 will cause immediate timeout");
                    }
                    if t > 3600 {
                        validation = validation.with_warning("Timeout exceeds 1 hour");
                    }
                }
                Err(_) => {
                    validation = validation.with_error(&format!(
                        "Invalid timeout value '{}'; must be a number",
                        timeout_str
                    ));
                }
            }
        }

        // Check for unknown frontmatter keys
        let known_keys = ["name", "description", "mode", "allowed_tools", "timeout", "depends_on"];
        for line in frontmatter.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((key, _)) = line.split_once(':') {
                let key = key.trim();
                if !known_keys.contains(&key) {
                    validation = validation.with_warning(&format!("Unknown frontmatter key: '{}'", key));
                }
            }
        }

        // Validate body
        if body.is_empty() {
            validation = validation.with_warning("Skill body (prompt template) is empty");
        }

        validation
    }

    /// Parse dependency declarations from frontmatter
    pub fn parse_dependencies(content: &str) -> Vec<SkillDependency> {
        let trimmed = content.trim_start();
        if !trimmed.starts_with("---") {
            return Vec::new();
        }

        let after_first = &trimmed[3..];
        let end = match after_first.find("---") {
            Some(e) => e,
            None => return Vec::new(),
        };

        let frontmatter = after_first[..end].trim();

        let depends_on = match Self::extract_field(frontmatter, "depends_on") {
            Some(v) => v,
            None => return Vec::new(),
        };

        // Parse as a JSON array or comma-separated list
        if depends_on.starts_with('[') {
            if let Ok(deps) = serde_json::from_str::<Vec<String>>(&depends_on) {
                return deps
                    .into_iter()
                    .map(|name| {
                        let optional = name.ends_with('?');
                        let clean_name = name.trim_end_matches('?').to_string();
                        SkillDependency { skill_name: clean_name, optional }
                    })
                    .collect();
            }
        }

        // Fallback: comma-separated
        depends_on
            .split(',')
            .map(|s| {
                let s = s.trim();
                let optional = s.ends_with('?');
                let clean_name = s.trim_end_matches('?').to_string();
                SkillDependency { skill_name: clean_name, optional }
            })
            .filter(|d| !d.skill_name.is_empty())
            .collect()
    }

    /// Resolve skill dependencies, returning skills in execution order.
    /// Returns an error if a required dependency is missing.
    pub fn resolve_dependencies(
        skills: &[SkillDefinition],
        target: &str,
        all_content: &HashMap<String, String>,
    ) -> Result<Vec<String>, String> {
        let mut resolved: Vec<String> = Vec::new();
        let mut visiting: Vec<String> = Vec::new();
        Self::resolve_deps_recursive(target, skills, all_content, &mut resolved, &mut visiting)?;
        Ok(resolved)
    }

    fn resolve_deps_recursive(
        name: &str,
        skills: &[SkillDefinition],
        all_content: &HashMap<String, String>,
        resolved: &mut Vec<String>,
        visiting: &mut Vec<String>,
    ) -> Result<(), String> {
        if resolved.contains(&name.to_string()) {
            return Ok(());
        }
        if visiting.contains(&name.to_string()) {
            return Err(format!("Circular dependency detected: {} -> {}", visiting.join(" -> "), name));
        }

        visiting.push(name.to_string());

        // Get dependencies for this skill
        if let Some(content) = all_content.get(name) {
            let deps = Self::parse_dependencies(content);
            for dep in &deps {
                let dep_exists = skills.iter().any(|s| s.name == dep.skill_name);
                if !dep_exists && !dep.optional {
                    return Err(format!(
                        "Skill '{}' depends on '{}', which was not found.",
                        name, dep.skill_name
                    ));
                }
                if dep_exists {
                    Self::resolve_deps_recursive(
                        &dep.skill_name,
                        skills,
                        all_content,
                        resolved,
                        visiting,
                    )?;
                }
            }
        }

        visiting.retain(|n| n != name);
        resolved.push(name.to_string());
        Ok(())
    }

    /// Build the override chain for a given skill name.
    /// Returns entries from lowest to highest priority (builtin -> user -> project -> workspace).
    pub fn override_chain<'a>(entries: &'a [SkillEntry], name: &str) -> Vec<&'a SkillEntry> {
        let mut chain: Vec<&SkillEntry> = entries
            .iter()
            .filter(|e| e.definition.name == name)
            .collect();
        chain.sort_by_key(|e| e.source);
        chain
    }

    /// Check if any skill files have been modified since last discovery
    pub async fn check_for_changes(
        entries: &[SkillEntry],
        project_root: &Path,
    ) -> Vec<String> {
        let mut changed = Vec::new();

        for entry in entries {
            if entry.source == SkillSource::Builtin {
                continue;
            }

            if let Some(ref path_str) = entry.definition.source_path {
                let path = Path::new(path_str);
                if !path.exists() {
                    // File was deleted
                    changed.push(format!("deleted: {}", entry.definition.name));
                    continue;
                }

                if let Ok(metadata) = tokio::fs::metadata(path).await {
                    let current_modified = metadata
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_secs());

                    if current_modified != entry.file_modified {
                        changed.push(format!("modified: {}", entry.definition.name));
                    }
                }
            }
        }

        // Check for new files in skill directories
        for (dir, _source) in Self::skill_directories(project_root) {
            if !dir.exists() {
                continue;
            }
            if let Ok(mut dir_entries) = tokio::fs::read_dir(&dir).await {
                while let Ok(Some(entry)) = dir_entries.next_entry().await {
                    let path = entry.path();
                    if path.extension().map_or(true, |e| e != "md") {
                        continue;
                    }
                    // Check if this file is tracked
                    let path_str = path.display().to_string();
                    let tracked = entries
                        .iter()
                        .any(|e| e.definition.source_path.as_deref() == Some(&path_str));
                    if !tracked {
                        let name = path
                            .file_stem()
                            .map(|s| s.to_string_lossy().to_string())
                            .unwrap_or_else(|| "unknown".to_string());
                        changed.push(format!("new: {}", name));
                    }
                }
            }
        }

        changed
    }

    /// Extract a field value from frontmatter
    fn extract_field(frontmatter: &str, field: &str) -> Option<String> {
        let prefix = format!("{}:", field);
        for line in frontmatter.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with(&prefix) {
                return Some(trimmed[prefix.len()..].trim().to_string());
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_basic_skill() {
        let content = r#"---
name: commit
description: Generate commit message
mode: inline
---

Analyze git changes and create a commit.
"#;
        let skill = SkillLoader::parse(content).unwrap();
        assert_eq!(skill.name, "commit");
        assert_eq!(skill.description, "Generate commit message");
        assert_eq!(skill.mode, SkillMode::Inline);
        assert!(skill.prompt_template.contains("Analyze git changes"));
        assert!(skill.allowed_tools.is_none());
    }

    #[test]
    fn test_parse_fork_mode() {
        let content = r#"---
name: review
description: Review PR
mode: fork
---

Review the PR.
"#;
        let skill = SkillLoader::parse(content).unwrap();
        assert_eq!(skill.mode, SkillMode::Fork);
    }

    #[test]
    fn test_parse_with_allowed_tools() {
        let content = r#"---
name: lint
description: Run linting
allowed_tools: ["Bash", "Read"]
---

Run the linter.
"#;
        let skill = SkillLoader::parse(content).unwrap();
        let tools = skill.allowed_tools.unwrap();
        assert_eq!(tools, vec!["Bash", "Read"]);
    }

    #[test]
    fn test_parse_missing_frontmatter() {
        let content = "Just text, no frontmatter.";
        assert!(SkillLoader::parse(content).is_err());
    }

    #[test]
    fn test_parse_missing_name() {
        let content = r#"---
description: No name
---

Body.
"#;
        assert!(SkillLoader::parse(content).is_err());
    }

    #[test]
    fn test_parse_unclosed_frontmatter() {
        let content = "---\nname: test\nno closing";
        assert!(SkillLoader::parse(content).is_err());
    }

    #[test]
    fn test_extract_field() {
        let fm = "name: my-skill\ndescription: does things\nmode: fork";
        assert_eq!(SkillLoader::extract_field(fm, "name"), Some("my-skill".into()));
        assert_eq!(SkillLoader::extract_field(fm, "mode"), Some("fork".into()));
        assert_eq!(SkillLoader::extract_field(fm, "missing"), None);
    }

    #[test]
    fn test_dedup_by_name() {
        let mut skills = vec![
            SkillDefinition {
                name: "commit".into(),
                description: "builtin".into(),
                mode: SkillMode::Inline,
                prompt_template: "v1".into(),
                allowed_tools: None,
                source_path: None,
            },
            SkillDefinition {
                name: "review".into(),
                description: "review".into(),
                mode: SkillMode::Inline,
                prompt_template: "".into(),
                allowed_tools: None,
                source_path: None,
            },
            SkillDefinition {
                name: "commit".into(),
                description: "custom".into(),
                mode: SkillMode::Inline,
                prompt_template: "v2".into(),
                allowed_tools: None,
                source_path: Some("/project/.smart-code/skills/commit.md".into()),
            },
        ];
        SkillLoader::dedup_by_name(&mut skills);
        assert_eq!(skills.len(), 2);
        // The last (highest priority) "commit" should be kept
        let commit = skills.iter().find(|s| s.name == "commit").unwrap();
        assert_eq!(commit.description, "custom");
    }

    #[test]
    fn test_parse_default_mode() {
        let content = r#"---
name: simple
---

Do something.
"#;
        let skill = SkillLoader::parse(content).unwrap();
        assert_eq!(skill.mode, SkillMode::Inline); // default
    }

    // --- New tests ---

    #[test]
    fn test_skill_source_ordering() {
        assert!(SkillSource::Builtin < SkillSource::User);
        assert!(SkillSource::User < SkillSource::Project);
        assert!(SkillSource::Project < SkillSource::Workspace);
    }

    #[test]
    fn test_skill_source_labels() {
        assert_eq!(SkillSource::Builtin.label(), "builtin");
        assert_eq!(SkillSource::User.label(), "user");
        assert_eq!(SkillSource::Project.label(), "project");
        assert_eq!(SkillSource::Workspace.label(), "workspace");
    }

    #[test]
    fn test_validate_frontmatter_valid() {
        let content = r#"---
name: test-skill
description: A test
mode: inline
---

Do the thing.
"#;
        let v = SkillLoader::validate_frontmatter(content);
        assert!(v.valid);
        assert!(v.errors.is_empty());
    }

    #[test]
    fn test_validate_frontmatter_missing_name() {
        let content = r#"---
description: no name
---

Body.
"#;
        let v = SkillLoader::validate_frontmatter(content);
        assert!(!v.valid);
        assert!(v.errors.iter().any(|e| e.contains("name")));
    }

    #[test]
    fn test_validate_frontmatter_invalid_mode() {
        let content = r#"---
name: test
mode: badmode
---

Body.
"#;
        let v = SkillLoader::validate_frontmatter(content);
        assert!(!v.valid);
        assert!(v.errors.iter().any(|e| e.contains("mode")));
    }

    #[test]
    fn test_validate_frontmatter_unknown_key() {
        let content = r#"---
name: test
unknown_key: value
---

Body.
"#;
        let v = SkillLoader::validate_frontmatter(content);
        assert!(v.valid); // unknown keys are warnings, not errors
        assert!(v.warnings.iter().any(|w| w.contains("unknown_key")));
    }

    #[test]
    fn test_validate_frontmatter_bad_tools_json() {
        let content = r#"---
name: test
allowed_tools: not json
---

Body.
"#;
        let v = SkillLoader::validate_frontmatter(content);
        assert!(!v.valid);
        assert!(v.errors.iter().any(|e| e.contains("allowed_tools")));
    }

    #[test]
    fn test_validate_frontmatter_bad_timeout() {
        let content = r#"---
name: test
timeout: abc
---

Body.
"#;
        let v = SkillLoader::validate_frontmatter(content);
        assert!(!v.valid);
        assert!(v.errors.iter().any(|e| e.contains("timeout")));
    }

    #[test]
    fn test_validate_frontmatter_empty_body_warning() {
        let content = "---\nname: test\n---\n";
        let v = SkillLoader::validate_frontmatter(content);
        assert!(v.warnings.iter().any(|w| w.contains("empty")));
    }

    #[test]
    fn test_validate_frontmatter_name_with_spaces() {
        let content = r#"---
name: my bad name
---

Body.
"#;
        let v = SkillLoader::validate_frontmatter(content);
        assert!(v.valid); // warning, not error
        assert!(v.warnings.iter().any(|w| w.contains("spaces")));
    }

    #[test]
    fn test_validate_frontmatter_unknown_tool_warning() {
        let content = r#"---
name: test
allowed_tools: ["Bash", "MagicTool"]
---

Body.
"#;
        let v = SkillLoader::validate_frontmatter(content);
        assert!(v.valid);
        assert!(v.warnings.iter().any(|w| w.contains("MagicTool")));
    }

    #[test]
    fn test_parse_dependencies_json_array() {
        let content = r#"---
name: deploy
depends_on: ["build", "test"]
---

Deploy.
"#;
        let deps = SkillLoader::parse_dependencies(content);
        assert_eq!(deps.len(), 2);
        assert_eq!(deps[0].skill_name, "build");
        assert!(!deps[0].optional);
        assert_eq!(deps[1].skill_name, "test");
    }

    #[test]
    fn test_parse_dependencies_optional() {
        let content = r#"---
name: deploy
depends_on: ["build", "lint?"]
---

Deploy.
"#;
        let deps = SkillLoader::parse_dependencies(content);
        assert_eq!(deps.len(), 2);
        assert!(!deps[0].optional);
        assert!(deps[1].optional);
        assert_eq!(deps[1].skill_name, "lint");
    }

    #[test]
    fn test_parse_dependencies_comma_separated() {
        let content = r#"---
name: deploy
depends_on: build, test
---

Deploy.
"#;
        let deps = SkillLoader::parse_dependencies(content);
        assert_eq!(deps.len(), 2);
        assert_eq!(deps[0].skill_name, "build");
        assert_eq!(deps[1].skill_name, "test");
    }

    #[test]
    fn test_parse_dependencies_none() {
        let content = r#"---
name: standalone
---

Do things.
"#;
        let deps = SkillLoader::parse_dependencies(content);
        assert!(deps.is_empty());
    }

    #[test]
    fn test_resolve_dependencies_simple() {
        let skills = vec![
            SkillDefinition {
                name: "build".into(),
                description: "".into(),
                mode: SkillMode::Inline,
                prompt_template: "".into(),
                allowed_tools: None,
                source_path: None,
            },
            SkillDefinition {
                name: "deploy".into(),
                description: "".into(),
                mode: SkillMode::Inline,
                prompt_template: "".into(),
                allowed_tools: None,
                source_path: None,
            },
        ];

        let mut contents = HashMap::new();
        contents.insert("build".to_string(), "---\nname: build\n---\nBuild.".to_string());
        contents.insert(
            "deploy".to_string(),
            "---\nname: deploy\ndepends_on: build\n---\nDeploy.".to_string(),
        );

        let order = SkillLoader::resolve_dependencies(&skills, "deploy", &contents).unwrap();
        assert_eq!(order, vec!["build", "deploy"]);
    }

    #[test]
    fn test_resolve_dependencies_missing_required() {
        let skills = vec![
            SkillDefinition {
                name: "deploy".into(),
                description: "".into(),
                mode: SkillMode::Inline,
                prompt_template: "".into(),
                allowed_tools: None,
                source_path: None,
            },
        ];

        let mut contents = HashMap::new();
        contents.insert(
            "deploy".to_string(),
            "---\nname: deploy\ndepends_on: build\n---\nDeploy.".to_string(),
        );

        let result = SkillLoader::resolve_dependencies(&skills, "deploy", &contents);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("build"));
    }

    #[test]
    fn test_resolve_dependencies_circular() {
        let skills = vec![
            SkillDefinition {
                name: "a".into(),
                description: "".into(),
                mode: SkillMode::Inline,
                prompt_template: "".into(),
                allowed_tools: None,
                source_path: None,
            },
            SkillDefinition {
                name: "b".into(),
                description: "".into(),
                mode: SkillMode::Inline,
                prompt_template: "".into(),
                allowed_tools: None,
                source_path: None,
            },
        ];

        let mut contents = HashMap::new();
        contents.insert("a".to_string(), "---\nname: a\ndepends_on: b\n---\nA.".to_string());
        contents.insert("b".to_string(), "---\nname: b\ndepends_on: a\n---\nB.".to_string());

        let result = SkillLoader::resolve_dependencies(&skills, "a", &contents);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Circular"));
    }

    #[test]
    fn test_resolve_dependencies_optional_missing() {
        let skills = vec![
            SkillDefinition {
                name: "deploy".into(),
                description: "".into(),
                mode: SkillMode::Inline,
                prompt_template: "".into(),
                allowed_tools: None,
                source_path: None,
            },
        ];

        let mut contents = HashMap::new();
        contents.insert(
            "deploy".to_string(),
            "---\nname: deploy\ndepends_on: [\"lint?\"]\n---\nDeploy.".to_string(),
        );

        // Optional dep "lint?" missing should not cause error
        let result = SkillLoader::resolve_dependencies(&skills, "deploy", &contents);
        assert!(result.is_ok());
    }

    #[test]
    fn test_override_chain() {
        let entries = vec![
            SkillEntry {
                definition: SkillDefinition {
                    name: "commit".into(),
                    description: "builtin".into(),
                    mode: SkillMode::Inline,
                    prompt_template: "v1".into(),
                    allowed_tools: None,
                    source_path: None,
                },
                source: SkillSource::Builtin,
                file_modified: None,
            },
            SkillEntry {
                definition: SkillDefinition {
                    name: "commit".into(),
                    description: "project".into(),
                    mode: SkillMode::Inline,
                    prompt_template: "v2".into(),
                    allowed_tools: None,
                    source_path: Some("/proj/.smart-code/skills/commit.md".into()),
                },
                source: SkillSource::Project,
                file_modified: Some(1000),
            },
            SkillEntry {
                definition: SkillDefinition {
                    name: "other".into(),
                    description: "other".into(),
                    mode: SkillMode::Inline,
                    prompt_template: "".into(),
                    allowed_tools: None,
                    source_path: None,
                },
                source: SkillSource::User,
                file_modified: None,
            },
        ];

        let chain = SkillLoader::override_chain(&entries, "commit");
        assert_eq!(chain.len(), 2);
        assert_eq!(chain[0].source, SkillSource::Builtin);
        assert_eq!(chain[1].source, SkillSource::Project);
    }

    #[test]
    fn test_override_chain_empty() {
        let entries: Vec<SkillEntry> = Vec::new();
        let chain = SkillLoader::override_chain(&entries, "nonexistent");
        assert!(chain.is_empty());
    }

    #[test]
    fn test_skill_directories() {
        let dirs = SkillLoader::skill_directories(Path::new("/myproject"));
        // Should have at least project and workspace dirs
        assert!(dirs.len() >= 2);
        assert!(dirs.iter().any(|(_, s)| *s == SkillSource::Project));
        assert!(dirs.iter().any(|(_, s)| *s == SkillSource::Workspace));
    }

    #[test]
    fn test_dedup_entries_by_name() {
        let mut entries = vec![
            SkillEntry {
                definition: SkillDefinition {
                    name: "commit".into(),
                    description: "builtin".into(),
                    mode: SkillMode::Inline,
                    prompt_template: "v1".into(),
                    allowed_tools: None,
                    source_path: None,
                },
                source: SkillSource::Builtin,
                file_modified: None,
            },
            SkillEntry {
                definition: SkillDefinition {
                    name: "commit".into(),
                    description: "project".into(),
                    mode: SkillMode::Inline,
                    prompt_template: "v2".into(),
                    allowed_tools: None,
                    source_path: None,
                },
                source: SkillSource::Project,
                file_modified: None,
            },
        ];
        SkillLoader::dedup_entries_by_name(&mut entries);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].definition.description, "project");
    }

    #[test]
    fn test_frontmatter_validation_ok_returns_valid() {
        let v = FrontmatterValidation::ok();
        assert!(v.valid);
        assert!(v.errors.is_empty());
        assert!(v.warnings.is_empty());
    }

    #[test]
    fn test_validate_frontmatter_no_frontmatter() {
        let v = SkillLoader::validate_frontmatter("Just text");
        assert!(!v.valid);
    }

    #[test]
    fn test_validate_frontmatter_zero_timeout() {
        let content = "---\nname: test\ntimeout: 0\n---\nBody.";
        let v = SkillLoader::validate_frontmatter(content);
        assert!(v.warnings.iter().any(|w| w.contains("immediate")));
    }

    #[test]
    fn test_validate_frontmatter_large_timeout() {
        let content = "---\nname: test\ntimeout: 7200\n---\nBody.";
        let v = SkillLoader::validate_frontmatter(content);
        assert!(v.warnings.iter().any(|w| w.contains("1 hour")));
    }
}
