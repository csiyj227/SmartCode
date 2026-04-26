//! 自定义样式加载器
//!
//! 从配置目录加载用户自定义的输出样式，
//! 并与内置样式合并。

use std::path::Path;

use super::{CodeBlockStyle, OutputStyleConfig, StyleTemplate};

/// 从目录加载自定义样式
///
/// 扫描指定目录下的 `.toml` 文件，将每个文件解析为一个样式配置。
/// 解析失败的文件会被跳过并记录警告。
pub fn load_custom_styles(dir: &Path) -> Vec<OutputStyleConfig> {
    let mut styles = Vec::new();

    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => {
            tracing::debug!("无法读取样式目录 {:?}: {}", dir, e);
            return styles;
        }
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("toml") {
            continue;
        }

        match load_style_from_file(&path) {
            Ok(style) => {
                tracing::debug!("加载自定义样式: {}", style.name);
                styles.push(style);
            }
            Err(e) => {
                tracing::warn!("加载样式文件 {:?} 失败: {}", path, e);
            }
        }
    }

    styles
}

/// 从 TOML 文件加载单个样式
fn load_style_from_file(path: &Path) -> anyhow::Result<OutputStyleConfig> {
    let content = std::fs::read_to_string(path)?;
    let table: toml::Table = content.parse()?;

    let name = table
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or_else(|| {
            path.file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("unnamed")
        })
        .to_string();

    let text_prefix = table
        .get("text_prefix")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let tool_prefix = table
        .get("tool_prefix")
        .and_then(|v| v.as_str())
        .unwrap_or(">> ")
        .to_string();

    let error_prefix = table
        .get("error_prefix")
        .and_then(|v| v.as_str())
        .unwrap_or("ERROR: ")
        .to_string();

    let show_cost = table
        .get("show_cost")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

    let show_tokens = table
        .get("show_tokens")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let code_block_style = match table
        .get("code_block_style")
        .and_then(|v| v.as_str())
    {
        Some("raw") => CodeBlockStyle::Raw,
        Some("numbered") => CodeBlockStyle::Numbered,
        _ => CodeBlockStyle::Highlighted,
    };

    Ok(OutputStyleConfig {
        name,
        template: StyleTemplate {
            text_prefix,
            tool_prefix,
            error_prefix,
            show_cost,
            show_tokens,
            code_block_style,
        },
    })
}

/// 合并内置和自定义样式
///
/// 自定义样式会覆盖同名的内置样式。
pub fn merge_styles(
    builtin: Vec<OutputStyleConfig>,
    custom: Vec<OutputStyleConfig>,
) -> Vec<OutputStyleConfig> {
    let mut result = builtin;

    for custom_style in custom {
        if let Some(pos) = result.iter().position(|s| s.name == custom_style.name) {
            // 自定义样式覆盖同名内置样式
            result[pos] = custom_style;
        } else {
            result.push(custom_style);
        }
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试从不存在的目录加载返回空列表
    #[test]
    fn test_load_from_nonexistent_dir() {
        let styles = load_custom_styles(Path::new("/nonexistent/path"));
        assert!(styles.is_empty());
    }

    /// 测试合并样式：自定义覆盖同名内置
    #[test]
    fn test_merge_styles_override() {
        let builtin = vec![OutputStyleConfig::new("default", StyleTemplate::default())];
        let custom = vec![OutputStyleConfig::new("default", StyleTemplate::minimal())];

        let merged = merge_styles(builtin, custom);
        assert_eq!(merged.len(), 1);
        assert!(!merged[0].template.show_cost); // minimal 不显示费用
    }

    /// 测试合并样式：新增自定义样式
    #[test]
    fn test_merge_styles_append() {
        let builtin = vec![OutputStyleConfig::new("default", StyleTemplate::default())];
        let custom = vec![OutputStyleConfig::new("custom1", StyleTemplate::verbose())];

        let merged = merge_styles(builtin, custom);
        assert_eq!(merged.len(), 2);
    }

    /// 测试合并空列表
    #[test]
    fn test_merge_styles_empty_custom() {
        let builtin = super::super::builtin_styles();
        let custom = vec![];

        let merged = merge_styles(builtin.clone(), custom);
        assert_eq!(merged.len(), builtin.len());
    }
}
