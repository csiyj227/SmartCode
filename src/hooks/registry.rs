use std::collections::HashMap;
use std::path::Path;
use super::events::HookEvent;
use serde::{Deserialize, Serialize};

/// A registered hook handler.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HookHandler {
    pub event: HookEvent,
    pub handler_type: HandlerType,
    /// Shell command, HTTP URL, or agent prompt.
    pub target: String,
    /// Timeout in milliseconds.
    pub timeout_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HandlerType {
    Shell,
    Http,
    Agent,
}

/// Registry of all hook handlers, indexed by event type.
pub struct HookRegistry {
    handlers: HashMap<HookEvent, Vec<HookHandler>>,
}

impl HookRegistry {
    pub fn new() -> Self {
        Self {
            handlers: HashMap::new(),
        }
    }

    pub fn register(&mut self, handler: HookHandler) {
        self.handlers
            .entry(handler.event)
            .or_default()
            .push(handler);
    }

    pub fn get_handlers(&self, event: HookEvent) -> &[HookHandler] {
        self.handlers.get(&event).map(|v| v.as_slice()).unwrap_or(&[])
    }

    /// 从 settings.json 的 hooks 字段加载 hook 配置
    ///
    /// 期望格式（兼容 SmartCode）：
    /// ```json
    /// {
    ///   "hooks": {
    ///     "before_tool_call": [
    ///       { "type": "shell", "command": "echo pre-hook" }
    ///     ],
    ///     "after_file_edit": [
    ///       { "type": "shell", "command": "cargo fmt -- $FILE_PATH", "timeout": 10000 }
    ///     ]
    ///   }
    /// }
    /// ```
    pub fn load_from_config(&mut self, config: &serde_json::Value) {
        let hooks_obj = match config.get("hooks").and_then(|v| v.as_object()) {
            Some(obj) => obj,
            None => return,
        };

        for (event_name, handlers_val) in hooks_obj {
            let event = match HookEvent::from_str(event_name) {
                Some(e) => e,
                None => {
                    tracing::warn!("未知的 hook 事件: {}", event_name);
                    continue;
                }
            };

            let handlers_arr = match handlers_val.as_array() {
                Some(arr) => arr,
                None => continue,
            };

            for handler_val in handlers_arr {
                if let Some(handler) = Self::parse_handler(event, handler_val) {
                    self.register(handler);
                }
            }
        }
    }

    /// 从多个配置目录加载 hooks
    ///
    /// 搜索顺序（后者覆盖前者）：
    /// 1. ~/.config/smartcode/settings.json
    /// 2. .smartcode/settings.json
    /// 3. .smartcode/settings.local.json
    pub fn load_from_directories(&mut self, cwd: &str) {
        let config_paths = vec![
            dirs::config_dir()
                .map(|d| d.join("smartcode/settings.json"))
                .unwrap_or_default(),
            Path::new(cwd).join(".smartcode/settings.json").to_path_buf(),
            Path::new(cwd).join(".smartcode/settings.local.json").to_path_buf(),
        ];

        for path in config_paths {
            if path.exists() {
                match std::fs::read_to_string(&path) {
                    Ok(content) => {
                        match serde_json::from_str::<serde_json::Value>(&content) {
                            Ok(config) => {
                                self.load_from_config(&config);
                                tracing::debug!("加载 hooks 配置: {}", path.display());
                            }
                            Err(e) => {
                                tracing::warn!("解析 hooks 配置失败 {}: {}", path.display(), e);
                            }
                        }
                    }
                    Err(e) => {
                        tracing::warn!("读取 hooks 配置失败 {}: {}", path.display(), e);
                    }
                }
            }
        }
    }

    /// 解析单个 handler 配置
    fn parse_handler(event: HookEvent, val: &serde_json::Value) -> Option<HookHandler> {
        let handler_type_str = val.get("type")
            .and_then(|v| v.as_str())
            .unwrap_or("shell");

        let handler_type = match handler_type_str {
            "shell" | "command" => HandlerType::Shell,
            "http" | "webhook" => HandlerType::Http,
            "agent" => HandlerType::Agent,
            _ => {
                tracing::warn!("未知的 handler 类型: {}", handler_type_str);
                return None;
            }
        };

        let target = val.get("command")
            .or_else(|| val.get("url"))
            .or_else(|| val.get("target"))
            .or_else(|| val.get("prompt"))
            .and_then(|v| v.as_str())?
            .to_string();

        let timeout_ms = val.get("timeout")
            .and_then(|v| v.as_u64())
            .unwrap_or(5000);

        Some(HookHandler {
            event,
            handler_type,
            target,
            timeout_ms,
        })
    }

    /// 已注册的总 handler 数
    pub fn handler_count(&self) -> usize {
        self.handlers.values().map(|v| v.len()).sum()
    }

