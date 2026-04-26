use super::storage::{SessionStorage, StoredMessage};
use crate::llm::types::{ContentBlock, Message, Role};

/// 会话恢复结果
#[derive(Debug)]
pub struct ResumeResult {
    /// 恢复的消息列表
    pub messages: Vec<Message>,
    /// 会话摘要（用于显示恢复了什么）
    pub summary: String,
    /// 消息数量
    pub message_count: usize,
    /// 会话最后活跃时间
    pub last_active: Option<chrono::DateTime<chrono::Utc>>,
}

/// Resume a previous session by replaying its message chain.
pub struct SessionResumer;

impl SessionResumer {
    /// Resume from a session ID, returning the reconstructed message list.
    pub async fn resume(storage: &SessionStorage) -> anyhow::Result<Vec<Message>> {
        let stored = storage.load().await?;
        Ok(stored.into_iter().map(|s| s.message).collect())
    }

    /// 恢复会话并返回详细结果
    pub async fn resume_with_details(storage: &SessionStorage) -> anyhow::Result<ResumeResult> {
        let stored = storage.load().await?;
        if stored.is_empty() {
            return Ok(ResumeResult {
                messages: Vec::new(),
                summary: "空会话".to_string(),
                message_count: 0,
                last_active: None,
            });
        }

        let last_active = stored.last().map(|m| m.timestamp);
        let summary = Self::generate_summary(&stored);
        let message_count = stored.len();
        let messages = stored.into_iter().map(|s| s.message).collect();

        Ok(ResumeResult {
            messages,
            summary,
            message_count,
            last_active,
        })
    }

    /// 从消息链重建 parent_uuid 关系（处理分支对话）
    ///
    /// 如果消息没有 parent_uuid，按顺序串联。
    /// 如果有分支，选择最后修改时间最近的分支。
    pub async fn resume_branch(
        storage: &SessionStorage,
        branch_tip: Option<&str>,
    ) -> anyhow::Result<Vec<Message>> {
        let stored = storage.load().await?;
        if stored.is_empty() {
            return Ok(Vec::new());
        }

        // 如果没有指定分支，返回所有消息（线性链）
        let branch_tip = match branch_tip {
            Some(tip) => tip.to_string(),
            None => return Ok(stored.into_iter().map(|s| s.message).collect()),
        };

        // 构建 uuid → message 索引
        let mut by_uuid: std::collections::HashMap<String, &StoredMessage> =
            std::collections::HashMap::new();
        for msg in &stored {
            by_uuid.insert(msg.uuid.clone(), msg);
        }

        // 从 branch_tip 沿 parent_uuid 向上追溯
        let mut chain = Vec::new();
        let mut current_uuid = Some(branch_tip);

        while let Some(uuid) = current_uuid {
            if let Some(msg) = by_uuid.get(&uuid) {
                chain.push(msg.message.clone());
                current_uuid = msg.parent_uuid.clone();
            } else {
                break;
            }
        }

        // 追溯是从末端到开头，需要翻转
        chain.reverse();
        Ok(chain)
    }

