//! 配置 schema 定义与校验
//!
//! 提供 SmartCode 配置文件的结构化定义、校验和合并功能。

use serde::{Deserialize, Serialize};

use super::hooks::ValidationError;

/// SmartCode 配置 schema
///
/// 定义所有可用的配置项。使用 `deny_unknown_fields` 确保
/// 不会出现拼写错误的配置键。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingsSchema {
    /// 默认模型（如 "smartcode-sonnet-4-6"）
    #[serde(default)]
    pub model: Option<String>,
    /// 默认提供者（如 "anthropic", "openai"）
    #[serde(default)]
    pub provider: Option<String>,
    /// 权限模式（如 "strict", "permissive"）
    #[serde(default)]
    pub permission_mode: Option<String>,
    /// 最大预算（USD）
    #[serde(default)]
    pub max_budget_usd: Option<f64>,
    /// API base URL 覆盖
    #[serde(default)]
    pub base_url: Option<String>,
    /// 最大输出 token 数
    #[serde(default)]
    pub max_tokens: Option<u32>,
    /// 自定义系统提示词
    #[serde(default)]
    pub custom_system_prompt: Option<String>,
    /// 主题（如 "dark", "light"）
    #[serde(default)]
    pub theme: Option<String>,
    /// 语言（如 "zh-CN", "en-US"）
    #[serde(default)]
    pub language: Option<String>,
    /// 是否启用 Vim 模式
    #[serde(default)]
    pub vim_mode: Option<bool>,
    /// 是否启用思考模式
    #[serde(default)]
    pub thinking_enabled: Option<bool>,
    /// 禁用的工具列表
    #[serde(default)]
    pub disabled_tools: Option<Vec<String>>,
    /// 权限规则（自定义 JSON 结构）
    #[serde(default)]
    pub permissions: Option<serde_json::Value>,
    /// Hook 配置（参见 hooks 模块）
    #[serde(default)]
    pub hooks: Option<serde_json::Value>,
    /// MCP 服务器配置
    #[serde(default)]
    pub mcp_servers: Option<serde_json::Value>,
}

