use serde::{Deserialize, Serialize};
use sha2::{Sha256, Digest};
use std::path::PathBuf;
use tokio::fs;

/// MCP OAuth 认证
///
/// 实现 OAuth 2.0 Authorization Code with PKCE 流程，
/// 用于需要身份验证的远程 MCP 服务器。
///
/// 流程：
/// 1. 生成 code_verifier + code_challenge (S256)
/// 2. 打开浏览器跳转到授权页面
/// 3. 启动本地 HTTP 服务器接收回调
/// 4. 用 authorization_code + code_verifier 换取 token
/// 5. 持久化 token，后续自动刷新
pub struct McpAuth {
    /// OAuth 配置
    config: OAuthConfig,
    /// Token 缓存目录
    token_dir: PathBuf,
}

/// OAuth 服务器配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthConfig {
    /// 授权端点
    pub authorize_url: String,
    /// Token 端点
    pub token_url: String,
    /// 客户端 ID
    pub client_id: String,
    /// 客户端密钥（可选，public client 不需要）
    #[serde(default)]
    pub client_secret: Option<String>,
    /// 重定向 URI（默认 localhost 回调）
    #[serde(default = "default_redirect_uri")]
    pub redirect_uri: String,
    /// 请求的权限范围
    #[serde(default)]
    pub scopes: Vec<String>,
}

fn default_redirect_uri() -> String {
    "http://localhost:18923/callback".to_string()
}

/// OAuth Token
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthToken {
    pub access_token: String,
    pub token_type: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    /// 过期时间（Unix 时间戳）
    #[serde(default)]
    pub expires_at: Option<i64>,
    #[serde(default)]
    pub scope: String,
}

/// PKCE 验证对
struct PkceChallenge {
    /// 随机生成的 code_verifier (43-128 字符)
    verifier: String,
    /// SHA-256(verifier) 的 Base64URL 编码
    challenge: String,
}

impl McpAuth {
    pub fn new(config: OAuthConfig) -> Self {
        let token_dir = dirs::cache_dir()
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .join("smart-code")
            .join("mcp-tokens");

        Self { config, token_dir }
    }

    /// 执行 OAuth 认证流程
    ///
    /// 1. 尝试从缓存加载有效 token
    /// 2. 如果 token 过期但有 refresh_token，尝试刷新
    /// 3. 否则启动完整的 PKCE 授权流程
    pub async fn authenticate(&mut self, server_id: &str) -> anyhow::Result<String> {
        // 1. 尝试缓存的 token
        if let Ok(token) = self.load_cached_token(server_id).await {
            if !self.is_expired(&token) {
                tracing::debug!("使用缓存的 MCP token for '{}'", server_id);
                return Ok(token.access_token);
            }

            // 2. 尝试刷新
            if let Some(refresh) = &token.refresh_token {
                match self.refresh_token(refresh).await {
                    Ok(new_token) => {
                        self.save_token(server_id, &new_token).await?;
                        tracing::info!("已刷新 MCP token for '{}'", server_id);
                        return Ok(new_token.access_token);
                    }
                    Err(e) => {
                        tracing::warn!("刷新 token 失败: {}, 重新授权", e);
                    }
                }
            }
        }

        // 3. 完整 PKCE 授权流程
        let token = self.authorization_code_flow().await?;
        self.save_token(server_id, &token).await?;
        Ok(token.access_token)
    }

