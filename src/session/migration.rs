//! Session format migration — upgrade old session files to the current format.
//!
//! Each session file carries a `version` field. When loading a session whose
//! version is older than the current one, `migrate_session` applies a chain of
//! transformations to bring it up to date.

use serde_json::Value;

/// Known session file format versions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SessionVersion {
    /// Initial format (no explicit version field).
    V1,
    /// Added `metadata` map and `updated_at` field.
    V2,
    /// Added `model` field at top level, normalized message format.
    V3,
}

impl SessionVersion {
    /// The latest / current version that new sessions are created with.
    pub const CURRENT: SessionVersion = SessionVersion::V3;

    /// Parse a version from its integer representation.
    pub fn from_u64(v: u64) -> Option<Self> {
        match v {
            1 => Some(Self::V1),
            2 => Some(Self::V2),
            3 => Some(Self::V3),
            _ => None,
        }
    }

    /// Convert to the integer representation stored in JSON.
    pub fn as_u64(self) -> u64 {
        match self {
            Self::V1 => 1,
            Self::V2 => 2,
            Self::V3 => 3,
        }
    }
}

impl std::fmt::Display for SessionVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "v{}", self.as_u64())
    }
}

/// Detect the version of a session file from its JSON representation.
///
/// If no `version` field is present, the file is assumed to be V1.
pub fn detect_version(data: &Value) -> SessionVersion {
    data.get("version")
        .and_then(|v| v.as_u64())
        .and_then(SessionVersion::from_u64)
        .unwrap_or(SessionVersion::V1)
}

/// Migrate a session JSON value from its current version to `SessionVersion::CURRENT`.
///
/// Returns `true` if any migration was applied.
pub fn migrate_session(data: &mut Value) -> bool {
    let start_version = detect_version(data);
    if start_version >= SessionVersion::CURRENT {
        return false;
    }

    let mut version = start_version;

    if version == SessionVersion::V1 {
        migrate_v1_to_v2(data);
        version = SessionVersion::V2;
    }

    if version == SessionVersion::V2 {
        migrate_v2_to_v3(data);
        // version = SessionVersion::V3; // final
    }

    // Stamp the current version
    if let Some(obj) = data.as_object_mut() {
        obj.insert("version".into(), Value::Number(SessionVersion::CURRENT.as_u64().into()));
    }

    true
}

/// V1 -> V2: add `metadata` object and `updated_at` (copy from `created_at`).
fn migrate_v1_to_v2(data: &mut Value) {
    if let Some(obj) = data.as_object_mut() {
        if !obj.contains_key("metadata") {
            obj.insert("metadata".into(), Value::Object(serde_json::Map::new()));
        }
        if !obj.contains_key("updated_at") {
            let created = obj.get("created_at").and_then(|v| v.as_u64()).unwrap_or(0);
            obj.insert("updated_at".into(), Value::Number(created.into()));
        }
        obj.insert("version".into(), Value::Number(2.into()));
    }
}

/// V2 -> V3: ensure top-level `model` field exists (default "unknown"), normalize messages.
fn migrate_v2_to_v3(session_data: &mut Value) {
    if let Some(obj) = session_data.as_object_mut() {
        if !obj.contains_key("model") {
            obj.insert("model".into(), Value::String("unknown".into()));
        }
        // Normalize messages: ensure each message has a `role` field
        if let Some(Value::Array(msgs)) = obj.get_mut("messages") {
            for msg in msgs.iter_mut() {
                if let Some(msg_obj) = msg.as_object_mut() {
                    if !msg_obj.contains_key("role") {
                        msg_obj.insert("role".into(), Value::String("user".into()));
                    }
                }
            }
        }
        obj.insert("version".into(), Value::Number(3.into()));
    }
}

/// Check whether a session needs migration.
pub fn needs_migration(data: &Value) -> bool {
    detect_version(data) < SessionVersion::CURRENT
}

