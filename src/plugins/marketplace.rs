use serde::{Deserialize, Serialize};

/// Marketplace 插件条目
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketplaceEntry {
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub downloads: u64,
    pub license: String,
    /// 插件包下载 URL
    pub download_url: String,
    /// SHA-256 校验和
    pub checksum: String,
    /// 标签
    #[serde(default)]
    pub tags: Vec<String>,
    /// 发布时间
    #[serde(default)]
    pub published_at: String,
}

/// 搜索结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResult {
    pub entries: Vec<MarketplaceEntry>,
    pub total: u64,
    pub page: u32,
    pub per_page: u32,
}

/// Marketplace 客户端 — 与插件注册中心交互
///
/// 提供插件搜索、信息获取、下载、发布等能力。
/// 使用 HTTP REST API 与远程注册中心通信。
pub struct Marketplace {
    pub registry_url: String,
    client: reqwest::Client,
}

impl Marketplace {
    pub fn new(registry_url: impl Into<String>) -> Self {
        Self {
            registry_url: registry_url.into(),
            client: reqwest::Client::builder()
                .user_agent(format!("SmartCode/{}", env!("CARGO_PKG_VERSION")))
                .timeout(std::time::Duration::from_secs(30))
                .build()
                .unwrap_or_default(),
        }
    }

    /// 搜索插件
    pub async fn search(&self, query: &str) -> anyhow::Result<SearchResult> {
        let url = format!("{}/api/v1/plugins/search", self.registry_url);
        let resp = self.client.get(&url)
            .query(&[("q", query), ("per_page", "20")])
            .send()
            .await
            .map_err(|e| anyhow::anyhow!("搜索请求失败: {}", e))?;

        if !resp.status().is_success() {
            anyhow::bail!(
                "Marketplace 搜索失败 (HTTP {}): {}",
                resp.status(),
                resp.text().await.unwrap_or_default()
            );
        }

        let result: SearchResult = resp.json().await
            .map_err(|e| anyhow::anyhow!("解析搜索结果失败: {}", e))?;
        Ok(result)
    }

    /// 获取单个插件信息
    pub async fn get_plugin(&self, name: &str) -> anyhow::Result<MarketplaceEntry> {
        let url = format!("{}/api/v1/plugins/{}", self.registry_url, name);
        let resp = self.client.get(&url)
            .send()
            .await
            .map_err(|e| anyhow::anyhow!("获取插件信息失败: {}", e))?;

        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            anyhow::bail!("插件 '{}' 在 Marketplace 中不存在", name);
        }

        if !resp.status().is_success() {
            anyhow::bail!(
                "获取插件信息失败 (HTTP {}): {}",
                resp.status(),
                resp.text().await.unwrap_or_default()
            );
        }

        let entry: MarketplaceEntry = resp.json().await
            .map_err(|e| anyhow::anyhow!("解析插件信息失败: {}", e))?;
        Ok(entry)
    }

    /// 下载插件归档包
    ///
    /// 下载后验证 SHA-256 校验和。
    pub async fn download_plugin(&self, name: &str, version: &str) -> anyhow::Result<Vec<u8>> {
        // 先获取元信息以得到下载 URL 和校验和
        let entry = self.get_plugin(name).await?;

        let download_url = if entry.download_url.is_empty() {
            format!(
                "{}/api/v1/plugins/{}/versions/{}/download",
                self.registry_url, name, version
            )
        } else {
            entry.download_url
        };

        tracing::info!("下载插件 '{}' v{} from {}", name, version, download_url);

        let resp = self.client.get(&download_url)
            .send()
            .await
            .map_err(|e| anyhow::anyhow!("下载插件失败: {}", e))?;

        if !resp.status().is_success() {
            anyhow::bail!("下载插件失败 (HTTP {})", resp.status());
        }

        let bytes = resp.bytes().await?.to_vec();

        // SHA-256 校验
        if !entry.checksum.is_empty() {
            use sha2::{Sha256, Digest};
            let mut hasher = Sha256::new();
            hasher.update(&bytes);
            let hash = format!("{:x}", hasher.finalize());
            if hash != entry.checksum {
                anyhow::bail!(
                    "插件校验失败: 期望 {}, 实际 {} (可能被篡改)",
                    entry.checksum,
                    hash
                );
            }
            tracing::debug!("插件 SHA-256 校验通过: {}", hash);
        }

        Ok(bytes)
    }

    /// 列出插件的所有版本
    pub async fn list_versions(&self, name: &str) -> anyhow::Result<Vec<String>> {
        let url = format!("{}/api/v1/plugins/{}/versions", self.registry_url, name);
        let resp = self.client.get(&url)
            .send()
            .await
            .map_err(|e| anyhow::anyhow!("获取版本列表失败: {}", e))?;

        if !resp.status().is_success() {
            anyhow::bail!("获取版本列表失败 (HTTP {})", resp.status());
        }

        let versions: Vec<String> = resp.json().await
            .map_err(|e| anyhow::anyhow!("解析版本列表失败: {}", e))?;
        Ok(versions)
    }

    /// 获取热门插件
    pub async fn popular(&self, limit: u32) -> anyhow::Result<Vec<MarketplaceEntry>> {
        let url = format!("{}/api/v1/plugins/popular", self.registry_url);
        let resp = self.client.get(&url)
            .query(&[("limit", &limit.to_string())])
            .send()
            .await
            .map_err(|e| anyhow::anyhow!("获取热门插件失败: {}", e))?;

        if !resp.status().is_success() {
            anyhow::bail!("获取热门插件失败 (HTTP {})", resp.status());
        }

        let entries: Vec<MarketplaceEntry> = resp.json().await?;
        Ok(entries)
    }
}

