//! 无头模式入口
//!
//! 在非交互式环境中执行 SmartCode 查询，
//! 返回结构化的结果。适用于 CI/CD、脚本调用等场景。

use serde::{Deserialize, Serialize};

/// 无头模式入口
pub struct HeadlessEntrypoint;

/// 无头模式配置
#[derive(Debug, Clone)]
pub struct HeadlessConfig {
    /// 用户提示（prompt）
    pub prompt: String,
    /// 模型名称
    pub model: Option<String>,
    /// 提供商
    pub provider: Option<String>,
    /// 输出格式（text / json / markdown）
    pub output_format: String,
    /// 最大 token 数
    pub max_tokens: Option<u32>,
    /// API 基础 URL
    pub base_url: Option<String>,
    /// API 密钥
    pub api_key: Option<String>,
    /// 工作目录
    pub cwd: String,
}

impl HeadlessConfig {
    /// 创建最简配置
    pub fn new(prompt: impl Into<String>) -> Self {
        Self {
            prompt: prompt.into(),
            model: None,
            provider: None,
            output_format: "text".to_string(),
            max_tokens: None,
            base_url: None,
            api_key: None,
            cwd: std::env::current_dir()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string(),
        }
    }

    /// 设置模型
    pub fn with_model(mut self, model: impl Into<String>) -> Self {
        self.model = Some(model.into());
        self
    }

    /// 设置输出格式
    pub fn with_output_format(mut self, format: impl Into<String>) -> Self {
        self.output_format = format.into();
        self
    }

    /// 设置最大 token 数
    pub fn with_max_tokens(mut self, max_tokens: u32) -> Self {
        self.max_tokens = Some(max_tokens);
        self
    }
}

/// 无头模式结果
#[derive(Debug)]
pub struct HeadlessResult {
    /// LLM 输出文本
    pub output: String,
    /// 退出码
    pub exit_code: i32,
    /// 总费用（USD）
    pub cost_usd: f64,
    /// 输入 token 数
    pub input_tokens: u64,
    /// 输出 token 数
    pub output_tokens: u64,
}

impl HeadlessResult {
    /// 是否执行成功
    pub fn is_success(&self) -> bool {
        self.exit_code == 0
    }

    /// 总 token 用量
    pub fn total_tokens(&self) -> u64 {
        self.input_tokens + self.output_tokens
    }
}

impl HeadlessEntrypoint {
    /// 执行无头模式查询
    ///
    /// 接收配置，执行 LLM 查询并返回结果。
    /// 当前为桩实现，实际的 Agent 调用在集成时接入。
    pub async fn run(config: HeadlessConfig) -> anyhow::Result<HeadlessResult> {
        tracing::info!("SmartCode 无头模式启动");
        tracing::debug!("Prompt: {}", config.prompt);
        tracing::debug!("输出格式: {}", config.output_format);

        if let Some(ref model) = config.model {
            tracing::info!("使用模型: {}", model);
        }

        // 桩实现：实际的 Agent 调用在集成时接入
        Ok(HeadlessResult {
            output: String::new(),
            exit_code: 0,
            cost_usd: 0.0,
            input_tokens: 0,
            output_tokens: 0,
        })
    }
}

// ── JSON-lines protocol types ──

/// JSON-lines 查询请求（从 stdin 读取）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonLineQuery {
    /// 唯一请求 ID
    pub id: String,
    /// 查询内容
    pub query: String,
    /// 可选模型覆盖
    #[serde(default)]
    pub model: Option<String>,
    /// 可选最大 token 数
    #[serde(default)]
    pub max_tokens: Option<u32>,
    /// 可选系统提示
    #[serde(default)]
    pub system_prompt: Option<String>,
}

/// JSON-lines 响应（写入 stdout）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonLineResponse {
    /// 对应的请求 ID
    pub id: String,
    /// 响应状态: "ok" 或 "error"
    pub status: String,
    /// 响应文本（成功时）
    #[serde(default)]
    pub text: Option<String>,
    /// 错误信息（失败时）
    #[serde(default)]
    pub error: Option<String>,
    /// 费用信息
    #[serde(default)]
    pub cost_usd: f64,
    /// Token 用量
    #[serde(default)]
    pub input_tokens: u64,
    /// Token 用量
    #[serde(default)]
    pub output_tokens: u64,
}

