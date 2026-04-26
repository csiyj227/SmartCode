use std::path::{Path, PathBuf};

use crate::constants::files::SMARTCODE_MD;

/// SMARTCODE.md 文件解析器
///
/// 发现并加载项目目录层级中的 SMARTCODE.md 文件，
/// 用于注入系统提示词。
pub struct SmartCodeMdParser;

/// A permission directive extracted from a SMARTCODE.md file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionDirective {
    /// The tool this directive applies to (e.g., "Bash", "Edit").
    pub tool: String,
    /// The action: "allow" or "deny".
    pub action: String,
    /// Optional pattern to restrict the directive (e.g., a file glob).
    pub pattern: Option<String>,
}

/// Loader that manages multiple search paths for SMARTCODE.md files.
pub struct SmartCodeMdLoader {
    /// Directories to search for SMARTCODE.md, in order of ascending priority.
    search_paths: Vec<PathBuf>,
}

impl SmartCodeMdLoader {
    /// Create a new loader with no search paths.
    pub fn new() -> Self {
        Self {
            search_paths: Vec::new(),
        }
    }

    /// Add a search path. Later paths have higher priority.
    pub fn add_search_path(&mut self, path: PathBuf) {
        self.search_paths.push(path);
    }

    /// Load all SMARTCODE.md files found in the search paths.
    pub fn load_all(&self) -> Vec<SmartCodeMdFile> {
        let mut files = Vec::new();
        for dir in &self.search_paths {
            let scope = Self::infer_scope(dir);
            if let Some(f) = SmartCodeMdParser::load_preferred_file(dir, scope) {
                files.push(f);
            }
        }
        files
    }

    /// Load the SMARTCODE.md file from the nearest (last/highest priority) search path.
    pub fn load_nearest(&self) -> Option<SmartCodeMdFile> {
        for dir in self.search_paths.iter().rev() {
            let scope = Self::infer_scope(dir);
            if let Some(f) = SmartCodeMdParser::load_preferred_file(dir, scope) {
                return Some(f);
            }
        }
        None
    }

    /// Parse permission directives from SMARTCODE.md content.
    ///
    /// Recognizes lines of the form:
    /// - `@allow <tool>` or `@allow <tool> <pattern>`
    /// - `@deny <tool>` or `@deny <tool> <pattern>`
    pub fn parse_permissions(content: &str) -> Vec<PermissionDirective> {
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

            for action in &["allow", "deny"] {
                let prefix = format!("@{} ", action);
                if let Some(rest) = trimmed.strip_prefix(prefix.as_str()) {
                    let parts: Vec<&str> = rest.splitn(2, char::is_whitespace).collect();
                    if !parts.is_empty() && !parts[0].is_empty() {
                        directives.push(PermissionDirective {
                            tool: parts[0].to_string(),
                            action: action.to_string(),
                            pattern: parts.get(1).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
                        });
                    }
                }
            }
        }

        directives
    }

    /// Extract model hint strings from SMARTCODE.md content.
    ///
    /// Recognizes lines of the form `@model <model-id>`.
    pub fn extract_model_hints(content: &str) -> Vec<String> {
        let mut hints = Vec::new();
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
            if let Some(rest) = trimmed.strip_prefix("@model ") {
                let model = rest.trim();
                if !model.is_empty() {
                    hints.push(model.to_string());
                }
            }
        }

        hints
    }

    /// Merge all loaded SMARTCODE.md files into a single string.
    ///
    /// Files are concatenated in order of ascending priority, separated by blank lines.
    pub fn merge_all(&self) -> String {
        let files = self.load_all();
        if files.is_empty() {
            return String::new();
        }
        files
            .iter()
            .map(|f| f.content.as_str())
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    /// Infer the scope for a given directory path.
    fn infer_scope(dir: &Path) -> SmartCodeMdScope {
        let path_str = dir.to_string_lossy();
        if path_str.contains(".config") || path_str.contains(".smartcode") {
            SmartCodeMdScope::User
        } else {
            SmartCodeMdScope::ProjectRoot
        }
    }
}