// ════════════════════════════════════════════════════════
// Cached Marketplace Client
// ════════════════════════════════════════════════════════

/// Configuration for the marketplace client with local caching.
#[derive(Debug, Clone)]
pub struct MarketplaceConfig {
    /// Remote registry URL.
    pub registry_url: String,
    /// Local cache directory for plugin metadata.
    pub cache_dir: std::path::PathBuf,
    /// Whether to automatically check for updates on search.
    pub auto_update: bool,
}

impl Default for MarketplaceConfig {
    fn default() -> Self {
        Self {
            registry_url: "https://registry.smartcode.dev".to_string(),
            cache_dir: std::path::PathBuf::from(".smart-code/marketplace-cache"),
            auto_update: false,
        }
    }
}

/// A plugin listing in the marketplace (local cache representation).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginListing {
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub downloads: u64,
    pub rating: f32,
    pub tags: Vec<String>,
    pub homepage: Option<String>,
    pub license: Option<String>,
}

/// Marketplace client with in-memory cache for fast local search.
pub struct MarketplaceClient {
    config: MarketplaceConfig,
    cache: std::collections::HashMap<String, Vec<PluginListing>>,
}

impl MarketplaceClient {
    /// Create a new marketplace client with the given configuration.
    pub fn new(config: MarketplaceConfig) -> Self {
        Self {
            config,
            cache: std::collections::HashMap::new(),
        }
    }

    /// Search cached listings by name or tag substring.
    ///
    /// Returns all listings whose name, description, or tags contain
    /// the query string (case-insensitive).
    pub fn search(&self, query: &str) -> Vec<&PluginListing> {
        let q = query.to_lowercase();
        self.cache
            .values()
            .flat_map(|listings| listings.iter())
            .filter(|listing| {
                listing.name.to_lowercase().contains(&q)
                    || listing.description.to_lowercase().contains(&q)
                    || listing.tags.iter().any(|t| t.to_lowercase().contains(&q))
            })
            .collect()
    }

    /// Get detailed info for a specific plugin by exact name.
    pub fn get_plugin_info(&self, name: &str) -> Option<&PluginListing> {
        self.cache
            .values()
            .flat_map(|listings| listings.iter())
            .find(|l| l.name == name)
    }

    /// Return featured / highest-download plugins from cache.
    pub fn list_featured(&self, limit: usize) -> Vec<&PluginListing> {
        let mut all: Vec<&PluginListing> = self.cache.values().flat_map(|v| v.iter()).collect();
        all.sort_by(|a, b| b.downloads.cmp(&a.downloads));
        all.truncate(limit);
        all
    }

    /// List plugins that match a given category (tag).
    pub fn list_by_category(&self, category: &str) -> Vec<&PluginListing> {
        let cat = category.to_lowercase();
        self.cache
            .values()
            .flat_map(|listings| listings.iter())
            .filter(|l| l.tags.iter().any(|t| t.to_lowercase() == cat))
            .collect()
    }

    /// Replace the in-memory cache with the given listings, keyed by category.
    ///
    /// In a real implementation this would fetch from the remote registry;
    /// here we accept pre-built data to allow testing without network.
    pub fn refresh_cache(&mut self, data: std::collections::HashMap<String, Vec<PluginListing>>) {
        self.cache = data;
    }

    /// Format a listing for human-readable display.
    pub fn format_listing(listing: &PluginListing) -> String {
        let stars = if listing.rating > 0.0 {
            format!(" ({:.1})", listing.rating)
        } else {
            String::new()
        };
        let tags_str = if listing.tags.is_empty() {
            String::new()
        } else {
            format!(" [{}]", listing.tags.join(", "))
        };
        format!(
            "{} v{} by {} - {}{}{} ({} downloads)",
            listing.name,
            listing.version,
            listing.author,
            listing.description,
            stars,
            tags_str,
            listing.downloads,
        )
    }

