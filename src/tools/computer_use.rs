//! Computer Use 工具
//!
//! 提供截屏、鼠标、键盘、剪贴板等桌面操作能力。
//!
//! 对标 CC: `tools/ComputerTool/`

use async_trait::async_trait;
use serde_json::{json, Value};

use super::r#trait::Tool;
use super::result::ToolResult;
use crate::agent::context::ToolUseContext;
use crate::computer_use::executor::ComputerUseExecutor;
use crate::computer_use::types::{Action, ComputerUseInput, Coordinate, MouseButton};
use crate::permissions::PermissionDecision;

pub struct ComputerUseTool;

pub const COMPUTER_USE_TOOL_NAME: &str = "ComputerUse";

#[async_trait]
impl Tool for ComputerUseTool {
    fn name(&self) -> &str {
        COMPUTER_USE_TOOL_NAME
    }

    fn description(&self) -> &str {
        "Interact with the computer screen, mouse, keyboard, and clipboard"
    }

    fn prompt(&self) -> String {
        r#"Use a mouse and keyboard to interact with a computer, and take screenshots.

* This is an interface to a desktop GUI, and it does not have access to a terminal or the ability to run code.
* Some actions take time to process, so you may need to wait and then take a screenshot to verify that your action had the intended effect, and retry if not.
* The display size and the screenshot size will be provided to you.
* Coordinates are scaled to the screenshot, not the display.
* Click at exact coordinates; do not guess — take a screenshot to verify first.

Actions:
- screenshot: Take a screenshot of the current display
- zoom: Take a zoomed-in screenshot of a region around a coordinate
- click: Click at (x, y) with optional button and click count
- move_mouse: Move mouse to (x, y)
- drag: Drag from (x, y) to end coordinate
- scroll: Scroll at (x, y) with dx/dy
- type: Type text using keyboard
- key: Press key combination (e.g. "ctrl+c", "alt+tab", "return")
- clipboard_read: Read clipboard content
- clipboard_write: Write text to clipboard
- get_frontmost_app: Get info about the frontmost application
- get_display_size: Get display dimensions and scale factor

Parameters:
- action (required): The action to perform
- coordinate: [x, y] for click/move/drag/scroll/zoom
- end_coordinate: [x, y] for drag end point
- text: Text for type/clipboard_write
- key_sequence: Key combo for key action (e.g. "ctrl+shift+a")
- button: Mouse button ("left", "right", "middle")
- click_count: Number of clicks (1=single, 2=double, 3=triple)
- scroll_dx/scroll_dy: Scroll amounts
- display_id: Display ID for multi-monitor"#
            .to_string()
    }

