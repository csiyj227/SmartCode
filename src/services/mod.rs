//! SmartCode 服务层
//!
//! 提供跨模块的业务逻辑抽象。

pub mod api;
pub mod compact;
pub mod tools;
pub mod session_memory;
pub mod mcp;
pub mod plugins;
pub mod analytics;
pub mod tips;
pub mod auto_dream;
pub mod oauth;
pub mod lsp;
pub mod telemetry;
pub mod settings_sync;
pub mod extract_memories;
pub mod agent_summary;
pub mod prompt_suggestion;
pub mod magic_docs;
pub mod diagnostics;
pub mod rate_limiter;
pub mod notifier;
pub mod policy_limits;
pub mod tool_summary;
pub mod session_persistence;
pub mod context_optimizer;
pub mod output_formatter;
pub mod conversation_replay;
pub mod file_watcher;
pub mod cost_report;
pub mod prompt_cache;
pub mod message_transform;
pub mod files_api;
pub mod remote_settings;
pub mod team_memory;
