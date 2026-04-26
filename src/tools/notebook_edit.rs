//! NotebookEditTool — Jupyter Notebook 单元格编辑
//!
//! 支持对 .ipynb 文件进行单元格级别的编辑操作，包括替换、插入、删除。
//! 处理 ipynb JSON 格式、cell_type (code/markdown)、输出保留和 cell ID。

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::fs;

use crate::agent::context::ToolUseContext;
use crate::tools::r#trait::Tool;
use crate::tools::result::ToolResult;

// ── Notebook Types ───────────────────────────────────────────────────

/// 编辑模式
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditMode {
    /// 替换指定单元格内容
    Replace,
    /// 在指定位置后插入新单元格
    Insert,
    /// 删除指定单元格
    Delete,
}

impl EditMode {
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "replace" => Some(Self::Replace),
            "insert" => Some(Self::Insert),
            "delete" => Some(Self::Delete),
            _ => None,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Replace => "replace",
            Self::Insert => "insert",
            Self::Delete => "delete",
        }
    }
}

/// 单元格类型
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CellType {
    Code,
    Markdown,
    Raw,
}

impl CellType {
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "code" => Some(Self::Code),
            "markdown" => Some(Self::Markdown),
            "raw" => Some(Self::Raw),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Code => "code",
            Self::Markdown => "markdown",
            Self::Raw => "raw",
        }
    }

    /// 从 notebook JSON cell 中检测类型
    pub fn from_cell(cell: &Value) -> Option<Self> {
        cell["cell_type"].as_str().and_then(Self::from_str)
    }
}

/// Notebook 元数据和基本信息
#[derive(Debug, Clone)]
pub struct NotebookInfo {
    pub nbformat: u64,
    pub nbformat_minor: u64,
    pub cell_count: usize,
    pub kernel_name: Option<String>,
    pub language: Option<String>,
}

impl NotebookInfo {
    /// 从 notebook JSON 中提取信息
    pub fn from_value(nb: &Value) -> Self {
        let nbformat = nb["nbformat"].as_u64().unwrap_or(4);
        let nbformat_minor = nb["nbformat_minor"].as_u64().unwrap_or(5);
        let cell_count = nb["cells"].as_array().map(|a| a.len()).unwrap_or(0);
        let kernel_name = nb["metadata"]["kernelspec"]["name"]
            .as_str()
            .map(String::from);
        let language = nb["metadata"]["kernelspec"]["language"]
            .as_str()
            .map(String::from);
        Self {
            nbformat,
            nbformat_minor,
            cell_count,
            kernel_name,
            language,
        }
    }
}

// ── Source Formatting ────────────────────────────────────────────────

/// 将源码字符串转换为 ipynb 格式的行数组。
/// ipynb 要求每行（除最后一行）末尾包含换行符。
pub fn source_to_lines(source: &str) -> Vec<Value> {
    if source.is_empty() {
        return vec![Value::String(String::new())];
    }
    let lines: Vec<&str> = source.split('\n').collect();
    lines
        .iter()
        .enumerate()
        .map(|(i, line)| {
            if i < lines.len() - 1 {
                Value::String(format!("{}\n", line))
            } else {
                Value::String(line.to_string())
            }
        })
        .collect()
}

/// 从 ipynb 行数组中提取源码字符串。
pub fn lines_to_source(lines: &Value) -> String {
    match lines.as_array() {
        Some(arr) => arr
            .iter()
            .filter_map(|v| v.as_str())
            .collect::<Vec<&str>>()
            .join(""),
        None => lines.as_str().unwrap_or("").to_string(),
    }
}

// ── Cell Operations ──────────────────────────────────────────────────

/// 在 notebook 中定位单元格索引。
/// 优先使用 cell_id，其次使用 cell_number，默认为 0。
pub fn locate_cell(cells: &[Value], input: &Value) -> Result<usize, String> {
    if let Some(cell_id) = input["cell_id"].as_str() {
        cells
            .iter()
            .position(|c| c["id"].as_str() == Some(cell_id))
            .ok_or_else(|| format!("未找到 cell_id: {}", cell_id))
    } else if let Some(num) = input["cell_number"].as_u64() {
        Ok(num as usize)
    } else {
        Ok(0)
    }
}

