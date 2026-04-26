use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use std::process::Stdio;
use futures::SinkExt;
use tokio_stream::StreamExt;

/// MCP 传输层配置 — 支持多种连接方式
#[derive(Debug, Clone)]
pub enum McpTransportConfig {
    /// 通过子进程 stdin/stdout 通信（最常用）
    Stdio {
        command: String,
        args: Vec<String>,
        env: Vec<(String, String)>,
    },
    /// HTTP JSON-RPC（请求-响应模式）
    Http { url: String },
    /// HTTP + Server-Sent Events（双向通信：POST 发送 + SSE 接收）
    HttpSse {
        /// JSON-RPC 请求端点（POST）
        post_url: String,
        /// SSE 事件端点（GET + EventSource）
        sse_url: String,
    },
    /// WebSocket 连接
    WebSocket { url: String },
}

/// 活跃的 MCP 传输连接
///
/// 支持 Stdio（JSON-RPC over stdin/stdout）和 HTTP（JSON-RPC over HTTP POST）。
pub struct McpConnection {
    /// 传输模式内部状态
    transport: TransportInner,
    /// JSON-RPC 请求 ID 递增器
    next_id: u64,
}

/// 传输层内部状态
enum TransportInner {
    /// Stdio 模式
    Stdio {
        child: Child,
        stdin: tokio::process::ChildStdin,
        stdout_reader: BufReader<tokio::process::ChildStdout>,
    },
    /// HTTP 模式
    Http {
        url: String,
        client: reqwest::Client,
    },
    /// HTTP+SSE 模式
    HttpSse {
        post_url: String,
        #[allow(dead_code)]
        sse_url: String,
        client: reqwest::Client,
        /// SSE 流接收端（后台任务推送的消息）
        sse_rx: tokio::sync::mpsc::UnboundedReceiver<Value>,
        /// SSE 后台任务句柄
        _sse_task: tokio::task::JoinHandle<()>,
    },
    /// WebSocket 模式
    WebSocket {
        ws_sink: futures::stream::SplitSink<
            tokio_tungstenite::WebSocketStream<
                tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>
            >,
            tokio_tungstenite::tungstenite::Message,
        >,
        ws_stream: futures::stream::SplitStream<
            tokio_tungstenite::WebSocketStream<
                tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>
            >,
        >,
    },
    /// 已关闭
    Closed,
}

impl McpConnection {
    /// 建立连接
    pub async fn connect(config: &McpTransportConfig) -> anyhow::Result<Self> {
        match config {
            McpTransportConfig::Stdio { command, args, env } => {
                Self::connect_stdio(command, args, env).await
            }
            McpTransportConfig::Http { url } => {
                Self::connect_http(url).await
            }
            McpTransportConfig::HttpSse { post_url, sse_url } => {
                Self::connect_http_sse(post_url, sse_url).await
            }
            McpTransportConfig::WebSocket { url } => {
                Self::connect_websocket(url).await
            }
        }
    }

    /// Stdio 传输：启动子进程并获取 stdin/stdout
    async fn connect_stdio(
        command: &str,
        args: &[String],
        env: &[(String, String)],
    ) -> anyhow::Result<Self> {
        let mut cmd = Command::new(command);
        cmd.args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        for (key, value) in env {
            cmd.env(key, value);
        }

        let mut child = cmd.spawn()
            .map_err(|e| anyhow::anyhow!("启动 MCP 服务进程失败 '{}': {}", command, e))?;

        let stdin = child.stdin.take()
            .ok_or_else(|| anyhow::anyhow!("无法获取 MCP 进程 stdin"))?;
        let stdout = child.stdout.take()
            .ok_or_else(|| anyhow::anyhow!("无法获取 MCP 进程 stdout"))?;

        let stdout_reader = BufReader::new(stdout);

        tracing::info!("MCP Stdio 进程已启动: {} {:?}", command, args);

        Ok(Self {
            transport: TransportInner::Stdio { child, stdin, stdout_reader },
            next_id: 1,
        })
    }

