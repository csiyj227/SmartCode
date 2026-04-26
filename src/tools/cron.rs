use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::RwLock;

use crate::agent::context::ToolUseContext;
use crate::tools::r#trait::Tool;
use crate::tools::result::ToolResult;

/// 定时任务
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CronJob {
    pub id: String,
    pub cron: String,
    pub prompt: String,
    pub recurring: bool,
    pub durable: bool,
    pub created_at: chrono::DateTime<chrono::Utc>,
    /// 7 天后自动过期（recurring）
    pub expires_at: Option<chrono::DateTime<chrono::Utc>>,
    /// 上次触发时间
    #[serde(default)]
    pub last_fired: Option<chrono::DateTime<chrono::Utc>>,
}

/// 待执行的任务（由 tick 返回）
#[derive(Debug, Clone)]
pub struct PendingFire {
    pub job_id: String,
    pub prompt: String,
}

/// 定时任务调度器 — 管理 cron 任务的创建/删除/列出/执行
#[derive(Clone)]
pub struct CronScheduler {
    jobs: Arc<RwLock<HashMap<String, CronJob>>>,
    next_id: Arc<RwLock<u64>>,
}

impl Default for CronScheduler {
    fn default() -> Self {
        Self {
            jobs: Arc::new(RwLock::new(HashMap::new())),
            next_id: Arc::new(RwLock::new(1)),
        }
    }
}

impl CronScheduler {
    pub fn new() -> Self {
        Self::default()
    }

    /// 从持久化文件加载 durable 任务
    pub async fn load_persistent(&self, project_root: &Path) -> anyhow::Result<usize> {
        let path = project_root.join(".smartcode").join("scheduled_tasks.json");
        if !path.exists() {
            return Ok(0);
        }

        let content = tokio::fs::read_to_string(&path).await?;
        let jobs: Vec<CronJob> = serde_json::from_str(&content)?;

        let now = chrono::Utc::now();
        let mut loaded = 0;
        let mut guard = self.jobs.write().await;

        for job in jobs {
            // 跳过已过期的任务
            if let Some(expires_at) = job.expires_at {
                if now > expires_at {
                    tracing::debug!("跳过已过期的持久任务: {}", job.id);
                    continue;
                }
            }

            // 更新 next_id
            if let Some(num_str) = job.id.strip_prefix("cron-") {
                if let Ok(num) = num_str.parse::<u64>() {
                    let mut id_guard = self.next_id.write().await;
                    if num >= *id_guard {
                        *id_guard = num + 1;
                    }
                }
            }

            guard.insert(job.id.clone(), job);
            loaded += 1;
        }

        tracing::info!("从持久化文件加载了 {} 个定时任务", loaded);
        Ok(loaded)
    }

    /// 持久化 durable 任务到文件
    pub async fn save_persistent(&self, project_root: &Path) -> anyhow::Result<()> {
        let jobs = self.jobs.read().await;
        let durable_jobs: Vec<&CronJob> = jobs.values().filter(|j| j.durable).collect();

        if durable_jobs.is_empty() {
            // 删除文件
            let path = project_root.join(".smartcode").join("scheduled_tasks.json");
            let _ = tokio::fs::remove_file(&path).await;
            return Ok(());
        }

        let dir = project_root.join(".smartcode");
        tokio::fs::create_dir_all(&dir).await?;
        let content = serde_json::to_string_pretty(&durable_jobs)?;
        tokio::fs::write(dir.join("scheduled_tasks.json"), content).await?;
        Ok(())
    }

    pub async fn add(&self, cron: String, prompt: String, recurring: bool, durable: bool) -> CronJob {
        let mut id_guard = self.next_id.write().await;
        let id = format!("cron-{}", *id_guard);
        *id_guard += 1;
        drop(id_guard);

        let now = chrono::Utc::now();
        let expires_at = if recurring {
            Some(now + chrono::Duration::days(7))
        } else {
            None
        };

        let job = CronJob {
            id: id.clone(),
            cron,
            prompt,
            recurring,
            durable,
            created_at: now,
            expires_at,
            last_fired: None,
        };

        self.jobs.write().await.insert(id, job.clone());
        job
    }

