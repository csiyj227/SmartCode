//! 插件自动更新
//!
//! 后台检查已安装插件的更新，并在用户同意后自动安装。
//!
//! 对标 CC: `utils/plugins/autoUpdate.ts`

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use super::official_registry::{OfficialRegistry, PluginUpdate};

/// 自动更新检查间隔（默认 24 小时）
const DEFAULT_CHECK_INTERVAL_SECS: u64 = 86400;

/// 自动更新配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoUpdateConfig {
    /// 是否启用自动更新
    pub enabled: bool,
    /// 检查间隔（秒）
    pub check_interval_secs: u64,
    /// 是否自动安装（false = 仅通知）
    pub auto_install: bool,
    /// 排除的插件（不自动更新）
    pub excluded_plugins: Vec<String>,
}

impl Default for AutoUpdateConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            check_interval_secs: DEFAULT_CHECK_INTERVAL_SECS,
            auto_install: false,
            excluded_plugins: Vec::new(),
        }
    }
}

/// 更新检查结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateCheckResult {
    /// 可用更新列表
    pub updates: Vec<PluginUpdate>,
    /// 检查时间
    pub checked_at: u64,
    /// 是否成功
    pub success: bool,
    /// 错误信息
    pub error: Option<String>,
}

/// 更新状态（持久化到磁盘）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateState {
    /// 上次检查时间
    pub last_check: u64,
    /// 上次发现的更新
    pub pending_updates: Vec<PluginUpdate>,
    /// 已忽略的更新（plugin_name → version）
    pub dismissed: HashMap<String, String>,
}

impl Default for UpdateState {
    fn default() -> Self {
        Self {
            last_check: 0,
            pending_updates: Vec::new(),
            dismissed: HashMap::new(),
        }
    }
}

/// 自动更新管理器
pub struct AutoUpdater {
    config: AutoUpdateConfig,
    state: UpdateState,
    state_path: PathBuf,
    registry: Arc<Mutex<OfficialRegistry>>,
}

impl AutoUpdater {
    pub fn new(
        config: AutoUpdateConfig,
        state_dir: impl Into<PathBuf>,
        registry: Arc<Mutex<OfficialRegistry>>,
    ) -> Self {
        let state_dir = state_dir.into();
        let state_path = state_dir.join("autoupdate_state.json");

        // 尝试加载已有状态
        let state = std::fs::read_to_string(&state_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();

        Self {
            config,
            state,
            state_path,
            registry,
        }
    }

    /// 是否应该检查更新
    pub fn should_check(&self) -> bool {
        if !self.config.enabled {
            return false;
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        now - self.state.last_check >= self.config.check_interval_secs
    }

    /// 检查更新
    pub async fn check_updates(
        &mut self,
        installed: &[(String, String)],
    ) -> Result<UpdateCheckResult, String> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        let mut registry = self.registry.lock().await;
        let updates = registry.check_updates(installed).await?;

        // 过滤排除的和已忽略的
        let filtered: Vec<PluginUpdate> = updates
            .into_iter()
            .filter(|u| !self.config.excluded_plugins.contains(&u.plugin_name))
            .filter(|u| {
                self.state
                    .dismissed
                    .get(&u.plugin_name)
                    .map(|v| v != &u.latest_version)
                    .unwrap_or(true)
            })
            .collect();

        self.state.last_check = now;
        self.state.pending_updates = filtered.clone();
        self.save_state().await;

        Ok(UpdateCheckResult {
            updates: filtered,
            checked_at: now,
            success: true,
            error: None,
        })
    }

    /// 忽略某个插件的特定版本更新
    pub async fn dismiss_update(&mut self, plugin_name: &str, version: &str) {
        self.state
            .dismissed
            .insert(plugin_name.to_string(), version.to_string());
        self.state
            .pending_updates
            .retain(|u| u.plugin_name != plugin_name);
        self.save_state().await;
    }

    /// 获取待处理的更新
    pub fn pending_updates(&self) -> &[PluginUpdate] {
        &self.state.pending_updates
    }

    /// 清除所有待处理的更新
    pub async fn clear_pending(&mut self) {
        self.state.pending_updates.clear();
        self.save_state().await;
    }

    /// 保存状态到磁盘
    async fn save_state(&self) {
        if let Ok(json) = serde_json::to_string_pretty(&self.state) {
            if let Some(parent) = self.state_path.parent() {
                let _ = tokio::fs::create_dir_all(parent).await;
            }
            let _ = tokio::fs::write(&self.state_path, json).await;
        }
    }

    /// 启动后台更新检查（返回 JoinHandle）
    pub fn start_background_check(
        updater: Arc<Mutex<Self>>,
        installed: Vec<(String, String)>,
    ) -> tokio::task::JoinHandle<()> {
        tokio::spawn(async move {
            loop {
                {
                    let mut u = updater.lock().await;
                    if u.should_check() {
                        match u.check_updates(&installed).await {
                            Ok(result) => {
                                if !result.updates.is_empty() {
                                    tracing::info!(
                                        "Found {} plugin updates available",
                                        result.updates.len()
                                    );
                                }
                            }
                            Err(e) => {
                                tracing::warn!("Auto-update check failed: {}", e);
                            }
                        }
                    }
                }
                tokio::time::sleep(Duration::from_secs(3600)).await;
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config() {
        let config = AutoUpdateConfig::default();
        assert!(config.enabled);
        assert!(!config.auto_install);
        assert_eq!(config.check_interval_secs, DEFAULT_CHECK_INTERVAL_SECS);
    }

    #[test]
    fn test_should_check() {
        let config = AutoUpdateConfig {
            enabled: true,
            check_interval_secs: 0,
            ..Default::default()
        };
        let registry = Arc::new(Mutex::new(OfficialRegistry::new("/tmp/test")));
        let updater = AutoUpdater::new(config, "/tmp/test-state", registry);
        assert!(updater.should_check());
    }

    #[test]
    fn test_should_check_disabled() {
        let config = AutoUpdateConfig {
            enabled: false,
            ..Default::default()
        };
        let registry = Arc::new(Mutex::new(OfficialRegistry::new("/tmp/test")));
        let updater = AutoUpdater::new(config, "/tmp/test-state", registry);
        assert!(!updater.should_check());
    }

    #[test]
    fn test_update_state_default() {
        let state = UpdateState::default();
        assert_eq!(state.last_check, 0);
        assert!(state.pending_updates.is_empty());
        assert!(state.dismissed.is_empty());
    }
}
