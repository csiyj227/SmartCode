//! 配置文件路径常量
//!
//! 项目配置目录、文件名及路径构建函数。

use std::path::PathBuf;

/// 项目级提示词文件（新主文件名）
pub const SMARTCODE_MD: &str = "SMARTCODE.md";
/// 项目级本地提示词文件（不提交到 git）
pub const SMARTCODE_LOCAL_MD: &str = "SMARTCODE.local.md";
/// 配置目录名
pub const CONFIG_DIR_NAME: &str = ".smartcode";
/// 设置文件
pub const SETTINGS_FILE: &str = "settings.json";
/// 本地设置文件（不提交到 git）
pub const SETTINGS_LOCAL_FILE: &str = "settings.local.json";
/// 记忆存储目录
pub const MEMORY_DIR: &str = "memory";
/// 记忆索引文件
pub const MEMORY_INDEX: &str = "MEMORY.md";
/// 计划文件目录
pub const PLANS_DIR: &str = "plans";
/// 技能目录
pub const SKILLS_DIR: &str = "skills";
/// 插件目录
pub const PLUGINS_DIR: &str = "plugins";
/// 会话存储目录
pub const SESSIONS_DIR: &str = "sessions";
/// Worktree 目录
pub const WORKTREES_DIR: &str = "worktrees";
/// 定时任务文件
pub const SCHEDULED_TASKS_FILE: &str = "scheduled_tasks.json";
/// 输出样式目录
pub const OUTPUT_STYLES_DIR: &str = "output-styles";
/// 钩子配置文件
pub const HOOKS_FILE: &str = "hooks.json";

/// 获取用户级配置目录路径
///
/// 使用系统标准配置路径：
/// - macOS: ~/Library/Application Support/smartcode
/// - Linux: ~/.config/smartcode
/// - Windows: C:\Users\<user>\AppData\Roaming\smartcode
pub fn user_config_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| {
            dirs::home_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join(".config")
        })
        .join("smartcode")
}

/// 获取项目级配置目录路径
///
/// 返回 `<cwd>/.smartcode/`
pub fn project_config_dir(cwd: &str) -> PathBuf {
    PathBuf::from(cwd).join(CONFIG_DIR_NAME)
}

/// 获取项目级设置文件路径
pub fn project_settings_path(cwd: &str) -> PathBuf {
    project_config_dir(cwd).join(SETTINGS_FILE)
}

/// 获取用户级设置文件路径
pub fn user_settings_path() -> PathBuf {
    user_config_dir().join(SETTINGS_FILE)
}

/// 获取项目级会话目录路径
pub fn sessions_dir(cwd: &str) -> PathBuf {
    project_config_dir(cwd).join(SESSIONS_DIR)
}

/// 获取项目级记忆目录路径
pub fn memory_dir(cwd: &str) -> PathBuf {
    project_config_dir(cwd).join(MEMORY_DIR)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_user_config_dir_not_empty() {
        let path = user_config_dir();
        assert!(!path.as_os_str().is_empty());
        assert!(path.ends_with("smartcode"));
    }

    #[test]
    fn test_project_config_dir() {
        let path = project_config_dir("/home/user/project");
        assert_eq!(path, PathBuf::from("/home/user/project/.smartcode"));
    }

    #[test]
    fn test_project_settings_path() {
        let path = project_settings_path("/tmp/proj");
        assert_eq!(path, PathBuf::from("/tmp/proj/.smartcode/settings.json"));
    }

    #[test]
    fn test_sessions_dir() {
        let path = sessions_dir("/workspace");
        assert_eq!(path, PathBuf::from("/workspace/.smartcode/sessions"));
    }

    #[test]
    fn test_constants_not_empty() {
        assert!(!SMARTCODE_MD.is_empty());
                assert!(!CONFIG_DIR_NAME.is_empty());
        assert!(!SETTINGS_FILE.is_empty());
        assert!(!HOOKS_FILE.is_empty());
    }
}