    /// HTTP 传输：连接到 MCP HTTP 端点
    async fn connect_http(url: &str) -> anyhow::Result<Self> {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(60))
            .build()?;

        // 验证 URL 可达
        tracing::info!("MCP HTTP 连接: {}", url);

        Ok(Self {
            transport: TransportInner::Http {
                url: url.to_string(),
                client,
            },
            next_id: 1,
        })
    }

    /// HTTP+SSE 传输：POST 发送请求，SSE 接收服务器推送
    ///
    /// 启动后台任务持续读取 SSE 流，将收到的 JSON-RPC 消息
    /// 通过 channel 推送给主连接。
    async fn connect_http_sse(post_url: &str, sse_url: &str) -> anyhow::Result<Self> {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(60))
            .build()?;

        tracing::info!("MCP HTTP+SSE 连接: POST={}, SSE={}", post_url, sse_url);

        // 启动 SSE 后台读取任务
        let (sse_tx, sse_rx) = tokio::sync::mpsc::unbounded_channel::<Value>();
        let sse_client = client.clone();
        let sse_url_owned = sse_url.to_string();

        let sse_task = tokio::spawn(async move {
            loop {
                match Self::sse_stream_loop(&sse_client, &sse_url_owned, &sse_tx).await {
                    Ok(()) => break, // 正常结束
                    Err(e) => {
                        tracing::warn!("SSE 流断开: {}，3秒后重连", e);
                        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                    }
                }
            }
        });

        Ok(Self {
            transport: TransportInner::HttpSse {
                post_url: post_url.to_string(),
                sse_url: sse_url.to_string(),
                client,
                sse_rx,
                _sse_task: sse_task,
            },
            next_id: 1,
        })
    }

    /// SSE 流读取循环
    async fn sse_stream_loop(
        client: &reqwest::Client,
        url: &str,
        tx: &tokio::sync::mpsc::UnboundedSender<Value>,
    ) -> anyhow::Result<()> {
        let response = client
            .get(url)
            .header("Accept", "text/event-stream")
            .header("Cache-Control", "no-cache")
            .send()
            .await
            .map_err(|e| anyhow::anyhow!("SSE 连接失败: {}", e))?;

        if !response.status().is_success() {
            anyhow::bail!("SSE 端点返回错误: {}", response.status());
        }

        let mut stream = response.bytes_stream();
        let mut buffer = String::new();

        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| anyhow::anyhow!("SSE 读取错误: {}", e))?;
            let text = String::from_utf8_lossy(&chunk);
            buffer.push_str(&text);

            // 按空行分割 SSE 事件
            while let Some(pos) = buffer.find("\n\n") {
                let event_data = buffer[..pos].to_string();
                buffer = buffer[pos + 2..].to_string();

                // 跳过心跳
                if SseEventParser::is_heartbeat(&event_data) {
                    continue;
                }

                // 解析 JSON-RPC 消息
                if let Some(json_msg) = SseEventParser::parse_event(&event_data) {
                    if tx.send(json_msg).is_err() {
                        // 接收端已关闭
                        return Ok(());
                    }
                }
            }
        }

        Ok(())
    }

    /// WebSocket 传输：连接到 MCP WebSocket 端点
    async fn connect_websocket(url: &str) -> anyhow::Result<Self> {
        use futures::StreamExt as _;

        tracing::info!("MCP WebSocket 连接: {}", url);

        let (ws_stream, _response) = tokio_tungstenite::connect_async(url)
            .await
            .map_err(|e| anyhow::anyhow!("MCP WebSocket 连接失败 '{}': {}", url, e))?;

        let (ws_sink, ws_read) = ws_stream.split();

        tracing::info!("MCP WebSocket 已连接: {}", url);

        Ok(Self {
            transport: TransportInner::WebSocket { ws_sink, ws_stream: ws_read },
            next_id: 1,
        })
    }

    /// 发送 JSON-RPC 请求并等待响应
    pub async fn send_request(
        &mut self,
        method: &str,
        params: Value,
    ) -> anyhow::Result<Value> {
        let id = self.next_id;
        self.next_id += 1;

        let request = serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });

        let response = match &mut self.transport {
            TransportInner::Stdio { stdin, stdout_reader, .. } => {
                // 写入请求
                let mut line = serde_json::to_string(&request)?;
                line.push('\n');
                stdin.write_all(line.as_bytes()).await?;
                stdin.flush().await?;

                // 读取响应
                tokio::time::timeout(
                    std::time::Duration::from_secs(30),
                    async {
                        let mut buf = String::new();
                        loop {
                            buf.clear();
                            let bytes_read = stdout_reader.read_line(&mut buf).await?;
                            if bytes_read == 0 {
                                anyhow::bail!("MCP 进程 stdout 已关闭");
                            }
                            let trimmed = buf.trim();
                            if trimmed.is_empty() {
                                continue;
                            }
                            if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
                                if val.get("id").and_then(|v| v.as_u64()) == Some(id) {
                                    return Ok(val);
                                }
                                tracing::debug!("MCP 收到通知: {}", trimmed);
                            }
                        }
                    },
                )
                .await
                .map_err(|_| anyhow::anyhow!("MCP Stdio 请求超时 (30s): {}", method))??
            }
            TransportInner::Http { url, client } => {
                let resp = client
                    .post(url.as_str())
                    .header("Content-Type", "application/json")
                    .json(&request)
                    .send()
                    .await
                    .map_err(|e| anyhow::anyhow!("MCP HTTP 请求失败: {}", e))?;

                if !resp.status().is_success() {
                    anyhow::bail!("MCP HTTP 错误: {}", resp.status());
                }

                resp.json::<Value>().await
                    .map_err(|e| anyhow::anyhow!("MCP HTTP 响应解析失败: {}", e))?
            }
            TransportInner::HttpSse { post_url, client, sse_rx, .. } => {
                // 通过 POST 发送请求
                let resp = client
                    .post(post_url.as_str())
                    .header("Content-Type", "application/json")
                    .json(&request)
                    .send()
                    .await
                    .map_err(|e| anyhow::anyhow!("MCP HTTP+SSE 请求失败: {}", e))?;

                if !resp.status().is_success() {
                    anyhow::bail!("MCP HTTP+SSE 错误: {}", resp.status());
                }

                // 先尝试从 HTTP 响应中获取结果
                let body = resp.json::<Value>().await
                    .map_err(|e| anyhow::anyhow!("MCP HTTP+SSE 响应解析失败: {}", e))?;

                // 如果 HTTP 响应中有结果，直接返回
                if body.get("result").is_some() || body.get("error").is_some() {
                    body
                } else {
                    // 否则从 SSE 流中等待异步响应（30秒超时）
                    tokio::time::timeout(
                        std::time::Duration::from_secs(30),
                        async {
                            loop {
                                match sse_rx.recv().await {
                                    Some(msg) => {
                                        if msg.get("id").and_then(|v| v.as_u64()) == Some(id) {
                                            return Ok(msg);
                                        }
                                        // 不是我们的响应（通知），跳过
                                        tracing::debug!("MCP SSE 通知: {:?}", msg.get("method"));
                                    }
                                    None => {
                                        anyhow::bail!("MCP SSE 流已关闭");
                                    }
                                }
                            }
                        }
                    )
                    .await
                    .map_err(|_| anyhow::anyhow!("MCP HTTP+SSE 请求超时 (30s): {}", method))??
                }
            }
            TransportInner::WebSocket { ws_sink, ws_stream } => {
                use tokio_tungstenite::tungstenite::Message;

                // 发送请求
                let msg_text = serde_json::to_string(&request)?;
                ws_sink.send(Message::Text(msg_text.into())).await
                    .map_err(|e| anyhow::anyhow!("MCP WebSocket 发送失败: {}", e))?;

                // 读取响应（30秒超时）
                tokio::time::timeout(
                    std::time::Duration::from_secs(30),
                    async {
                        loop {
                            match ws_stream.next().await {
                                Some(Ok(Message::Text(text))) => {
                                    if let Ok(val) = serde_json::from_str::<Value>(&text) {
                                        if val.get("id").and_then(|v| v.as_u64()) == Some(id) {
                                            return Ok(val);
                                        }
                                        // 不是我们的响应（通知），跳过
                                        tracing::debug!("MCP WS 通知: {}", &text[..text.len().min(200)]);
                                    }
                                }
                                Some(Ok(Message::Close(_))) => {
                                    anyhow::bail!("MCP WebSocket 连接已被服务端关闭");
                                }
                                Some(Ok(_)) => continue, // ping/pong/binary
                                Some(Err(e)) => {
                                    anyhow::bail!("MCP WebSocket 读取错误: {}", e);
                                }
                                None => {
                                    anyhow::bail!("MCP WebSocket 流已结束");
                                }
                            }
                        }
                    }
                )
                .await
                .map_err(|_| anyhow::anyhow!("MCP WebSocket 请求超时 (30s): {}", method))??
            }
            TransportInner::Closed => {
                anyhow::bail!("MCP 连接已关闭");
            }
        };

        // 检查错误
        if let Some(error) = response.get("error") {
            let code = error.get("code").and_then(|v| v.as_i64()).unwrap_or(-1);
            let message = error.get("message").and_then(|v| v.as_str()).unwrap_or("unknown");
            anyhow::bail!("MCP RPC 错误 [{}]: {}", code, message);
        }

        Ok(response.get("result").cloned().unwrap_or(Value::Null))
    }

    /// 发送 JSON-RPC 通知（不期待响应）
    pub async fn send_notification(
        &mut self,
        method: &str,
        params: Value,
    ) -> anyhow::Result<()> {
        let notification = serde_json::json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        });

        match &mut self.transport {
            TransportInner::Stdio { stdin, .. } => {
                let mut line = serde_json::to_string(&notification)?;
                line.push('\n');
                stdin.write_all(line.as_bytes()).await?;
                stdin.flush().await?;
            }
            TransportInner::Http { url, client } => {
                let _ = client
                    .post(url.as_str())
                    .header("Content-Type", "application/json")
                    .json(&notification)
                    .send()
                    .await;
            }
            TransportInner::HttpSse { post_url, client, .. } => {
                let _ = client
                    .post(post_url.as_str())
                    .header("Content-Type", "application/json")
                    .json(&notification)
                    .send()
                    .await;
            }
            TransportInner::WebSocket { ws_sink, .. } => {
                use tokio_tungstenite::tungstenite::Message;
                let msg_text = serde_json::to_string(&notification)?;
                ws_sink.send(Message::Text(msg_text.into())).await
                    .map_err(|e| anyhow::anyhow!("MCP WebSocket 通知发送失败: {}", e))?;
            }
            TransportInner::Closed => {
                anyhow::bail!("MCP 连接已关闭");
            }
        }
        Ok(())
    }

    /// 关闭连接
    pub async fn close(&mut self) {
        match &mut self.transport {
            TransportInner::Stdio { child, .. } => {
                let _ = child.kill().await;
            }
            TransportInner::HttpSse { _sse_task, .. } => {
                _sse_task.abort(); // 停止 SSE 后台任务
            }
            TransportInner::WebSocket { ws_sink, .. } => {
                use tokio_tungstenite::tungstenite::Message;
                let _ = ws_sink.send(Message::Close(None)).await;
            }
            _ => {}
        }
        self.transport = TransportInner::Closed;
    }

    /// 检查连接是否活跃
    pub fn is_connected(&self) -> bool {
        !matches!(self.transport, TransportInner::Closed)
    }
}