/// Return a human-readable description of what the migration will do.
pub fn describe_migration(from: SessionVersion, to: SessionVersion) -> String {
    if from >= to {
        return "No migration needed.".to_string();
    }
    let mut steps = Vec::new();
    if from < SessionVersion::V2 {
        steps.push("Add metadata map and updated_at timestamp");
    }
    if from < SessionVersion::V3 {
        steps.push("Add model field and normalize message format");
    }
    format!(
        "Migrate from {} to {}: {}",
        from,
        to,
        steps.join("; ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_version_from_u64() {
        assert_eq!(SessionVersion::from_u64(1), Some(SessionVersion::V1));
        assert_eq!(SessionVersion::from_u64(2), Some(SessionVersion::V2));
        assert_eq!(SessionVersion::from_u64(3), Some(SessionVersion::V3));
        assert_eq!(SessionVersion::from_u64(0), None);
        assert_eq!(SessionVersion::from_u64(99), None);
    }

    #[test]
    fn test_version_as_u64() {
        assert_eq!(SessionVersion::V1.as_u64(), 1);
        assert_eq!(SessionVersion::V2.as_u64(), 2);
        assert_eq!(SessionVersion::V3.as_u64(), 3);
    }

    #[test]
    fn test_version_display() {
        assert_eq!(format!("{}", SessionVersion::V1), "v1");
        assert_eq!(format!("{}", SessionVersion::V3), "v3");
    }

    #[test]
    fn test_version_ordering() {
        assert!(SessionVersion::V1 < SessionVersion::V2);
        assert!(SessionVersion::V2 < SessionVersion::V3);
        assert!(SessionVersion::V1 < SessionVersion::V3);
    }

    #[test]
    fn test_detect_version_no_field() {
        let data = json!({"id": "s1", "messages": []});
        assert_eq!(detect_version(&data), SessionVersion::V1);
    }

    #[test]
    fn test_detect_version_explicit() {
        let data = json!({"version": 2, "id": "s1"});
        assert_eq!(detect_version(&data), SessionVersion::V2);
    }

    #[test]
    fn test_detect_version_unknown_falls_to_v1() {
        let data = json!({"version": 999});
        assert_eq!(detect_version(&data), SessionVersion::V1);
    }

    #[test]
    fn test_needs_migration_v1() {
        let data = json!({"id": "s1"});
        assert!(needs_migration(&data));
    }

    #[test]
    fn test_needs_migration_current() {
        let data = json!({"version": 3});
        assert!(!needs_migration(&data));
    }

    #[test]
    fn test_migrate_v1_to_current() {
        let mut data = json!({
            "id": "s1",
            "created_at": 1000,
            "messages": [
                {"content": "hello"}
            ]
        });

        assert!(migrate_session(&mut data));
        assert_eq!(data["version"], 3);
        assert!(data["metadata"].is_object());
        assert_eq!(data["updated_at"], 1000);
        assert_eq!(data["model"], "unknown");
        // Message should get a default role
        assert_eq!(data["messages"][0]["role"], "user");
    }

    #[test]
    fn test_migrate_v2_to_current() {
        let mut data = json!({
            "version": 2,
            "id": "s1",
            "metadata": {"key": "val"},
            "updated_at": 2000,
            "messages": [
                {"role": "assistant", "content": "hi"}
            ]
        });

        assert!(migrate_session(&mut data));
        assert_eq!(data["version"], 3);
        assert_eq!(data["model"], "unknown");
        // Existing role should be preserved
        assert_eq!(data["messages"][0]["role"], "assistant");
    }

    #[test]
    fn test_migrate_v3_noop() {
        let mut data = json!({
            "version": 3,
            "id": "s1",
            "model": "smartcode",
            "metadata": {},
            "messages": []
        });

        assert!(!migrate_session(&mut data));
        assert_eq!(data["version"], 3);
    }

    #[test]
    fn test_migrate_preserves_existing_fields() {
        let mut data = json!({
            "id": "keep-me",
            "title": "Important",
            "created_at": 500,
            "messages": [],
            "extra_field": "preserved"
        });

        migrate_session(&mut data);
        assert_eq!(data["id"], "keep-me");
        assert_eq!(data["title"], "Important");
        assert_eq!(data["extra_field"], "preserved");
    }

    #[test]
    fn test_migrate_v1_adds_metadata() {
        let mut data = json!({"id": "s1", "created_at": 100, "messages": []});
        migrate_session(&mut data);
        assert!(data["metadata"].is_object());
        assert!(data["metadata"].as_object().unwrap().is_empty());
    }

    #[test]
    fn test_migrate_does_not_overwrite_existing_model() {
        let mut data = json!({
            "version": 2,
            "id": "s1",
            "model": "gpt-4",
            "metadata": {},
            "updated_at": 100,
            "messages": []
        });
        migrate_session(&mut data);
        assert_eq!(data["model"], "gpt-4");
    }

    #[test]
    fn test_describe_migration_v1_to_v3() {
        let desc = describe_migration(SessionVersion::V1, SessionVersion::V3);
        assert!(desc.contains("v1"));
        assert!(desc.contains("v3"));
        assert!(desc.contains("metadata"));
        assert!(desc.contains("model"));
    }

    #[test]
    fn test_describe_migration_no_op() {
        let desc = describe_migration(SessionVersion::V3, SessionVersion::V3);
        assert_eq!(desc, "No migration needed.");
    }

    #[test]
    fn test_current_is_v3() {
        assert_eq!(SessionVersion::CURRENT, SessionVersion::V3);
    }
}
