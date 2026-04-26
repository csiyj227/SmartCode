//! Deep Link 处理
//!
//! 处理 smartcode:// URL scheme，支持从外部启动 SmartCode 并传递参数。
//!
//! 对标 CC: `utils/deepLink/` (6 files)

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// Deep link URL scheme
pub const URL_SCHEME: &str = "smartcode";

/// Deep link 操作类型
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeepLinkAction {
    /// 打开项目
    Open { path: String },
    /// 打开文件
    OpenFile { path: String, line: Option<u32> },
    /// 发送 prompt
    Prompt { text: String },
    /// 安装插件
    InstallPlugin { name: String },
    /// 连接到 IDE
    Connect { ide: String, port: Option<u16> },
    /// 打开设置
    Settings { section: Option<String> },
}

/// 解析后的 Deep link
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeepLink {
    pub action: DeepLinkAction,
    pub params: HashMap<String, String>,
}

/// 解析 deep link URL
///
/// 格式: smartcode://action?param1=value1&param2=value2
///
/// 支持的 action:
/// - open?path=/project/path
/// - open-file?path=/file&line=10
/// - prompt?text=hello
/// - install-plugin?name=my-plugin
/// - connect?ide=vscode&port=7860
/// - settings?section=general
pub fn parse_deep_link(url: &str) -> Result<DeepLink, String> {
    // 去掉 scheme
    let rest = url
        .strip_prefix(&format!("{}://", URL_SCHEME))
        .ok_or_else(|| format!("Invalid deep link URL: must start with {}://", URL_SCHEME))?;

    // 分离 action 和 query params
    let (action_str, query) = if let Some(idx) = rest.find('?') {
        (&rest[..idx], Some(&rest[idx + 1..]))
    } else {
        (rest, None)
    };

    // 解析 query params
    let params: HashMap<String, String> = query
        .map(|q| {
            q.split('&')
                .filter_map(|pair| {
                    let mut parts = pair.splitn(2, '=');
                    let key = parts.next()?;
                    let value = parts.next().unwrap_or("");
                    Some((
                        url_decode(key),
                        url_decode(value),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();

    let action = match action_str {
        "open" => {
            let path = params
                .get("path")
                .cloned()
                .ok_or("Missing 'path' parameter for open action")?;
            DeepLinkAction::Open { path }
        }
        "open-file" => {
            let path = params
                .get("path")
                .cloned()
                .ok_or("Missing 'path' parameter for open-file action")?;
            let line = params.get("line").and_then(|l| l.parse().ok());
            DeepLinkAction::OpenFile { path, line }
        }
        "prompt" => {
            let text = params
                .get("text")
                .cloned()
                .ok_or("Missing 'text' parameter for prompt action")?;
            DeepLinkAction::Prompt { text }
        }
        "install-plugin" => {
            let name = params
                .get("name")
                .cloned()
                .ok_or("Missing 'name' parameter for install-plugin action")?;
            DeepLinkAction::InstallPlugin { name }
        }
        "connect" => {
            let ide = params
                .get("ide")
                .cloned()
                .ok_or("Missing 'ide' parameter for connect action")?;
            let port = params.get("port").and_then(|p| p.parse().ok());
            DeepLinkAction::Connect { ide, port }
        }
        "settings" => {
            let section = params.get("section").cloned();
            DeepLinkAction::Settings { section }
        }
        _ => return Err(format!("Unknown deep link action: {}", action_str)),
    };

    Ok(DeepLink { action, params })
}

/// 生成 deep link URL
pub fn build_deep_link(action: &DeepLinkAction) -> String {
    match action {
        DeepLinkAction::Open { path } => {
            format!("{}://open?path={}", URL_SCHEME, url_encode(path))
        }
        DeepLinkAction::OpenFile { path, line } => {
            let mut url = format!("{}://open-file?path={}", URL_SCHEME, url_encode(path));
            if let Some(l) = line {
                url.push_str(&format!("&line={}", l));
            }
            url
        }
        DeepLinkAction::Prompt { text } => {
            format!("{}://prompt?text={}", URL_SCHEME, url_encode(text))
        }
        DeepLinkAction::InstallPlugin { name } => {
            format!(
                "{}://install-plugin?name={}",
                URL_SCHEME,
                url_encode(name)
            )
        }
        DeepLinkAction::Connect { ide, port } => {
            let mut url = format!("{}://connect?ide={}", URL_SCHEME, url_encode(ide));
            if let Some(p) = port {
                url.push_str(&format!("&port={}", p));
            }
            url
        }
        DeepLinkAction::Settings { section } => {
            if let Some(s) = section {
                format!("{}://settings?section={}", URL_SCHEME, url_encode(s))
            } else {
                format!("{}://settings", URL_SCHEME)
            }
        }
    }
}

/// 简单 URL 编码
fn url_encode(s: &str) -> String {
    s.replace('%', "%25")
        .replace(' ', "%20")
        .replace('&', "%26")
        .replace('=', "%3D")
        .replace('?', "%3F")
        .replace('#', "%23")
}

/// 简单 URL 解码
fn url_decode(s: &str) -> String {
    s.replace("%20", " ")
        .replace("%25", "%")
        .replace("%26", "&")
        .replace("%3D", "=")
        .replace("%3F", "?")
        .replace("%23", "#")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_open() {
        let link = parse_deep_link("smartcode://open?path=/home/user/project").unwrap();
        assert_eq!(
            link.action,
            DeepLinkAction::Open {
                path: "/home/user/project".to_string()
            }
        );
    }

    #[test]
    fn test_parse_open_file() {
        let link =
            parse_deep_link("smartcode://open-file?path=/src/main.rs&line=42").unwrap();
        match link.action {
            DeepLinkAction::OpenFile { path, line } => {
                assert_eq!(path, "/src/main.rs");
                assert_eq!(line, Some(42));
            }
            _ => panic!("Wrong action"),
        }
    }

    #[test]
    fn test_parse_prompt() {
        let link = parse_deep_link("smartcode://prompt?text=hello%20world").unwrap();
        assert_eq!(
            link.action,
            DeepLinkAction::Prompt {
                text: "hello world".to_string()
            }
        );
    }

    #[test]
    fn test_parse_connect() {
        let link = parse_deep_link("smartcode://connect?ide=vscode&port=7860").unwrap();
        match link.action {
            DeepLinkAction::Connect { ide, port } => {
                assert_eq!(ide, "vscode");
                assert_eq!(port, Some(7860));
            }
            _ => panic!("Wrong action"),
        }
    }

    #[test]
    fn test_parse_invalid() {
        assert!(parse_deep_link("http://open?path=/test").is_err());
        assert!(parse_deep_link("smartcode://unknown").is_err());
        assert!(parse_deep_link("smartcode://open").is_err()); // missing path
    }

    #[test]
    fn test_build_deep_link() {
        let url = build_deep_link(&DeepLinkAction::Open {
            path: "/project".to_string(),
        });
        assert_eq!(url, "smartcode://open?path=/project");
    }

    #[test]
    fn test_roundtrip() {
        let original = DeepLinkAction::OpenFile {
            path: "/src/main.rs".to_string(),
            line: Some(42),
        };
        let url = build_deep_link(&original);
        let parsed = parse_deep_link(&url).unwrap();
        assert_eq!(parsed.action, original);
    }

    #[test]
    fn test_url_encode_decode() {
        assert_eq!(url_encode("hello world"), "hello%20world");
        assert_eq!(url_decode("hello%20world"), "hello world");
    }
}