    pub async fn remove(&self, id: &str) -> bool {
        self.jobs.write().await.remove(id).is_some()
    }

    pub async fn list(&self) -> Vec<CronJob> {
        self.jobs.read().await.values().cloned().collect()
    }

    /// 检查所有任务，返回当前应该触发的任务列表
    ///
    /// 同时清理过期任务和已触发的一次性任务。
    pub async fn tick(&self) -> Vec<PendingFire> {
        let now = chrono::Utc::now();
        let mut to_fire = Vec::new();
        let mut to_remove = Vec::new();

        {
            let mut jobs = self.jobs.write().await;
            for (id, job) in jobs.iter_mut() {
                // 清理过期任务
                if let Some(expires_at) = job.expires_at {
                    if now > expires_at {
                        to_remove.push(id.clone());
                        continue;
                    }
                }

                // 检查是否应该触发
                if CronExpr::should_fire(&job.cron, now, job.last_fired) {
                    to_fire.push(PendingFire {
                        job_id: id.clone(),
                        prompt: job.prompt.clone(),
                    });
                    job.last_fired = Some(now);

                    // 一次性任务触发后删除
                    if !job.recurring {
                        to_remove.push(id.clone());
                    }
                }
            }

            for id in &to_remove {
                jobs.remove(id);
            }
        }

        to_fire
    }

    /// 检查是否有错过的一次性 durable 任务（用于启动时补偿）
    pub async fn catchup_missed(&self) -> Vec<PendingFire> {
        let now = chrono::Utc::now();
        let mut missed = Vec::new();
        let mut to_remove = Vec::new();

        {
            let mut jobs = self.jobs.write().await;
            for (id, job) in jobs.iter_mut() {
                // 只补偿一次性的 durable 任务
                if !job.durable || job.recurring {
                    continue;
                }

                // 如果从未触发且已过了创建时间 + 合理窗口
                if job.last_fired.is_none() {
                    // 一次性任务：如果创建时间已过，视为错过
                    let age = now - job.created_at;
                    if age > chrono::Duration::minutes(2) {
                        missed.push(PendingFire {
                            job_id: id.clone(),
                            prompt: format!("[补偿执行] {}", job.prompt),
                        });
                        to_remove.push(id.clone());
                    }
                }
            }

            for id in &to_remove {
                jobs.remove(id);
            }
        }

        missed
    }
}

// ─── Cron 表达式解析 ─────────────────────────────

/// 简易 Cron 表达式解析器
///
/// 支持标准 5 字段格式：分 时 日 月 周
/// 支持语法：`*`, `*/N`, `N`, `N-M`, `N,M,K`
pub struct CronExpr;

impl CronExpr {
    /// 验证 cron 表达式是否合法
    pub fn validate(expr: &str) -> Result<(), String> {
        let fields: Vec<&str> = expr.split_whitespace().collect();
        if fields.len() != 5 {
            return Err(format!("需要 5 个字段，实际 {} 个", fields.len()));
        }

        let limits = [(0, 59), (0, 23), (1, 31), (1, 12), (0, 7)];
        let names = ["分", "时", "日", "月", "周"];

        for (i, (field, &(min, max))) in fields.iter().zip(limits.iter()).enumerate() {
            if let Err(e) = Self::validate_field(field, min, max) {
                return Err(format!("字段 {}（{}）无效: {}", i + 1, names[i], e));
            }
        }

        Ok(())
    }

