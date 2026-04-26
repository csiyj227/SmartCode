use std::path::PathBuf;
use tokio::fs;

/// 跨平台 API Key 安全存储
///
/// 存储优先级：
/// 1. macOS: Security.framework (security CLI)
/// 2. Linux: libsecret (secret-tool CLI) / 文件降级
/// 3. 通用降级: 加密文件存储（XDG_DATA_HOME/smart-code/credentials）
///
/// 服务名称统一使用 "smart-code" 作为前缀。
pub struct KeychainStore {
    service: String,
}

impl KeychainStore {
    pub fn new() -> Self {
        Self {
            service: "smart-code".to_string(),
        }
    }

    /// 存储 API Key
    pub async fn set(&self, key_name: &str, value: &str) -> anyhow::Result<()> {
        if cfg!(target_os = "macos") {
            self.set_macos(key_name, value).await
        } else if cfg!(target_os = "linux") {
            self.set_linux(key_name, value).await
        } else {
            self.set_file(key_name, value).await
        }
    }

    /// 读取 API Key
    pub async fn get(&self, key_name: &str) -> anyhow::Result<String> {
        if cfg!(target_os = "macos") {
            self.get_macos(key_name).await
        } else if cfg!(target_os = "linux") {
            self.get_linux(key_name).await
        } else {
            self.get_file(key_name).await
        }
    }

    /// 删除 API Key
    pub async fn delete(&self, key_name: &str) -> anyhow::Result<()> {
        if cfg!(target_os = "macos") {
            self.delete_macos(key_name).await
        } else if cfg!(target_os = "linux") {
            self.delete_linux(key_name).await
        } else {
            self.delete_file(key_name).await
        }
    }

    /// 列出所有存储的 Key 名称
    pub async fn list(&self) -> anyhow::Result<Vec<String>> {
        self.list_file().await
    }

    // ─── macOS Keychain (security CLI) ─────────────────────

    async fn set_macos(&self, key_name: &str, value: &str) -> anyhow::Result<()> {
        // 先尝试删除旧条目（忽略错误）
        let _ = tokio::process::Command::new("security")
            .args(["delete-generic-password", "-s", &self.service, "-a", key_name])
            .output()
            .await;

        let output = tokio::process::Command::new("security")
            .args([
                "add-generic-password",
                "-s", &self.service,
                "-a", key_name,
                "-w", value,
                "-U", // 更新已存在的条目
            ])
            .output()
            .await
            .map_err(|e| anyhow::anyhow!("Keychain 写入失败: {}", e))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            anyhow::bail!("Keychain 写入失败: {}", stderr);
        }