/// 校验设置
///
/// 接受一个 JSON 值，校验其是否符合 SettingsSchema 定义。
/// 如果包含 hooks 字段，会额外调用 hooks 校验。
///
/// # 参数
/// - `raw`: 原始 JSON 配置
///
/// # 返回
/// 校验通过返回解析后的 `SettingsSchema`，否则返回校验错误列表。
pub fn validate_settings(
    raw: &serde_json::Value,
) -> Result<SettingsSchema, Vec<ValidationError>> {
    let mut errors = Vec::new();

    // 先尝试反序列化以检查未知字段
    let settings: SettingsSchema = match serde_json::from_value(raw.clone()) {
        Ok(s) => s,
        Err(e) => {
            errors.push(ValidationError {
                path: "settings".to_string(),
                message: format!("配置解析失败: {}", e),
            });
            return Err(errors);
        }
    };

    // 校验 max_budget_usd
    if let Some(budget) = settings.max_budget_usd {
        if budget <= 0.0 {
            errors.push(ValidationError {
                path: "settings.max_budget_usd".to_string(),
                message: "预算必须大于 0".to_string(),
            });
        }
    }

    // 校验 max_tokens
    if let Some(tokens) = settings.max_tokens {
        if tokens == 0 {
            errors.push(ValidationError {
                path: "settings.max_tokens".to_string(),
                message: "max_tokens 必须大于 0".to_string(),
            });
        }
    }

    // 校验 hooks（如果存在）
    if let Some(ref hooks_value) = settings.hooks {
        if let Err(hook_errors) = super::hooks::validate_hooks(hooks_value) {
            errors.extend(hook_errors);
        }
    }

    // 校验 permission_mode（如果存在）
    if let Some(ref mode) = settings.permission_mode {
        let valid_modes = ["strict", "permissive", "default"];
        if !valid_modes.contains(&mode.as_str()) {
            errors.push(ValidationError {
                path: "settings.permission_mode".to_string(),
                message: format!(
                    "无效的权限模式: '{}', 合法值: {}",
                    mode,
                    valid_modes.join(", ")
                ),
            });
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    Ok(settings)
}

/// 合并两个设置（overlay 覆盖 base）
///
/// 对于每个字段，如果 overlay 中有值则使用 overlay 的值，
/// 否则保留 base 的值。
///
/// # 参数
/// - `base`: 基础设置
/// - `overlay`: 覆盖设置
///
/// # 返回
/// 合并后的设置
pub fn merge_settings(base: &SettingsSchema, overlay: &SettingsSchema) -> SettingsSchema {
    SettingsSchema {
        model: overlay.model.clone().or_else(|| base.model.clone()),
        provider: overlay.provider.clone().or_else(|| base.provider.clone()),
        permission_mode: overlay
            .permission_mode
            .clone()
            .or_else(|| base.permission_mode.clone()),
        max_budget_usd: overlay.max_budget_usd.or(base.max_budget_usd),
        base_url: overlay.base_url.clone().or_else(|| base.base_url.clone()),
        max_tokens: overlay.max_tokens.or(base.max_tokens),
        custom_system_prompt: overlay
            .custom_system_prompt
            .clone()
            .or_else(|| base.custom_system_prompt.clone()),
        theme: overlay.theme.clone().or_else(|| base.theme.clone()),
        language: overlay.language.clone().or_else(|| base.language.clone()),
        vim_mode: overlay.vim_mode.or(base.vim_mode),
        thinking_enabled: overlay.thinking_enabled.or(base.thinking_enabled),
        disabled_tools: overlay
            .disabled_tools
            .clone()
            .or_else(|| base.disabled_tools.clone()),
        permissions: overlay
            .permissions
            .clone()
            .or_else(|| base.permissions.clone()),
        hooks: overlay.hooks.clone().or_else(|| base.hooks.clone()),
        mcp_servers: overlay
            .mcp_servers
            .clone()
            .or_else(|| base.mcp_servers.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_validate_settings_empty() {
        let raw = json!({});
        let result = validate_settings(&raw);
        assert!(result.is_ok());
    }

    #[test]
    fn test_validate_settings_full() {
        let raw = json!({
            "model": "smartcode-sonnet-4-6",
            "provider": "anthropic",
            "permission_mode": "strict",
            "max_budget_usd": 10.0,
            "base_url": "https://api.example.com",
            "max_tokens": 4096,
            "custom_system_prompt": "You are helpful",
            "theme": "dark",
            "language": "zh-CN",
            "vim_mode": true,
            "thinking_enabled": false,
            "disabled_tools": ["Bash"],
            "permissions": {},
            "hooks": {},
            "mcp_servers": {}
        });
        let result = validate_settings(&raw);
        assert!(result.is_ok());
        let settings = result.unwrap();
        assert_eq!(settings.model.as_deref(), Some("smartcode-sonnet-4-6"));
        assert_eq!(settings.max_tokens, Some(4096));
    }

    #[test]
    fn test_validate_settings_unknown_field() {
        let raw = json!({
            "unknown_field": "value"
        });
        let result = validate_settings(&raw);
        assert!(result.is_err());
    }

    #[test]
    fn test_validate_settings_negative_budget() {
        let raw = json!({
            "max_budget_usd": -5.0
        });
        let result = validate_settings(&raw);
        assert!(result.is_err());
        let errors = result.unwrap_err();
        assert!(errors.iter().any(|e| e.message.contains("预算")));
    }

    #[test]
    fn test_validate_settings_zero_tokens() {
        let raw = json!({
            "max_tokens": 0
        });
        let result = validate_settings(&raw);
        assert!(result.is_err());
        let errors = result.unwrap_err();
        assert!(errors.iter().any(|e| e.message.contains("max_tokens")));
    }

    #[test]
    fn test_validate_settings_invalid_permission_mode() {
        let raw = json!({
            "permission_mode": "yolo"
        });
        let result = validate_settings(&raw);
        assert!(result.is_err());
        let errors = result.unwrap_err();
        assert!(errors.iter().any(|e| e.message.contains("权限模式")));
    }

    #[test]
    fn test_validate_settings_with_invalid_hooks() {
        let raw = json!({
            "hooks": {
                "invalid_event": []
            }
        });
        let result = validate_settings(&raw);
        assert!(result.is_err());
    }

    #[test]
    fn test_merge_settings_overlay_wins() {
        let base = SettingsSchema {
            model: Some("smartcode-haiku-4-5".to_string()),
            max_budget_usd: Some(5.0),
            theme: Some("light".to_string()),
            ..Default::default()
        };
        let overlay = SettingsSchema {
            model: Some("smartcode-sonnet-4-6".to_string()),
            language: Some("zh-CN".to_string()),
            ..Default::default()
        };

        let merged = merge_settings(&base, &overlay);
        // overlay 有值，使用 overlay
        assert_eq!(merged.model.as_deref(), Some("smartcode-sonnet-4-6"));
        // overlay 无值，保留 base
        assert_eq!(merged.max_budget_usd, Some(5.0));
        assert_eq!(merged.theme.as_deref(), Some("light"));
        // overlay 有值，base 无值
        assert_eq!(merged.language.as_deref(), Some("zh-CN"));
    }

    #[test]
    fn test_merge_settings_both_empty() {
        let base = SettingsSchema::default();
        let overlay = SettingsSchema::default();
        let merged = merge_settings(&base, &overlay);
        assert!(merged.model.is_none());
        assert!(merged.provider.is_none());
    }

    #[test]
    fn test_settings_serde_roundtrip() {
        let settings = SettingsSchema {
            model: Some("smartcode-sonnet-4-6".to_string()),
            max_budget_usd: Some(10.0),
            vim_mode: Some(true),
            disabled_tools: Some(vec!["Bash".to_string()]),
            ..Default::default()
        };
        let json = serde_json::to_value(&settings).unwrap();
        let deserialized: SettingsSchema = serde_json::from_value(json).unwrap();
        assert_eq!(deserialized.model, settings.model);
        assert_eq!(deserialized.max_budget_usd, settings.max_budget_usd);
        assert_eq!(deserialized.vim_mode, settings.vim_mode);
    }
}