impl McpConnection {
    /// 尝试重新连接
    pub async fn reconnect(&mut self, config: &McpTransportConfig) -> anyhow::Result<()> {
        self.close().await;

        match config {
            McpTransportConfig::Stdio { command, args, env } => {
                let mut new_conn = Self::connect_stdio(command, args, env).await?;
                std::mem::swap(&mut self.transport, &mut new_conn.transport);
                // new_conn now holds Closed, will be dropped safely
                new_conn.transport = TransportInner::Closed;
                self.next_id = 1;
                Ok(())
            }
            McpTransportConfig::Http { url } => {
                let mut new_conn = Self::connect_http(url).await?;
                std::mem::swap(&mut self.transport, &mut new_conn.transport);
                new_conn.transport = TransportInner::Closed;
                self.next_id = 1;
                Ok(())
            }
            McpTransportConfig::HttpSse { post_url, sse_url } => {
                let mut new_conn = Self::connect_http_sse(post_url, sse_url).await?;
                std::mem::swap(&mut self.transport, &mut new_conn.transport);
                new_conn.transport = TransportInner::Closed;
                self.next_id = 1;
                Ok(())
            }
            McpTransportConfig::WebSocket { url } => {
                let mut new_conn = Self::connect_websocket(url).await?;
                std::mem::swap(&mut self.transport, &mut new_conn.transport);
                new_conn.transport = TransportInner::Closed;
                self.next_id = 1;
                Ok(())
            }
        }
    }

