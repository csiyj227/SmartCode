//! 插件标记/举报系统
//!
//! 允许用户对插件进行标记（如安全问题、恶意行为等），
//! 标记信息会上报到官方注册表供审核。
//!
//! 对标 CC: `utils/plugins/flagging.ts`

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// 标记类型
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FlagType {
    /// 安全漏洞
    SecurityVulnerability,
    /// 恶意行为
    Malicious,
    /// 违反政策
    PolicyViolation,
    /// 功能失效
    Broken,
    /// 垃圾/低质量
    Spam,
    /// 其他
    Other,
}

impl FlagType {
    pub fn as_str(&self) -> &'static str {
        match self {
            FlagType::SecurityVulnerability => "security_vulnerability",
            FlagType::Malicious => "malicious",
            FlagType::PolicyViolation => "policy_violation",
            FlagType::Broken => "broken",
            FlagType::Spam => "spam",
            FlagType::Other => "other",
        }
    }

    pub fn description(&self) -> &'static str {
        match self {
            FlagType::SecurityVulnerability => "Security vulnerability",
            FlagType::Malicious => "Malicious behavior",
            FlagType::PolicyViolation => "Policy violation",
            FlagType::Broken => "Plugin is broken/non-functional",
            FlagType::Spam => "Spam or low quality",
            FlagType::Other => "Other issue",
        }
    }
}

/// 标记请求
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlagRequest {
    /// 插件名
    pub plugin_name: String,
    /// 插件版本
    pub plugin_version: String,
    /// 标记类型
    pub flag_type: FlagType,
    /// 详细说明
    pub description: String,
    /// 证据（日志摘要、截图链接等）
    #[serde(default)]
    pub evidence: Vec<String>,
    /// 创建时间
    pub created_at: u64,
    /// 联系方式（可选）
    pub contact: Option<String>,
}

/// 标记状态
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FlagStatus {
    /// 待审核
    Pending,
    /// 已确认
    Confirmed,
    /// 已驳回
    Dismissed,
    /// 已修复
    Resolved,
}

/// 本地标记记录
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalFlagRecord {
    pub request: FlagRequest,
    pub status: FlagStatus,
    pub submitted: bool,
    pub remote_id: Option<String>,
}

/// 标记管理器
pub struct FlagManager {
    /// 本地记录存储路径
    storage_path: PathBuf,
    /// 本地标记记录
    records: Vec<LocalFlagRecord>,
    /// 注册表 URL
    registry_url: String,
}

impl FlagManager {
    pub fn new(storage_path: impl Into<PathBuf>, registry_url: impl Into<String>) -> Self {
        let storage_path = storage_path.into();
        let records = Self::load_records(&storage_path).unwrap_or_default();

        Self {
            storage_path,
            records,
            registry_url: registry_url.into(),
        }
    }

    fn load_records(path: &Path) -> Option<Vec<LocalFlagRecord>> {
        let data = std::fs::read_to_string(path).ok()?;
        serde_json::from_str(&data).ok()
    }

    /// 创建标记
    pub fn create_flag(
        &mut self,
        plugin_name: &str,
        plugin_version: &str,
        flag_type: FlagType,
        description: &str,
    ) -> FlagRequest {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        FlagRequest {
            plugin_name: plugin_name.to_string(),
            plugin_version: plugin_version.to_string(),
            flag_type,
            description: description.to_string(),
            evidence: Vec::new(),
            created_at: now,
            contact: None,
        }
    }

    /// 提交标记到本地（稍后上报）
    pub async fn submit_local(&mut self, request: FlagRequest) {
        let record = LocalFlagRecord {
            request,
            status: FlagStatus::Pending,
            submitted: false,
            remote_id: None,
        };
        self.records.push(record);
        self.save().await;
    }

    /// 上报标记到远程注册表
    pub async fn submit_remote(&mut self, index: usize) -> Result<String, String> {
        let record = self
            .records
            .get_mut(index)
            .ok_or("Invalid flag index")?;

        if record.submitted {
            return Ok(record
                .remote_id
                .clone()
                .unwrap_or_else(|| "already-submitted".to_string()));
        }

        let client = reqwest::Client::new();
        let url = format!("{}/flags", self.registry_url);

        let response = client
            .post(&url)
            .json(&record.request)
            .send()
            .await
            .map_err(|e| format!("Failed to submit flag: {}", e))?;

        if !response.status().is_success() {
            return Err(format!("Server returned HTTP {}", response.status().as_u16()));
        }

        let body: serde_json::Value = response
            .json()
            .await
            .map_err(|e| format!("Invalid response: {}", e))?;

        let remote_id = body
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .to_string();

        record.submitted = true;
        record.remote_id = Some(remote_id.clone());
        self.save().await;

        Ok(remote_id)
    }

