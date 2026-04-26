//! `smart-code init` 子命令
//!
//! 在当前项目中初始化 SmartCode 配置，
//! 创建 `.smartcode/` 配置目录、`SMARTCODE.md`（兼容旧版 `SMARTCODE.md`）和 `settings.json`。

use std::path::Path;

/// Init 子命令
pub struct InitCommand;

/// 初始化结果
#[derive(Debug, Default)]
pub struct InitResult {
    /// 是否创建了配置目录
    pub created_config_dir: bool,
    /// 是否创建了项目指令文件
    pub created_smartcode_md: bool,
    /// 是否创建了 settings.json
    pub created_settings: bool,
    /// 是否创建了 .gitignore
    pub created_gitignore: bool,
    /// 检测到的项目类型
    pub detected_project_type: Option<ProjectType>,
    /// 建议的工具配置
    pub suggested_tools: Vec<String>,
}

impl InitResult {
    /// 是否有任何文件被创建
    pub fn any_created(&self) -> bool {
        self.created_config_dir
            || self.created_smartcode_md
            || self.created_settings
            || self.created_gitignore
    }
}

impl std::fmt::Display for InitResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if !self.any_created() {
            return write!(f, "SmartCode already initialized, no changes made.");
        }

        writeln!(f, "SmartCode initialized successfully:")?;

        if self.created_config_dir {
            writeln!(f, "  + Created .smartcode/ directory")?;
        }
        if self.created_smartcode_md {
            writeln!(f, "  + Created SMARTCODE.md")?;
        }
        if self.created_settings {
            writeln!(f, "  + Created .smartcode/settings.json")?;
        }
        if self.created_gitignore {
            writeln!(f, "  + Created .smartcode/.gitignore")?;
        }

        if let Some(ref project_type) = self.detected_project_type {
            writeln!(f, "\n  Detected project type: {}", project_type.display_name())?;
        }

        if !self.suggested_tools.is_empty() {
            writeln!(f, "\n  Suggested tools:")?;
            for tool in &self.suggested_tools {
                writeln!(f, "    - {}", tool)?;
            }
        }

        Ok(())
    }
}

/// 项目类型
#[derive(Debug, Clone, PartialEq)]
pub enum ProjectType {
    /// Rust 项目 (Cargo.toml)
    Rust,
    /// Node.js 项目 (package.json)
    Node,
    /// Python 项目 (pyproject.toml, setup.py, requirements.txt)
    Python,
    /// Go 项目 (go.mod)
    Go,
    /// Java/Kotlin 项目 (pom.xml, build.gradle)
    Java,
    /// 未知项目类型
    Unknown,
}

impl ProjectType {
    /// 显示名称
    pub fn display_name(&self) -> &str {
        match self {
            ProjectType::Rust => "Rust",
            ProjectType::Node => "Node.js",
            ProjectType::Python => "Python",
            ProjectType::Go => "Go",
            ProjectType::Java => "Java/Kotlin",
            ProjectType::Unknown => "Unknown",
        }
    }

    /// 获取该项目类型建议的工具列表
    pub fn suggested_tools(&self) -> Vec<String> {
        match self {
            ProjectType::Rust => vec![
                "bash".to_string(),
                "read".to_string(),
                "write".to_string(),
                "glob".to_string(),
                "grep".to_string(),
            ],
            ProjectType::Node => vec![
                "bash".to_string(),
                "read".to_string(),
                "write".to_string(),
                "glob".to_string(),
                "grep".to_string(),
            ],
            ProjectType::Python => vec![
                "bash".to_string(),
                "read".to_string(),
                "write".to_string(),
                "glob".to_string(),
                "grep".to_string(),
            ],
            ProjectType::Go => vec![
                "bash".to_string(),
                "read".to_string(),
                "write".to_string(),
                "glob".to_string(),
                "grep".to_string(),
            ],
            ProjectType::Java => vec![
                "bash".to_string(),
                "read".to_string(),
                "write".to_string(),
                "glob".to_string(),
                "grep".to_string(),
            ],
            ProjectType::Unknown => vec![
                "bash".to_string(),
                "read".to_string(),
                "write".to_string(),
            ],
        }
    }
}

