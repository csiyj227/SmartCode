//! 文件附件上传/下载
//!
//! 管理远程会话中的文件传输。
//!
//! 对标 CC: `bridge/attachments.ts`

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// 附件最大大小（10 MB）
pub const MAX_ATTACHMENT_SIZE: u64 = 10 * 1024 * 1024;

/// 附件类型
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AttachmentType {
    /// 文本文件
    Text,
    /// 图片
    Image,
    /// 二进制
    Binary,
}

impl AttachmentType {
    pub fn from_mime(mime: &str) -> Self {
        if mime.starts_with("text/") {
            AttachmentType::Text
        } else if mime.starts_with("image/") {
            AttachmentType::Image
        } else {
            AttachmentType::Binary
        }
    }

    pub fn from_extension(ext: &str) -> Self {
        match ext.to_lowercase().as_str() {
            "txt" | "md" | "rs" | "py" | "js" | "ts" | "json" | "toml" | "yaml" | "yml"
            | "html" | "css" | "xml" | "csv" | "log" => AttachmentType::Text,
            "png" | "jpg" | "jpeg" | "gif" | "svg" | "webp" | "ico" => AttachmentType::Image,
            _ => AttachmentType::Binary,
        }
    }
}

/// 附件元数据
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttachmentMeta {
    /// 附件 ID
    pub id: String,
    /// 原始文件名
    pub filename: String,
    /// MIME 类型
    pub mime_type: String,
    /// 文件大小（字节）
    pub size: u64,
    /// 附件类型
    pub attachment_type: AttachmentType,
    /// 上传时间
    pub uploaded_at: u64,
    /// SHA-256 校验和
    pub checksum: Option<String>,
}

/// 上传请求
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UploadRequest {
    pub filename: String,
    pub mime_type: String,
    pub size: u64,
    /// base64 编码的文件内容
    pub content_base64: String,
}

/// 下载响应
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadResponse {
    pub meta: AttachmentMeta,
    /// base64 编码的文件内容
    pub content_base64: String,
}

/// 附件管理器
pub struct AttachmentManager {
    /// 存储目录
    storage_dir: PathBuf,
    /// 已知附件索引
    attachments: HashMap<String, AttachmentMeta>,
    /// 最大附件大小
    max_size: u64,
}

impl AttachmentManager {
    pub fn new(storage_dir: impl Into<PathBuf>) -> Self {
        Self {
            storage_dir: storage_dir.into(),
            attachments: HashMap::new(),
            max_size: MAX_ATTACHMENT_SIZE,
        }
    }

    /// 处理上传请求
    pub async fn upload(&mut self, request: &UploadRequest) -> Result<AttachmentMeta, String> {
        if request.size > self.max_size {
            return Err(format!(
                "File too large: {} bytes (max: {} bytes)",
                request.size, self.max_size
            ));
        }

        let data = base64::Engine::decode(
            &base64::engine::general_purpose::STANDARD,
            &request.content_base64,
        )
        .map_err(|e| format!("Invalid base64: {}", e))?;

        let id = generate_id();
        let ext = Path::new(&request.filename)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("bin");
        let stored_name = format!("{}.{}", id, ext);
        let stored_path = self.storage_dir.join(&stored_name);

        // 确保目录存在
        tokio::fs::create_dir_all(&self.storage_dir)
            .await
            .map_err(|e| format!("Failed to create storage dir: {}", e))?;

        tokio::fs::write(&stored_path, &data)
            .await
            .map_err(|e| format!("Failed to write attachment: {}", e))?;

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;

        let meta = AttachmentMeta {
            id: id.clone(),
            filename: request.filename.clone(),
            mime_type: request.mime_type.clone(),
            size: data.len() as u64,
            attachment_type: AttachmentType::from_mime(&request.mime_type),
            uploaded_at: now,
            checksum: None,
        };

        self.attachments.insert(id, meta.clone());
        Ok(meta)
    }

    /// 下载附件
    pub async fn download(&self, attachment_id: &str) -> Result<DownloadResponse, String> {
        let meta = self
            .attachments
            .get(attachment_id)
            .ok_or("Attachment not found")?;

        let ext = Path::new(&meta.filename)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("bin");
        let stored_name = format!("{}.{}", attachment_id, ext);
        let stored_path = self.storage_dir.join(&stored_name);

        let data = tokio::fs::read(&stored_path)
            .await
            .map_err(|e| format!("Failed to read attachment: {}", e))?;

        let content_base64 = base64::Engine::encode(
            &base64::engine::general_purpose::STANDARD,
            &data,
        );

        Ok(DownloadResponse {
            meta: meta.clone(),
            content_base64,
        })
    }

    /// 删除附件
    pub async fn delete(&mut self, attachment_id: &str) -> Result<(), String> {
        if let Some(meta) = self.attachments.remove(attachment_id) {
            let ext = Path::new(&meta.filename)
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("bin");
            let stored_name = format!("{}.{}", attachment_id, ext);
            let _ = tokio::fs::remove_file(self.storage_dir.join(&stored_name)).await;
        }
        Ok(())
    }

    /// 列出所有附件
    pub fn list(&self) -> Vec<&AttachmentMeta> {
        self.attachments.values().collect()
    }

    /// 获取附件元信息
    pub fn get_meta(&self, id: &str) -> Option<&AttachmentMeta> {
        self.attachments.get(id)
    }
}

fn generate_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("att-{}-{}", ts, seq)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_attachment_type_from_extension() {
        assert_eq!(AttachmentType::from_extension("rs"), AttachmentType::Text);
        assert_eq!(AttachmentType::from_extension("png"), AttachmentType::Image);
        assert_eq!(AttachmentType::from_extension("exe"), AttachmentType::Binary);
    }

    #[test]
    fn test_attachment_type_from_mime() {
        assert_eq!(AttachmentType::from_mime("text/plain"), AttachmentType::Text);
        assert_eq!(AttachmentType::from_mime("image/png"), AttachmentType::Image);
        assert_eq!(
            AttachmentType::from_mime("application/octet-stream"),
            AttachmentType::Binary
        );
    }

    #[test]
    fn test_generate_id() {
        let id1 = generate_id();
        let id2 = generate_id();
        assert_ne!(id1, id2);
        assert!(id1.starts_with("att-"));
    }

    #[test]
    fn test_attachment_manager_new() {
        let mgr = AttachmentManager::new("/tmp/test-attachments");
        assert!(mgr.list().is_empty());
    }
}
