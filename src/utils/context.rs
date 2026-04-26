//! Context gathering utilities
//!
//! Collects environmental context (OS, shell, git state, project type)
//! for use in system prompts and session metadata.

use std::path::{Path, PathBuf};

use super::git;

/// Detected project type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectType {
    Rust,
    Node,
    Python,
    Go,
    Java,
    Ruby,
    Cpp,
    Other(String),
}

impl ProjectType {
    pub fn name(&self) -> &str {
        match self {
            Self::Rust => "Rust",
            Self::Node => "Node.js",
            Self::Python => "Python",
            Self::Go => "Go",
            Self::Java => "Java",
            Self::Ruby => "Ruby",
            Self::Cpp => "C/C++",
            Self::Other(s) => s.as_str(),
        }
    }
}

/// Collected context information about the environment.
#[derive(Debug, Clone)]
pub struct ContextInfo {
    pub cwd: String,
    pub os: String,
    pub shell: String,
    pub git_branch: Option<String>,
    pub git_root: Option<String>,
    pub is_ci: bool,
    pub terminal_width: usize,
    pub date: String,
    pub model: String,
}

/// Gather context from the current environment.
pub fn gather_context(cwd: &str, model: &str) -> ContextInfo {
    let os = std::env::consts::OS.to_string();
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "unknown".to_string());
    let git_branch = git::git_branch(cwd);
    let git_root = git::git_root(cwd);
    let is_ci = std::env::var("CI").is_ok()
        || std::env::var("GITHUB_ACTIONS").is_ok()
        || std::env::var("JENKINS_URL").is_ok()
        || std::env::var("GITLAB_CI").is_ok();
    let terminal_width = terminal_width();
    let date = chrono::Local::now().format("%Y-%m-%d").to_string();

    ContextInfo {
        cwd: cwd.to_string(),
        os,
        shell,
        git_branch,
        git_root,
        is_ci,
        terminal_width,
        date,
        model: model.to_string(),
    }
}

/// Format context info into a string suitable for a system prompt.
pub fn format_context_prompt(info: &ContextInfo) -> String {
    let mut lines = Vec::new();
    lines.push(format!("Working directory: {}", info.cwd));
    lines.push(format!("OS: {}", info.os));
    lines.push(format!("Shell: {}", info.shell));
    lines.push(format!("Date: {}", info.date));
    lines.push(format!("Model: {}", info.model));

    if let Some(ref branch) = info.git_branch {
        lines.push(format!("Git branch: {}", branch));
    }
    if let Some(ref root) = info.git_root {
        lines.push(format!("Git root: {}", root));
    }
    if info.is_ci {
        lines.push("Environment: CI".to_string());
    }

    lines.join("\n")
}

/// Detect project types present in the given directory.
pub fn detect_project_type(cwd: &str) -> Vec<ProjectType> {
    let path = Path::new(cwd);
    let mut types = Vec::new();

    let checks: &[(&str, ProjectType)] = &[
        ("Cargo.toml", ProjectType::Rust),
        ("package.json", ProjectType::Node),
        ("pyproject.toml", ProjectType::Python),
        ("setup.py", ProjectType::Python),
        ("requirements.txt", ProjectType::Python),
        ("go.mod", ProjectType::Go),
        ("pom.xml", ProjectType::Java),
        ("build.gradle", ProjectType::Java),
        ("Gemfile", ProjectType::Ruby),
        ("CMakeLists.txt", ProjectType::Cpp),
        ("Makefile", ProjectType::Cpp),
    ];

    for (file, project_type) in checks {
        if path.join(file).exists() && !types.contains(project_type) {
            types.push(project_type.clone());
        }
    }

    types
}

/// Find a README file in the given directory.
pub fn find_readme(cwd: &str) -> Option<PathBuf> {
    let path = Path::new(cwd);
    let candidates = [
        "README.md",
        "README.txt",
        "README",
        "readme.md",
        "Readme.md",
    ];
    for name in &candidates {
        let p = path.join(name);
        if p.exists() {
            return Some(p);
        }
    }
    None
}

