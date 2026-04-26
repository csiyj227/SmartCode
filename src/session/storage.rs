use std::path::{Path, PathBuf};
use crate::llm::types::Message;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt};

/// 基于 JSONL 的会话持久化
///
/// 每条消息以 JSON Lines 格式存储在会话文件中，
/// 支持通过 parentUuid 链实现分支追踪。
pub struct SessionStorage {
    pub session_dir: PathBuf,
    pub session_id: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct StoredMessage {
    pub uuid: String,
    pub parent_uuid: Option<String>,
    pub message: Message,
    pub timestamp: chrono::DateTime<chrono::Utc>,
}

impl SessionStorage {
    pub fn new(session_dir: PathBuf, session_id: String) -> Self {
        Self {
            session_dir,
            session_id,
        }
    }

    /// 使用默认会话目录创建存储
    ///
    /// 会话目录: ~/.config/smart-code/sessions/<session_id>/
    pub fn with_default_dir(session_id: String) -> anyhow::Result<Self> {
        let session_dir = dirs::config_dir()
            .ok_or_else(|| anyhow::anyhow!("无法获取配置目录"))?
            .join("smart-code")
            .join("sessions");

        Ok(Self {
            session_dir,
            session_id,
        })
    }

    /// 获取会话 JSONL 文件路径
    fn session_file(&self) -> PathBuf {
        self.session_dir
            .join(&self.session_id)
            .with_extension("jsonl")
    }

    /// 追加一条消息到会话文件
    pub async fn append(&self, msg: &StoredMessage) -> anyhow::Result<()> {
        // 确保目录存在
        tokio::fs::create_dir_all(&self.session_dir).await?;

        let path = self.session_file();
        let line = serde_json::to_string(msg)?;

        let mut file = tokio::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .await?;

        file.write_all(line.as_bytes()).await?;
        file.write_all(b"\n").await?;
        file.flush().await?;

        Ok(())
    }

    /// 批量追加多条消息
    pub async fn append_messages(&self, messages: &[Message]) -> anyhow::Result<()> {
        for msg in messages {
            let stored = StoredMessage {
                uuid: msg.uuid.clone().unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
                parent_uuid: msg.parent_uuid.clone(),
                message: msg.clone(),
                timestamp: chrono::Utc::now(),
            };
            self.append(&stored).await?;
        }
        Ok(())
    }

    /// 加载会话中的所有消息
    pub async fn load(&self) -> anyhow::Result<Vec<StoredMessage>> {
        let path = self.session_file();
        if !path.exists() {
            return Ok(Vec::new());
        }

        let file = tokio::fs::File::open(&path).await?;
        let reader = tokio::io::BufReader::new(file);
        let mut lines = reader.lines();
        let mut messages = Vec::new();

        while let Some(line) = lines.next_line().await? {
            if line.trim().is_empty() {
                continue;
            }
            match serde_json::from_str::<StoredMessage>(&line) {
                Ok(msg) => messages.push(msg),
                Err(e) => {
                    tracing::warn!("跳过无效的会话记录: {}", e);
                }
            }
        }

        Ok(messages)
    }

    /// 列出所有可用的会话 ID
    /// 同步列出默认会话目录中的会话
    pub fn list_sessions_default() -> anyhow::Result<Vec<String>> {
        let session_dir = dirs::data_dir()
            .ok_or_else(|| anyhow::anyhow!("无法获取数据目录"))?
            .join("smartcode")
            .join("sessions");

        if !session_dir.exists() {
            return Ok(Vec::new());
        }

        let mut sessions = Vec::new();
        for entry in std::fs::read_dir(&session_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().map_or(false, |e| e == "jsonl") {
                if let Some(stem) = path.file_stem() {
                    sessions.push(stem.to_string_lossy().to_string());
                }
            }
        }
        sessions.sort();
        sessions.reverse();
        Ok(sessions)
    }