    /// 生成会话摘要（提取第一条用户消息的开头）
    fn generate_summary(stored: &[StoredMessage]) -> String {
        // 找到第一条用户消息作为摘要
        for msg in stored {
            if msg.message.role == Role::User {
                let text = msg.message.content.iter()
                    .find_map(|block| match block {
                        ContentBlock::Text { text } => Some(text.clone()),
                        _ => None,
                    })
                    .unwrap_or_default();

                if !text.is_empty() {
                    let truncated = if text.len() > 80 {
                        format!("{}...", crate::utils::truncate::safe_truncate(&text, 80))
                    } else {
                        text
                    };
                    return truncated;
                }
            }
        }
        "（无文本消息）".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn make_stored(uuid: &str, parent: Option<&str>, role: Role, text: &str) -> StoredMessage {
        StoredMessage {
            uuid: uuid.to_string(),
            parent_uuid: parent.map(String::from),
            message: Message {
                role,
                content: vec![ContentBlock::Text { text: text.to_string() }],
                id: None,
                uuid: Some(uuid.to_string()),
                parent_uuid: parent.map(String::from),
                is_meta: false,
            },
            timestamp: chrono::Utc::now(),
        }
    }

    #[tokio::test]
    async fn test_resume_empty() {
        let dir = TempDir::new().unwrap();
        let storage = SessionStorage::new(dir.path().to_path_buf(), "empty".to_string());
        let messages = SessionResumer::resume(&storage).await.unwrap();
        assert!(messages.is_empty());
    }

    #[tokio::test]
    async fn test_resume_with_details_empty() {
        let dir = TempDir::new().unwrap();
        let storage = SessionStorage::new(dir.path().to_path_buf(), "empty".to_string());
        let result = SessionResumer::resume_with_details(&storage).await.unwrap();
        assert_eq!(result.message_count, 0);
        assert!(result.messages.is_empty());
        assert!(result.last_active.is_none());
    }

    #[tokio::test]
    async fn test_resume_with_details_has_summary() {
        let dir = TempDir::new().unwrap();
        let storage = SessionStorage::new(dir.path().to_path_buf(), "test".to_string());

        let msg1 = make_stored("m1", None, Role::User, "Help me fix the login bug");
        let msg2 = make_stored("m2", Some("m1"), Role::Assistant, "I'll investigate...");
        storage.append(&msg1).await.unwrap();
        storage.append(&msg2).await.unwrap();

        let result = SessionResumer::resume_with_details(&storage).await.unwrap();
        assert_eq!(result.message_count, 2);
        assert!(result.summary.contains("Help me fix the login bug"));
        assert!(result.last_active.is_some());
    }

    #[tokio::test]
    async fn test_resume_branch_linear() {
        let dir = TempDir::new().unwrap();
        let storage = SessionStorage::new(dir.path().to_path_buf(), "branch".to_string());

        let msg1 = make_stored("m1", None, Role::User, "question 1");
        let msg2 = make_stored("m2", Some("m1"), Role::Assistant, "answer 1");
        let msg3 = make_stored("m3", Some("m2"), Role::User, "question 2");
        storage.append(&msg1).await.unwrap();
        storage.append(&msg2).await.unwrap();
        storage.append(&msg3).await.unwrap();

        // Resume from tip m3
        let chain = SessionResumer::resume_branch(&storage, Some("m3")).await.unwrap();
        assert_eq!(chain.len(), 3);
        // First message should be m1
        assert_eq!(chain[0].uuid.as_deref(), Some("m1"));
        assert_eq!(chain[2].uuid.as_deref(), Some("m3"));
    }

    #[tokio::test]
    async fn test_resume_branch_partial() {
        let dir = TempDir::new().unwrap();
        let storage = SessionStorage::new(dir.path().to_path_buf(), "partial".to_string());

        let msg1 = make_stored("m1", None, Role::User, "first");
        let msg2 = make_stored("m2", Some("m1"), Role::Assistant, "second");
        let msg3 = make_stored("m3", Some("m2"), Role::User, "third");
        storage.append(&msg1).await.unwrap();
        storage.append(&msg2).await.unwrap();
        storage.append(&msg3).await.unwrap();

        // Resume from middle of chain
        let chain = SessionResumer::resume_branch(&storage, Some("m2")).await.unwrap();
        assert_eq!(chain.len(), 2);
    }

    #[tokio::test]
    async fn test_resume_branch_no_tip() {
        let dir = TempDir::new().unwrap();
        let storage = SessionStorage::new(dir.path().to_path_buf(), "notip".to_string());

        let msg1 = make_stored("m1", None, Role::User, "hello");
        storage.append(&msg1).await.unwrap();

        // No tip specified returns all messages linearly
        let chain = SessionResumer::resume_branch(&storage, None).await.unwrap();
        assert_eq!(chain.len(), 1);
    }

    #[test]
    fn test_generate_summary_truncation() {
        let long_text = "a".repeat(200);
        let stored = vec![make_stored("m1", None, Role::User, &long_text)];
        let summary = SessionResumer::generate_summary(&stored);
        assert!(summary.len() < 100);
        assert!(summary.ends_with("..."));
    }

    #[test]
    fn test_generate_summary_no_user_message() {
        let stored = vec![make_stored("m1", None, Role::Assistant, "response")];
        let summary = SessionResumer::generate_summary(&stored);
        assert_eq!(summary, "（无文本消息）");
    }
}
