//! 插件安装状态调和器
//!
//! 确保磁盘上的插件状态与配置文件一致。
//! 处理安装中断恢复、孤儿插件清理、配置同步等。
//!
//! 对标 CC: `utils/plugins/reconciler.ts`

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// 调和动作
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReconcileAction {
    /// 安装缺失的插件
    Install {
        name: String,
        version: String,
    },
    /// 卸载多余的插件
    Uninstall {
        name: String,
    },
    /// 升级到配置中指定的版本
    Upgrade {
        name: String,
        from_version: String,
        to_version: String,
    },
    /// 降级到配置中指定的版本
    Downgrade {
        name: String,
        from_version: String,
        to_version: String,
    },
    /// 修复损坏的安装
    Repair {
        name: String,
        reason: String,
    },
    /// 清理孤儿目录
    CleanOrphan {
        path: PathBuf,
    },
}

/// 配置中的插件期望状态
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesiredPluginState {
    pub name: String,
    pub version: String,
    pub enabled: bool,
}

/// 磁盘上的实际插件状态
#[derive(Debug, Clone)]
pub struct ActualPluginState {
    pub name: String,
    pub version: String,
    pub path: PathBuf,
    /// manifest.json 是否有效
    pub has_valid_manifest: bool,
    /// 主入口文件是否存在
    pub has_entry_point: bool,
}

/// 调和结果
#[derive(Debug, Clone)]
pub struct ReconcileResult {
    /// 需要执行的动作
    pub actions: Vec<ReconcileAction>,
    /// 状态一致的插件
    pub consistent: Vec<String>,
    /// 发现的问题
    pub warnings: Vec<String>,
}

impl ReconcileResult {
    pub fn is_clean(&self) -> bool {
        self.actions.is_empty() && self.warnings.is_empty()
    }
}

/// 插件状态调和器
pub struct PluginReconciler {
    install_dir: PathBuf,
}

impl PluginReconciler {
    pub fn new(install_dir: impl Into<PathBuf>) -> Self {
        Self {
            install_dir: install_dir.into(),
        }
    }

    /// 扫描磁盘上实际安装的插件
    pub async fn scan_installed(&self) -> Vec<ActualPluginState> {
        let mut plugins = Vec::new();
        let dir = &self.install_dir;

        let mut entries = match tokio::fs::read_dir(dir).await {
            Ok(e) => e,
            Err(_) => return plugins,
        };

        while let Ok(Some(entry)) = entries.next_entry().await {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }

            let manifest_path = path.join("manifest.json");
            let has_manifest = manifest_path.exists();

            let mut name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            let mut version = "unknown".to_string();
            let mut has_entry = false;

            if has_manifest {
                if let Ok(data) = tokio::fs::read_to_string(&manifest_path).await {
                    if let Ok(manifest) = serde_json::from_str::<serde_json::Value>(&data) {
                        if let Some(n) = manifest.get("name").and_then(|v| v.as_str()) {
                            name = n.to_string();
                        }
                        if let Some(v) = manifest.get("version").and_then(|v| v.as_str()) {
                            version = v.to_string();
                        }
                        // 检查入口点
                        let entry_point = manifest
                            .get("main")
                            .and_then(|v| v.as_str())
                            .unwrap_or("index.js");
                        has_entry = path.join(entry_point).exists();
                    }
                }
            }

            plugins.push(ActualPluginState {
                name,
                version,
                path,
                has_valid_manifest: has_manifest,
                has_entry_point: has_entry,
            });
        }