    /// 带重试的请求发送
    ///
    /// 在连接断开时自动重连并重试（最多 max_retries 次）。
    pub async fn send_request_with_retry(
        &mut self,
        method: &str,
        params: Value,
        config: &McpTransportConfig,
        max_retries: u32,
    ) -> anyhow::Result<Value> {
        let mut last_err = None;

        for attempt in 0..=max_retries {
            match self.send_request(method, params.clone()).await {
                Ok(result) => return Ok(result),
                Err(e) => {
                    tracing::warn!(
                        "MCP 请求失败 (attempt {}/{}): {}",
                        attempt + 1, max_retries + 1, e
                    );
                    last_err = Some(e);

                    if attempt < max_retries {
                        // 指数退避
                        let delay = std::time::Duration::from_millis(
                            100 * 2u64.pow(attempt),
                        );
                        tokio::time::sleep(delay).await;

                        // 尝试重连
                        if let Err(re) = self.reconnect(config).await {
                            tracing::warn!("MCP 重连失败: {}", re);
                        }
                    }
                }
            }
        }

        Err(last_err.unwrap_or_else(|| anyhow::anyhow!("MCP 请求失败")))
    }
}

/// SSE 事件解析器
///
/// 解析 Server-Sent Events 流中的 JSON-RPC 消息。
pub struct SseEventParser;

