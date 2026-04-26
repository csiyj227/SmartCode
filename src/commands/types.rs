//! 命令系统的核心类型定义
//!
//! 包括命令元数据、执行结果、上下文和处理器 trait。

use async_trait::async_trait;

/// 命令类型
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandType {
    /// 本地执行（不发送到 LLM）
    Local,
    /// 作为 prompt 发送给 LLM
    Prompt,
}

/// 命令元数据
#[derive(Debug, Clone)]
pub struct CommandMeta {
    /// 命令名称（不含斜杠前缀）
    pub name: &'static str,
    /// 命令别名列表
    pub aliases: &'static [&'static str],
    /// 命令说明
    pub description: &'static str,
    /// 使用方法
    pub usage: &'static str,
    /// 命令类型
    pub command_type: CommandType,
    /// 是否在帮助中隐藏
    pub hidden: bool,
}

/// 命令执行结果
#[derive(Debug, Clone)]
pub enum CommandResult {
    /// 显示消息
    Message(String),
    /// 发送 prompt 给 LLM
    Prompt(String),
    /// 静默成功
    Silent,
    /// 退出应用
    Exit,
    /// 切换模式（如 plan 模式）
    ModeSwitch {
        /// 模式名称
        mode: String,
        /// 是否启用
        enabled: bool,
    },
    /// 模型切换
    ModelSwitch {
        /// 目标模型名称
        model: String,
    },
}

/// 命令执行上下文
///
/// 提供命令执行时所需的环境信息。
pub struct CommandContext {
    /// 当前工作目录
    pub cwd: String,
    /// 当前模型名称
    pub model: String,
    /// 当前提供者名称
    pub provider: String,
    /// 当前会话 ID
    pub session_id: Option<String>,
    /// 权限模式
    pub permission_mode: String,
}

impl CommandContext {
    /// 创建新的命令上下文
    pub fn new(cwd: String, model: String, provider: String) -> Self {
        Self {
            cwd,
            model,
            provider,
            session_id: None,
            permission_mode: "default".to_string(),
        }
    }
}

/// 命令处理器 trait
///
/// 所有斜杠命令必须实现此 trait。
#[async_trait]
pub trait CommandHandler: Send + Sync {
    /// 执行命令
    async fn execute(&self, args: &str, ctx: &mut CommandContext) -> Result<CommandResult, String>;

    /// 命令是否启用
    fn is_enabled(&self) -> bool {
        true
    }
}