    /// 验证单个字段
    fn validate_field(field: &str, min: u32, max: u32) -> Result<(), String> {
        for part in field.split(',') {
            let part = part.trim();
            if part == "*" {
                continue;
            }

            // */N
            if let Some(step) = part.strip_prefix("*/") {
                let n: u32 = step.parse().map_err(|_| format!("无效步长: {}", step))?;
                if n == 0 || n > max {
                    return Err(format!("步长 {} 超出范围 1-{}", n, max));
                }
                continue;
            }

            // N-M
            if part.contains('-') {
                let range: Vec<&str> = part.split('-').collect();
                if range.len() != 2 {
                    return Err(format!("无效范围: {}", part));
                }
                let start: u32 = range[0].parse().map_err(|_| format!("无效数字: {}", range[0]))?;
                let end: u32 = range[1].parse().map_err(|_| format!("无效数字: {}", range[1]))?;
                if start < min || end > max || start > end {
                    return Err(format!("范围 {}-{} 超出 {}-{}", start, end, min, max));
                }
                continue;
            }

            // 单个数字
            let n: u32 = part.parse().map_err(|_| format!("无效数字: {}", part))?;
            if n < min || n > max {
                return Err(format!("值 {} 超出范围 {}-{}", n, min, max));
            }
        }

        Ok(())
    }

    /// 检查 cron 表达式在给定时间是否匹配
    pub fn matches(expr: &str, dt: chrono::DateTime<chrono::Utc>) -> bool {
        let fields: Vec<&str> = expr.split_whitespace().collect();
        if fields.len() != 5 {
            return false;
        }

        let minute = dt.format("%M").to_string().parse::<u32>().unwrap_or(0);
        let hour = dt.format("%H").to_string().parse::<u32>().unwrap_or(0);
        let day = dt.format("%d").to_string().parse::<u32>().unwrap_or(1);
        let month = dt.format("%m").to_string().parse::<u32>().unwrap_or(1);
        // 0=Sun, 1=Mon, ..., 6=Sat (chrono uses 0=Mon..6=Sun, we adjust)
        let weekday = dt.format("%u").to_string().parse::<u32>().unwrap_or(1) % 7;

        Self::field_matches(fields[0], minute)
            && Self::field_matches(fields[1], hour)
            && Self::field_matches(fields[2], day)
            && Self::field_matches(fields[3], month)
            && Self::field_matches_dow(fields[4], weekday)
    }

    /// 检查单个字段是否匹配值
    fn field_matches(field: &str, value: u32) -> bool {
        for part in field.split(',') {
            let part = part.trim();
            if part == "*" {
                return true;
            }

            if let Some(step) = part.strip_prefix("*/") {
                if let Ok(n) = step.parse::<u32>() {
                    if n > 0 && value % n == 0 {
                        return true;
                    }
                }
                continue;
            }

            if part.contains('-') {
                let range: Vec<&str> = part.split('-').collect();
                if range.len() == 2 {
                    if let (Ok(start), Ok(end)) = (range[0].parse::<u32>(), range[1].parse::<u32>()) {
                        if value >= start && value <= end {
                            return true;
                        }
                    }
                }
                continue;
            }

            if let Ok(n) = part.parse::<u32>() {
                if n == value {
                    return true;
                }
            }
        }

        false
    }

    /// 周几匹配（支持 0 和 7 都表示周日）
    fn field_matches_dow(field: &str, value: u32) -> bool {
        if field == "*" {
            return true;
        }

        // 将 7 映射为 0（周日）
        for part in field.split(',') {
            let part = part.trim();
            if part == "*" {
                return true;
            }

            if let Some(step) = part.strip_prefix("*/") {
                if let Ok(n) = step.parse::<u32>() {
                    if n > 0 && value % n == 0 {
                        return true;
                    }
                }
                continue;
            }

            if part.contains('-') {
                let range: Vec<&str> = part.split('-').collect();
                if range.len() == 2 {
                    if let (Ok(start), Ok(end)) = (range[0].parse::<u32>(), range[1].parse::<u32>()) {
                        let v = value;
                        if v >= start && v <= end {
                            return true;
                        }
                        // 7 也匹配 0（周日）
                        if start == 0 && value == 7 || end == 7 && value == 0 {
                            return true;
                        }
                    }
                }
                continue;
            }

            if let Ok(n) = part.parse::<u32>() {
                if n == value || (n == 7 && value == 0) || (n == 0 && value == 7) {
                    return true;
                }
            }
        }

        false
    }

