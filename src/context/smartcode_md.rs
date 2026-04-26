use crate::constants::files::SMARTCODE_MD;
use std::path::{Path, PathBuf};

/// Scope at which a SMARTCODE.md configuration applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigScope {
    /// Global: ~/.config/smart-code/SMARTCODE.md
    Global,
    /// User: ~/.smartcode/SMARTCODE.md
    User,
    /// Project: <project-root>/SMARTCODE.md
    Project,
}

/// A loaded SMARTCODE.md configuration file with its content and scope.
#[derive(Debug, Clone)]
pub struct SmartCodeMdConfig {
    /// Raw content of the SMARTCODE.md file.
    pub content: String,
    /// Path to the file on disk.
    pub path: PathBuf,
    /// The scope at which this config was found.
    pub scope: ConfigScope,
}

/// A directive extracted from SMARTCODE.md content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Directive {
    /// The directive key (e.g., "tool", "model", "allow").
    pub key: String,
    /// The directive value (e.g., "Bash", "smartcode-sonnet-4-20250514").
    pub value: String,
    /// The scope from which this directive was extracted.
    pub scope: ConfigScope,
}

/// Returns the path to the user-level SMARTCODE.md file (~/.smartcode/SMARTCODE.md).
pub fn user_smartcode_md_path() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".smartcode")
        .join(SMARTCODE_MD)
}

/// Returns the path to the global-level SMARTCODE.md file.
fn global_smartcode_md_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("smart-code")
        .join(SMARTCODE_MD)
}

/// Load a SMARTCODE.md file from the project directory if it exists.
pub fn load_smartcode_md(project_dir: &Path) -> anyhow::Result<Option<SmartCodeMdConfig>> {
    let path = project_dir.join(SMARTCODE_MD);
    if !path.exists() {
        return Ok(None);
    }

    let content = std::fs::read_to_string(&path)?;
    if content.trim().is_empty() {
        return Ok(None);
    }

    Ok(Some(SmartCodeMdConfig {
        content,
        path,
        scope: ConfigScope::Project,
    }))
}

/// Load a single SMARTCODE.md file from a specific path with a given scope.
fn load_from_path(path: &Path, scope: ConfigScope) -> Option<SmartCodeMdConfig> {
    if !path.exists() {
        return None;
    }
    let content = std::fs::read_to_string(path).ok()?;
    if content.trim().is_empty() {
        return None;
    }
    Some(SmartCodeMdConfig {
        content,
        path: path.to_path_buf(),
        scope,
    })
}

/// Load all SMARTCODE.md files from project, user, and global locations.
///
/// Returns configs ordered from lowest to highest precedence:
/// Global -> User -> Project
pub fn load_all_smartcode_md(project_dir: &Path) -> Vec<SmartCodeMdConfig> {
    let mut configs = Vec::new();

    // 1. Global scope
    let global_path = global_smartcode_md_path();
    if let Some(cfg) = load_from_path(&global_path, ConfigScope::Global) {
        configs.push(cfg);
    }

    // 2. User scope
    let user_path = user_smartcode_md_path();
    if let Some(cfg) = load_from_path(&user_path, ConfigScope::User) {
        configs.push(cfg);
    }

    // 3. Project scope
    let project_path = project_dir.join(SMARTCODE_MD);
    if let Some(cfg) = load_from_path(&project_path, ConfigScope::Project) {
        configs.push(cfg);
    } else {
        let legacy_project_path = project_dir.join(SMARTCODE_MD);
        if let Some(cfg) = load_from_path(&legacy_project_path, ConfigScope::Project) {
            configs.push(cfg);
        }
    }

    configs
}

/// Merge multiple SMARTCODE.md configs into a single string.
///
/// Later entries (higher precedence) appear last so they take effect when
/// instructions conflict. Each section is separated by a scope header.
pub fn merge_smartcode_md(configs: &[SmartCodeMdConfig]) -> String {
    if configs.is_empty() {
        return String::new();
    }
    if configs.len() == 1 {
        return configs[0].content.clone();
    }

    let mut parts = Vec::new();
    for cfg in configs {
        let scope_label = match cfg.scope {
            ConfigScope::Global => "Global",
            ConfigScope::User => "User",
            ConfigScope::Project => "Project",
        };
        parts.push(format!(
            "<!-- {} project instructions ({}) -->\n{}",
            scope_label,
            cfg.path.display(),
            cfg.content.trim()
        ));
    }
    parts.join("\n\n")
}

