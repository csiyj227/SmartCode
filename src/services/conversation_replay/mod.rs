//! Conversation replay service
//!
//! Replays saved conversation sessions, supporting seeking to specific
//! turns, filtering messages by tool type, and searching within message
//! content. Useful for debugging and reviewing past sessions.

use std::collections::HashSet;

/// Role in a replayed message.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ReplayRole {
    User,
    Assistant,
    System,
    Tool,
}

/// A single message in a replay session.
#[derive(Debug, Clone)]
pub struct ReplayMessage {
    pub role: ReplayRole,
    pub content: String,
    /// The conversation turn this message belongs to (0-indexed).
    pub turn: usize,
    /// Optional tool name if this is a tool call/result.
    pub tool_name: Option<String>,
    /// Timestamp as seconds since UNIX epoch.
    pub timestamp: u64,
}

impl ReplayMessage {
    /// Create a new replay message.
    pub fn new(role: ReplayRole, content: impl Into<String>, turn: usize, timestamp: u64) -> Self {
        Self {
            role,
            content: content.into(),
            turn,
            tool_name: None,
            timestamp,
        }
    }

    /// Attach a tool name to this message.
    pub fn with_tool(mut self, tool_name: impl Into<String>) -> Self {
        self.tool_name = Some(tool_name.into());
        self
    }

    /// Check if this message contains the given substring (case-insensitive).
    pub fn contains(&self, query: &str) -> bool {
        let lower_content = self.content.to_lowercase();
        let lower_query = query.to_lowercase();
        lower_content.contains(&lower_query)
    }
}

/// A loaded session ready for replay.
#[derive(Debug, Clone)]
pub struct ReplaySession {
    pub session_id: String,
    pub model: String,
    pub messages: Vec<ReplayMessage>,
    pub total_turns: usize,
}

/// Filter criteria for replay messages.
#[derive(Debug, Clone, Default)]
pub struct ReplayFilter {
    /// Only include messages from these roles.
    pub roles: Option<HashSet<ReplayRole>>,
    /// Only include messages involving these tool names.
    pub tool_names: Option<HashSet<String>>,
    /// Only include messages containing this text (case-insensitive).
    pub text_query: Option<String>,
    /// Only include messages from these turns (inclusive range).
    pub turn_range: Option<(usize, usize)>,
}

impl ReplayFilter {
    /// Create an empty filter (matches everything).
    pub fn new() -> Self {
        Self::default()
    }

    /// Filter by roles.
    pub fn with_roles(mut self, roles: Vec<ReplayRole>) -> Self {
        self.roles = Some(roles.into_iter().collect());
        self
    }

    /// Filter by tool names.
    pub fn with_tools(mut self, tool_names: Vec<String>) -> Self {
        self.tool_names = Some(tool_names.into_iter().collect());
        self
    }

    /// Filter by text content.
    pub fn with_text(mut self, query: impl Into<String>) -> Self {
        self.text_query = Some(query.into());
        self
    }

    /// Filter by turn range (inclusive).
    pub fn with_turn_range(mut self, start: usize, end: usize) -> Self {
        self.turn_range = Some((start, end));
        self
    }

    /// Check whether a message passes this filter.
    pub fn matches(&self, msg: &ReplayMessage) -> bool {
        if let Some(ref roles) = self.roles {
            if !roles.contains(&msg.role) {
                return false;
            }
        }
        if let Some(ref tools) = self.tool_names {
            match &msg.tool_name {
                Some(name) if tools.contains(name) => {}
                Some(_) => return false,
                None => return false,
            }
        }
        if let Some(ref query) = self.text_query {
            if !msg.contains(query) {
                return false;
            }
        }
        if let Some((start, end)) = self.turn_range {
            if msg.turn < start || msg.turn > end {
                return false;
            }
        }
        true
    }
}

/// Search result pointing to a specific message.
#[derive(Debug, Clone)]
pub struct SearchHit {
    /// Index of the message in the session.
    pub message_index: usize,
    /// Turn number of the matching message.
    pub turn: usize,
    /// A snippet of the matching content (up to `snippet_len` chars).
    pub snippet: String,
}

/// Conversation replay engine.
#[derive(Debug)]
pub struct ConversationReplay {
    session: Option<ReplaySession>,
    /// Current playback position (message index).
    cursor: usize,
}

impl ConversationReplay {
    /// Create a new empty replay engine.
    pub fn new() -> Self {
        Self {
            session: None,
            cursor: 0,
        }
    }

    /// Load a session for replay.
    pub fn load_session(&mut self, session: ReplaySession) {
        self.session = Some(session);
        self.cursor = 0;
    }

    /// Unload the current session.
    pub fn unload(&mut self) {
        self.session = None;
        self.cursor = 0;
    }

