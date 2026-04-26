use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;

use crate::agent::context::ToolUseContext;
use crate::tools::r#trait::Tool;
use crate::tools::result::ToolResult;

/// Memory entry with type and value.
#[derive(Debug, Clone)]
#[allow(dead_code)]
struct MemoryEntry {
    key: String,
    value: String,
    memory_type: String,
    updated_at: std::time::Instant,
}

/// Global in-memory store for the memory system.
static MEMORY_STORE: std::sync::OnceLock<Arc<RwLock<HashMap<String, MemoryEntry>>>> =
    std::sync::OnceLock::new();

fn global_memory_store() -> &'static Arc<RwLock<HashMap<String, MemoryEntry>>> {
    MEMORY_STORE.get_or_init(|| Arc::new(RwLock::new(HashMap::new())))
}

/// Memory 工具 — 读写 Agent 记忆系统
///
/// 允许 Agent 在会话中存储和检索信息。
/// 支持按 key 读写、列出所有键、删除键。
/// memory_type 可以是 "session"（会话级）或 "project"（项目级，持久化到磁盘）。
pub struct MemoryTool;

#[async_trait]
impl Tool for MemoryTool {
    fn name(&self) -> &str { "Memory" }

    fn aliases(&self) -> Vec<&str> { vec!["MemoryTool"] }

    fn description(&self) -> &str {
        "读写 Agent 记忆系统。支持存储、检索、列出和删除记忆条目。"
    }

    fn prompt(&self) -> String {
        r#"Read and write to the memory system.

Actions:
- "read": Read a memory entry by key. Requires: key.
- "write": Write a value to memory. Requires: key, value.
- "list": List all memory keys. No extra params needed.
- "delete": Delete a memory entry by key. Requires: key.

Optional: memory_type ("session" or "project"). Defaults to "session".
- session: In-memory only, lost when the session ends
- project: Persisted to .smartcode/memory/ on disk

Use memory to:
- Store intermediate results for later reference
- Keep track of discovered information across tool calls
- Save user preferences within the session"#.to_string()
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "enum": ["read", "write", "list", "delete"],
                    "description": "操作类型"
                },
                "key": {
                    "type": "string",
                    "description": "记忆条目的键（read/write/delete 时必填）"
                },
                "value": {
                    "type": "string",
                    "description": "要存储的值（write 时必填）"
                },
                "memory_type": {
                    "type": "string",
                    "enum": ["session", "project"],
                    "description": "记忆类型：session（会话级）或 project（项目级，持久化）"
                }
            },
            "required": ["action"]
        })
    }

    fn is_read_only(&self, input: &Value) -> bool {
        matches!(input["action"].as_str(), Some("read") | Some("list"))
    }

    fn is_concurrency_safe(&self, input: &Value) -> bool {
        // Read and list are safe; write and delete need exclusivity
        self.is_read_only(input)
    }

    async fn validate_input(
        &self,
        input: &Value,
        _context: &ToolUseContext,
    ) -> anyhow::Result<()> {
        let action = input["action"].as_str()
            .ok_or_else(|| anyhow::anyhow!("缺少 'action'"))?;

        match action {
            "read" | "delete" => {
                if input["key"].as_str().unwrap_or("").is_empty() {
                    anyhow::bail!("'{}' 操作需要 'key'", action);
                }
            }
            "write" => {
                if input["key"].as_str().unwrap_or("").is_empty() {
                    anyhow::bail!("'write' 操作需要 'key'");
                }
                if input["value"].as_str().is_none() {
                    anyhow::bail!("'write' 操作需要 'value'");
                }
            }
            "list" => {} // No extra params needed
            _ => {
                anyhow::bail!("无效的 action: '{}', 应为 read/write/list/delete", action);
            }
        }

        if let Some(mt) = input["memory_type"].as_str() {
            if !matches!(mt, "session" | "project") {
                anyhow::bail!("无效的 memory_type: '{}', 应为 session 或 project", mt);
            }
        }

        Ok(())
    }

    async fn call(&self, input: Value, context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let action = input["action"].as_str()
            .ok_or_else(|| anyhow::anyhow!("缺少 'action'"))?;
        let memory_type = input["memory_type"].as_str().unwrap_or("session");

        match action {
            "read" => {
                let key = input["key"].as_str().unwrap();
                self.do_read(key, memory_type, &context.cwd).await
            }
            "write" => {
                let key = input["key"].as_str().unwrap();
                let value = input["value"].as_str().unwrap();
                self.do_write(key, value, memory_type, &context.cwd).await
            }
            "list" => {
                self.do_list(memory_type, &context.cwd).await
            }
            "delete" => {
                let key = input["key"].as_str().unwrap();
                self.do_delete(key, memory_type, &context.cwd).await
            }
            _ => Ok(ToolResult::error(format!("无效的 action: {}", action))),
        }
    }
}

impl MemoryTool {
    async fn do_read(&self, key: &str, memory_type: &str, cwd: &str) -> anyhow::Result<ToolResult> {
        if memory_type == "project" {
            // Read from disk
            let path = Self::project_memory_path(cwd, key);
            match tokio::fs::read_to_string(&path).await {
                Ok(content) => Ok(ToolResult::success(content)),
                Err(_) => Ok(ToolResult::error(format!("未找到 project 记忆: {}", key))),
            }
        } else {
            // Read from in-memory store
            let store = global_memory_store();
            let guard = store.read().await;
            match guard.get(key) {
                Some(entry) => Ok(ToolResult::success(entry.value.clone())),
                None => Ok(ToolResult::error(format!("未找到 session 记忆: {}", key))),
            }
        }
    }

