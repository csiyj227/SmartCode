//! 消息分组
//!
//! 将连续消息按工具调用边界分组，便于压缩时保持工具调用的完整性。

/// 消息分组
#[derive(Debug)]
pub struct MessageGroup {
    /// 组内起始消息索引
    pub start_index: usize,
    /// 组内结束消息索引（包含）
    pub end_index: usize,
    /// 是否包含工具调用
    pub has_tool_use: bool,
    /// 预估 token 数
    pub estimated_tokens: usize,
}

impl MessageGroup {
    /// 组内消息数量
    pub fn message_count(&self) -> usize {
        self.end_index - self.start_index + 1
    }
}

/// 检查消息是否包含工具调用
fn message_has_tool_use(message: &serde_json::Value) -> bool {
    // Anthropic 格式: content 数组中有 type=tool_use 的块
    if let Some(content) = message.get("content").and_then(|c| c.as_array()) {
        for block in content {
            if block.get("type").and_then(|t| t.as_str()) == Some("tool_use") {
                return true;
            }
        }
    }
    // 检查 role 是否为 tool
    if message.get("role").and_then(|r| r.as_str()) == Some("tool") {
        return true;
    }
    false
}

/// 估算消息的文本长度（用于 token 估算）
fn estimate_message_text_len(message: &serde_json::Value) -> usize {
    match message.get("content") {
        Some(serde_json::Value::String(s)) => s.len(),
        Some(serde_json::Value::Array(arr)) => {
            let mut total = 0;
            for block in arr {
                if let Some(text) = block.get("text").and_then(|t| t.as_str()) {
                    total += text.len();
                }
                if let Some(input) = block.get("input") {
                    total += input.to_string().len();
                }
            }
            total
        }
        _ => 0,
    }
}

/// 将消息分组
///
/// 按工具调用边界将消息分组。包含工具调用和其结果的连续消息会被分到同一组。
///
/// # 参数
/// - `messages`: 消息列表
/// - `estimate_fn`: 文本到 token 数的估算函数
pub fn group_messages(
    messages: &[serde_json::Value],
    estimate_fn: fn(&str) -> usize,
) -> Vec<MessageGroup> {
    if messages.is_empty() {
        return Vec::new();
    }

    let mut groups = Vec::new();
    let mut current_start = 0;
    let mut current_has_tool = false;
    let mut current_tokens = 0;
    let mut in_tool_sequence = false;

    for (i, msg) in messages.iter().enumerate() {
        let is_tool_msg = message_has_tool_use(msg);
        let is_tool_result = msg.get("role").and_then(|r| r.as_str()) == Some("tool");
        let text_len = estimate_message_text_len(msg);
        let text = msg
            .get("content")
            .and_then(|c| c.as_str())
            .unwrap_or("");
        let tokens = if text.is_empty() {
            // 粗略估算：4 字符约 1 token
            text_len / 4 + 1
        } else {
            estimate_fn(text)
        };

        if is_tool_msg || is_tool_result {
            // 在工具序列中，继续累加
            in_tool_sequence = true;
            current_has_tool = true;
            current_tokens += tokens;
        } else if in_tool_sequence {
            // 工具序列结束，关闭当前组
            groups.push(MessageGroup {
                start_index: current_start,
                end_index: i - 1,
                has_tool_use: current_has_tool,
                estimated_tokens: current_tokens,
            });
            current_start = i;
            current_has_tool = false;
            current_tokens = tokens;
            in_tool_sequence = false;
        } else {
            // 普通消息
            if i > current_start {
                // 如果前一个也是普通消息，各自成组
                groups.push(MessageGroup {
                    start_index: current_start,
                    end_index: i - 1,
                    has_tool_use: current_has_tool,
                    estimated_tokens: current_tokens,
                });
                current_start = i;
                current_has_tool = false;
                current_tokens = tokens;
            } else {
                current_tokens += tokens;
            }
        }
    }

    // 最后一组
    groups.push(MessageGroup {
        start_index: current_start,
        end_index: messages.len() - 1,
        has_tool_use: current_has_tool,
        estimated_tokens: current_tokens,
    });

    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn simple_estimate(s: &str) -> usize {
        s.len() / 4 + 1
    }

    #[test]
    fn test_empty_messages() {
        let groups = group_messages(&[], simple_estimate);
        assert!(groups.is_empty());
    }

    #[test]
    fn test_single_user_message() {
        let messages = vec![json!({"role": "user", "content": "Hello"})];
        let groups = group_messages(&messages, simple_estimate);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].start_index, 0);
        assert_eq!(groups[0].end_index, 0);
        assert!(!groups[0].has_tool_use);
    }

    #[test]
    fn test_tool_use_grouping() {
        let messages = vec![
            json!({"role": "user", "content": "Do something"}),
            json!({"role": "assistant", "content": [{"type": "tool_use", "id": "1", "name": "bash", "input": {}}]}),
            json!({"role": "tool", "content": "result", "tool_use_id": "1"}),
            json!({"role": "assistant", "content": "Done!"}),
        ];
        let groups = group_messages(&messages, simple_estimate);
        // 应有分组包含工具调用
        let tool_groups: Vec<_> = groups.iter().filter(|g| g.has_tool_use).collect();
        assert!(!tool_groups.is_empty());
    }

    #[test]
    fn test_message_group_count() {
        let group = MessageGroup {
            start_index: 2,
            end_index: 5,
            has_tool_use: true,
            estimated_tokens: 100,
        };
        assert_eq!(group.message_count(), 4);
    }

    #[test]
    fn test_message_has_tool_use_detection() {
        let tool_msg =
            json!({"role": "assistant", "content": [{"type": "tool_use", "id": "1", "name": "test", "input": {}}]});
        assert!(message_has_tool_use(&tool_msg));

        let normal_msg = json!({"role": "user", "content": "hello"});
        assert!(!message_has_tool_use(&normal_msg));

        let tool_result = json!({"role": "tool", "content": "output"});
        assert!(message_has_tool_use(&tool_result));
    }
}