    /// 判断任务是否应该在当前时间触发
    ///
    /// 防止同一分钟内重复触发。
    pub fn should_fire(
        expr: &str,
        now: chrono::DateTime<chrono::Utc>,
        last_fired: Option<chrono::DateTime<chrono::Utc>>,
    ) -> bool {
        if !Self::matches(expr, now) {
            return false;
        }

        // 同一分钟内不重复触发
        if let Some(last) = last_fired {
            let same_minute = now.format("%Y%m%d%H%M").to_string()
                == last.format("%Y%m%d%H%M").to_string();
            if same_minute {
                return false;
            }
        }

        true
    }
}

// ─── 全局调度器 ───────────────────────────────────

use std::sync::OnceLock;
static SCHEDULER: OnceLock<CronScheduler> = OnceLock::new();

pub fn global_scheduler() -> &'static CronScheduler {
    SCHEDULER.get_or_init(CronScheduler::new)
}

// ─── CronCreate 工具 ──────────────────────────────

pub struct CronCreateTool;

#[async_trait]
impl Tool for CronCreateTool {
    fn name(&self) -> &str { "CronCreate" }

    fn description(&self) -> &str {
        "创建定时任务。使用标准 5 字段 cron 表达式（本地时区）。\
         recurring=true 为周期任务（7天自动过期），false 为一次性任务。"
    }

    fn prompt(&self) -> String {
        r#"Schedule a prompt to be enqueued at a future time. Use for both recurring schedules and one-shot reminders.

Uses standard 5-field cron in the user's local timezone: minute hour day-of-month month day-of-week.

One-shot tasks (recurring: false): For "remind me at X" or "at <time>, do Y" requests. Pin minute/hour/day-of-month/month to specific values.

Recurring jobs (recurring: true, the default): For "every N minutes" / "every hour" / "weekdays at 9am" requests.

Avoid the :00 and :30 minute marks when the task allows it — pick a minute that is NOT 0 or 30 to spread load.

Durability: By default (durable: false) the job lives only in this session. Pass durable: true to persist across restarts.

Recurring tasks auto-expire after 7 days. Tell the user about the 7-day limit when scheduling recurring jobs."#.to_string()
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "cron": {
                    "type": "string",
                    "description": "标准 5 字段 cron 表达式：分 时 日 月 周（如 \"*/5 * * * *\"）"
                },
                "prompt": {
                    "type": "string",
                    "description": "触发时执行的提示词"
                },
                "recurring": {
                    "type": "boolean",
                    "description": "是否周期执行（默认 true）"
                },
                "durable": {
                    "type": "boolean",
                    "description": "是否持久化到文件（默认 false，仅会话内有效）"
                }
            },
            "required": ["cron", "prompt"]
        })
    }

    fn is_read_only(&self, _input: &Value) -> bool { true }

    async fn call(&self, input: Value, context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let cron = input["cron"].as_str()
            .ok_or_else(|| anyhow::anyhow!("缺少 'cron' 表达式"))?.to_string();
        let prompt = input["prompt"].as_str()
            .ok_or_else(|| anyhow::anyhow!("缺少 'prompt'"))?.to_string();
        let recurring = input["recurring"].as_bool().unwrap_or(true);
        let durable = input["durable"].as_bool().unwrap_or(false);

        // 验证 cron 表达式
        if let Err(e) = CronExpr::validate(&cron) {
            return Ok(ToolResult::error(format!("cron 表达式无效: {}", e)));
        }

        let job = global_scheduler().add(cron, prompt, recurring, durable).await;

        // 持久化到文件
        if durable {
            let project_root = PathBuf::from(&context.cwd);
            if let Err(e) = global_scheduler().save_persistent(&project_root).await {
                tracing::warn!("持久化定时任务失败: {}", e);
            }
        }

        let mode = if recurring { "周期" } else { "一次性" };
        let persist = if durable { "（持久化）" } else { "（仅当前会话）" };
        let expire = if recurring { "\n注意：周期任务 7 天后自动过期。" } else { "" };

        Ok(ToolResult::success(format!(
            "已创建{}定时任务 {}{}\n  cron: {}\n  prompt: {}{}",
            mode, job.id, persist, job.cron, job.prompt, expire
        )))
    }
}