    /// Access the underlying config.
    pub fn config(&self) -> &MarketplaceConfig {
        &self.config
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_listing(name: &str, tag: &str) -> PluginListing {
        PluginListing {
            name: name.to_string(),
            version: "1.0.0".to_string(),
            description: format!("A {} plugin", name),
            author: "tester".to_string(),
            downloads: 100,
            rating: 4.5,
            tags: vec![tag.to_string()],
            homepage: Some("https://example.com".to_string()),
            license: Some("MIT".to_string()),
        }
    }

    fn make_client_with_data() -> MarketplaceClient {
        let config = MarketplaceConfig::default();
        let mut client = MarketplaceClient::new(config);
        let mut data = std::collections::HashMap::new();
        data.insert("lint".to_string(), vec![
            sample_listing("code-lint", "lint"),
            sample_listing("style-check", "lint"),
        ]);
        data.insert("format".to_string(), vec![
            sample_listing("auto-format", "format"),
        ]);
        client.refresh_cache(data);
        client
    }

    #[test]
    fn test_marketplace_client_search_by_name() {
        let client = make_client_with_data();
        let results = client.search("code-lint");
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].name, "code-lint");
    }

    #[test]
    fn test_marketplace_client_search_by_tag() {
        let client = make_client_with_data();
        let results = client.search("lint");
        assert_eq!(results.len(), 2);
    }

    #[test]
    fn test_marketplace_client_search_case_insensitive() {
        let client = make_client_with_data();
        let results = client.search("CODE-LINT");
        assert_eq!(results.len(), 1);
    }

    #[test]
    fn test_marketplace_client_search_no_results() {
        let client = make_client_with_data();
        let results = client.search("nonexistent");
        assert!(results.is_empty());
    }

    #[test]
    fn test_marketplace_client_get_plugin_info() {
        let client = make_client_with_data();
        let info = client.get_plugin_info("auto-format");
        assert!(info.is_some());
        assert_eq!(info.unwrap().name, "auto-format");
        assert!(client.get_plugin_info("nope").is_none());
    }

    #[test]
    fn test_marketplace_client_list_featured() {
        let client = make_client_with_data();
        let featured = client.list_featured(2);
        assert_eq!(featured.len(), 2);
    }

    #[test]
    fn test_marketplace_client_list_by_category() {
        let client = make_client_with_data();
        let lint_plugins = client.list_by_category("lint");
        assert_eq!(lint_plugins.len(), 2);
        let fmt_plugins = client.list_by_category("format");
        assert_eq!(fmt_plugins.len(), 1);
        let none = client.list_by_category("debug");
        assert!(none.is_empty());
    }

    #[test]
    fn test_marketplace_client_format_listing() {
        let listing = sample_listing("my-plugin", "tools");
        let formatted = MarketplaceClient::format_listing(&listing);
        assert!(formatted.contains("my-plugin"));
        assert!(formatted.contains("v1.0.0"));
        assert!(formatted.contains("tester"));
        assert!(formatted.contains("4.5"));
        assert!(formatted.contains("tools"));
    }

    #[test]
    fn test_marketplace_config_default() {
        let config = MarketplaceConfig::default();
        assert!(config.registry_url.contains("smartcode"));
        assert!(!config.auto_update);
    }

    #[test]
    fn test_plugin_listing_serde_roundtrip() {
        let listing = sample_listing("test-plugin", "test");
        let json = serde_json::to_string(&listing).unwrap();
        let parsed: PluginListing = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.name, "test-plugin");
        assert_eq!(parsed.rating, 4.5);
    }

    // ---- Original tests below ----

    #[test]
    fn test_marketplace_entry_serde() {
        let json = r#"{
            "name": "code-lint",
            "version": "1.2.0",
            "description": "A linting plugin",
            "author": "dev",
            "downloads": 5000,
            "license": "MIT",
            "download_url": "https://registry.example.com/code-lint-1.2.0.tar.gz",
            "checksum": "abc123",
            "tags": ["lint", "quality"],
            "published_at": "2024-01-01"
        }"#;
        let entry: MarketplaceEntry = serde_json::from_str(json).unwrap();
        assert_eq!(entry.name, "code-lint");
        assert_eq!(entry.downloads, 5000);
        assert_eq!(entry.tags, vec!["lint", "quality"]);
    }

    #[test]
    fn test_marketplace_entry_defaults() {
        let json = r#"{
            "name": "test",
            "version": "0.1",
            "description": "",
            "author": "",
            "downloads": 0,
            "license": "",
            "download_url": "",
            "checksum": ""
        }"#;
        let entry: MarketplaceEntry = serde_json::from_str(json).unwrap();
        assert!(entry.tags.is_empty());
        assert_eq!(entry.published_at, "");
    }

    #[test]
    fn test_search_result_serde() {
        let json = r#"{
            "entries": [],
            "total": 0,
            "page": 1,
            "per_page": 20
        }"#;
        let result: SearchResult = serde_json::from_str(json).unwrap();
        assert!(result.entries.is_empty());
        assert_eq!(result.total, 0);
        assert_eq!(result.per_page, 20);
    }

    #[test]
    fn test_marketplace_new() {
        let m = Marketplace::new("https://registry.test.dev");
        assert_eq!(m.registry_url, "https://registry.test.dev");
    }
}
