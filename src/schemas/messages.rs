//! 消息格式 Schema
//!
//! 定义消息结构校验、内容类型枚举和对话序列验证。

use serde_json::Value;

/// 消息内容类型
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContentType {
    /// 纯文本
    Text,
    /// 图片
    Image,
    /// 工具调用请求
    ToolUse,
    /// 工具调用结果
    ToolResult,
    /// 系统提醒（注入到对话中的额外指令）
    SystemReminder,
}

impl ContentType {
    /// 返回对应的字符串标识
    pub fn as_str(&self) -> &'static str {
        match self {
            ContentType::Text => "text",
            ContentType::Image => "image",
            ContentType::ToolUse => "tool_use",
            ContentType::ToolResult => "tool_result",
            ContentType::SystemReminder => "system_reminder",
        }
    }

    /// 从字符串解析内容类型
    pub fn from_str(s: &str) -> Option<ContentType> {
        match s {
            "text" => Some(ContentType::Text),
            "image" => Some(ContentType::Image),
            "tool_use" => Some(ContentType::ToolUse),
            "tool_result" => Some(ContentType::ToolResult),
            "system_reminder" => Some(ContentType::SystemReminder),
            _ => None,
        }
    }
}

/// 消息 Schema 定义
#[derive(Debug, Clone)]
pub struct MessageSchema {
    /// 消息角色（如 "user", "assistant", "system"）
    pub role: String,
    /// 允许的内容类型列表
    pub content_types: Vec<ContentType>,
    /// 最大内容长度（字符数，可选）
    pub max_length: Option<usize>,
}

/// 合法的消息角色
const VALID_ROLES: &[&str] = &["user", "assistant", "system"];

/// 校验单条消息
///
/// 检查消息是否为合法的 JSON 对象、是否包含必要字段、角色是否合法。
/// 返回错误信息列表，空列表表示通过。
pub fn validate_message(msg: &Value) -> Vec<String> {
    let mut errors = Vec::new();

    let obj = match msg.as_object() {
        Some(o) => o,
        None => {
            errors.push("消息必须是 JSON 对象".to_string());
            return errors;
        }
    };

    // 校验 role
    match obj.get("role").and_then(|r| r.as_str()) {
        Some(role) => {
            if !VALID_ROLES.contains(&role) {
                errors.push(format!(
                    "无效的消息角色: '{}', 合法值: {}",
                    role,
                    VALID_ROLES.join(", ")
                ));
            }
        }
        None => {
            errors.push("消息缺少 'role' 字段或 role 不是字符串".to_string());
        }
    }

    // 校验 content
    if !obj.contains_key("content") {
        errors.push("消息缺少 'content' 字段".to_string());
    } else {
        let content = &obj["content"];
        // content 可以是字符串或数组
        if !content.is_string() && !content.is_array() {
            errors.push("'content' 必须是字符串或数组".to_string());
        }

        // 如果是数组，校验每个 content block
        if let Some(blocks) = content.as_array() {
            for (i, block) in blocks.iter().enumerate() {
                if let Some(block_obj) = block.as_object() {
                    if !block_obj.contains_key("type") {
                        errors.push(format!("content[{}] 缺少 'type' 字段", i));
                    }
                } else {
                    errors.push(format!("content[{}] 必须是对象", i));
                }
            }
        }
    }

    errors
}

