use async_trait::async_trait;
use serde_json::{json, Value};

use crate::agent::context::ToolUseContext;
use crate::tools::r#trait::Tool;
use crate::tools::result::ToolResult;

/// 网页内容获取工具
///
/// 抓取 URL 内容并转换为 Markdown 格式的可读文本。
pub struct WebFetchTool;

#[async_trait]
impl Tool for WebFetchTool {
    fn name(&self) -> &str { "WebFetch" }

    fn description(&self) -> &str {
        "获取指定 URL 的网页内容，自动将 HTML 转换为 Markdown 格式。"
    }

    fn prompt(&self) -> String {
        r#"Fetches a URL and returns the content as markdown.

Usage:
- HTTP method defaults to GET
- For HTML pages, content is automatically converted to readable markdown
- Use this to read documentation, blog posts, or any web page content
- For API endpoints, raw JSON/text response is returned
- Content is truncated if too large to fit in context"#.to_string()
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "url": {
                    "type": "string",
                    "description": "要获取的 URL"
                },
                "headers": {
                    "type": "object",
                    "description": "自定义请求头"
                },
                "max_length": {
                    "type": "integer",
                    "description": "最大返回长度（字符数，默认 50000）"
                }
            },
            "required": ["url"]
        })
    }

    fn is_read_only(&self, _input: &Value) -> bool { true }
    fn is_concurrency_safe(&self, _input: &Value) -> bool { true }

    async fn call(&self, input: Value, _context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let url = input["url"].as_str()
            .ok_or_else(|| anyhow::anyhow!("缺少 'url'"))?;
        let max_length = input["max_length"].as_u64().unwrap_or(50_000) as usize;

        // URL 安全检查
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return Ok(ToolResult::error("URL 必须以 http:// 或 https:// 开头"));
        }

        // 禁止访问内网地址
        if Self::is_internal_url(url) {
            return Ok(ToolResult::error("不允许访问内网地址"));
        }

        let client = reqwest::Client::builder()
            .user_agent("SmartCode/0.1 (AI Assistant)")
            .timeout(std::time::Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::limited(5))
            .build()?;

        let mut req = client.get(url);

        // 添加自定义请求头
        if let Some(headers) = input["headers"].as_object() {
            for (key, val) in headers {
                if let Some(v) = val.as_str() {
                    req = req.header(key.as_str(), v);
                }
            }
        }

        let resp = req.send().await
            .map_err(|e| anyhow::anyhow!("请求失败: {}", e))?;

        let status = resp.status();
        let content_type = resp.headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();

        if !status.is_success() {
            return Ok(ToolResult::error(format!("HTTP {} {}", status.as_u16(), status.canonical_reason().unwrap_or(""))));
        }

        let body = resp.text().await?;

        // 根据 content-type 处理
        let text = if content_type.contains("text/html") {
            Self::html_to_markdown(&body)
        } else {
            body
        };

        // 截断
        let result = if text.len() > max_length {
            format!("{}...\n\n[内容已截断，原始长度: {} 字符]", &text[..max_length], text.len())
        } else {
            text
        };

        Ok(ToolResult::success(result))
    }
}

impl WebFetchTool {
    /// HTML → Markdown 转换
    ///
    /// 支持：标题、段落、链接、粗体/斜体、代码块、列表、表格、
    /// 引用块。自动移除 script/style/nav/footer。
    pub fn html_to_markdown(html: &str) -> String {
        let mut converter = HtmlToMarkdown::new();
        converter.convert(html)
    }

    /// 检查是否为内网地址
    fn is_internal_url(url: &str) -> bool {
        let internal_patterns = [
            "://localhost", "://127.", "://10.",
            "://172.16.", "://172.17.", "://172.18.", "://172.19.",
            "://172.20.", "://172.21.", "://172.22.", "://172.23.",
            "://172.24.", "://172.25.", "://172.26.", "://172.27.",
            "://172.28.", "://172.29.", "://172.30.", "://172.31.",
            "://192.168.", "://0.", "://[::1]",
        ];
        internal_patterns.iter().any(|p| url.contains(p))
    }

    /// 判断 content-type 是否为二进制内容
    #[allow(dead_code)]
    fn is_binary_content(content_type: &str) -> bool {
        let binary_types = [
            "image/", "audio/", "video/", "application/octet-stream",
            "application/zip", "application/gzip", "application/pdf",
            "application/x-tar",
        ];
        binary_types.iter().any(|t| content_type.starts_with(t))
    }
}

