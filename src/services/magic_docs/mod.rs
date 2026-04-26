//! Magic documentation service
//!
//! Generates documentation from code using template-based
//! formatting (no LLM calls). Supports function, module,
//! API, readme, changelog doc types, plus module analysis,
//! public API enumeration, example generation, and cross-references.

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

/// Type of documentation to generate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocType {
    /// Single function documentation
    Function,
    /// Module-level overview
    Module,
    /// API endpoint documentation
    Api,
    /// README file
    Readme,
    /// CHANGELOG entry
    Changelog,
}

impl std::fmt::Display for DocType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DocType::Function => write!(f, "function"),
            DocType::Module => write!(f, "module"),
            DocType::Api => write!(f, "api"),
            DocType::Readme => write!(f, "readme"),
            DocType::Changelog => write!(f, "changelog"),
        }
    }
}

/// A request to generate documentation.
#[derive(Debug, Clone)]
pub struct DocRequest {
    /// Path to the source file
    pub file_path: String,
    /// Type of documentation to generate
    pub doc_type: DocType,
    /// Whether to include usage examples
    pub include_examples: bool,
}

/// Result of a documentation generation.
#[derive(Debug, Clone)]
pub struct DocResult {
    /// The generated documentation content
    pub content: String,
    /// Type of documentation that was generated
    pub doc_type: DocType,
    /// UNIX timestamp when the doc was generated
    pub generated_at: u64,
}

/// 解析出的公共 API 项
#[derive(Debug, Clone)]
pub struct PublicApiItem {
    /// 项类型（fn, struct, enum, trait, const, type）
    pub kind: String,
    /// 名称
    pub name: String,
    /// 完整签名
    pub signature: String,
    /// 文档注释
    pub doc_comment: String,
    /// 所在行号
    pub line_number: usize,
}

/// 模块分析结果
#[derive(Debug, Clone)]
pub struct ModuleAnalysis {
    /// 文件路径
    pub file_path: String,
    /// 模块级文档注释
    pub module_doc: String,
    /// 公共 API 列表
    pub public_items: Vec<PublicApiItem>,
    /// 引入的依赖（use 语句）
    pub imports: Vec<String>,
    /// 总行数
    pub line_count: usize,
    /// 代码行数（非空非注释）
    pub code_lines: usize,
    /// 测试数量
    pub test_count: usize,
}

/// 交叉引用条目
#[derive(Debug, Clone)]
pub struct CrossReference {
    /// 源项名称
    pub from_item: String,
    /// 源文件路径
    pub from_file: String,
    /// 引用的目标名称
    pub to_item: String,
    /// 引用类型（uses, implements, extends, contains）
    pub ref_type: String,
}

/// Service for generating template-based documentation.
pub struct MagicDocsService {
    /// Project name used in templates
    project_name: String,
}

impl MagicDocsService {
    /// Create a new service with the given project name.
    pub fn new(project_name: impl Into<String>) -> Self {
        Self {
            project_name: project_name.into(),
        }
    }

    /// Generate documentation based on the request.
    ///
    /// Uses template-based generation (no LLM).
    /// `source_snippet` is the source code to document.
    pub fn generate_doc(&self, request: &DocRequest, source_snippet: &str) -> DocResult {
        let content = match request.doc_type {
            DocType::Function => {
                self.format_function_doc(source_snippet, request.include_examples)
            }
            DocType::Module => self.format_module_doc(
                &request.file_path,
                source_snippet,
                request.include_examples,
            ),
            DocType::Api => self.format_api_doc(source_snippet, request.include_examples),
            DocType::Readme => self.format_readme(source_snippet),
            DocType::Changelog => self.format_changelog(source_snippet),
        };

        let generated_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        DocResult {
            content,
            doc_type: request.doc_type.clone(),
            generated_at,
        }
    }