    /// PKCE 授权码流程
    async fn authorization_code_flow(&self) -> anyhow::Result<OAuthToken> {
        // 生成 PKCE 对
        let pkce = Self::generate_pkce()?;

        // 生成随机 state
        let state = uuid::Uuid::new_v4().to_string();

        // 构建授权 URL
        let scopes = self.config.scopes.join(" ");
        let auth_url = format!(
            "{}?response_type=code&client_id={}&redirect_uri={}&state={}&code_challenge={}&code_challenge_method=S256&scope={}",
            self.config.authorize_url,
            urlenccode(&self.config.client_id),
            urlenccode(&self.config.redirect_uri),
            urlenccode(&state),
            urlenccode(&pkce.challenge),
            urlenccode(&scopes),
        );

        // 启动本地回调服务器（单次使用）
        let callback_port = Self::extract_port(&self.config.redirect_uri)?;
        let (tx, rx) = tokio::sync::oneshot::channel::<(String, String)>();

        let server_handle = tokio::spawn(Self::start_callback_server(callback_port, tx));

        // 打开浏览器
        tracing::info!("正在打开浏览器进行 OAuth 授权...");
        Self::open_browser(&auth_url)?;

        // 等待回调（最多 5 分钟）
        let (code, returned_state) = tokio::time::timeout(
            std::time::Duration::from_secs(300),
            rx,
        )
        .await
        .map_err(|_| anyhow::anyhow!("OAuth 授权超时 (5分钟)"))?
        .map_err(|_| anyhow::anyhow!("回调服务器意外关闭"))?;

        // 停止回调服务器
        server_handle.abort();

        // 验证 state
        if returned_state != state {
            anyhow::bail!("OAuth state 不匹配（可能存在 CSRF 攻击）");
        }

        // 用授权码换取 token
        let token = self.exchange_code(&code, &pkce.verifier).await?;
        Ok(token)
    }

    /// 生成 PKCE code_verifier 和 code_challenge
    fn generate_pkce() -> anyhow::Result<PkceChallenge> {
        // 生成 64 字节随机数据作为 code_verifier
        let verifier_bytes: Vec<u8> = (0..64)
            .map(|_| {
                let idx = (std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .subsec_nanos() as usize)
                    % 62;
                let chars = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
                chars[idx]
            })
            .collect();
        let verifier = String::from_utf8(verifier_bytes)?;

        // S256: Base64URL(SHA256(verifier))
        let mut hasher = Sha256::new();
        hasher.update(verifier.as_bytes());
        let hash = hasher.finalize();
        let challenge = base64url_encode(&hash);

        Ok(PkceChallenge { verifier, challenge })
    }

    /// 用授权码换取 access_token
    async fn exchange_code(
        &self,
        code: &str,
        code_verifier: &str,
    ) -> anyhow::Result<OAuthToken> {
        let client = reqwest::Client::new();
        let mut params = vec![
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", &self.config.redirect_uri),
            ("client_id", &self.config.client_id),
            ("code_verifier", code_verifier),
        ];

        let secret_str;
        if let Some(secret) = &self.config.client_secret {
            secret_str = secret.clone();
            params.push(("client_secret", &secret_str));
        }

        let resp = client.post(&self.config.token_url)
            .form(&params)
            .send()
            .await
            .map_err(|e| anyhow::anyhow!("Token 请求失败: {}", e))?;

        if !resp.status().is_success() {
            let body = resp.text().await.unwrap_or_default();
            anyhow::bail!("Token 交换失败: {}", body);
        }

        let mut token: OAuthToken = resp.json().await
            .map_err(|e| anyhow::anyhow!("解析 token 响应失败: {}", e))?;

        // 计算绝对过期时间
        if token.expires_at.is_none() {
            // 默认 1 小时
            token.expires_at = Some(chrono::Utc::now().timestamp() + 3600);
        }

        Ok(token)
    }

    /// 使用 refresh_token 刷新 access_token
    async fn refresh_token(&self, refresh_token: &str) -> anyhow::Result<OAuthToken> {
        let client = reqwest::Client::new();
        let mut params = vec![
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
            ("client_id", self.config.client_id.as_str()),
        ];

        let secret_str;
        if let Some(secret) = &self.config.client_secret {
            secret_str = secret.clone();
            params.push(("client_secret", &secret_str));
        }

        let resp = client.post(&self.config.token_url)
            .form(&params)
            .send()
            .await?;

        if !resp.status().is_success() {
            let body = resp.text().await.unwrap_or_default();
            anyhow::bail!("Token 刷新失败: {}", body);
        }

        let mut token: OAuthToken = resp.json().await?;
        if token.expires_at.is_none() {
            token.expires_at = Some(chrono::Utc::now().timestamp() + 3600);
        }
        // 保留原 refresh_token（如果新响应未返回）
        if token.refresh_token.is_none() {
            token.refresh_token = Some(refresh_token.to_string());
        }
        Ok(token)
    }

