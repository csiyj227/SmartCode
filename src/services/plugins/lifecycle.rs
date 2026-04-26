//! 插件生命周期管理
//!
//! 定义插件状态机和状态转换规则。

use std::collections::HashMap;

/// 插件生命周期状态
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginLifecycleState {
    /// 未安装
    NotInstalled,
    /// 安装中
    Installing,
    /// 已安装（未启用）
    Installed,
    /// 启用中
    Enabling,
    /// 已启用
    Enabled,
    /// 禁用中
    Disabling,
    /// 已禁用
    Disabled,
    /// 卸载中
    Uninstalling,
    /// 错误状态
    Error(String),
}

impl std::fmt::Display for PluginLifecycleState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PluginLifecycleState::NotInstalled => write!(f, "not_installed"),
            PluginLifecycleState::Installing => write!(f, "installing"),
            PluginLifecycleState::Installed => write!(f, "installed"),
            PluginLifecycleState::Enabling => write!(f, "enabling"),
            PluginLifecycleState::Enabled => write!(f, "enabled"),
            PluginLifecycleState::Disabling => write!(f, "disabling"),
            PluginLifecycleState::Disabled => write!(f, "disabled"),
            PluginLifecycleState::Uninstalling => write!(f, "uninstalling"),
            PluginLifecycleState::Error(msg) => write!(f, "error: {}", msg),
        }
    }
}

/// 插件生命周期管理器
pub struct PluginLifecycleManager {
    /// 各插件的当前状态
    states: HashMap<String, PluginLifecycleState>,
}

impl PluginLifecycleManager {
    /// 创建新的生命周期管理器
    pub fn new() -> Self {
        Self {
            states: HashMap::new(),
        }
    }

    /// 获取插件状态
    pub fn get_state(&self, name: &str) -> PluginLifecycleState {
        self.states
            .get(name)
            .cloned()
            .unwrap_or(PluginLifecycleState::NotInstalled)
    }

    /// 执行状态转换
    ///
    /// # 错误
    /// 如果转换不合法，返回错误描述。
    pub fn transition(
        &mut self,
        name: &str,
        to: PluginLifecycleState,
    ) -> Result<(), String> {
        if !self.can_transition(name, &to) {
            let current = self.get_state(name);
            return Err(format!(
                "插件 '{}' 不能从 {} 转换到 {}",
                name, current, to
            ));
        }
        self.states.insert(name.to_string(), to);
        Ok(())
    }

    /// 检查是否可以进行状态转换
    pub fn can_transition(&self, name: &str, to: &PluginLifecycleState) -> bool {
        let current = self.get_state(name);
        Self::is_valid_transition(&current, to)
    }

    /// 获取所有插件状态
    pub fn all_states(&self) -> &HashMap<String, PluginLifecycleState> {
        &self.states
    }

    /// 获取所有已启用的插件名称
    pub fn enabled_plugins(&self) -> Vec<&str> {
        self.states
            .iter()
            .filter(|(_, state)| **state == PluginLifecycleState::Enabled)
            .map(|(name, _)| name.as_str())
            .collect()
    }

    /// 获取处于错误状态的插件
    pub fn error_plugins(&self) -> Vec<(&str, &str)> {
        self.states
            .iter()
            .filter_map(|(name, state)| {
                if let PluginLifecycleState::Error(msg) = state {
                    Some((name.as_str(), msg.as_str()))
                } else {
                    None
                }
            })
            .collect()
    }

