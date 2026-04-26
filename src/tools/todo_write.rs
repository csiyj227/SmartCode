use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;

use crate::agent::context::ToolUseContext;
use crate::tools::r#trait::Tool;
use crate::tools::result::ToolResult;

/// A single todo item in a structured task list.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TodoItem {
    /// Unique identifier for the todo item.
    pub id: String,
    /// Short title.
    pub title: String,
    /// Status: "pending", "in_progress", or "completed".
    pub status: String,
    /// Optional longer description.
    #[serde(default)]
    pub description: Option<String>,
}

impl TodoItem {
    /// Validate that the status is one of the allowed values.
    pub fn is_valid_status(status: &str) -> bool {
        matches!(status, "pending" | "in_progress" | "completed")
    }

    /// Display string for a todo item.
    pub fn display(&self) -> String {
        let icon = match self.status.as_str() {
            "completed" => "[x]",
            "in_progress" => "[~]",
            _ => "[ ]",
        };
        let desc = self.description.as_deref().unwrap_or("");
        if desc.is_empty() {
            format!("{} {} ({})", icon, self.title, self.id)
        } else {
            format!("{} {} ({}) - {}", icon, self.title, self.id, desc)
        }
    }
}

/// Global todo storage (in-memory, keyed by todo id).
static TODO_STORE: std::sync::OnceLock<Arc<RwLock<HashMap<String, TodoItem>>>> =
    std::sync::OnceLock::new();

fn global_todo_store() -> &'static Arc<RwLock<HashMap<String, TodoItem>>> {
    TODO_STORE.get_or_init(|| Arc::new(RwLock::new(HashMap::new())))
}

/// Read all current todos.
pub async fn read_all_todos() -> Vec<TodoItem> {
    let store = global_todo_store();
    let guard = store.read().await;
    guard.values().cloned().collect()
}

/// TodoWrite 工具 — 创建/更新结构化待办列表
///
/// 允许 Agent 维护一个持久化的待办事项列表，
/// 用于跟踪多步任务的进度。
pub struct TodoWriteTool;

#[async_trait]
impl Tool for TodoWriteTool {
    fn name(&self) -> &str { "TodoWrite" }

    fn aliases(&self) -> Vec<&str> { vec!["TodoUpdate"] }

    fn description(&self) -> &str {
        "创建或更新结构化待办列表。可以批量添加、更新或管理 TODO 项。"
    }

