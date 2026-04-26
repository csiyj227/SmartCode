//! Path manipulation utilities.

use std::path::{Path, PathBuf, Component};

/// Normalize a path: resolve `.` and `..` components without touching the filesystem.
pub fn normalize_path(path: &str) -> String {
    let p = Path::new(path);
    let mut components = Vec::new();
    let mut is_absolute = false;

    for component in p.components() {
        match component {
            Component::RootDir => {
                is_absolute = true;
                components.clear();
            }
            Component::Prefix(prefix) => {
                components.clear();
                components.push(prefix.as_os_str().to_string_lossy().to_string());
            }
            Component::CurDir => {}
            Component::ParentDir => {
                if !components.is_empty() {
                    components.pop();
                }
            }
            Component::Normal(s) => {
                components.push(s.to_string_lossy().to_string());
            }
        }
    }

    let joined = components.join("/");
    if is_absolute {
        format!("/{}", joined)
    } else if joined.is_empty() {
        ".".to_string()
    } else {
        joined
    }
}

/// Compute a relative path from `from` to `to`.
pub fn relative_path(from: &str, to: &str) -> String {
    let from_p = PathBuf::from(normalize_path(from));
    let to_p = PathBuf::from(normalize_path(to));

    let from_components: Vec<_> = from_p.components().collect();
    let to_components: Vec<_> = to_p.components().collect();

    let common = from_components
        .iter()
        .zip(to_components.iter())
        .take_while(|(a, b)| a == b)
        .count();

    let ups = from_components.len() - common;
    let mut result = PathBuf::new();
    for _ in 0..ups {
        result.push("..");
    }
    for comp in &to_components[common..] {
        result.push(comp.as_os_str());
    }
    if result.as_os_str().is_empty() {
        ".".to_string()
    } else {
        result.to_string_lossy().to_string()
    }
}

/// Check if `child` is inside `parent` directory.
pub fn is_inside(parent: &str, child: &str) -> bool {
    let parent_norm = normalize_path(parent);
    let child_norm = normalize_path(child);
    if child_norm == parent_norm {
        return true;
    }
    child_norm.starts_with(&format!("{}/", parent_norm))
}

/// Walk up from `start` looking for project root markers (.git, Cargo.toml, package.json, etc.).
pub fn find_project_root(start: &str) -> Option<String> {
    let markers = [".git", "Cargo.toml", "package.json", "pyproject.toml", "go.mod", ".hg", "Makefile"];
    let mut current = PathBuf::from(start);
    loop {
        for marker in &markers {
            if current.join(marker).exists() {
                return Some(current.to_string_lossy().to_string());
            }
        }
        if !current.pop() {
            return None;
        }
    }
}

/// Simple glob expansion using the `glob` crate.
pub fn expand_glob(pattern: &str) -> Vec<String> {
    match glob::glob(pattern) {
        Ok(paths) => paths
            .filter_map(|p| p.ok())
            .map(|p| p.to_string_lossy().to_string())
            .collect(),
        Err(_) => Vec::new(),
    }
}

/// Sanitize a string for use as a filename (remove/replace unsafe characters).
pub fn safe_filename(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect::<String>()
        .trim_matches('.')
        .to_string()
}

/// Cross-platform temp directory.
pub fn temp_dir() -> PathBuf {
    std::env::temp_dir()
}

/// User home directory.
pub fn home_dir() -> Option<PathBuf> {
    dirs::home_dir()
}

/// XDG/platform config directory.
pub fn config_dir() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| {
        let mut p = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        p.push(".config");
        p
    })
}

/// XDG/platform data directory.
pub fn data_dir() -> PathBuf {
    dirs::data_dir().unwrap_or_else(|| {
        let mut p = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        p.push(".local/share");
        p
    })
}

/// Check if a path component is hidden (starts with `.`).
pub fn is_hidden(path: &str) -> bool {
    Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.starts_with('.'))
        .unwrap_or(false)
}

/// Get the file extension from a path.
pub fn file_extension(path: &str) -> Option<&str> {
    Path::new(path).extension().and_then(|e| e.to_str())
}

/// Basic MIME type mapping from file extension.
pub fn mime_type_from_extension(ext: &str) -> &str {
    match ext.to_lowercase().as_str() {
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "js" | "mjs" => "application/javascript",
        "json" => "application/json",
        "xml" => "application/xml",
        "txt" => "text/plain",
        "md" | "markdown" => "text/markdown",
        "csv" => "text/csv",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "webp" => "image/webp",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "gz" | "gzip" => "application/gzip",
        "tar" => "application/x-tar",
        "rs" => "text/x-rust",
        "py" => "text/x-python",
        "ts" | "tsx" => "text/typescript",
        "toml" => "application/toml",
        "yaml" | "yml" => "application/x-yaml",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_path() {
        assert_eq!(normalize_path("/a/b/../c"), "/a/c");
        assert_eq!(normalize_path("/a/./b/c"), "/a/b/c");
        assert_eq!(normalize_path("a/b/../c"), "a/c");
    }

    #[test]
    fn test_relative_path() {
        assert_eq!(relative_path("/a/b", "/a/b/c/d"), "c/d");
        assert_eq!(relative_path("/a/b/c", "/a/d"), "../../d");
    }

    #[test]
    fn test_is_inside() {
        assert!(is_inside("/a/b", "/a/b/c"));
        assert!(is_inside("/a/b", "/a/b"));
        assert!(!is_inside("/a/b", "/a/c"));
        assert!(!is_inside("/a/b", "/a/bc"));
    }

    #[test]
    fn test_safe_filename() {
        assert_eq!(safe_filename("hello world.txt"), "hello world.txt");
        assert_eq!(safe_filename("a/b:c*d"), "a_b_c_d");
        assert_eq!(safe_filename("..hidden"), "hidden");
    }

    #[test]
    fn test_is_hidden() {
        assert!(is_hidden(".gitignore"));
        assert!(is_hidden("/path/to/.hidden"));
        assert!(!is_hidden("visible.txt"));
    }

    #[test]
    fn test_file_extension() {
        assert_eq!(file_extension("test.rs"), Some("rs"));
        assert_eq!(file_extension("noext"), None);
    }

    #[test]
    fn test_mime_type_from_extension() {
        assert_eq!(mime_type_from_extension("json"), "application/json");
        assert_eq!(mime_type_from_extension("rs"), "text/x-rust");
        assert_eq!(mime_type_from_extension("xyz"), "application/octet-stream");
    }

    #[test]
    fn test_config_dir_exists() {
        let d = config_dir();
        assert!(!d.to_string_lossy().is_empty());
    }

    #[test]
    fn test_data_dir_exists() {
        let d = data_dir();
        assert!(!d.to_string_lossy().is_empty());
    }

    #[test]
    fn test_temp_dir_exists() {
        let d = temp_dir();
        assert!(d.exists());
    }
}
