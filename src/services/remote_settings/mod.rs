//! 远程配置管理
//!
//! 定期从远程服务器获取配置并与本地合并。
//!
//! 对标 CC: `services/remoteManagedSettings/`

pub mod fetcher;
pub mod merger;
pub mod security;

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// 远程配置项
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteSetting {
    pub key: String,
    pub value: serde_json::Value,
    pub source: SettingSource,
    pub version: u64,
    pub updated_at: String,
}

/// 配置来源
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SettingSource {
    Local,
    Remote,
    Override,
}

/// 远程配置管理器
pub struct RemoteSettingsManager {
    /// 配置存储
    settings: HashMap<String, RemoteSetting>,
    /// 远程端点
    endpoint: String,
    /// 上次拉取时间
    last_fetch: Option<Instant>,
    /// 拉取间隔
    fetch_interval: Duration,
    /// 是否启用
    enabled: bool,
}

impl RemoteSettingsManager {
    pub fn new(endpoint: impl Into<String>) -> Self {
        Self {
            settings: HashMap::new(),
            endpoint: endpoint.into(),
            last_fetch: None,
            fetch_interval: Duration::from_secs(300), // 5分钟
            enabled: true,
        }
    }

    /// 获取配置值
    pub fn get(&self, key: &str) -> Option<&RemoteSetting> {
        self.settings.get(key)
    }

    /// 设置本地覆盖
    pub fn set_override(&mut self, key: String, value: serde_json::Value) {
        self.settings.insert(
            key.clone(),
            RemoteSetting {
                key,
                value,
                source: SettingSource::Override,
                version: 0,
                updated_at: String::new(),
            },
        );
    }

    /// 是否需要拉取
    pub fn needs_fetch(&self) -> bool {
        if !self.enabled {
            return false;
        }
        match self.last_fetch {
            None => true,
            Some(t) => t.elapsed() >= self.fetch_interval,
        }
    }

    /// 应用远程配置（由 fetcher 调用）
    pub fn apply_remote(&mut self, remote: Vec<RemoteSetting>) {
        for setting in remote {
            // 不覆盖本地 Override
            if let Some(existing) = self.settings.get(&setting.key) {
                if existing.source == SettingSource::Override {
                    continue;
                }
            }
            self.settings.insert(setting.key.clone(), setting);
        }
        self.last_fetch = Some(Instant::now());
    }

    /// 列出所有配置
    pub fn list(&self) -> Vec<&RemoteSetting> {
        self.settings.values().collect()
    }

    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_get_set() {
        let mut mgr = RemoteSettingsManager::new("https://api.example.com/settings");
        mgr.set_override("theme".to_string(), json!("dark"));
        let setting = mgr.get("theme").unwrap();
        assert_eq!(setting.value, json!("dark"));
        assert_eq!(setting.source, SettingSource::Override);
    }

    #[test]
    fn test_apply_remote_respects_override() {
        let mut mgr = RemoteSettingsManager::new("");
        mgr.set_override("theme".to_string(), json!("dark"));

        mgr.apply_remote(vec![RemoteSetting {
            key: "theme".to_string(),
            value: json!("light"),
            source: SettingSource::Remote,
            version: 1,
            updated_at: String::new(),
        }]);

        // Override should be preserved
        assert_eq!(mgr.get("theme").unwrap().value, json!("dark"));
    }

    #[test]
    fn test_needs_fetch() {
        let mgr = RemoteSettingsManager::new("");
        assert!(mgr.needs_fetch());
    }
}