/// 校验对话消息序列
///
/// 检查对话整体结构：
/// - 不能为空
/// - 角色交替规则（user/assistant 交替，不能连续相同角色）
/// - system 消息只能出现在开头
pub fn validate_conversation(msgs: &[Value]) -> Vec<String> {
    let mut errors = Vec::new();

    if msgs.is_empty() {
        errors.push("对话不能为空".to_string());
        return errors;
    }

    // 逐条校验
    for (i, msg) in msgs.iter().enumerate() {
        let msg_errors = validate_message(msg);
        for err in msg_errors {
            errors.push(format!("消息[{}]: {}", i, err));
        }
    }

    // 校验 system 消息位置
    for (i, msg) in msgs.iter().enumerate() {
        if let Some(role) = msg.get("role").and_then(|r| r.as_str()) {
            if role == "system" && i > 0 {
                // 检查前面是否都是 system 消息
                let prev_is_system = msgs[i - 1]
                    .get("role")
                    .and_then(|r| r.as_str())
                    .map(|r| r == "system")
                    .unwrap_or(false);
                if !prev_is_system {
                    errors.push(format!(
                        "消息[{}]: system 消息只能出现在对话开头",
                        i
                    ));
                }
            }
        }
    }

    // 校验 user/assistant 不能连续相同（system 之后的部分）
    let non_system: Vec<(usize, &str)> = msgs
        .iter()
        .enumerate()
        .filter_map(|(i, m)| {
            m.get("role")
                .and_then(|r| r.as_str())
                .filter(|r| *r != "system")
                .map(|r| (i, r))
        })
        .collect();

    for window in non_system.windows(2) {
        if window[0].1 == window[1].1 {
            errors.push(format!(
                "消息[{}] 和 消息[{}] 角色相同 ('{}'), 不允许连续相同角色",
                window[0].0, window[1].0, window[0].1
            ));
        }
    }

    errors
}

/// 规范化消息
///
/// 修正常见问题：
/// - 将纯字符串 content 包装为 content block 数组
/// - 移除多余的空白字符
pub fn normalize_message(msg: &mut Value) {
    if let Some(obj) = msg.as_object_mut() {
        // 将字符串 content 转换为数组形式
        if let Some(content) = obj.get("content").cloned() {
            if let Some(text) = content.as_str() {
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    obj.insert(
                        "content".to_string(),
                        serde_json::json!([{
                            "type": "text",
                            "text": trimmed
                        }]),
                    );
                }
            }
        }

        // 确保 role 是小写的
        if let Some(role) = obj.get("role").cloned() {
            if let Some(role_str) = role.as_str() {
                let lower = role_str.to_lowercase();
                if lower != role_str {
                    obj.insert("role".to_string(), Value::String(lower));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_content_type_roundtrip() {
        let types = vec![
            ContentType::Text,
            ContentType::Image,
            ContentType::ToolUse,
            ContentType::ToolResult,
            ContentType::SystemReminder,
        ];
        for ct in types {
            let s = ct.as_str();
            let parsed = ContentType::from_str(s).unwrap();
            assert_eq!(parsed, ct);
        }
    }

    #[test]
    fn test_validate_message_valid() {
        let msg = json!({"role": "user", "content": "hello"});
        assert!(validate_message(&msg).is_empty());
    }

    #[test]
    fn test_validate_message_missing_role() {
        let msg = json!({"content": "hello"});
        let errors = validate_message(&msg);
        assert!(!errors.is_empty());
    }

    #[test]
    fn test_validate_message_invalid_role() {
        let msg = json!({"role": "bot", "content": "hi"});
        let errors = validate_message(&msg);
        assert!(errors.iter().any(|e| e.contains("无效的消息角色")));
    }

    #[test]
    fn test_validate_conversation_valid() {
        let msgs = vec![
            json!({"role": "user", "content": "hello"}),
            json!({"role": "assistant", "content": "hi there"}),
        ];
        assert!(validate_conversation(&msgs).is_empty());
    }

    #[test]
    fn test_validate_conversation_consecutive_roles() {
        let msgs = vec![
            json!({"role": "user", "content": "hello"}),
            json!({"role": "user", "content": "are you there?"}),
        ];
        let errors = validate_conversation(&msgs);
        assert!(errors.iter().any(|e| e.contains("连续相同角色")));
    }

    #[test]
    fn test_normalize_message_string_to_array() {
        let mut msg = json!({"role": "user", "content": "  hello world  "});
        normalize_message(&mut msg);
        let content = msg["content"].as_array().unwrap();
        assert_eq!(content.len(), 1);
        assert_eq!(content[0]["type"], "text");
        assert_eq!(content[0]["text"], "hello world");
    }

    #[test]
    fn test_normalize_message_lowercase_role() {
        let mut msg = json!({"role": "User", "content": "hello"});
        normalize_message(&mut msg);
        assert_eq!(msg["role"], "user");
    }
}
