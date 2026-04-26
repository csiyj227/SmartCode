//! SmartCode 输出样式管理
//!
//! 支持自定义输出格式化，包括文本前缀、工具调用样式、
//! 代码块渲染方式等。内置多种预设样式，同时支持从
//! 配置目录加载自定义样式。

pub mod loader;
pub mod formatter;
pub mod custom;

/// 输出样式配置
///
/// 定义一套完整的输出样式，控制 SmartCode 在终端中
/// 的显示效果。
#[derive(Debug, Clone)]
pub struct OutputStyleConfig {
    /// 样式名称
    pub name: String,
    /// 样式模板
    pub template: StyleTemplate,
}

/// 样式模板
///
/// 包含各类输出元素的格式化设置。
#[derive(Debug, Clone)]
pub struct StyleTemplate {
    /// 文本前缀（LLM 输出文本前的标识）
    pub text_prefix: String,
    /// 工具调用前缀
    pub tool_prefix: String,
    /// 错误前缀
    pub error_prefix: String,
    /// 是否显示费用信息
    pub show_cost: bool,
    /// 是否显示 token 用量
    pub show_tokens: bool,
    /// 代码块渲染样式
    pub code_block_style: CodeBlockStyle,
}

/// 代码块渲染样式
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodeBlockStyle {
    /// 原样输出，不做额外处理
    Raw,
    /// 语法高亮渲染
    Highlighted,
    /// 带行号输出
    Numbered,
}

impl Default for StyleTemplate {
    fn default() -> Self {
        Self {
            text_prefix: String::new(),
            tool_prefix: ">> ".to_string(),
            error_prefix: "ERROR: ".to_string(),
            show_cost: true,
            show_tokens: false,
            code_block_style: CodeBlockStyle::Highlighted,
        }
    }
}

impl StyleTemplate {
    /// 创建极简样式模板
    pub fn minimal() -> Self {
        Self {
            text_prefix: String::new(),
            tool_prefix: String::new(),
            error_prefix: "! ".to_string(),
            show_cost: false,
            show_tokens: false,
            code_block_style: CodeBlockStyle::Raw,
        }
    }

    /// 创建详细样式模板
    pub fn verbose() -> Self {
        Self {
            text_prefix: "[AI] ".to_string(),
            tool_prefix: "[TOOL] ".to_string(),
            error_prefix: "[ERROR] ".to_string(),
            show_cost: true,
            show_tokens: true,
            code_block_style: CodeBlockStyle::Numbered,
        }
    }
}

impl OutputStyleConfig {
    /// 创建新的样式配置
    pub fn new(name: impl Into<String>, template: StyleTemplate) -> Self {
        Self {
            name: name.into(),
            template,
        }
    }
}

/// 获取内置样式列表
///
/// 返回 SmartCode 预设的所有输出样式。
pub fn builtin_styles() -> Vec<OutputStyleConfig> {
    vec![
        OutputStyleConfig::new("default", StyleTemplate::default()),
        OutputStyleConfig::new("minimal", StyleTemplate::minimal()),
        OutputStyleConfig::new("verbose", StyleTemplate::verbose()),
    ]
}

/// 按名称查找内置样式
pub fn find_builtin_style(name: &str) -> Option<OutputStyleConfig> {
    builtin_styles().into_iter().find(|s| s.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试内置样式列表不为空
    #[test]
    fn test_builtin_styles_not_empty() {
        let styles = builtin_styles();
        assert!(!styles.is_empty());
        assert!(styles.len() >= 3);
    }

    /// 测试默认样式模板
    #[test]
    fn test_default_style_template() {
        let template = StyleTemplate::default();
        assert!(template.show_cost);
        assert!(!template.show_tokens);
        assert_eq!(template.code_block_style, CodeBlockStyle::Highlighted);
    }

    /// 测试极简样式
    #[test]
    fn test_minimal_style() {
        let template = StyleTemplate::minimal();
        assert!(!template.show_cost);
        assert!(!template.show_tokens);
        assert_eq!(template.code_block_style, CodeBlockStyle::Raw);
    }

    /// 测试详细样式
    #[test]
    fn test_verbose_style() {
        let template = StyleTemplate::verbose();
        assert!(template.show_cost);
        assert!(template.show_tokens);
        assert_eq!(template.code_block_style, CodeBlockStyle::Numbered);
    }

    /// 测试按名称查找样式
    #[test]
    fn test_find_builtin_style() {
        assert!(find_builtin_style("default").is_some());
        assert!(find_builtin_style("minimal").is_some());
        assert!(find_builtin_style("nonexistent").is_none());
    }
}
