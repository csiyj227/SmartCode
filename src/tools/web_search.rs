use async_trait::async_trait;
use serde_json::{json, Value};

use crate::agent::context::ToolUseContext;
use crate::tools::r#trait::Tool;
use crate::tools::result::ToolResult;

/// 网络搜索工具
///
/// 搜索互联网获取最新信息，支持域名过滤。
/// 后端可配置：Google Custom Search / Bing / SearXNG 等。
pub struct WebSearchTool;

#[async_trait]
impl Tool for WebSearchTool {
    fn name(&self) -> &str { "WebSearch" }

    fn description(&self) -> &str {
        "搜索互联网获取最新信息。返回搜索结果标题、摘要和链接。回答后必须附加 Sources 列表。"
    }

    fn prompt(&self) -> String {
        r#"Search the web and use the results to inform responses. Provides up-to-date information for current events and recent data.

CRITICAL REQUIREMENT:
- After answering the user's question, you MUST include a "Sources:" section at the end of your response
- In the Sources section, list all relevant URLs from the search results as markdown hyperlinks: [Title](URL)
- This is MANDATORY - never skip including sources in your response

Usage notes:
- Domain filtering is supported to include or block specific websites
- Use the correct year in search queries for recent information"#.to_string()
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "搜索查询关键词"
                },
                "allowed_domains": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "只包含这些域名的结果"
                },
                "blocked_domains": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "排除这些域名的结果"
                }
            },
            "required": ["query"]
        })
    }

    fn is_read_only(&self, _input: &Value) -> bool { true }
    fn is_concurrency_safe(&self, _input: &Value) -> bool { true }

    async fn call(&self, input: Value, _context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let query = input["query"].as_str()
            .ok_or_else(|| anyhow::anyhow!("缺少 'query'"))?;

        let allowed: Vec<&str> = input["allowed_domains"].as_array()
            .map(|a| a.iter().filter_map(|v| v.as_str()).collect())
            .unwrap_or_default();
        let blocked: Vec<&str> = input["blocked_domains"].as_array()
            .map(|a| a.iter().filter_map(|v| v.as_str()).collect())
            .unwrap_or_default();

        // 尝试使用 SearXNG（自托管）或降级到系统搜索
        let results = self.search_searxng(query, &allowed, &blocked).await
            .or_else(|_| self.search_fallback(query));

        match results {
            Ok(text) => Ok(ToolResult::success(text)),
            Err(e) => Ok(ToolResult::error(format!(
                "搜索失败: {}。请配置搜索后端（环境变量 SEARCH_API_KEY 或 SEARXNG_URL）。", e
            ))),
        }
    }
}

impl WebSearchTool {
    /// 使用 SearXNG 实例搜索
    async fn search_searxng(
        &self,
        query: &str,
        allowed: &[&str],
        blocked: &[&str],
    ) -> anyhow::Result<String> {
        let base_url = std::env::var("SEARXNG_URL")
            .or_else(|_| std::env::var("SEARCH_API_URL"))
            .map_err(|_| anyhow::anyhow!("未配置搜索引擎 URL"))?;

        let client = reqwest::Client::new();
        let resp = client.get(format!("{}/search", base_url))
            .query(&[
                ("q", query),
                ("format", "json"),
                ("categories", "general"),
            ])
            .timeout(std::time::Duration::from_secs(15))
            .send()
            .await?;

        let body: Value = resp.json().await?;
        let results = body["results"].as_array()
            .ok_or_else(|| anyhow::anyhow!("搜索结果格式错误"))?;

        let mut output = String::new();
        let mut count = 0;

        for result in results {
            if count >= 10 { break; }

            let url = result["url"].as_str().unwrap_or("");
            let title = result["title"].as_str().unwrap_or("");
            let content = result["content"].as_str().unwrap_or("");

            // 域名过滤
            if !allowed.is_empty() {
                if !allowed.iter().any(|d| url.contains(d)) {
                    continue;
                }
            }
            if blocked.iter().any(|d| url.contains(d)) {
                continue;
            }

            output.push_str(&format!("### {}\n{}\n{}\n\n", title, content, url));
            count += 1;
        }

        if output.is_empty() {
            output = "没有匹配的搜索结果。".to_string();
        }

        Ok(output)
    }

    /// 使用 Google Custom Search API 搜索
    #[allow(dead_code)]
    async fn search_google(
        &self,
        query: &str,
        allowed: &[&str],
        blocked: &[&str],
    ) -> anyhow::Result<String> {
        let api_key = std::env::var("SEARCH_API_KEY")
            .map_err(|_| anyhow::anyhow!("未配置 SEARCH_API_KEY"))?;
        let cx = std::env::var("SEARCH_ENGINE_ID")
            .or_else(|_| std::env::var("GOOGLE_CSE_ID"))
            .map_err(|_| anyhow::anyhow!("未配置 SEARCH_ENGINE_ID"))?;

        let client = reqwest::Client::new();
        let resp = client.get("https://www.googleapis.com/customsearch/v1")
            .query(&[
                ("key", api_key.as_str()),
                ("cx", cx.as_str()),
                ("q", query),
                ("num", "10"),
            ])
            .timeout(std::time::Duration::from_secs(15))
            .send()
            .await?;

        if !resp.status().is_success() {
            anyhow::bail!("Google API 返回 {}", resp.status());
        }

        let body: Value = resp.json().await?;
        let items = body["items"].as_array()
            .ok_or_else(|| anyhow::anyhow!("无搜索结果"))?;

        Self::format_results(items, allowed, blocked)
    }

