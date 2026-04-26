//! Swarm 后端 trait 定义
//!
//! 抽象 teammate 执行后端的差异：
//! - PaneBackend: 终端 pane 操作（tmux / iTerm2）
//! - TeammateExecutor: 高层 teammate 生命周期管理
//!
//! 对标 CC: `utils/swarm/backends/types.ts`

use async_trait::async_trait;

use super::types::*;

/// Pane 创建结果
#[derive(Debug, Clone)]
pub struct CreatePaneResult {
    /// 新创建的 pane ID
    pub pane_id: String,
    /// 是否是第一个 teammate pane（影响布局策略）
    pub is_first_teammate: bool,
}

/// Pane 后端 trait — 终端 pane 管理抽象
///
/// 对标 CC: `PaneBackend` type in `types.ts`
#[async_trait]
pub trait PaneBackend: Send + Sync {
    /// 后端类型标识
    fn backend_type(&self) -> BackendType;

    /// 显示名称
    fn display_name(&self) -> &str;

    /// 是否支持隐藏/显示 pane
    fn supports_hide_show(&self) -> bool;

    /// 检查后端是否可用
    async fn is_available(&self) -> bool;

    /// 是否在此后端的原生环境中运行
    async fn is_running_inside(&self) -> bool;

    /// 创建 teammate pane
    async fn create_teammate_pane(
        &self,
        name: &str,
        color: &str,
    ) -> Result<CreatePaneResult, String>;

    /// 发送命令到 pane
    async fn send_command_to_pane(
        &self,
        pane_id: &str,
        command: &str,
        use_external_session: bool,
    ) -> Result<(), String>;

    /// 设置 pane 边框颜色
    async fn set_pane_border_color(
        &self,
        pane_id: &str,
        color: &str,
        use_external_session: bool,
    ) -> Result<(), String>;

    /// 设置 pane 标题
    async fn set_pane_title(
        &self,
        pane_id: &str,
        name: &str,
        color: &str,
        use_external_session: bool,
    ) -> Result<(), String>;

    /// 启用 pane 边框状态显示
    async fn enable_pane_border_status(
        &self,
        window_target: Option<&str>,
        use_external_session: bool,
    ) -> Result<(), String>;

    /// 重新平衡 pane 布局
    async fn rebalance_panes(
        &self,
        window_target: &str,
        has_leader: bool,
    ) -> Result<(), String>;

    /// 关闭 pane
    async fn kill_pane(
        &self,
        pane_id: &str,
        use_external_session: bool,
    ) -> Result<bool, String>;

    /// 隐藏 pane（移到隐藏窗口）
    async fn hide_pane(
        &self,
        pane_id: &str,
        use_external_session: bool,
    ) -> Result<bool, String>;

    /// 显示隐藏的 pane
    async fn show_pane(
        &self,
        pane_id: &str,
        target_window_or_pane: &str,
        use_external_session: bool,
    ) -> Result<bool, String>;
}

/// Teammate 执行器 trait — 高层 teammate 生命周期管理
///
/// 对标 CC: `TeammateExecutor` type in `types.ts`
#[async_trait]
pub trait TeammateExecutor: Send + Sync {
    /// 后端类型标识
    fn backend_type(&self) -> BackendType;

    /// 检查执行器是否可用
    async fn is_available(&self) -> bool;

    /// 启动 teammate
    async fn spawn(&self, config: TeammateSpawnConfig) -> TeammateSpawnResult;

    /// 发送消息给 teammate
    async fn send_message(
        &self,
        agent_id: &str,
        message: TeammateMessage,
    ) -> Result<(), String>;

    /// 请求 teammate 终止（优雅关闭）
    async fn terminate(&self, agent_id: &str, reason: Option<&str>) -> Result<bool, String>;

    /// 强制终止 teammate
    async fn kill(&self, agent_id: &str) -> Result<bool, String>;

    /// 检查 teammate 是否仍在运行
    async fn is_active(&self, agent_id: &str) -> bool;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_create_pane_result() {
        let result = CreatePaneResult {
            pane_id: "%1".to_string(),
            is_first_teammate: true,
        };
        assert_eq!(result.pane_id, "%1");
        assert!(result.is_first_teammate);
    }
}
