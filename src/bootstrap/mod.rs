//! SmartCode 启动引导模块
//!
//! 管理应用的完整启动序列：加载配置、初始化日志、检测环境、
//! 运行迁移、建立 API 连接、注册工具、加载 hooks 和插件。

pub mod init;
pub mod shutdown;
pub mod state;
