//! SmartCode 费用追踪模块
//!
//! 按模型追踪 token 使用量和 USD 费用。

pub mod tracker;
pub mod format;
pub mod persistence;
pub mod budget;
pub mod report;

pub use tracker::CostTracker;
pub use budget::{BudgetManager, BudgetAlert, BudgetThresholds};
pub use report::{CostAnalytics, CostReport, ModelBreakdown, SessionCost, DailySpend};
