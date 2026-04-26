//! ToolSearchTool — search available tools by name or description
//!
//! Provides fuzzy search over the tool registry to help the agent
//! discover tools relevant to a task.

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::agent::context::ToolUseContext;
use crate::tools::r#trait::Tool;
use crate::tools::result::ToolResult;

/// Search available tools by name, description, or search hints.
///
/// Performs case-insensitive substring matching against tool names,
/// descriptions, and search hints.
pub struct ToolSearchTool;

impl ToolSearchTool {
    /// Score how well a tool matches the query. Higher is better. 0 means no match.
    fn match_score(query_lower: &str, name: &str, description: &str, hint: Option<&str>) -> u32 {
        let name_lower = name.to_lowercase();
        let desc_lower = description.to_lowercase();

        let mut score = 0u32;

        // Exact name match
        if name_lower == query_lower {
            score += 100;
        } else if name_lower.contains(query_lower) {
            score += 50;
        }

        // Description match
        if desc_lower.contains(query_lower) {
            score += 20;
        }

        // Search hint match
        if let Some(h) = hint {
            let hint_lower = h.to_lowercase();
            if hint_lower.contains(query_lower) {
                score += 30;
            }
            // Also check individual words in query against hint words
            for word in query_lower.split_whitespace() {
                if hint_lower.contains(word) {
                    score += 10;
                }
            }
        }

        // Check individual query words against name and description
        for word in query_lower.split_whitespace() {
            if name_lower.contains(word) {
                score += 15;
            }
            if desc_lower.contains(word) {
                score += 5;
            }
        }

        score
    }
}

#[async_trait]
impl Tool for ToolSearchTool {
    fn name(&self) -> &str { "ToolSearch" }

    fn aliases(&self) -> Vec<&str> { vec!["ToolSearchTool", "SearchTools"] }

    fn description(&self) -> &str {
        "Search available tools by name or description to discover relevant capabilities."
    }

    fn prompt(&self) -> String {
        r#"Search for available tools by name or description.

Parameters:
- query (required): Search query to match against tool names, descriptions, and hints
- category (optional): Filter by category (not yet implemented)

Returns a list of matching tools with their names and descriptions, sorted by relevance."#.to_string()
    }

    fn search_hint(&self) -> Option<&str> {
        Some("tool search find discover list capabilities help")
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "Search query to match against tool names and descriptions"
                },
                "category": {
                    "type": "string",
                    "description": "Optional category filter (not yet implemented)"
                }
            },
            "required": ["query"]
        })
    }

    fn is_read_only(&self, _input: &Value) -> bool { true }
    fn is_concurrency_safe(&self, _input: &Value) -> bool { true }

    async fn call(&self, input: Value, _context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let query = input["query"].as_str()
            .ok_or_else(|| anyhow::anyhow!("Missing 'query'"))?;

        if query.trim().is_empty() {
            return Ok(ToolResult::error("Query must not be empty."));
        }

        let query_lower = query.to_lowercase();

        // Build a list of all known tools with their info
        // In a real implementation this would query the registry;
        // here we use a static list of built-in tools.
        let known_tools: Vec<(&str, &str, Option<&str>)> = vec![
            ("Read", "Read file contents", Some("file read cat")),
            ("Edit", "Edit file contents with replacements", Some("file edit modify")),
            ("Write", "Write file contents", Some("file write create")),
            ("Bash", "Execute shell commands", Some("shell terminal command")),
            ("Glob", "Find files by pattern", Some("file search pattern glob")),
            ("Grep", "Search file contents with regex", Some("search regex content")),
            ("Agent", "Delegate tasks to sub-agents", Some("agent delegate")),
            ("AskUserQuestion", "Ask the user a question", Some("user input question")),
            ("WebSearch", "Search the web", Some("web search internet")),
            ("WebFetch", "Fetch a web page", Some("web fetch url http")),
            ("NotebookEdit", "Edit Jupyter notebooks", Some("jupyter notebook ipynb")),
            ("Lsp", "Language Server Protocol integration", Some("lsp language server hover definition")),
            ("Config", "Read/write configuration", Some("config settings preferences")),
            ("Brief", "Toggle brief output mode", Some("brief concise verbose")),
            ("Memory", "Read/write agent memory", Some("memory store recall")),
            ("Sleep", "Pause execution", Some("sleep wait pause delay")),
            ("McpTool", "Execute MCP tool", Some("mcp model context protocol")),
            ("ToolSearch", "Search available tools", Some("tool search find discover")),
        ];

        let mut matches: Vec<(&str, &str, u32)> = known_tools
            .iter()
            .filter_map(|(name, desc, hint)| {
                let score = Self::match_score(&query_lower, name, desc, *hint);
                if score > 0 {
                    Some((*name, *desc, score))
                } else {
                    None
                }
            })
            .collect();

        matches.sort_by(|a, b| b.2.cmp(&a.2));

        if matches.is_empty() {
            return Ok(ToolResult::success(format!(
                "No tools found matching '{}'.", query
            )));
        }

        let mut output = format!("Found {} tool(s) matching '{}':\n\n", matches.len(), query);
        for (name, desc, score) in &matches {
            output.push_str(&format!("  {} (score: {}) - {}\n", name, score, desc));
        }

        Ok(ToolResult::success(output))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tool_properties() {
        let tool = ToolSearchTool;
        assert_eq!(tool.name(), "ToolSearch");
        assert!(tool.aliases().contains(&"SearchTools"));
        assert!(tool.is_read_only(&json!({})));
        assert!(tool.is_concurrency_safe(&json!({})));
    }

    #[test]
    fn test_input_schema() {
        let tool = ToolSearchTool;
        let schema = tool.input_schema();
        let required = schema["required"].as_array().unwrap();
        assert!(required.contains(&json!("query")));
    }

    #[test]
    fn test_match_score_exact_name() {
        let score = ToolSearchTool::match_score("bash", "Bash", "Execute shell", Some("shell"));
        assert!(score > 0);
        // Exact name match should score high
        assert!(score >= 50);
    }

    #[test]
    fn test_match_score_no_match() {
        let score = ToolSearchTool::match_score("zzzzz", "Bash", "Execute shell", Some("shell"));
        assert_eq!(score, 0);
    }

    #[tokio::test]
    async fn test_search_file_tools() {
        let tool = ToolSearchTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(json!({"query": "file"}), &ctx).await.unwrap();
        assert!(!result.is_error);
        let output = result.to_content_string();
        assert!(output.contains("Read") || output.contains("Edit") || output.contains("Write"));
    }

    #[tokio::test]
    async fn test_search_no_results() {
        let tool = ToolSearchTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(json!({"query": "xyznonexistent"}), &ctx).await.unwrap();
        assert!(!result.is_error);
        assert!(result.to_content_string().contains("No tools found"));
    }

    #[tokio::test]
    async fn test_search_empty_query() {
        let tool = ToolSearchTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(json!({"query": "  "}), &ctx).await.unwrap();
        assert!(result.is_error);
    }

    #[tokio::test]
    async fn test_search_missing_query() {
        let tool = ToolSearchTool;
        let ctx = crate::agent::context::ToolUseContext::mock();
        let result = tool.call(json!({}), &ctx).await;
        assert!(result.is_err());
    }
}