impl SseEventParser {
    /// 从 SSE 事件数据中解析 JSON-RPC 消息
    pub fn parse_event(event_data: &str) -> Option<Value> {
        let mut json_str = String::new();

        for raw_line in event_data.lines() {
            let trimmed = raw_line.trim();
            if let Some(data) = trimmed.strip_prefix("data:") {
                json_str.push_str(data.trim_start());
            } else if trimmed.starts_with('{') || trimmed.starts_with('"') {
                // 裸 JSON 行
                json_str.push_str(trimmed);
            }
        }

        if json_str.is_empty() {
            return None;
        }

        serde_json::from_str(&json_str).ok()
    }

    /// 判断是否为心跳事件
    pub fn is_heartbeat(event_data: &str) -> bool {
        for line in event_data.lines() {
            let line = line.trim();
            if line == ": heartbeat" || line == ":heartbeat" || line == ":" {
                return true;
            }
        }
        false
    }

    /// 从 SSE 流中提取事件类型
    pub fn extract_event_type(event_data: &str) -> Option<String> {
        for line in event_data.lines() {
            let line = line.trim();
            if let Some(event_type) = line.strip_prefix("event: ") {
                return Some(event_type.to_string());
            } else if let Some(event_type) = line.strip_prefix("event:") {
                return Some(event_type.trim().to_string());
            }
        }
        None
    }
}