    /// 获取插件的所有本地标记
    pub fn get_flags_for_plugin(&self, plugin_name: &str) -> Vec<&LocalFlagRecord> {
        self.records
            .iter()
            .filter(|r| r.request.plugin_name == plugin_name)
            .collect()
    }

    /// 获取未提交的标记
    pub fn pending_submissions(&self) -> Vec<(usize, &LocalFlagRecord)> {
        self.records
            .iter()
            .enumerate()
            .filter(|(_, r)| !r.submitted)
            .collect()
    }

    /// 获取所有记录
    pub fn all_records(&self) -> &[LocalFlagRecord] {
        &self.records
    }

    /// 批量上报所有未提交的标记
    pub async fn flush(&mut self) -> Vec<Result<String, String>> {
        let pending: Vec<usize> = self
            .records
            .iter()
            .enumerate()
            .filter(|(_, r)| !r.submitted)
            .map(|(i, _)| i)
            .collect();

        let mut results = Vec::new();
        for idx in pending {
            results.push(self.submit_remote(idx).await);
        }
        results
    }

    async fn save(&self) {
        if let Ok(json) = serde_json::to_string_pretty(&self.records) {
            if let Some(parent) = self.storage_path.parent() {
                let _ = tokio::fs::create_dir_all(parent).await;
            }
            let _ = tokio::fs::write(&self.storage_path, json).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_flag_type() {
        assert_eq!(FlagType::Malicious.as_str(), "malicious");
        assert_eq!(
            FlagType::SecurityVulnerability.description(),
            "Security vulnerability"
        );
    }

    #[test]
    fn test_create_flag() {
        let mut manager =
            FlagManager::new("/tmp/test-flags.json", "https://registry.example.com");
        let flag = manager.create_flag("bad-plugin", "1.0.0", FlagType::Malicious, "Steals data");
        assert_eq!(flag.plugin_name, "bad-plugin");
        assert_eq!(flag.flag_type, FlagType::Malicious);
        assert!(flag.created_at > 0);
    }

    #[tokio::test]
    async fn test_submit_local() {
        let tmp = std::env::temp_dir().join(format!(
            "test-flags-submit-{}.json",
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut manager = FlagManager::new(&tmp, "https://registry.example.com");
        let flag =
            manager.create_flag("bad-plugin", "1.0.0", FlagType::Broken, "Does not work");
        manager.submit_local(flag).await;

        assert_eq!(manager.all_records().len(), 1);
        assert!(!manager.all_records()[0].submitted);
        assert_eq!(manager.pending_submissions().len(), 1);
        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn test_get_flags_for_plugin() {
        let manager = FlagManager {
            storage_path: PathBuf::from("/tmp/test"),
            records: vec![
                LocalFlagRecord {
                    request: FlagRequest {
                        plugin_name: "a".to_string(),
                        plugin_version: "1.0.0".to_string(),
                        flag_type: FlagType::Broken,
                        description: "broken".to_string(),
                        evidence: vec![],
                        created_at: 0,
                        contact: None,
                    },
                    status: FlagStatus::Pending,
                    submitted: false,
                    remote_id: None,
                },
                LocalFlagRecord {
                    request: FlagRequest {
                        plugin_name: "b".to_string(),
                        plugin_version: "2.0.0".to_string(),
                        flag_type: FlagType::Spam,
                        description: "spam".to_string(),
                        evidence: vec![],
                        created_at: 0,
                        contact: None,
                    },
                    status: FlagStatus::Pending,
                    submitted: false,
                    remote_id: None,
                },
            ],
            registry_url: String::new(),
        };

        assert_eq!(manager.get_flags_for_plugin("a").len(), 1);
        assert_eq!(manager.get_flags_for_plugin("b").len(), 1);
        assert_eq!(manager.get_flags_for_plugin("c").len(), 0);
    }
}
