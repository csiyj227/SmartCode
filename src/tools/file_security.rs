use std::path::{Path, PathBuf};

/// 文件路径安全校验
///
/// 检查文件路径是否安全，防止访问系统关键目录和敏感文件。
/// 包括路径遍历攻击防护、符号链接逃逸检测、系统目录保护。
pub struct FilePathValidator;

/// 系统关键目录（禁止写入）
const SYSTEM_DIRS: &[&str] = &[
    "/bin", "/sbin", "/usr/bin", "/usr/sbin", "/usr/lib",
    "/System", "/Library/System",
    "/boot", "/dev", "/proc", "/sys",
];

/// 敏感文件模式（写入时警告）
const SENSITIVE_PATTERNS: &[&str] = &[
    ".env",
    ".env.local",
    ".env.production",
    ".env.staging",
    "id_rsa",
    "id_ed25519",
    "id_ecdsa",
    "id_dsa",
    ".pem",
    ".key",
    ".p12",
    ".pfx",
    "credentials.json",
    "service_account.json",
    ".npmrc",
    ".pypirc",
    ".docker/config.json",
    "kubeconfig",
    ".kube/config",
    "token.json",
    "secrets.yaml",
    "secrets.yml",
];

/// 禁止出现在路径中的模式（路径遍历攻击）
const TRAVERSAL_PATTERNS: &[&str] = &[
    "../",
    "..\\",
    "%2e%2e",
    "%2e%2e%2f",
    "..%2f",
    "..%5c",
];

