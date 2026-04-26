//! 输出格式定义
//!
//! 定义不同的输出样式及格式化接口。

/// 输出样式枚举
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputStyle {
    /// 纯文本输出
    Plain,
    /// Markdown 格式输出
    Markdown,
    /// JSON 格式输出
    Json,
    /// 流式输出（逐 token）
    Streaming,
    /// 自定义输出样式
    Custom(String),
}

impl OutputStyle {
    /// 从字符串解析输出样式
    pub fn from_str(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "plain" | "text" => OutputStyle::Plain,
            "markdown" | "md" => OutputStyle::Markdown,
            "json" => OutputStyle::Json,
            "streaming" | "stream" => OutputStyle::Streaming,
            other => OutputStyle::Custom(other.to_string()),
        }
    }

    /// 转换为字符串标识
    pub fn as_str(&self) -> &str {
        match self {
            OutputStyle::Plain => "plain",
            OutputStyle::Markdown => "markdown",
            OutputStyle::Json => "json",
            OutputStyle::Streaming => "streaming",
            OutputStyle::Custom(s) => s.as_str(),
        }
    }
}

/// 输出格式化器接口
pub trait OutputFormatter: Send + Sync {
    /// 格式化普通文本输出
    fn format_text(&self, text: &str) -> String;
    /// 格式化工具开始执行
    fn format_tool_start(&self, tool_name: &str, tool_id: &str) -> String;
    /// 格式化工具执行结果
    fn format_tool_result(&self, tool_id: &str, output: &str) -> String;
    /// 格式化错误信息
    fn format_error(&self, error: &str) -> String;
    /// 格式化费用信息
    fn format_cost(&self, cost_usd: f64) -> String;
}

/// 纯文本格式化器
pub struct PlainFormatter;

impl OutputFormatter for PlainFormatter {
    fn format_text(&self, text: &str) -> String {
        text.to_string()
    }

    fn format_tool_start(&self, tool_name: &str, tool_id: &str) -> String {
        format!("[{tool_name}] ({tool_id}) ...")
    }

    fn format_tool_result(&self, tool_id: &str, output: &str) -> String {
        format!("[result:{tool_id}] {output}")
    }

    fn format_error(&self, error: &str) -> String {
        format!("ERROR: {error}")
    }

    fn format_cost(&self, cost_usd: f64) -> String {
        format!("Cost: ${cost_usd:.4}")
    }
}

/// JSON 格式化器
pub struct JsonFormatter;

impl OutputFormatter for JsonFormatter {
    fn format_text(&self, text: &str) -> String {
        serde_json::json!({
            "type": "text",
            "content": text,
        })
        .to_string()
    }

    fn format_tool_start(&self, tool_name: &str, tool_id: &str) -> String {
        serde_json::json!({
            "type": "tool_start",
            "tool_name": tool_name,
            "tool_id": tool_id,
        })
        .to_string()
    }

    fn format_tool_result(&self, tool_id: &str, output: &str) -> String {
        serde_json::json!({
            "type": "tool_result",
            "tool_id": tool_id,
            "output": output,
        })
        .to_string()
    }

    fn format_error(&self, error: &str) -> String {
        serde_json::json!({
            "type": "error",
            "message": error,
        })
        .to_string()
    }

    fn format_cost(&self, cost_usd: f64) -> String {
        serde_json::json!({
            "type": "cost",
            "cost_usd": cost_usd,
        })
        .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_output_style_from_str_roundtrip() {
        let cases = vec!["plain", "markdown", "json", "streaming"];
        for s in cases {
            let style = OutputStyle::from_str(s);
            assert_eq!(style.as_str(), s);
        }
    }

    #[test]
    fn test_output_style_aliases() {
        assert_eq!(OutputStyle::from_str("text"), OutputStyle::Plain);
        assert_eq!(OutputStyle::from_str("md"), OutputStyle::Markdown);
        assert_eq!(OutputStyle::from_str("stream"), OutputStyle::Streaming);
    }

    #[test]
    fn test_output_style_custom() {
        let style = OutputStyle::from_str("my-custom-style");
        assert_eq!(style, OutputStyle::Custom("my-custom-style".to_string()));
        assert_eq!(style.as_str(), "my-custom-style");
    }

    #[test]
    fn test_plain_formatter_text() {
        let f = PlainFormatter;
        assert_eq!(f.format_text("hello"), "hello");
    }

    #[test]
    fn test_plain_formatter_error() {
        let f = PlainFormatter;
        assert_eq!(f.format_error("fail"), "ERROR: fail");
    }

    #[test]
    fn test_json_formatter_text() {
        let f = JsonFormatter;
        let result = f.format_text("hello");
        let parsed: serde_json::Value = serde_json::from_str(&result).unwrap();
        assert_eq!(parsed["type"], "text");
        assert_eq!(parsed["content"], "hello");
    }

    #[test]
    fn test_json_formatter_tool_result() {
        let f = JsonFormatter;
        let result = f.format_tool_result("t1", "output data");
        let parsed: serde_json::Value = serde_json::from_str(&result).unwrap();
        assert_eq!(parsed["tool_id"], "t1");
        assert_eq!(parsed["output"], "output data");
    }

    #[test]
    fn test_plain_formatter_cost() {
        let f = PlainFormatter;
        let result = f.format_cost(0.0123);
        assert!(result.contains("$0.0123"));
    }
}
