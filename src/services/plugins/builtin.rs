//! 内置插件定义
//!
//! 提供 SmartCode 内置插件的注册和描述。

/// 内置插件描述
#[derive(Debug, Clone)]
pub struct BuiltinPlugin {
    /// 插件名称
    pub name: String,
    /// 插件描述
    pub description: String,
    /// 插件版本
    pub version: String,
}

impl BuiltinPlugin {
    /// 创建新的内置插件定义
    pub fn new(name: impl Into<String>, description: impl Into<String>, version: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            description: description.into(),
            version: version.into(),
        }
    }
}

impl std::fmt::Display for BuiltinPlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} v{}: {}", self.name, self.version, self.description)
    }
}

/// 获取所有内置插件列表
pub fn builtin_plugins() -> Vec<BuiltinPlugin> {
    vec![
        BuiltinPlugin::new(
            "git-integration",
            "Git 仓库集成，提供 diff、log、blame 等功能",
            "0.1.0",
        ),
        BuiltinPlugin::new(
            "file-watcher",
            "文件变更监听，自动更新上下文",
            "0.1.0",
        ),
        BuiltinPlugin::new(
            "code-search",
            "代码搜索引擎，支持正则和语义搜索",
            "0.1.0",
        ),
        BuiltinPlugin::new(
            "terminal",
            "终端命令执行和输出捕获",
            "0.1.0",
        ),
        BuiltinPlugin::new(
            "notebook",
            "Jupyter Notebook 编辑支持",
            "0.1.0",
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_builtin_plugins_not_empty() {
        let plugins = builtin_plugins();
        assert!(!plugins.is_empty());
    }

    #[test]
    fn test_builtin_plugins_have_names() {
        let plugins = builtin_plugins();
        for plugin in &plugins {
            assert!(!plugin.name.is_empty());
            assert!(!plugin.description.is_empty());
            assert!(!plugin.version.is_empty());
        }
    }

    #[test]
    fn test_builtin_plugin_new() {
        let plugin = BuiltinPlugin::new("test", "A test plugin", "1.0.0");
        assert_eq!(plugin.name, "test");
        assert_eq!(plugin.description, "A test plugin");
        assert_eq!(plugin.version, "1.0.0");
    }

    #[test]
    fn test_builtin_plugin_display() {
        let plugin = BuiltinPlugin::new("test", "A test plugin", "1.0.0");
        let display = plugin.to_string();
        assert!(display.contains("test"));
        assert!(display.contains("1.0.0"));
        assert!(display.contains("A test plugin"));
    }

    #[test]
    fn test_unique_plugin_names() {
        let plugins = builtin_plugins();
        let mut names: Vec<&str> = plugins.iter().map(|p| p.name.as_str()).collect();
        let original_len = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), original_len, "Plugin names must be unique");
    }
}