    /// 启动本地 HTTP 回调服务器
    ///
    /// 监听单个 GET 请求，提取 code 和 state 参数后返回。
    async fn start_callback_server(
        port: u16,
        tx: tokio::sync::oneshot::Sender<(String, String)>,
    ) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = match TcpListener::bind(format!("127.0.0.1:{}", port)).await {
            Ok(l) => l,
            Err(e) => {
                tracing::error!("无法启动 OAuth 回调服务器: {}", e);
                return;
            }
        };

        tracing::debug!("OAuth 回调服务器监听于 127.0.0.1:{}", port);

        if let Ok((mut stream, _)) = listener.accept().await {
            let mut buf = vec![0u8; 4096];
            if let Ok(n) = stream.read(&mut buf).await {
                let request = String::from_utf8_lossy(&buf[..n]);

                // 解析 GET 请求中的查询参数
                if let Some(query) = request.split_whitespace().nth(1) {
                    let params = Self::parse_query_string(query);
                    let code = params.get("code").cloned().unwrap_or_default();
                    let state = params.get("state").cloned().unwrap_or_default();

                    if !code.is_empty() {
                        // 返回成功页面
                        let html = "<html><body><h1>授权成功</h1><p>你可以关闭此页面了。</p></body></html>";
                        let response = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            html.len(),
                            html
                        );
                        let _ = stream.write_all(response.as_bytes()).await;
                        let _ = tx.send((code, state));
                    } else {
                        let error = params.get("error").cloned().unwrap_or("unknown".into());
                        let html = format!(
                            "<html><body><h1>授权失败</h1><p>错误: {}</p></body></html>",
                            error
                        );
                        let response = format!(
                            "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            html.len(),
                            html
                        );
                        let _ = stream.write_all(response.as_bytes()).await;
                    }
                }
            }
        }
    }

    /// 检查 token 是否过期
    fn is_expired(&self, token: &OAuthToken) -> bool {
        if let Some(expires_at) = token.expires_at {
            // 提前 60 秒视为过期
            chrono::Utc::now().timestamp() >= (expires_at - 60)
        } else {
            false
        }
    }

    /// 从缓存加载 token
    async fn load_cached_token(&self, server_id: &str) -> anyhow::Result<OAuthToken> {
        let path = self.token_dir.join(format!("{}.json", Self::safe_filename(server_id)));
        let content = fs::read_to_string(&path).await?;
        let token: OAuthToken = serde_json::from_str(&content)?;
        Ok(token)
    }

    /// 持久化 token 到缓存
    async fn save_token(&self, server_id: &str, token: &OAuthToken) -> anyhow::Result<()> {
        fs::create_dir_all(&self.token_dir).await?;
        let path = self.token_dir.join(format!("{}.json", Self::safe_filename(server_id)));
        let content = serde_json::to_string_pretty(token)?;
        fs::write(&path, content).await?;

        // 设置文件权限为仅 owner 可读 (Unix)
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let perms = std::fs::Permissions::from_mode(0o600);
            std::fs::set_permissions(&path, perms)?;
        }

        Ok(())
    }

    /// 将服务器 ID 转为安全文件名
    fn safe_filename(id: &str) -> String {
        id.chars()
            .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .collect()
    }

    /// 从 redirect_uri 提取端口号
    fn extract_port(uri: &str) -> anyhow::Result<u16> {
        // 解析 http://localhost:PORT/path 格式
        let after_host = uri.split("localhost:").nth(1)
            .or_else(|| uri.split("127.0.0.1:").nth(1))
            .ok_or_else(|| anyhow::anyhow!("redirect_uri 必须使用 localhost"))?;
        let port_str: String = after_host.chars().take_while(|c| c.is_ascii_digit()).collect();
        port_str.parse().map_err(|e| anyhow::anyhow!("无效的端口号: {}", e))
    }

    /// 打开浏览器
    fn open_browser(url: &str) -> anyhow::Result<()> {
        let result = if cfg!(target_os = "macos") {
            std::process::Command::new("open").arg(url).spawn()
        } else if cfg!(target_os = "linux") {
            std::process::Command::new("xdg-open").arg(url).spawn()
        } else if cfg!(target_os = "windows") {
            std::process::Command::new("cmd").args(["/c", "start", url]).spawn()
        } else {
            anyhow::bail!("不支持的平台")
        };

        match result {
            Ok(_) => {
                tracing::info!("已在浏览器中打开授权页面");
                Ok(())
            }
            Err(e) => {
                tracing::warn!("无法自动打开浏览器: {}", e);
                println!("\n请手动打开以下 URL 完成授权:\n{}\n", url);
                Ok(())
            }
        }
    }

    /// 解析 URL 查询字符串
    fn parse_query_string(url_path: &str) -> std::collections::HashMap<String, String> {
        let mut params = std::collections::HashMap::new();
        let query = url_path.split('?').nth(1).unwrap_or("");
        for pair in query.split('&') {
            let mut kv = pair.splitn(2, '=');
            if let (Some(key), Some(value)) = (kv.next(), kv.next()) {
                params.insert(
                    urldeccode(key),
                    urldeccode(value),
                );
            }
        }
        params
    }
}