/// 检测项目类型
///
/// 根据项目目录中的标志文件判断项目类型。
pub fn detect_project_type(cwd: &Path) -> ProjectType {
    if cwd.join("Cargo.toml").exists() {
        ProjectType::Rust
    } else if cwd.join("package.json").exists() {
        ProjectType::Node
    } else if cwd.join("pyproject.toml").exists()
        || cwd.join("setup.py").exists()
        || cwd.join("requirements.txt").exists()
    {
        ProjectType::Python
    } else if cwd.join("go.mod").exists() {
        ProjectType::Go
    } else if cwd.join("pom.xml").exists() || cwd.join("build.gradle").exists() {
        ProjectType::Java
    } else {
        ProjectType::Unknown
    }
}

/// 根据项目类型生成项目指令模板
fn smartcode_md_template_for(project_type: &ProjectType) -> String {
    let base = r#"# Project Instructions

<!-- Add project-specific instructions here -->

## Overview

Describe your project here.

## Code Style

- Follow the existing code conventions
- Write clear comments for complex logic

## Important Notes

- Add any important context for AI assistance here
"#;

    let extra = match project_type {
        ProjectType::Rust => {
            r#"
## Rust-specific

- Use `cargo fmt` before committing
- Run `cargo clippy` to check for lint issues
- Run `cargo test` to verify changes
- Prefer safe Rust; avoid `unsafe` unless justified
"#
        }
        ProjectType::Node => {
            r#"
## Node.js-specific

- Use the project's configured linter (ESLint/Prettier)
- Run `npm test` or `yarn test` to verify changes
- Check `package.json` for available scripts
"#
        }
        ProjectType::Python => {
            r#"
## Python-specific

- Follow PEP 8 style guidelines
- Use type hints where appropriate
- Run tests with `pytest` or the project's test runner
- Use virtual environments for dependencies
"#
        }
        ProjectType::Go => {
            r#"
## Go-specific

- Run `go fmt` before committing
- Run `go vet` and `golint` for lint checks
- Run `go test ./...` to verify changes
"#
        }
        ProjectType::Java => {
            r#"
## Java/Kotlin-specific

- Follow the project's formatting conventions
- Run tests with `mvn test` or `gradle test`
"#
        }
        ProjectType::Unknown => "",
    };

    format!("{}{}", base, extra)
}

/// 生成 settings.json 默认内容
fn default_settings_for(project_type: &ProjectType) -> String {
    let tools = project_type.suggested_tools();
    let tools_json: Vec<String> = tools.iter().map(|t| format!(r#""{}""#, t)).collect();

    format!(
        r#"{{
  "tools": [{}],
  "project_type": "{}"
}}"#,
        tools_json.join(", "),
        project_type.display_name()
    )
}

/// 生成 .gitignore 内容
fn smartcode_gitignore() -> &'static str {
    "# SmartCode local state\nsessions/\n*.log\ntmp/\n"
}

impl InitCommand {
    /// 执行初始化
    ///
    /// 在指定工作目录中创建 SmartCode 配置文件。
    /// 已存在的文件不会被覆盖。
    /// 自动检测项目类型并生成适配的配置。
    pub async fn run(cwd: &str) -> anyhow::Result<InitResult> {
        let cwd_path = Path::new(cwd);
        let config_dir = cwd_path.join(".smartcode");
        let smartcode_md = cwd_path.join("SMARTCODE.md");

        let mut result = InitResult::default();

        // 检测项目类型
        let project_type = detect_project_type(cwd_path);
        if project_type != ProjectType::Unknown {
            tracing::info!("检测到项目类型: {}", project_type.display_name());
        }
        result.detected_project_type = Some(project_type.clone());
        result.suggested_tools = project_type.suggested_tools();

        // 创建配置目录
        if !config_dir.exists() {
            tokio::fs::create_dir_all(&config_dir).await?;
            result.created_config_dir = true;
            tracing::info!("创建配置目录: {:?}", config_dir);
        }

        // 创建 SMARTCODE.md（根据项目类型生成）
        if !smartcode_md.exists() {
            let template = smartcode_md_template_for(&project_type);
            tokio::fs::write(&smartcode_md, template).await?;
            result.created_smartcode_md = true;
            tracing::info!("创建 SMARTCODE.md: {:?}", smartcode_md);
        }

        // 创建 settings.json（根据项目类型生成）
        let settings_path = config_dir.join("settings.json");
        if !settings_path.exists() {
            let settings_content = default_settings_for(&project_type);
            tokio::fs::write(&settings_path, settings_content).await?;
            result.created_settings = true;
            tracing::info!("创建 settings.json: {:?}", settings_path);
        }

        // 创建 .gitignore
        let gitignore_path = config_dir.join(".gitignore");
        if !gitignore_path.exists() {
            tokio::fs::write(&gitignore_path, smartcode_gitignore()).await?;
            result.created_gitignore = true;
            tracing::info!("创建 .gitignore: {:?}", gitignore_path);
        }

        // 创建子目录结构
        let sessions_dir = config_dir.join("sessions");
        if !sessions_dir.exists() {
            tokio::fs::create_dir_all(&sessions_dir).await?;
            tracing::info!("创建 sessions 目录: {:?}", sessions_dir);
        }

        let tmp_dir = config_dir.join("tmp");
        if !tmp_dir.exists() {
            tokio::fs::create_dir_all(&tmp_dir).await?;
            tracing::info!("创建 tmp 目录: {:?}", tmp_dir);
        }

        Ok(result)
    }

