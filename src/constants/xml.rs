//! XML 标签常量
//!
//! 提示词组装中使用的 XML 标签名称及辅助函数。

/// 系统提醒标签
pub const TAG_SYSTEM_REMINDER: &str = "system-reminder";
/// 上下文标签
pub const TAG_CONTEXT: &str = "context";
/// 工具结果标签
pub const TAG_TOOL_RESULT: &str = "tool-result";
/// 用户提交钩子标签
pub const TAG_USER_PROMPT_SUBMIT_HOOK: &str = "user-prompt-submit-hook";
/// 任务通知标签
pub const TAG_TASK_NOTIFICATION: &str = "task-notification";
/// 命令名称标签
pub const TAG_COMMAND_NAME: &str = "command-name";
/// 计划文件标签
pub const TAG_PLAN_FILE: &str = "plan-file";
/// 记忆文件标签
pub const TAG_MEMORY_FILE: &str = "memory-file";

/// 用 XML 标签包裹内容
pub fn wrap_tag(tag: &str, content: &str) -> String {
    format!("<{tag}>\n{content}\n</{tag}>")
}

/// 用带属性的 XML 标签包裹内容
pub fn wrap_tag_with_attrs(tag: &str, attrs: &[(&str, &str)], content: &str) -> String {
    if attrs.is_empty() {
        return wrap_tag(tag, content);
    }
    let attr_str: String = attrs
        .iter()
        .map(|(k, v)| format!(" {k}=\"{v}\""))
        .collect();
    format!("<{tag}{attr_str}>\n{content}\n</{tag}>")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_wrap_tag_simple() {
        let result = wrap_tag("context", "hello world");
        assert_eq!(result, "<context>\nhello world\n</context>");
    }

    #[test]
    fn test_wrap_tag_with_attrs_empty() {
        let result = wrap_tag_with_attrs("context", &[], "body");
        assert_eq!(result, "<context>\nbody\n</context>");
    }

    #[test]
    fn test_wrap_tag_with_attrs_single() {
        let result = wrap_tag_with_attrs("tool-result", &[("id", "abc123")], "output");
        assert_eq!(
            result,
            "<tool-result id=\"abc123\">\noutput\n</tool-result>"
        );
    }

    #[test]
    fn test_wrap_tag_with_attrs_multiple() {
        let result = wrap_tag_with_attrs(
            "context",
            &[("type", "file"), ("path", "/tmp/test.rs")],
            "content",
        );
        assert!(result.starts_with("<context type=\"file\" path=\"/tmp/test.rs\">"));
        assert!(result.ends_with("</context>"));
        assert!(result.contains("content"));
    }

    #[test]
    fn test_tag_constants_not_empty() {
        assert!(!TAG_SYSTEM_REMINDER.is_empty());
        assert!(!TAG_CONTEXT.is_empty());
        assert!(!TAG_TOOL_RESULT.is_empty());
        assert!(!TAG_MEMORY_FILE.is_empty());
    }
}