    /// Format documentation for a function.
    pub fn format_function_doc(&self, signature: &str, include_examples: bool) -> String {
        let mut doc = String::new();
        doc.push_str(&format!("## Function\n\n```\n{}\n```\n\n", signature.trim()));

        // Extract parameter names heuristically
        if let Some(params_start) = signature.find('(') {
            if let Some(params_end) = signature.find(')') {
                let params = &signature[params_start + 1..params_end];
                if !params.trim().is_empty() {
                    doc.push_str("### Parameters\n\n");
                    for param in params.split(',') {
                        let param = param.trim();
                        if !param.is_empty() {
                            doc.push_str(&format!("- `{}`\n", param));
                        }
                    }
                    doc.push('\n');
                }
            }
        }

        // Extract return type
        if let Some(arrow) = signature.find("->") {
            let ret = signature[arrow + 2..].trim().trim_end_matches('{').trim();
            doc.push_str(&format!("### Returns\n\n`{}`\n\n", ret));
        }

        if include_examples {
            doc.push_str("### Example\n\n```\n// TODO: Add usage example\n```\n");
        }

        doc
    }

    /// Format documentation for a module.
    pub fn format_module_doc(
        &self,
        file_path: &str,
        source_snippet: &str,
        include_examples: bool,
    ) -> String {
        let mut doc = String::new();
        doc.push_str(&format!("# Module: `{}`\n\n", file_path));

        // 提取模块级文档注释
        let module_doc = Self::extract_module_doc(source_snippet);
        if !module_doc.is_empty() {
            doc.push_str(&format!("{}\n\n", module_doc));
        }

        // Count public items heuristically
        let pub_fn_count = source_snippet.matches("pub fn ").count();
        let pub_struct_count = source_snippet.matches("pub struct ").count();
        let pub_enum_count = source_snippet.matches("pub enum ").count();
        let pub_trait_count = source_snippet.matches("pub trait ").count();
        let pub_const_count = source_snippet.matches("pub const ").count();

        doc.push_str("## Overview\n\n");
        doc.push_str(&format!(
            "- Public functions: {}\n- Public structs: {}\n- Public enums: {}\n- Public traits: {}\n- Public constants: {}\n\n",
            pub_fn_count, pub_struct_count, pub_enum_count, pub_trait_count, pub_const_count,
        ));

        // Extract public function signatures
        if pub_fn_count > 0 {
            doc.push_str("## Public Functions\n\n");
            for line in source_snippet.lines() {
                let trimmed = line.trim();
                if trimmed.starts_with("pub fn ") || trimmed.starts_with("pub async fn ") {
                    let sig = trimmed.trim_end_matches('{').trim();
                    doc.push_str(&format!("- `{}`\n", sig));
                }
            }
            doc.push('\n');
        }

        // Extract public structs
        if pub_struct_count > 0 {
            doc.push_str("## Public Structs\n\n");
            for line in source_snippet.lines() {
                let trimmed = line.trim();
                if trimmed.starts_with("pub struct ") {
                    let name = Self::extract_item_name(trimmed, "pub struct ");
                    doc.push_str(&format!("- `{}`\n", name));
                }
            }
            doc.push('\n');
        }

        // Extract public enums
        if pub_enum_count > 0 {
            doc.push_str("## Public Enums\n\n");
            for line in source_snippet.lines() {
                let trimmed = line.trim();
                if trimmed.starts_with("pub enum ") {
                    let name = Self::extract_item_name(trimmed, "pub enum ");
                    doc.push_str(&format!("- `{}`\n", name));
                }
            }
            doc.push('\n');
        }

        if include_examples {
            doc.push_str("## Examples\n\n```\n// TODO: Add module usage examples\n```\n");
        }

        doc
    }

    /// Format documentation for an API endpoint.
    pub fn format_api_doc(&self, source_snippet: &str, include_examples: bool) -> String {
        let mut doc = String::new();
        doc.push_str(&format!(
            "# API Documentation — {}\n\n",
            self.project_name
        ));
        doc.push_str("## Endpoint\n\n");
        doc.push_str(&format!("```\n{}\n```\n\n", source_snippet.trim()));

        if include_examples {
            doc.push_str("## Example Request\n\n```\nGET /api/endpoint\nContent-Type: application/json\n```\n\n");
            doc.push_str(
                "## Example Response\n\n```json\n{\n  \"status\": \"ok\"\n}\n```\n",
            );
        }

        doc
    }

    /// Format a readme template.
    fn format_readme(&self, description: &str) -> String {
        format!(
            "# {}\n\n{}\n\n## Installation\n\n```\n// TODO\n```\n\n## Usage\n\n```\n// TODO\n```\n\n## License\n\nMIT\n",
            self.project_name,
            description.trim(),
        )
    }

