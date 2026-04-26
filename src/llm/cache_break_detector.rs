//! Prompt Cache Break Detection
//!
//! 复刻 SmartCode 的 promptCacheBreakDetection：
//! - 两阶段检测（请求前记录 hash，请求后比对 cache_read_tokens）
//! - 多维度 hash 追踪
//! - 缓存击穿原因分析

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::time::Instant;

/// 缓存击穿检测器
///
/// 在每次 LLM 请求前后记录状态，检测 prompt cache 是否有效。
/// 当 cache_read_tokens 显著下降时，判定为缓存击穿并记录原因。
#[derive(Debug)]
pub struct CacheBreakDetector {
    /// 上一次请求的快照（用于与当前请求比较）
    previous_snapshot: Option<PreCallSnapshot>,
    /// 当前请求的快照（record_pre_call 时填充）
    current_snapshot: Option<PreCallSnapshot>,
    /// 上一次的 cache_read_tokens
    last_cache_read_tokens: u64,
    /// 连续击穿次数
    consecutive_breaks: u32,
    /// 历史记录
    history: Vec<CacheBreakEvent>,
    /// 最大历史记录数
    max_history: usize,
}

/// 请求前快照
#[derive(Debug, Clone)]
struct PreCallSnapshot {
    /// 系统提示词 hash（不含 cache_control）
    system_hash: u64,
    /// 工具定义 hash（逐个 hash）
    tool_hashes: Vec<(String, u64)>,
    /// 模型名称
    model: String,
    /// 记录时间
    recorded_at: Instant,
}

/// 缓存击穿事件
#[derive(Debug, Clone)]
pub struct CacheBreakEvent {
    /// 击穿原因
    pub reason: CacheBreakReason,
    /// 之前的 cache_read_tokens
    pub previous_cache_tokens: u64,
    /// 当前的 cache_read_tokens
    pub current_cache_tokens: u64,
    /// token 下降比例
    pub drop_ratio: f64,
    /// 时间戳
    pub timestamp: Instant,
}

/// 缓存击穿原因
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CacheBreakReason {
    /// 系统提示词变化
    SystemPromptChanged,
    /// 工具定义变化
    ToolDefinitionChanged { tool_name: String },
    /// 模型变化
    ModelChanged,
    /// TTL 过期（5 分钟 ephemeral TTL）
    TtlExpired,
    /// 首次请求（没有前序缓存）
    FirstRequest,
    /// 原因不明（hash 未变但 cache 下降）
    Unknown,
}

impl std::fmt::Display for CacheBreakReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SystemPromptChanged => write!(f, "system prompt changed"),
            Self::ToolDefinitionChanged { tool_name } => write!(f, "tool '{}' definition changed", tool_name),
            Self::ModelChanged => write!(f, "model changed"),
            Self::TtlExpired => write!(f, "cache TTL expired (>5min)"),
            Self::FirstRequest => write!(f, "first request (no prior cache)"),
            Self::Unknown => write!(f, "unknown reason"),
        }
    }
}

impl CacheBreakDetector {
    pub fn new() -> Self {
        Self {
            previous_snapshot: None,
            current_snapshot: None,
            last_cache_read_tokens: 0,
            consecutive_breaks: 0,
            history: Vec::new(),
            max_history: 50,
        }
    }

    /// Phase 1: 请求前记录快照
    ///
    /// 在发送 LLM 请求前调用，记录当前系统提示词和工具定义的 hash。
    pub fn record_pre_call(
        &mut self,
        system_prompt: &str,
        tool_definitions: &[(String, String)],
        model: &str,
    ) {
        let system_hash = hash_string(system_prompt);
        let tool_hashes: Vec<(String, u64)> = tool_definitions
            .iter()
            .map(|(name, desc)| (name.clone(), hash_string(desc)))
            .collect();

        self.current_snapshot = Some(PreCallSnapshot {
            system_hash,
            tool_hashes,
            model: model.to_string(),
            recorded_at: Instant::now(),
        });
    }