        plugins
    }

    /// 计算调和动作
    pub async fn reconcile(
        &self,
        desired: &[DesiredPluginState],
        actual: &[ActualPluginState],
    ) -> ReconcileResult {
        let mut actions = Vec::new();
        let mut consistent = Vec::new();
        let mut warnings = Vec::new();

        let desired_map: HashMap<&str, &DesiredPluginState> =
            desired.iter().map(|d| (d.name.as_str(), d)).collect();
        let actual_map: HashMap<&str, &ActualPluginState> =
            actual.iter().map(|a| (a.name.as_str(), a)).collect();

        // 检查期望中有但实际没有的
        for (name, desired_state) in &desired_map {
            if !desired_state.enabled {
                continue;
            }
            match actual_map.get(name) {
                None => {
                    actions.push(ReconcileAction::Install {
                        name: name.to_string(),
                        version: desired_state.version.clone(),
                    });
                }
                Some(actual_state) => {
                    // 检查版本一致性
                    if actual_state.version != desired_state.version {
                        if actual_state.version < desired_state.version {
                            actions.push(ReconcileAction::Upgrade {
                                name: name.to_string(),
                                from_version: actual_state.version.clone(),
                                to_version: desired_state.version.clone(),
                            });
                        } else {
                            actions.push(ReconcileAction::Downgrade {
                                name: name.to_string(),
                                from_version: actual_state.version.clone(),
                                to_version: desired_state.version.clone(),
                            });
                        }
                    } else if !actual_state.has_valid_manifest {
                        actions.push(ReconcileAction::Repair {
                            name: name.to_string(),
                            reason: "Missing or invalid manifest".to_string(),
                        });
                    } else if !actual_state.has_entry_point {
                        actions.push(ReconcileAction::Repair {
                            name: name.to_string(),
                            reason: "Missing entry point file".to_string(),
                        });
                    } else {
                        consistent.push(name.to_string());
                    }
                }
            }
        }

        // 检查实际有但期望中没有的（孤儿）
        for (name, actual_state) in &actual_map {
            if !desired_map.contains_key(name) {
                actions.push(ReconcileAction::Uninstall {
                    name: name.to_string(),
                });
                warnings.push(format!(
                    "Orphan plugin '{}' at {}",
                    name,
                    actual_state.path.display()
                ));
            }
        }

        // 扫描孤儿目录（非插件目录）
        if let Ok(mut entries) = tokio::fs::read_dir(&self.install_dir).await {
            while let Ok(Some(entry)) = entries.next_entry().await {
                let path = entry.path();
                if path.is_dir() {
                    let dir_name = path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string();
                    if !actual_map.contains_key(dir_name.as_str())
                        && !desired_map.contains_key(dir_name.as_str())
                    {
                        actions.push(ReconcileAction::CleanOrphan { path });
                    }
                }
            }
        }

        ReconcileResult {
            actions,
            consistent,
            warnings,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_reconcile_install_missing() {
        let reconciler = PluginReconciler::new("/tmp/test-plugins");
        let desired = vec![DesiredPluginState {
            name: "my-plugin".to_string(),
            version: "1.0.0".to_string(),
            enabled: true,
        }];
        let actual = vec![];

        let result = reconciler.reconcile(&desired, &actual).await;
        assert_eq!(result.actions.len(), 1);
        assert!(matches!(
            &result.actions[0],
            ReconcileAction::Install { name, version }
            if name == "my-plugin" && version == "1.0.0"
        ));
    }

    #[tokio::test]
    async fn test_reconcile_uninstall_orphan() {
        let reconciler = PluginReconciler::new("/tmp/test-plugins");
        let desired = vec![];
        let actual = vec![ActualPluginState {
            name: "orphan-plugin".to_string(),
            version: "1.0.0".to_string(),
            path: PathBuf::from("/tmp/test-plugins/orphan-plugin"),
            has_valid_manifest: true,
            has_entry_point: true,
        }];

        let result = reconciler.reconcile(&desired, &actual).await;
        assert!(result.actions.iter().any(|a| matches!(
            a,
            ReconcileAction::Uninstall { name } if name == "orphan-plugin"
        )));
    }

    #[tokio::test]
    async fn test_reconcile_upgrade() {
        let reconciler = PluginReconciler::new("/tmp/test-plugins");
        let desired = vec![DesiredPluginState {
            name: "my-plugin".to_string(),
            version: "2.0.0".to_string(),
            enabled: true,
        }];
        let actual = vec![ActualPluginState {
            name: "my-plugin".to_string(),
            version: "1.0.0".to_string(),
            path: PathBuf::from("/tmp/test-plugins/my-plugin"),
            has_valid_manifest: true,
            has_entry_point: true,
        }];

        let result = reconciler.reconcile(&desired, &actual).await;
        assert!(result.actions.iter().any(|a| matches!(
            a,
            ReconcileAction::Upgrade { name, from_version, to_version }
            if name == "my-plugin" && from_version == "1.0.0" && to_version == "2.0.0"
        )));
    }

    #[tokio::test]
    async fn test_reconcile_consistent() {
        let reconciler = PluginReconciler::new("/tmp/test-plugins");
        let desired = vec![DesiredPluginState {
            name: "my-plugin".to_string(),
            version: "1.0.0".to_string(),
            enabled: true,
        }];
        let actual = vec![ActualPluginState {
            name: "my-plugin".to_string(),
            version: "1.0.0".to_string(),
            path: PathBuf::from("/tmp/test-plugins/my-plugin"),
            has_valid_manifest: true,
            has_entry_point: true,
        }];

        let result = reconciler.reconcile(&desired, &actual).await;
        assert!(result.is_clean());
        assert!(result.consistent.contains(&"my-plugin".to_string()));
    }
}