impl JsonLineResponse {
    /// 创建成功响应
    pub fn ok(id: &str, text: String) -> Self {
        Self {
            id: id.to_string(),
            status: "ok".to_string(),
            text: Some(text),
            error: None,
            cost_usd: 0.0,
            input_tokens: 0,
            output_tokens: 0,
        }
    }

    /// 创建错误响应
    pub fn err(id: &str, error: String) -> Self {
        Self {
            id: id.to_string(),
            status: "error".to_string(),
            text: None,
            error: Some(error),
            cost_usd: 0.0,
            input_tokens: 0,
            output_tokens: 0,
        }
    }

    /// 设置 token 用量
    pub fn with_usage(mut self, input: u64, output: u64, cost: f64) -> Self {
        self.input_tokens = input;
        self.output_tokens = output;
        self.cost_usd = cost;
        self
    }

    /// 是否成功
    pub fn is_ok(&self) -> bool {
        self.status == "ok"
    }
}

/// 流式事件（用于流式输出协议）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum StreamOutputEvent {
    /// 文本增量
    #[serde(rename = "text_delta")]
    TextDelta {
        /// 请求 ID
        id: String,
        /// 增量文本
        delta: String,
    },
    /// 工具调用开始
    #[serde(rename = "tool_start")]
    ToolStart {
        /// 请求 ID
        id: String,
        /// 工具名称
        tool_name: String,
    },
    /// 工具调用结束
    #[serde(rename = "tool_end")]
    ToolEnd {
        /// 请求 ID
        id: String,
        /// 工具名称
        tool_name: String,
        /// 是否出错
        is_error: bool,
    },
    /// 查询完成
    #[serde(rename = "done")]
    Done {
        /// 请求 ID
        id: String,
        /// 最终费用
        cost_usd: f64,
        /// 输入 token 数
        input_tokens: u64,
        /// 输出 token 数
        output_tokens: u64,
    },
    /// 错误
    #[serde(rename = "error")]
    Error {
        /// 请求 ID
        id: String,
        /// 错误信息
        message: String,
    },
}

/// 无头模式运行器
///
/// 处理 stdin JSON-lines 查询并输出结果到 stdout。
pub struct HeadlessRunner {
    /// 配置的模型
    model: Option<String>,
    /// 配置的提供商
    provider: Option<String>,
    /// 工作目录
    #[allow(dead_code)]
    cwd: String,
}

impl HeadlessRunner {
    /// 创建新的运行器
    pub fn new(cwd: impl Into<String>) -> Self {
        Self {
            model: None,
            provider: None,
            cwd: cwd.into(),
        }
    }

    /// 设置模型
    pub fn with_model(mut self, model: impl Into<String>) -> Self {
        self.model = Some(model.into());
        self
    }

    /// 设置提供商
    pub fn with_provider(mut self, provider: impl Into<String>) -> Self {
        self.provider = Some(provider.into());
        self
    }

    /// 处理单个查询
    ///
    /// 解析 JSON 查询，执行 LLM 调用，返回 JSON 响应。
    pub async fn run_query(&self, query: &JsonLineQuery) -> JsonLineResponse {
        tracing::debug!("Processing query id={}, query={}", query.id, query.query);

        // 选择模型：查询级别覆盖 > runner 级别
        let _model = query
            .model
            .as_ref()
            .or(self.model.as_ref())
            .cloned()
            .unwrap_or_else(|| "smartcode-sonnet-4-20250514".to_string());

        // 桩实现：返回占位响应
        JsonLineResponse::ok(&query.id, format!("Response to: {}", query.query))
    }

    /// 批量处理查询
    ///
    /// 按顺序处理一组查询，返回所有响应。
    pub async fn run_batch(&self, queries: &[JsonLineQuery]) -> Vec<JsonLineResponse> {
        let mut responses = Vec::with_capacity(queries.len());
        for query in queries {
            let resp = self.run_query(query).await;
            responses.push(resp);
        }
        responses
    }