    /// Whether a session is currently loaded.
    pub fn is_loaded(&self) -> bool {
        self.session.is_some()
    }

    /// Get the loaded session reference.
    pub fn session(&self) -> Option<&ReplaySession> {
        self.session.as_ref()
    }

    /// Current cursor position.
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Replay the next N messages from the current cursor position.
    /// Returns the messages and advances the cursor.
    pub fn replay_messages(&mut self, count: usize) -> Vec<&ReplayMessage> {
        let session = match &self.session {
            Some(s) => s,
            None => return Vec::new(),
        };
        let start = self.cursor;
        let end = (start + count).min(session.messages.len());
        self.cursor = end;
        session.messages[start..end].iter().collect()
    }

    /// Replay all remaining messages from the cursor.
    pub fn replay_all_remaining(&mut self) -> Vec<&ReplayMessage> {
        let remaining = self
            .session
            .as_ref()
            .map(|s| s.messages.len().saturating_sub(self.cursor))
            .unwrap_or(0);
        self.replay_messages(remaining)
    }

    /// Seek to the start of a specific turn.
    /// Returns `true` if the turn was found and cursor moved.
    pub fn seek_to_turn(&mut self, turn: usize) -> bool {
        let session = match &self.session {
            Some(s) => s,
            None => return false,
        };
        for (i, msg) in session.messages.iter().enumerate() {
            if msg.turn == turn {
                self.cursor = i;
                return true;
            }
        }
        false
    }

    /// Seek to the beginning.
    pub fn rewind(&mut self) {
        self.cursor = 0;
    }

    /// Seek to the end.
    pub fn seek_to_end(&mut self) {
        if let Some(ref session) = self.session {
            self.cursor = session.messages.len();
        }
    }

    /// Whether the cursor is at the end.
    pub fn is_at_end(&self) -> bool {
        match &self.session {
            Some(s) => self.cursor >= s.messages.len(),
            None => true,
        }
    }

    /// Get all messages matching a filter.
    pub fn filter_messages(&self, filter: &ReplayFilter) -> Vec<&ReplayMessage> {
        match &self.session {
            Some(s) => s.messages.iter().filter(|m| filter.matches(m)).collect(),
            None => Vec::new(),
        }
    }

    /// Search for messages containing the given text.
    /// Returns search hits with context snippets.
    pub fn search(&self, query: &str, snippet_len: usize) -> Vec<SearchHit> {
        let session = match &self.session {
            Some(s) => s,
            None => return Vec::new(),
        };
        let lower_query = query.to_lowercase();
        let mut hits = Vec::new();
        for (i, msg) in session.messages.iter().enumerate() {
            let lower_content = msg.content.to_lowercase();
            if let Some(pos) = lower_content.find(&lower_query) {
                let start = pos.saturating_sub(snippet_len / 4);
                let end = (pos + lower_query.len() + snippet_len / 4).min(msg.content.len());
                let snippet = msg.content[start..end].to_string();
                hits.push(SearchHit {
                    message_index: i,
                    turn: msg.turn,
                    snippet,
                });
            }
        }
        hits
    }

    /// Count messages by role in the loaded session.
    pub fn count_by_role(&self) -> Vec<(ReplayRole, usize)> {
        let session = match &self.session {
            Some(s) => s,
            None => return Vec::new(),
        };
        let mut user = 0usize;
        let mut assistant = 0usize;
        let mut system = 0usize;
        let mut tool = 0usize;
        for msg in &session.messages {
            match msg.role {
                ReplayRole::User => user += 1,
                ReplayRole::Assistant => assistant += 1,
                ReplayRole::System => system += 1,
                ReplayRole::Tool => tool += 1,
            }
        }
        let mut result = Vec::new();
        if user > 0 { result.push((ReplayRole::User, user)); }
        if assistant > 0 { result.push((ReplayRole::Assistant, assistant)); }
        if system > 0 { result.push((ReplayRole::System, system)); }
        if tool > 0 { result.push((ReplayRole::Tool, tool)); }
        result
    }
}

impl Default for ConversationReplay {
    fn default() -> Self {
        Self::new()
    }
}