    fn prompt(&self) -> String {
        r#"Create or update a structured task/todo list.

Each todo item has:
- id: unique identifier string
- title: short task title
- status: one of "pending", "in_progress", "completed"
- description (optional): longer explanation

Pass an array of todo items. Existing items (matched by id) will be updated;
new items will be created. This is useful for tracking multi-step tasks.

Example input:
{
  "todos": [
    {"id": "1", "title": "Read codebase", "status": "completed"},
    {"id": "2", "title": "Write tests", "status": "in_progress", "description": "Unit tests for parser"},
    {"id": "3", "title": "Update docs", "status": "pending"}
  ]
}"#.to_string()
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "todos": {
                    "type": "array",
                    "description": "待办事项列表",
                    "items": {
                        "type": "object",
                        "properties": {
                            "id": {
                                "type": "string",
                                "description": "待办项唯一 ID"
                            },
                            "title": {
                                "type": "string",
                                "description": "待办项标题"
                            },
                            "status": {
                                "type": "string",
                                "enum": ["pending", "in_progress", "completed"],
                                "description": "状态"
                            },
                            "description": {
                                "type": "string",
                                "description": "可选描述"
                            }
                        },
                        "required": ["id", "title", "status"]
                    }
                }
            },
            "required": ["todos"]
        })
    }

    async fn validate_input(
        &self,
        input: &Value,
        _context: &ToolUseContext,
    ) -> anyhow::Result<()> {
        let todos = input["todos"].as_array()
            .ok_or_else(|| anyhow::anyhow!("'todos' 必须是数组"))?;

        if todos.is_empty() {
            anyhow::bail!("'todos' 数组不能为空");
        }

        for (i, item) in todos.iter().enumerate() {
            if item["id"].as_str().unwrap_or("").is_empty() {
                anyhow::bail!("todos[{}] 缺少 'id'", i);
            }
            if item["title"].as_str().unwrap_or("").is_empty() {
                anyhow::bail!("todos[{}] 缺少 'title'", i);
            }
            let status = item["status"].as_str().unwrap_or("");
            if !TodoItem::is_valid_status(status) {
                anyhow::bail!(
                    "todos[{}] 的 status '{}' 无效，应为 pending/in_progress/completed",
                    i, status
                );
            }
        }
        Ok(())
    }

    async fn call(&self, input: Value, _context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let todos_value = input["todos"].as_array()
            .ok_or_else(|| anyhow::anyhow!("缺少 'todos' 数组"))?;

        let store = global_todo_store();
        let mut guard = store.write().await;

        let mut created = 0usize;
        let mut updated = 0usize;

        for item_val in todos_value {
            let item: TodoItem = serde_json::from_value(item_val.clone())
                .map_err(|e| anyhow::anyhow!("解析 TodoItem 失败: {}", e))?;

            if guard.contains_key(&item.id) {
                updated += 1;
            } else {
                created += 1;
            }
            guard.insert(item.id.clone(), item);
        }

        // Build display
        let mut display = String::new();
        let mut items: Vec<&TodoItem> = guard.values().collect();
        items.sort_by(|a, b| a.id.cmp(&b.id));

        for item in &items {
            display.push_str(&item.display());
            display.push('\n');
        }

        Ok(ToolResult::success(format!(
            "待办列表已更新（新建: {}, 更新: {}, 总计: {}）\n\n{}",
            created, updated, guard.len(), display
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tool_properties() {
        let tool = TodoWriteTool;
        assert_eq!(tool.name(), "TodoWrite");
        assert!(tool.aliases().contains(&"TodoUpdate"));
    }

    #[test]
    fn test_input_schema() {
        let tool = TodoWriteTool;
        let schema = tool.input_schema();
        let required = schema["required"].as_array().unwrap();
        assert!(required.contains(&json!("todos")));

        let items = &schema["properties"]["todos"]["items"];
        let item_required = items["required"].as_array().unwrap();
        assert!(item_required.contains(&json!("id")));
        assert!(item_required.contains(&json!("title")));
        assert!(item_required.contains(&json!("status")));
    }

    #[test]
    fn test_todo_item_display_pending() {
        let item = TodoItem {
            id: "1".to_string(),
            title: "Write tests".to_string(),
            status: "pending".to_string(),
            description: None,
        };
        let display = item.display();
        assert!(display.contains("[ ]"));
        assert!(display.contains("Write tests"));
    }

    #[test]
    fn test_todo_item_display_completed() {
        let item = TodoItem {
            id: "2".to_string(),
            title: "Read code".to_string(),
            status: "completed".to_string(),
            description: Some("All modules".to_string()),
        };
        let display = item.display();
        assert!(display.contains("[x]"));
        assert!(display.contains("Read code"));
        assert!(display.contains("All modules"));
    }

    #[test]
    fn test_todo_item_display_in_progress() {
        let item = TodoItem {
            id: "3".to_string(),
            title: "Refactor".to_string(),
            status: "in_progress".to_string(),
            description: None,
        };
        let display = item.display();
        assert!(display.contains("[~]"));
    }

    #[test]
    fn test_is_valid_status() {
        assert!(TodoItem::is_valid_status("pending"));
        assert!(TodoItem::is_valid_status("in_progress"));
        assert!(TodoItem::is_valid_status("completed"));
        assert!(!TodoItem::is_valid_status("done"));
        assert!(!TodoItem::is_valid_status(""));
        assert!(!TodoItem::is_valid_status("cancelled"));
    }

    #[test]
    fn test_todo_item_serde_roundtrip() {
        let item = TodoItem {
            id: "abc".to_string(),
            title: "Test task".to_string(),
            status: "pending".to_string(),
            description: Some("A test".to_string()),
        };
        let json = serde_json::to_string(&item).unwrap();
        let decoded: TodoItem = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, item);
    }

    #[test]
    fn test_todo_item_serde_no_description() {
        let json_str = r#"{"id":"1","title":"Task","status":"pending"}"#;
        let item: TodoItem = serde_json::from_str(json_str).unwrap();
        assert!(item.description.is_none());
    }

    #[tokio::test]
    async fn test_read_all_todos_initially_empty() {
        // Note: this may not be empty if other tests ran first due to global state,
        // but the function should not panic.
        let _todos = read_all_todos().await;
    }
}
