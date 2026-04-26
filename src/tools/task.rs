use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;

use crate::agent::context::ToolUseContext;
use crate::tools::r#trait::Tool;
use crate::tools::result::ToolResult;

/// 任务状态
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Pending,
    InProgress,
    Completed,
    Deleted,
}

/// 单个任务
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskItem {
    pub id: String,
    pub subject: String,
    pub description: String,
    #[serde(default)]
    pub active_form: Option<String>,
    pub status: TaskStatus,
    #[serde(default)]
    pub owner: Option<String>,
    #[serde(default)]
    pub blocks: Vec<String>,
    #[serde(default)]
    pub blocked_by: Vec<String>,
    #[serde(default)]
    pub metadata: HashMap<String, Value>,
}

/// 任务存储 — 全局共享的任务列表
#[derive(Clone)]
pub struct TaskStore {
    tasks: Arc<RwLock<Vec<TaskItem>>>,
    next_id: Arc<RwLock<u64>>,
}

impl TaskStore {
    pub fn new() -> Self {
        Self {
            tasks: Arc::new(RwLock::new(Vec::new())),
            next_id: Arc::new(RwLock::new(1)),
        }
    }

    pub async fn create(&self, subject: String, description: String, active_form: Option<String>, metadata: HashMap<String, Value>) -> TaskItem {
        let mut id_guard = self.next_id.write().await;
        let id = id_guard.to_string();
        *id_guard += 1;
        drop(id_guard);

        let task = TaskItem {
            id: id.clone(),
            subject,
            description,
            active_form,
            status: TaskStatus::Pending,
            owner: None,
            blocks: Vec::new(),
            blocked_by: Vec::new(),
            metadata,
        };

        self.tasks.write().await.push(task.clone());
        task
    }

    pub async fn get(&self, id: &str) -> Option<TaskItem> {
        self.tasks.read().await.iter().find(|t| t.id == id).cloned()
    }

    pub async fn list(&self) -> Vec<TaskItem> {
        self.tasks.read().await.iter()
            .filter(|t| t.status != TaskStatus::Deleted)
            .cloned()
            .collect()
    }

    pub async fn update(&self, id: &str, updates: &Value) -> anyhow::Result<TaskItem> {
        let mut tasks = self.tasks.write().await;
        let task = tasks.iter_mut().find(|t| t.id == id)
            .ok_or_else(|| anyhow::anyhow!("任务 #{} 不存在", id))?;

        if let Some(status) = updates["status"].as_str() {
            task.status = match status {
                "pending" => TaskStatus::Pending,
                "in_progress" => TaskStatus::InProgress,
                "completed" => TaskStatus::Completed,
                "deleted" => TaskStatus::Deleted,
                _ => return Err(anyhow::anyhow!("无效状态: {}", status)),
            };
        }
        if let Some(s) = updates["subject"].as_str() {
            task.subject = s.to_string();
        }
        if let Some(d) = updates["description"].as_str() {
            task.description = d.to_string();
        }
        if let Some(a) = updates["activeForm"].as_str() {
            task.active_form = Some(a.to_string());
        }
        if let Some(o) = updates["owner"].as_str() {
            task.owner = Some(o.to_string());
        }
        if let Some(blocks) = updates["addBlocks"].as_array() {
            for b in blocks {
                if let Some(bid) = b.as_str() {
                    if !task.blocks.contains(&bid.to_string()) {
                        task.blocks.push(bid.to_string());
                    }
                }
            }
        }
        if let Some(blocked_by) = updates["addBlockedBy"].as_array() {
            for b in blocked_by {
                if let Some(bid) = b.as_str() {
                    if !task.blocked_by.contains(&bid.to_string()) {
                        task.blocked_by.push(bid.to_string());
                    }
                }
            }
        }
        if let Some(meta) = updates["metadata"].as_object() {
            for (k, v) in meta {
                if v.is_null() {
                    task.metadata.remove(k);
                } else {
                    task.metadata.insert(k.clone(), v.clone());
                }
            }
        }

        Ok(task.clone())
    }
}

// ─── 全局 TaskStore 单例 ───────────────────────────

use std::sync::OnceLock;

static TASK_STORE: OnceLock<TaskStore> = OnceLock::new();

pub fn global_task_store() -> &'static TaskStore {
    TASK_STORE.get_or_init(TaskStore::new)
}

