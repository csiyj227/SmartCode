use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

/// 带 TTL 的通用内存缓存
///
/// 线程安全、异步友好，支持：
/// - 容量上限 (LRU 淘汰)
/// - TTL 自动过期
/// - 命中率统计
pub struct Cache<K, V> {
    inner: Arc<RwLock<CacheInner<K, V>>>,
}

struct CacheEntry<V> {
    value: V,
    created_at: Instant,
    last_accessed: Instant,
    access_count: u64,
}

struct CacheInner<K, V> {
    entries: HashMap<K, CacheEntry<V>>,
    max_capacity: usize,
    ttl: Duration,
    hits: u64,
    misses: u64,
}

impl<K: Eq + Hash + Clone, V: Clone> Cache<K, V> {
    pub fn new(max_capacity: usize, ttl: Duration) -> Self {
        Self {
            inner: Arc::new(RwLock::new(CacheInner {
                entries: HashMap::new(),
                max_capacity,
                ttl,
                hits: 0,
                misses: 0,
            })),
        }
    }

    /// 获取缓存值
    pub async fn get(&self, key: &K) -> Option<V> {
        let mut inner = self.inner.write().await;
        let ttl = inner.ttl;

        // 先检查是否存在且过期
        let expired = inner.entries.get(key)
            .map(|e| e.created_at.elapsed() > ttl)
            .unwrap_or(false);

        if expired {
            inner.entries.remove(key);
            inner.misses += 1;
            return None;
        }

        if let Some(entry) = inner.entries.get_mut(key) {
            entry.last_accessed = Instant::now();
            entry.access_count += 1;
            let value = entry.value.clone();
            inner.hits += 1;
            Some(value)
        } else {
            inner.misses += 1;
            None
        }
    }

    /// 写入缓存
    pub async fn set(&self, key: K, value: V) {
        let mut inner = self.inner.write().await;

        // 容量检查 — LRU 淘汰
        if inner.entries.len() >= inner.max_capacity && !inner.entries.contains_key(&key) {
            Self::evict_lru(&mut inner);
        }

        inner.entries.insert(key, CacheEntry {
            value,
            created_at: Instant::now(),
            last_accessed: Instant::now(),
            access_count: 0,
        });
    }

    /// 删除缓存项
    pub async fn remove(&self, key: &K) -> Option<V> {
        let mut inner = self.inner.write().await;
        inner.entries.remove(key).map(|e| e.value)
    }

    /// 清空缓存
    pub async fn clear(&self) {
        let mut inner = self.inner.write().await;
        inner.entries.clear();
        inner.hits = 0;
        inner.misses = 0;
    }

    /// 获取缓存统计
    pub async fn stats(&self) -> CacheStats {
        let inner = self.inner.read().await;
        let total = inner.hits + inner.misses;
        CacheStats {
            size: inner.entries.len(),
            capacity: inner.max_capacity,
            hits: inner.hits,
            misses: inner.misses,
            hit_rate: if total > 0 { inner.hits as f64 / total as f64 } else { 0.0 },
        }
    }

    /// 清理过期条目
    pub async fn cleanup_expired(&self) -> usize {
        let mut inner = self.inner.write().await;
        let ttl = inner.ttl;
        let before = inner.entries.len();
        inner.entries.retain(|_, entry| entry.created_at.elapsed() <= ttl);
        before - inner.entries.len()
    }

    /// LRU 淘汰：移除最久未访问的条目
    fn evict_lru(inner: &mut CacheInner<K, V>) {
        if inner.entries.is_empty() {
            return;
        }
        // 找到最久未访问的 key
        let lru_key = inner.entries.iter()
            .min_by_key(|(_, entry)| entry.last_accessed)
            .map(|(k, _)| k.clone());
        if let Some(key) = lru_key {
            inner.entries.remove(&key);
        }
    }
}

impl<K: Eq + Hash + Clone, V: Clone> Clone for Cache<K, V> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

/// 缓存统计信息
#[derive(Debug, Clone)]
pub struct CacheStats {
    pub size: usize,
    pub capacity: usize,
    pub hits: u64,
    pub misses: u64,
    pub hit_rate: f64,
}

/// 文件内容缓存 — 优化重复文件读取
///
/// 工具执行中经常需要多次读取同一文件（如 FileRead + FileEdit 场景）。
/// 此缓存避免重复磁盘 I/O。
pub struct FileCache {
    cache: Cache<String, FileCacheEntry>,
}

#[derive(Clone)]
struct FileCacheEntry {
    content: String,
    modified_at: std::time::SystemTime,
    size: u64,
}

impl FileCache {
    pub fn new() -> Self {
        Self {
            // 最多缓存 200 个文件，TTL 30 秒
            cache: Cache::new(200, Duration::from_secs(30)),
        }
    }