/// 简易 URL 编码
fn urlenccode(s: &str) -> String {
    let mut result = String::new();
    for byte in s.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                result.push(byte as char);
            }
            _ => {
                result.push_str(&format!("%{:02X}", byte));
            }
        }
    }
    result
}

/// 简易 URL 解码
fn urldeccode(s: &str) -> String {
    let mut result = Vec::new();
    let mut chars = s.bytes();
    while let Some(b) = chars.next() {
        if b == b'%' {
            let h1 = chars.next().unwrap_or(b'0');
            let h2 = chars.next().unwrap_or(b'0');
            let hex = format!("{}{}", h1 as char, h2 as char);
            if let Ok(val) = u8::from_str_radix(&hex, 16) {
                result.push(val);
            }
        } else if b == b'+' {
            result.push(b' ');
        } else {
            result.push(b);
        }
    }
    String::from_utf8_lossy(&result).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── URL encoding/decoding ──

    #[test]
    fn test_urlenccode_passthrough() {
        assert_eq!(urlenccode("hello"), "hello");
        assert_eq!(urlenccode("A-Z_a.z~0"), "A-Z_a.z~0");
    }

    #[test]
    fn test_urlenccode_special_chars() {
        assert_eq!(urlenccode("hello world"), "hello%20world");
        assert_eq!(urlenccode("a=b&c=d"), "a%3Db%26c%3Dd");
        assert_eq!(urlenccode("http://localhost"), "http%3A%2F%2Flocalhost");
    }

    #[test]
    fn test_urldeccode_basic() {
        assert_eq!(urldeccode("hello%20world"), "hello world");
        assert_eq!(urldeccode("a%3Db"), "a=b");
    }

    #[test]
    fn test_urldeccode_plus_as_space() {
        assert_eq!(urldeccode("hello+world"), "hello world");
    }

    #[test]
    fn test_url_encode_decode_roundtrip() {
        let original = "email=user@example.com&name=John Doe";
        let encoded = urlenccode(original);
        let decoded = urldeccode(&encoded);
        assert_eq!(decoded, original);
    }

    // ── Base64URL ──

    #[test]
    fn test_base64url_encode_empty() {
        assert_eq!(base64url_encode(&[]), "");
    }

    #[test]
    fn test_base64url_encode_known_value() {
        // "f" -> "Zg"  (standard base64: "Zg==")
        let result = base64url_encode(b"f");
        assert_eq!(result, "Zg");
    }

    #[test]
    fn test_base64url_no_padding() {
        let result = base64url_encode(b"Hello");
        assert!(!result.contains('='));
    }

    #[test]
    fn test_base64url_uses_url_safe_chars() {
        // Base64URL uses - and _ instead of + and /
        let result = base64url_encode(&[251, 255, 254]);
        assert!(!result.contains('+'));
        assert!(!result.contains('/'));
    }

    // ── OAuth types ──

    #[test]
    fn test_oauth_config_serde() {
        let json = r#"{
            "authorize_url": "https://auth.example.com/authorize",
            "token_url": "https://auth.example.com/token",
            "client_id": "my-client",
            "scopes": ["read", "write"]
        }"#;
        let config: OAuthConfig = serde_json::from_str(json).unwrap();
        assert_eq!(config.client_id, "my-client");
        assert_eq!(config.redirect_uri, "http://localhost:18923/callback"); // default
        assert!(config.client_secret.is_none());
        assert_eq!(config.scopes, vec!["read", "write"]);
    }

    #[test]
    fn test_oauth_token_serde() {
        let token = OAuthToken {
            access_token: "at_123".into(),
            token_type: "Bearer".into(),
            refresh_token: Some("rt_456".into()),
            expires_at: Some(1700000000),
            scope: "read write".into(),
        };
        let json = serde_json::to_string(&token).unwrap();
        let de: OAuthToken = serde_json::from_str(&json).unwrap();
        assert_eq!(de.access_token, "at_123");
        assert_eq!(de.refresh_token, Some("rt_456".into()));
        assert_eq!(de.expires_at, Some(1700000000));
    }

    #[test]
    fn test_oauth_token_defaults() {
        let json = r#"{"access_token": "x", "token_type": "Bearer"}"#;
        let token: OAuthToken = serde_json::from_str(json).unwrap();
        assert!(token.refresh_token.is_none());
        assert!(token.expires_at.is_none());
        assert_eq!(token.scope, "");
    }

    // ── McpAuth helpers ──

    #[test]
    fn test_safe_filename() {
        assert_eq!(McpAuth::safe_filename("my-server_1"), "my-server_1");
        assert_eq!(McpAuth::safe_filename("host:8080/path"), "host_8080_path");
        assert_eq!(McpAuth::safe_filename("a b.c"), "a_b_c");
    }

    #[test]
    fn test_extract_port_localhost() {
        assert_eq!(McpAuth::extract_port("http://localhost:18923/callback").unwrap(), 18923);
    }

    #[test]
    fn test_extract_port_127() {
        assert_eq!(McpAuth::extract_port("http://127.0.0.1:9090/cb").unwrap(), 9090);
    }

    #[test]
    fn test_extract_port_invalid() {
        assert!(McpAuth::extract_port("http://example.com/callback").is_err());
    }

    #[test]
    fn test_parse_query_string() {
        let params = McpAuth::parse_query_string("/callback?code=abc123&state=xyz");
        assert_eq!(params.get("code").unwrap(), "abc123");
        assert_eq!(params.get("state").unwrap(), "xyz");
    }

    #[test]
    fn test_parse_query_string_encoded() {
        let params = McpAuth::parse_query_string("/cb?key=hello%20world");
        assert_eq!(params.get("key").unwrap(), "hello world");
    }

    #[test]
    fn test_parse_query_string_empty() {
        let params = McpAuth::parse_query_string("/callback");
        assert!(params.is_empty());
    }

    #[test]
    fn test_is_expired_future_token() {
        let auth = McpAuth::new(OAuthConfig {
            authorize_url: "".into(),
            token_url: "".into(),
            client_id: "".into(),
            client_secret: None,
            redirect_uri: default_redirect_uri(),
            scopes: vec![],
        });
        let token = OAuthToken {
            access_token: "x".into(),
            token_type: "Bearer".into(),
            refresh_token: None,
            expires_at: Some(chrono::Utc::now().timestamp() + 3600),
            scope: "".into(),
        };
        assert!(!auth.is_expired(&token));
    }

    #[test]
    fn test_is_expired_past_token() {
        let auth = McpAuth::new(OAuthConfig {
            authorize_url: "".into(),
            token_url: "".into(),
            client_id: "".into(),
            client_secret: None,
            redirect_uri: default_redirect_uri(),
            scopes: vec![],
        });
        let token = OAuthToken {
            access_token: "x".into(),
            token_type: "Bearer".into(),
            refresh_token: None,
            expires_at: Some(1000),
            scope: "".into(),
        };
        assert!(auth.is_expired(&token));
    }

    #[test]
    fn test_is_expired_no_expiry() {
        let auth = McpAuth::new(OAuthConfig {
            authorize_url: "".into(),
            token_url: "".into(),
            client_id: "".into(),
            client_secret: None,
            redirect_uri: default_redirect_uri(),
            scopes: vec![],
        });
        let token = OAuthToken {
            access_token: "x".into(),
            token_type: "Bearer".into(),
            refresh_token: None,
            expires_at: None,
            scope: "".into(),
        };
        assert!(!auth.is_expired(&token));
    }
}

/// Base64URL 编码（无填充）
#[allow(dead_code)]
fn base64url_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut result = String::new();
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;

        result.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        result.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            result.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        }
        if chunk.len() > 2 {
            result.push(TABLE[(triple & 0x3F) as usize] as char);
        }
    }
    result
}
