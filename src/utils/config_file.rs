//! Configuration file loading and saving
//!
//! Supports TOML, JSON, and YAML frontmatter parsing, plus multi-file merging.

use std::path::{Path, PathBuf};
use std::fs;

/// Load and deserialize a TOML file.
pub fn load_toml<T: serde::de::DeserializeOwned>(path: &Path) -> anyhow::Result<T> {
    let content = fs::read_to_string(path)
        .map_err(|e| anyhow::anyhow!("Failed to read {}: {}", path.display(), e))?;
    let value: T = toml::from_str(&content)
        .map_err(|e| anyhow::anyhow!("Failed to parse TOML {}: {}", path.display(), e))?;
    Ok(value)
}

/// Serialize and save a value as TOML.
pub fn save_toml<T: serde::Serialize>(path: &Path, value: &T) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let content = toml::to_string_pretty(value)
        .map_err(|e| anyhow::anyhow!("Failed to serialize TOML: {}", e))?;
    fs::write(path, content)?;
    Ok(())
}

/// Load and deserialize a JSON file.
pub fn load_json<T: serde::de::DeserializeOwned>(path: &Path) -> anyhow::Result<T> {
    let content = fs::read_to_string(path)
        .map_err(|e| anyhow::anyhow!("Failed to read {}: {}", path.display(), e))?;
    let value: T = serde_json::from_str(&content)
        .map_err(|e| anyhow::anyhow!("Failed to parse JSON {}: {}", path.display(), e))?;
    Ok(value)
}

/// Serialize and save a value as pretty JSON.
pub fn save_json<T: serde::Serialize>(path: &Path, value: &T) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let content = serde_json::to_string_pretty(value)?;
    fs::write(path, content)?;
    Ok(())
}

/// Parse YAML frontmatter delimited by `---` from a string.
///
/// Returns `(frontmatter_value, body)` if frontmatter is found, or `None`.
///
/// Example input:
/// ```text
/// ---
/// title: Hello
/// ---
/// Body content here.
/// ```
pub fn load_yaml_frontmatter(content: &str) -> Option<(serde_json::Value, String)> {
    let trimmed = content.trim_start();
    if !trimmed.starts_with("---") {
        return None;
    }

    // Find the closing ---
    let after_first = &trimmed[3..];
    let end_pos = after_first.find("\n---")?;
    let yaml_str = &after_first[..end_pos].trim();

    // Body starts after the closing ---
    let rest = &after_first[end_pos + 4..];
    let body = rest.strip_prefix('\n').unwrap_or(rest).to_string();

    // Parse YAML as JSON value using serde_json
    // We do a simple key: value parse since we don't have a yaml crate
    let mut map = serde_json::Map::new();
    for line in yaml_str.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, val)) = line.split_once(':') {
            let key = key.trim().to_string();
            let val = val.trim();
            // Try to parse as number or bool, otherwise string
            if val == "true" {
                map.insert(key, serde_json::Value::Bool(true));
            } else if val == "false" {
                map.insert(key, serde_json::Value::Bool(false));
            } else if let Ok(n) = val.parse::<i64>() {
                map.insert(key, serde_json::Value::Number(n.into()));
            } else if let Ok(f) = val.parse::<f64>() {
                if let Some(n) = serde_json::Number::from_f64(f) {
                    map.insert(key, serde_json::Value::Number(n));
                } else {
                    map.insert(key, serde_json::Value::String(val.to_string()));
                }
            } else {
                map.insert(key, serde_json::Value::String(val.to_string()));
            }
        }
    }

    Some((serde_json::Value::Object(map), body))
}

/// Merge multiple JSON config files. Later files override earlier ones.
/// Non-JSON files are skipped. Objects are merged recursively; other types
/// are replaced.
pub fn merge_config_files(paths: &[PathBuf]) -> serde_json::Value {
    let mut merged = serde_json::Value::Object(serde_json::Map::new());

    for path in paths {
        let content = match fs::read_to_string(path) {
            Ok(c) => c,
            Err(_) => continue,
        };
        let value: serde_json::Value = match serde_json::from_str(&content) {
            Ok(v) => v,
            Err(_) => continue,
        };
        merge_values(&mut merged, value);
    }

    merged
}

/// Recursively merge `source` into `target`.
fn merge_values(target: &mut serde_json::Value, source: serde_json::Value) {
    match (target, source) {
        (serde_json::Value::Object(ref mut t), serde_json::Value::Object(s)) => {
            for (key, value) in s {
                let entry = t.entry(key).or_insert(serde_json::Value::Null);
                merge_values(entry, value);
            }
        }
        (target, source) => {
            *target = source;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};
    use tempfile::TempDir;

    #[derive(Debug, Serialize, Deserialize, PartialEq)]
    struct TestConfig {
        name: String,
        value: i32,
    }

    #[test]
    fn test_toml_roundtrip() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("test.toml");
        let config = TestConfig {
            name: "hello".into(),
            value: 42,
        };
        save_toml(&path, &config).unwrap();
        let loaded: TestConfig = load_toml(&path).unwrap();
        assert_eq!(loaded, config);
    }

    #[test]
    fn test_json_roundtrip() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("test.json");
        let config = TestConfig {
            name: "world".into(),
            value: 99,
        };
        save_json(&path, &config).unwrap();
        let loaded: TestConfig = load_json(&path).unwrap();
        assert_eq!(loaded, config);
    }

    #[test]
    fn test_load_toml_not_found() {
        let result: anyhow::Result<TestConfig> = load_toml(Path::new("/tmp/no-such-file.toml"));
        assert!(result.is_err());
    }

    #[test]
    fn test_load_json_not_found() {
        let result: anyhow::Result<TestConfig> = load_json(Path::new("/tmp/no-such-file.json"));
        assert!(result.is_err());
    }

    #[test]
    fn test_yaml_frontmatter() {
        let content = "---\ntitle: Hello\ncount: 5\nenabled: true\n---\nBody text here.";
        let (fm, body) = load_yaml_frontmatter(content).unwrap();
        assert_eq!(fm["title"], "Hello");
        assert_eq!(fm["count"], 5);
        assert_eq!(fm["enabled"], true);
        assert_eq!(body, "Body text here.");
    }

    #[test]
    fn test_yaml_frontmatter_none() {
        let content = "No frontmatter here.";
        assert!(load_yaml_frontmatter(content).is_none());
    }

    #[test]
    fn test_merge_config_files() {
        let dir = TempDir::new().unwrap();
        let p1 = dir.path().join("a.json");
        let p2 = dir.path().join("b.json");
        fs::write(&p1, r#"{"x": 1, "y": 2}"#).unwrap();
        fs::write(&p2, r#"{"y": 99, "z": 3}"#).unwrap();

        let merged = merge_config_files(&[p1, p2]);
        assert_eq!(merged["x"], 1);
        assert_eq!(merged["y"], 99); // overridden
        assert_eq!(merged["z"], 3);
    }

    #[test]
    fn test_merge_config_files_nested() {
        let dir = TempDir::new().unwrap();
        let p1 = dir.path().join("a.json");
        let p2 = dir.path().join("b.json");
        fs::write(&p1, r#"{"a": {"b": 1, "c": 2}}"#).unwrap();
        fs::write(&p2, r#"{"a": {"c": 99, "d": 3}}"#).unwrap();

        let merged = merge_config_files(&[p1, p2]);
        assert_eq!(merged["a"]["b"], 1);
        assert_eq!(merged["a"]["c"], 99);
        assert_eq!(merged["a"]["d"], 3);
    }
}
