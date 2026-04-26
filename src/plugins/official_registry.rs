//! 官方插件注册表
//!
//! 与 GCS（或其他存储后端）上的官方插件注册表交互。
//! 提供插件列表同步、版本检查、元数据缓存等功能。
//!
//! 对标 CC: `utils/plugins/officialPlugins.ts`

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// 官方插件注册表 URL
pub const OFFICIAL_REGISTRY_URL: &str = "https://registry.smartcode.dev/plugins";

/// 注册表缓存有效期（默认 1 小时）
const CACHE_TTL_SECS: u64 = 3600;

/// 官方插件条目
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfficialPluginEntry {
    /// 插件唯一标识
    pub id: String,
    /// 显示名称
    pub name: String,
    /// 描述
    pub description: String,
    /// 最新版本
    pub latest_version: String,
    /// 所有可用版本
    pub available_versions: Vec<String>,
    /// 作者
    pub author: String,
    /// 下载 URL 模板（{version} 占位符）
    pub download_url_template: String,
    /// SHA-256 校验和映射（version → checksum）
    pub checksums: HashMap<String, String>,
    /// 是否官方认证
    pub verified: bool,
    /// 标签
    #[serde(default)]
    pub tags: Vec<String>,
    /// 依赖
    #[serde(default)]
    pub dependencies: HashMap<String, String>,
    /// 下载次数
    #[serde(default)]
    pub downloads: u64,
    /// 最后更新时间（Unix 时间戳）
    #[serde(default)]
    pub updated_at: u64,
}

impl OfficialPluginEntry {
    /// 获取指定版本的下载 URL
    pub fn download_url(&self, version: &str) -> String {
        self.download_url_template
            .replace("{version}", version)
    }

    /// 获取指定版本的校验和
    pub fn checksum(&self, version: &str) -> Option<&str> {
        self.checksums.get(version).map(|s| s.as_str())
    }
}

/// 注册表索引（本地缓存格式）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegistryIndex {
    /// 插件列表
    pub plugins: Vec<OfficialPluginEntry>,
    /// 索引版本
    pub index_version: u64,
    /// 最后同步时间（Unix 时间戳）
    pub last_synced: u64,
}

impl RegistryIndex {
    pub fn new() -> Self {
        Self {
            plugins: Vec::new(),
            index_version: 0,
            last_synced: 0,
        }
    }

    /// 检查缓存是否过期
    pub fn is_stale(&self) -> bool {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        now - self.last_synced > CACHE_TTL_SECS
    }

    /// 按名称查找插件
    pub fn find_plugin(&self, name: &str) -> Option<&OfficialPluginEntry> {
        self.plugins.iter().find(|p| p.id == name || p.name == name)
    }

    /// 搜索插件（按名称和描述模糊匹配）
    pub fn search(&self, query: &str) -> Vec<&OfficialPluginEntry> {
        let q = query.to_lowercase();
        self.plugins
            .iter()
            .filter(|p| {
                p.name.to_lowercase().contains(&q)
                    || p.description.to_lowercase().contains(&q)
                    || p.tags.iter().any(|t| t.to_lowercase().contains(&q))
            })
            .collect()
    }
}

/// 官方注册表客户端
pub struct OfficialRegistry {
    /// 注册表 URL
    registry_url: String,
    /// 本地缓存目录
    cache_dir: PathBuf,
    /// HTTP 客户端
    client: reqwest::Client,
    /// 内存缓存
    cached_index: Option<RegistryIndex>,
}

impl OfficialRegistry {
    pub fn new(cache_dir: impl Into<PathBuf>) -> Self {
        Self {
            registry_url: OFFICIAL_REGISTRY_URL.to_string(),
            cache_dir: cache_dir.into(),
            client: reqwest::Client::builder()
                .user_agent(format!("SmartCode/{}", env!("CARGO_PKG_VERSION")))
                .timeout(Duration::from_secs(30))
                .build()
                .unwrap_or_default(),
            cached_index: None,
        }
    }

    pub fn with_url(mut self, url: impl Into<String>) -> Self {
        self.registry_url = url.into();
        self
    }

    /// 确保索引已加载（优先使用缓存）
    pub async fn ensure_index(&mut self) -> Result<(), String> {
        // 检查内存缓存
        if let Some(ref idx) = self.cached_index {
            if !idx.is_stale() {
                return Ok(());
            }
        }

        // 尝试从磁盘缓存加载
        let cache_path = self.cache_dir.join("registry_index.json");
        if let Ok(data) = tokio::fs::read_to_string(&cache_path).await {
            if let Ok(idx) = serde_json::from_str::<RegistryIndex>(&data) {
                if !idx.is_stale() {
                    self.cached_index = Some(idx);
                    return Ok(());
                }
            }
        }

        // 从远程同步
        self.sync_index().await
    }

    /// 获取已加载的索引引用
    pub fn index(&self) -> Option<&RegistryIndex> {
        self.cached_index.as_ref()
    }

