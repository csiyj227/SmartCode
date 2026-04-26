//! 配置文件 Schema
//!
//! 提供通用的配置 schema 定义、校验和默认值生成功能。

use serde_json::{json, Value};

/// 字段类型枚举
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldType {
    /// 字符串
    String,
    /// 数字（整数或浮点数）
    Number,
    /// 布尔值
    Boolean,
    /// 数组
    Array,
    /// 对象
    Object,
}

impl FieldType {
    /// 返回对应的 JSON Schema 类型名称
    pub fn as_json_type(&self) -> &'static str {
        match self {
            FieldType::String => "string",
            FieldType::Number => "number",
            FieldType::Boolean => "boolean",
            FieldType::Array => "array",
            FieldType::Object => "object",
        }
    }

    /// 检查 JSON 值是否匹配此类型
    pub fn matches(&self, value: &Value) -> bool {
        match self {
            FieldType::String => value.is_string(),
            FieldType::Number => value.is_number(),
            FieldType::Boolean => value.is_boolean(),
            FieldType::Array => value.is_array(),
            FieldType::Object => value.is_object(),
        }
    }
}

/// 配置字段定义
#[derive(Debug, Clone)]
pub struct ConfigField {
    /// 字段名称
    pub name: String,
    /// 字段类型
    pub field_type: FieldType,
    /// 是否必填
    pub required: bool,
    /// 默认值（可选）
    pub default: Option<Value>,
    /// 字段说明
    pub description: String,
    /// 对应的环境变量名（可选）
    pub env_var: Option<String>,
}

/// 配置 Schema
#[derive(Debug, Clone)]
pub struct ConfigSchema {
    /// 所有字段定义
    pub fields: Vec<ConfigField>,
}

/// 校验配置是否符合 schema
///
/// 返回错误信息列表，空列表表示校验通过。
pub fn validate_config(schema: &ConfigSchema, config: &Value) -> Vec<String> {
    let mut errors = Vec::new();

    let obj = match config.as_object() {
        Some(o) => o,
        None => {
            errors.push("配置必须是 JSON 对象".to_string());
            return errors;
        }
    };

    for field in &schema.fields {
        match obj.get(&field.name) {
            Some(value) => {
                // 类型校验
                if !field.field_type.matches(value) {
                    errors.push(format!(
                        "字段 '{}' 类型错误: 期望 {}, 实际为 {}",
                        field.name,
                        field.field_type.as_json_type(),
                        json_type_name(value),
                    ));
                }
            }
            None => {
                if field.required {
                    errors.push(format!("缺少必填字段: '{}'", field.name));
                }
            }
        }
    }

    // 检查未知字段
    let known_names: Vec<&str> = schema.fields.iter().map(|f| f.name.as_str()).collect();
    for key in obj.keys() {
        if !known_names.contains(&key.as_str()) {
            errors.push(format!("未知的配置字段: '{}'", key));
        }
    }

    errors
}

/// 辅助函数：获取 JSON 值的类型名称
fn json_type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

/// 根据 schema 生成包含所有默认值的配置
pub fn generate_default_config(schema: &ConfigSchema) -> Value {
    let mut obj = serde_json::Map::new();

    for field in &schema.fields {
        if let Some(ref default_val) = field.default {
            obj.insert(field.name.clone(), default_val.clone());
        }
    }

    Value::Object(obj)
}

