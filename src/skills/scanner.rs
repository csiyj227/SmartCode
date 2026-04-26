use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Source origin of a discovered skill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkillSource {
    /// Built into the binary.
    Builtin,
    /// Found in the project-local `.smart-code/skills/` or `.smartcode/skills/`.
    ProjectLocal,
    /// Found in the user-global `~/.config/smart-code/skills/`.
    UserGlobal,
    /// Provided by a named plugin.
    Plugin(String),
    /// Any other custom source.
    Custom(String),
}

/// A skill discovered during a filesystem scan.
#[derive(Debug, Clone)]
pub struct DiscoveredSkill {
    pub name: String,
    pub path: PathBuf,
    pub source: SkillSource,
    pub description: Option<String>,
    pub version: Option<String>,
}

/// An error encountered while scanning a particular path.
#[derive(Debug, Clone)]
pub struct ScanError {
    pub path: PathBuf,
    pub error: String,
}

/// Results of a full scan across all search paths.
#[derive(Debug)]
pub struct ScanResult {
    pub skills_found: Vec<DiscoveredSkill>,
    pub errors: Vec<ScanError>,
    pub scan_duration: Duration,
}

/// Scans directories for skill definition files.
pub struct SkillScanner {
    search_paths: Vec<PathBuf>,
    file_pattern: String,
    recursive: bool,
}

impl SkillScanner {
    /// Create a new scanner with default settings.
    pub fn new() -> Self {
        Self {
            search_paths: Self::default_search_paths(),
            file_pattern: "*.skill.md".to_string(),
            recursive: true,
        }
    }

    /// Add a directory to the list of paths to scan.
    pub fn add_search_path(&mut self, path: PathBuf) -> &mut Self {
        self.search_paths.push(path);
        self
    }

    /// Override the glob pattern used to match skill files.
    pub fn set_pattern(&mut self, pattern: &str) -> &mut Self {
        self.file_pattern = pattern.to_string();
        self
    }

    /// Enable or disable recursive directory traversal.
    pub fn set_recursive(&mut self, recursive: bool) -> &mut Self {
        self.recursive = recursive;
        self
    }

    /// Scan all configured search paths and return aggregated results.
    pub async fn scan(&self) -> ScanResult {
        let start = Instant::now();
        let mut skills_found = Vec::new();
        let mut errors = Vec::new();

        for dir in &self.search_paths {
            if !dir.exists() {
                continue;
            }
            let results = self.scan_directory(dir).await;
            for result in results {
                match result {
                    Ok(skill) => skills_found.push(skill),
                    Err(e) => errors.push(e),
                }
            }
        }

        ScanResult {
            skills_found,
            errors,
            scan_duration: start.elapsed(),
        }
    }

    /// Scan a single directory for skill files.
    pub async fn scan_directory(&self, dir: &Path) -> Vec<Result<DiscoveredSkill, ScanError>> {
        let mut results = Vec::new();

        let entries = match Self::collect_entries(dir, self.recursive).await {
            Ok(entries) => entries,
            Err(e) => {
                results.push(Err(ScanError {
                    path: dir.to_path_buf(),
                    error: e,
                }));
                return results;
            }
        };

        for entry_path in entries {
            if !Self::matches_pattern(&entry_path, &self.file_pattern) {
                continue;
            }
            match tokio::fs::read_to_string(&entry_path).await {
                Ok(content) => {
                    results.push(Self::parse_skill_file(&entry_path, &content));
                }
                Err(e) => {
                    results.push(Err(ScanError {
                        path: entry_path,
                        error: format!("Failed to read file: {}", e),
                    }));
                }
            }
        }

        results
    }

    /// Parse a skill file's markdown frontmatter to extract metadata.
    pub fn parse_skill_file(path: &Path, content: &str) -> Result<DiscoveredSkill, ScanError> {
        let trimmed = content.trim_start();

        if !trimmed.starts_with("---") {
            return Err(ScanError {
                path: path.to_path_buf(),
                error: "Missing frontmatter delimiter (---)".to_string(),
            });
        }

        let after_first = &trimmed[3..];
        let end = match after_first.find("---") {
            Some(idx) => idx,
            None => {
                return Err(ScanError {
                    path: path.to_path_buf(),
                    error: "Missing closing frontmatter delimiter (---)".to_string(),
                });
            }
        };

        let frontmatter = &after_first[..end];

        let name = Self::extract_field(frontmatter, "name").ok_or_else(|| ScanError {
            path: path.to_path_buf(),
            error: "Missing required 'name' field in frontmatter".to_string(),
        })?;

        let description = Self::extract_field(frontmatter, "description");
        let version = Self::extract_field(frontmatter, "version");

        let source = Self::infer_source(path);

        Ok(DiscoveredSkill {
            name,
            path: path.to_path_buf(),
            source,
            description,
            version,
        })
    }

    /// Returns default search paths for skill discovery.
    pub fn default_search_paths() -> Vec<PathBuf> {
        let mut paths = Vec::new();

        if let Some(config_dir) = dirs::config_dir() {
            paths.push(config_dir.join("smart-code").join("skills"));
        }

        paths.push(PathBuf::from(".smartcode").join("skills"));
        paths.push(PathBuf::from(".smart-code").join("skills"));

        paths
    }

    // ── Private helpers ──────────────────────────────────