    /// 处理单行 JSON 输入
    ///
    /// 解析 JSON 字符串为查询，执行后返回序列化的响应行。
    pub async fn process_line(&self, line: &str) -> String {
        let line = line.trim();
        if line.is_empty() {
            return String::new();
        }

        let response = match serde_json::from_str::<JsonLineQuery>(line) {
            Ok(query) => self.run_query(&query).await,
            Err(e) => JsonLineResponse::err(
                "unknown",
                format!("Failed to parse query: {}", e),
            ),
        };

        serde_json::to_string(&response).unwrap_or_else(|e| {
            format!(
                r#"{{"id":"unknown","status":"error","error":"Serialization failed: {}"}}"#,
                e
            )
        })
    }
}

/// 错误报告格式化
///
/// 将错误格式化为适合无头模式的 JSON 输出。
pub fn format_error_json(id: &str, error: &dyn std::fmt::Display) -> String {
    let resp = JsonLineResponse::err(id, error.to_string());
    serde_json::to_string(&resp).unwrap_or_else(|_| {
        format!(
            r#"{{"id":"{}","status":"error","error":"Internal serialization error"}}"#,
            id
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试无头模式配置创建
    #[test]
    fn test_headless_config_new() {
        let config = HeadlessConfig::new("explain this code");
        assert_eq!(config.prompt, "explain this code");
        assert_eq!(config.output_format, "text");
        assert!(config.model.is_none());
    }

    /// 测试配置 builder
    #[test]
    fn test_headless_config_builder() {
        let config = HeadlessConfig::new("test prompt")
            .with_model("smartcode-3")
            .with_output_format("json")
            .with_max_tokens(4096);

        assert_eq!(config.model.as_deref(), Some("smartcode-3"));
        assert_eq!(config.output_format, "json");
        assert_eq!(config.max_tokens, Some(4096));
    }

    /// 测试结果判断
    #[test]
    fn test_headless_result_success() {
        let result = HeadlessResult {
            output: "hello".to_string(),
            exit_code: 0,
            cost_usd: 0.01,
            input_tokens: 100,
            output_tokens: 50,
        };
        assert!(result.is_success());
        assert_eq!(result.total_tokens(), 150);
    }

    /// 测试失败结果
    #[test]
    fn test_headless_result_failure() {
        let result = HeadlessResult {
            output: String::new(),
            exit_code: 1,
            cost_usd: 0.0,
            input_tokens: 0,
            output_tokens: 0,
        };
        assert!(!result.is_success());
    }

    /// 测试 run 异步执行
    #[tokio::test]
    async fn test_headless_run() {
        let config = HeadlessConfig::new("test");
        let result = HeadlessEntrypoint::run(config).await.unwrap();
        assert!(result.is_success());
        assert_eq!(result.cost_usd, 0.0);
    }

    /// 测试 JsonLineQuery 序列化/反序列化
    #[test]
    fn test_json_line_query_serde() {
        let query = JsonLineQuery {
            id: "req-1".to_string(),
            query: "what is Rust?".to_string(),
            model: Some("smartcode-3".to_string()),
            max_tokens: Some(1024),
            system_prompt: None,
        };
        let json = serde_json::to_string(&query).unwrap();
        assert!(json.contains("req-1"));
        assert!(json.contains("what is Rust?"));

        let parsed: JsonLineQuery = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.id, "req-1");
        assert_eq!(parsed.query, "what is Rust?");
        assert_eq!(parsed.model.as_deref(), Some("smartcode-3"));
    }

    /// 测试 JsonLineResponse 成功
    #[test]
    fn test_json_line_response_ok() {
        let resp = JsonLineResponse::ok("r1", "hello world".to_string());
        assert!(resp.is_ok());
        assert_eq!(resp.id, "r1");
        assert_eq!(resp.text.as_deref(), Some("hello world"));
        assert!(resp.error.is_none());
    }

    /// 测试 JsonLineResponse 错误
    #[test]
    fn test_json_line_response_err() {
        let resp = JsonLineResponse::err("r2", "timeout".to_string());
        assert!(!resp.is_ok());
        assert_eq!(resp.error.as_deref(), Some("timeout"));
        assert!(resp.text.is_none());
    }

    /// 测试 JsonLineResponse with_usage
    #[test]
    fn test_json_line_response_usage() {
        let resp = JsonLineResponse::ok("r3", "text".to_string())
            .with_usage(100, 50, 0.02);
        assert_eq!(resp.input_tokens, 100);
        assert_eq!(resp.output_tokens, 50);
        assert_eq!(resp.cost_usd, 0.02);
    }

    /// 测试流式事件序列化
    #[test]
    fn test_stream_output_event_text_delta() {
        let event = StreamOutputEvent::TextDelta {
            id: "s1".to_string(),
            delta: "hello ".to_string(),
        };
        let json = serde_json::to_string(&event).unwrap();
        assert!(json.contains("text_delta"));
        assert!(json.contains("hello "));
    }

    /// 测试流式事件 Done
    #[test]
    fn test_stream_output_event_done() {
        let event = StreamOutputEvent::Done {
            id: "s1".to_string(),
            cost_usd: 0.05,
            input_tokens: 200,
            output_tokens: 100,
        };
        let json = serde_json::to_string(&event).unwrap();
        assert!(json.contains("done"));
        assert!(json.contains("0.05"));
    }

    /// 测试流式事件 Error
    #[test]
    fn test_stream_output_event_error() {
        let event = StreamOutputEvent::Error {
            id: "s1".to_string(),
            message: "rate limit exceeded".to_string(),
        };
        let json = serde_json::to_string(&event).unwrap();
        assert!(json.contains("error"));
        assert!(json.contains("rate limit"));
    }

    /// 测试 HeadlessRunner 单次查询
    #[tokio::test]
    async fn test_runner_run_query() {
        let runner = HeadlessRunner::new("/tmp")
            .with_model("smartcode-3");
        let query = JsonLineQuery {
            id: "q1".to_string(),
            query: "hello".to_string(),
            model: None,
            max_tokens: None,
            system_prompt: None,
        };
        let resp = runner.run_query(&query).await;
        assert!(resp.is_ok());
        assert_eq!(resp.id, "q1");
    }

    /// 测试 HeadlessRunner 批量查询
    #[tokio::test]
    async fn test_runner_run_batch() {
        let runner = HeadlessRunner::new("/tmp");
        let queries = vec![
            JsonLineQuery {
                id: "b1".to_string(),
                query: "first".to_string(),
                model: None,
                max_tokens: None,
                system_prompt: None,
            },
            JsonLineQuery {
                id: "b2".to_string(),
                query: "second".to_string(),
                model: None,
                max_tokens: None,
                system_prompt: None,
            },
        ];
        let responses = runner.run_batch(&queries).await;
        assert_eq!(responses.len(), 2);
        assert_eq!(responses[0].id, "b1");
        assert_eq!(responses[1].id, "b2");
    }

    /// 测试 process_line 成功
    #[tokio::test]
    async fn test_runner_process_line_ok() {
        let runner = HeadlessRunner::new("/tmp");
        let line = r#"{"id":"p1","query":"test"}"#;
        let output = runner.process_line(line).await;
        assert!(output.contains("p1"));
        assert!(output.contains("ok"));
    }

    /// 测试 process_line 无效 JSON
    #[tokio::test]
    async fn test_runner_process_line_invalid_json() {
        let runner = HeadlessRunner::new("/tmp");
        let output = runner.process_line("not valid json").await;
        assert!(output.contains("error"));
        assert!(output.contains("Failed to parse"));
    }

    /// 测试 process_line 空行
    #[tokio::test]
    async fn test_runner_process_line_empty() {
        let runner = HeadlessRunner::new("/tmp");
        let output = runner.process_line("").await;
        assert!(output.is_empty());
    }

    /// 测试 format_error_json
    #[test]
    fn test_format_error_json() {
        let output = format_error_json("e1", &"something broke");
        assert!(output.contains("e1"));
        assert!(output.contains("error"));
        assert!(output.contains("something broke"));
    }
}