/// Helper to build a `ReplaySession` from raw data.
pub fn build_session(
    session_id: impl Into<String>,
    model: impl Into<String>,
    messages: Vec<ReplayMessage>,
) -> ReplaySession {
    let total_turns = messages.iter().map(|m| m.turn).max().map(|t| t + 1).unwrap_or(0);
    ReplaySession {
        session_id: session_id.into(),
        model: model.into(),
        messages,
        total_turns,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_session() -> ReplaySession {
        let messages = vec![
            ReplayMessage::new(ReplayRole::User, "Hello, help me with Rust", 0, 1000),
            ReplayMessage::new(ReplayRole::Assistant, "Sure! What do you need?", 0, 1001),
            ReplayMessage::new(ReplayRole::User, "Read my file", 1, 1002),
            ReplayMessage::new(ReplayRole::Tool, "fn main() { println!(\"hi\"); }", 1, 1003)
                .with_tool("Read"),
            ReplayMessage::new(ReplayRole::Assistant, "I see your Rust code", 1, 1004),
            ReplayMessage::new(ReplayRole::User, "Now edit the file", 2, 1005),
            ReplayMessage::new(ReplayRole::Tool, "File edited successfully", 2, 1006)
                .with_tool("Edit"),
            ReplayMessage::new(ReplayRole::Assistant, "Done editing", 2, 1007),
        ];
        build_session("sess-1", "smartcode-3", messages)
    }

    #[test]
    fn test_load_and_replay_messages() {
        let mut replay = ConversationReplay::new();
        assert!(!replay.is_loaded());
        replay.load_session(sample_session());
        assert!(replay.is_loaded());

        let msgs = replay.replay_messages(3);
        assert_eq!(msgs.len(), 3);
        assert_eq!(msgs[0].content, "Hello, help me with Rust");
        assert_eq!(replay.cursor(), 3);
    }

    #[test]
    fn test_seek_to_turn() {
        let mut replay = ConversationReplay::new();
        replay.load_session(sample_session());
        assert!(replay.seek_to_turn(2));
        assert_eq!(replay.cursor(), 5); // first message of turn 2
        let msgs = replay.replay_messages(1);
        assert_eq!(msgs[0].content, "Now edit the file");
    }

    #[test]
    fn test_seek_to_nonexistent_turn() {
        let mut replay = ConversationReplay::new();
        replay.load_session(sample_session());
        assert!(!replay.seek_to_turn(99));
    }

    #[test]
    fn test_filter_by_tool_name() {
        let mut replay = ConversationReplay::new();
        replay.load_session(sample_session());
        let filter = ReplayFilter::new().with_tools(vec!["Read".to_string()]);
        let results = replay.filter_messages(&filter);
        assert_eq!(results.len(), 1);
        assert!(results[0].content.contains("fn main"));
    }

    #[test]
    fn test_filter_by_role() {
        let mut replay = ConversationReplay::new();
        replay.load_session(sample_session());
        let filter = ReplayFilter::new().with_roles(vec![ReplayRole::User]);
        let results = replay.filter_messages(&filter);
        assert_eq!(results.len(), 3);
    }

    #[test]
    fn test_search_case_insensitive() {
        let mut replay = ConversationReplay::new();
        replay.load_session(sample_session());
        let hits = replay.search("RUST", 40);
        assert_eq!(hits.len(), 2); // "Hello, help me with Rust" and "I see your Rust code"
    }

    #[test]
    fn test_replay_all_remaining() {
        let mut replay = ConversationReplay::new();
        replay.load_session(sample_session());
        replay.replay_messages(3); // advance cursor to 3
        let remaining = replay.replay_all_remaining();
        assert_eq!(remaining.len(), 5);
        assert!(replay.is_at_end());
    }

    #[test]
    fn test_rewind() {
        let mut replay = ConversationReplay::new();
        replay.load_session(sample_session());
        replay.replay_messages(5);
        assert_eq!(replay.cursor(), 5);
        replay.rewind();
        assert_eq!(replay.cursor(), 0);
    }

    #[test]
    fn test_filter_by_turn_range() {
        let mut replay = ConversationReplay::new();
        replay.load_session(sample_session());
        let filter = ReplayFilter::new().with_turn_range(1, 1);
        let results = replay.filter_messages(&filter);
        assert_eq!(results.len(), 3); // turn 1 has 3 messages
    }

    #[test]
    fn test_count_by_role() {
        let mut replay = ConversationReplay::new();
        replay.load_session(sample_session());
        let counts = replay.count_by_role();
        let user_count = counts.iter().find(|(r, _)| *r == ReplayRole::User).map(|(_, c)| *c).unwrap();
        assert_eq!(user_count, 3);
        let tool_count = counts.iter().find(|(r, _)| *r == ReplayRole::Tool).map(|(_, c)| *c).unwrap();
        assert_eq!(tool_count, 2);
    }

    #[test]
    fn test_no_session_returns_empty() {
        let mut replay = ConversationReplay::new();
        assert!(replay.replay_messages(10).is_empty());
        assert!(replay.search("anything", 20).is_empty());
        assert!(replay.filter_messages(&ReplayFilter::new()).is_empty());
        assert!(!replay.seek_to_turn(0));
    }

    #[test]
    fn test_build_session_total_turns() {
        let session = sample_session();
        assert_eq!(session.total_turns, 3); // turns 0, 1, 2
    }
}