#[derive(Debug, Clone)]
pub struct SmartCodeMdFile {
    pub path: String,
    pub content: String,
    /// 文件来源范围
    pub scope: SmartCodeMdScope,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmartCodeMdScope {
    /// 用户级：~/.config/smart-code/SMARTCODE.md
    User,
    /// 项目根目录：<project-root>/SMARTCODE.md
    ProjectRoot,
    /// 子目录：<project-root>/subdir/SMARTCODE.md
    Subdirectory,
}

impl SmartCodeMdParser {
    /// 发现当前工作目录相关的所有 SMARTCODE.md 文件
    ///
    /// 搜索顺序（优先级从低到高）：
    /// 1. 用户级 ~/.config/smart-code/SMARTCODE.md
    /// 2. 从 cwd 向上遍历到根目录，收集沿途的 SMARTCODE.md
    ///
    /// 返回的列表按优先级从低到高排列。
    pub fn discover(cwd: &Path) -> Vec<SmartCodeMdFile> {
        let mut files = Vec::new();

        // 1. 用户级 SMARTCODE.md
        if let Some(config_dir) = dirs::config_dir() {
            if let Some(f) = Self::load_preferred_file(&config_dir.join("smart-code"), SmartCodeMdScope::User) {
                files.push(f);
            }
        }

        // 2. 从 cwd 向上遍历，收集所有 SMARTCODE.md
        let mut dir_files = Vec::new();
        let mut current = cwd.to_path_buf();
        let mut is_first = true;

        loop {
            if let Some(f) = Self::load_preferred_file_with_scope(
                &current,
                if is_first {
                    SmartCodeMdScope::ProjectRoot
                } else {
                    SmartCodeMdScope::Subdirectory
                },
            ) {
                dir_files.push(f);
            }

            is_first = false;

            if !current.pop() {
                break;
            }
        }

        // 反转使最远的（根目录附近的）排在前面（低优先级在前）
        dir_files.reverse();
        files.extend(dir_files);

        files
    }


    /// 按优先级加载提示词文件：优先 SMARTCODE.md，其次兼容 SMARTCODE.md
    fn load_preferred_file(dir: &Path, scope: SmartCodeMdScope) -> Option<SmartCodeMdFile> {
        Self::load_preferred_file_with_scope(dir, scope)
    }

    fn load_preferred_file_with_scope(dir: &Path, scope: SmartCodeMdScope) -> Option<SmartCodeMdFile> {
        let preferred = dir.join(SMARTCODE_MD);
        if let Some(file) = Self::load_file(&preferred, scope) {
            return Some(file);
        }

        let legacy = dir.join(SMARTCODE_MD);
        Self::load_file(&legacy, scope)
    }