// ─── CronDelete 工具 ──────────────────────────────

pub struct CronDeleteTool;

#[async_trait]
impl Tool for CronDeleteTool {
    fn name(&self) -> &str { "CronDelete" }

    fn description(&self) -> &str {
        "删除已创建的定时任务。"
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "id": { "type": "string", "description": "任务 ID" }
            },
            "required": ["id"]
        })
    }

    fn is_read_only(&self, _input: &Value) -> bool { true }

    async fn call(&self, input: Value, _context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let id = input["id"].as_str()
            .ok_or_else(|| anyhow::anyhow!("缺少 'id'"))?;

        if global_scheduler().remove(id).await {
            Ok(ToolResult::success(format!("已删除定时任务 {}", id)))
        } else {
            Ok(ToolResult::error(format!("定时任务 {} 不存在", id)))
        }
    }
}

// ─── CronList 工具 ────────────────────────────────

pub struct CronListTool;

#[async_trait]
impl Tool for CronListTool {
    fn name(&self) -> &str { "CronList" }

    fn description(&self) -> &str {
        "列出所有已创建的定时任务。"
    }

    fn input_schema(&self) -> Value {
        json!({ "type": "object", "properties": {} })
    }

    fn is_read_only(&self, _input: &Value) -> bool { true }
    fn is_concurrency_safe(&self, _input: &Value) -> bool { true }

    async fn call(&self, _input: Value, _context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let jobs = global_scheduler().list().await;
        if jobs.is_empty() {
            return Ok(ToolResult::success("当前没有定时任务"));
        }

        let mut lines = Vec::new();
        for job in &jobs {
            let mode = if job.recurring { "周期" } else { "一次性" };
            let persist = if job.durable { " [持久化]" } else { "" };
            lines.push(format!(
                "{}: {} ({}{}) → {}",
                job.id, job.cron, mode, persist, job.prompt
            ));
        }
        Ok(ToolResult::success(lines.join("\n")))
    }
}