    /// 是否有任何 handler
    pub fn is_empty(&self) -> bool {
        self.handlers.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::events::HookEvent;

    fn make_handler(event: HookEvent, target: &str) -> HookHandler {
        HookHandler {
            event,
            handler_type: HandlerType::Shell,
            target: target.to_string(),
            timeout_ms: 5000,
        }
    }

    #[test]
    fn test_empty_registry() {
        let registry = HookRegistry::new();
        assert!(registry.get_handlers(HookEvent::BeforeToolCall).is_empty());
    }

    #[test]
    fn test_register_and_get() {
        let mut registry = HookRegistry::new();
        registry.register(make_handler(HookEvent::BeforeToolCall, "echo pre"));
        let handlers = registry.get_handlers(HookEvent::BeforeToolCall);
        assert_eq!(handlers.len(), 1);
        assert_eq!(handlers[0].target, "echo pre");
    }

    #[test]
    fn test_multiple_handlers_same_event() {
        let mut registry = HookRegistry::new();
        registry.register(make_handler(HookEvent::AfterFileEdit, "lint"));
        registry.register(make_handler(HookEvent::AfterFileEdit, "format"));
        let handlers = registry.get_handlers(HookEvent::AfterFileEdit);
        assert_eq!(handlers.len(), 2);
    }

    #[test]
    fn test_different_events_isolated() {
        let mut registry = HookRegistry::new();
        registry.register(make_handler(HookEvent::SessionStart, "start.sh"));
        registry.register(make_handler(HookEvent::SessionEnd, "end.sh"));
        assert_eq!(registry.get_handlers(HookEvent::SessionStart).len(), 1);
        assert_eq!(registry.get_handlers(HookEvent::SessionEnd).len(), 1);
        assert!(registry.get_handlers(HookEvent::BeforeToolCall).is_empty());
    }

    #[test]
    fn test_handler_type_serde() {
        let json = serde_json::to_string(&HandlerType::Shell).unwrap();
        assert_eq!(json, "\"shell\"");
        let json = serde_json::to_string(&HandlerType::Http).unwrap();
        assert_eq!(json, "\"http\"");
        let json = serde_json::to_string(&HandlerType::Agent).unwrap();
        assert_eq!(json, "\"agent\"");

        let de: HandlerType = serde_json::from_str("\"shell\"").unwrap();
        assert_eq!(de, HandlerType::Shell);
    }

    #[test]
    fn test_hook_handler_serde() {
        let handler = make_handler(HookEvent::ToolError, "notify.sh");
        let json = serde_json::to_string(&handler).unwrap();
        let de: HookHandler = serde_json::from_str(&json).unwrap();
        assert_eq!(de.event, HookEvent::ToolError);
        assert_eq!(de.target, "notify.sh");
        assert_eq!(de.timeout_ms, 5000);
        assert_eq!(de.handler_type, HandlerType::Shell);
    }

    #[test]
    fn test_load_from_config() {
        let config: serde_json::Value = serde_json::json!({
            "hooks": {
                "before_tool_call": [
                    { "type": "shell", "command": "echo before" }
                ],
                "after_file_edit": [
                    { "type": "shell", "command": "cargo fmt", "timeout": 10000 },
                    { "type": "http", "url": "https://example.com/webhook" }
                ]
            }
        });

        let mut registry = HookRegistry::new();
        registry.load_from_config(&config);

        assert_eq!(registry.get_handlers(HookEvent::BeforeToolCall).len(), 1);
        assert_eq!(registry.get_handlers(HookEvent::BeforeToolCall)[0].target, "echo before");

        assert_eq!(registry.get_handlers(HookEvent::AfterFileEdit).len(), 2);
        assert_eq!(registry.get_handlers(HookEvent::AfterFileEdit)[0].timeout_ms, 10000);
        assert_eq!(registry.get_handlers(HookEvent::AfterFileEdit)[1].handler_type, HandlerType::Http);
    }

    #[test]
    fn test_load_from_config_empty() {
        let config: serde_json::Value = serde_json::json!({});
        let mut registry = HookRegistry::new();
        registry.load_from_config(&config);
        assert!(registry.is_empty());
    }

    #[test]
    fn test_load_from_config_unknown_event() {
        let config: serde_json::Value = serde_json::json!({
            "hooks": {
                "unknown_event": [
                    { "type": "shell", "command": "echo x" }
                ]
            }
        });
        let mut registry = HookRegistry::new();
        registry.load_from_config(&config);
        assert!(registry.is_empty());
    }

    #[test]
    fn test_parse_handler_shell() {
        let val = serde_json::json!({ "type": "shell", "command": "echo test" });
        let handler = HookRegistry::parse_handler(HookEvent::SessionStart, &val).unwrap();
        assert_eq!(handler.handler_type, HandlerType::Shell);
        assert_eq!(handler.target, "echo test");
        assert_eq!(handler.timeout_ms, 5000);
    }

    #[test]
    fn test_parse_handler_http() {
        let val = serde_json::json!({ "type": "webhook", "url": "https://api.example.com/hook" });
        let handler = HookRegistry::parse_handler(HookEvent::SessionStart, &val).unwrap();
        assert_eq!(handler.handler_type, HandlerType::Http);
        assert_eq!(handler.target, "https://api.example.com/hook");
    }

    #[test]
    fn test_parse_handler_missing_target() {
        let val = serde_json::json!({ "type": "shell" });
        assert!(HookRegistry::parse_handler(HookEvent::SessionStart, &val).is_none());
    }

    #[test]
    fn test_handler_count() {
        let mut registry = HookRegistry::new();
        registry.register(make_handler(HookEvent::SessionStart, "a"));
        registry.register(make_handler(HookEvent::SessionStart, "b"));
        registry.register(make_handler(HookEvent::SessionEnd, "c"));
        assert_eq!(registry.handler_count(), 3);
    }
}
