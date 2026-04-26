//! 泛型状态存储
//!
//! 提供线程安全的状态容器，支持读取、更新和变更订阅。

use std::sync::Arc;
use tokio::sync::{broadcast, RwLock};

/// 泛型状态存储
///
/// 线程安全的状态容器，支持读取、更新和变更订阅。
///
/// # 示例
///
/// ```ignore
/// let store = Store::new(0u32);
/// store.set(42).await;
/// assert_eq!(store.get().await, 42);
/// ```
pub struct Store<T: Clone + Send + Sync + 'static> {
    /// 内部状态，使用 `Arc<RwLock<T>>` 保证线程安全
    inner: Arc<RwLock<T>>,
    /// 广播发送端，用于通知订阅者状态已变更
    tx: broadcast::Sender<()>,
}

impl<T: Clone + Send + Sync + 'static> Store<T> {
    /// 创建新的状态存储
    ///
    /// # 参数
    ///
    /// * `initial` - 初始状态值
    pub fn new(initial: T) -> Self {
        let (tx, _) = broadcast::channel(64);
        Self {
            inner: Arc::new(RwLock::new(initial)),
            tx,
        }
    }

    /// 获取当前状态的克隆
    ///
    /// 获取读锁并返回状态的克隆副本。
    pub async fn get(&self) -> T {
        let guard = self.inner.read().await;
        guard.clone()
    }

    /// 替换整个状态
    ///
    /// 获取写锁，替换状态值，并通知所有订阅者。
    ///
    /// # 参数
    ///
    /// * `value` - 新的状态值
    pub async fn set(&self, value: T) {
        {
            let mut guard = self.inner.write().await;
            *guard = value;
        }
        // 忽略发送失败（没有订阅者时会失败，这是正常的）
        let _ = self.tx.send(());
    }

    /// 通过闭包更新状态
    ///
    /// 获取写锁，将当前状态的可变引用传给闭包进行修改，然后通知所有订阅者。
    ///
    /// # 参数
    ///
    /// * `f` - 接收 `&mut T` 的闭包，用于就地修改状态
    pub async fn update<F: FnOnce(&mut T)>(&self, f: F) {
        {
            let mut guard = self.inner.write().await;
            f(&mut *guard);
        }
        let _ = self.tx.send(());
    }

    /// 订阅状态变更通知
    ///
    /// 返回一个 `broadcast::Receiver`，每当状态被修改时会收到 `()` 通知。
    pub fn subscribe(&self) -> broadcast::Receiver<()> {
        self.tx.subscribe()
    }

    /// 读取状态并返回派生值
    ///
    /// 获取读锁，将状态的不可变引用传给闭包，返回闭包的计算结果。
    /// 适用于从状态中提取部分数据或计算派生值。
    ///
    /// # 参数
    ///
    /// * `f` - 接收 `&T` 的闭包，返回派生值 `R`
    pub async fn with<F, R>(&self, f: F) -> R
    where
        F: FnOnce(&T) -> R,
    {
        let guard = self.inner.read().await;
        f(&*guard)
    }
}

impl<T: Clone + Send + Sync + 'static> Clone for Store<T> {
    /// 克隆状态存储
    ///
    /// 克隆后的存储与原存储共享同一份内部状态和广播通道，
    /// 对任意一个的修改都会反映到所有克隆体。
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
            tx: self.tx.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试基本的 get/set 操作
    #[tokio::test]
    async fn test_store_get_set() {
        let store = Store::new(0u32);
        assert_eq!(store.get().await, 0);

        store.set(42).await;
        assert_eq!(store.get().await, 42);

        store.set(100).await;
        assert_eq!(store.get().await, 100);
    }

    /// 测试通过闭包更新状态
    #[tokio::test]
    async fn test_store_update() {
        let store = Store::new(vec![1, 2, 3]);

        store.update(|v| v.push(4)).await;
        assert_eq!(store.get().await, vec![1, 2, 3, 4]);

        store.update(|v| v.retain(|x| *x > 2)).await;
        assert_eq!(store.get().await, vec![3, 4]);
    }

    /// 测试 with 方法读取派生值
    #[tokio::test]
    async fn test_store_with() {
        let store = Store::new(vec![10, 20, 30]);

        let sum = store.with(|v| v.iter().sum::<i32>()).await;
        assert_eq!(sum, 60);

        let len = store.with(|v| v.len()).await;
        assert_eq!(len, 3);
    }

    /// 测试克隆后的 Store 共享状态
    #[tokio::test]
    async fn test_store_clone_shares_state() {
        let store1 = Store::new(String::from("hello"));
        let store2 = store1.clone();

        // 通过 store1 修改，store2 能看到变更
        store1.set(String::from("world")).await;
        assert_eq!(store2.get().await, "world");

        // 通过 store2 修改，store1 也能看到变更
        store2.update(|s| s.push_str("!")).await;
        assert_eq!(store1.get().await, "world!");
    }

    /// 测试订阅者能收到变更通知
    #[tokio::test]
    async fn test_store_subscribe() {
        let store = Store::new(0u32);
        let mut rx = store.subscribe();

        // set 应触发通知
        store.set(1).await;
        assert!(rx.recv().await.is_ok());

        // update 也应触发通知
        store.update(|v| *v += 1).await;
        assert!(rx.recv().await.is_ok());

        // 验证最终状态
        assert_eq!(store.get().await, 2);
    }
}