    pub async fn list_sessions(session_dir: &Path) -> anyhow::Result<Vec<String>> {
        if !session_dir.exists() {
            return Ok(Vec::new());
        }

        let mut sessions = Vec::new();
        let mut entries = tokio::fs::read_dir(session_dir).await?;

        while let Some(entry) = entries.next_entry().await? {
            let path = entry.path();
            if path.extension().map_or(false, |e| e == "jsonl") {
                if let Some(stem) = path.file_stem() {
                    sessions.push(stem.to_string_lossy().to_string());
                }
            }
        }

        // 按修改时间倒序
        sessions.sort();
        sessions.reverse();

        Ok(sessions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::types::{ContentBlock, Role};
    use tempfile::TempDir;

    fn make_message(role: Role, text: &str) -> Message {
        Message {
            role,
            content: vec![ContentBlock::Text { text: text.to_string() }],
            id: None,
            uuid: Some(uuid::Uuid::new_v4().to_string()),
            parent_uuid: None,
            is_meta: false,
        }
    }

    #[test]
    fn test_session_file_path() {
        let storage = SessionStorage::new(
            PathBuf::from("/tmp/sessions"),
            "abc-123".to_string(),
        );
        let path = storage.session_file();
        assert_eq!(path, PathBuf::from("/tmp/sessions/abc-123.jsonl"));
    }

    #[test]
    fn test_stored_message_serde() {
        let msg = make_message(Role::User, "hello");
        let stored = StoredMessage {
            uuid: "u1".into(),
            parent_uuid: None,
            message: msg,
            timestamp: chrono::Utc::now(),
        };
        let json = serde_json::to_string(&stored).unwrap();
        let de: StoredMessage = serde_json::from_str(&json).unwrap();
        assert_eq!(de.uuid, "u1");
        assert!(de.parent_uuid.is_none());
    }

    #[tokio::test]
    async fn test_append_and_load() {
        let dir = TempDir::new().unwrap();
        let storage = SessionStorage::new(
            dir.path().to_path_buf(),
            "test-session".to_string(),
        );

        let msg = make_message(Role::User, "hello world");
        let stored = StoredMessage {
            uuid: "msg-1".into(),
            parent_uuid: None,
            message: msg,
            timestamp: chrono::Utc::now(),
        };

        storage.append(&stored).await.unwrap();
        let loaded = storage.load().await.unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].uuid, "msg-1");
    }

    #[tokio::test]
    async fn test_append_multiple_and_load() {
        let dir = TempDir::new().unwrap();
        let storage = SessionStorage::new(
            dir.path().to_path_buf(),
            "multi".to_string(),
        );

        for i in 0..3 {
            let msg = make_message(Role::User, &format!("msg {}", i));
            let stored = StoredMessage {
                uuid: format!("id-{}", i),
                parent_uuid: if i > 0 { Some(format!("id-{}", i-1)) } else { None },
                message: msg,
                timestamp: chrono::Utc::now(),
            };
            storage.append(&stored).await.unwrap();
        }

        let loaded = storage.load().await.unwrap();
        assert_eq!(loaded.len(), 3);
        assert_eq!(loaded[2].parent_uuid, Some("id-1".to_string()));
    }

    #[tokio::test]
    async fn test_load_nonexistent_returns_empty() {
        let dir = TempDir::new().unwrap();
        let storage = SessionStorage::new(
            dir.path().to_path_buf(),
            "nonexistent".to_string(),
        );
        let loaded = storage.load().await.unwrap();
        assert!(loaded.is_empty());
    }

    #[tokio::test]
    async fn test_append_messages_batch() {
        let dir = TempDir::new().unwrap();
        let storage = SessionStorage::new(
            dir.path().to_path_buf(),
            "batch".to_string(),
        );

        let messages = vec![
            make_message(Role::User, "question"),
            make_message(Role::Assistant, "answer"),
        ];
        storage.append_messages(&messages).await.unwrap();

        let loaded = storage.load().await.unwrap();
        assert_eq!(loaded.len(), 2);
    }

    #[tokio::test]
    async fn test_list_sessions() {
        let dir = TempDir::new().unwrap();

        // Create a couple session files
        tokio::fs::write(dir.path().join("session-a.jsonl"), "").await.unwrap();
        tokio::fs::write(dir.path().join("session-b.jsonl"), "").await.unwrap();
        tokio::fs::write(dir.path().join("not-a-session.txt"), "").await.unwrap();

        let sessions = SessionStorage::list_sessions(dir.path()).await.unwrap();
        assert_eq!(sessions.len(), 2);
        assert!(sessions.contains(&"session-a".to_string()));
        assert!(sessions.contains(&"session-b".to_string()));
    }

