//! VS Code 扩展适配
//!
//! VS Code 特定的连接管理和功能映射。
//!
//! 对标 CC: `hooks/useIDEIntegration.tsx`

use serde::{Deserialize, Serialize};

use super::protocol::*;

/// VS Code 扩展 ID
pub const VSCODE_EXTENSION_ID: &str = "smartcode.smartcode-vscode";

/// VS Code 适配器
pub struct VsCodeAdapter {
    /// 扩展版本
    pub extension_version: Option<String>,
    /// 工作区根目录
    pub workspace_root: Option<String>,
    /// 支持的功能
    pub capabilities: Vec<VsCodeCapability>,
}

/// VS Code 支持的功能
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum VsCodeCapability {
    /// 选中文本同步
    Selection,
    /// Diff 视图
    DiffView,
    /// 文件跳转
    FileNavigation,
    /// 诊断信息
    Diagnostics,
    /// 终端集成
    Terminal,
    /// 状态栏
    StatusBar,
    /// @ Mention 补全
    AtMention,
}

impl VsCodeAdapter {
    pub fn new() -> Self {
        Self {
            extension_version: None,
            workspace_root: None,
            capabilities: Vec::new(),
        }
    }

    /// 从握手消息初始化
    pub fn from_handshake(
        ide_version: &str,
        capabilities: &[String],
    ) -> Self {
        let caps = capabilities
            .iter()
            .filter_map(|c| Self::parse_capability(c))
            .collect();

        Self {
            extension_version: Some(ide_version.to_string()),
            workspace_root: None,
            capabilities: caps,
        }
    }

    fn parse_capability(s: &str) -> Option<VsCodeCapability> {
        match s {
            "selection" => Some(VsCodeCapability::Selection),
            "diff_view" | "diff" => Some(VsCodeCapability::DiffView),
            "file_navigation" | "navigate" => Some(VsCodeCapability::FileNavigation),
            "diagnostics" => Some(VsCodeCapability::Diagnostics),
            "terminal" => Some(VsCodeCapability::Terminal),
            "status_bar" | "statusbar" => Some(VsCodeCapability::StatusBar),
            "at_mention" | "mention" => Some(VsCodeCapability::AtMention),
            _ => None,
        }
    }

    /// 检查是否支持某功能
    pub fn has_capability(&self, cap: &VsCodeCapability) -> bool {
        self.capabilities.contains(cap)
    }

    /// 生成握手确认消息
    pub fn make_handshake_ack(&self, session_id: &str) -> SmartCodeToIdeMessage {
        SmartCodeToIdeMessage::HandshakeAck {
            smartcode_version: env!("CARGO_PKG_VERSION").to_string(),
            session_id: session_id.to_string(),
        }
    }

    /// 将文件路径转换为 IDE 相对路径
    pub fn to_workspace_path(&self, absolute_path: &str) -> String {
        if let Some(ref root) = self.workspace_root {
            if let Some(rel) = absolute_path.strip_prefix(root) {
                return rel.trim_start_matches('/').to_string();
            }
        }
        absolute_path.to_string()
    }

    /// 将 IDE 相对路径转换为绝对路径
    pub fn to_absolute_path(&self, workspace_path: &str) -> String {
        if let Some(ref root) = self.workspace_root {
            if !workspace_path.starts_with('/') {
                return format!("{}/{}", root, workspace_path);
            }
        }
        workspace_path.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new() {
        let adapter = VsCodeAdapter::new();
        assert!(adapter.extension_version.is_none());
        assert!(adapter.capabilities.is_empty());
    }

    #[test]
    fn test_from_handshake() {
        let adapter = VsCodeAdapter::from_handshake(
            "1.0.0",
            &["selection".to_string(), "diff".to_string(), "unknown".to_string()],
        );
        assert_eq!(adapter.extension_version, Some("1.0.0".to_string()));
        assert!(adapter.has_capability(&VsCodeCapability::Selection));
        assert!(adapter.has_capability(&VsCodeCapability::DiffView));
        assert!(!adapter.has_capability(&VsCodeCapability::Terminal));
    }

    #[test]
    fn test_workspace_path_conversion() {
        let mut adapter = VsCodeAdapter::new();
        adapter.workspace_root = Some("/home/user/project".to_string());

        assert_eq!(
            adapter.to_workspace_path("/home/user/project/src/main.rs"),
            "src/main.rs"
        );
        assert_eq!(
            adapter.to_absolute_path("src/main.rs"),
            "/home/user/project/src/main.rs"
        );
    }
}
