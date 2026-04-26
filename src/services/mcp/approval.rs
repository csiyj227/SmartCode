//! MCP 工具审批策略
//!
//! 管理 MCP 工具的自动审批、拒绝和需确认列表。

/// MCP 审批结果
#[derive(Debug, Clone)]
pub enum ApprovalResult {
    /// 自动批准
    Approved,
    /// 自动拒绝
    Denied { reason: String },
    /// 需要用户确认
    NeedsConfirmation {
        tool_name: String,
        description: String,
    },
}

impl ApprovalResult {
    /// 是否已批准
    pub fn is_approved(&self) -> bool {
        matches!(self, ApprovalResult::Approved)
    }

    /// 是否被拒绝
    pub fn is_denied(&self) -> bool {
        matches!(self, ApprovalResult::Denied { .. })
    }
}

/// MCP 审批策略
///
/// 通过白名单和黑名单机制管理工具的自动审批。
pub struct McpApprovalPolicy {
    /// 始终允许的工具名称
    always_allow: Vec<String>,
    /// 始终拒绝的工具名称
    always_deny: Vec<String>,
}

impl McpApprovalPolicy {
    /// 创建空策略（所有工具都需要确认）
    pub fn new() -> Self {
        Self {
            always_allow: Vec::new(),
            always_deny: Vec::new(),
        }
    }

    /// 检查工具的审批状态
    pub fn check(&self, tool_name: &str) -> ApprovalResult {
        // 先检查拒绝列表
        if self.always_deny.iter().any(|n| n == tool_name) {
            return ApprovalResult::Denied {
                reason: format!("工具 '{}' 在拒绝列表中", tool_name),
            };
        }

        // 再检查允许列表
        if self.always_allow.iter().any(|n| n == tool_name) {
            return ApprovalResult::Approved;
        }

        // 默认需要确认
        ApprovalResult::NeedsConfirmation {
            tool_name: tool_name.to_string(),
            description: format!("MCP 工具 '{}' 需要用户确认", tool_name),
        }
    }

    /// 将工具添加到允许列表
    pub fn allow_tool(&mut self, name: String) {
        // 从拒绝列表中移除
        self.always_deny.retain(|n| n != &name);
        if !self.always_allow.contains(&name) {
            self.always_allow.push(name);
        }
    }

    /// 将工具添加到拒绝列表
    pub fn deny_tool(&mut self, name: String) {
        // 从允许列表中移除
        self.always_allow.retain(|n| n != &name);
        if !self.always_deny.contains(&name) {
            self.always_deny.push(name);
        }
    }

    /// 获取允许列表
    pub fn allowed_tools(&self) -> &[String] {
        &self.always_allow
    }

    /// 获取拒绝列表
    pub fn denied_tools(&self) -> &[String] {
        &self.always_deny
    }

    /// 重置策略
    pub fn clear(&mut self) {
        self.always_allow.clear();
        self.always_deny.clear();
    }
}

impl Default for McpApprovalPolicy {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_policy_needs_confirmation() {
        let policy = McpApprovalPolicy::new();
        let result = policy.check("any_tool");
        assert!(matches!(result, ApprovalResult::NeedsConfirmation { .. }));
    }

    #[test]
    fn test_allow_tool() {
        let mut policy = McpApprovalPolicy::new();
        policy.allow_tool("read_file".into());
        assert!(policy.check("read_file").is_approved());
        assert!(!policy.check("write_file").is_approved());
    }

    #[test]
    fn test_deny_tool() {
        let mut policy = McpApprovalPolicy::new();
        policy.deny_tool("dangerous_tool".into());
        assert!(policy.check("dangerous_tool").is_denied());
    }

    #[test]
    fn test_deny_overrides_allow() {
        let mut policy = McpApprovalPolicy::new();
        policy.allow_tool("tool".into());
        assert!(policy.check("tool").is_approved());

        // 拒绝应从允许列表中移除
        policy.deny_tool("tool".into());
        assert!(policy.check("tool").is_denied());
        assert!(!policy.allowed_tools().contains(&"tool".to_string()));
    }

    #[test]
    fn test_allow_overrides_deny() {
        let mut policy = McpApprovalPolicy::new();
        policy.deny_tool("tool".into());
        assert!(policy.check("tool").is_denied());

        // 允许应从拒绝列表中移除
        policy.allow_tool("tool".into());
        assert!(policy.check("tool").is_approved());
        assert!(!policy.denied_tools().contains(&"tool".to_string()));
    }

    #[test]
    fn test_clear() {
        let mut policy = McpApprovalPolicy::new();
        policy.allow_tool("a".into());
        policy.deny_tool("b".into());
        policy.clear();
        assert!(policy.allowed_tools().is_empty());
        assert!(policy.denied_tools().is_empty());
    }

    #[test]
    fn test_no_duplicates() {
        let mut policy = McpApprovalPolicy::new();
        policy.allow_tool("tool".into());
        policy.allow_tool("tool".into());
        assert_eq!(policy.allowed_tools().len(), 1);
    }
}