    /// 从远程注册表同步索引
    pub async fn sync_index(&mut self) -> Result<(), String> {
        let url = format!("{}/index.json", self.registry_url);
        let response = self
            .client
            .get(&url)
            .send()
            .await
            .map_err(|e| format!("Failed to fetch registry index: {}", e))?;

        if !response.status().is_success() {
            return Err(format!(
                "Registry returned HTTP {}",
                response.status().as_u16()
            ));
        }

        let body = response
            .text()
            .await
            .map_err(|e| format!("Failed to read response: {}", e))?;

        let mut index: RegistryIndex =
            serde_json::from_str(&body).map_err(|e| format!("Invalid registry index: {}", e))?;

        index.last_synced = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        // 写入磁盘缓存
        let cache_path = self.cache_dir.join("registry_index.json");
        if let Ok(()) = tokio::fs::create_dir_all(&self.cache_dir).await {
            let _ = tokio::fs::write(
                &cache_path,
                serde_json::to_string_pretty(&index).unwrap_or_default(),
            )
            .await;
        }

        self.cached_index = Some(index);
        Ok(())
    }

    /// 搜索官方插件
    pub async fn search(&mut self, query: &str) -> Result<Vec<OfficialPluginEntry>, String> {
        self.ensure_index().await?;
        let index = self.cached_index.as_ref().unwrap();
        Ok(index.search(query).into_iter().cloned().collect())
    }

    /// 获取插件详情
    pub async fn get_plugin(
        &mut self,
        name: &str,
    ) -> Result<Option<OfficialPluginEntry>, String> {
        self.ensure_index().await?;
        let index = self.cached_index.as_ref().unwrap();
        Ok(index.find_plugin(name).cloned())
    }

    /// 检查插件更新
    pub async fn check_updates(
        &mut self,
        installed: &[(String, String)], // (name, current_version)
    ) -> Result<Vec<PluginUpdate>, String> {
        self.ensure_index().await?;
        let index = self.cached_index.as_ref().unwrap();
        let mut updates = Vec::new();

        for (name, current_ver) in installed {
            if let Some(entry) = index.find_plugin(name) {
                if entry.latest_version != *current_ver {
                    updates.push(PluginUpdate {
                        plugin_name: name.clone(),
                        current_version: current_ver.clone(),
                        latest_version: entry.latest_version.clone(),
                        download_url: entry.download_url(&entry.latest_version),
                        checksum: entry
                            .checksum(&entry.latest_version)
                            .map(|s| s.to_string()),
                    });
                }
            }
        }

        Ok(updates)
    }

    /// 获取官方认证的插件列表
    pub async fn get_verified_plugins(&mut self) -> Result<Vec<OfficialPluginEntry>, String> {
        self.ensure_index().await?;
        let index = self.cached_index.as_ref().unwrap();
        Ok(index
            .plugins
            .iter()
            .filter(|p| p.verified)
            .cloned()
            .collect())
    }
}

/// 插件更新信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginUpdate {
    pub plugin_name: String,
    pub current_version: String,
    pub latest_version: String,
    pub download_url: String,
    pub checksum: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_registry_index_new() {
        let idx = RegistryIndex::new();
        assert!(idx.plugins.is_empty());
        assert!(idx.is_stale());
    }

    #[test]
    fn test_registry_index_search() {
        let idx = RegistryIndex {
            plugins: vec![
                OfficialPluginEntry {
                    id: "test-plugin".to_string(),
                    name: "Test Plugin".to_string(),
                    description: "A test plugin for unit testing".to_string(),
                    latest_version: "1.0.0".to_string(),
                    available_versions: vec!["1.0.0".to_string()],
                    author: "test".to_string(),
                    download_url_template: "https://example.com/{version}/test.zip".to_string(),
                    checksums: HashMap::new(),
                    verified: true,
                    tags: vec!["test".to_string()],
                    dependencies: HashMap::new(),
                    downloads: 100,
                    updated_at: 0,
                },
            ],
            index_version: 1,
            last_synced: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs(),
        };

        assert_eq!(idx.search("test").len(), 1);
        assert_eq!(idx.search("nonexistent").len(), 0);
        assert!(idx.find_plugin("test-plugin").is_some());
        assert!(idx.find_plugin("unknown").is_none());
    }

    #[test]
    fn test_download_url() {
        let entry = OfficialPluginEntry {
            id: "p".to_string(),
            name: "P".to_string(),
            description: String::new(),
            latest_version: "2.0.0".to_string(),
            available_versions: vec![],
            author: String::new(),
            download_url_template: "https://cdn.example.com/plugins/p/{version}/p.zip".to_string(),
            checksums: {
                let mut m = HashMap::new();
                m.insert("2.0.0".to_string(), "abc123".to_string());
                m
            },
            verified: false,
            tags: vec![],
            dependencies: HashMap::new(),
            downloads: 0,
            updated_at: 0,
        };

        assert_eq!(
            entry.download_url("2.0.0"),
            "https://cdn.example.com/plugins/p/2.0.0/p.zip"
        );
        assert_eq!(entry.checksum("2.0.0"), Some("abc123"));
        assert_eq!(entry.checksum("1.0.0"), None);
    }

    #[test]
    fn test_official_registry_creation() {
        let reg = OfficialRegistry::new("/tmp/test-cache");
        assert_eq!(reg.registry_url, OFFICIAL_REGISTRY_URL);
    }
}
