//! IDE 集成模块
//!
//! 提供 SmartCode 与 IDE（VS Code、JetBrains 等）的双向通信。
//! 支持 TCP 和 Unix domain socket 连接，
//! 实现选中文本同步、diff 推送、文件导航等功能。
//!
//! 对标 CC: `hooks/useIDEIntegration.tsx`, `utils/ide.ts`, `utils/deepLink/`

pub mod protocol;
pub mod connection;
pub mod vscode;
pub mod jetbrains;
pub mod selection;
pub mod diff_in_ide;
pub mod deep_link;

pub use protocol::{
    IdeToSmartCodeMessage, SmartCodeToIdeMessage, SmartCodeState,
    AtMentionType, FileChangeType, PROTOCOL_VERSION,
};
pub use connection::{IdeConnection, ConnectionConfig, ConnectionInfo, ConnectionState};
pub use vscode::VsCodeAdapter;
pub use jetbrains::JetBrainsAdapter;
pub use selection::{SelectionManager, IdeSelection};
pub use deep_link::{parse_deep_link, build_deep_link, DeepLink, DeepLinkAction};
