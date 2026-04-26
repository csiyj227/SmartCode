use async_trait::async_trait;
use serde_json::{json, Value};
use std::io::Write;
use crate::agent::context::ToolUseContext;
use crate::hooks::events::HookEvent;
use crate::hooks::executor::HookExecutor;
use crate::tools::r#trait::Tool;
use crate::tools::result::ToolResult;

pub struct FileWriteTool;

/// 文件行尾风格
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    CrLf,
}

/// 检测文件内容的行尾风格
fn detect_line_ending(content: &str) -> LineEnding {
    let crlf_count = content.matches("\r\n").count();
    let lf_count = content.matches('\n').count().saturating_sub(crlf_count);
    if crlf_count > lf_count {
        LineEnding::CrLf
    } else {
        LineEnding::Lf
    }
}

/// 检测已有文件的编码（从 BOM 判断）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FileEncoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
}

impl FileEncoding {
    fn detect(bytes: &[u8]) -> Self {
        if bytes.starts_with(&[0xFF, 0xFE]) {
            Self::Utf16Le
        } else if bytes.starts_with(&[0xFE, 0xFF]) {
            Self::Utf16Be
        } else if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
            Self::Utf8Bom
        } else {
            Self::Utf8
        }
    }

    /// 将 UTF-8 字符串编码为对应格式的字节
    fn encode(&self, content: &str) -> Vec<u8> {
        match self {
            Self::Utf8 => content.as_bytes().to_vec(),
            Self::Utf8Bom => {
                let mut bytes = vec![0xEF, 0xBB, 0xBF];
                bytes.extend_from_slice(content.as_bytes());
                bytes
            }
            Self::Utf16Le => {
                let mut bytes = vec![0xFF, 0xFE]; // BOM
                for code_unit in content.encode_utf16() {
                    bytes.extend_from_slice(&code_unit.to_le_bytes());
                }
                bytes
            }
            Self::Utf16Be => {
                let mut bytes = vec![0xFE, 0xFF]; // BOM
                for code_unit in content.encode_utf16() {
                    bytes.extend_from_slice(&code_unit.to_be_bytes());
                }
                bytes
            }
        }
    }

    fn name(&self) -> &str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8-BOM",
            Self::Utf16Le => "UTF-16LE",
            Self::Utf16Be => "UTF-16BE",
        }
    }
}

/// 原子写入：先写入临时文件，fsync 后 rename 覆盖目标文件
async fn atomic_write(target: &std::path::Path, data: &[u8]) -> anyhow::Result<()> {
    let parent = target.parent()
        .ok_or_else(|| anyhow::anyhow!("无法获取父目录"))?;

    let temp_path = parent.join(format!(
        ".smartcode-write-{}.tmp",
        uuid::Uuid::new_v4().as_simple()
    ));

    let temp_path_clone = temp_path.clone();
    let data_owned = data.to_vec();
    tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
        let mut file = std::fs::File::create(&temp_path_clone)?;
        file.write_all(&data_owned)?;
        file.sync_all()?;
        Ok(())
    }).await??;

    tokio::fs::rename(&temp_path, target).await?;

    Ok(())
}

/// 备份策略
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupStrategy {
    /// 不创建备份
    None,
    /// 创建 .bak 后缀备份
    DotBak,
    /// 创建带时间戳的备份
    Timestamped,
}

/// 创建文件备份
///
/// 根据策略在同一目录下创建备份文件。
/// 如果源文件不存在，静默返回 Ok。
pub async fn create_backup(path: &std::path::Path, strategy: BackupStrategy) -> anyhow::Result<Option<std::path::PathBuf>> {
    if strategy == BackupStrategy::None || !path.exists() {
        return Ok(None);
    }
    let backup_path = match strategy {
        BackupStrategy::DotBak => {
            let mut p = path.as_os_str().to_owned();
            p.push(".bak");
            std::path::PathBuf::from(p)
        }
        BackupStrategy::Timestamped => {
            let timestamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            let mut p = path.as_os_str().to_owned();
            p.push(format!(".{}.bak", timestamp));
            std::path::PathBuf::from(p)
        }
        BackupStrategy::None => unreachable!(),
    };
    tokio::fs::copy(path, &backup_path).await?;
    Ok(Some(backup_path))
}

/// 规范化换行符
///
/// 将内容中的行结束符统一为指定的风格。
pub fn normalize_newlines(content: &str, target: LineEnding) -> String {
    match target {
        LineEnding::Lf => {
            // 先统一去掉 \r\n -> \n，再去掉单独的 \r -> \n
            content.replace("\r\n", "\n").replace('\r', "\n")
        }
        LineEnding::CrLf => {
            // 先统一到 LF，再全部转 CRLF
            let lf_only = content.replace("\r\n", "\n").replace('\r', "\n");
            lf_only.replace('\n', "\r\n")
        }
    }
}