    fn extract_field(frontmatter: &str, field: &str) -> Option<String> {
        let prefix = format!("{}:", field);
        for line in frontmatter.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with(&prefix) {
                let value = trimmed[prefix.len()..].trim();
                if !value.is_empty() {
                    return Some(value.to_string());
                }
            }
        }
        None
    }

    fn infer_source(path: &Path) -> SkillSource {
        let path_str = path.to_string_lossy();
        if path_str.contains(".config/smart-code/skills")
            || path_str.contains(".config\\smart-code\\skills")
        {
            SkillSource::UserGlobal
        } else if path_str.contains(".smart-code/skills")
            || path_str.contains(".smartcode/skills")
            || path_str.contains(".smart-code\\skills")
            || path_str.contains(".smartcode\\skills")
        {
            SkillSource::ProjectLocal
        } else {
            SkillSource::Custom("unknown".to_string())
        }
    }

    fn matches_pattern(path: &Path, pattern: &str) -> bool {
        let file_name = match path.file_name().and_then(|n| n.to_str()) {
            Some(n) => n,
            None => return false,
        };

        // Simple glob: *.skill.md -> ends with .skill.md
        if let Some(suffix) = pattern.strip_prefix('*') {
            return file_name.ends_with(suffix);
        }

        file_name == pattern
    }

    async fn collect_entries(dir: &Path, recursive: bool) -> Result<Vec<PathBuf>, String> {
        let mut files = Vec::new();
        let mut dirs_to_visit = vec![dir.to_path_buf()];

        while let Some(current) = dirs_to_visit.pop() {
            let mut read_dir = tokio::fs::read_dir(&current)
                .await
                .map_err(|e| format!("Failed to read directory {}: {}", current.display(), e))?;

            while let Ok(Some(entry)) = read_dir.next_entry().await {
                let path = entry.path();
                if path.is_dir() && recursive {
                    dirs_to_visit.push(path);
                } else if path.is_file() {
                    files.push(path);
                }
            }
        }

        Ok(files)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_scanner_new_defaults() {
        let scanner = SkillScanner::new();
        assert_eq!(scanner.file_pattern, "*.skill.md");
        assert!(scanner.recursive);
        assert!(!scanner.search_paths.is_empty());
    }

    #[test]
    fn test_add_search_path() {
        let mut scanner = SkillScanner::new();
        let initial_len = scanner.search_paths.len();
        scanner.add_search_path(PathBuf::from("/tmp/test-skills"));
        assert_eq!(scanner.search_paths.len(), initial_len + 1);
    }

    #[test]
    fn test_set_pattern() {
        let mut scanner = SkillScanner::new();
        scanner.set_pattern("*.md");
        assert_eq!(scanner.file_pattern, "*.md");
    }

    #[test]
    fn test_set_recursive() {
        let mut scanner = SkillScanner::new();
        scanner.set_recursive(false);
        assert!(!scanner.recursive);
    }

    #[test]
    fn test_parse_skill_file_valid() {
        let content = "---\nname: test-skill\ndescription: A test skill\nversion: 1.0.0\n---\n\nBody text.";
        let path = PathBuf::from("/project/.smart-code/skills/test.skill.md");
        let result = SkillScanner::parse_skill_file(&path, content);
        assert!(result.is_ok());
        let skill = result.unwrap();
        assert_eq!(skill.name, "test-skill");
        assert_eq!(skill.description, Some("A test skill".to_string()));
        assert_eq!(skill.version, Some("1.0.0".to_string()));
        assert_eq!(skill.source, SkillSource::ProjectLocal);
    }

    #[test]
    fn test_parse_skill_file_missing_name() {
        let content = "---\ndescription: No name field\n---\n\nBody.";
        let path = PathBuf::from("/tmp/bad.skill.md");
        let result = SkillScanner::parse_skill_file(&path, content);
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(err.error.contains("name"));
    }

    #[test]
    fn test_parse_skill_file_no_frontmatter() {
        let content = "Just plain text, no frontmatter.";
        let path = PathBuf::from("/tmp/plain.skill.md");
        let result = SkillScanner::parse_skill_file(&path, content);
        assert!(result.is_err());
    }

    #[test]
    fn test_infer_source_user_global() {
        let path = PathBuf::from("/home/user/.config/smart-code/skills/my.skill.md");
        assert_eq!(SkillScanner::infer_source(&path), SkillSource::UserGlobal);
    }

    #[test]
    fn test_infer_source_project_local() {
        let p1 = PathBuf::from("/project/.smart-code/skills/local.skill.md");
        assert_eq!(SkillScanner::infer_source(&p1), SkillSource::ProjectLocal);
        let p2 = PathBuf::from("/project/.smartcode/skills/local.skill.md");
        assert_eq!(SkillScanner::infer_source(&p2), SkillSource::ProjectLocal);
    }

    #[test]
    fn test_matches_pattern() {
        assert!(SkillScanner::matches_pattern(
            Path::new("/a/b/test.skill.md"),
            "*.skill.md"
        ));
        assert!(!SkillScanner::matches_pattern(
            Path::new("/a/b/test.md"),
            "*.skill.md"
        ));
        assert!(SkillScanner::matches_pattern(
            Path::new("/a/b/exact.md"),
            "exact.md"
        ));
    }

    #[test]
    fn test_default_search_paths_contains_expected() {
        let paths = SkillScanner::default_search_paths();
        let path_strs: Vec<String> = paths.iter().map(|p| p.to_string_lossy().to_string()).collect();
        assert!(path_strs.iter().any(|p| p.contains(".smartcode/skills") || p.contains(".smartcode\\skills")));
        assert!(path_strs.iter().any(|p| p.contains(".smart-code/skills") || p.contains(".smart-code\\skills")));
    }

    #[tokio::test]
    async fn test_scan_nonexistent_directory() {
        let mut scanner = SkillScanner::new();
        scanner.search_paths = vec![PathBuf::from("/nonexistent/path/skills")];
        let result = scanner.scan().await;
        assert!(result.skills_found.is_empty());
        assert!(result.errors.is_empty()); // nonexistent paths are silently skipped
    }
}