/// Parse directives from SMARTCODE.md content.
///
/// Directives are lines matching the pattern:
/// `@tool <value>`, `@model <value>`, `@allow <value>`, `@deny <value>`
///
/// Lines starting with `@` inside code blocks are ignored.
pub fn parse_smartcode_md_directives(content: &str, scope: ConfigScope) -> Vec<Directive> {
    let mut directives = Vec::new();
    let mut in_code_block = false;

    for line in content.lines() {
        let trimmed = line.trim();

        if trimmed.starts_with("```") {
            in_code_block = !in_code_block;
            continue;
        }

        if in_code_block {
            continue;
        }

        if let Some(rest) = trimmed.strip_prefix('@') {
            if let Some((key, value)) = rest.split_once(char::is_whitespace) {
                let key = key.trim().to_lowercase();
                let value = value.trim().to_string();
                if !key.is_empty() && !value.is_empty() {
                    directives.push(Directive { key, value, scope });
                }
            }
        }
    }

    directives
}

/// Generate a default SMARTCODE.md template for the given project type.
pub fn generate_default_smartcode_md(project_type: &str) -> String {
    let common_header = "\
# Project Instructions\n\
\n\
## General\n\
- Follow the existing code style and conventions.\n\
- Write clear, descriptive commit messages.\n\
- Prefer editing existing files over creating new ones.\n\
- Do not add unnecessary dependencies.\n";

    let type_section = match project_type {
        "rust" => "\n\
## Rust\n\
- Use `cargo fmt` and `cargo clippy` before committing.\n\
- Prefer `anyhow::Result` for application errors, `thiserror` for library errors.\n\
- Write unit tests with `#[cfg(test)]` modules.\n\
- Use `tracing` for logging, not `println!`.\n",
        "python" => "\n\
## Python\n\
- Use type hints for function signatures.\n\
- Follow PEP 8 style guidelines.\n\
- Use `pytest` for testing.\n\
- Prefer `pathlib.Path` over `os.path`.\n",
        "javascript" | "typescript" | "node" => "\n\
## JavaScript/TypeScript\n\
- Use `const` by default, `let` when mutation is needed.\n\
- Prefer async/await over raw promises.\n\
- Write tests alongside source files.\n\
- Use ESLint and Prettier for code quality.\n",
        _ => "\n\
## Development\n\
- Follow existing patterns in the codebase.\n\
- Add tests for new functionality.\n\
- Keep functions focused and small.\n",
    };

    format!("{}{}", common_header, type_section)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_user_smartcode_md_path_contains_smartcode() {
        let path = user_smartcode_md_path();
        let path_str = path.to_string_lossy();
        assert!(path_str.contains(".smartcode"), "path should contain .smartcode: {}", path_str);
        assert!(path_str.contains("SMARTCODE.md"));
    }

    #[test]
    fn test_load_smartcode_md_missing() {
        let dir = TempDir::new().unwrap();
        let result = load_smartcode_md(dir.path()).unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn test_load_smartcode_md_empty() {
        let dir = TempDir::new().unwrap();
        std::fs::write(dir.path().join(SMARTCODE_MD), "   \n  ").unwrap();
        let result = load_smartcode_md(dir.path()).unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn test_load_smartcode_md_with_content() {
        let dir = TempDir::new().unwrap();
        std::fs::write(dir.path().join(SMARTCODE_MD), "# Rules\nBe concise.").unwrap();
        let result = load_smartcode_md(dir.path()).unwrap();
        assert!(result.is_some());
        let cfg = result.unwrap();
        assert!(cfg.content.contains("Be concise"));
        assert_eq!(cfg.scope, ConfigScope::Project);
    }

    #[test]
    fn test_load_all_smartcode_md_project_only() {
        let dir = TempDir::new().unwrap();
        std::fs::write(dir.path().join(SMARTCODE_MD), "project rules").unwrap();
        let configs = load_all_smartcode_md(dir.path());
        let project_configs: Vec<_> = configs.iter().filter(|c| c.scope == ConfigScope::Project).collect();
        assert_eq!(project_configs.len(), 1);
        assert!(project_configs[0].content.contains("project rules"));
    }

    #[test]
    fn test_merge_smartcode_md_empty() {
        let result = merge_smartcode_md(&[]);
        assert!(result.is_empty());
    }

    #[test]
    fn test_merge_smartcode_md_single() {
        let configs = vec![SmartCodeMdConfig {
            content: "single config".to_string(),
            path: PathBuf::from("/test/SMARTCODE.md"),
            scope: ConfigScope::Project,
        }];
        let result = merge_smartcode_md(&configs);
        assert_eq!(result, "single config");
    }

    #[test]
    fn test_merge_smartcode_md_multiple() {
        let configs = vec![
            SmartCodeMdConfig {
                content: "global rules".to_string(),
                path: PathBuf::from("/global/SMARTCODE.md"),
                scope: ConfigScope::Global,
            },
            SmartCodeMdConfig {
                content: "project rules".to_string(),
                path: PathBuf::from("/project/SMARTCODE.md"),
                scope: ConfigScope::Project,
            },
        ];
        let result = merge_smartcode_md(&configs);
        assert!(result.contains("Global SMARTCODE.md"));
        assert!(result.contains("Project SMARTCODE.md"));
        assert!(result.contains("global rules"));
        assert!(result.contains("project rules"));
        // Project should come after global (higher precedence last)
        let global_pos = result.find("global rules").unwrap();
        let project_pos = result.find("project rules").unwrap();
        assert!(project_pos > global_pos);
    }

    #[test]
    fn test_parse_directives_basic() {
        let content = "\
# Rules
@tool Bash
@model smartcode-sonnet-4-20250514
@allow Read
Some other text
@deny Write
";
        let directives = parse_smartcode_md_directives(content, ConfigScope::Project);
        assert_eq!(directives.len(), 4);
        assert_eq!(directives[0].key, "tool");
        assert_eq!(directives[0].value, "Bash");
        assert_eq!(directives[1].key, "model");
        assert_eq!(directives[2].key, "allow");
        assert_eq!(directives[3].key, "deny");
    }

    #[test]
    fn test_parse_directives_ignores_code_blocks() {
        let content = "\
@tool Bash
```
@model should-be-ignored
```
@allow Read
";
        let directives = parse_smartcode_md_directives(content, ConfigScope::User);
        assert_eq!(directives.len(), 2);
        assert_eq!(directives[0].key, "tool");
        assert_eq!(directives[1].key, "allow");
        assert_eq!(directives[0].scope, ConfigScope::User);
    }

    #[test]
    fn test_parse_directives_empty_content() {
        let directives = parse_smartcode_md_directives("", ConfigScope::Global);
        assert!(directives.is_empty());
    }

    #[test]
    fn test_parse_directives_no_value() {
        let content = "@tool\n@model   \n";
        let directives = parse_smartcode_md_directives(content, ConfigScope::Project);
        assert!(directives.is_empty(), "Directives without values should be skipped");
    }

    #[test]
    fn test_generate_default_rust() {
        let content = generate_default_smartcode_md("rust");
        assert!(content.contains("cargo fmt"));
        assert!(content.contains("Project Instructions"));
    }

    #[test]
    fn test_generate_default_python() {
        let content = generate_default_smartcode_md("python");
        assert!(content.contains("PEP 8"));
        assert!(content.contains("pytest"));
    }

    #[test]
    fn test_generate_default_unknown() {
        let content = generate_default_smartcode_md("unknown");
        assert!(content.contains("Project Instructions"));
        assert!(content.contains("Development"));
    }

    #[test]
    fn test_config_scope_equality() {
        assert_eq!(ConfigScope::Global, ConfigScope::Global);
        assert_ne!(ConfigScope::Global, ConfigScope::User);
        assert_ne!(ConfigScope::User, ConfigScope::Project);
    }
}