    fn search_hint(&self) -> Option<&str> {
        Some("screenshot mouse keyboard click type scroll clipboard computer gui desktop")
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "required": ["action"],
            "properties": {
                "action": {
                    "type": "string",
                    "enum": [
                        "screenshot", "zoom", "click", "move_mouse", "drag",
                        "scroll", "type", "key", "clipboard_read", "clipboard_write",
                        "get_frontmost_app", "get_display_size"
                    ],
                    "description": "The action to perform."
                },
                "coordinate": {
                    "type": "array",
                    "items": {"type": "integer"},
                    "minItems": 2,
                    "maxItems": 2,
                    "description": "[x, y] coordinate for click/move/drag/scroll/zoom."
                },
                "end_coordinate": {
                    "type": "array",
                    "items": {"type": "integer"},
                    "minItems": 2,
                    "maxItems": 2,
                    "description": "[x, y] end coordinate for drag."
                },
                "text": {
                    "type": "string",
                    "description": "Text for type/clipboard_write."
                },
                "key_sequence": {
                    "type": "string",
                    "description": "Key combination (e.g. 'ctrl+c', 'return')."
                },
                "button": {
                    "type": "string",
                    "enum": ["left", "right", "middle"],
                    "description": "Mouse button for click."
                },
                "click_count": {
                    "type": "integer",
                    "description": "Number of clicks.",
                    "default": 1
                },
                "scroll_dx": {
                    "type": "integer",
                    "description": "Horizontal scroll amount."
                },
                "scroll_dy": {
                    "type": "integer",
                    "description": "Vertical scroll amount."
                },
                "display_id": {
                    "type": "integer",
                    "description": "Display ID for multi-monitor setup."
                }
            },
            "additionalProperties": false
        })
    }

    async fn validate_input(
        &self,
        input: &Value,
        _context: &ToolUseContext,
    ) -> anyhow::Result<()> {
        let action = input
            .get("action")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if action.is_empty() {
            anyhow::bail!("action is required for ComputerUse");
        }
        // 验证 action 值合法性
        let valid = [
            "screenshot", "zoom", "click", "move_mouse", "drag", "scroll",
            "type", "key", "clipboard_read", "clipboard_write",
            "get_frontmost_app", "get_display_size",
        ];
        if !valid.contains(&action) {
            anyhow::bail!("Invalid action '{}'. Valid: {:?}", action, valid);
        }
        Ok(())
    }

    async fn check_permissions(
        &self,
        input: &Value,
        _context: &ToolUseContext,
    ) -> PermissionDecision {
        let action = input
            .get("action")
            .and_then(|v| v.as_str())
            .unwrap_or("");

        // 只读操作不需要确认
        match action {
            "screenshot" | "zoom" | "get_frontmost_app" | "get_display_size" | "clipboard_read" => {
                PermissionDecision::Allow
            }
            // 输入操作需要用户确认
            _ => PermissionDecision::Ask {
                reason: format!("Computer Use: {}", action),
            },
        }
    }

    fn is_read_only(&self, input: &Value) -> bool {
        let action = input
            .get("action")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        matches!(
            action,
            "screenshot" | "zoom" | "get_frontmost_app" | "get_display_size" | "clipboard_read"
        )
    }

    async fn call(
        &self,
        input: Value,
        _context: &ToolUseContext,
    ) -> anyhow::Result<ToolResult> {
        let executor = ComputerUseExecutor::new()
            .map_err(|e| anyhow::anyhow!("ComputerUse not available: {}", e))?;

        // 解析输入
        let action_str = input
            .get("action")
            .and_then(|v| v.as_str())
            .unwrap_or("screenshot");

        let action: Action = serde_json::from_value(json!(action_str))
            .map_err(|e| anyhow::anyhow!("Invalid action: {}", e))?;

        let coordinate = input.get("coordinate").and_then(|v| {
            let arr = v.as_array()?;
            Some(Coordinate {
                x: arr.first()?.as_i64()? as i32,
                y: arr.get(1)?.as_i64()? as i32,
            })
        });

        let end_coordinate = input.get("end_coordinate").and_then(|v| {
            let arr = v.as_array()?;
            Some(Coordinate {
                x: arr.first()?.as_i64()? as i32,
                y: arr.get(1)?.as_i64()? as i32,
            })
        });

        let text = input.get("text").and_then(|v| v.as_str()).map(|s| s.to_string());
        let key_sequence = input
            .get("key_sequence")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());

        let button = input.get("button").and_then(|v| {
            let s = v.as_str()?;
            match s {
                "left" => Some(MouseButton::Left),
                "right" => Some(MouseButton::Right),
                "middle" => Some(MouseButton::Middle),
                _ => None,
            }
        });

        let click_count = input
            .get("click_count")
            .and_then(|v| v.as_u64())
            .unwrap_or(1) as u32;

        let scroll_dx = input.get("scroll_dx").and_then(|v| v.as_i64()).map(|v| v as i32);
        let scroll_dy = input.get("scroll_dy").and_then(|v| v.as_i64()).map(|v| v as i32);
        let display_id = input.get("display_id").and_then(|v| v.as_u64()).map(|v| v as u32);

        let cu_input = ComputerUseInput {
            action,
            coordinate,
            end_coordinate,
            text,
            key_sequence,
            button,
            click_count,
            scroll_dx,
            scroll_dy,
            display_id,
        };

        let output = executor.execute(&cu_input).await;

        if output.success {
            if let Some(screenshot) = output.screenshot {
                // 返回截屏作为 base64 图片
                let result = json!({
                    "type": "screenshot",
                    "width": screenshot.width,
                    "height": screenshot.height,
                    "mime_type": screenshot.mime_type,
                    "base64_data": screenshot.data,
                });
                Ok(ToolResult::success(serde_json::to_string(&result)?))
            } else {
                Ok(ToolResult::success(
                    output.text.unwrap_or_else(|| "ok".to_string()),
                ))
            }
        } else {
            let err_msg = output.error.unwrap_or_else(|| "Unknown error".to_string());
            Ok(ToolResult::error(err_msg))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tool_name() {
        let tool = ComputerUseTool;
        assert_eq!(tool.name(), "ComputerUse");
    }

    #[test]
    fn test_input_schema() {
        let tool = ComputerUseTool;
        let schema = tool.input_schema();
        let required = schema.get("required").unwrap().as_array().unwrap();
        assert!(required.iter().any(|v| v.as_str() == Some("action")));
    }

    #[test]
    fn test_is_read_only() {
        let tool = ComputerUseTool;
        assert!(tool.is_read_only(&json!({"action": "screenshot"})));
        assert!(tool.is_read_only(&json!({"action": "get_display_size"})));
        assert!(!tool.is_read_only(&json!({"action": "click"})));
        assert!(!tool.is_read_only(&json!({"action": "type"})));
    }

    #[test]
    fn test_permissions_read_only_actions() {
        let tool = ComputerUseTool;
        // Screenshot-type actions should be read-only
        assert!(tool.is_read_only(&json!({"action": "clipboard_read"})));
        assert!(tool.is_read_only(&json!({"action": "zoom"})));
        // Write actions should not be read-only
        assert!(!tool.is_read_only(&json!({"action": "key"})));
        assert!(!tool.is_read_only(&json!({"action": "scroll"})));
    }
}