impl FilePathValidator {
    /// 校验文件路径是否安全
    ///
    /// - `path`: 原始路径字符串
    /// - `cwd`: 当前工作目录
    /// - `is_write`: 是否为写操作（写操作检查更严格）
    ///
    /// 返回规范化后的绝对路径，或错误信息。
    pub fn validate(path: &str, cwd: &str, is_write: bool) -> Result<PathBuf, String> {
        // 基础检查：空路径
        if path.trim().is_empty() {
            return Err("文件路径不能为空".to_string());
        }

        // 路径遍历攻击检测
        let lower_path = path.to_lowercase();
        for pattern in TRAVERSAL_PATTERNS {
            if lower_path.contains(pattern) {
                return Err(format!("检测到路径遍历攻击模式: {}", pattern));
            }
        }

        // 检查空字节注入（null byte injection）
        if path.contains('\0') {
            return Err("路径中包含空字节（null byte injection）".to_string());
        }

        let path = Path::new(path);

        // 转为绝对路径
        let abs_path = if path.is_absolute() {
            path.to_path_buf()
        } else {
            Path::new(cwd).join(path)
        };

        // 尝试规范化（解析符号链接）
        // 对于不存在的文件（新建场景），使用父目录的规范路径
        let canonical = if abs_path.exists() {
            abs_path.canonicalize().map_err(|e| format!("路径解析失败: {}", e))?
        } else if let Some(parent) = abs_path.parent() {
            if parent.exists() {
                let canonical_parent = parent.canonicalize()
                    .map_err(|e| format!("父目录解析失败: {}", e))?;
                canonical_parent.join(abs_path.file_name().unwrap_or_default())
            } else {
                abs_path.clone()
            }
        } else {
            abs_path.clone()
        };

        let canonical_str = canonical.to_string_lossy();

        // 符号链接逃逸检测：如果规范化后的路径与原始绝对路径差异很大，可能是符号链接逃逸
        if is_write && abs_path.exists() {
            let abs_str = abs_path.to_string_lossy();
            // 检查规范化路径是否仍在工作目录范围内
            let cwd_canonical = Path::new(cwd).canonicalize()
                .unwrap_or_else(|_| PathBuf::from(cwd));
            let cwd_str = cwd_canonical.to_string_lossy();

            // 如果原始路径在 cwd 内，但规范化后逃逸到 cwd 外，拦截
            if abs_str.starts_with(cwd) && !canonical_str.starts_with(cwd_str.as_ref()) {
                tracing::warn!(
                    "检测到符号链接逃逸: {} -> {}",
                    abs_str, canonical_str
                );
                return Err(format!(
                    "符号链接指向工作目录外: {} -> {}",
                    abs_str, canonical_str
                ));
            }
        }

        // 检查系统目录（写操作禁止，读操作允许）
        if is_write {
            for dir in SYSTEM_DIRS {
                if canonical_str.starts_with(dir) {
                    return Err(format!("禁止写入系统目录: {}", dir));
                }
            }
        }

        // 检查敏感文件（写操作警告）
        if is_write {
            let filename = canonical
                .file_name()
                .map(|f| f.to_string_lossy().to_string())
                .unwrap_or_default();

            for pattern in SENSITIVE_PATTERNS {
                if filename.contains(pattern) {
                    tracing::warn!("写入敏感文件: {}", canonical_str);
                    // 不阻止，但记录警告（权限系统会进一步处理）
                    break;
                }
            }
        }

        Ok(canonical)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_empty_path() {
        assert!(FilePathValidator::validate("", "/tmp", false).is_err());
    }

    #[test]
    fn test_spaces_only_path() {
        assert!(FilePathValidator::validate("  \t  ", "/tmp", false).is_err());
    }

    #[test]
    fn test_null_byte() {
        assert!(FilePathValidator::validate("foo\0bar", "/tmp", false).is_err());
    }

    #[test]
    fn test_dot_dot_slash() {
        assert!(FilePathValidator::validate("../etc/passwd", "/home/user", false).is_err());
    }

    #[test]
    fn test_dot_dot_backslash() {
        assert!(FilePathValidator::validate("..\\windows\\system32", "/home", false).is_err());
    }

    #[test]
    fn test_url_encoded_traversal() {
        assert!(FilePathValidator::validate("%2e%2e/etc/passwd", "/home", false).is_err());
        assert!(FilePathValidator::validate("..%2f/etc/passwd", "/home", false).is_err());
        assert!(FilePathValidator::validate("..%5c/windows", "/home", false).is_err());
    }

    #[test]
    fn test_system_dir_write_protection() {
        let system_dirs = ["/bin/test", "/sbin/x", "/usr/bin/y", "/usr/sbin/z", "/usr/lib/a"];
        for path in &system_dirs {
            let r = FilePathValidator::validate(path, "/tmp", true);
            assert!(r.is_err(), "应该阻止写入 {}", path);
        }
    }

    #[test]
    fn test_system_dir_read_ok() {
        // /usr/bin/ls 在 macOS/Linux 上通常存在
        let r = FilePathValidator::validate("/usr/bin/ls", "/tmp", false);
        assert!(r.is_ok(), "应该允许读取系统目录");
    }

    #[test]
    fn test_normal_absolute_path() {
        let r = FilePathValidator::validate("/tmp/test_file.txt", "/tmp", false);
        assert!(r.is_ok());
    }

    #[test]
    fn test_relative_path_becomes_absolute() {
        let r = FilePathValidator::validate("myfile.rs", "/tmp", false);
        assert!(r.is_ok());
        assert!(r.unwrap().is_absolute());
    }

    #[test]
    fn test_sensitive_file_patterns_are_defined() {
        // 验证常见的敏感文件模式存在
        assert!(SENSITIVE_PATTERNS.contains(&".env"));
        assert!(SENSITIVE_PATTERNS.contains(&"id_rsa"));
        assert!(SENSITIVE_PATTERNS.contains(&"credentials.json"));
        assert!(SENSITIVE_PATTERNS.contains(&".key"));
        assert!(SENSITIVE_PATTERNS.contains(&"secrets.yaml"));
    }

    #[test]
    fn test_traversal_patterns_comprehensive() {
        assert!(TRAVERSAL_PATTERNS.len() >= 5);
        assert!(TRAVERSAL_PATTERNS.contains(&"../"));
        assert!(TRAVERSAL_PATTERNS.contains(&"..\\"));
    }
}
