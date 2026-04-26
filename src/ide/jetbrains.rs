//! JetBrains IDE 扩展适配
//!
//! JetBrains（IntelliJ IDEA, WebStorm, PyCharm 等）特定的连接管理和功能映射。
//!
//! 对标 CC: `hooks/useIDEIntegration.tsx`

use serde::{Deserialize, Serialize};

use super::protocol::*;

/// JetBrains 扩展 ID
pub const JETBRAINS_PLUGIN_ID: &str = "com.smartcode.jetbrains";

/// JetBrains IDE 类型
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum JetBrainsIdeType {
    IntelliJ,
    WebStorm,
    PyCharm,
    GoLand,
    RustRover,
    CLion,
    PhpStorm,
    RubyMine,
    DataGrip,
    Other(String),
}

impl JetBrainsIdeType {
    pub fn from_name(name: &str) -> Self {
        match name.to_lowercase().as_str() {
            s if s.contains("intellij") => JetBrainsIdeType::IntelliJ,
            s if s.contains("webstorm") => JetBrainsIdeType::WebStorm,
            s if s.contains("pycharm") => JetBrainsIdeType::PyCharm,
            s if s.contains("goland") => JetBrainsIdeType::GoLand,
            s if s.contains("rustrover") => JetBrainsIdeType::RustRover,
            s if s.contains("clion") => JetBrainsIdeType::CLion,
            s if s.contains("phpstorm") => JetBrainsIdeType::PhpStorm,
            s if s.contains("rubymine") => JetBrainsIdeType::RubyMine,
            s if s.contains("datagrip") => JetBrainsIdeType::DataGrip,
            _ => JetBrainsIdeType::Other(name.to_string()),
        }
    }
}

/// JetBrains 适配器
pub struct JetBrainsAdapter {
    /// IDE 类型
    pub ide_type: Option<JetBrainsIdeType>,
    /// 插件版本
    pub plugin_version: Option<String>,
    /// 项目根目录
    pub project_root: Option<String>,
    /// 支持的功能
    pub capabilities: Vec<String>,
}

impl JetBrainsAdapter {
    pub fn new() -> Self {
        Self {
            ide_type: None,
            plugin_version: None,
            project_root: None,
            capabilities: Vec::new(),
        }
    }

    /// 从握手消息初始化
    pub fn from_handshake(
        ide_name: &str,
        ide_version: &str,
        capabilities: &[String],
    ) -> Self {
        Self {
            ide_type: Some(JetBrainsIdeType::from_name(ide_name)),
            plugin_version: Some(ide_version.to_string()),
            project_root: None,
            capabilities: capabilities.to_vec(),
        }
    }

    /// 生成握手确认
    pub fn make_handshake_ack(&self, session_id: &str) -> SmartCodeToIdeMessage {
        SmartCodeToIdeMessage::HandshakeAck {
            smartcode_version: env!("CARGO_PKG_VERSION").to_string(),
            session_id: session_id.to_string(),
        }
    }

    /// 将文件路径转换为项目相对路径
    pub fn to_project_path(&self, absolute_path: &str) -> String {
        if let Some(ref root) = self.project_root {
            if let Some(rel) = absolute_path.strip_prefix(root) {
                return rel.trim_start_matches('/').to_string();
            }
        }
        absolute_path.to_string()
    }

    /// 将项目相对路径转换为绝对路径
    pub fn to_absolute_path(&self, project_path: &str) -> String {
        if let Some(ref root) = self.project_root {
            if !project_path.starts_with('/') {
                return format!("{}/{}", root, project_path);
            }
        }
        project_path.to_string()
    }

    /// 检查是否为 JetBrains IDE
    pub fn is_jetbrains(ide_name: &str) -> bool {
        let lower = ide_name.to_lowercase();
        [
            "intellij", "webstorm", "pycharm", "goland", "rustrover",
            "clion", "phpstorm", "rubymine", "datagrip", "jetbrains",
        ]
        .iter()
        .any(|&k| lower.contains(k))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ide_type_detection() {
        assert_eq!(
            JetBrainsIdeType::from_name("IntelliJ IDEA"),
            JetBrainsIdeType::IntelliJ
        );
        assert_eq!(
            JetBrainsIdeType::from_name("RustRover 2025.1"),
            JetBrainsIdeType::RustRover
        );
        assert!(matches!(
            JetBrainsIdeType::from_name("Unknown IDE"),
            JetBrainsIdeType::Other(_)
        ));
    }

    #[test]
    fn test_is_jetbrains() {
        assert!(JetBrainsAdapter::is_jetbrains("IntelliJ IDEA"));
        assert!(JetBrainsAdapter::is_jetbrains("PyCharm Professional"));
        assert!(!JetBrainsAdapter::is_jetbrains("VS Code"));
        assert!(!JetBrainsAdapter::is_jetbrains("Vim"));
    }

    #[test]
    fn test_path_conversion() {
        let mut adapter = JetBrainsAdapter::new();
        adapter.project_root = Some("/home/user/project".to_string());
        assert_eq!(
            adapter.to_project_path("/home/user/project/src/main.rs"),
            "src/main.rs"
        );
    }
}
