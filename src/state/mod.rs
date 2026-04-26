//! SmartCode 全局状态管理
//!
//! 提供集中式、线程安全的状态存储，支持订阅变更通知。

pub mod app_state;
pub mod events;
pub mod selectors;
pub mod store;

pub use app_state::AppState;
pub use events::StateChange;
pub use store::Store;