// ─── TaskCreate 工具 ───────────────────────────────

pub struct TaskCreateTool;

#[async_trait]
impl Tool for TaskCreateTool {
    fn name(&self) -> &str { "TaskCreate" }
    fn description(&self) -> &str {
        "创建一个结构化任务来追踪工作进度。用于复杂多步骤任务的计划和进度展示。"
    }

    fn prompt(&self) -> String {
        r#"Use this tool to create a structured task list for your current coding session. This helps you track progress, organize complex tasks, and demonstrate thoroughness to the user.

When to use: Complex multi-step tasks (3+ steps), non-trivial tasks requiring planning, when the user provides multiple tasks, after receiving new instructions.
When NOT to use: Single straightforward task, trivial tasks, tasks completable in fewer than 3 trivial steps.

Mark each task as completed as soon as you are done with the task. Do not batch up multiple tasks before marking them as completed."#.to_string()
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "subject": { "type": "string", "description": "简要任务标题" },
                "description": { "type": "string", "description": "任务详细描述" },
                "activeForm": { "type": "string", "description": "进行中时 spinner 显示的文本" }
            },
            "required": ["subject", "description"]
        })
    }

    fn is_read_only(&self, _input: &Value) -> bool { true }

    async fn call(&self, input: Value, _context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let subject = input["subject"].as_str()
            .ok_or_else(|| anyhow::anyhow!("缺少 'subject'"))?.to_string();
        let description = input["description"].as_str()
            .ok_or_else(|| anyhow::anyhow!("缺少 'description'"))?.to_string();
        let active_form = input["activeForm"].as_str().map(String::from);
        let metadata = input["metadata"].as_object()
            .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
            .unwrap_or_default();

        let task = global_task_store().create(subject, description, active_form, metadata).await;
        Ok(ToolResult::success(format!("任务 #{} 创建成功: {}", task.id, task.subject)))
    }
}

// ─── TaskUpdate 工具 ───────────────────────────────

pub struct TaskUpdateTool;

#[async_trait]
impl Tool for TaskUpdateTool {
    fn name(&self) -> &str { "TaskUpdate" }
    fn description(&self) -> &str {
        "更新任务状态、标题、描述或依赖关系。状态流转：pending → in_progress → completed。"
    }

    fn prompt(&self) -> String {
        r#"Use this tool to update a task in the task list.

When to use:
- Mark tasks as in_progress when starting work
- Mark tasks as completed when you have FULLY accomplished them
- Delete tasks that are no longer relevant (status: "deleted")
- Update task details when requirements change
- Set up dependencies between tasks (addBlocks/addBlockedBy)

IMPORTANT: ONLY mark a task as completed when you have FULLY accomplished it. If you encounter errors, blockers, or cannot finish, keep the task as in_progress.

Status workflow: pending → in_progress → completed"#.to_string()
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "taskId": { "type": "string", "description": "任务 ID" },
                "status": { "type": "string", "enum": ["pending", "in_progress", "completed", "deleted"] },
                "subject": { "type": "string" },
                "description": { "type": "string" },
                "activeForm": { "type": "string" },
                "owner": { "type": "string" },
                "addBlocks": { "type": "array", "items": { "type": "string" } },
                "addBlockedBy": { "type": "array", "items": { "type": "string" } },
                "metadata": { "type": "object" }
            },
            "required": ["taskId"]
        })
    }

    fn is_read_only(&self, _input: &Value) -> bool { true }

    async fn call(&self, input: Value, _context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let task_id = input["taskId"].as_str()
            .ok_or_else(|| anyhow::anyhow!("缺少 'taskId'"))?;

        match global_task_store().update(task_id, &input).await {
            Ok(task) => Ok(ToolResult::success(format!("已更新任务 #{} 状态", task.id))),
            Err(e) => Ok(ToolResult::error(e.to_string())),
        }
    }
}

// ─── TaskList 工具 ─────────────────────────────────

pub struct TaskListTool;

#[async_trait]
impl Tool for TaskListTool {
    fn name(&self) -> &str { "TaskList" }
    fn description(&self) -> &str {
        "列出所有任务及其状态摘要。"
    }

    fn input_schema(&self) -> Value {
        json!({ "type": "object", "properties": {} })
    }

    fn is_read_only(&self, _input: &Value) -> bool { true }
    fn is_concurrency_safe(&self, _input: &Value) -> bool { true }