    /// 验证状态转换合法性
    ///
    /// 合法转换路径:
    /// - NotInstalled -> Installing
    /// - Installing -> Installed | Error
    /// - Installed -> Enabling | Uninstalling
    /// - Enabling -> Enabled | Error
    /// - Enabled -> Disabling
    /// - Disabling -> Disabled | Error
    /// - Disabled -> Enabling | Uninstalling
    /// - Uninstalling -> NotInstalled | Error
    /// - Error -> NotInstalled | Installing (允许重试)
    fn is_valid_transition(
        from: &PluginLifecycleState,
        to: &PluginLifecycleState,
    ) -> bool {
        // Error 状态可以从任何状态进入
        if matches!(to, PluginLifecycleState::Error(_)) {
            return true;
        }

        match from {
            PluginLifecycleState::NotInstalled => {
                matches!(to, PluginLifecycleState::Installing)
            }
            PluginLifecycleState::Installing => {
                matches!(to, PluginLifecycleState::Installed)
            }
            PluginLifecycleState::Installed => {
                matches!(
                    to,
                    PluginLifecycleState::Enabling | PluginLifecycleState::Uninstalling
                )
            }
            PluginLifecycleState::Enabling => {
                matches!(to, PluginLifecycleState::Enabled)
            }
            PluginLifecycleState::Enabled => {
                matches!(to, PluginLifecycleState::Disabling)
            }
            PluginLifecycleState::Disabling => {
                matches!(to, PluginLifecycleState::Disabled)
            }
            PluginLifecycleState::Disabled => {
                matches!(
                    to,
                    PluginLifecycleState::Enabling | PluginLifecycleState::Uninstalling
                )
            }
            PluginLifecycleState::Uninstalling => {
                matches!(to, PluginLifecycleState::NotInstalled)
            }
            PluginLifecycleState::Error(_) => {
                matches!(
                    to,
                    PluginLifecycleState::NotInstalled | PluginLifecycleState::Installing
                )
            }
        }
    }
}

impl Default for PluginLifecycleManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_initial_state() {
        let manager = PluginLifecycleManager::new();
        assert_eq!(
            manager.get_state("any_plugin"),
            PluginLifecycleState::NotInstalled
        );
    }

    #[test]
    fn test_valid_install_flow() {
        let mut manager = PluginLifecycleManager::new();
        assert!(manager
            .transition("plugin1", PluginLifecycleState::Installing)
            .is_ok());
        assert!(manager
            .transition("plugin1", PluginLifecycleState::Installed)
            .is_ok());
        assert!(manager
            .transition("plugin1", PluginLifecycleState::Enabling)
            .is_ok());
        assert!(manager
            .transition("plugin1", PluginLifecycleState::Enabled)
            .is_ok());
    }

    #[test]
    fn test_invalid_transition() {
        let mut manager = PluginLifecycleManager::new();
        // 不能直接从 NotInstalled 到 Enabled
        let result = manager.transition("plugin1", PluginLifecycleState::Enabled);
        assert!(result.is_err());
    }

    #[test]
    fn test_error_from_any_state() {
        let mut manager = PluginLifecycleManager::new();
        manager
            .transition("plugin1", PluginLifecycleState::Installing)
            .unwrap();
        assert!(manager
            .transition(
                "plugin1",
                PluginLifecycleState::Error("install failed".into())
            )
            .is_ok());
    }

    #[test]
    fn test_recover_from_error() {
        let mut manager = PluginLifecycleManager::new();
        manager
            .states
            .insert("p1".into(), PluginLifecycleState::Error("failed".into()));
        // 可以重试安装
        assert!(manager
            .transition("p1", PluginLifecycleState::Installing)
            .is_ok());
    }

    #[test]
    fn test_enabled_plugins() {
        let mut manager = PluginLifecycleManager::new();
        manager
            .states
            .insert("p1".into(), PluginLifecycleState::Enabled);
        manager
            .states
            .insert("p2".into(), PluginLifecycleState::Disabled);
        manager
            .states
            .insert("p3".into(), PluginLifecycleState::Enabled);
        let enabled = manager.enabled_plugins();
        assert_eq!(enabled.len(), 2);
        assert!(enabled.contains(&"p1"));
        assert!(enabled.contains(&"p3"));
    }

    #[test]
    fn test_disable_enable_cycle() {
        let mut manager = PluginLifecycleManager::new();
        manager
            .states
            .insert("p1".into(), PluginLifecycleState::Enabled);
        assert!(manager
            .transition("p1", PluginLifecycleState::Disabling)
            .is_ok());
        assert!(manager
            .transition("p1", PluginLifecycleState::Disabled)
            .is_ok());
        assert!(manager
            .transition("p1", PluginLifecycleState::Enabling)
            .is_ok());
        assert!(manager
            .transition("p1", PluginLifecycleState::Enabled)
            .is_ok());
    }

    #[test]
    fn test_display() {
        assert_eq!(PluginLifecycleState::Enabled.to_string(), "enabled");
        assert_eq!(
            PluginLifecycleState::Error("oops".into()).to_string(),
            "error: oops"
        );
    }
}
