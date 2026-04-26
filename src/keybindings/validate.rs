//! 键绑定配置校验

use super::reserved;
use super::parser;

/// 校验错误
#[derive(Debug)]
pub struct KeybindingValidationError {
    /// 出错的键
    pub key: String,
    /// 错误信息
    pub message: String,
}

/// 校验键绑定配置
pub fn validate_keybinding_config(
    config: &serde_json::Value,
) -> Vec<KeybindingValidationError> {
    let mut errors = Vec::new();

    let obj = match config.as_object() {
        Some(o) => o,
        None => {
            errors.push(KeybindingValidationError {
                key: "".into(),
                message: "\u{952E}\u{7ED1}\u{5B9A}\u{914D}\u{7F6E}\u{5FC5}\u{987B}\u{662F}\u{5BF9}\u{8C61}".into(),
            });
            return errors;
        }
    };

    for (key_str, action_val) in obj {
        // 检查键是否可解析
        match parser::parse_keybinding(key_str) {
            Ok(seq) => {
                // 检查是否为保留键
                if reserved::is_reserved(&seq) {
                    errors.push(KeybindingValidationError {
                        key: key_str.clone(),
                        message: format!(
                            "'{}' \u{662F}\u{4FDD}\u{7559}\u{5FEB}\u{6377}\u{952E}\u{FF0C}\u{4E0D}\u{53EF}\u{8986}\u{76D6}",
                            key_str
                        ),
                    });
                }
            }
            Err(e) => {
                errors.push(KeybindingValidationError {
                    key: key_str.clone(),
                    message: format!("\u{65E0}\u{6548}\u{952E}: {}", e),
                });
            }
        }

        // 检查 action 是否为字符串
        if !action_val.is_string() {
            errors.push(KeybindingValidationError {
                key: key_str.clone(),
                message: "\u{64CD}\u{4F5C}\u{503C}\u{5FC5}\u{987B}\u{662F}\u{5B57}\u{7B26}\u{4E32}".into(),
            });
        }
    }

    errors
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_valid_config() {
        let config = serde_json::json!({ "ctrl+k": "compact" });
        let errors = validate_keybinding_config(&config);
        assert!(errors.is_empty());
    }

    #[test]
    fn test_invalid_key() {
        let config = serde_json::json!({ "not_a_key+++": "compact" });
        let errors = validate_keybinding_config(&config);
        assert!(!errors.is_empty());
    }

    #[test]
    fn test_reserved_key() {
        let config = serde_json::json!({ "ctrl+c": "compact" });
        let errors = validate_keybinding_config(&config);
        assert!(errors.iter().any(|e| e.message.contains("\u{4FDD}\u{7559}")));
    }

    #[test]
    fn test_not_object() {
        let config = serde_json::json!("not an object");
        let errors = validate_keybinding_config(&config);
        assert!(!errors.is_empty());
    }

    #[test]
    fn test_action_not_string() {
        let config = serde_json::json!({ "ctrl+k": 42 });
        let errors = validate_keybinding_config(&config);
        assert!(errors.iter().any(|e| e.message.contains("\u{5B57}\u{7B26}\u{4E32}")));
    }
}