/// 保留文件权限（Unix）
///
/// 从源路径读取权限位，写入目标路径
#[cfg(unix)]
pub async fn preserve_permissions(
    source: &std::path::Path,
    target: &std::path::Path,
) -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let metadata = tokio::fs::metadata(source).await?;
    let permissions = metadata.permissions();
    tokio::fs::set_permissions(target, permissions.clone()).await?;
    tracing::trace!(
        "已保留文件权限: {} -> {} (mode: {:o})",
        source.display(),
        target.display(),
        permissions.mode()
    );
    Ok(())
}

/// 保留文件权限（非 Unix 平台，空操作）
#[cfg(not(unix))]
pub async fn preserve_permissions(
    _source: &std::path::Path,
    _target: &std::path::Path,
) -> anyhow::Result<()> {
    Ok(())
}

/// 确保文件以换行符结尾
pub fn ensure_trailing_newline(content: &str) -> String {
    if content.is_empty() || content.ends_with('\n') {
        content.to_string()
    } else {
        format!("{}\n", content)
    }
}

/// 检查目标路径是否可安全写入
///
/// 验证父目录存在（或可创建）、路径非目录、非设备文件
pub fn validate_write_target(path: &std::path::Path) -> Result<(), String> {
    if path.is_dir() {
        return Err(format!("目标是一个目录，无法写入: {}", path.display()));
    }
    // 检查设备路径
    let path_str = path.to_string_lossy().to_lowercase();
    if path_str.starts_with("/dev/")
        || path_str.starts_with("/proc/")
        || path_str.starts_with("/sys/")
    {
        return Err(format!("拒绝写入系统/设备路径: {}", path.display()));
    }
    Ok(())
}

/// 已知的敏感文件模式
const SENSITIVE_PATTERNS: &[&str] = &[
    ".env", ".env.", "credentials", "secret", "private_key",
    "id_rsa", "id_ed25519", "id_ecdsa", ".pem", ".key",
    "token", "password", "api_key", "apikey",
];

/// 检测文件名是否匹配敏感文件模式
fn is_sensitive_filename(path: &str) -> bool {
    let lower = path.to_lowercase();
    let filename = std::path::Path::new(&lower)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(&lower);
    SENSITIVE_PATTERNS.iter().any(|p| filename.contains(p))
}

/// 最大写入文件大小（10MB）
const MAX_WRITE_SIZE: usize = 10 * 1024 * 1024;

#[async_trait]
impl Tool for FileWriteTool {
    fn name(&self) -> &str { "Write" }
    fn aliases(&self) -> Vec<&str> { vec!["FileWrite"] }
    fn description(&self) -> &str { "Writes content to a file, creating or overwriting." }