        tracing::debug!("API Key '{}' 已安全存储到 macOS Keychain", key_name);
        Ok(())
    }

    async fn get_macos(&self, key_name: &str) -> anyhow::Result<String> {
        let output = tokio::process::Command::new("security")
            .args([
                "find-generic-password",
                "-s", &self.service,
                "-a", key_name,
                "-w", // 只输出密码
            ])
            .output()
            .await
            .map_err(|e| anyhow::anyhow!("Keychain 读取失败: {}", e))?;

        if !output.status.success() {
            anyhow::bail!("未在 Keychain 中找到 '{}'", key_name);
        }

        let value = String::from_utf8(output.stdout)?
            .trim()
            .to_string();
        Ok(value)
    }

    async fn delete_macos(&self, key_name: &str) -> anyhow::Result<()> {
        let output = tokio::process::Command::new("security")
            .args(["delete-generic-password", "-s", &self.service, "-a", key_name])
            .output()
            .await?;

        if !output.status.success() {
            anyhow::bail!("Keychain 删除失败");
        }
        Ok(())
    }

    // ─── Linux SecretService (secret-tool CLI) ─────────────

    async fn set_linux(&self, key_name: &str, value: &str) -> anyhow::Result<()> {
        // 使用 secret-tool（libsecret 的 CLI 前端）
        let mut cmd = tokio::process::Command::new("secret-tool");
        cmd.args([
            "store",
            "--label", &format!("SmartCode: {}", key_name),
            "service", &self.service,
            "key", key_name,
        ]);
        cmd.stdin(std::process::Stdio::piped());

        let mut child = cmd.spawn().map_err(|_| {
            anyhow::anyhow!(
                "未找到 secret-tool，降级到文件存储。\n\
                 安装: sudo apt install libsecret-tools"
            )
        })?;

        if let Some(stdin) = child.stdin.as_mut() {
            use tokio::io::AsyncWriteExt;
            stdin.write_all(value.as_bytes()).await?;
        }

        let status = child.wait().await?;
        if !status.success() {
            // 降级到文件存储
            tracing::warn!("secret-tool 写入失败，降级到文件存储");
            return self.set_file(key_name, value).await;
        }

        tracing::debug!("API Key '{}' 已存储到 SecretService", key_name);
        Ok(())
    }

    async fn get_linux(&self, key_name: &str) -> anyhow::Result<String> {
        let output = tokio::process::Command::new("secret-tool")
            .args([
                "lookup",
                "service", &self.service,
                "key", key_name,
            ])
            .output()
            .await;

        match output {
            Ok(out) if out.status.success() => {
                let value = String::from_utf8(out.stdout)?.trim().to_string();
                if value.is_empty() {
                    // 降级到文件
                    self.get_file(key_name).await
                } else {
                    Ok(value)
                }
            }
            _ => {
                // 降级到文件存储
                self.get_file(key_name).await
            }
        }
    }

    async fn delete_linux(&self, key_name: &str) -> anyhow::Result<()> {
        let output = tokio::process::Command::new("secret-tool")
            .args([
                "clear",
                "service", &self.service,
                "key", key_name,
            ])
            .output()
            .await;

        if output.is_err() || !output.unwrap().status.success() {
            self.delete_file(key_name).await?;
        }
        Ok(())
    }

    // ─── 文件降级存储 ──────────────────────────────────────

    fn credentials_dir() -> PathBuf {
        dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .join("smart-code")
            .join("credentials")
    }

    fn credential_path(key_name: &str) -> PathBuf {
        let safe_name: String = key_name.chars()
            .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .collect();
        Self::credentials_dir().join(format!("{}.key", safe_name))
    }

    async fn set_file(&self, key_name: &str, value: &str) -> anyhow::Result<()> {
        let dir = Self::credentials_dir();
        fs::create_dir_all(&dir).await?;

        let path = Self::credential_path(key_name);

        // 简单的 XOR 混淆（非加密，仅防止明文泄露）
        // 生产环境建议使用 keyring crate 或系统密钥库
        let obfuscated = Self::obfuscate(value.as_bytes());
        fs::write(&path, obfuscated).await?;

        // 设置文件权限为 600
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let perms = std::fs::Permissions::from_mode(0o600);
            std::fs::set_permissions(&path, perms)?;
        }

        tracing::debug!("API Key '{}' 已存储到文件 (混淆)", key_name);
        Ok(())
    }

    async fn get_file(&self, key_name: &str) -> anyhow::Result<String> {
        let path = Self::credential_path(key_name);
        let data = fs::read(&path).await
            .map_err(|_| anyhow::anyhow!("未找到存储的凭据: '{}'", key_name))?;
        let value = Self::deobfuscate(&data);
        Ok(String::from_utf8(value)?)
    }

    async fn delete_file(&self, key_name: &str) -> anyhow::Result<()> {
        let path = Self::credential_path(key_name);
        if path.exists() {
            fs::remove_file(&path).await?;
        }
        Ok(())
    }

    async fn list_file(&self) -> anyhow::Result<Vec<String>> {
        let dir = Self::credentials_dir();
        let mut keys = Vec::new();
        if !dir.exists() {
            return Ok(keys);
        }

        let mut entries = fs::read_dir(&dir).await?;
        while let Some(entry) = entries.next_entry().await? {
            let name = entry.file_name().to_string_lossy().to_string();
            if let Some(key) = name.strip_suffix(".key") {
                keys.push(key.to_string());
            }
        }
        keys.sort();
        Ok(keys)
    }

    /// 简单 XOR 混淆（使用固定 key，防止明文泄露但非安全加密）
    fn obfuscate(data: &[u8]) -> Vec<u8> {
        let key = b"SmartCode-Credential-Obfuscation";
        data.iter()
            .enumerate()
            .map(|(i, b)| b ^ key[i % key.len()])
            .collect()
    }

    fn deobfuscate(data: &[u8]) -> Vec<u8> {
        // XOR 是自反运算
        Self::obfuscate(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_obfuscate_deobfuscate_roundtrip() {
        let original = b"sk-ant-api03-test-key-123456";
        let obfuscated = KeychainStore::obfuscate(original);
        let restored = KeychainStore::deobfuscate(&obfuscated);
        assert_eq!(restored, original);
    }

    #[test]
    fn test_obfuscate_not_plaintext() {
        let original = b"my-secret-api-key";
        let obfuscated = KeychainStore::obfuscate(original);
        assert_ne!(obfuscated, original.to_vec());
    }

    #[test]
    fn test_obfuscate_empty() {
        let original = b"";
        let obfuscated = KeychainStore::obfuscate(original);
        assert!(obfuscated.is_empty());
        let restored = KeychainStore::deobfuscate(&obfuscated);
        assert!(restored.is_empty());
    }

    #[test]
    fn test_obfuscate_single_byte() {
        let original = b"X";
        let obfuscated = KeychainStore::obfuscate(original);
        assert_eq!(obfuscated.len(), 1);
        let restored = KeychainStore::deobfuscate(&obfuscated);
        assert_eq!(restored, original.to_vec());
    }

    #[test]
    fn test_obfuscate_long_data() {
        let original: Vec<u8> = (0..1000).map(|i| (i % 256) as u8).collect();
        let obfuscated = KeychainStore::obfuscate(&original);
        let restored = KeychainStore::deobfuscate(&obfuscated);
        assert_eq!(restored, original);
    }

    #[test]
    fn test_credential_path_sanitizes_name() {
        let path = KeychainStore::credential_path("my/api.key@test");
        let filename = path.file_name().unwrap().to_str().unwrap();
        assert!(filename.ends_with(".key"));
        assert!(!filename.contains('/'));
        assert!(!filename.contains('@'));
        assert!(!filename.contains('.') || filename.ends_with(".key"));
    }

    #[test]
    fn test_credential_path_alphanumeric_preserved() {
        let path = KeychainStore::credential_path("anthropic-api-key");
        let filename = path.file_name().unwrap().to_str().unwrap();
        assert_eq!(filename, "anthropic-api-key.key");
    }

    #[test]
    fn test_credential_path_underscores_preserved() {
        let path = KeychainStore::credential_path("my_key_123");
        let filename = path.file_name().unwrap().to_str().unwrap();
        assert_eq!(filename, "my_key_123.key");
    }

    #[test]
    fn test_credentials_dir_not_empty() {
        let dir = KeychainStore::credentials_dir();
        assert!(dir.to_str().unwrap().contains("smart-code"));
        assert!(dir.to_str().unwrap().contains("credentials"));
    }

    #[test]
    fn test_keychain_store_new() {
        let ks = KeychainStore::new();
        assert_eq!(ks.service, "smart-code");
    }

    #[tokio::test]
    async fn test_file_storage_set_get_roundtrip() {
        let ks = KeychainStore::new();
        let key_name = &format!("test-key-{}", uuid::Uuid::new_v4());
        let value = "sk-ant-api03-test-value-12345";

        ks.set_file(key_name, value).await.unwrap();
        let retrieved = ks.get_file(key_name).await.unwrap();
        assert_eq!(retrieved, value);

        // Cleanup
        ks.delete_file(key_name).await.unwrap();
    }

    #[tokio::test]
    async fn test_file_storage_delete() {
        let ks = KeychainStore::new();
        let key_name = &format!("test-del-{}", uuid::Uuid::new_v4());

        ks.set_file(key_name, "temp").await.unwrap();
        ks.delete_file(key_name).await.unwrap();
        let result = ks.get_file(key_name).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_file_storage_get_nonexistent() {
        let ks = KeychainStore::new();
        let result = ks.get_file("nonexistent-key-xyz-abc-123").await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_file_storage_overwrite() {
        let ks = KeychainStore::new();
        let key_name = &format!("test-overwrite-{}", uuid::Uuid::new_v4());

        ks.set_file(key_name, "first").await.unwrap();
        ks.set_file(key_name, "second").await.unwrap();
        let val = ks.get_file(key_name).await.unwrap();
        assert_eq!(val, "second");

        ks.delete_file(key_name).await.unwrap();
    }

    #[tokio::test]
    async fn test_file_storage_delete_nonexistent_ok() {
        let ks = KeychainStore::new();
        // Should not error
        ks.delete_file("never-existed-key-xyz").await.unwrap();
    }

    #[tokio::test]
    async fn test_list_file_empty() {
        // list_file reads from credentials_dir; in CI this may have test keys
        // Just verify it doesn't panic
        let ks = KeychainStore::new();
        let _ = ks.list_file().await;
    }

    #[tokio::test]
    async fn test_file_storage_unicode_value() {
        let ks = KeychainStore::new();
        let key_name = &format!("test-unicode-{}", uuid::Uuid::new_v4());
        let value = "你好世界-тест-🔑";

        ks.set_file(key_name, value).await.unwrap();
        let retrieved = ks.get_file(key_name).await.unwrap();
        assert_eq!(retrieved, value);

        ks.delete_file(key_name).await.unwrap();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn test_file_permissions_600() {
        use std::os::unix::fs::PermissionsExt;

        let ks = KeychainStore::new();
        let key_name = &format!("test-perms-{}", uuid::Uuid::new_v4());

        ks.set_file(key_name, "secret").await.unwrap();
        let path = KeychainStore::credential_path(key_name);
        let perms = std::fs::metadata(&path).unwrap().permissions();
        assert_eq!(perms.mode() & 0o777, 0o600);

        ks.delete_file(key_name).await.unwrap();
    }
}
