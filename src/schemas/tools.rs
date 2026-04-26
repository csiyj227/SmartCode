//! 工具输入/输出 Schema 定义
//!
//! 定义工具的参数 schema、校验逻辑和内置工具元数据。

use serde_json::{json, Value};

/// 工具 Schema 定义
#[derive(Debug, Clone)]
pub struct ToolSchema {
    /// 工具名称
    pub name: String,
    /// 工具描述
    pub description: String,
    /// 输入参数的 JSON Schema
    pub input_schema: Value,
    /// 输出结果的 JSON Schema（可选）
    pub output_schema: Option<Value>,
    /// 必填字段列表
    pub required_fields: Vec<String>,
    /// 是否为只读工具
    pub is_read_only: bool,
}

/// 校验工具输入是否符合 schema
///
/// 执行基本的类型检查和必填字段验证，返回错误信息列表。
/// 空列表表示校验通过。
pub fn validate_tool_input(schema: &ToolSchema, input: &Value) -> Vec<String> {
    let mut errors = Vec::new();

    // 输入必须是对象
    let obj = match input.as_object() {
        Some(obj) => obj,
        None => {
            errors.push("输入必须是一个 JSON 对象".to_string());
            return errors;
        }
    };

    // 检查必填字段
    for field in &schema.required_fields {
        if !obj.contains_key(field) {
            errors.push(format!("缺少必填字段: '{}'", field));
        }
    }

    // 根据 input_schema 中的 properties 进行类型校验
    if let Some(properties) = schema.input_schema.get("properties") {
        if let Some(props_obj) = properties.as_object() {
            for (key, value) in obj {
                if let Some(prop_schema) = props_obj.get(key) {
                    if let Some(expected_type) = prop_schema.get("type").and_then(|t| t.as_str()) {
                        let type_ok = match expected_type {
                            "string" => value.is_string(),
                            "number" => value.is_number(),
                            "integer" => value.is_i64() || value.is_u64(),
                            "boolean" => value.is_boolean(),
                            "array" => value.is_array(),
                            "object" => value.is_object(),
                            _ => true,
                        };
                        if !type_ok {
                            errors.push(format!(
                                "字段 '{}' 类型错误: 期望 {}, 实际 {}",
                                key,
                                expected_type,
                                value_type_name(value)
                            ));
                        }
                    }
                }
            }
        }
    }

    errors
}

/// 辅助函数：返回 JSON 值的类型名
fn value_type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

/// 辅助函数：根据参数列表生成 ToolSchema
///
/// # 参数
/// - `name`: 工具名称
/// - `description`: 工具描述
/// - `params`: 参数列表，每项为 (名称, 类型, 是否必填)
pub fn generate_tool_schema(
    name: &str,
    description: &str,
    params: &[(&str, &str, bool)],
) -> ToolSchema {
    let mut properties = serde_json::Map::new();
    let mut required = Vec::new();

    for &(param_name, param_type, is_required) in params {
        properties.insert(
            param_name.to_string(),
            json!({ "type": param_type }),
        );
        if is_required {
            required.push(param_name.to_string());
        }
    }

    let input_schema = json!({
        "type": "object",
        "properties": properties,
        "required": &required,
    });

    ToolSchema {
        name: name.to_string(),
        description: description.to_string(),
        input_schema,
        output_schema: None,
        required_fields: required,
        is_read_only: false,
    }
}

/// 返回所有内置工具的 Schema 定义
pub fn builtin_tool_schemas() -> Vec<ToolSchema> {
    vec![
        // Bash
        {
            let mut s = generate_tool_schema(
                "Bash",
                "执行 Bash 命令并返回输出",
                &[
                    ("command", "string", true),
                    ("description", "string", true),
                    ("timeout", "number", false),
                    ("run_in_background", "boolean", false),
                ],
            );
            s.is_read_only = false;
            s
        },
        // Read
        {
            let mut s = generate_tool_schema(
                "Read",
                "读取文件内容",
                &[
                    ("file_path", "string", true),
                    ("offset", "number", false),
                    ("limit", "number", false),
                    ("pages", "string", false),
                ],
            );
            s.is_read_only = true;
            s
        },
        // Write
        generate_tool_schema(
            "Write",
            "写入文件内容（完整覆盖）",
            &[
                ("file_path", "string", true),
                ("content", "string", true),
            ],
        ),
        // Edit
        generate_tool_schema(
            "Edit",
            "精确字符串替换编辑文件",
            &[
                ("file_path", "string", true),
                ("old_string", "string", true),
                ("new_string", "string", true),
                ("replace_all", "boolean", false),
            ],
        ),
        // Glob
        {
            let mut s = generate_tool_schema(
                "Glob",
                "文件名 Glob 匹配搜索",
                &[
                    ("pattern", "string", true),
                    ("path", "string", false),
                ],
            );
            s.is_read_only = true;
            s
        },
        // Grep
        {
            let mut s = generate_tool_schema(
                "Grep",
                "文件内容正则搜索",
                &[
                    ("pattern", "string", true),
                    ("path", "string", false),
                    ("glob", "string", false),
                    ("output_mode", "string", false),
                ],
            );
            s.is_read_only = true;
            s
        },
        // WebSearch
        {
            let mut s = generate_tool_schema(
                "WebSearch",
                "搜索互联网",
                &[("query", "string", true)],
            );
            s.is_read_only = true;
            s
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_generate_tool_schema() {
        let schema = generate_tool_schema(
            "TestTool",
            "A test tool",
            &[("name", "string", true), ("count", "number", false)],
        );
        assert_eq!(schema.name, "TestTool");
        assert_eq!(schema.required_fields, vec!["name"]);
        assert!(schema.input_schema["properties"]["name"]["type"] == "string");
    }

    #[test]
    fn test_validate_tool_input_valid() {
        let schema = generate_tool_schema(
            "Test",
            "test",
            &[("command", "string", true)],
        );
        let input = json!({"command": "ls -la"});
        let errors = validate_tool_input(&schema, &input);
        assert!(errors.is_empty());
    }

    #[test]
    fn test_validate_tool_input_missing_required() {
        let schema = generate_tool_schema(
            "Test",
            "test",
            &[("command", "string", true)],
        );
        let input = json!({});
        let errors = validate_tool_input(&schema, &input);
        assert!(!errors.is_empty());
        assert!(errors[0].contains("command"));
    }

    #[test]
    fn test_validate_tool_input_wrong_type() {
        let schema = generate_tool_schema(
            "Test",
            "test",
            &[("command", "string", true)],
        );
        let input = json!({"command": 123});
        let errors = validate_tool_input(&schema, &input);
        assert!(!errors.is_empty());
        assert!(errors[0].contains("类型错误"));
    }

    #[test]
    fn test_validate_tool_input_not_object() {
        let schema = generate_tool_schema("Test", "test", &[]);
        let input = json!("not an object");
        let errors = validate_tool_input(&schema, &input);
        assert!(!errors.is_empty());
    }

    #[test]
    fn test_builtin_tool_schemas_not_empty() {
        let schemas = builtin_tool_schemas();
        assert!(schemas.len() >= 7);
        // 确保 Bash 存在
        assert!(schemas.iter().any(|s| s.name == "Bash"));
        // 确保 Read 是只读
        let read = schemas.iter().find(|s| s.name == "Read").unwrap();
        assert!(read.is_read_only);
    }

    #[test]
    fn test_builtin_schemas_have_required_fields() {
        for schema in builtin_tool_schemas() {
            assert!(!schema.name.is_empty());
            assert!(!schema.description.is_empty());
            assert!(schema.input_schema.is_object());
        }
    }
}