    /// 加载单个提示词文件
    fn load_file(path: &PathBuf, scope: SmartCodeMdScope) -> Option<SmartCodeMdFile> {
        if !path.exists() {
            return None;
        }

        match std::fs::read_to_string(path) {
            Ok(content) => {
                if content.trim().is_empty() {
                    return None;
                }
                tracing::debug!("已加载项目提示词文件: {}", path.display());
                Some(SmartCodeMdFile {
                    path: path.display().to_string(),
                    content,
                    scope,
                })
            }
            Err(e) => {
                tracing::warn!("读取项目提示词文件失败 {}: {}", path.display(), e);
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_smartcode_md_scope_eq() {
        assert_eq!(SmartCodeMdScope::User, SmartCodeMdScope::User);
        assert_ne!(SmartCodeMdScope::User, SmartCodeMdScope::ProjectRoot);
        assert_ne!(SmartCodeMdScope::ProjectRoot, SmartCodeMdScope::Subdirectory);
    }

    #[test]
    fn test_load_file_nonexistent() {
        let path = PathBuf::from("/nonexistent/SMARTCODE.md");
        assert!(SmartCodeMdParser::load_file(&path, SmartCodeMdScope::User).is_none());
    }

    #[test]
    fn test_load_file_empty() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("SMARTCODE.md");
        std::fs::write(&path, "   \n  ").unwrap();
        assert!(SmartCodeMdParser::load_file(&path, SmartCodeMdScope::ProjectRoot).is_none());
    }

    #[test]
    fn test_load_file_with_content() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("SMARTCODE.md");
        std::fs::write(&path, "# Project Rules\nNo emoji").unwrap();
        let file = SmartCodeMdParser::load_file(&path, SmartCodeMdScope::ProjectRoot).unwrap();
        assert!(file.content.contains("No emoji"));
        assert_eq!(file.scope, SmartCodeMdScope::ProjectRoot);
    }

    #[test]
    fn test_discover_finds_smartcode_md_in_cwd() {
        let dir = TempDir::new().unwrap();
        let smartcode_md = dir.path().join("SMARTCODE.md");
        std::fs::write(&smartcode_md, "test content").unwrap();

        let files = SmartCodeMdParser::discover(dir.path());
        let project_files: Vec<_> = files.iter()
            .filter(|f| f.scope == SmartCodeMdScope::ProjectRoot)
            .collect();
        assert!(!project_files.is_empty());
        assert!(project_files[0].content.contains("test content"));
    }

    #[test]
    fn test_discover_empty_dir() {
        let dir = TempDir::new().unwrap();
        let files = SmartCodeMdParser::discover(dir.path());
        // May find user-level SMARTCODE.md, but no project-level
        let project_files: Vec<_> = files.iter()
            .filter(|f| f.scope == SmartCodeMdScope::ProjectRoot || f.scope == SmartCodeMdScope::Subdirectory)
            .collect();
        assert!(project_files.is_empty());
    }

    #[test]
    fn test_discover_parent_dirs() {
        let dir = TempDir::new().unwrap();
        // Create SMARTCODE.md in parent
        let parent_smartcode = dir.path().join("SMARTCODE.md");
        std::fs::write(&parent_smartcode, "parent rules").unwrap();

        // Create subdirectory
        let subdir = dir.path().join("sub");
        std::fs::create_dir_all(&subdir).unwrap();

        let files = SmartCodeMdParser::discover(&subdir);
        // Should find the parent SMARTCODE.md
        let found: Vec<_> = files.iter()
            .filter(|f| f.content.contains("parent rules"))
            .collect();
        assert!(!found.is_empty());
    }

    // ── SmartCodeMdLoader tests ──

    #[test]
    fn test_loader_new_empty() {
        let loader = SmartCodeMdLoader::new();
        assert!(loader.load_all().is_empty());
        assert!(loader.load_nearest().is_none());
        assert!(loader.merge_all().is_empty());
    }

    #[test]
    fn test_loader_add_search_path_and_load() {
        let dir = TempDir::new().unwrap();
        std::fs::write(dir.path().join("SMARTCODE.md"), "loader test").unwrap();

        let mut loader = SmartCodeMdLoader::new();
        loader.add_search_path(dir.path().to_path_buf());
        let files = loader.load_all();
        assert_eq!(files.len(), 1);
        assert!(files[0].content.contains("loader test"));
    }

    #[test]
    fn test_loader_load_nearest() {
        let dir1 = TempDir::new().unwrap();
        let dir2 = TempDir::new().unwrap();
        std::fs::write(dir1.path().join("SMARTCODE.md"), "first").unwrap();
        std::fs::write(dir2.path().join("SMARTCODE.md"), "second").unwrap();

        let mut loader = SmartCodeMdLoader::new();
        loader.add_search_path(dir1.path().to_path_buf());
        loader.add_search_path(dir2.path().to_path_buf());

        let nearest = loader.load_nearest().unwrap();
        assert!(nearest.content.contains("second"), "Should load from last search path");
    }

    #[test]
    fn test_loader_merge_all() {
        let dir1 = TempDir::new().unwrap();
        let dir2 = TempDir::new().unwrap();
        std::fs::write(dir1.path().join("SMARTCODE.md"), "rules A").unwrap();
        std::fs::write(dir2.path().join("SMARTCODE.md"), "rules B").unwrap();

        let mut loader = SmartCodeMdLoader::new();
        loader.add_search_path(dir1.path().to_path_buf());
        loader.add_search_path(dir2.path().to_path_buf());

        let merged = loader.merge_all();
        assert!(merged.contains("rules A"));
        assert!(merged.contains("rules B"));
    }

    #[test]
    fn test_parse_permissions_basic() {
        let content = "\
# Permissions
@allow Bash
@deny Edit *.lock
@allow Read src/**
";
        let perms = SmartCodeMdLoader::parse_permissions(content);
        assert_eq!(perms.len(), 3);
        assert_eq!(perms[0].tool, "Bash");
        assert_eq!(perms[0].action, "allow");
        assert!(perms[0].pattern.is_none());
        assert_eq!(perms[1].tool, "Edit");
        assert_eq!(perms[1].action, "deny");
        assert_eq!(perms[1].pattern, Some("*.lock".to_string()));
        assert_eq!(perms[2].tool, "Read");
        assert_eq!(perms[2].pattern, Some("src/**".to_string()));
    }

    #[test]
    fn test_parse_permissions_ignores_code_blocks() {
        let content = "\
@allow Bash
```
@deny Edit
```
@allow Read
";
        let perms = SmartCodeMdLoader::parse_permissions(content);
        assert_eq!(perms.len(), 2);
        assert_eq!(perms[0].tool, "Bash");
        assert_eq!(perms[1].tool, "Read");
    }

    #[test]
    fn test_extract_model_hints() {
        let content = "\
# Config
@model smartcode-sonnet-4-20250514
Some text
@model gpt-4o
```
@model should-be-ignored
```
";
        let hints = SmartCodeMdLoader::extract_model_hints(content);
        assert_eq!(hints.len(), 2);
        assert_eq!(hints[0], "smartcode-sonnet-4-20250514");
        assert_eq!(hints[1], "gpt-4o");
    }

    #[test]
    fn test_extract_model_hints_empty() {
        let hints = SmartCodeMdLoader::extract_model_hints("no directives here");
        assert!(hints.is_empty());
    }
}
