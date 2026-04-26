/// Session-level notes — ephemeral, discarded when the session ends.
/// Used for scratchpad-style reasoning within a single conversation.
pub struct SessionNotes {
    pub notes: Vec<String>,
}

impl SessionNotes {
    pub fn new() -> Self {
        Self { notes: Vec::new() }
    }

    pub fn add(&mut self, note: impl Into<String>) {
        self.notes.push(note.into());
    }

    pub fn as_context(&self) -> String {
        self.notes.join("\n")
    }
}