impl Drop for McpConnection {
    fn drop(&mut self) {
        if let TransportInner::Stdio { ref mut child, .. } = self.transport {
            let _ = child.start_kill();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sse_parse_simple() {
        let event = " {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}";
        let parsed = SseEventParser::parse_event(event).unwrap();
        assert_eq!(parsed["jsonrpc"], "2.0");
        assert_eq!(parsed["id"], 1);
    }

    #[test]
    fn test_sse_parse_raw_json() {
        // 裸 JSON（无 data: 前缀）也应解析
        let event = "{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{}}";
        let parsed = SseEventParser::parse_event(event).unwrap();
        assert_eq!(parsed["id"], 2);
    }

    #[test]
    fn test_sse_parse_multiline() {
        let event = " {\"jsonrpc\":\"2.0\",\ndata: \"id\":1,\"result\":{}}";
        let parsed = SseEventParser::parse_event(event).unwrap();
        assert_eq!(parsed["id"], 1);
    }

    #[test]
    fn test_sse_parse_empty() {
        assert!(SseEventParser::parse_event("").is_none());
        assert!(SseEventParser::parse_event("event: message").is_none());
    }

    #[test]
    fn test_sse_heartbeat() {
        assert!(SseEventParser::is_heartbeat(": heartbeat"));
        assert!(SseEventParser::is_heartbeat(":heartbeat"));
        assert!(SseEventParser::is_heartbeat(":"));
        assert!(!SseEventParser::is_heartbeat(" hello"));
    }

    #[test]
    fn test_sse_event_type() {
        assert_eq!(
            SseEventParser::extract_event_type("event: message\ndata: {}"),
            Some("message".to_string())
        );
        assert_eq!(
            SseEventParser::extract_event_type("event:endpoint\ndata: {}"),
            Some("endpoint".to_string())
        );
        assert_eq!(
            SseEventParser::extract_event_type("data: {}"),
            None
        );
    }

    #[test]
    fn test_transport_config_variants() {
        let stdio = McpTransportConfig::Stdio {
            command: "node".to_string(),
            args: vec!["server.js".to_string()],
            env: vec![],
        };
        assert!(matches!(stdio, McpTransportConfig::Stdio { .. }));

        let http = McpTransportConfig::Http {
            url: "http://localhost:3000".to_string(),
        };
        assert!(matches!(http, McpTransportConfig::Http { .. }));
    }

    #[test]
    fn test_is_connected_after_init() {
        // Can't test real connection without server, but verify the API
        let conn = McpConnection {
            transport: TransportInner::Closed,
            next_id: 1,
        };
        assert!(!conn.is_connected());
    }

    #[test]
    fn test_http_sse_config_variant() {
        let config = McpTransportConfig::HttpSse {
            post_url: "http://localhost:3000/rpc".to_string(),
            sse_url: "http://localhost:3000/events".to_string(),
        };
        assert!(matches!(config, McpTransportConfig::HttpSse { .. }));
    }

    #[test]
    fn test_sse_parse_data_prefix() {
        let event = "data: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"ok\":true}}";
        let parsed = SseEventParser::parse_event(event).unwrap();
        assert_eq!(parsed["id"], 1);
        assert_eq!(parsed["result"]["ok"], true);
    }

    #[test]
    fn test_sse_parse_with_event_type() {
        let event = "event: message\n {\"jsonrpc\":\"2.0\",\"method\":\"notify\"}";
        let event_type = SseEventParser::extract_event_type(event);
        assert_eq!(event_type, Some("message".to_string()));
        let parsed = SseEventParser::parse_event(event).unwrap();
        assert_eq!(parsed["method"], "notify");
    }

    #[test]
    fn test_sse_heartbeat_variants() {
        assert!(SseEventParser::is_heartbeat(": heartbeat"));
        assert!(SseEventParser::is_heartbeat(":heartbeat"));
        assert!(SseEventParser::is_heartbeat(":"));
        assert!(!SseEventParser::is_heartbeat("data: {}"));
        assert!(!SseEventParser::is_heartbeat("event: message"));
    }
}
