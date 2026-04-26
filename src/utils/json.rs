//! JSON utilities: extraction, merging, flattening.

use serde_json::Value;
use std::collections::HashMap;

/// Extract the first JSON object or array from text.
pub fn extract_json(text: &str) -> Option<Value> {
    // Try to find opening brace or bracket
    for (i, ch) in text.char_indices() {
        if ch == '{' || ch == '[' {
            let closing = if ch == '{' { '}' } else { ']' };
            let mut depth = 0;
            let mut in_string = false;
            let mut escape = false;
            for (j, c) in text[i..].char_indices() {
                if escape {
                    escape = false;
                    continue;
                }
                if c == '\\' && in_string {
                    escape = true;
                    continue;
                }
                if c == '"' {
                    in_string = !in_string;
                    continue;
                }
                if in_string {
                    continue;
                }
                if c == ch {
                    depth += 1;
                } else if c == closing {
                    depth -= 1;
                    if depth == 0 {
                        let candidate = &text[i..i + j + 1];
                        if let Ok(value) = serde_json::from_str(candidate) {
                            return Some(value);
                        }
                        break;
                    }
                }
            }
        }
    }
    None
}

/// Extract a ```json ... ``` code block from markdown text.
pub fn extract_json_block(text: &str) -> Option<String> {
    let start_marker = "```json";
    let start = text.find(start_marker)?;
    let content_start = start + start_marker.len();
    let rest = &text[content_start..];
    let end = rest.find("```")?;
    Some(rest[..end].trim().to_string())
}

/// Pretty-print a JSON value.
pub fn pretty_print(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
}

/// Deep merge two JSON values. `overlay` values take precedence.
/// Objects are recursively merged; all other types are replaced.
pub fn merge_json(base: &Value, overlay: &Value) -> Value {
    match (base, overlay) {
        (Value::Object(base_map), Value::Object(overlay_map)) => {
            let mut result = base_map.clone();
            for (key, overlay_val) in overlay_map {
                let merged = if let Some(base_val) = result.get(key) {
                    merge_json(base_val, overlay_val)
                } else {
                    overlay_val.clone()
                };
                result.insert(key.clone(), merged);
            }
            Value::Object(result)
        }
        (_, overlay) => overlay.clone(),
    }
}

/// JSON Pointer lookup (RFC 6901). Pointer like "/foo/bar/0".
pub fn json_pointer<'a>(value: &'a Value, pointer: &str) -> Option<&'a Value> {
    value.pointer(pointer)
}

/// Flatten a nested JSON value into dot-notation keys.
/// E.g. `{"a": {"b": 1}}` becomes `{"a.b": 1}`.
pub fn flatten_json(value: &Value) -> HashMap<String, Value> {
    let mut result = HashMap::new();
    flatten_recursive(value, String::new(), &mut result);
    result
}

fn flatten_recursive(value: &Value, prefix: String, result: &mut HashMap<String, Value>) {
    match value {
        Value::Object(map) => {
            for (key, val) in map {
                let new_key = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{}.{}", prefix, key)
                };
                flatten_recursive(val, new_key, result);
            }
        }
        Value::Array(arr) => {
            for (i, val) in arr.iter().enumerate() {
                let new_key = if prefix.is_empty() {
                    i.to_string()
                } else {
                    format!("{}.{}", prefix, i)
                };
                flatten_recursive(val, new_key, result);
            }
        }
        _ => {
            result.insert(prefix, value.clone());
        }
    }
}

/// Safely parse a JSON string into a typed value.
pub fn safe_parse<T: serde::de::DeserializeOwned>(s: &str) -> Option<T> {
    serde_json::from_str(s).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_extract_json_object() {
        let text = "Here is some JSON: {\"key\": \"value\"} and more text";
        let result = extract_json(text).unwrap();
        assert_eq!(result["key"], "value");
    }

    #[test]
    fn test_extract_json_array() {
        let text = " [1, 2, 3] end";
        let result = extract_json(text).unwrap();
        assert_eq!(result, json!([1, 2, 3]));
    }

    #[test]
    fn test_extract_json_none() {
        assert!(extract_json("no json here").is_none());
    }

    #[test]
    fn test_extract_json_block() {
        let text = "some text\n```json\n{\"a\": 1}\n```\nmore text";
        assert_eq!(extract_json_block(text).unwrap(), "{\"a\": 1}");
    }

    #[test]
    fn test_merge_json() {
        let base = json!({"a": 1, "b": {"c": 2, "d": 3}});
        let overlay = json!({"b": {"c": 99}, "e": 5});
        let result = merge_json(&base, &overlay);
        assert_eq!(result["a"], 1);
        assert_eq!(result["b"]["c"], 99);
        assert_eq!(result["b"]["d"], 3);
        assert_eq!(result["e"], 5);
    }

    #[test]
    fn test_json_pointer() {
        let val = json!({"a": {"b": [1, 2, 3]}});
        assert_eq!(json_pointer(&val, "/a/b/1"), Some(&json!(2)));
        assert!(json_pointer(&val, "/x/y").is_none());
    }

    #[test]
    fn test_flatten_json() {
        let val = json!({"a": {"b": 1}, "c": 2});
        let flat = flatten_json(&val);
        assert_eq!(flat["a.b"], json!(1));
        assert_eq!(flat["c"], json!(2));
    }

    #[test]
    fn test_safe_parse() {
        let v: Option<Vec<i32>> = safe_parse("[1,2,3]");
        assert_eq!(v.unwrap(), vec![1, 2, 3]);
        let v: Option<Vec<i32>> = safe_parse("invalid");
        assert!(v.is_none());
    }

    #[test]
    fn test_pretty_print() {
        let val = json!({"a": 1});
        let s = pretty_print(&val);
        assert!(s.contains("\"a\""));
        assert!(s.contains('1'));
    }
}
