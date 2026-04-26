//! 产品身份常量
//!
//! SmartCode 产品名称、版本、描述等标识信息。

/// 产品显示名称
pub const PRODUCT_NAME: &str = "SmartCode";

/// CLI 可执行文件名
pub const PRODUCT_CLI_NAME: &str = "smart-code";

/// 产品版本号，从 Cargo.toml 中读取
pub const PRODUCT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// 产品主页
pub const HOMEPAGE: &str = "https://github.com/smartcode-ai/smart-code";

/// 产品描述文本
pub const ABOUT_TEXT: &str = "\
SmartCode — An AI-powered coding assistant CLI.

Built in Rust for speed and reliability, SmartCode brings large-language-model
capabilities directly into your terminal. It supports multiple LLM providers,
a rich plugin system, MCP integration, and an interactive TUI.

Features:
  - Multi-model support (SmartCode compatible models, GPT, and more)
  - File editing, searching, and code generation
  - Git integration for commits, PRs, and reviews
  - Extensible plugin and skill system
  - Memory and session persistence
  - Configurable hooks and output styles";

/// 生成 User-Agent 字符串
pub fn user_agent() -> String {
    format!("{}/{}", PRODUCT_NAME, PRODUCT_VERSION)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_product_name() {
        assert_eq!(PRODUCT_NAME, "SmartCode");
    }

    #[test]
    fn test_cli_name() {
        assert_eq!(PRODUCT_CLI_NAME, "smart-code");
    }

    #[test]
    fn test_user_agent_contains_version() {
        let ua = user_agent();
        assert!(ua.starts_with("SmartCode/"));
        assert!(ua.contains(PRODUCT_VERSION));
    }

    #[test]
    fn test_version_not_empty() {
        assert!(!PRODUCT_VERSION.is_empty());
    }

    #[test]
    fn test_about_text_mentions_product() {
        assert!(ABOUT_TEXT.contains("SmartCode"));
    }
}