    /// 生成项目指令模板内容（不区分项目类型的通用版本）
    #[allow(dead_code)]
    fn smartcode_md_template() -> String {
        smartcode_md_template_for(&ProjectType::Unknown)
    }

    /// 检查目录是否已初始化
    pub fn is_initialized(cwd: &str) -> bool {
        let config_dir = Path::new(cwd).join(".smartcode");
        config_dir.exists()
    }

    /// 检查初始化是否完整
    ///
    /// 验证所有必要的文件和目录都存在。
    pub fn is_fully_initialized(cwd: &str) -> bool {
        let cwd_path = Path::new(cwd);
        let config_dir = cwd_path.join(".smartcode");

        config_dir.exists()
            && cwd_path.join("SMARTCODE.md").exists()
            && config_dir.join("settings.json").exists()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试初始化结果默认值
    #[test]
    fn test_init_result_default() {
        let result = InitResult::default();
        assert!(!result.any_created());
    }

    /// 测试初始化结果显示（无变更）
    #[test]
    fn test_init_result_display_no_changes() {
        let result = InitResult::default();
        let display = format!("{}", result);
        assert!(display.contains("no changes"));
    }

    /// 测试初始化结果显示（有变更）
    #[test]
    fn test_init_result_display_with_changes() {
        let result = InitResult {
            created_config_dir: true,
            created_smartcode_md: true,
            created_settings: false,
            created_gitignore: false,
            detected_project_type: None,
            suggested_tools: vec![],
        };
        let display = format!("{}", result);
        assert!(display.contains(".smartcode/"));
        assert!(display.contains("SMARTCODE.md"));
        assert!(!display.contains("settings.json"));
    }

    /// 测试项目指令模板内容
    #[test]
    fn test_smartcode_md_template() {
        let template = InitCommand::smartcode_md_template();
        assert!(template.contains("# Project Instructions"));
        assert!(template.contains("Code Style"));
    }

    /// 测试完整初始化流程
    #[tokio::test]
    async fn test_init_in_temp_dir() {
        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path().to_str().unwrap();

        assert!(!InitCommand::is_initialized(cwd));

        let result = InitCommand::run(cwd).await.unwrap();
        assert!(result.created_config_dir);
        assert!(result.created_smartcode_md);
        assert!(result.created_settings);
        assert!(result.created_gitignore);
        assert!(result.any_created());

        assert!(InitCommand::is_initialized(cwd));

        // 二次运行不应创建任何文件
        let result2 = InitCommand::run(cwd).await.unwrap();
        assert!(!result2.any_created());
    }

    /// 测试检测 Rust 项目
    #[test]
    fn test_detect_project_type_rust() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("Cargo.toml"), "[package]").unwrap();
        assert_eq!(detect_project_type(dir.path()), ProjectType::Rust);
    }

    /// 测试检测 Node 项目
    #[test]
    fn test_detect_project_type_node() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("package.json"), "{}").unwrap();
        assert_eq!(detect_project_type(dir.path()), ProjectType::Node);
    }

    /// 测试检测 Python 项目
    #[test]
    fn test_detect_project_type_python() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("pyproject.toml"), "").unwrap();
        assert_eq!(detect_project_type(dir.path()), ProjectType::Python);
    }

    /// 测试检测 Go 项目
    #[test]
    fn test_detect_project_type_go() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("go.mod"), "module test").unwrap();
        assert_eq!(detect_project_type(dir.path()), ProjectType::Go);
    }

    /// 测试检测 Java 项目
    #[test]
    fn test_detect_project_type_java() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("pom.xml"), "<project/>").unwrap();
        assert_eq!(detect_project_type(dir.path()), ProjectType::Java);
    }

    /// 测试检测未知项目
    #[test]
    fn test_detect_project_type_unknown() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(detect_project_type(dir.path()), ProjectType::Unknown);
    }

    /// 测试项目类型显示名称
    #[test]
    fn test_project_type_display_name() {
        assert_eq!(ProjectType::Rust.display_name(), "Rust");
        assert_eq!(ProjectType::Node.display_name(), "Node.js");
        assert_eq!(ProjectType::Python.display_name(), "Python");
        assert_eq!(ProjectType::Go.display_name(), "Go");
        assert_eq!(ProjectType::Java.display_name(), "Java/Kotlin");
        assert_eq!(ProjectType::Unknown.display_name(), "Unknown");
    }

    /// 测试项目类型建议工具
    #[test]
    fn test_suggested_tools() {
        let rust_tools = ProjectType::Rust.suggested_tools();
        assert!(rust_tools.contains(&"bash".to_string()));
        assert!(rust_tools.contains(&"grep".to_string()));

        let unknown_tools = ProjectType::Unknown.suggested_tools();
        assert!(unknown_tools.len() < rust_tools.len());
    }

    /// 测试 Rust 项目 SMARTCODE.md 模板
    #[test]
    fn test_smartcode_md_template_rust() {
        let template = smartcode_md_template_for(&ProjectType::Rust);
        assert!(template.contains("# Project Instructions"));
        assert!(template.contains("cargo fmt"));
        assert!(template.contains("cargo test"));
    }

    /// 测试 Node 项目 SMARTCODE.md 模板
    #[test]
    fn test_smartcode_md_template_node() {
        let template = smartcode_md_template_for(&ProjectType::Node);
        assert!(template.contains("npm test"));
    }

    /// 测试 Python 项目 SMARTCODE.md 模板
    #[test]
    fn test_smartcode_md_template_python() {
        let template = smartcode_md_template_for(&ProjectType::Python);
        assert!(template.contains("PEP 8"));
        assert!(template.contains("pytest"));
    }

    /// 测试 settings.json 生成
    #[test]
    fn test_default_settings_for() {
        let settings = default_settings_for(&ProjectType::Rust);
        assert!(settings.contains("bash"));
        assert!(settings.contains("Rust"));

        // 验证是合法的 JSON
        let parsed: serde_json::Value = serde_json::from_str(&settings).unwrap();
        assert!(parsed["tools"].is_array());
    }

    /// 测试 gitignore 内容
    #[test]
    fn test_smartcode_gitignore() {
        let content = smartcode_gitignore();
        assert!(content.contains("sessions/"));
        assert!(content.contains("*.log"));
    }

    /// 测试初始化在 Rust 项目中
    #[tokio::test]
    async fn test_init_rust_project() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("Cargo.toml"), "[package]\nname = \"test\"").unwrap();
        let cwd = dir.path().to_str().unwrap();

        let result = InitCommand::run(cwd).await.unwrap();
        assert_eq!(
            result.detected_project_type,
            Some(ProjectType::Rust)
        );
        assert!(result.suggested_tools.contains(&"grep".to_string()));

        // SMARTCODE.md 应包含 Rust 特定内容
        let smartcode_md = std::fs::read_to_string(dir.path().join("SMARTCODE.md")).unwrap();
        assert!(smartcode_md.contains("cargo"));
    }

    /// 测试 is_fully_initialized
    #[tokio::test]
    async fn test_is_fully_initialized() {
        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path().to_str().unwrap();

        assert!(!InitCommand::is_fully_initialized(cwd));

        InitCommand::run(cwd).await.unwrap();

        assert!(InitCommand::is_fully_initialized(cwd));
    }

    /// 测试显示带项目类型的结果
    #[test]
    fn test_display_with_project_type() {
        let result = InitResult {
            created_config_dir: true,
            created_smartcode_md: true,
            created_settings: true,
            created_gitignore: true,
            detected_project_type: Some(ProjectType::Rust),
            suggested_tools: vec!["bash".to_string(), "read".to_string()],
        };
        let display = format!("{}", result);
        assert!(display.contains("Rust"));
        assert!(display.contains("bash"));
        assert!(display.contains("read"));
    }

    /// 测试子目录创建
    #[tokio::test]
    async fn test_init_creates_subdirs() {
        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path().to_str().unwrap();

        InitCommand::run(cwd).await.unwrap();

        assert!(dir.path().join(".smartcode").join("sessions").exists());
        assert!(dir.path().join(".smartcode").join("tmp").exists());
    }
}
