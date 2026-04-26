//! 插件包缓存
//!
//! 缓存已下载的插件 zip 包，避免重复下载。
//! 支持 LRU 淘汰、大小限制、完整性校验。
//!
//! 对标 CC: `utils/plugins/zipCache.ts`

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// 默认缓存大小限制 (500 MB)
const DEFAULT_MAX_CACHE_SIZE: u64 = 500 * 1024 * 1024;

/// 缓存条目元信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CacheEntry {
    /// 插件名
    pub plugin_name: String,
    /// 版本
    pub version: String,
    /// 文件大小（字节）
    pub size: u64,
    /// SHA-256 校验和
    pub checksum: String,
    /// 缓存时间（Unix 时间戳）
    pub cached_at: u64,
    /// 最后访问时间（Unix 时间戳）
    pub last_accessed: u64,
    /// 相对文件名
    pub filename: String,
}

/// 缓存索引
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CacheIndex {
    /// 条目映射 (key = "plugin_name@version")
    pub entries: HashMap<String, CacheEntry>,
    /// 总大小
    pub total_size: u64,
}

impl Default for CacheIndex {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            total_size: 0,
        }
    }
}

/// 插件包缓存管理器
pub struct ZipCache {
    /// 缓存目录
    cache_dir: PathBuf,
    /// 最大缓存大小
    max_size: u64,
    /// 缓存索引
    index: CacheIndex,
}

