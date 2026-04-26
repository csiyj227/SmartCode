//! Swarm 多 Agent 协作系统
//!
//! 复刻 SmartCode 的 Agent Swarm：
//! Leader Agent 分配任务给多个 Teammate Agent 并行执行。
//!
//! 架构概览：
//! - Leader 通过 `registry` 管理 teammates 生命周期
//! - Teammates 通过 `mailbox` (JSONL 文件) 通信
//! - 权限请求通过 `permissions/` 目录同步
//! - 三种后端：tmux pane / iTerm2 session / in-process tokio task

pub mod types;
pub mod registry;
pub mod detection;
pub mod backend;
pub mod leader;
pub mod teammate;
pub mod in_process;
pub mod tmux_backend;