    async fn call(&self, _input: Value, _context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let tasks = global_task_store().list().await;
        if tasks.is_empty() {
            return Ok(ToolResult::success("当前没有任务"));
        }

        let mut lines = Vec::new();
        for t in &tasks {
            let status_icon = match t.status {
                TaskStatus::Pending => "○",
                TaskStatus::InProgress => "◉",
                TaskStatus::Completed => "✓",
                TaskStatus::Deleted => "✗",
            };
            let blocked = if t.blocked_by.is_empty() {
                String::new()
            } else {
                format!(" [blocked by: {}]", t.blocked_by.join(", "))
            };
            lines.push(format!("#{} {} [{}] {}{}",
                t.id, status_icon, format!("{:?}", t.status).to_lowercase(), t.subject, blocked));
        }
        Ok(ToolResult::success(lines.join("\n")))
    }
}

// ─── TaskGet 工具 ──────────────────────────────────

pub struct TaskGetTool;

#[async_trait]
impl Tool for TaskGetTool {
    fn name(&self) -> &str { "TaskGet" }
    fn description(&self) -> &str {
        "获取单个任务的完整详情，包括描述、状态和依赖关系。"
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "taskId": { "type": "string", "description": "任务 ID" }
            },
            "required": ["taskId"]
        })
    }

    fn is_read_only(&self, _input: &Value) -> bool { true }
    fn is_concurrency_safe(&self, _input: &Value) -> bool { true }

    async fn call(&self, input: Value, _context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let task_id = input["taskId"].as_str()
            .ok_or_else(|| anyhow::anyhow!("缺少 'taskId'"))?;

        match global_task_store().get(task_id).await {
            Some(task) => {
                let detail = format!(
                    "任务 #{}\n标题: {}\n描述: {}\n状态: {:?}\n阻塞: {:?}\n被阻塞: {:?}",
                    task.id, task.subject, task.description,
                    task.status, task.blocks, task.blocked_by
                );
                Ok(ToolResult::success(detail))
            }
            None => Ok(ToolResult::error(format!("任务 #{} 不存在", task_id))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_store_create_and_get() {
        let store = TaskStore::new();
        let task = store.create("Test task".into(), "Description".into(), None, HashMap::new()).await;
        assert_eq!(task.subject, "Test task");
        assert_eq!(task.status, TaskStatus::Pending);

        let fetched = store.get(&task.id).await;
        assert!(fetched.is_some());
        assert_eq!(fetched.unwrap().subject, "Test task");
    }

    #[tokio::test]
    async fn test_store_auto_increment_ids() {
        let store = TaskStore::new();
        let t1 = store.create("A".into(), "".into(), None, HashMap::new()).await;
        let t2 = store.create("B".into(), "".into(), None, HashMap::new()).await;
        let id1: u64 = t1.id.parse().unwrap();
        let id2: u64 = t2.id.parse().unwrap();
        assert_eq!(id2, id1 + 1);
    }

    #[tokio::test]
    async fn test_store_list_excludes_deleted() {
        let store = TaskStore::new();
        let t1 = store.create("Keep".into(), "".into(), None, HashMap::new()).await;
        let t2 = store.create("Delete".into(), "".into(), None, HashMap::new()).await;
        store.update(&t2.id, &json!({"status": "deleted"})).await.unwrap();

        let list = store.list().await;
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, t1.id);
    }

    #[tokio::test]
    async fn test_store_update_status() {
        let store = TaskStore::new();
        let task = store.create("Task".into(), "Desc".into(), None, HashMap::new()).await;

        let updated = store.update(&task.id, &json!({"status": "in_progress"})).await.unwrap();
        assert_eq!(updated.status, TaskStatus::InProgress);

        let updated = store.update(&task.id, &json!({"status": "completed"})).await.unwrap();
        assert_eq!(updated.status, TaskStatus::Completed);
    }

    #[tokio::test]
    async fn test_store_update_subject_and_description() {
        let store = TaskStore::new();
        let task = store.create("Old".into(), "Old desc".into(), None, HashMap::new()).await;

        let updated = store.update(&task.id, &json!({
            "subject": "New title",
            "description": "New desc"
        })).await.unwrap();
        assert_eq!(updated.subject, "New title");
        assert_eq!(updated.description, "New desc");
    }

    #[tokio::test]
    async fn test_store_update_blocks() {
        let store = TaskStore::new();
        let t1 = store.create("A".into(), "".into(), None, HashMap::new()).await;
        let t2 = store.create("B".into(), "".into(), None, HashMap::new()).await;

        store.update(&t1.id, &json!({"addBlocks": [t2.id]})).await.unwrap();
        let t1 = store.get(&t1.id).await.unwrap();
        assert!(t1.blocks.contains(&t2.id));
    }

    #[tokio::test]
    async fn test_store_update_blocked_by() {
        let store = TaskStore::new();
        let t1 = store.create("A".into(), "".into(), None, HashMap::new()).await;
        let t2 = store.create("B".into(), "".into(), None, HashMap::new()).await;

        store.update(&t2.id, &json!({"addBlockedBy": [t1.id]})).await.unwrap();
        let t2 = store.get(&t2.id).await.unwrap();
        assert!(t2.blocked_by.contains(&t1.id));
    }

    #[tokio::test]
    async fn test_store_update_metadata() {
        let store = TaskStore::new();
        let task = store.create("Task".into(), "".into(), None, HashMap::new()).await;

        store.update(&task.id, &json!({"metadata": {"key": "value"}})).await.unwrap();
        let task = store.get(&task.id).await.unwrap();
        assert_eq!(task.metadata.get("key").unwrap(), "value");

        // Setting key to null removes it
        store.update(&task.id, &json!({"metadata": {"key": null}})).await.unwrap();
        let task = store.get(&task.id).await.unwrap();
        assert!(!task.metadata.contains_key("key"));
    }

    #[tokio::test]
    async fn test_store_update_nonexistent() {
        let store = TaskStore::new();
        let result = store.update("999", &json!({"status": "completed"})).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_store_update_invalid_status() {
        let store = TaskStore::new();
        let task = store.create("Task".into(), "".into(), None, HashMap::new()).await;
        let result = store.update(&task.id, &json!({"status": "invalid_status"})).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_store_active_form() {
        let store = TaskStore::new();
        let task = store.create("Task".into(), "".into(), Some("Running".into()), HashMap::new()).await;
        assert_eq!(task.active_form, Some("Running".to_string()));

        store.update(&task.id, &json!({"activeForm": "Building"})).await.unwrap();
        let task = store.get(&task.id).await.unwrap();
        assert_eq!(task.active_form, Some("Building".to_string()));
    }

    #[tokio::test]
    async fn test_store_owner() {
        let store = TaskStore::new();
        let task = store.create("Task".into(), "".into(), None, HashMap::new()).await;
        assert!(task.owner.is_none());

        store.update(&task.id, &json!({"owner": "agent-1"})).await.unwrap();
        let task = store.get(&task.id).await.unwrap();
        assert_eq!(task.owner, Some("agent-1".to_string()));
    }

    #[tokio::test]
    async fn test_store_no_duplicate_blocks() {
        let store = TaskStore::new();
        let t1 = store.create("A".into(), "".into(), None, HashMap::new()).await;

        store.update(&t1.id, &json!({"addBlocks": ["2"]})).await.unwrap();
        store.update(&t1.id, &json!({"addBlocks": ["2"]})).await.unwrap();
        let t1 = store.get(&t1.id).await.unwrap();
        assert_eq!(t1.blocks.len(), 1);
    }

    #[test]
    fn test_tool_names() {
        assert_eq!(TaskCreateTool.name(), "TaskCreate");
        assert_eq!(TaskUpdateTool.name(), "TaskUpdate");
        assert_eq!(TaskListTool.name(), "TaskList");
        assert_eq!(TaskGetTool.name(), "TaskGet");
    }

    #[test]
    fn test_task_schemas() {
        let create_schema = TaskCreateTool.input_schema();
        let required = create_schema["required"].as_array().unwrap();
        assert!(required.iter().any(|v| v == "subject"));
        assert!(required.iter().any(|v| v == "description"));

        let update_schema = TaskUpdateTool.input_schema();
        let required = update_schema["required"].as_array().unwrap();
        assert!(required.iter().any(|v| v == "taskId"));

        let get_schema = TaskGetTool.input_schema();
        let required = get_schema["required"].as_array().unwrap();
        assert!(required.iter().any(|v| v == "taskId"));
    }
}