    /// Format a changelog entry.
    fn format_changelog(&self, changes: &str) -> String {
        let today = chrono::Utc::now().format("%Y-%m-%d");
        let mut doc = format!("## [Unreleased] - {}\n\n", today);

        for line in changes.lines() {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                doc.push_str(&format!("- {}\n", trimmed));
            }
        }

        doc
    }

    /// 分析模块源码，返回结构化分析结果
    pub fn analyze_module(&self, file_path: &str, source: &str) -> ModuleAnalysis {
        let module_doc = Self::extract_module_doc(source);
        let public_items = Self::enumerate_public_api(source);
        let imports = Self::extract_imports(source);
        let line_count = source.lines().count();
        let code_lines = source
            .lines()
            .filter(|l| {
                let t = l.trim();
                !t.is_empty() && !t.starts_with("//") && !t.starts_with("///") && !t.starts_with("//!")
            })
            .count();
        let test_count = source.matches("#[test]").count()
            + source.matches("#[tokio::test]").count();

        ModuleAnalysis {
            file_path: file_path.to_string(),
            module_doc,
            public_items,
            imports,
            line_count,
            code_lines,
            test_count,
        }
    }

    /// 提取模块级文档注释（//! 开头的行）
    fn extract_module_doc(source: &str) -> String {
        let mut doc_lines = Vec::new();
        for line in source.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("//!") {
                let content = trimmed.trim_start_matches("//!").trim();
                doc_lines.push(content.to_string());
            } else if !trimmed.is_empty() && !trimmed.starts_with("//") {
                break; // 模块文档注释到第一个非注释行结束
            }
        }
        doc_lines.join("\n")
    }

    /// 枚举所有公共 API 项
    pub fn enumerate_public_api(source: &str) -> Vec<PublicApiItem> {
        let mut items = Vec::new();
        let mut prev_doc = String::new();

        for (line_num, line) in source.lines().enumerate() {
            let trimmed = line.trim();

            // 收集文档注释
            if trimmed.starts_with("///") {
                let doc_content = trimmed.trim_start_matches("///").trim();
                if !prev_doc.is_empty() {
                    prev_doc.push('\n');
                }
                prev_doc.push_str(doc_content);
                continue;
            }

            // 检测公共项
            if trimmed.starts_with("pub fn ") || trimmed.starts_with("pub async fn ") {
                let kind = "fn".to_string();
                let name = if trimmed.starts_with("pub async fn ") {
                    Self::extract_item_name(trimmed, "pub async fn ")
                } else {
                    Self::extract_item_name(trimmed, "pub fn ")
                };
                items.push(PublicApiItem {
                    kind,
                    name,
                    signature: trimmed.trim_end_matches('{').trim().to_string(),
                    doc_comment: std::mem::take(&mut prev_doc),
                    line_number: line_num + 1,
                });
            } else if trimmed.starts_with("pub struct ") {
                items.push(PublicApiItem {
                    kind: "struct".into(),
                    name: Self::extract_item_name(trimmed, "pub struct "),
                    signature: trimmed.trim_end_matches('{').trim().to_string(),
                    doc_comment: std::mem::take(&mut prev_doc),
                    line_number: line_num + 1,
                });
            } else if trimmed.starts_with("pub enum ") {
                items.push(PublicApiItem {
                    kind: "enum".into(),
                    name: Self::extract_item_name(trimmed, "pub enum "),
                    signature: trimmed.trim_end_matches('{').trim().to_string(),
                    doc_comment: std::mem::take(&mut prev_doc),
                    line_number: line_num + 1,
                });
            } else if trimmed.starts_with("pub trait ") {
                items.push(PublicApiItem {
                    kind: "trait".into(),
                    name: Self::extract_item_name(trimmed, "pub trait "),
                    signature: trimmed.trim_end_matches('{').trim().to_string(),
                    doc_comment: std::mem::take(&mut prev_doc),
                    line_number: line_num + 1,
                });
            } else if trimmed.starts_with("pub const ") {
                items.push(PublicApiItem {
                    kind: "const".into(),
                    name: Self::extract_item_name(trimmed, "pub const "),
                    signature: trimmed.trim_end_matches(';').trim().to_string(),
                    doc_comment: std::mem::take(&mut prev_doc),
                    line_number: line_num + 1,
                });
            } else if trimmed.starts_with("pub type ") {
                items.push(PublicApiItem {
                    kind: "type".into(),
                    name: Self::extract_item_name(trimmed, "pub type "),
                    signature: trimmed.trim_end_matches(';').trim().to_string(),
                    doc_comment: std::mem::take(&mut prev_doc),
                    line_number: line_num + 1,
                });
            } else if !trimmed.starts_with("//") {
                // 非注释、非公共项时清空累积的文档注释
                prev_doc.clear();
            }
        }

        items
    }

    /// 从声明行中提取名称
    fn extract_item_name(line: &str, prefix: &str) -> String {
        let after = &line[line.find(prefix).map_or(0, |p| p + prefix.len())..];
        let name_end = after
            .find(|c: char| !c.is_alphanumeric() && c != '_')
            .unwrap_or(after.len());
        after[..name_end].to_string()
    }

    /// 提取 use 语句
    fn extract_imports(source: &str) -> Vec<String> {
        source
            .lines()
            .filter_map(|line| {
                let trimmed = line.trim();
                if trimmed.starts_with("use ") {
                    Some(trimmed.trim_end_matches(';').to_string())
                } else {
                    None
                }
            })
            .collect()
    }

    /// 从测试代码中生成使用示例
    ///
    /// 扫描 #[test] 函数，提取可用于文档示例的代码片段。
    pub fn generate_examples_from_tests(source: &str) -> Vec<String> {
        let mut examples = Vec::new();
        let lines: Vec<&str> = source.lines().collect();
        let mut i = 0;

        while i < lines.len() {
            let trimmed = lines[i].trim();
            // 找到 #[test] 或 #[tokio::test]
            if trimmed == "#[test]" || trimmed == "#[tokio::test]" {
                // 下一行应该是 fn 声明
                if i + 1 < lines.len() {
                    let fn_line = lines[i + 1].trim();
                    if fn_line.starts_with("fn ") || fn_line.starts_with("async fn ") {
                        // 收集函数体
                        let mut body = Vec::new();
                        let mut brace_depth = 0;
                        let mut started = false;

                        for j in (i + 1)..lines.len() {
                            let line = lines[j];
                            for ch in line.chars() {
                                if ch == '{' {
                                    brace_depth += 1;
                                    started = true;
                                } else if ch == '}' {
                                    brace_depth -= 1;
                                }
                            }
                            if started {
                                body.push(line);
                            }
                            if started && brace_depth == 0 {
                                break;
                            }
                        }

                        // 清理函数体：去掉首尾大括号，去掉 assert 行
                        if body.len() > 2 {
                            let inner: Vec<&str> = body[1..body.len() - 1]
                                .iter()
                                .filter(|l| {
                                    let t = l.trim();
                                    !t.starts_with("assert")
                                        && !t.starts_with("//")
                                        && !t.is_empty()
                                })
                                .copied()
                                .collect();

                            if !inner.is_empty() {
                                // 移除公共缩进
                                let min_indent = inner
                                    .iter()
                                    .filter(|l| !l.trim().is_empty())
                                    .map(|l| l.len() - l.trim_start().len())
                                    .min()
                                    .unwrap_or(0);

                                let cleaned: Vec<String> = inner
                                    .iter()
                                    .map(|l| {
                                        if l.len() > min_indent {
                                            l[min_indent..].to_string()
                                        } else {
                                            l.trim().to_string()
                                        }
                                    })
                                    .collect();

                                examples.push(cleaned.join("\n"));
                            }
                        }
                    }
                }
            }
            i += 1;
        }

        examples
    }

    /// 构建交叉引用
    ///
    /// 分析多个源文件，找出它们之间的依赖关系。
    pub fn build_cross_references(
        files: &[(String, String)], // (file_path, source_content)
    ) -> Vec<CrossReference> {
        let mut references = Vec::new();

        // 收集所有公共项及其所在文件
        let mut item_locations: HashMap<String, String> = HashMap::new();
        for (path, source) in files {
            let items = Self::enumerate_public_api(source);
            for item in &items {
                item_locations.insert(item.name.clone(), path.clone());
            }
        }

        // 对每个文件，检查 use 语句和类型引用
        for (path, source) in files {
            let imports = Self::extract_imports(source);

            for import in &imports {
                // 解析 use 语句中的最终名称
                let imported_name = import
                    .split("::")
                    .last()
                    .unwrap_or("")
                    .trim_end_matches('}')
                    .trim();

                if let Some(from_file) = item_locations.get(imported_name) {
                    if from_file != path {
                        references.push(CrossReference {
                            from_item: path.clone(),
                            from_file: path.clone(),
                            to_item: imported_name.to_string(),
                            ref_type: "uses".into(),
                        });
                    }
                }
            }

            // 检查 impl ... for 模式
            for line in source.lines() {
                let trimmed = line.trim();
                if trimmed.starts_with("impl ") && trimmed.contains(" for ") {
                    let parts: Vec<&str> = trimmed.splitn(3, ' ').collect();
                    if parts.len() >= 3 {
                        let for_pos = trimmed.find(" for ").unwrap_or(trimmed.len());
                        let trait_name = trimmed[5..for_pos].trim();
                        let struct_part = &trimmed[for_pos + 5..];
                        let struct_name = struct_part
                            .split(|c: char| !c.is_alphanumeric() && c != '_')
                            .next()
                            .unwrap_or("");

                        if !trait_name.is_empty() && !struct_name.is_empty() {
                            references.push(CrossReference {
                                from_item: struct_name.to_string(),
                                from_file: path.clone(),
                                to_item: trait_name.to_string(),
                                ref_type: "implements".into(),
                            });
                        }
                    }
                }
            }
        }

        references
    }

    /// 格式化模块分析为 Markdown
    pub fn format_module_analysis(analysis: &ModuleAnalysis) -> String {
        let mut doc = String::new();

        doc.push_str(&format!("# Module Analysis: `{}`\n\n", analysis.file_path));

        if !analysis.module_doc.is_empty() {
            doc.push_str(&format!("> {}\n\n", analysis.module_doc.replace('\n', "\n> ")));
        }

        doc.push_str("## Statistics\n\n");
        doc.push_str(&format!("| Metric | Value |\n|--------|-------|\n"));
        doc.push_str(&format!("| Total lines | {} |\n", analysis.line_count));
        doc.push_str(&format!("| Code lines | {} |\n", analysis.code_lines));
        doc.push_str(&format!("| Public items | {} |\n", analysis.public_items.len()));
        doc.push_str(&format!("| Tests | {} |\n", analysis.test_count));
        doc.push_str(&format!("| Imports | {} |\n\n", analysis.imports.len()));

        if !analysis.public_items.is_empty() {
            doc.push_str("## Public API\n\n");
            for item in &analysis.public_items {
                doc.push_str(&format!(
                    "### `{}` ({}, line {})\n\n",
                    item.name, item.kind, item.line_number
                ));
                if !item.doc_comment.is_empty() {
                    doc.push_str(&format!("{}\n\n", item.doc_comment));
                }
                doc.push_str(&format!("```rust\n{}\n```\n\n", item.signature));
            }
        }

        if !analysis.imports.is_empty() {
            doc.push_str("## Dependencies\n\n");
            for import in &analysis.imports {
                doc.push_str(&format!("- `{}`\n", import));
            }
            doc.push('\n');
        }

        doc
    }

    /// 格式化交叉引用为 Markdown
    pub fn format_cross_references(refs: &[CrossReference]) -> String {
        if refs.is_empty() {
            return "No cross-references found.\n".into();
        }

        let mut doc = String::from("## Cross References\n\n");
        doc.push_str("| From | Relationship | To |\n|------|-------------|----|\n");

        for r in refs {
            doc.push_str(&format!(
                "| `{}` ({}) | {} | `{}` |\n",
                r.from_item, r.from_file, r.ref_type, r.to_item
            ));
        }

        doc
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_function_doc() {
        let svc = MagicDocsService::new("TestProject");
        let doc = svc.format_function_doc("pub fn add(a: i32, b: i32) -> i32", true);
        assert!(doc.contains("## Function"));
        assert!(doc.contains("`a: i32`"));
        assert!(doc.contains("`b: i32`"));
        assert!(doc.contains("### Returns"));
        assert!(doc.contains("`i32`"));
        assert!(doc.contains("### Example"));
    }

    #[test]
    fn test_format_module_doc() {
        let svc = MagicDocsService::new("TestProject");
        let source = "pub fn foo() {}\npub fn bar() {}\npub struct Baz {}\n";
        let doc = svc.format_module_doc("src/lib.rs", source, false);
        assert!(doc.contains("Module: `src/lib.rs`"));
        assert!(doc.contains("Public functions: 2"));
        assert!(doc.contains("Public structs: 1"));
        assert!(!doc.contains("Examples"));
    }

    #[test]
    fn test_format_api_doc() {
        let svc = MagicDocsService::new("MyAPI");
        let doc = svc.format_api_doc("POST /users", true);
        assert!(doc.contains("MyAPI"));
        assert!(doc.contains("POST /users"));
        assert!(doc.contains("Example Request"));
    }

    #[test]
    fn test_generate_doc() {
        let svc = MagicDocsService::new("Test");
        let request = DocRequest {
            file_path: "src/main.rs".into(),
            doc_type: DocType::Function,
            include_examples: false,
        };
        let result = svc.generate_doc(&request, "pub fn main()");
        assert_eq!(result.doc_type, DocType::Function);
        assert!(result.generated_at > 0);
        assert!(result.content.contains("main"));
    }

    #[test]
    fn test_doc_type_display() {
        assert_eq!(DocType::Function.to_string(), "function");
        assert_eq!(DocType::Module.to_string(), "module");
        assert_eq!(DocType::Api.to_string(), "api");
        assert_eq!(DocType::Readme.to_string(), "readme");
        assert_eq!(DocType::Changelog.to_string(), "changelog");
    }

    #[test]
    fn test_format_readme() {
        let svc = MagicDocsService::new("MyCLI");
        let request = DocRequest {
            file_path: "README.md".into(),
            doc_type: DocType::Readme,
            include_examples: false,
        };
        let result = svc.generate_doc(&request, "A fast CLI tool");
        assert!(result.content.contains("# MyCLI"));
        assert!(result.content.contains("A fast CLI tool"));
    }

    // --- 新增测试 ---

    #[test]
    fn test_enumerate_public_api() {
        let source = r#"
//! Module doc

use std::collections::HashMap;

/// A helper function
pub fn helper(x: i32) -> bool {
    x > 0
}

/// Main struct
pub struct Config {
    name: String,
}

pub enum Color {
    Red,
    Green,
}

pub trait Drawable {
    fn draw(&self);
}

pub const MAX_SIZE: usize = 100;

pub type Result<T> = std::result::Result<T, String>;

fn private_fn() {}
"#;
        let items = MagicDocsService::enumerate_public_api(source);
        assert!(items.iter().any(|i| i.kind == "fn" && i.name == "helper"));
        assert!(items.iter().any(|i| i.kind == "struct" && i.name == "Config"));
        assert!(items.iter().any(|i| i.kind == "enum" && i.name == "Color"));
        assert!(items.iter().any(|i| i.kind == "trait" && i.name == "Drawable"));
        assert!(items.iter().any(|i| i.kind == "const" && i.name == "MAX_SIZE"));
        assert!(items.iter().any(|i| i.kind == "type" && i.name == "Result"));
        // private_fn 不应出现
        assert!(!items.iter().any(|i| i.name == "private_fn"));
    }

    #[test]
    fn test_enumerate_public_api_with_doc_comments() {
        let source = r#"
/// This is documented
pub fn documented_fn() {}

pub fn undocumented_fn() {}
"#;
        let items = MagicDocsService::enumerate_public_api(source);
        let documented = items.iter().find(|i| i.name == "documented_fn").unwrap();
        assert!(documented.doc_comment.contains("This is documented"));
        let undocumented = items.iter().find(|i| i.name == "undocumented_fn").unwrap();
        assert!(undocumented.doc_comment.is_empty());
    }

    #[test]
    fn test_analyze_module() {
        let svc = MagicDocsService::new("Test");
        let source = r#"//! Test module
//! With description

use std::collections::HashMap;

/// Public function
pub fn do_thing() -> bool {
    true
}

fn private() {}

#[test]
fn test_something() {
    assert!(true);
}
"#;
        let analysis = svc.analyze_module("src/test.rs", source);
        assert_eq!(analysis.file_path, "src/test.rs");
        assert!(analysis.module_doc.contains("Test module"));
        assert_eq!(analysis.public_items.len(), 1);
        assert_eq!(analysis.imports.len(), 1);
        assert_eq!(analysis.test_count, 1);
        assert!(analysis.line_count > 0);
        assert!(analysis.code_lines > 0);
    }

    #[test]
    fn test_generate_examples_from_tests() {
        let source = r#"
pub fn add(a: i32, b: i32) -> i32 { a + b }

#[test]
fn test_add() {
    let result = add(2, 3);
    assert_eq!(result, 5);
}

#[test]
fn test_add_negative() {
    let x = -1;
    let result = add(x, 1);
    assert_eq!(result, 0);
}
"#;
        let examples = MagicDocsService::generate_examples_from_tests(source);
        assert!(!examples.is_empty());
        // 应该提取出非 assert 的代码行
        assert!(examples.iter().any(|e| e.contains("add(")));
    }

    #[test]
    fn test_build_cross_references() {
        let files = vec![
            (
                "src/a.rs".to_string(),
                "pub struct Foo {}\npub trait Bar {}\n".to_string(),
            ),
            (
                "src/b.rs".to_string(),
                "use crate::a::Foo;\nimpl Bar for Baz {}\n".to_string(),
            ),
        ];
        let refs = MagicDocsService::build_cross_references(&files);
        // 应该有 uses 和 implements 引用
        assert!(!refs.is_empty());
    }

    #[test]
    fn test_format_module_analysis() {
        let analysis = ModuleAnalysis {
            file_path: "src/test.rs".into(),
            module_doc: "A test module".into(),
            public_items: vec![PublicApiItem {
                kind: "fn".into(),
                name: "test_fn".into(),
                signature: "pub fn test_fn() -> bool".into(),
                doc_comment: "Does testing".into(),
                line_number: 5,
            }],
            imports: vec!["use std::io".into()],
            line_count: 20,
            code_lines: 15,
            test_count: 2,
        };
        let doc = MagicDocsService::format_module_analysis(&analysis);
        assert!(doc.contains("Module Analysis"));
        assert!(doc.contains("test_fn"));
        assert!(doc.contains("Total lines"));
        assert!(doc.contains("| 20 |"));
    }

    #[test]
    fn test_format_cross_references_empty() {
        let doc = MagicDocsService::format_cross_references(&[]);
        assert!(doc.contains("No cross-references"));
    }

    #[test]
    fn test_format_cross_references() {
        let refs = vec![CrossReference {
            from_item: "MyStruct".into(),
            from_file: "src/a.rs".into(),
            to_item: "MyTrait".into(),
            ref_type: "implements".into(),
        }];
        let doc = MagicDocsService::format_cross_references(&refs);
        assert!(doc.contains("MyStruct"));
        assert!(doc.contains("implements"));
        assert!(doc.contains("MyTrait"));
    }

    #[test]
    fn test_extract_module_doc() {
        let source = "//! First line\n//! Second line\n\nuse std::io;\n";
        let doc = MagicDocsService::extract_module_doc(source);
        assert!(doc.contains("First line"));
        assert!(doc.contains("Second line"));
    }

    #[test]
    fn test_extract_imports() {
        let source = "use std::io;\nuse std::collections::HashMap;\nfn main() {}";
        let imports = MagicDocsService::extract_imports(source);
        assert_eq!(imports.len(), 2);
    }

    #[test]
    fn test_module_doc_with_traits_and_consts() {
        let svc = MagicDocsService::new("TestProject");
        let source = "pub trait Foo {}\npub const BAR: usize = 1;\npub fn baz() {}";
        let doc = svc.format_module_doc("src/lib.rs", source, false);
        assert!(doc.contains("Public traits: 1"));
        assert!(doc.contains("Public constants: 1"));
    }

    #[test]
    fn test_extract_item_name() {
        assert_eq!(
            MagicDocsService::extract_item_name("pub fn my_func(x: i32)", "pub fn "),
            "my_func"
        );
        assert_eq!(
            MagicDocsService::extract_item_name("pub struct MyStruct {", "pub struct "),
            "MyStruct"
        );
    }
}