// ─── 测试 ─────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validate_valid_cron() {
        assert!(CronExpr::validate("* * * * *").is_ok());
        assert!(CronExpr::validate("*/5 * * * *").is_ok());
        assert!(CronExpr::validate("0 9 * * 1-5").is_ok());
        assert!(CronExpr::validate("30 14 28 2 *").is_ok());
        assert!(CronExpr::validate("0,15,30,45 * * * *").is_ok());
    }

    #[test]
    fn test_validate_invalid_cron() {
        assert!(CronExpr::validate("* * *").is_err()); // too few fields
        assert!(CronExpr::validate("60 * * * *").is_err()); // minute > 59
        assert!(CronExpr::validate("* 25 * * *").is_err()); // hour > 23
        assert!(CronExpr::validate("* * 32 * *").is_err()); // day > 31
        assert!(CronExpr::validate("* * * 13 *").is_err()); // month > 12
        assert!(CronExpr::validate("*/0 * * * *").is_err()); // step 0
    }

    #[test]
    fn test_field_matches_star() {
        assert!(CronExpr::field_matches("*", 0));
        assert!(CronExpr::field_matches("*", 59));
    }

    #[test]
    fn test_field_matches_number() {
        assert!(CronExpr::field_matches("5", 5));
        assert!(!CronExpr::field_matches("5", 6));
    }

    #[test]
    fn test_field_matches_step() {
        assert!(CronExpr::field_matches("*/5", 0));
        assert!(CronExpr::field_matches("*/5", 15));
        assert!(!CronExpr::field_matches("*/5", 7));
    }

    #[test]
    fn test_field_matches_range() {
        assert!(CronExpr::field_matches("1-5", 3));
        assert!(CronExpr::field_matches("1-5", 1));
        assert!(CronExpr::field_matches("1-5", 5));
        assert!(!CronExpr::field_matches("1-5", 6));
    }

    #[test]
    fn test_field_matches_list() {
        assert!(CronExpr::field_matches("1,3,5", 3));
        assert!(!CronExpr::field_matches("1,3,5", 4));
    }

    #[test]
    fn test_should_fire_no_duplicate() {
        use chrono::TimeZone;
        let now = chrono::Utc.with_ymd_and_hms(2026, 4, 6, 9, 0, 0).unwrap();
        // First fire at 9:00
        assert!(CronExpr::should_fire("0 9 * * *", now, None));
        // Same minute: should not fire again
        assert!(!CronExpr::should_fire("0 9 * * *", now, Some(now)));
        // Different minute: should fire
        let prev = chrono::Utc.with_ymd_and_hms(2026, 4, 6, 8, 0, 0).unwrap();
        assert!(CronExpr::should_fire("0 9 * * *", now, Some(prev)));
    }

    #[test]
    fn test_matches_every_5_minutes() {
        use chrono::TimeZone;
        let t1 = chrono::Utc.with_ymd_and_hms(2026, 4, 6, 10, 0, 0).unwrap();
        let t2 = chrono::Utc.with_ymd_and_hms(2026, 4, 6, 10, 5, 0).unwrap();
        let t3 = chrono::Utc.with_ymd_and_hms(2026, 4, 6, 10, 3, 0).unwrap();

        assert!(CronExpr::matches("*/5 * * * *", t1));
        assert!(CronExpr::matches("*/5 * * * *", t2));
        assert!(!CronExpr::matches("*/5 * * * *", t3));
    }

    #[test]
    fn test_matches_specific_time() {
        use chrono::TimeZone;
        let t = chrono::Utc.with_ymd_and_hms(2026, 4, 6, 14, 30, 0).unwrap();
        assert!(CronExpr::matches("30 14 * * *", t));
        assert!(!CronExpr::matches("0 14 * * *", t));
    }

    #[test]
    fn test_matches_weekday() {
        use chrono::TimeZone;
        // 2026-04-06 is a Monday (weekday 1)
        let t = chrono::Utc.with_ymd_and_hms(2026, 4, 6, 9, 0, 0).unwrap();
        assert!(CronExpr::matches("0 9 * * 1-5", t)); // weekdays
        assert!(!CronExpr::matches("0 9 * * 0", t));  // Sunday only
        assert!(!CronExpr::matches("0 9 * * 6", t));  // Saturday only
    }

    #[tokio::test]
    async fn test_scheduler_add_remove() {
        let sched = CronScheduler::new();
        let job = sched.add("*/5 * * * *".into(), "test".into(), true, false).await;
        assert!(job.id.starts_with("cron-"));

        let jobs = sched.list().await;
        assert_eq!(jobs.len(), 1);

        assert!(sched.remove(&job.id).await);
        assert!(sched.list().await.is_empty());
    }

    #[tokio::test]
    async fn test_scheduler_remove_nonexistent() {
        let sched = CronScheduler::new();
        assert!(!sched.remove("cron-999").await);
    }

    #[tokio::test]
    async fn test_scheduler_expiry_in_tick() {
        let sched = CronScheduler::new();
        let job = sched.add("* * * * *".into(), "test".into(), true, false).await;

        // Manually expire the job
        {
            let mut jobs = sched.jobs.write().await;
            if let Some(j) = jobs.get_mut(&job.id) {
                j.expires_at = Some(chrono::Utc::now() - chrono::Duration::hours(1));
            }
        }

        let _ = sched.tick().await;
        assert!(sched.list().await.is_empty());
    }
}
