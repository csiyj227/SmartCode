use serde::{Deserialize, Serialize};

/// All hook event types that can trigger user-defined handlers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HookEvent {
    // ── Session lifecycle ──
    SessionStart,
    SessionEnd,

    // ── Message lifecycle ──
    BeforeUserMessage,
    AfterUserMessage,
    BeforeAssistantResponse,
    AfterAssistantResponse,

    // ── Tool lifecycle ──
    BeforeToolCall,
    AfterToolCall,
    ToolError,

    // ── Permission events ──
    PermissionAsk,
    PermissionAllow,
    PermissionDeny,

    // ── Context events ──
    BeforeCompact,
    AfterCompact,

    // ── File events ──
    BeforeFileEdit,
    AfterFileEdit,
    BeforeFileWrite,
    AfterFileWrite,

    // ── Bash events ──
    BeforeBashExec,
    AfterBashExec,

    // ── Agent events ──
    SubagentSpawn,
    SubagentComplete,

    // ── Memory events ──
    MemoryExtract,
    MemorySave,

    // ── Git events ──
    BeforeGitCommit,
    AfterGitCommit,

    // ── Prompt events ──
    PromptSubmit,
}

impl HookEvent {
    /// 从字符串解析事件类型（snake_case 格式）
    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "session_start" => Some(Self::SessionStart),
            "session_end" => Some(Self::SessionEnd),
            "before_user_message" => Some(Self::BeforeUserMessage),
            "after_user_message" => Some(Self::AfterUserMessage),
            "before_assistant_response" => Some(Self::BeforeAssistantResponse),
            "after_assistant_response" => Some(Self::AfterAssistantResponse),
            "before_tool_call" => Some(Self::BeforeToolCall),
            "after_tool_call" => Some(Self::AfterToolCall),
            "tool_error" => Some(Self::ToolError),
            "permission_ask" => Some(Self::PermissionAsk),
            "permission_allow" => Some(Self::PermissionAllow),
            "permission_deny" => Some(Self::PermissionDeny),
            "before_compact" => Some(Self::BeforeCompact),
            "after_compact" => Some(Self::AfterCompact),
            "before_file_edit" => Some(Self::BeforeFileEdit),
            "after_file_edit" => Some(Self::AfterFileEdit),
            "before_file_write" => Some(Self::BeforeFileWrite),
            "after_file_write" => Some(Self::AfterFileWrite),
            "before_bash_exec" => Some(Self::BeforeBashExec),
            "after_bash_exec" => Some(Self::AfterBashExec),
            "subagent_spawn" => Some(Self::SubagentSpawn),
            "subagent_complete" => Some(Self::SubagentComplete),
            "memory_extract" => Some(Self::MemoryExtract),
            "memory_save" => Some(Self::MemorySave),
            "before_git_commit" => Some(Self::BeforeGitCommit),
            "after_git_commit" => Some(Self::AfterGitCommit),
            "prompt_submit" => Some(Self::PromptSubmit),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_from_str_all_variants() {
        let cases = vec![
            ("session_start", HookEvent::SessionStart),
            ("session_end", HookEvent::SessionEnd),
            ("before_user_message", HookEvent::BeforeUserMessage),
            ("after_user_message", HookEvent::AfterUserMessage),
            ("before_assistant_response", HookEvent::BeforeAssistantResponse),
            ("after_assistant_response", HookEvent::AfterAssistantResponse),
            ("before_tool_call", HookEvent::BeforeToolCall),
            ("after_tool_call", HookEvent::AfterToolCall),
            ("tool_error", HookEvent::ToolError),
            ("permission_ask", HookEvent::PermissionAsk),
            ("permission_allow", HookEvent::PermissionAllow),
            ("permission_deny", HookEvent::PermissionDeny),
            ("before_compact", HookEvent::BeforeCompact),
            ("after_compact", HookEvent::AfterCompact),
            ("before_file_edit", HookEvent::BeforeFileEdit),
            ("after_file_edit", HookEvent::AfterFileEdit),
            ("before_file_write", HookEvent::BeforeFileWrite),
            ("after_file_write", HookEvent::AfterFileWrite),
            ("before_bash_exec", HookEvent::BeforeBashExec),
            ("after_bash_exec", HookEvent::AfterBashExec),
            ("subagent_spawn", HookEvent::SubagentSpawn),
            ("subagent_complete", HookEvent::SubagentComplete),
            ("memory_extract", HookEvent::MemoryExtract),
            ("memory_save", HookEvent::MemorySave),
            ("before_git_commit", HookEvent::BeforeGitCommit),
            ("after_git_commit", HookEvent::AfterGitCommit),
            ("prompt_submit", HookEvent::PromptSubmit),
        ];
        for (s, expected) in cases {
            assert_eq!(HookEvent::from_str(s), Some(expected), "failed for '{}'", s);
        }
    }

    #[test]
    fn test_from_str_invalid() {
        assert_eq!(HookEvent::from_str(""), None);
        assert_eq!(HookEvent::from_str("unknown_event"), None);
        assert_eq!(HookEvent::from_str("SessionStart"), None); // not snake_case
        assert_eq!(HookEvent::from_str("BEFORE_TOOL_CALL"), None);
    }

    #[test]
    fn test_serde_roundtrip() {
        let event = HookEvent::BeforeToolCall;
        let json = serde_json::to_string(&event).unwrap();
        assert_eq!(json, "\"before_tool_call\"");
        let deserialized: HookEvent = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized, event);
    }

    #[test]
    fn test_serde_all_variants_are_snake_case() {
        let events = vec![
            HookEvent::SessionStart,
            HookEvent::ToolError,
            HookEvent::PermissionDeny,
            HookEvent::SubagentSpawn,
            HookEvent::MemorySave,
            HookEvent::PromptSubmit,
        ];
        for event in events {
            let json = serde_json::to_string(&event).unwrap();
            // Should be quoted snake_case
            assert!(json.starts_with('"') && json.ends_with('"'), "not a JSON string: {}", json);
            let inner = &json[1..json.len()-1];
            assert!(!inner.contains(char::is_uppercase), "not snake_case: {}", inner);
        }
    }

    #[test]
    fn test_hook_event_eq_and_hash() {
        use std::collections::HashSet;
        let mut set = HashSet::new();
        set.insert(HookEvent::BeforeToolCall);
        set.insert(HookEvent::AfterToolCall);
        set.insert(HookEvent::BeforeToolCall); // duplicate
        assert_eq!(set.len(), 2);
    }
}
