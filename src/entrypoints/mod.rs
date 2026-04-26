//! SmartCode 入口点
//!
//! 统一管理不同启动模式：交互式 CLI、无头模式、SDK 嵌入等。

pub mod cli;
pub mod headless;
pub mod sdk_types;
pub mod init;
