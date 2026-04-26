//! Windows 路径验证
//!
//! 对标 CC: `tools/PowerShellTool/pathValidation.ts`

use std::path::Path;

/// 系统关键路径（不允许写入/删除）
const PROTECTED_PATHS: &[&str] = &[
    "C:\\Windows",
    "C:\\Windows\\System32",
    "C:\\Program Files",
    "C:\\Program Files (x86)",
    "C:\\ProgramData",
    "C:\\Users\\Default",
];

/// 路径验证结果
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathValidation {
    Safe,
    Protected(String),
    Invalid(String),
}

/// 验证路径是否可以安全操作
pub fn validate_path(path: &str) -> PathValidation {
    // 检查路径遍历
    if path.contains("..\\") || path.contains("../") {
        return PathValidation::Invalid("Path traversal detected".to_string());
    }

    // 规范化路径（简化处理）
    let normalized = path.replace('/', "\\");

    // 检查保护路径
    let upper = normalized.to_uppercase();
    for protected in PROTECTED_PATHS {
        if upper.starts_with(&protected.to_uppercase()) {
            return PathValidation::Protected(format!(
                "Path is under protected directory: {}",
                protected
            ));
        }
    }

    // 检查 UNC 路径
    if normalized.starts_with("\\\\") {
        return PathValidation::Invalid("UNC paths are not supported".to_string());
    }

    PathValidation::Safe
}

/// 检查路径是否为有效的 Windows 路径
pub fn is_valid_windows_path(path: &str) -> bool {
    if path.is_empty() {
        return false;
    }

    // 检查非法字符
    let illegal_chars = ['<', '>', '"', '|', '?', '*'];
    if path.chars().any(|c| illegal_chars.contains(&c)) {
        return false;
    }

    // 检查保留名称
    let reserved = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7",
        "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8",
        "LPT9",
    ];

    let filename = Path::new(path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("");

    if reserved.iter().any(|r| filename.eq_ignore_ascii_case(r)) {
        return false;
    }

    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_safe_path() {
        assert_eq!(validate_path("C:\\Users\\alice\\project"), PathValidation::Safe);
        assert_eq!(validate_path("D:\\work\\file.txt"), PathValidation::Safe);
    }

    #[test]
    fn test_protected_path() {
        assert!(matches!(
            validate_path("C:\\Windows\\System32\\drivers"),
            PathValidation::Protected(_)
        ));
    }

    #[test]
    fn test_traversal() {
        assert!(matches!(
            validate_path("C:\\Users\\..\\Windows\\System32"),
            PathValidation::Invalid(_)
        ));
    }

    #[test]
    fn test_valid_windows_path() {
        assert!(is_valid_windows_path("C:\\Users\\file.txt"));
        assert!(!is_valid_windows_path("C:\\Users\\file<>.txt"));
        assert!(!is_valid_windows_path("CON"));
        assert!(!is_valid_windows_path(""));
    }
}