/// 创建一个新的空单元格。
pub fn create_new_cell(cell_type: CellType, source_lines: Vec<Value>) -> Value {
    match cell_type {
        CellType::Code => json!({
            "cell_type": "code",
            "source": source_lines,
            "metadata": {},
            "outputs": [],
            "execution_count": null,
        }),
        CellType::Markdown => json!({
            "cell_type": "markdown",
            "source": source_lines,
            "metadata": {},
        }),
        CellType::Raw => json!({
            "cell_type": "raw",
            "source": source_lines,
            "metadata": {},
        }),
    }
}

/// 替换单元格内容（就地修改）。
pub fn replace_cell(cell: &mut Value, source_lines: Vec<Value>, new_cell_type: Option<CellType>) {
    cell["source"] = Value::Array(source_lines);

    // 可选更新 cell_type
    if let Some(ct) = new_cell_type {
        cell["cell_type"] = Value::String(ct.as_str().to_string());
    }

    // 代码单元格：清除旧输出和执行计数
    if cell["cell_type"].as_str() == Some("code") {
        cell["outputs"] = Value::Array(Vec::new());
        cell["execution_count"] = Value::Null;
    }
}

/// 验证 notebook JSON 结构的基本合法性。
pub fn validate_notebook(nb: &Value) -> Result<(), String> {
    if !nb.is_object() {
        return Err("Notebook 不是 JSON 对象".to_string());
    }
    if nb.get("cells").is_none() {
        return Err("Notebook 缺少 cells 数组".to_string());
    }
    if !nb["cells"].is_array() {
        return Err("cells 不是数组".to_string());
    }
    let nbformat = nb["nbformat"].as_u64().unwrap_or(0);
    if nbformat < 3 || nbformat > 5 {
        return Err(format!("不支持的 nbformat 版本: {}", nbformat));
    }
    Ok(())
}

/// 获取单元格摘要（用于确认消息）。
pub fn cell_summary(cell: &Value, max_len: usize) -> String {
    let source = lines_to_source(&cell["source"]);
    let cell_type = cell["cell_type"].as_str().unwrap_or("unknown");
    let preview = if source.len() > max_len {
        format!("{}...", &source[..max_len])
    } else {
        source
    };
    format!("[{}] {}", cell_type, preview.replace('\n', "\\n"))
}

// ── Tool Implementation ──────────────────────────────────────────────

/// Jupyter Notebook 编辑工具
///
/// 支持对 .ipynb 文件进行单元格级别的编辑操作。
pub struct NotebookEditTool;

#[async_trait]
impl Tool for NotebookEditTool {
    fn name(&self) -> &str { "NotebookEdit" }

    fn description(&self) -> &str {
        "编辑 Jupyter Notebook (.ipynb) 的单元格内容。支持替换、插入和删除操作。"
    }