/// 状态机式 HTML → Markdown 转换器
struct HtmlToMarkdown {
    output: String,
    /// 当前是否在不可见元素内部
    invisible_depth: u32,
    /// 当前是否在 <pre>/<code> 内部
    pre_depth: u32,
    /// 当前是否在 <a> 标签内部
    in_link: bool,
    link_href: String,
    link_text: String,
    /// 列表嵌套级别栈（true=有序, false=无序）
    list_stack: Vec<(bool, u32)>, // (ordered, item_counter)
    /// 当前行是否为空
    last_was_newline: bool,
    /// 粗体/斜体状态
    in_bold: bool,
    in_italic: bool,
    /// 代码语言（从 class 属性提取）
    #[allow(dead_code)]
    code_lang: String,
    /// 在 <pre> 内，不处理空白压缩
    in_pre_block: bool,
}

impl HtmlToMarkdown {
    fn new() -> Self {
        Self {
            output: String::new(),
            invisible_depth: 0,
            pre_depth: 0,
            in_link: false,
            link_href: String::new(),
            link_text: String::new(),
            list_stack: Vec::new(),
            last_was_newline: true,
            in_bold: false,
            in_italic: false,
            code_lang: String::new(),
            in_pre_block: false,
        }
    }

    fn convert(&mut self, html: &str) -> String {
        let mut chars = html.chars().peekable();
        let mut text_buf = String::new();

        while let Some(&c) = chars.peek() {
            if c == '<' {
                // 先刷新文本缓冲区
                if !text_buf.is_empty() {
                    self.handle_text(&text_buf);
                    text_buf.clear();
                }
                // 读取整个标签
                let tag = Self::read_tag(&mut chars);
                self.handle_tag(&tag);
            } else {
                chars.next();
                text_buf.push(c);
            }
        }

        // 刷新剩余文本
        if !text_buf.is_empty() {
            self.handle_text(&text_buf);
        }

        self.cleanup()
    }

    /// 读取完整的 HTML 标签（包括属性）
    fn read_tag(chars: &mut std::iter::Peekable<std::str::Chars>) -> String {
        let mut tag = String::new();
        // 消费 '<'
        chars.next();
        tag.push('<');

        let mut in_quote = false;
        let mut quote_char = '"';

        while let Some(&c) = chars.peek() {
            chars.next();
            tag.push(c);
            if !in_quote {
                if c == '"' || c == '\'' {
                    in_quote = true;
                    quote_char = c;
                } else if c == '>' {
                    break;
                }
            } else if c == quote_char {
                in_quote = false;
            }
        }

        tag
    }