    /// Phase 2: 请求后检测缓存击穿
    ///
    /// 在收到 LLM 响应后调用。比较 cache_read_tokens 变化，
    /// 如果显著下降则分析原因。
    ///
    /// 检测标准（复刻 SmartCode）：
    /// - token 下降 >5% AND 绝对下降 >2000 → 判定为击穿
    pub fn check_post_call(
        &mut self,
        cache_read_tokens: u64,
        _system_prompt: &str,
        _tool_definitions: &[(String, String)],
        _model: &str,
    ) -> Option<CacheBreakEvent> {
        let previous = self.last_cache_read_tokens;
        self.last_cache_read_tokens = cache_read_tokens;

        // 将当前快照提升为上一次快照（供下次比较）
        let current_snap = self.current_snapshot.take();
        let previous_snap = self.previous_snapshot.take();
        self.previous_snapshot = current_snap;

        // 首次请求
        if previous == 0 && cache_read_tokens == 0 {
            return None;
        }

        // 第一次有 cache，不算击穿
        if previous == 0 {
            return None;
        }

        let absolute_drop = previous.saturating_sub(cache_read_tokens);
        let drop_ratio = if previous > 0 {
            absolute_drop as f64 / previous as f64
        } else {
            0.0
        };

        // 检测标准：>5% 且 >2000 token 绝对下降
        if drop_ratio < 0.05 || absolute_drop < 2000 {
            self.consecutive_breaks = 0;
            return None;
        }

        // 缓存击穿！分析原因
        // 比较 previous_snapshot（现在是本次请求的）和 previous_snap（上次请求的）
        self.consecutive_breaks += 1;
        let reason = self.diagnose_snapshot_change(
            previous_snap.as_ref(),
            self.previous_snapshot.as_ref(),
        );

        let event = CacheBreakEvent {
            reason: reason.clone(),
            previous_cache_tokens: previous,
            current_cache_tokens: cache_read_tokens,
            drop_ratio,
            timestamp: Instant::now(),
        };

        tracing::warn!(
            "Prompt cache break detected: {} (cache tokens: {} → {}, drop: {:.1}%)",
            reason,
            previous,
            cache_read_tokens,
            drop_ratio * 100.0,
        );

        // 记录历史
        self.history.push(event.clone());
        if self.history.len() > self.max_history {
            self.history.remove(0);
        }

        Some(event)
    }

    /// 诊断缓存击穿原因（比较前后两次请求的快照）
    fn diagnose_snapshot_change(
        &self,
        previous: Option<&PreCallSnapshot>,
        current: Option<&PreCallSnapshot>,
    ) -> CacheBreakReason {
        let (prev, curr) = match (previous, current) {
            (Some(p), Some(c)) => (p, c),
            (None, _) => return CacheBreakReason::FirstRequest,
            (_, None) => return CacheBreakReason::Unknown,
        };

        // 检查模型是否变化
        if prev.model != curr.model {
            return CacheBreakReason::ModelChanged;
        }

        // 检查系统提示词是否变化
        if prev.system_hash != curr.system_hash {
            return CacheBreakReason::SystemPromptChanged;
        }

        // 比较工具数量
        if prev.tool_hashes.len() != curr.tool_hashes.len() {
            return CacheBreakReason::ToolDefinitionChanged {
                tool_name: "(tool count changed)".to_string(),
            };
        }

        // 逐个比较工具 hash
        for (curr_name, curr_hash) in &curr.tool_hashes {
            if let Some((_, prev_hash)) = prev.tool_hashes.iter().find(|(n, _)| n == curr_name) {
                if prev_hash != curr_hash {
                    return CacheBreakReason::ToolDefinitionChanged {
                        tool_name: curr_name.clone(),
                    };
                }
            } else {
                return CacheBreakReason::ToolDefinitionChanged {
                    tool_name: curr_name.clone(),
                };
            }
        }

        // 检查 TTL 过期（Anthropic ephemeral cache TTL = 5 分钟）
        if prev.recorded_at.elapsed().as_secs() > 300 {
            return CacheBreakReason::TtlExpired;
        }

        CacheBreakReason::Unknown
    }

    /// 获取缓存击穿历史
    pub fn history(&self) -> &[CacheBreakEvent] {
        &self.history
    }

    /// 获取连续击穿次数
    pub fn consecutive_breaks(&self) -> u32 {
        self.consecutive_breaks
    }

    /// 获取缓存效率统计
    pub fn stats(&self) -> CacheBreakStats {
        let total_breaks = self.history.len();
        let ttl_breaks = self.history.iter()
            .filter(|e| e.reason == CacheBreakReason::TtlExpired)
            .count();
        let system_breaks = self.history.iter()
            .filter(|e| e.reason == CacheBreakReason::SystemPromptChanged)
            .count();
        let tool_breaks = self.history.iter()
            .filter(|e| matches!(e.reason, CacheBreakReason::ToolDefinitionChanged { .. }))
            .count();

        CacheBreakStats {
            total_breaks,
            ttl_breaks,
            system_breaks,
            tool_breaks,
            consecutive_breaks: self.consecutive_breaks,
        }
    }
}