    fn prompt(&self) -> String {
        r#"Writes a file to the local filesystem.

Usage:
- This tool will overwrite the existing file if there is one at the provided path.
- If this is an existing file, you MUST use the Read tool first to read the file's contents. This tool will fail if you did not read the file first.
- Prefer the Edit tool for modifying existing files — it only sends the diff. Only use this tool to create new files or for complete rewrites.
- NEVER create documentation files (*.md) or README files unless explicitly requested by the User.
- Only use emojis if the user explicitly requests it. Avoid writing emojis to files unless asked."#.to_string()
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "file_path": {
                    "type": "string",
                    "description": "要写入的文件绝对路径"
                },
                "content": {
                    "type": "string",
                    "description": "要写入的内容"
                }
            },
            "required": ["file_path", "content"]
        })
    }

    fn is_destructive(&self, _input: &Value) -> bool {
        false
    }

    async fn validate_input(
        &self,
        input: &Value,
        _context: &ToolUseContext,
    ) -> anyhow::Result<()> {
        if input.get("file_path").and_then(|v| v.as_str()).unwrap_or("").is_empty() {
            anyhow::bail!("'file_path' is required");
        }
        if !input.get("content").map_or(false, |v| v.is_string()) {
            anyhow::bail!("'content' is required");
        }
        Ok(())
    }

    async fn call(&self, input: Value, context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let path = input["file_path"].as_str()
            .ok_or_else(|| anyhow::anyhow!("Missing 'file_path'"))?;
        let content = input["content"].as_str()
            .ok_or_else(|| anyhow::anyhow!("Missing 'content'"))?;

        // 路径安全检查（写操作）
        let validated = match super::file_security::FilePathValidator::validate(path, &context.cwd, true) {
            Ok(p) => p,
            Err(e) => return Ok(ToolResult::error(e)),
        };

        // 写入大小限制
        if content.len() > MAX_WRITE_SIZE {
            return Ok(ToolResult::error(format!(
                "内容过大（{} bytes），超出限制（{} bytes）",
                content.len(), MAX_WRITE_SIZE
            )));
        }

        // 敏感文件警告
        if is_sensitive_filename(path) {
            tracing::warn!("正在写入可能包含敏感信息的文件: {}", path);
        }

        // 触发 BeforeFileWrite hook
        if let Some(ref hooks) = context.hooks {
            let blocked = HookExecutor::trigger(
                hooks,
                HookEvent::BeforeFileWrite,
                &json!({ "file_path": path }),
            ).await;
            if blocked {
                return Ok(ToolResult::error("Hook 阻断: BeforeFileWrite"));
            }
        }

        // 检测是否为已有文件 — 如果是，保留其编码和行尾风格
        let (encoding, line_ending, is_overwrite, original_content) = if validated.exists() {
            // 覆写已有文件前必须先读取过（防止盲覆盖）
            if !context.has_read_file(path) {
                return Ok(ToolResult::error(format!(
                    "文件 {} 已存在但尚未被读取。覆写已有文件前必须先使用 Read 工具读取其内容。\n\
                     This file exists but has not been read. \
                     Use the Read tool first before overwriting an existing file.",
                    path
                )));
            }

            match tokio::fs::read(&validated).await {
                Ok(existing_bytes) => {
                    let enc = FileEncoding::detect(&existing_bytes);
                    // 解码以检测行尾
                    let existing_text = match enc {
                        FileEncoding::Utf16Le => {
                            let u16s: Vec<u16> = existing_bytes[2..]
                                .chunks_exact(2)
                                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                                .collect();
                            String::from_utf16_lossy(&u16s)
                        }
                        FileEncoding::Utf16Be => {
                            let u16s: Vec<u16> = existing_bytes[2..]
                                .chunks_exact(2)
                                .map(|c| u16::from_be_bytes([c[0], c[1]]))
                                .collect();
                            String::from_utf16_lossy(&u16s)
                        }
                        FileEncoding::Utf8Bom => {
                            String::from_utf8_lossy(&existing_bytes[3..]).into_owned()
                        }
                        FileEncoding::Utf8 => {
                            String::from_utf8_lossy(&existing_bytes).into_owned()
                        }
                    };
                    let le = detect_line_ending(&existing_text);
                    (enc, le, true, Some(existing_text))
                }
                Err(_) => (FileEncoding::Utf8, LineEnding::Lf, false, None),
            }
        } else {
            (FileEncoding::Utf8, LineEnding::Lf, false, None)
        };

        // 适配行尾风格
        let write_content = if line_ending == LineEnding::CrLf && !content.contains("\r\n") {
            content.replace('\n', "\r\n")
        } else {
            content.to_string()
        };

        // Checkpoint: 写文件前备份当前内容（复刻 SmartCode 的 fileHistoryTrackEdit）
        if let Ok(mut cm) = context.checkpoint_manager.lock() {
            if let Err(e) = cm.track_file(&validated) {
                tracing::warn!("checkpoint track_file 失败: {}", e);
            }
        }

        // 编码为目标格式
        let write_bytes = encoding.encode(&write_content);

        // 确保父目录存在
        if let Some(parent) = validated.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }

        // 原子写入
        atomic_write(&validated, &write_bytes).await?;

        // 记录文件变更
        let change_type = if is_overwrite {
            crate::utils::file_tracker::ChangeType::Overwritten
        } else {
            crate::utils::file_tracker::ChangeType::Created
        };
        context.file_tracker.record_change(
            &validated,
            original_content.as_deref(),
            &write_content,
            change_type,
        );

        // 更新文件读取状态
        context.record_file_read(path);

        // 触发 AfterFileWrite hook
        if let Some(ref hooks) = context.hooks {
            let _ = HookExecutor::trigger(
                hooks,
                HookEvent::AfterFileWrite,
                &json!({ "file_path": path, "bytes": write_bytes.len() }),
            ).await;
        }

        // 格式化编码信息（仅非 UTF-8 时显示）
        let encoding_note = if encoding != FileEncoding::Utf8 {
            format!(" [encoding: {}]", encoding.name())
        } else {
            String::new()
        };

        let action = if is_overwrite { "Overwrote" } else { "Created" };
        Ok(ToolResult::success(format!(
            "{} {} ({} bytes){}",
            action, path, write_bytes.len(), encoding_note
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tool_properties() {
        let tool = FileWriteTool;
        assert_eq!(tool.name(), "Write");
        assert_eq!(tool.aliases(), vec!["FileWrite"]);
        assert!(!tool.is_read_only(&json!({})));
    }

    #[test]
    fn test_input_schema() {
        let tool = FileWriteTool;
        let schema = tool.input_schema();
        let required = schema["required"].as_array().unwrap();
        assert!(required.iter().any(|v| v == "file_path"));
        assert!(required.iter().any(|v| v == "content"));
        assert!(schema["properties"]["file_path"].is_object());
        assert!(schema["properties"]["content"].is_object());
    }

    #[test]
    fn test_detect_line_ending_lf() {
        assert_eq!(detect_line_ending("a\nb\nc"), LineEnding::Lf);
    }

    #[test]
    fn test_detect_line_ending_crlf() {
        assert_eq!(detect_line_ending("a\r\nb\r\nc"), LineEnding::CrLf);
    }

    #[test]
    fn test_detect_line_ending_mixed() {
        // 2 CRLF, 1 LF → CRLF wins
        assert_eq!(detect_line_ending("a\r\nb\r\nc\n"), LineEnding::CrLf);
    }

    #[test]
    fn test_file_encoding_detect_utf8() {
        assert_eq!(FileEncoding::detect(b"hello"), FileEncoding::Utf8);
    }

    #[test]
    fn test_file_encoding_detect_utf8_bom() {
        assert_eq!(FileEncoding::detect(&[0xEF, 0xBB, 0xBF, b'h']), FileEncoding::Utf8Bom);
    }

    #[test]
    fn test_file_encoding_detect_utf16le() {
        assert_eq!(FileEncoding::detect(&[0xFF, 0xFE, 0, 0]), FileEncoding::Utf16Le);
    }

    #[test]
    fn test_file_encoding_detect_utf16be() {
        assert_eq!(FileEncoding::detect(&[0xFE, 0xFF, 0, 0]), FileEncoding::Utf16Be);
    }

    #[test]
    fn test_encoding_roundtrip_utf8() {
        let enc = FileEncoding::Utf8;
        let encoded = enc.encode("Hello 世界");
        assert_eq!(encoded, "Hello 世界".as_bytes());
    }

    #[test]
    fn test_encoding_roundtrip_utf8_bom() {
        let enc = FileEncoding::Utf8Bom;
        let encoded = enc.encode("Hello");
        assert_eq!(&encoded[..3], &[0xEF, 0xBB, 0xBF]);
        assert_eq!(&encoded[3..], b"Hello");
    }

    #[test]
    fn test_encoding_roundtrip_utf16le() {
        let enc = FileEncoding::Utf16Le;
        let encoded = enc.encode("AB");
        // BOM + 'A'(0x41,0x00) + 'B'(0x42,0x00)
        assert_eq!(encoded, vec![0xFF, 0xFE, 0x41, 0x00, 0x42, 0x00]);
    }

    #[test]
    fn test_encoding_roundtrip_utf16be() {
        let enc = FileEncoding::Utf16Be;
        let encoded = enc.encode("AB");
        // BOM + 'A'(0x00,0x41) + 'B'(0x00,0x42)
        assert_eq!(encoded, vec![0xFE, 0xFF, 0x00, 0x41, 0x00, 0x42]);
    }

    #[test]
    fn test_is_sensitive_filename() {
        assert!(is_sensitive_filename("/home/user/.env"));
        assert!(is_sensitive_filename("/app/.env.production"));
        assert!(is_sensitive_filename("/home/user/credentials.json"));
        assert!(is_sensitive_filename("/path/to/private_key.pem"));
        assert!(is_sensitive_filename("/root/.ssh/id_rsa"));
        assert!(is_sensitive_filename("api_key.txt"));
    }

    #[test]
    fn test_is_not_sensitive_filename() {
        assert!(!is_sensitive_filename("/src/main.rs"));
        assert!(!is_sensitive_filename("/app/config.toml"));
        assert!(!is_sensitive_filename("/docs/readme.md"));
    }

    #[test]
    fn test_encoding_name() {
        assert_eq!(FileEncoding::Utf8.name(), "UTF-8");
        assert_eq!(FileEncoding::Utf8Bom.name(), "UTF-8-BOM");
        assert_eq!(FileEncoding::Utf16Le.name(), "UTF-16LE");
        assert_eq!(FileEncoding::Utf16Be.name(), "UTF-16BE");
    }

    // ── normalize_newlines ──

    #[test]
    fn test_normalize_newlines_to_lf() {
        assert_eq!(normalize_newlines("a\r\nb\r\nc", LineEnding::Lf), "a\nb\nc");
    }

    #[test]
    fn test_normalize_newlines_to_crlf() {
        assert_eq!(normalize_newlines("a\nb\nc", LineEnding::CrLf), "a\r\nb\r\nc");
    }

    #[test]
    fn test_normalize_newlines_mixed_to_lf() {
        assert_eq!(normalize_newlines("a\r\nb\rc\nd", LineEnding::Lf), "a\nb\nc\nd");
    }

    #[test]
    fn test_normalize_newlines_crlf_already() {
        assert_eq!(normalize_newlines("a\r\nb", LineEnding::CrLf), "a\r\nb");
    }

    #[test]
    fn test_normalize_newlines_empty() {
        assert_eq!(normalize_newlines("", LineEnding::Lf), "");
    }

    // ── ensure_trailing_newline ──

    #[test]
    fn test_ensure_trailing_newline_already_has() {
        assert_eq!(ensure_trailing_newline("hello\n"), "hello\n");
    }

    #[test]
    fn test_ensure_trailing_newline_missing() {
        assert_eq!(ensure_trailing_newline("hello"), "hello\n");
    }

    #[test]
    fn test_ensure_trailing_newline_empty() {
        assert_eq!(ensure_trailing_newline(""), "");
    }

    // ── validate_write_target ──

    #[test]
    fn test_validate_write_target_device_path() {
        let result = validate_write_target(std::path::Path::new("/dev/null"));
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("系统/设备路径"));
    }

    #[test]
    fn test_validate_write_target_proc_path() {
        let result = validate_write_target(std::path::Path::new("/proc/1/status"));
        assert!(result.is_err());
    }

    #[test]
    fn test_validate_write_target_normal_path() {
        let result = validate_write_target(std::path::Path::new("/tmp/test.txt"));
        assert!(result.is_ok());
    }

    #[test]
    fn test_validate_write_target_directory() {
        let result = validate_write_target(std::path::Path::new("/tmp"));
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("目录"));
    }

    // ── BackupStrategy ──

    #[test]
    fn test_backup_strategy_equality() {
        assert_eq!(BackupStrategy::None, BackupStrategy::None);
        assert_eq!(BackupStrategy::DotBak, BackupStrategy::DotBak);
        assert_ne!(BackupStrategy::None, BackupStrategy::DotBak);
    }

    #[tokio::test]
    async fn test_create_backup_none() {
        let result = create_backup(std::path::Path::new("/tmp/nonexistent"), BackupStrategy::None).await.unwrap();
        assert!(result.is_none());
    }

    #[tokio::test]
    async fn test_create_backup_dot_bak() {
        let dir = tempfile::TempDir::new().unwrap();
        let src = dir.path().join("test.txt");
        std::fs::write(&src, "original content").unwrap();

        let backup = create_backup(&src, BackupStrategy::DotBak).await.unwrap();
        assert!(backup.is_some());
        let backup_path = backup.unwrap();
        assert!(backup_path.to_str().unwrap().ends_with(".bak"));
        assert_eq!(std::fs::read_to_string(&backup_path).unwrap(), "original content");
    }

    #[tokio::test]
    async fn test_create_backup_timestamped() {
        let dir = tempfile::TempDir::new().unwrap();
        let src = dir.path().join("test.txt");
        std::fs::write(&src, "data").unwrap();

        let backup = create_backup(&src, BackupStrategy::Timestamped).await.unwrap();
        assert!(backup.is_some());
        let path_str = backup.unwrap().to_string_lossy().to_string();
        assert!(path_str.contains(".bak"));
        // Should have a numeric timestamp
        assert!(path_str.contains("test.txt."));
    }

    #[tokio::test]
    async fn test_create_backup_nonexistent_file() {
        let result = create_backup(
            std::path::Path::new("/tmp/nonexistent_file_xyz_12345"),
            BackupStrategy::DotBak,
        ).await.unwrap();
        assert!(result.is_none());
    }

    // ── preserve_permissions ──

    #[tokio::test]
    async fn test_preserve_permissions() {
        let dir = tempfile::TempDir::new().unwrap();
        let src = dir.path().join("src.txt");
        let dst = dir.path().join("dst.txt");
        std::fs::write(&src, "source").unwrap();
        std::fs::write(&dst, "dest").unwrap();

        // Should not error
        let result = preserve_permissions(&src, &dst).await;
        assert!(result.is_ok());
    }
}
