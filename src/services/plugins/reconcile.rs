//! 插件状态协调
//!
//! 比较磁盘上的插件列表和运行时的插件列表，确定需要加载和卸载的插件。

/// 协调结果
#[derive(Debug, Clone)]
pub struct ReconcileResult {
    /// 需要加载的插件
    pub to_load: Vec<String>,
    /// 需要卸载的插件
    pub to_unload: Vec<String>,
    /// 已同步的插件
    pub already_synced: Vec<String>,
}

impl ReconcileResult {
    /// 是否已完全同步
    pub fn is_synced(&self) -> bool {
        self.to_load.is_empty() && self.to_unload.is_empty()
    }

    /// 需要变更的插件总数
    pub fn changes_count(&self) -> usize {
        self.to_load.len() + self.to_unload.len()
    }
}

/// 插件状态协调器
pub struct PluginReconciler;

impl PluginReconciler {
    /// 协调磁盘和运行时的插件状态
    ///
    /// # 参数
    /// - `disk_plugins`: 磁盘上发现的插件名称列表（期望状态）
    /// - `runtime_plugins`: 当前运行时已加载的插件名称列表（实际状态）
    ///
    /// # 返回
    /// 协调结果，描述需要加载、卸载和已同步的插件
    pub fn reconcile(
        disk_plugins: &[String],
        runtime_plugins: &[String],
    ) -> ReconcileResult {
        let disk_set: std::collections::HashSet<&String> = disk_plugins.iter().collect();
        let runtime_set: std::collections::HashSet<&String> = runtime_plugins.iter().collect();

        let to_load: Vec<String> = disk_set
            .difference(&runtime_set)
            .map(|s| (*s).clone())
            .collect();

        let to_unload: Vec<String> = runtime_set
            .difference(&disk_set)
            .map(|s| (*s).clone())
            .collect();

        let already_synced: Vec<String> = disk_set
            .intersection(&runtime_set)
            .map(|s| (*s).clone())
            .collect();

        ReconcileResult {
            to_load,
            to_unload,
            already_synced,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_all_synced() {
        let disk = vec!["a".to_string(), "b".to_string()];
        let runtime = vec!["a".to_string(), "b".to_string()];
        let result = PluginReconciler::reconcile(&disk, &runtime);
        assert!(result.is_synced());
        assert_eq!(result.already_synced.len(), 2);
    }

    #[test]
    fn test_need_to_load() {
        let disk = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        let runtime = vec!["a".to_string()];
        let result = PluginReconciler::reconcile(&disk, &runtime);
        assert_eq!(result.to_load.len(), 2);
        assert!(result.to_load.contains(&"b".to_string()));
        assert!(result.to_load.contains(&"c".to_string()));
        assert!(result.to_unload.is_empty());
    }

    #[test]
    fn test_need_to_unload() {
        let disk = vec!["a".to_string()];
        let runtime = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        let result = PluginReconciler::reconcile(&disk, &runtime);
        assert!(result.to_load.is_empty());
        assert_eq!(result.to_unload.len(), 2);
        assert!(result.to_unload.contains(&"b".to_string()));
        assert!(result.to_unload.contains(&"c".to_string()));
    }

    #[test]
    fn test_mixed_changes() {
        let disk = vec!["a".to_string(), "c".to_string()];
        let runtime = vec!["a".to_string(), "b".to_string()];
        let result = PluginReconciler::reconcile(&disk, &runtime);
        assert_eq!(result.to_load, vec!["c".to_string()]);
        assert_eq!(result.to_unload, vec!["b".to_string()]);
        assert_eq!(result.already_synced, vec!["a".to_string()]);
        assert_eq!(result.changes_count(), 2);
    }

    #[test]
    fn test_empty_both() {
        let result = PluginReconciler::reconcile(&[], &[]);
        assert!(result.is_synced());
        assert!(result.already_synced.is_empty());
    }

    #[test]
    fn test_changes_count() {
        let disk = vec!["a".to_string(), "b".to_string()];
        let runtime = vec!["c".to_string(), "d".to_string()];
        let result = PluginReconciler::reconcile(&disk, &runtime);
        assert_eq!(result.changes_count(), 4); // 2 load + 2 unload
    }
}