/// SmartCode 主配置的 Schema 定义
pub fn app_config_schema() -> ConfigSchema {
    ConfigSchema {
        fields: vec![
            ConfigField {
                name: "model".into(),
                field_type: FieldType::String,
                required: false,
                default: Some(json!("smartcode-sonnet-4-6")),
                description: "默认使用的 LLM 模型".into(),
                env_var: Some("SMARTCODE_MODEL".into()),
            },
            ConfigField {
                name: "provider".into(),
                field_type: FieldType::String,
                required: false,
                default: Some(json!("anthropic")),
                description: "默认 LLM 提供者".into(),
                env_var: Some("SMARTCODE_PROVIDER".into()),
            },
            ConfigField {
                name: "permission_mode".into(),
                field_type: FieldType::String,
                required: false,
                default: Some(json!("default")),
                description: "权限模式 (strict / permissive / default)".into(),
                env_var: None,
            },
            ConfigField {
                name: "max_budget_usd".into(),
                field_type: FieldType::Number,
                required: false,
                default: None,
                description: "最大预算（USD）".into(),
                env_var: None,
            },
            ConfigField {
                name: "base_url".into(),
                field_type: FieldType::String,
                required: false,
                default: None,
                description: "API base URL 覆盖".into(),
                env_var: Some("SMARTCODE_BASE_URL".into()),
            },
            ConfigField {
                name: "max_tokens".into(),
                field_type: FieldType::Number,
                required: false,
                default: None,
                description: "最大输出 token 数".into(),
                env_var: None,
            },
            ConfigField {
                name: "theme".into(),
                field_type: FieldType::String,
                required: false,
                default: Some(json!("dark")),
                description: "界面主题 (dark / light)".into(),
                env_var: None,
            },
            ConfigField {
                name: "language".into(),
                field_type: FieldType::String,
                required: false,
                default: Some(json!("en-US")),
                description: "界面语言".into(),
                env_var: None,
            },
            ConfigField {
                name: "vim_mode".into(),
                field_type: FieldType::Boolean,
                required: false,
                default: Some(json!(false)),
                description: "是否启用 Vim 模式".into(),
                env_var: None,
            },
            ConfigField {
                name: "thinking_enabled".into(),
                field_type: FieldType::Boolean,
                required: false,
                default: Some(json!(true)),
                description: "是否启用思考模式".into(),
                env_var: None,
            },
            ConfigField {
                name: "disabled_tools".into(),
                field_type: FieldType::Array,
                required: false,
                default: Some(json!([])),
                description: "禁用的工具列表".into(),
                env_var: None,
            },
            ConfigField {
                name: "hooks".into(),
                field_type: FieldType::Object,
                required: false,
                default: Some(json!({})),
                description: "Hook 配置".into(),
                env_var: None,
            },
            ConfigField {
                name: "mcp_servers".into(),
                field_type: FieldType::Object,
                required: false,
                default: Some(json!({})),
                description: "MCP 服务器配置".into(),
                env_var: None,
            },
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_field_type_matches() {
        assert!(FieldType::String.matches(&json!("hello")));
        assert!(FieldType::Number.matches(&json!(42)));
        assert!(FieldType::Boolean.matches(&json!(true)));
        assert!(FieldType::Array.matches(&json!([])));
        assert!(FieldType::Object.matches(&json!({})));
        assert!(!FieldType::String.matches(&json!(42)));
        assert!(!FieldType::Number.matches(&json!("hello")));
    }

    #[test]
    fn test_validate_config_valid() {
        let schema = app_config_schema();
        let config = json!({
            "model": "smartcode-sonnet-4-6",
            "theme": "dark",
            "vim_mode": false
        });
        let errors = validate_config(&schema, &config);
        assert!(errors.is_empty(), "errors: {:?}", errors);
    }

    #[test]
    fn test_validate_config_wrong_type() {
        let schema = app_config_schema();
        let config = json!({
            "model": 123
        });
        let errors = validate_config(&schema, &config);
        assert!(errors.iter().any(|e| e.contains("类型错误")));
    }

    #[test]
    fn test_validate_config_unknown_field() {
        let schema = app_config_schema();
        let config = json!({
            "totally_unknown": true
        });
        let errors = validate_config(&schema, &config);
        assert!(errors.iter().any(|e| e.contains("未知的配置字段")));
    }

    #[test]
    fn test_generate_default_config() {
        let schema = app_config_schema();
        let defaults = generate_default_config(&schema);
        assert_eq!(defaults["model"], "smartcode-sonnet-4-6");
        assert_eq!(defaults["provider"], "anthropic");
        assert_eq!(defaults["theme"], "dark");
        assert_eq!(defaults["vim_mode"], false);
        assert_eq!(defaults["thinking_enabled"], true);
        // max_budget_usd has no default, should be absent
        assert!(defaults.get("max_budget_usd").is_none());
    }

    #[test]
    fn test_validate_config_not_object() {
        let schema = app_config_schema();
        let config = json!("not an object");
        let errors = validate_config(&schema, &config);
        assert!(!errors.is_empty());
    }

    #[test]
    fn test_app_config_schema_has_env_vars() {
        let schema = app_config_schema();
        let with_env: Vec<&ConfigField> = schema
            .fields
            .iter()
            .filter(|f| f.env_var.is_some())
            .collect();
        assert!(with_env.len() >= 3);
    }

    #[test]
    fn test_validate_config_required_field() {
        // Build a schema with a required field
        let schema = ConfigSchema {
            fields: vec![ConfigField {
                name: "api_key".into(),
                field_type: FieldType::String,
                required: true,
                default: None,
                description: "API key".into(),
                env_var: None,
            }],
        };
        let config = json!({});
        let errors = validate_config(&schema, &config);
        assert!(errors.iter().any(|e| e.contains("api_key")));
    }
}