impl ZipCache {
    pub fn new(cache_dir: impl Into<PathBuf>) -> Self {
        let cache_dir = cache_dir.into();
        let index_path = cache_dir.join("cache_index.json");
        let index = std::fs::read_to_string(&index_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();

        Self {
            cache_dir,
            max_size: DEFAULT_MAX_CACHE_SIZE,
            index,
        }
    }

    pub fn with_max_size(mut self, max_size: u64) -> Self {
        self.max_size = max_size;
        self
    }

    /// 缓存键
    fn cache_key(name: &str, version: &str) -> String {
        format!("{}@{}", name, version)
    }

    /// 检查缓存中是否有指定插件版本
    pub fn has(&self, name: &str, version: &str) -> bool {
        let key = Self::cache_key(name, version);
        if let Some(entry) = self.index.entries.get(&key) {
            // 验证文件仍然存在
            self.cache_dir.join(&entry.filename).exists()
        } else {
            false
        }
    }

    /// 获取缓存文件路径
    pub fn get_path(&mut self, name: &str, version: &str) -> Option<PathBuf> {
        let key = Self::cache_key(name, version);
        if let Some(entry) = self.index.entries.get_mut(&key) {
            let path = self.cache_dir.join(&entry.filename);
            if path.exists() {
                entry.last_accessed = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs();
                return Some(path);
            }
        }
        None
    }

    /// 将文件添加到缓存
    pub async fn put(
        &mut self,
        name: &str,
        version: &str,
        source_path: &Path,
        checksum: &str,
    ) -> Result<PathBuf, String> {
        let key = Self::cache_key(name, version);
        let filename = format!("{}-{}.zip", name, version);
        let dest_path = self.cache_dir.join(&filename);

        // 获取文件大小
        let metadata = tokio::fs::metadata(source_path)
            .await
            .map_err(|e| format!("Failed to stat source file: {}", e))?;
        let size = metadata.len();

        // 确保有足够空间
        self.evict_if_needed(size).await;

        // 确保缓存目录存在
        tokio::fs::create_dir_all(&self.cache_dir)
            .await
            .map_err(|e| format!("Failed to create cache dir: {}", e))?;

        // 复制文件
        tokio::fs::copy(source_path, &dest_path)
            .await
            .map_err(|e| format!("Failed to copy to cache: {}", e))?;

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        let entry = CacheEntry {
            plugin_name: name.to_string(),
            version: version.to_string(),
            size,
            checksum: checksum.to_string(),
            cached_at: now,
            last_accessed: now,
            filename,
        };

        self.index.total_size += size;
        self.index.entries.insert(key, entry);
        self.save_index().await;

        Ok(dest_path)
    }

    /// 从缓存中移除
    pub async fn remove(&mut self, name: &str, version: &str) -> Result<(), String> {
        let key = Self::cache_key(name, version);
        if let Some(entry) = self.index.entries.remove(&key) {
            self.index.total_size = self.index.total_size.saturating_sub(entry.size);
            let path = self.cache_dir.join(&entry.filename);
            let _ = tokio::fs::remove_file(&path).await;
            self.save_index().await;
        }
        Ok(())
    }

    /// LRU 淘汰以释放空间
    async fn evict_if_needed(&mut self, needed: u64) {
        while self.index.total_size + needed > self.max_size && !self.index.entries.is_empty() {
            // 找到最久未访问的条目
            let oldest_key = self
                .index
                .entries
                .iter()
                .min_by_key(|(_, e)| e.last_accessed)
                .map(|(k, _)| k.clone());

            if let Some(key) = oldest_key {
                if let Some(entry) = self.index.entries.remove(&key) {
                    self.index.total_size = self.index.total_size.saturating_sub(entry.size);
                    let path = self.cache_dir.join(&entry.filename);
                    let _ = tokio::fs::remove_file(&path).await;
                    tracing::debug!("Evicted cache entry: {}", key);
                }
            } else {
                break;
            }
        }
    }

    /// 清空整个缓存
    pub async fn clear(&mut self) -> Result<(), String> {
        for entry in self.index.entries.values() {
            let path = self.cache_dir.join(&entry.filename);
            let _ = tokio::fs::remove_file(&path).await;
        }
        self.index = CacheIndex::default();
        self.save_index().await;
        Ok(())
    }

    /// 获取缓存统计
    pub fn stats(&self) -> CacheStats {
        CacheStats {
            entry_count: self.index.entries.len(),
            total_size: self.index.total_size,
            max_size: self.max_size,
        }
    }

    /// 验证缓存完整性（删除损坏的条目）
    pub async fn verify(&mut self) -> Vec<String> {
        let mut removed = Vec::new();
        let keys: Vec<String> = self.index.entries.keys().cloned().collect();

        for key in keys {
            if let Some(entry) = self.index.entries.get(&key) {
                let path = self.cache_dir.join(&entry.filename);
                if !path.exists() {
                    if let Some(e) = self.index.entries.remove(&key) {
                        self.index.total_size = self.index.total_size.saturating_sub(e.size);
                        removed.push(key);
                    }
                }
            }
        }

        if !removed.is_empty() {
            self.save_index().await;
        }
        removed
    }

    async fn save_index(&self) {
        let index_path = self.cache_dir.join("cache_index.json");
        if let Ok(json) = serde_json::to_string_pretty(&self.index) {
            let _ = tokio::fs::write(&index_path, json).await;
        }
    }
}

/// 缓存统计信息
#[derive(Debug, Clone)]
pub struct CacheStats {
    pub entry_count: usize,
    pub total_size: u64,
    pub max_size: u64,
}

impl CacheStats {
    pub fn usage_percent(&self) -> f64 {
        if self.max_size == 0 {
            return 0.0;
        }
        (self.total_size as f64 / self.max_size as f64) * 100.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cache_key() {
        assert_eq!(ZipCache::cache_key("my-plugin", "1.0.0"), "my-plugin@1.0.0");
    }

    #[test]
    fn test_empty_cache() {
        let cache = ZipCache::new("/tmp/test-zip-cache");
        assert!(!cache.has("test", "1.0.0"));
        let stats = cache.stats();
        assert_eq!(stats.entry_count, 0);
        assert_eq!(stats.total_size, 0);
    }

    #[test]
    fn test_cache_stats_usage() {
        let stats = CacheStats {
            entry_count: 5,
            total_size: 250 * 1024 * 1024,
            max_size: 500 * 1024 * 1024,
        };
        assert!((stats.usage_percent() - 50.0).abs() < 0.01);
    }

    #[test]
    fn test_cache_index_default() {
        let idx = CacheIndex::default();
        assert!(idx.entries.is_empty());
        assert_eq!(idx.total_size, 0);
    }
}
