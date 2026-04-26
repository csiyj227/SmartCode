//! Query loop orchestration module.
//!
//! This module contains the core query loop engine, token budgeting,
//! stop hook evaluation, and continuation logic. It coordinates how
//! each model interaction turn is managed, when to compact context,
//! and when to stop.

pub mod config;
pub mod engine;
pub mod stop_hooks;
pub mod token_budget;
