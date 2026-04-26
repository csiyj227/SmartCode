//! Hook 配置校验
//!
//! 定义 Hook 事件类型、命令格式和校验逻辑。

use std::collections::HashMap;
use std::fmt;
use serde::{Deserialize, Serialize};

/// Hook 事件类型
///
/// 定义 SmartCode 中可以挂载 Hook 的生命周期事件。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HookEvent {
    /// 工具调用前
    PreToolUse,
    /// 工具调用后
    PostToolUse,
    /// 用户提交前
    PreUserPromptSubmit,
    /// 通知
    Notification,
    /// Agent 停止
    Stop,
    /// 子Agent 停止
    SubagentStop,
}

impl fmt::Display for HookEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HookEvent::PreToolUse => write!(f, "pre_tool_use"),
            HookEvent::PostToolUse => write!(f, "post_tool_use"),
            HookEvent::PreUserPromptSubmit => write!(f, "pre_user_prompt_submit"),
            HookEvent::Notification => write!(f, "notification"),
            HookEvent::Stop => write!(f, "stop"),
            HookEvent::SubagentStop => write!(f, "subagent_stop"),
        }
    }
}

/// Shell 类型
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShellType {
    /// Bash shell
    Bash,
    /// Zsh shell
    Zsh,
    /// POSIX sh
    Sh,
    /// Fish shell
    Fish,
}

impl fmt::Display for ShellType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ShellType::Bash => write!(f, "bash"),
            ShellType::Zsh => write!(f, "zsh"),
            ShellType::Sh => write!(f, "sh"),
            ShellType::Fish => write!(f, "fish"),
        }
    }
}

/// Hook 命令定义
///
/// 目前只支持 Shell 命令类型，未来可扩展其他类型。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum HookCommand {
    /// Shell 命令 hook
    #[serde(rename = "command")]
    Shell {
        /// 要执行的命令
        command: String,
        /// 使用的 shell 类型（默认由系统决定）
        #[serde(default)]
        shell: Option<ShellType>,
        /// 超时时间（毫秒），默认 10000
        #[serde(default = "default_timeout")]
        timeout: u64,
    },
}

/// 默认超时时间: 10 秒
fn default_timeout() -> u64 {
    10000
}

/// Hook 匹配器
///
/// 定义某个事件上的一组 Hook，可以通过 matcher 字段过滤工具名。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HookMatcher {
    /// 工具名匹配模式（glob），None 表示匹配所有
    #[serde(default)]
    pub matcher: Option<String>,
    /// Hook 命令列表
    pub hooks: Vec<HookCommand>,
}

/// Hook 设置（事件 -> 匹配器列表）
pub type HooksSettings = HashMap<HookEvent, Vec<HookMatcher>>;

/// 校验错误
///
/// 包含错误发生的配置路径和错误信息。
#[derive(Debug, Clone)]
pub struct ValidationError {
    /// 配置路径（如 "hooks.pre_tool_use[0].hooks[1].command"）
    pub path: String,
    /// 错误信息
    pub message: String,
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path, self.message)
    }
}

impl std::error::Error for ValidationError {}

/// 所有合法的 hook 事件名称
const VALID_EVENTS: &[&str] = &[
    "pre_tool_use",
    "post_tool_use",
    "pre_user_prompt_submit",
    "notification",
    "stop",
    "subagent_stop",
];