impl Default for CacheBreakDetector {
    fn default() -> Self {
        Self::new()
    }
}

/// 缓存击穿统计
#[derive(Debug, Clone)]
pub struct CacheBreakStats {
    pub total_breaks: usize,
    pub ttl_breaks: usize,
    pub system_breaks: usize,
    pub tool_breaks: usize,
    pub consecutive_breaks: u32,
}

/// 计算字符串的 hash
fn hash_string(s: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    s.hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_detector() {
        let detector = CacheBreakDetector::new();
        assert_eq!(detector.consecutive_breaks(), 0);
        assert!(detector.history().is_empty());
    }

    #[test]
    fn test_no_break_on_first_request() {
        let mut detector = CacheBreakDetector::new();
        detector.record_pre_call("system", &[], "model");
        let result = detector.check_post_call(10000, "", &[], "");
        assert!(result.is_none());
    }

    #[test]
    fn test_no_break_on_stable_cache() {
        let mut detector = CacheBreakDetector::new();

        // Request 1: system v1
        detector.record_pre_call("system", &[], "model");
        detector.check_post_call(10000, "", &[], "");

        // Request 2: same system → no break
        detector.record_pre_call("system", &[], "model");
        let result = detector.check_post_call(9800, "", &[], "");
        // 只下降了 2%，不到 5% 阈值
        assert!(result.is_none());
    }

    #[test]
    fn test_break_on_system_prompt_change() {
        let mut detector = CacheBreakDetector::new();

        // Request 1: system v1
        detector.record_pre_call("system v1", &[], "model");
        detector.check_post_call(10000, "", &[], "");

        // Request 2: system v2 → cache break
        detector.record_pre_call("system v2", &[], "model");
        let result = detector.check_post_call(0, "", &[], "");
        assert!(result.is_some());
        assert_eq!(result.unwrap().reason, CacheBreakReason::SystemPromptChanged);
    }

    #[test]
    fn test_break_on_model_change() {
        let mut detector = CacheBreakDetector::new();

        detector.record_pre_call("system", &[], "model-a");
        detector.check_post_call(10000, "", &[], "");

        detector.record_pre_call("system", &[], "model-b");
        let result = detector.check_post_call(0, "", &[], "");
        assert!(result.is_some());
        assert_eq!(result.unwrap().reason, CacheBreakReason::ModelChanged);
    }

    #[test]
    fn test_break_on_tool_change() {
        let mut detector = CacheBreakDetector::new();
        let tools_v1 = vec![("Read".to_string(), "desc v1".to_string())];
        let tools_v2 = vec![("Read".to_string(), "desc v2".to_string())];

        detector.record_pre_call("system", &tools_v1, "model");
        detector.check_post_call(10000, "", &[], "");

        detector.record_pre_call("system", &tools_v2, "model");
        let result = detector.check_post_call(0, "", &[], "");
        assert!(result.is_some());
        match result.unwrap().reason {
            CacheBreakReason::ToolDefinitionChanged { tool_name } => {
                assert_eq!(tool_name, "Read");
            }
            other => panic!("Expected ToolDefinitionChanged, got {:?}", other),
        }
    }

    #[test]
    fn test_consecutive_breaks() {
        let mut detector = CacheBreakDetector::new();

        detector.record_pre_call("v1", &[], "model");
        detector.check_post_call(10000, "", &[], "");

        // Break 1: 10000 → 5000 (50% drop, >2000 abs)
        detector.record_pre_call("v2", &[], "model");
        detector.check_post_call(5000, "", &[], "");
        assert_eq!(detector.consecutive_breaks(), 1);

        // Break 2: 5000 → 100 (98% drop, >2000 abs) — consecutive!
        detector.record_pre_call("v3", &[], "model");
        detector.check_post_call(100, "", &[], "");
        assert_eq!(detector.consecutive_breaks(), 2);
    }

    #[test]
    fn test_stats() {
        let mut detector = CacheBreakDetector::new();

        detector.record_pre_call("v1", &[], "model");
        detector.check_post_call(10000, "", &[], "");

        detector.record_pre_call("v2", &[], "model");
        detector.check_post_call(0, "", &[], "");

        let stats = detector.stats();
        assert_eq!(stats.total_breaks, 1);
        assert_eq!(stats.system_breaks, 1);
    }

    #[test]
    fn test_hash_string_deterministic() {
        let h1 = hash_string("hello");
        let h2 = hash_string("hello");
        assert_eq!(h1, h2);

        let h3 = hash_string("world");
        assert_ne!(h1, h3);
    }
}