    fn prompt(&self) -> String {
        r#"Completely replaces the contents of a specific cell in a Jupyter notebook (.ipynb file) with new source.

- The notebook_path parameter must be an absolute path, not a relative path
- The cell_number is 0-indexed
- Use edit_mode=insert to add a new cell at the index specified by cell_number
- Use edit_mode=delete to delete the cell at the index specified by cell_number
- When inserting, cell_type is required (code or markdown)"#.to_string()
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "notebook_path": {
                    "type": "string",
                    "description": "Notebook 文件的绝对路径"
                },
                "cell_number": {
                    "type": "integer",
                    "description": "目标单元格编号（0 索引）"
                },
                "cell_id": {
                    "type": "string",
                    "description": "目标单元格 ID（优先于 cell_number）"
                },
                "new_source": {
                    "type": "string",
                    "description": "新的单元格内容"
                },
                "edit_mode": {
                    "type": "string",
                    "enum": ["replace", "insert", "delete"],
                    "description": "编辑模式：replace（替换）、insert（插入新单元格）、delete（删除）"
                },
                "cell_type": {
                    "type": "string",
                    "enum": ["code", "markdown"],
                    "description": "单元格类型（insert 模式必填）"
                }
            },
            "required": ["notebook_path", "new_source"]
        })
    }

    async fn validate_input(
        &self,
        input: &Value,
        _context: &ToolUseContext,
    ) -> anyhow::Result<()> {
        let path = input["notebook_path"].as_str().unwrap_or("");
        if path.is_empty() {
            anyhow::bail!("缺少 'notebook_path'");
        }
        if !path.starts_with('/') {
            anyhow::bail!("notebook_path 必须是绝对路径");
        }
        if !path.ends_with(".ipynb") {
            anyhow::bail!("notebook_path 必须以 .ipynb 结尾");
        }

        let edit_mode = input["edit_mode"].as_str().unwrap_or("replace");
        if EditMode::from_str(edit_mode).is_none() {
            anyhow::bail!("无效的 edit_mode: {}", edit_mode);
        }

        // insert 模式需要 cell_type
        if edit_mode == "insert" {
            let ct = input["cell_type"].as_str().unwrap_or("");
            if ct.is_empty() {
                anyhow::bail!("insert 模式必须指定 cell_type");
            }
            if CellType::from_str(ct).is_none() {
                anyhow::bail!("无效的 cell_type: {}", ct);
            }
        }

        Ok(())
    }

    async fn call(&self, input: Value, _context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let path = input["notebook_path"].as_str()
            .ok_or_else(|| anyhow::anyhow!("缺少 'notebook_path'"))?;
        let new_source = input["new_source"].as_str()
            .ok_or_else(|| anyhow::anyhow!("缺少 'new_source'"))?;
        let edit_mode = EditMode::from_str(input["edit_mode"].as_str().unwrap_or("replace"))
            .unwrap_or(EditMode::Replace);

        // 读取 notebook
        let content = fs::read_to_string(path).await
            .map_err(|e| anyhow::anyhow!("读取 Notebook 失败: {}", e))?;
        let mut notebook: Value = serde_json::from_str(&content)
            .map_err(|e| anyhow::anyhow!("解析 Notebook JSON 失败: {}", e))?;

        // 验证 notebook 结构
        if let Err(e) = validate_notebook(&notebook) {
            return Ok(ToolResult::error(e));
        }

        let cells = notebook["cells"].as_array_mut()
            .ok_or_else(|| anyhow::anyhow!("Notebook 缺少 cells 数组"))?;

        // 定位单元格
        let cell_index = match locate_cell(cells, &input) {
            Ok(idx) => idx,
            Err(e) => return Ok(ToolResult::error(e)),
        };

        // 将源码转为行数组格式
        let source_lines = source_to_lines(new_source);

        match edit_mode {
            EditMode::Replace => {
                if cell_index >= cells.len() {
                    return Ok(ToolResult::error(format!(
                        "单元格索引 {} 超出范围（共 {} 个单元格）",
                        cell_index, cells.len()
                    )));
                }
                let new_cell_type = input["cell_type"].as_str()
                    .and_then(CellType::from_str);
                replace_cell(&mut cells[cell_index], source_lines, new_cell_type);
            }
            EditMode::Insert => {
                let cell_type_str = input["cell_type"].as_str().unwrap_or("code");
                let cell_type = CellType::from_str(cell_type_str).unwrap_or(CellType::Code);
                let new_cell = create_new_cell(cell_type, source_lines);
                let insert_at = (cell_index + 1).min(cells.len());
                cells.insert(insert_at, new_cell);
            }
            EditMode::Delete => {
                if cell_index >= cells.len() {
                    return Ok(ToolResult::error(format!(
                        "单元格索引 {} 超出范围", cell_index
                    )));
                }
                cells.remove(cell_index);
            }
        }

        // 写回文件
        let updated = serde_json::to_string_pretty(&notebook)?;
        fs::write(path, &updated).await?;

        let action = match edit_mode {
            EditMode::Replace => format!("已替换单元格 #{}", cell_index),
            EditMode::Insert => format!("已在单元格 #{} 后插入新单元格", cell_index),
            EditMode::Delete => format!("已删除单元格 #{}", cell_index),
        };

        let info = NotebookInfo::from_value(&notebook);
        Ok(ToolResult::success(format!(
            "{} ({}) [共 {} 个单元格]",
            action, path, info.cell_count
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_notebook() -> Value {
        json!({
            "nbformat": 4,
            "nbformat_minor": 5,
            "metadata": {
                "kernelspec": {
                    "display_name": "Python 3",
                    "language": "python",
                    "name": "python3"
                }
            },
            "cells": [
                {
                    "cell_type": "markdown",
                    "id": "cell-1",
                    "source": ["# Title\n"],
                    "metadata": {}
                },
                {
                    "cell_type": "code",
                    "id": "cell-2",
                    "source": ["print('hello')\n"],
                    "metadata": {},
                    "outputs": [{"output_type": "stream", "text": ["hello\n"]}],
                    "execution_count": 1
                },
                {
                    "cell_type": "code",
                    "id": "cell-3",
                    "source": ["x = 42\n"],
                    "metadata": {},
                    "outputs": [],
                    "execution_count": 2
                }
            ]
        })
    }

    /// 创建 Notebook 编辑的测试辅助：直接操作 JSON 避免需要完整 ToolUseContext
    fn do_replace(nb: &mut Value, cell_index: usize, new_source: &str) {
        let cells = nb["cells"].as_array_mut().unwrap();
        let source_lines = source_to_lines(new_source);
        replace_cell(&mut cells[cell_index], source_lines, None);
    }

    fn do_insert(nb: &mut Value, after_index: usize, new_source: &str, cell_type: &str) {
        let cells = nb["cells"].as_array_mut().unwrap();
        let source_lines = source_to_lines(new_source);
        let ct = CellType::from_str(cell_type).unwrap_or(CellType::Code);
        let new_cell = create_new_cell(ct, source_lines);
        let insert_at = (after_index + 1).min(cells.len());
        cells.insert(insert_at, new_cell);
    }

    fn do_delete(nb: &mut Value, cell_index: usize) {
        let cells = nb["cells"].as_array_mut().unwrap();
        cells.remove(cell_index);
    }

    #[test]
    fn test_replace_cell() {
        let mut nb = sample_notebook();
        do_replace(&mut nb, 1, "print('world')");

        let cell = &nb["cells"][1];
        assert_eq!(cell["source"][0].as_str().unwrap(), "print('world')");
        // 替换后应清除输出
        assert_eq!(cell["outputs"].as_array().unwrap().len(), 0);
        assert!(cell["execution_count"].is_null());
    }

    #[test]
    fn test_insert_cell() {
        let mut nb = sample_notebook();
        do_insert(&mut nb, 0, "# Subtitle", "markdown");

        assert_eq!(nb["cells"].as_array().unwrap().len(), 4);
        assert_eq!(nb["cells"][1]["cell_type"], "markdown");
        assert_eq!(nb["cells"][1]["source"][0], "# Subtitle");
    }

    #[test]
    fn test_delete_cell() {
        let mut nb = sample_notebook();
        do_delete(&mut nb, 2);

        assert_eq!(nb["cells"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn test_find_cell_by_id() {
        let nb = sample_notebook();
        let cells = nb["cells"].as_array().unwrap();
        let idx = cells.iter().position(|c| c["id"].as_str() == Some("cell-2"));
        assert_eq!(idx, Some(1));
    }

    #[test]
    fn test_find_nonexistent_cell_id() {
        let nb = sample_notebook();
        let cells = nb["cells"].as_array().unwrap();
        let idx = cells.iter().position(|c| c["id"].as_str() == Some("nonexistent"));
        assert!(idx.is_none());
    }

    #[test]
    fn test_replace_preserves_other_cells() {
        let mut nb = sample_notebook();
        do_replace(&mut nb, 1, "new code");

        // 其他单元格不变
        assert_eq!(nb["cells"][0]["source"][0].as_str().unwrap(), "# Title\n");
        assert_eq!(nb["cells"][2]["source"][0].as_str().unwrap(), "x = 42\n");
    }

    #[test]
    fn test_insert_code_cell_has_outputs() {
        let mut nb = sample_notebook();
        do_insert(&mut nb, 0, "y = 1", "code");

        let inserted = &nb["cells"][1];
        assert_eq!(inserted["cell_type"], "code");
        assert!(inserted["outputs"].is_array());
    }

    #[test]
    fn test_replace_markdown_no_output_clear() {
        let mut nb = sample_notebook();
        do_replace(&mut nb, 0, "# New Title");

        // markdown 单元格没有 outputs 字段要清除
        assert_eq!(nb["cells"][0]["source"][0], "# New Title");
    }

    #[test]
    fn test_tool_properties() {
        let tool = NotebookEditTool;
        assert_eq!(tool.name(), "NotebookEdit");
    }

    #[test]
    fn test_input_schema() {
        let tool = NotebookEditTool;
        let schema = tool.input_schema();
        let required = schema["required"].as_array().unwrap();
        assert!(required.iter().any(|v| v == "notebook_path"));
        assert!(required.iter().any(|v| v == "new_source"));
    }

    // ── New tests ──

    #[test]
    fn test_source_to_lines_multiline() {
        let lines = source_to_lines("line1\nline2\nline3");
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], "line1\n");
        assert_eq!(lines[1], "line2\n");
        assert_eq!(lines[2], "line3");
    }

    #[test]
    fn test_source_to_lines_single_line() {
        let lines = source_to_lines("single line");
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0], "single line");
    }

    #[test]
    fn test_source_to_lines_empty() {
        let lines = source_to_lines("");
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0], "");
    }

    #[test]
    fn test_lines_to_source() {
        let lines = json!(["line1\n", "line2\n", "line3"]);
        assert_eq!(lines_to_source(&lines), "line1\nline2\nline3");
    }

    #[test]
    fn test_lines_to_source_string() {
        let lines = json!("single string source");
        assert_eq!(lines_to_source(&lines), "single string source");
    }

    #[test]
    fn test_locate_cell_by_id() {
        let nb = sample_notebook();
        let cells = nb["cells"].as_array().unwrap();
        let input = json!({"cell_id": "cell-3"});
        assert_eq!(locate_cell(cells, &input).unwrap(), 2);
    }

    #[test]
    fn test_locate_cell_by_number() {
        let nb = sample_notebook();
        let cells = nb["cells"].as_array().unwrap();
        let input = json!({"cell_number": 1});
        assert_eq!(locate_cell(cells, &input).unwrap(), 1);
    }

    #[test]
    fn test_locate_cell_default() {
        let nb = sample_notebook();
        let cells = nb["cells"].as_array().unwrap();
        let input = json!({});
        assert_eq!(locate_cell(cells, &input).unwrap(), 0);
    }

    #[test]
    fn test_locate_cell_missing_id() {
        let nb = sample_notebook();
        let cells = nb["cells"].as_array().unwrap();
        let input = json!({"cell_id": "not-there"});
        assert!(locate_cell(cells, &input).is_err());
    }

    #[test]
    fn test_edit_mode_parse() {
        assert_eq!(EditMode::from_str("replace"), Some(EditMode::Replace));
        assert_eq!(EditMode::from_str("INSERT"), Some(EditMode::Insert));
        assert_eq!(EditMode::from_str("Delete"), Some(EditMode::Delete));
        assert_eq!(EditMode::from_str("unknown"), None);
    }

    #[test]
    fn test_cell_type_parse() {
        assert_eq!(CellType::from_str("code"), Some(CellType::Code));
        assert_eq!(CellType::from_str("MARKDOWN"), Some(CellType::Markdown));
        assert_eq!(CellType::from_str("raw"), Some(CellType::Raw));
        assert_eq!(CellType::from_str("invalid"), None);
    }

    #[test]
    fn test_cell_type_from_cell() {
        let cell = json!({"cell_type": "code"});
        assert_eq!(CellType::from_cell(&cell), Some(CellType::Code));
        let cell = json!({"cell_type": "markdown"});
        assert_eq!(CellType::from_cell(&cell), Some(CellType::Markdown));
    }

    #[test]
    fn test_validate_notebook_valid() {
        let nb = sample_notebook();
        assert!(validate_notebook(&nb).is_ok());
    }

    #[test]
    fn test_validate_notebook_missing_cells() {
        let nb = json!({"nbformat": 4});
        assert!(validate_notebook(&nb).is_err());
    }

    #[test]
    fn test_validate_notebook_bad_format() {
        let nb = json!({"nbformat": 1, "cells": []});
        assert!(validate_notebook(&nb).is_err());
    }

    #[test]
    fn test_validate_notebook_not_object() {
        assert!(validate_notebook(&json!([])).is_err());
    }

    #[test]
    fn test_notebook_info() {
        let nb = sample_notebook();
        let info = NotebookInfo::from_value(&nb);
        assert_eq!(info.nbformat, 4);
        assert_eq!(info.nbformat_minor, 5);
        assert_eq!(info.cell_count, 3);
        assert_eq!(info.kernel_name, Some("python3".to_string()));
        assert_eq!(info.language, Some("python".to_string()));
    }

    #[test]
    fn test_create_new_code_cell() {
        let cell = create_new_cell(CellType::Code, source_to_lines("x = 1"));
        assert_eq!(cell["cell_type"], "code");
        assert!(cell["outputs"].is_array());
        assert!(cell["execution_count"].is_null());
    }

    #[test]
    fn test_create_new_markdown_cell() {
        let cell = create_new_cell(CellType::Markdown, source_to_lines("# Header"));
        assert_eq!(cell["cell_type"], "markdown");
        assert!(cell.get("outputs").is_none());
    }

    #[test]
    fn test_cell_summary() {
        let cell = json!({
            "cell_type": "code",
            "source": ["print('hello world')\n"]
        });
        let summary = cell_summary(&cell, 30);
        assert!(summary.starts_with("[code]"));
        assert!(summary.contains("print"));
    }

    #[test]
    fn test_cell_summary_truncation() {
        let long_source = "x".repeat(100);
        let cell = json!({
            "cell_type": "code",
            "source": [long_source]
        });
        let summary = cell_summary(&cell, 20);
        assert!(summary.contains("..."));
    }

    #[test]
    fn test_replace_with_cell_type_change() {
        let mut nb = sample_notebook();
        let cells = nb["cells"].as_array_mut().unwrap();
        let source_lines = source_to_lines("# Now markdown");
        replace_cell(&mut cells[1], source_lines, Some(CellType::Markdown));
        assert_eq!(cells[1]["cell_type"], "markdown");
    }

    #[test]
    fn test_insert_at_end() {
        let mut nb = sample_notebook();
        let cell_count = nb["cells"].as_array().unwrap().len();
        do_insert(&mut nb, cell_count, "last cell", "code");
        let new_count = nb["cells"].as_array().unwrap().len();
        assert_eq!(new_count, cell_count + 1);
    }

    #[tokio::test]
    async fn test_call_with_real_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.ipynb");
        let nb = sample_notebook();
        tokio::fs::write(&path, serde_json::to_string_pretty(&nb).unwrap())
            .await
            .unwrap();

        let tool = NotebookEditTool;
        let ctx = crate::agent::context::ToolUseContext::mock();

        // Replace cell 1
        let result = tool
            .call(
                json!({
                    "notebook_path": path.to_str().unwrap(),
                    "cell_number": 1,
                    "new_source": "print('replaced')",
                    "edit_mode": "replace"
                }),
                &ctx,
            )
            .await
            .unwrap();
        assert!(!result.is_error);
        assert!(result.to_content_string().contains("已替换单元格 #1"));

        // Verify the file was updated
        let updated_content = tokio::fs::read_to_string(&path).await.unwrap();
        let updated_nb: Value = serde_json::from_str(&updated_content).unwrap();
        let source = lines_to_source(&updated_nb["cells"][1]["source"]);
        assert_eq!(source, "print('replaced')");
    }

    #[tokio::test]
    async fn test_call_insert_mode() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test_insert.ipynb");
        let nb = sample_notebook();
        tokio::fs::write(&path, serde_json::to_string_pretty(&nb).unwrap())
            .await
            .unwrap();

        let tool = NotebookEditTool;
        let ctx = crate::agent::context::ToolUseContext::mock();

        let result = tool
            .call(
                json!({
                    "notebook_path": path.to_str().unwrap(),
                    "cell_number": 0,
                    "new_source": "# Inserted",
                    "edit_mode": "insert",
                    "cell_type": "markdown"
                }),
                &ctx,
            )
            .await
            .unwrap();
        assert!(!result.is_error);
        assert!(result.to_content_string().contains("已在单元格 #0 后插入"));

        let updated_content = tokio::fs::read_to_string(&path).await.unwrap();
        let updated_nb: Value = serde_json::from_str(&updated_content).unwrap();
        assert_eq!(updated_nb["cells"].as_array().unwrap().len(), 4);
    }

    #[tokio::test]
    async fn test_call_delete_mode() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test_delete.ipynb");
        let nb = sample_notebook();
        tokio::fs::write(&path, serde_json::to_string_pretty(&nb).unwrap())
            .await
            .unwrap();

        let tool = NotebookEditTool;
        let ctx = crate::agent::context::ToolUseContext::mock();

        let result = tool
            .call(
                json!({
                    "notebook_path": path.to_str().unwrap(),
                    "cell_number": 2,
                    "new_source": "",
                    "edit_mode": "delete"
                }),
                &ctx,
            )
            .await
            .unwrap();
        assert!(!result.is_error);
        assert!(result.to_content_string().contains("已删除单元格 #2"));

        let updated_content = tokio::fs::read_to_string(&path).await.unwrap();
        let updated_nb: Value = serde_json::from_str(&updated_content).unwrap();
        assert_eq!(updated_nb["cells"].as_array().unwrap().len(), 2);
    }
}