/// 校验 Hook 配置
///
/// 接受一个 JSON 值，校验其结构是否符合 Hook 配置的 schema。
/// 如果校验通过，返回解析后的 `HooksSettings`；
/// 否则返回所有校验错误的列表。
///
/// # 参数
/// - `raw`: 原始 JSON 配置
///
/// # 校验规则
/// - 顶层必须是对象
/// - 键必须是合法的 HookEvent 名称
/// - 每个事件的值必须是数组
/// - 数组中的每个元素必须有 "hooks" 字段
/// - 每个 hook 命令必须有 "type" 和 "command" 字段
pub fn validate_hooks(raw: &serde_json::Value) -> Result<HooksSettings, Vec<ValidationError>> {
    let mut errors = Vec::new();

    let obj = match raw.as_object() {
        Some(obj) => obj,
        None => {
            errors.push(ValidationError {
                path: "hooks".to_string(),
                message: "必须是一个对象".to_string(),
            });
            return Err(errors);
        }
    };

    // 检查无效的事件名
    for key in obj.keys() {
        if !VALID_EVENTS.contains(&key.as_str()) {
            errors.push(ValidationError {
                path: format!("hooks.{}", key),
                message: format!(
                    "未知的 hook 事件: '{}', 合法值: {}",
                    key,
                    VALID_EVENTS.join(", ")
                ),
            });
        }
    }

    // 校验每个事件的匹配器列表
    for (event_name, matchers_value) in obj {
        let path_prefix = format!("hooks.{}", event_name);

        let matchers_arr = match matchers_value.as_array() {
            Some(arr) => arr,
            None => {
                errors.push(ValidationError {
                    path: path_prefix,
                    message: "必须是一个数组".to_string(),
                });
                continue;
            }
        };

        for (i, matcher_value) in matchers_arr.iter().enumerate() {
            let matcher_path = format!("{}[{}]", path_prefix, i);

            let matcher_obj = match matcher_value.as_object() {
                Some(obj) => obj,
                None => {
                    errors.push(ValidationError {
                        path: matcher_path,
                        message: "必须是一个对象".to_string(),
                    });
                    continue;
                }
            };

            // 校验 hooks 字段
            match matcher_obj.get("hooks") {
                Some(hooks_value) => {
                    let hooks_path = format!("{}.hooks", matcher_path);
                    match hooks_value.as_array() {
                        Some(hooks_arr) => {
                            for (j, cmd_value) in hooks_arr.iter().enumerate() {
                                let cmd_path = format!("{}[{}]", hooks_path, j);
                                let cmd_errors = validate_hook_command(cmd_value, &cmd_path);
                                errors.extend(cmd_errors);
                            }
                        }
                        None => {
                            errors.push(ValidationError {
                                path: hooks_path,
                                message: "必须是一个数组".to_string(),
                            });
                        }
                    }
                }
                None => {
                    errors.push(ValidationError {
                        path: matcher_path,
                        message: "缺少必需的 'hooks' 字段".to_string(),
                    });
                }
            }
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    // 所有校验通过，尝试反序列化
    match serde_json::from_value::<HooksSettings>(raw.clone()) {
        Ok(settings) => Ok(settings),
        Err(e) => {
            errors.push(ValidationError {
                path: "hooks".to_string(),
                message: format!("反序列化失败: {}", e),
            });
            Err(errors)
        }
    }
}

/// 校验单个 HookCommand
///
/// 检查命令对象是否包含必需的字段和正确的类型。
fn validate_hook_command(cmd: &serde_json::Value, path: &str) -> Vec<ValidationError> {
    let mut errors = Vec::new();

    let obj = match cmd.as_object() {
        Some(obj) => obj,
        None => {
            errors.push(ValidationError {
                path: path.to_string(),
                message: "hook 命令必须是一个对象".to_string(),
            });
            return errors;
        }
    };

    // 校验 type 字段
    match obj.get("type") {
        Some(type_value) => {
            if let Some(type_str) = type_value.as_str() {
                if type_str != "command" {
                    errors.push(ValidationError {
                        path: format!("{}.type", path),
                        message: format!("未知的 hook 类型: '{}', 当前只支持 'command'", type_str),
                    });
                }
            } else {
                errors.push(ValidationError {
                    path: format!("{}.type", path),
                    message: "type 必须是字符串".to_string(),
                });
            }
        }
        None => {
            errors.push(ValidationError {
                path: path.to_string(),
                message: "缺少必需的 'type' 字段".to_string(),
            });
        }
    }

    // 校验 command 字段
    match obj.get("command") {
        Some(cmd_value) => {
            if let Some(cmd_str) = cmd_value.as_str() {
                if cmd_str.trim().is_empty() {
                    errors.push(ValidationError {
                        path: format!("{}.command", path),
                        message: "command 不能为空".to_string(),
                    });
                }
            } else {
                errors.push(ValidationError {
                    path: format!("{}.command", path),
                    message: "command 必须是字符串".to_string(),
                });
            }
        }
        None => {
            errors.push(ValidationError {
                path: path.to_string(),
                message: "缺少必需的 'command' 字段".to_string(),
            });
        }
    }

    // 校验 timeout 字段（如果存在）
    if let Some(timeout_value) = obj.get("timeout") {
        if !timeout_value.is_u64() && !timeout_value.is_i64() {
            errors.push(ValidationError {
                path: format!("{}.timeout", path),
                message: "timeout 必须是一个正整数（毫秒）".to_string(),
            });
        }
    }

    errors
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_hook_event_display() {
        assert_eq!(HookEvent::PreToolUse.to_string(), "pre_tool_use");
        assert_eq!(HookEvent::PostToolUse.to_string(), "post_tool_use");
        assert_eq!(HookEvent::Notification.to_string(), "notification");
        assert_eq!(HookEvent::Stop.to_string(), "stop");
        assert_eq!(HookEvent::SubagentStop.to_string(), "subagent_stop");
        assert_eq!(
            HookEvent::PreUserPromptSubmit.to_string(),
            "pre_user_prompt_submit"
        );
    }

    #[test]
    fn test_hook_event_serde_roundtrip() {
        let event = HookEvent::PreToolUse;
        let json = serde_json::to_string(&event).unwrap();
        assert_eq!(json, "\"pre_tool_use\"");
        let deserialized: HookEvent = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized, event);
    }

    #[test]
    fn test_validation_error_display() {
        let err = ValidationError {
            path: "hooks.pre_tool_use[0]".to_string(),
            message: "缺少 hooks 字段".to_string(),
        };
        assert_eq!(err.to_string(), "hooks.pre_tool_use[0]: 缺少 hooks 字段");
    }

    #[test]
    fn test_validate_hooks_valid() {
        let raw = json!({
            "pre_tool_use": [
                {
                    "matcher": "Bash",
                    "hooks": [
                        {
                            "type": "command",
                            "command": "echo hello"
                        }
                    ]
                }
            ]
        });
        let result = validate_hooks(&raw);
        assert!(result.is_ok());
        let settings = result.unwrap();
        assert!(settings.contains_key(&HookEvent::PreToolUse));
    }

    #[test]
    fn test_validate_hooks_not_object() {
        let raw = json!("not an object");
        let result = validate_hooks(&raw);
        assert!(result.is_err());
        let errors = result.unwrap_err();
        assert_eq!(errors.len(), 1);
        assert!(errors[0].message.contains("对象"));
    }

    #[test]
    fn test_validate_hooks_unknown_event() {
        let raw = json!({
            "unknown_event": []
        });
        let result = validate_hooks(&raw);
        assert!(result.is_err());
        let errors = result.unwrap_err();
        assert!(errors.iter().any(|e| e.message.contains("未知的 hook 事件")));
    }

    #[test]
    fn test_validate_hooks_missing_hooks_field() {
        let raw = json!({
            "pre_tool_use": [
                {
                    "matcher": "Bash"
                }
            ]
        });
        let result = validate_hooks(&raw);
        assert!(result.is_err());
        let errors = result.unwrap_err();
        assert!(errors.iter().any(|e| e.message.contains("hooks")));
    }

    #[test]
    fn test_validate_hook_command_missing_type() {
        let cmd = json!({
            "command": "echo hello"
        });
        let errors = validate_hook_command(&cmd, "test");
        assert!(errors.iter().any(|e| e.message.contains("type")));
    }

    #[test]
    fn test_validate_hook_command_missing_command() {
        let cmd = json!({
            "type": "command"
        });
        let errors = validate_hook_command(&cmd, "test");
        assert!(errors.iter().any(|e| e.message.contains("command")));
    }

    #[test]
    fn test_validate_hook_command_empty_command() {
        let cmd = json!({
            "type": "command",
            "command": "  "
        });
        let errors = validate_hook_command(&cmd, "test");
        assert!(errors.iter().any(|e| e.message.contains("空")));
    }

    #[test]
    fn test_validate_hook_command_unknown_type() {
        let cmd = json!({
            "type": "webhook",
            "command": "echo hello"
        });
        let errors = validate_hook_command(&cmd, "test");
        assert!(errors.iter().any(|e| e.message.contains("未知的 hook 类型")));
    }

    #[test]
    fn test_validate_hook_command_valid() {
        let cmd = json!({
            "type": "command",
            "command": "echo hello",
            "timeout": 5000
        });
        let errors = validate_hook_command(&cmd, "test");
        assert!(errors.is_empty());
    }

    #[test]
    fn test_hook_command_default_timeout() {
        let json_str = r#"{"type": "command", "command": "echo hello"}"#;
        let cmd: HookCommand = serde_json::from_str(json_str).unwrap();
        match cmd {
            HookCommand::Shell { timeout, .. } => {
                assert_eq!(timeout, 10000);
            }
        }
    }

    #[test]
    fn test_hook_matcher_serde() {
        let matcher = HookMatcher {
            matcher: Some("Bash".to_string()),
            hooks: vec![HookCommand::Shell {
                command: "echo test".to_string(),
                shell: Some(ShellType::Bash),
                timeout: 5000,
            }],
        };
        let json = serde_json::to_value(&matcher).unwrap();
        assert_eq!(json["matcher"], "Bash");
        assert_eq!(json["hooks"][0]["type"], "command");
        assert_eq!(json["hooks"][0]["command"], "echo test");
    }

    #[test]
    fn test_shell_type_display() {
        assert_eq!(ShellType::Bash.to_string(), "bash");
        assert_eq!(ShellType::Zsh.to_string(), "zsh");
        assert_eq!(ShellType::Sh.to_string(), "sh");
        assert_eq!(ShellType::Fish.to_string(), "fish");
    }
}