    /// 格式化搜索结果
    #[allow(dead_code)]
    fn format_results(
        items: &[Value],
        allowed: &[&str],
        blocked: &[&str],
    ) -> anyhow::Result<String> {
        let mut output = String::new();
        let mut count = 0;

        for item in items {
            if count >= 10 { break; }

            let url = item["link"].as_str()
                .or_else(|| item["url"].as_str())
                .unwrap_or("");
            let title = item["title"].as_str().unwrap_or("");
            let snippet = item["snippet"].as_str()
                .or_else(|| item["content"].as_str())
                .unwrap_or("");

            // 域名过滤
            if !allowed.is_empty() && !allowed.iter().any(|d| url.contains(d)) {
                continue;
            }
            if blocked.iter().any(|d| url.contains(d)) {
                continue;
            }

            output.push_str(&format!("### {}\n{}\n{}\n\n", title, snippet, url));
            count += 1;
        }

        if output.is_empty() {
            output = "没有匹配的搜索结果。".to_string();
        }

        Ok(output)
    }

    /// 降级搜索：提示用户配置搜索后端
    fn search_fallback(&self, query: &str) -> anyhow::Result<String> {
        anyhow::bail!(
            "未配置搜索后端。请设置环境变量：\n\
             - SEARXNG_URL=http://localhost:8080 （推荐，SearXNG 自托管）\n\
             - SEARCH_API_KEY + SEARCH_ENGINE_ID （Google Custom Search）\n\
             查询: {}",
            query
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tool_properties() {
        let tool = WebSearchTool;
        assert_eq!(tool.name(), "WebSearch");
        assert!(tool.is_read_only(&json!({})));
        assert!(tool.is_concurrency_safe(&json!({})));
    }

    #[test]
    fn test_input_schema() {
        let tool = WebSearchTool;
        let schema = tool.input_schema();
        let required = schema["required"].as_array().unwrap();
        assert_eq!(required.len(), 1);
        assert_eq!(required[0], "query");

        let props = schema["properties"].as_object().unwrap();
        assert!(props.contains_key("query"));
        assert!(props.contains_key("allowed_domains"));
        assert!(props.contains_key("blocked_domains"));
    }

    #[test]
    fn test_format_results_basic() {
        let items = vec![
            json!({
                "title": "Rust Programming",
                "link": "https://rust-lang.org",
                "snippet": "A language for reliability."
            }),
            json!({
                "title": "Rust Book",
                "link": "https://doc.rust-lang.org/book/",
                "snippet": "The Rust Programming Language."
            }),
        ];

        let result = WebSearchTool::format_results(&items, &[], &[]).unwrap();
        assert!(result.contains("Rust Programming"));
        assert!(result.contains("rust-lang.org"));
        assert!(result.contains("Rust Book"));
    }

    #[test]
    fn test_format_results_allowed_domains() {
        let items = vec![
            json!({
                "title": "Allowed",
                "link": "https://example.com/page",
                "snippet": "Allowed content"
            }),
            json!({
                "title": "Blocked",
                "link": "https://other.com/page",
                "snippet": "Other content"
            }),
        ];

        let result = WebSearchTool::format_results(&items, &["example.com"], &[]).unwrap();
        assert!(result.contains("Allowed"));
        assert!(!result.contains("Blocked"));
    }

    #[test]
    fn test_format_results_blocked_domains() {
        let items = vec![
            json!({
                "title": "Good",
                "link": "https://good.com/page",
                "snippet": "Good content"
            }),
            json!({
                "title": "Bad",
                "link": "https://spam.com/page",
                "snippet": "Spam content"
            }),
        ];

        let result = WebSearchTool::format_results(&items, &[], &["spam.com"]).unwrap();
        assert!(result.contains("Good"));
        assert!(!result.contains("Bad"));
    }

    #[test]
    fn test_format_results_empty() {
        let result = WebSearchTool::format_results(&[], &[], &[]).unwrap();
        assert!(result.contains("没有匹配"));
    }

    #[test]
    fn test_format_results_max_10() {
        let items: Vec<Value> = (0..20).map(|i| {
            json!({
                "title": format!("Result {}", i),
                "link": format!("https://example.com/{}", i),
                "snippet": format!("Content {}", i)
            })
        }).collect();

        let result = WebSearchTool::format_results(&items, &[], &[]).unwrap();
        // 应该最多包含 10 个结果
        let count = result.matches("###").count();
        assert_eq!(count, 10);
    }
}