    /// 读取文件（带缓存）
    pub async fn read(&self, path: &str) -> anyhow::Result<String> {
        // 检查文件是否被修改
        let metadata = tokio::fs::metadata(path).await?;
        let modified = metadata.modified()?;
        let size = metadata.len();

        // 尝试缓存命中
        if let Some(entry) = self.cache.get(&path.to_string()).await {
            if entry.modified_at == modified && entry.size == size {
                return Ok(entry.content);
            }
        }

        // 缓存未命中，读取文件
        let content = tokio::fs::read_to_string(path).await?;
        self.cache.set(path.to_string(), FileCacheEntry {
            content: content.clone(),
            modified_at: modified,
            size,
        }).await;

        Ok(content)
    }

    /// 使文件缓存失效（编辑后调用）
    pub async fn invalidate(&self, path: &str) {
        self.cache.remove(&path.to_string()).await;
    }

    /// 获取统计信息
    pub async fn stats(&self) -> CacheStats {
        self.cache.stats().await
    }
}

/// HTTP 连接池配置
///
/// reqwest 已内置连接池，此模块提供统一的客户端配置。
pub fn create_optimized_client() -> reqwest::Client {
    reqwest::Client::builder()
        // 连接池配置
        .pool_max_idle_per_host(10)
        .pool_idle_timeout(Duration::from_secs(90))
        // 超时配置
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(120))
        // HTTP/2 复用
        .http2_prior_knowledge()
        // 启用 gzip 压缩
        .gzip(true)
        // User-Agent
        .user_agent(format!("SmartCode/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_cache_basic() {
        let cache: Cache<String, String> = Cache::new(10, Duration::from_secs(60));

        cache.set("key1".to_string(), "value1".to_string()).await;
        assert_eq!(cache.get(&"key1".to_string()).await, Some("value1".to_string()));
        assert_eq!(cache.get(&"key2".to_string()).await, None);

        let stats = cache.stats().await;
        assert_eq!(stats.hits, 1);
        assert_eq!(stats.misses, 1);
    }

    #[tokio::test]
    async fn test_cache_lru_eviction() {
        let cache: Cache<i32, i32> = Cache::new(3, Duration::from_secs(60));

        cache.set(1, 10).await;
        cache.set(2, 20).await;
        cache.set(3, 30).await;

        // 访问 1 和 3，让 2 成为 LRU
        let _ = cache.get(&1).await;
        let _ = cache.get(&3).await;

        // 插入第 4 个，应淘汰 2
        cache.set(4, 40).await;

        assert_eq!(cache.get(&1).await, Some(10));
        assert_eq!(cache.get(&2).await, None); // 被淘汰
        assert_eq!(cache.get(&3).await, Some(30));
        assert_eq!(cache.get(&4).await, Some(40));
    }

    #[tokio::test]
    async fn test_cache_ttl_expiry() {
        let cache: Cache<String, String> = Cache::new(10, Duration::from_millis(50));

        cache.set("key".to_string(), "value".to_string()).await;
        assert_eq!(cache.get(&"key".to_string()).await, Some("value".to_string()));

        // 等待过期
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(cache.get(&"key".to_string()).await, None);
    }

    #[tokio::test]
    async fn test_cache_remove() {
        let cache: Cache<String, i32> = Cache::new(10, Duration::from_secs(60));
        cache.set("a".into(), 1).await;
        let removed = cache.remove(&"a".into()).await;
        assert_eq!(removed, Some(1));
        assert_eq!(cache.get(&"a".into()).await, None);
    }

    #[tokio::test]
    async fn test_cache_remove_nonexistent() {
        let cache: Cache<String, i32> = Cache::new(10, Duration::from_secs(60));
        let removed = cache.remove(&"missing".into()).await;
        assert!(removed.is_none());
    }

    #[tokio::test]
    async fn test_cache_clear() {
        let cache: Cache<i32, i32> = Cache::new(10, Duration::from_secs(60));
        cache.set(1, 10).await;
        cache.set(2, 20).await;
        cache.set(3, 30).await;
        cache.clear().await;
        // After clear, stats are reset
        let stats = cache.stats().await;
        assert_eq!(stats.size, 0);
        assert_eq!(stats.hits, 0);
        assert_eq!(stats.misses, 0);
        // Gets after clear should miss
        assert_eq!(cache.get(&1).await, None);
        assert_eq!(cache.get(&2).await, None);
    }

    #[tokio::test]
    async fn test_cache_stats_hit_rate() {
        let cache: Cache<i32, i32> = Cache::new(10, Duration::from_secs(60));
        cache.set(1, 10).await;
        // 2 hits
        let _ = cache.get(&1).await;
        let _ = cache.get(&1).await;
        // 1 miss
        let _ = cache.get(&99).await;
        let stats = cache.stats().await;
        assert_eq!(stats.hits, 2);
        assert_eq!(stats.misses, 1);
        assert!((stats.hit_rate - 2.0 / 3.0).abs() < 0.01);
    }

    #[tokio::test]
    async fn test_cache_stats_empty() {
        let cache: Cache<i32, i32> = Cache::new(10, Duration::from_secs(60));
        let stats = cache.stats().await;
        assert_eq!(stats.size, 0);
        assert_eq!(stats.hit_rate, 0.0);
    }

    #[tokio::test]
    async fn test_cache_overwrite_same_key() {
        let cache: Cache<String, String> = Cache::new(10, Duration::from_secs(60));
        cache.set("k".into(), "v1".into()).await;
        cache.set("k".into(), "v2".into()).await;
        assert_eq!(cache.get(&"k".into()).await, Some("v2".into()));
        let stats = cache.stats().await;
        assert_eq!(stats.size, 1);
    }

    #[tokio::test]
    async fn test_cache_cleanup_expired() {
        let cache: Cache<i32, i32> = Cache::new(10, Duration::from_millis(30));
        cache.set(1, 10).await;
        cache.set(2, 20).await;
        tokio::time::sleep(Duration::from_millis(60)).await;
        // Add a fresh entry
        let cache2: Cache<i32, i32> = Cache::new(10, Duration::from_millis(30));
        cache2.set(1, 10).await;
        cache2.set(2, 20).await;
        tokio::time::sleep(Duration::from_millis(60)).await;
        let cleaned = cache2.cleanup_expired().await;
        assert_eq!(cleaned, 2);
        assert_eq!(cache2.get(&1).await, None);
    }

    #[tokio::test]
    async fn test_cache_lru_eviction_order() {
        // With capacity 2, oldest unused gets evicted
        let cache: Cache<&str, i32> = Cache::new(2, Duration::from_secs(60));
        cache.set("a", 1).await;
        cache.set("b", 2).await;
        // Access "a" to make "b" the LRU
        let _ = cache.get(&"a").await;
        // Insert "c" — should evict "b"
        cache.set("c", 3).await;
        assert_eq!(cache.get(&"a").await, Some(1));
        assert_eq!(cache.get(&"b").await, None);
        assert_eq!(cache.get(&"c").await, Some(3));
    }

    #[tokio::test]
    async fn test_cache_capacity_one() {
        let cache: Cache<i32, i32> = Cache::new(1, Duration::from_secs(60));
        cache.set(1, 10).await;
        cache.set(2, 20).await;
        // Only the latest should remain
        assert_eq!(cache.get(&2).await, Some(20));
        let stats = cache.stats().await;
        assert_eq!(stats.size, 1);
    }

    #[tokio::test]
    async fn test_cache_clone_shares_state() {
        let cache1: Cache<i32, i32> = Cache::new(10, Duration::from_secs(60));
        let cache2 = cache1.clone();
        cache1.set(1, 100).await;
        assert_eq!(cache2.get(&1).await, Some(100));
    }

    #[tokio::test]
    async fn test_file_cache_new() {
        let fc = FileCache::new();
        let stats = fc.stats().await;
        assert_eq!(stats.size, 0);
    }

    #[tokio::test]
    async fn test_file_cache_read_and_cache() {
        let fc = FileCache::new();
        let tmp = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(tmp.path(), "hello").unwrap();

        let content = fc.read(tmp.path().to_str().unwrap()).await.unwrap();
        assert_eq!(content, "hello");

        // Second read should be cached
        let content2 = fc.read(tmp.path().to_str().unwrap()).await.unwrap();
        assert_eq!(content2, "hello");
        let stats = fc.stats().await;
        assert_eq!(stats.hits, 1);
    }

    #[tokio::test]
    async fn test_file_cache_invalidate() {
        let fc = FileCache::new();
        let tmp = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(tmp.path(), "data").unwrap();

        let _ = fc.read(tmp.path().to_str().unwrap()).await.unwrap();
        fc.invalidate(tmp.path().to_str().unwrap()).await;
        let stats = fc.stats().await;
        assert_eq!(stats.size, 0);
    }

    #[tokio::test]
    async fn test_file_cache_read_nonexistent() {
        let fc = FileCache::new();
        let result = fc.read("/tmp/nonexistent_smartcode_test_file_xyz").await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_create_optimized_client() {
        let client = create_optimized_client();
        // Just verify it creates without panicking
        assert!(format!("{:?}", client).contains("Client"));
    }
}
