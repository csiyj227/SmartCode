//! 状态变更事件
//!
//! 用于通知订阅者状态的具体变更类型。
//! 与 [`Store`](super::store::Store) 的广播通道配合使用，
//! 实现细粒度的状态变更监听。

/// 状态变更事件
///
/// 描述 [`AppState`](super::app_state::AppState) 中发生的具体变更类型。
/// 订阅者可以根据事件类型决定是否需要响应。
#[derive(Debug, Clone)]
pub enum StateChange {
    /// 模型已切换
    ModelChanged {
        /// 切换前的模型名
        from: String,
        /// 切换后的模型名
        to: String,
    },
    /// 费用已更新
    CostUpdated {
        /// 更新后的总费用（USD）
        total_usd: f64,
    },
    /// 权限模式已变更
    PermissionModeChanged {
        /// 新的权限模式
        mode: String,
    },
    /// 计划模式切换
    PlanModeToggled {
        /// 是否启用计划模式
        enabled: bool,
    },
    /// 快速模式切换
    FastModeToggled {
        /// 是否启用快速模式
        enabled: bool,
    },
    /// 工具执行开始
    ToolStarted {
        /// 工具名称
        name: String,
        /// 工具执行 ID
        id: String,
    },
    /// 工具执行完成
    ToolCompleted {
        /// 工具名称
        name: String,
        /// 工具执行 ID
        id: String,
    },
    /// Agent 启动
    AgentStarted {
        /// Agent 实例 ID
        id: String,
    },
    /// Agent 完成
    AgentCompleted {
        /// Agent 实例 ID
        id: String,
    },
    /// 预算超限
    BudgetExceeded {
        /// 预算上限（USD）
        limit: f64,
        /// 当前费用（USD）
        current: f64,
    },
    /// 会话重置
    SessionReset,
    /// MCP 连接变更
    McpConnectionChanged {
        /// 当前活跃的 MCP 连接数
        count: usize,
    },
    /// Git 分支变更
    GitBranchChanged {
        /// 新的分支名，`None` 表示不在 Git 仓库中
        branch: Option<String>,
    },
}