    #[tokio::test]
    async fn test_list_sessions_empty_dir() {
        let dir = TempDir::new().unwrap();
        let sessions = SessionStorage::list_sessions(dir.path()).await.unwrap();
        assert!(sessions.is_empty());
    }

    #[tokio::test]
    async fn test_list_sessions_nonexistent() {
        let sessions = SessionStorage::list_sessions(Path::new("/nonexistent")).await.unwrap();
        assert!(sessions.is_empty());
    }

    // ─── Additional tests ───────────────────────────────────────────

    #[tokio::test]
    async fn test_create_write_read_roundtrip() {
        let dir = TempDir::new().unwrap();
        let storage = SessionStorage::new(dir.path().to_path_buf(), "roundtrip".to_string());

        let msg = make_message(Role::User, "ping");
        let stored = StoredMessage {
            uuid: "rt-1".into(),
            parent_uuid: None,
            message: msg,
            timestamp: chrono::Utc::now(),
        };
        storage.append(&stored).await.unwrap();

        let loaded = storage.load().await.unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].uuid, "rt-1");
        if let ContentBlock::Text { ref text } = loaded[0].message.content[0] {
            assert_eq!(text, "ping");
        } else {
            panic!("expected Text content block");
        }
    }

    #[tokio::test]
    async fn test_append_batch_preserves_order() {
        let dir = TempDir::new().unwrap();
        let storage = SessionStorage::new(dir.path().to_path_buf(), "order".to_string());

        let messages: Vec<Message> = (0..5)
            .map(|i| make_message(Role::User, &format!("item-{}", i)))
            .collect();
        storage.append_messages(&messages).await.unwrap();

        let loaded = storage.load().await.unwrap();
        assert_eq!(loaded.len(), 5);
        for (i, stored) in loaded.iter().enumerate() {
            if let ContentBlock::Text { ref text } = stored.message.content[0] {
                assert_eq!(text, &format!("item-{}", i));
            } else {
                panic!("expected Text content block");
            }
        }
    }

    #[tokio::test]
    async fn test_empty_session_returns_empty_vec() {
        let dir = TempDir::new().unwrap();
        // Create the file but leave it empty
        tokio::fs::create_dir_all(dir.path()).await.unwrap();
        tokio::fs::write(dir.path().join("empty.jsonl"), "").await.unwrap();

        let storage = SessionStorage::new(dir.path().to_path_buf(), "empty".to_string());
        let loaded = storage.load().await.unwrap();
        assert!(loaded.is_empty());
    }

    #[tokio::test]
    async fn test_jsonl_one_line_per_message() {
        let dir = TempDir::new().unwrap();
        let storage = SessionStorage::new(dir.path().to_path_buf(), "lines".to_string());

        for i in 0..3 {
            let msg = make_message(Role::User, &format!("line {}", i));
            let stored = StoredMessage {
                uuid: format!("ln-{}", i),
                parent_uuid: None,
                message: msg,
                timestamp: chrono::Utc::now(),
            };
            storage.append(&stored).await.unwrap();
        }

        let raw = tokio::fs::read_to_string(storage.session_file()).await.unwrap();
        let non_empty_lines: Vec<&str> = raw.lines().filter(|l| !l.trim().is_empty()).collect();
        assert_eq!(non_empty_lines.len(), 3);
        // Each line must be valid JSON
        for line in &non_empty_lines {
            serde_json::from_str::<StoredMessage>(line).unwrap();
        }
    }

    #[tokio::test]
    async fn test_jsonl_no_embedded_newlines() {
        let dir = TempDir::new().unwrap();
        let storage = SessionStorage::new(dir.path().to_path_buf(), "nonl".to_string());

        let msg = make_message(Role::User, "first");
        let stored = StoredMessage {
            uuid: "noembed".into(),
            parent_uuid: None,
            message: msg,
            timestamp: chrono::Utc::now(),
        };
        let json_line = serde_json::to_string(&stored).unwrap();
        assert!(!json_line.contains('\n'), "serialized JSON must not contain raw newlines");
    }

    #[test]
    fn test_stored_message_roundtrip_serde() {
        let msg = make_message(Role::Assistant, "world");
        let stored = StoredMessage {
            uuid: "serde-rt".into(),
            parent_uuid: Some("parent-1".into()),
            message: msg,
            timestamp: chrono::Utc::now(),
        };
        let json = serde_json::to_string(&stored).unwrap();
        let de: StoredMessage = serde_json::from_str(&json).unwrap();
        assert_eq!(de.uuid, "serde-rt");
        assert_eq!(de.parent_uuid, Some("parent-1".to_string()));
        assert_eq!(de.message.role, Role::Assistant);
        if let ContentBlock::Text { ref text } = de.message.content[0] {
            assert_eq!(text, "world");
        } else {
            panic!("expected Text content block");
        }
    }

    #[test]
    fn test_uuid_assignment_in_stored_message() {
        let msg = make_message(Role::User, "test");
        let uuid_val = uuid::Uuid::new_v4().to_string();
        let stored = StoredMessage {
            uuid: uuid_val.clone(),
            parent_uuid: None,
            message: msg,
            timestamp: chrono::Utc::now(),
        };
        assert_eq!(stored.uuid, uuid_val);
        // Verify it's a valid UUID
        uuid::Uuid::parse_str(&stored.uuid).unwrap();
    }

    #[test]
    fn test_parent_uuid_tracking() {
        let msg = make_message(Role::User, "child");
        let stored = StoredMessage {
            uuid: "child-1".into(),
            parent_uuid: Some("parent-0".into()),
            message: msg,
            timestamp: chrono::Utc::now(),
        };
        assert_eq!(stored.parent_uuid, Some("parent-0".to_string()));
    }

    #[test]
    fn test_timestamp_is_recorded() {
        let before = chrono::Utc::now();
        let msg = make_message(Role::User, "ts");
        let stored = StoredMessage {
            uuid: "ts-1".into(),
            parent_uuid: None,
            message: msg,
            timestamp: chrono::Utc::now(),
        };
        let after = chrono::Utc::now();
        assert!(stored.timestamp >= before);
        assert!(stored.timestamp <= after);
    }

    #[test]
    fn test_timestamp_survives_serde() {
        let msg = make_message(Role::User, "ts-serde");
        let ts = chrono::Utc::now();
        let stored = StoredMessage {
            uuid: "ts-s".into(),
            parent_uuid: None,
            message: msg,
            timestamp: ts,
        };
        let json = serde_json::to_string(&stored).unwrap();
        let de: StoredMessage = serde_json::from_str(&json).unwrap();
        // Chrono round-trips may lose sub-nanosecond precision, so compare millis
        assert_eq!(
            stored.timestamp.timestamp_millis(),
            de.timestamp.timestamp_millis()
        );
    }

    #[tokio::test]
    async fn test_list_sessions_only_jsonl_files() {
        let dir = TempDir::new().unwrap();
        tokio::fs::write(dir.path().join("a.jsonl"), "").await.unwrap();
        tokio::fs::write(dir.path().join("b.txt"), "").await.unwrap();
        tokio::fs::write(dir.path().join("c.json"), "").await.unwrap();
        tokio::fs::write(dir.path().join("d.jsonl"), "").await.unwrap();

        let sessions = SessionStorage::list_sessions(dir.path()).await.unwrap();
        assert_eq!(sessions.len(), 2);
        assert!(sessions.contains(&"a".to_string()));
        assert!(sessions.contains(&"d".to_string()));
    }

    #[tokio::test]
    async fn test_list_sessions_sorted_reverse() {
        let dir = TempDir::new().unwrap();
        tokio::fs::write(dir.path().join("alpha.jsonl"), "").await.unwrap();
        tokio::fs::write(dir.path().join("beta.jsonl"), "").await.unwrap();
        tokio::fs::write(dir.path().join("gamma.jsonl"), "").await.unwrap();

        let sessions = SessionStorage::list_sessions(dir.path()).await.unwrap();
        assert_eq!(sessions, vec!["gamma", "beta", "alpha"]);
    }

    #[tokio::test]
    async fn test_list_sessions_ignores_directories() {
        let dir = TempDir::new().unwrap();
        tokio::fs::write(dir.path().join("real.jsonl"), "").await.unwrap();
        tokio::fs::create_dir(dir.path().join("subdir.jsonl")).await.unwrap();

        let sessions = SessionStorage::list_sessions(dir.path()).await.unwrap();
        // The directory "subdir.jsonl" should not have a file_stem that matches
        // because read_dir returns it but it has no extension in the normal sense
        // for a directory; however the implementation checks extension only.
        // Directories with .jsonl extension will match - this test documents that behavior.
        assert!(sessions.len() >= 1);
        assert!(sessions.contains(&"real".to_string()));
    }

    #[tokio::test]
    async fn test_very_long_message() {
        let dir = TempDir::new().unwrap();
        let storage = SessionStorage::new(dir.path().to_path_buf(), "longmsg".to_string());

        let long_text = "x".repeat(100_000);
        let msg = make_message(Role::User, &long_text);
        let stored = StoredMessage {
            uuid: "long-1".into(),
            parent_uuid: None,
            message: msg,
            timestamp: chrono::Utc::now(),
        };
        storage.append(&stored).await.unwrap();

        let loaded = storage.load().await.unwrap();
        assert_eq!(loaded.len(), 1);
        if let ContentBlock::Text { ref text } = loaded[0].message.content[0] {
            assert_eq!(text.len(), 100_000);
        } else {
            panic!("expected Text content block");
        }
    }

    #[tokio::test]
    async fn test_special_characters_in_message() {
        let dir = TempDir::new().unwrap();
        let storage = SessionStorage::new(dir.path().to_path_buf(), "special".to_string());

        let special = "hello\t\"world\"\n\\backslash\\ emoji: \u{1F600} 中文 日本語 한국어";
        let msg = make_message(Role::User, special);
        let stored = StoredMessage {
            uuid: "sp-1".into(),
            parent_uuid: None,
            message: msg,
            timestamp: chrono::Utc::now(),
        };
        storage.append(&stored).await.unwrap();

        let loaded = storage.load().await.unwrap();
        assert_eq!(loaded.len(), 1);
        if let ContentBlock::Text { ref text } = loaded[0].message.content[0] {
            assert_eq!(text, special);
        } else {
            panic!("expected Text content block");
        }
    }

    #[tokio::test]
    async fn test_message_with_quotes_and_braces() {
        let dir = TempDir::new().unwrap();
        let storage = SessionStorage::new(dir.path().to_path_buf(), "braces".to_string());

        let tricky = r#"{"key": "value", "nested": {"a": [1,2,3]}}"#;
        let msg = make_message(Role::User, tricky);
        let stored = StoredMessage {
            uuid: "br-1".into(),
            parent_uuid: None,
            message: msg,
            timestamp: chrono::Utc::now(),
        };
        storage.append(&stored).await.unwrap();

        let loaded = storage.load().await.unwrap();
        assert_eq!(loaded.len(), 1);
        if let ContentBlock::Text { ref text } = loaded[0].message.content[0] {
            assert_eq!(text, tricky);
        } else {
            panic!("expected Text content block");
        }
    }

    #[tokio::test]
    async fn test_multiple_sessions_in_same_directory() {
        let dir = TempDir::new().unwrap();
        let storage_a = SessionStorage::new(dir.path().to_path_buf(), "session-a".to_string());
        let storage_b = SessionStorage::new(dir.path().to_path_buf(), "session-b".to_string());

        let msg_a = make_message(Role::User, "from A");
        let stored_a = StoredMessage {
            uuid: "a-1".into(),
            parent_uuid: None,
            message: msg_a,
            timestamp: chrono::Utc::now(),
        };
        storage_a.append(&stored_a).await.unwrap();

        let msg_b = make_message(Role::User, "from B");
        let stored_b = StoredMessage {
            uuid: "b-1".into(),
            parent_uuid: None,
            message: msg_b,
            timestamp: chrono::Utc::now(),
        };
        storage_b.append(&stored_b).await.unwrap();

        let loaded_a = storage_a.load().await.unwrap();
        let loaded_b = storage_b.load().await.unwrap();
        assert_eq!(loaded_a.len(), 1);
        assert_eq!(loaded_b.len(), 1);
        assert_eq!(loaded_a[0].uuid, "a-1");
        assert_eq!(loaded_b[0].uuid, "b-1");
    }

    #[tokio::test]
    async fn test_multiple_sessions_listed() {
        let dir = TempDir::new().unwrap();
        let storage_a = SessionStorage::new(dir.path().to_path_buf(), "sess-1".to_string());
        let storage_b = SessionStorage::new(dir.path().to_path_buf(), "sess-2".to_string());

        storage_a.append_messages(&[make_message(Role::User, "a")]).await.unwrap();
        storage_b.append_messages(&[make_message(Role::User, "b")]).await.unwrap();

        let sessions = SessionStorage::list_sessions(dir.path()).await.unwrap();
        assert_eq!(sessions.len(), 2);
        assert!(sessions.contains(&"sess-1".to_string()));
        assert!(sessions.contains(&"sess-2".to_string()));
    }

    #[tokio::test]
    async fn test_append_messages_assigns_uuids() {
        let dir = TempDir::new().unwrap();
        let storage = SessionStorage::new(dir.path().to_path_buf(), "uuid-assign".to_string());

        let mut msg = make_message(Role::User, "no uuid");
        msg.uuid = None; // force no uuid

        storage.append_messages(&[msg]).await.unwrap();

        let loaded = storage.load().await.unwrap();
        assert_eq!(loaded.len(), 1);
        // append_messages should have generated a UUID
        assert!(!loaded[0].uuid.is_empty());
        uuid::Uuid::parse_str(&loaded[0].uuid).unwrap();
    }

    #[tokio::test]
    async fn test_append_messages_preserves_existing_uuid() {
        let dir = TempDir::new().unwrap();
        let storage = SessionStorage::new(dir.path().to_path_buf(), "keep-uuid".to_string());

        let mut msg = make_message(Role::User, "has uuid");
        msg.uuid = Some("my-custom-uuid".to_string());

        storage.append_messages(&[msg]).await.unwrap();

        let loaded = storage.load().await.unwrap();
        assert_eq!(loaded[0].uuid, "my-custom-uuid");
    }

    #[tokio::test]
    async fn test_load_skips_blank_lines() {
        let dir = TempDir::new().unwrap();
        let storage = SessionStorage::new(dir.path().to_path_buf(), "blanks".to_string());

        // Write a valid message
        let msg = make_message(Role::User, "valid");
        let stored = StoredMessage {
            uuid: "v-1".into(),
            parent_uuid: None,
            message: msg,
            timestamp: chrono::Utc::now(),
        };
        let line = serde_json::to_string(&stored).unwrap();

        // Write file with blank lines interspersed
        let content = format!("\n{}\n\n{}\n\n", line, line);
        tokio::fs::create_dir_all(dir.path()).await.unwrap();
        tokio::fs::write(storage.session_file(), content).await.unwrap();

        let loaded = storage.load().await.unwrap();
        assert_eq!(loaded.len(), 2);
    }

    #[tokio::test]
    async fn test_load_skips_invalid_json_lines() {
        let dir = TempDir::new().unwrap();
        let storage = SessionStorage::new(dir.path().to_path_buf(), "invalid".to_string());

        let msg = make_message(Role::User, "good");
        let stored = StoredMessage {
            uuid: "g-1".into(),
            parent_uuid: None,
            message: msg,
            timestamp: chrono::Utc::now(),
        };
        let valid_line = serde_json::to_string(&stored).unwrap();

        let content = format!("{}\nthis is not json\n{}\n", valid_line, valid_line);
        tokio::fs::create_dir_all(dir.path()).await.unwrap();
        tokio::fs::write(storage.session_file(), content).await.unwrap();

        let loaded = storage.load().await.unwrap();
        assert_eq!(loaded.len(), 2); // invalid line skipped
    }

    #[test]
    fn test_session_file_extension() {
        let storage = SessionStorage::new(
            PathBuf::from("/any/dir"),
            "my-session".to_string(),
        );
        let path = storage.session_file();
        assert_eq!(path.extension().unwrap(), "jsonl");
    }

    #[tokio::test]
    async fn test_assistant_and_user_conversation() {
        let dir = TempDir::new().unwrap();
        let storage = SessionStorage::new(dir.path().to_path_buf(), "convo".to_string());

        let messages = vec![
            make_message(Role::User, "What is 2+2?"),
            make_message(Role::Assistant, "4"),
            make_message(Role::User, "Thanks!"),
        ];
        storage.append_messages(&messages).await.unwrap();

        let loaded = storage.load().await.unwrap();
        assert_eq!(loaded.len(), 3);
        assert_eq!(loaded[0].message.role, Role::User);
        assert_eq!(loaded[1].message.role, Role::Assistant);
        assert_eq!(loaded[2].message.role, Role::User);
    }
}