/// Find config files (SMARTCODE.md,.smartcode/, .smartcode.toml, etc.) in the given directory.
pub fn find_config_files(cwd: &str) -> Vec<PathBuf> {
    let path = Path::new(cwd);
    let candidates = [
        "SMARTCODE.md",
        ".smartcode",
        ".smartcode.toml",
        ".smartcode.json",
        ".editorconfig",
        ".prettierrc",
        ".eslintrc.json",
        "rustfmt.toml",
        ".rustfmt.toml",
    ];

    let mut found = Vec::new();
    for name in &candidates {
        let p = path.join(name);
        if p.exists() {
            found.push(p);
        }
    }
    found
}

/// Get terminal width, defaulting to 80 if it cannot be detected.
fn terminal_width() -> usize {
    crossterm::terminal::size()
        .map(|(w, _)| w as usize)
        .unwrap_or(80)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_gather_context() {
        let info = gather_context("/tmp", "test-model");
        assert_eq!(info.cwd, "/tmp");
        assert_eq!(info.model, "test-model");
        assert!(!info.os.is_empty());
    }

    #[test]
    fn test_format_context_prompt() {
        let info = ContextInfo {
            cwd: "/home/user".to_string(),
            os: "linux".to_string(),
            shell: "/bin/bash".to_string(),
            git_branch: Some("main".to_string()),
            git_root: Some("/home/user/project".to_string()),
            is_ci: false,
            terminal_width: 120,
            date: "2025-01-01".to_string(),
            model: "smartcode-4".to_string(),
        };
        let prompt = format_context_prompt(&info);
        assert!(prompt.contains("Working directory: /home/user"));
        assert!(prompt.contains("Git branch: main"));
        assert!(prompt.contains("Model: smartcode-4"));
        assert!(!prompt.contains("CI"));
    }

    #[test]
    fn test_format_context_prompt_ci() {
        let info = ContextInfo {
            cwd: "/tmp".to_string(),
            os: "linux".to_string(),
            shell: "/bin/sh".to_string(),
            git_branch: None,
            git_root: None,
            is_ci: true,
            terminal_width: 80,
            date: "2025-06-01".to_string(),
            model: "gpt-4".to_string(),
        };
        let prompt = format_context_prompt(&info);
        assert!(prompt.contains("Environment: CI"));
    }

    #[test]
    fn test_detect_project_type_rust() {
        let dir = TempDir::new().unwrap();
        std::fs::write(dir.path().join("Cargo.toml"), "[package]").unwrap();
        let types = detect_project_type(dir.path().to_str().unwrap());
        assert!(types.contains(&ProjectType::Rust));
    }

    #[test]
    fn test_detect_project_type_empty() {
        let dir = TempDir::new().unwrap();
        let types = detect_project_type(dir.path().to_str().unwrap());
        assert!(types.is_empty());
    }

    #[test]
    fn test_find_readme() {
        let dir = TempDir::new().unwrap();
        std::fs::write(dir.path().join("README.md"), "# Hello").unwrap();
        let readme = find_readme(dir.path().to_str().unwrap());
        assert!(readme.is_some());
    }

    #[test]
    fn test_find_readme_none() {
        let dir = TempDir::new().unwrap();
        assert!(find_readme(dir.path().to_str().unwrap()).is_none());
    }

    #[test]
    fn test_find_config_files() {
        let dir = TempDir::new().unwrap();
        std::fs::write(dir.path().join("SMARTCODE.md"), "").unwrap();
        std::fs::write(dir.path().join(".editorconfig"), "").unwrap();
        let configs = find_config_files(dir.path().to_str().unwrap());
        assert_eq!(configs.len(), 2);
    }

    #[test]
    fn test_project_type_name() {
        assert_eq!(ProjectType::Rust.name(), "Rust");
        assert_eq!(ProjectType::Node.name(), "Node.js");
        assert_eq!(ProjectType::Other("Zig".into()).name(), "Zig");
    }
}