    async fn do_write(&self, key: &str, value: &str, memory_type: &str, cwd: &str) -> anyhow::Result<ToolResult> {
        if memory_type == "project" {
            // Write to disk
            let dir = Self::project_memory_dir(cwd);
            let _ = tokio::fs::create_dir_all(&dir).await;
            let path = Self::project_memory_path(cwd, key);
            tokio::fs::write(&path, value).await?;
            Ok(ToolResult::success(format!("已写入 project 记忆: {} ({} 字节)", key, value.len())))
        } else {
            // Write to in-memory store
            let store = global_memory_store();
            let mut guard = store.write().await;
            guard.insert(key.to_string(), MemoryEntry {
                key: key.to_string(),
                value: value.to_string(),
                memory_type: memory_type.to_string(),
                updated_at: std::time::Instant::now(),
            });
            Ok(ToolResult::success(format!("已写入 session 记忆: {} ({} 字节)", key, value.len())))
        }
    }

    async fn do_list(&self, memory_type: &str, cwd: &str) -> anyhow::Result<ToolResult> {
        if memory_type == "project" {
            let dir = Self::project_memory_dir(cwd);
            let mut keys = Vec::new();
            if let Ok(mut entries) = tokio::fs::read_dir(&dir).await {
                while let Ok(Some(entry)) = entries.next_entry().await {
                    if let Some(name) = entry.file_name().to_str() {
                        keys.push(name.to_string());
                    }
                }
            }
            keys.sort();
            if keys.is_empty() {
                Ok(ToolResult::success("没有 project 记忆条目。".to_string()))
            } else {
                Ok(ToolResult::success(format!("Project 记忆键:\n{}", keys.join("\n"))))
            }
        } else {
            let store = global_memory_store();
            let guard = store.read().await;
            let mut keys: Vec<&str> = guard.keys().map(|s| s.as_str()).collect();
            keys.sort();
            if keys.is_empty() {
                Ok(ToolResult::success("没有 session 记忆条目。".to_string()))
            } else {
                Ok(ToolResult::success(format!("Session 记忆键:\n{}", keys.join("\n"))))
            }
        }
    }

    async fn do_delete(&self, key: &str, memory_type: &str, cwd: &str) -> anyhow::Result<ToolResult> {
        if memory_type == "project" {
            let path = Self::project_memory_path(cwd, key);
            match tokio::fs::remove_file(&path).await {
                Ok(_) => Ok(ToolResult::success(format!("已删除 project 记忆: {}", key))),
                Err(_) => Ok(ToolResult::error(format!("未找到 project 记忆: {}", key))),
            }
        } else {
            let store = global_memory_store();
            let mut guard = store.write().await;
            if guard.remove(key).is_some() {
                Ok(ToolResult::success(format!("已删除 session 记忆: {}", key)))
            } else {
                Ok(ToolResult::error(format!("未找到 session 记忆: {}", key)))
            }
        }
    }

    fn project_memory_dir(cwd: &str) -> String {
        format!("{}/.smartcode/memory", cwd)
    }

    fn project_memory_path(cwd: &str, key: &str) -> String {
        // Sanitize key to prevent directory traversal
        let safe_key = key.replace(['/', '\\', '.', ' '], "_");
        format!("{}/.smartcode/memory/{}", cwd, safe_key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tool_properties() {
        let tool = MemoryTool;
        assert_eq!(tool.name(), "Memory");
        assert!(tool.aliases().contains(&"MemoryTool"));
    }

    #[test]
    fn test_input_schema() {
        let tool = MemoryTool;
        let schema = tool.input_schema();
        let required = schema["required"].as_array().unwrap();
        assert!(required.contains(&json!("action")));

        let action_enum = schema["properties"]["action"]["enum"].as_array().unwrap();
        assert!(action_enum.contains(&json!("read")));
        assert!(action_enum.contains(&json!("write")));
        assert!(action_enum.contains(&json!("list")));
        assert!(action_enum.contains(&json!("delete")));
    }

    #[test]
    fn test_is_read_only() {
        let tool = MemoryTool;
        assert!(tool.is_read_only(&json!({"action": "read"})));
        assert!(tool.is_read_only(&json!({"action": "list"})));
        assert!(!tool.is_read_only(&json!({"action": "write"})));
        assert!(!tool.is_read_only(&json!({"action": "delete"})));
    }

    #[test]
    fn test_is_concurrency_safe() {
        let tool = MemoryTool;
        assert!(tool.is_concurrency_safe(&json!({"action": "read"})));
        assert!(tool.is_concurrency_safe(&json!({"action": "list"})));
        assert!(!tool.is_concurrency_safe(&json!({"action": "write"})));
        assert!(!tool.is_concurrency_safe(&json!({"action": "delete"})));
    }

    #[test]
    fn test_project_memory_path_sanitization() {
        let path = MemoryTool::project_memory_path("/tmp/project", "../../etc/passwd");
        assert!(!path.contains(".."));
        assert!(path.starts_with("/tmp/project/.smartcode/memory/"));
    }

    #[test]
    fn test_project_memory_path_normal_key() {
        let path = MemoryTool::project_memory_path("/workspace", "my-key");
        assert_eq!(path, "/workspace/.smartcode/memory/my-key");
    }

    #[test]
    fn test_prompt_contains_actions() {
        let tool = MemoryTool;
        let prompt = tool.prompt();
        assert!(prompt.contains("read"));
        assert!(prompt.contains("write"));
        assert!(prompt.contains("list"));
        assert!(prompt.contains("delete"));
        assert!(prompt.contains("session"));
        assert!(prompt.contains("project"));
    }
}
