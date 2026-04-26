//! Files API Client
//!
//! Provides a skeleton HTTP client for file upload, download, listing,
//! and deletion against a remote files API endpoint.

use std::path::Path;

/// Metadata returned for a file stored in the remote API.
#[derive(Debug, Clone)]
pub struct FileMetadata {
    pub id: String,
    pub name: String,
    pub size: u64,
    pub created_at: String,
    pub content_type: String,
}

/// Options controlling file upload behavior.
#[derive(Debug, Clone)]
pub struct UploadOptions {
    /// Chunk size in bytes for multipart uploads.
    pub chunk_size: usize,
    /// Override content type (auto-detected if `None`).
    pub content_type: Option<String>,
}

impl Default for UploadOptions {
    fn default() -> Self {
        Self {
            chunk_size: 5 * 1024 * 1024, // 5 MiB
            content_type: None,
        }
    }
}

/// Client for the remote files API.
pub struct FilesApiClient {
    base_url: String,
    auth_token: Option<String>,
}

impl FilesApiClient {
    /// Create a new client pointing at the given base URL.
    pub fn new(base_url: &str) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            auth_token: None,
        }
    }

    /// Set the authentication token for API requests.
    pub fn with_auth_token(mut self, token: &str) -> Self {
        self.auth_token = Some(token.to_string());
        self
    }

    /// Return the configured base URL.
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Return the configured auth token, if any.
    pub fn auth_token(&self) -> Option<&str> {
        self.auth_token.as_deref()
    }

    /// Upload a file to the remote API.
    ///
    /// This is a skeleton implementation that validates the path exists
    /// and returns a placeholder `FileMetadata`.
    pub fn upload_file(&self, path: &Path, options: &UploadOptions) -> anyhow::Result<FileMetadata> {
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| anyhow::anyhow!("invalid file path"))?
            .to_string();

        let content_type = options
            .content_type
            .clone()
            .unwrap_or_else(|| guess_content_type(&file_name));

        // Skeleton: in a real implementation this would perform an HTTP POST.
        Ok(FileMetadata {
            id: format!("file_{}", uuid_placeholder()),
            name: file_name,
            size: 0, // would be populated from actual file size
            created_at: "2026-01-01T00:00:00Z".to_string(),
            content_type,
        })
    }

    /// Download a file by ID to the given destination path.
    ///
    /// Skeleton: returns `Ok(())` without performing actual I/O.
    pub fn download_file(&self, file_id: &str, _dest: &Path) -> anyhow::Result<()> {
        if file_id.is_empty() {
            return Err(anyhow::anyhow!("file_id must not be empty"));
        }
        // Skeleton: would perform HTTP GET and write to dest.
        Ok(())
    }

    /// List all files accessible with the current credentials.
    ///
    /// Skeleton: returns an empty list.
    pub fn list_files(&self) -> anyhow::Result<Vec<FileMetadata>> {
        // Skeleton: would perform HTTP GET /files.
        Ok(Vec::new())
    }

    /// Delete a file by ID.
    ///
    /// Skeleton: returns `Ok(())` without performing actual deletion.
    pub fn delete_file(&self, file_id: &str) -> anyhow::Result<()> {
        if file_id.is_empty() {
            return Err(anyhow::anyhow!("file_id must not be empty"));
        }
        // Skeleton: would perform HTTP DELETE /files/{file_id}.
        Ok(())
    }

    /// Build the full URL for an API endpoint.
    pub fn endpoint(&self, path: &str) -> String {
        format!("{}/{}", self.base_url, path.trim_start_matches('/'))
    }
}

/// Simple content-type guessing based on file extension.
fn guess_content_type(filename: &str) -> String {
    match filename.rsplit('.').next() {
        Some("rs") => "text/x-rust".to_string(),
        Some("py") => "text/x-python".to_string(),
        Some("js") => "application/javascript".to_string(),
        Some("ts") => "application/typescript".to_string(),
        Some("json") => "application/json".to_string(),
        Some("toml") => "application/toml".to_string(),
        Some("md") => "text/markdown".to_string(),
        Some("txt") => "text/plain".to_string(),
        _ => "application/octet-stream".to_string(),
    }
}

/// Placeholder for UUID generation (avoids adding a dependency).
fn uuid_placeholder() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{:x}", ts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn test_client_new() {
        let client = FilesApiClient::new("https://api.example.com/v1/");
        assert_eq!(client.base_url(), "https://api.example.com/v1");
        assert_eq!(client.auth_token(), None);
    }

    #[test]
    fn test_client_with_auth() {
        let client = FilesApiClient::new("https://api.example.com")
            .with_auth_token("tok_abc");
        assert_eq!(client.auth_token(), Some("tok_abc"));
    }

    #[test]
    fn test_endpoint() {
        let client = FilesApiClient::new("https://api.example.com");
        assert_eq!(client.endpoint("/files"), "https://api.example.com/files");
        assert_eq!(client.endpoint("files"), "https://api.example.com/files");
    }

    #[test]
    fn test_upload_file_returns_metadata() {
        let client = FilesApiClient::new("https://api.example.com");
        let opts = UploadOptions::default();
        let path = PathBuf::from("/tmp/test.rs");

        let meta = client.upload_file(&path, &opts).unwrap();
        assert_eq!(meta.name, "test.rs");
        assert_eq!(meta.content_type, "text/x-rust");
        assert!(meta.id.starts_with("file_"));
    }

    #[test]
    fn test_upload_file_custom_content_type() {
        let client = FilesApiClient::new("https://api.example.com");
        let opts = UploadOptions {
            chunk_size: 1024,
            content_type: Some("text/html".to_string()),
        };
        let path = PathBuf::from("/tmp/index.html");
        let meta = client.upload_file(&path, &opts).unwrap();
        assert_eq!(meta.content_type, "text/html");
    }

    #[test]
    fn test_download_file_empty_id_fails() {
        let client = FilesApiClient::new("https://api.example.com");
        let result = client.download_file("", &PathBuf::from("/tmp/out"));
        assert!(result.is_err());
    }

    #[test]
    fn test_download_file_ok() {
        let client = FilesApiClient::new("https://api.example.com");
        let result = client.download_file("file_123", &PathBuf::from("/tmp/out"));
        assert!(result.is_ok());
    }

    #[test]
    fn test_list_files_returns_empty() {
        let client = FilesApiClient::new("https://api.example.com");
        let files = client.list_files().unwrap();
        assert!(files.is_empty());
    }

    #[test]
    fn test_delete_file_empty_id_fails() {
        let client = FilesApiClient::new("https://api.example.com");
        assert!(client.delete_file("").is_err());
    }

    #[test]
    fn test_delete_file_ok() {
        let client = FilesApiClient::new("https://api.example.com");
        assert!(client.delete_file("file_123").is_ok());
    }

    #[test]
    fn test_guess_content_type() {
        assert_eq!(guess_content_type("main.rs"), "text/x-rust");
        assert_eq!(guess_content_type("script.py"), "text/x-python");
        assert_eq!(guess_content_type("data.json"), "application/json");
        assert_eq!(guess_content_type("readme.md"), "text/markdown");
        assert_eq!(guess_content_type("binary.bin"), "application/octet-stream");
    }

    #[test]
    fn test_upload_options_default() {
        let opts = UploadOptions::default();
        assert_eq!(opts.chunk_size, 5 * 1024 * 1024);
        assert!(opts.content_type.is_none());
    }
}