    /// 处理一个 HTML 标签
    fn handle_tag(&mut self, tag: &str) {
        let lower = tag.to_lowercase();
        let tag_name = Self::extract_tag_name(&lower);
        let is_closing = lower.starts_with("</");

        // 不可见元素
        match tag_name.as_str() {
            "script" | "style" | "nav" | "footer" | "noscript" | "svg" | "head" => {
                if is_closing {
                    self.invisible_depth = self.invisible_depth.saturating_sub(1);
                } else if !lower.ends_with("/>") {
                    self.invisible_depth += 1;
                }
                return;
            }
            _ => {}
        }

        if self.invisible_depth > 0 {
            return;
        }

        match tag_name.as_str() {
            // 标题
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                if is_closing {
                    self.push_str("\n\n");
                } else {
                    self.ensure_double_newline();
                    let level = tag_name[1..].parse::<usize>().unwrap_or(1);
                    self.push_str(&"#".repeat(level));
                    self.push_str(" ");
                }
            }

            // 段落
            "p" => {
                if is_closing {
                    self.push_str("\n\n");
                } else {
                    self.ensure_double_newline();
                }
            }

            // 换行
            "br" => {
                self.push_str("\n");
            }

            // 分隔线
            "hr" => {
                self.ensure_double_newline();
                self.push_str("---\n\n");
            }

            // 粗体
            "b" | "strong" => {
                if is_closing {
                    if self.in_bold {
                        self.push_str("**");
                        self.in_bold = false;
                    }
                } else {
                    self.push_str("**");
                    self.in_bold = true;
                }
            }

            // 斜体
            "i" | "em" => {
                if is_closing {
                    if self.in_italic {
                        self.push_str("*");
                        self.in_italic = false;
                    }
                } else {
                    self.push_str("*");
                    self.in_italic = true;
                }
            }

            // 内联代码
            "code" => {
                if self.pre_depth == 0 && !self.in_pre_block {
                    // 真正的内联代码
                    self.push_str("`");
                } else if !is_closing && self.in_pre_block {
                    // <pre><code class="language-rust"> → 提取语言并补写 ```lang
                    let lang = Self::extract_language(tag);
                    if !lang.is_empty() {
                        // 回溯：替换最后的 "```\n" 为 "```lang\n"
                        if self.output.ends_with("```\n") {
                            let len = self.output.len();
                            self.output.truncate(len - 4); // 去掉 "```\n"
                            self.output.push_str("```");
                            self.output.push_str(&lang);
                            self.output.push('\n');
                        }
                    }
                }
                // closing </code> inside <pre> — do nothing
            }

            // 预格式化块
            "pre" => {
                if is_closing {
                    self.pre_depth = self.pre_depth.saturating_sub(1);
                    if self.pre_depth == 0 {
                        self.in_pre_block = false;
                        self.push_str("\n```\n\n");
                    }
                } else {
                    self.pre_depth += 1;
                    self.in_pre_block = true;
                    self.ensure_double_newline();
                    self.push_str("```\n");
                }
            }

            // 链接
            "a" => {
                if is_closing {
                    if self.in_link {
                        let text = self.link_text.clone();
                        let href = self.link_href.clone();
                        self.in_link = false;
                        self.link_text.clear();
                        self.link_href.clear();
                        if !href.is_empty() && !href.starts_with('#') && !href.starts_with("javascript:") {
                            self.push_str(&format!("[{}]({})", text.trim(), href));
                        } else {
                            self.push_str(text.trim());
                        }
                    }
                } else {
                    self.in_link = true;
                    self.link_href = Self::extract_attr(tag, "href");
                    self.link_text.clear();
                }
            }

            // 图片
            "img" => {
                let alt = Self::extract_attr(tag, "alt");
                let src = Self::extract_attr(tag, "src");
                if !src.is_empty() {
                    let alt_text = if alt.is_empty() { "image" } else { &alt };
                    self.push_str(&format!("![{}]({})", alt_text, src));
                }
            }

            // 无序列表
            "ul" => {
                if is_closing {
                    self.list_stack.pop();
                    if self.list_stack.is_empty() {
                        self.push_str("\n");
                    }
                } else {
                    self.ensure_newline();
                    self.list_stack.push((false, 0));
                }
            }

            // 有序列表
            "ol" => {
                if is_closing {
                    self.list_stack.pop();
                    if self.list_stack.is_empty() {
                        self.push_str("\n");
                    }
                } else {
                    self.ensure_newline();
                    self.list_stack.push((true, 0));
                }
            }

            // 列表项
            "li" => {
                if !is_closing {
                    self.ensure_newline();
                    let indent = "  ".repeat(self.list_stack.len().saturating_sub(1));
                    let prefix = if let Some((ordered, counter)) = self.list_stack.last_mut() {
                        if *ordered {
                            *counter += 1;
                            format!("{}{}. ", indent, counter)
                        } else {
                            format!("{}- ", indent)
                        }
                    } else {
                        "- ".to_string()
                    };
                    self.push_str(&prefix);
                }
            }

            // 块引用
            "blockquote" => {
                if is_closing {
                    self.push_str("\n\n");
                } else {
                    self.ensure_double_newline();
                    self.push_str("> ");
                }
            }

            // 表格相关
            "table" => {
                if is_closing {
                    self.push_str("\n");
                } else {
                    self.ensure_double_newline();
                }
            }
            "tr" => {
                if is_closing {
                    self.push_str(" |\n");
                } else {
                    self.push_str("| ");
                }
            }
            "th" | "td" => {
                if is_closing {
                    self.push_str(" ");
                }
            }
            "thead" => {
                if is_closing {
                    // 在 thead 结束后添加分隔行
                    self.push_str("| --- |\n");
                }
            }

            // div 等块元素
            "div" | "section" | "article" | "main" | "aside" | "header" => {
                if is_closing {
                    self.ensure_newline();
                } else {
                    self.ensure_newline();
                }
            }

            _ => {}
        }
    }

    /// 处理文本节点
    fn handle_text(&mut self, text: &str) {
        if self.invisible_depth > 0 {
            return;
        }

        // 解码 HTML 实体
        let decoded = Self::decode_entities(text);

        if self.in_link {
            self.link_text.push_str(&decoded);
            return;
        }

        if self.in_pre_block {
            // <pre> 内保留原始格式
            self.output.push_str(&decoded);
            self.last_was_newline = decoded.ends_with('\n');
            return;
        }

        // 常规文本：压缩空白
        let mut last_was_space = self.output.ends_with(' ') || self.output.ends_with('\n');
        for c in decoded.chars() {
            if c.is_whitespace() {
                if !last_was_space {
                    self.output.push(' ');
                    last_was_space = true;
                }
            } else {
                self.output.push(c);
                last_was_space = false;
            }
        }
        self.last_was_newline = self.output.ends_with('\n');
    }

    fn push_str(&mut self, s: &str) {
        self.output.push_str(s);
        self.last_was_newline = s.ends_with('\n');
    }

    fn ensure_newline(&mut self) {
        if !self.last_was_newline && !self.output.is_empty() {
            self.output.push('\n');
            self.last_was_newline = true;
        }
    }

    fn ensure_double_newline(&mut self) {
        if self.output.is_empty() {
            return;
        }
        if !self.output.ends_with("\n\n") {
            if self.output.ends_with('\n') {
                self.output.push('\n');
            } else {
                self.output.push_str("\n\n");
            }
            self.last_was_newline = true;
        }
    }

    /// 从标签中提取标签名
    fn extract_tag_name(lower_tag: &str) -> String {
        let inner = lower_tag.trim_start_matches("</").trim_start_matches('<');
        let end = inner.find(|c: char| c.is_whitespace() || c == '>' || c == '/').unwrap_or(inner.len());
        inner[..end].to_string()
    }

    /// 从标签中提取属性值
    fn extract_attr(tag: &str, attr_name: &str) -> String {
        let lower = tag.to_lowercase();
        let pattern = format!("{}=", attr_name);
        if let Some(pos) = lower.find(&pattern) {
            let after = &tag[pos + pattern.len()..];
            let after = after.trim_start();
            if after.starts_with('"') {
                let rest = &after[1..];
                if let Some(end) = rest.find('"') {
                    return rest[..end].to_string();
                }
            } else if after.starts_with('\'') {
                let rest = &after[1..];
                if let Some(end) = rest.find('\'') {
                    return rest[..end].to_string();
                }
            } else {
                // 无引号属性值
                let end = after.find(|c: char| c.is_whitespace() || c == '>').unwrap_or(after.len());
                return after[..end].to_string();
            }
        }
        String::new()
    }

    /// 从 class 属性中提取代码语言
    fn extract_language(tag: &str) -> String {
        let class_val = Self::extract_attr(tag, "class");
        // 常见模式: "language-rust", "lang-python", "highlight-source-js"
        for part in class_val.split_whitespace() {
            if let Some(lang) = part.strip_prefix("language-") {
                return lang.to_string();
            }
            if let Some(lang) = part.strip_prefix("lang-") {
                return lang.to_string();
            }
        }
        String::new()
    }

    /// 解码 HTML 实体
    fn decode_entities(text: &str) -> String {
        text.replace("&amp;", "&")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&#39;", "'")
            .replace("&apos;", "'")
            .replace("&nbsp;", " ")
            .replace("&#x27;", "'")
            .replace("&#x2F;", "/")
            .replace("&mdash;", "—")
            .replace("&ndash;", "–")
            .replace("&hellip;", "…")
            .replace("&laquo;", "«")
            .replace("&raquo;", "»")
            .replace("&copy;", "©")
            .replace("&reg;", "®")
            .replace("&trade;", "™")
    }

    /// 清理最终输出
    fn cleanup(&self) -> String {
        let mut result = String::new();
        let mut prev_blank = false;

        for line in self.output.lines() {
            let trimmed = line.trim_end();
            if trimmed.is_empty() {
                if !prev_blank {
                    result.push('\n');
                    prev_blank = true;
                }
            } else {
                result.push_str(trimmed);
                result.push('\n');
                prev_blank = false;
            }
        }

        result.trim().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_html_to_markdown_headings() {
        let html = "<h1>Title</h1><h2>Subtitle</h2><h3>Section</h3>";
        let md = WebFetchTool::html_to_markdown(html);
        assert!(md.contains("# Title"));
        assert!(md.contains("## Subtitle"));
        assert!(md.contains("### Section"));
    }

    #[test]
    fn test_html_to_markdown_bold_italic() {
        let html = "<p>This is <b>bold</b> and <em>italic</em> text.</p>";
        let md = WebFetchTool::html_to_markdown(html);
        assert!(md.contains("**bold**"));
        assert!(md.contains("*italic*"));
    }

    #[test]
    fn test_html_to_markdown_links() {
        let html = "<p>Visit <a href=\"https://example.com\">Example</a> site.</p>";
        let md = WebFetchTool::html_to_markdown(html);
        assert!(md.contains("[Example](https://example.com)"));
    }

    #[test]
    fn test_html_to_markdown_unordered_list() {
        let html = "<ul><li>Apple</li><li>Banana</li><li>Cherry</li></ul>";
        let md = WebFetchTool::html_to_markdown(html);
        assert!(md.contains("- Apple"));
        assert!(md.contains("- Banana"));
        assert!(md.contains("- Cherry"));
    }

    #[test]
    fn test_html_to_markdown_ordered_list() {
        let html = "<ol><li>First</li><li>Second</li><li>Third</li></ol>";
        let md = WebFetchTool::html_to_markdown(html);
        assert!(md.contains("1. First"));
        assert!(md.contains("2. Second"));
        assert!(md.contains("3. Third"));
    }

    #[test]
    fn test_html_to_markdown_code_block() {
        let html = "<pre><code class=\"language-rust\">fn main() {\n    println!(\"hello\");\n}</code></pre>";
        let md = WebFetchTool::html_to_markdown(html);
        assert!(md.contains("```rust"));
        assert!(md.contains("fn main()"));
        assert!(md.contains("```"));
    }

    #[test]
    fn test_html_to_markdown_inline_code() {
        let html = "<p>Use <code>cargo build</code> to compile.</p>";
        let md = WebFetchTool::html_to_markdown(html);
        assert!(md.contains("`cargo build`"));
    }

    #[test]
    fn test_html_to_markdown_strips_script() {
        let html = "<html><script>var x = 1;</script><p>visible</p></html>";
        let md = WebFetchTool::html_to_markdown(html);
        assert!(md.contains("visible"));
        assert!(!md.contains("var x"));
    }

    #[test]
    fn test_html_to_markdown_strips_style() {
        let html = "<html><style>.foo { color: red; }</style><p>content</p></html>";
        let md = WebFetchTool::html_to_markdown(html);
        assert!(md.contains("content"));
        assert!(!md.contains("color"));
    }

    #[test]
    fn test_html_to_markdown_entities() {
        let html = "Tom &amp; Jerry &lt;3 &quot;friends&quot;";
        let md = WebFetchTool::html_to_markdown(html);
        assert!(md.contains("Tom & Jerry"));
        assert!(md.contains("<3"));
        assert!(md.contains("\"friends\""));
    }

    #[test]
    fn test_html_to_markdown_blockquote() {
        let html = "<blockquote>Famous quote here</blockquote>";
        let md = WebFetchTool::html_to_markdown(html);
        assert!(md.contains("> Famous quote here"));
    }

    #[test]
    fn test_html_to_markdown_image() {
        let html = "<img src=\"https://example.com/img.png\" alt=\"Logo\">";
        let md = WebFetchTool::html_to_markdown(html);
        assert!(md.contains("![Logo](https://example.com/img.png)"));
    }

    #[test]
    fn test_html_to_markdown_hr() {
        let html = "<p>Before</p><hr><p>After</p>";
        let md = WebFetchTool::html_to_markdown(html);
        assert!(md.contains("---"));
    }

    #[test]
    fn test_html_to_markdown_strips_nav_footer() {
        let html = "<nav>Navigation</nav><p>Main content</p><footer>Footer</footer>";
        let md = WebFetchTool::html_to_markdown(html);
        assert!(md.contains("Main content"));
        assert!(!md.contains("Navigation"));
        assert!(!md.contains("Footer"));
    }

    #[test]
    fn test_html_to_markdown_whitespace_collapse() {
        let html = "hello    world\n\n\n\nfoo";
        let md = WebFetchTool::html_to_markdown(html);
        assert!(!md.contains("    "));
    }

    #[test]
    fn test_is_internal_url() {
        assert!(WebFetchTool::is_internal_url("http://localhost:3000/api"));
        assert!(WebFetchTool::is_internal_url("http://127.0.0.1/test"));
        assert!(WebFetchTool::is_internal_url("http://192.168.1.1/admin"));
        assert!(WebFetchTool::is_internal_url("http://10.0.0.1/"));
        assert!(WebFetchTool::is_internal_url("http://[::1]/"));

        assert!(!WebFetchTool::is_internal_url("https://example.com"));
        assert!(!WebFetchTool::is_internal_url("https://google.com/search"));
    }

    #[test]
    fn test_is_binary_content() {
        assert!(WebFetchTool::is_binary_content("image/png"));
        assert!(WebFetchTool::is_binary_content("application/pdf"));
        assert!(WebFetchTool::is_binary_content("application/zip"));
        assert!(!WebFetchTool::is_binary_content("text/html"));
        assert!(!WebFetchTool::is_binary_content("application/json"));
    }

    #[test]
    fn test_input_schema() {
        let tool = WebFetchTool;
        let schema = tool.input_schema();
        let required = schema["required"].as_array().unwrap();
        assert_eq!(required.len(), 1);
        assert_eq!(required[0], "url");
    }

    #[test]
    fn test_tool_properties() {
        let tool = WebFetchTool;
        assert_eq!(tool.name(), "WebFetch");
        assert!(tool.is_read_only(&json!({})));
        assert!(tool.is_concurrency_safe(&json!({})));
    }

    #[test]
    fn test_extract_attr() {
        assert_eq!(
            HtmlToMarkdown::extract_attr("<a href=\"https://example.com\">", "href"),
            "https://example.com"
        );
        assert_eq!(
            HtmlToMarkdown::extract_attr("<a href='test.html'>", "href"),
            "test.html"
        );
        assert_eq!(
            HtmlToMarkdown::extract_attr("<img src=logo.png>", "src"),
            "logo.png"
        );
    }

    #[test]
    fn test_extract_language() {
        assert_eq!(
            HtmlToMarkdown::extract_language("<code class=\"language-rust\">"),
            "rust"
        );
        assert_eq!(
            HtmlToMarkdown::extract_language("<code class=\"lang-python\">"),
            "python"
        );
        assert_eq!(
            HtmlToMarkdown::extract_language("<code class=\"other\">"),
            ""
        );
    }

    #[test]
    fn test_extract_tag_name() {
        assert_eq!(HtmlToMarkdown::extract_tag_name("<div>"), "div");
        assert_eq!(HtmlToMarkdown::extract_tag_name("</div>"), "div");
        assert_eq!(HtmlToMarkdown::extract_tag_name("<a href=\"x\">"), "a");
        assert_eq!(HtmlToMarkdown::extract_tag_name("<br/>"), "br");
        assert_eq!(HtmlToMarkdown::extract_tag_name("<img src=\"x\">"), "img");
    }

    #[test]
    fn test_decode_entities() {
        assert_eq!(HtmlToMarkdown::decode_entities("&amp;"), "&");
        assert_eq!(HtmlToMarkdown::decode_entities("&lt;"), "<");
        assert_eq!(HtmlToMarkdown::decode_entities("&gt;"), ">");
        assert_eq!(HtmlToMarkdown::decode_entities("&mdash;"), "—");
        assert_eq!(HtmlToMarkdown::decode_entities("&copy;"), "©");
    }

    #[test]
    fn test_nested_list() {
        let html = "<ul><li>A<ul><li>A.1</li><li>A.2</li></ul></li><li>B</li></ul>";
        let md = WebFetchTool::html_to_markdown(html);
        assert!(md.contains("- A"));
        assert!(md.contains("  - A.1"));
        assert!(md.contains("  - A.2"));
        assert!(md.contains("- B"));
    }

    #[test]
    fn test_skip_javascript_links() {
        let html = "<a href=\"javascript:void(0)\">Click</a>";
        let md = WebFetchTool::html_to_markdown(html);
        assert!(md.contains("Click"));
        assert!(!md.contains("javascript"));
    }

    #[test]
    fn test_complex_page() {
        let html = r#"
        <html>
        <head><title>Test</title></head>
        <body>
            <nav><a href="/">Home</a></nav>
            <h1>Welcome</h1>
            <p>This is a <strong>test</strong> page with <a href="https://example.com">links</a>.</p>
            <pre><code class="language-python">print("hello")</code></pre>
            <ul>
                <li>Item 1</li>
                <li>Item 2</li>
            </ul>
            <footer>Copyright 2024</footer>
        </body>
        </html>
        "#;
        let md = WebFetchTool::html_to_markdown(html);
        assert!(md.contains("# Welcome"));
        assert!(md.contains("**test**"));
        assert!(md.contains("[links](https://example.com)"));
        assert!(md.contains("```python"));
        assert!(md.contains("- Item 1"));
        assert!(!md.contains("Home")); // nav should be stripped
        assert!(!md.contains("Copyright")); // footer should be stripped
    }
}
