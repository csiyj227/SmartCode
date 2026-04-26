//! Plan mode state machine.
//!
//! Manages plan lifecycle: exploring the codebase, drafting a plan,
//! awaiting user approval, and tracking plan history.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Plan state machine states.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlanState {
    /// Exploring codebase to understand context before drafting.
    Exploring,
    /// Drafting a plan document.
    Drafting,
    /// Plan drafted, waiting for user approval.
    AwaitingApproval,
    /// Plan approved by user, ready for execution.
    Approved,
    /// Plan rejected by user with optional feedback.
    Rejected { feedback: Option<String> },
}

impl PlanState {
    /// Whether the plan is in a terminal state (Approved or Rejected).
    pub fn is_terminal(&self) -> bool {
        matches!(self, PlanState::Approved | PlanState::Rejected { .. })
    }

    /// Whether the plan can transition to the given state.
    pub fn can_transition_to(&self, next: &PlanState) -> bool {
        matches!(
            (self, next),
            (PlanState::Exploring, PlanState::Drafting)
                | (PlanState::Drafting, PlanState::AwaitingApproval)
                | (PlanState::AwaitingApproval, PlanState::Approved)
                | (PlanState::AwaitingApproval, PlanState::Rejected { .. })
                | (PlanState::Rejected { .. }, PlanState::Exploring)
                | (PlanState::Rejected { .. }, PlanState::Drafting)
        )
    }

    /// Human-readable label for display.
    pub fn label(&self) -> &str {
        match self {
            PlanState::Exploring => "Exploring",
            PlanState::Drafting => "Drafting",
            PlanState::AwaitingApproval => "Awaiting Approval",
            PlanState::Approved => "Approved",
            PlanState::Rejected { .. } => "Rejected",
        }
    }
}

/// A single entry in plan history, recording state transitions.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanHistoryEntry {
    /// The state transitioned to.
    pub state: PlanState,
    /// Timestamp of the transition (ISO 8601).
    pub timestamp: String,
    /// Optional note or feedback associated with the transition.
    pub note: Option<String>,
}

/// A plan document with metadata and content.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanDocument {
    /// Unique plan identifier.
    pub id: String,
    /// Plan title.
    pub title: String,
    /// Markdown content of the plan.
    pub content: String,
    /// Current state.
    pub state: PlanState,
    /// History of state transitions.
    pub history: Vec<PlanHistoryEntry>,
    /// Creation timestamp (ISO 8601).
    pub created_at: String,
    /// Last update timestamp (ISO 8601).
    pub updated_at: String,
}

impl PlanDocument {
    /// Create a new plan in Exploring state.
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        let now = now_iso8601();
        let mut doc = Self {
            id: id.into(),
            title: title.into(),
            content: String::new(),
            state: PlanState::Exploring,
            history: Vec::new(),
            created_at: now.clone(),
            updated_at: now,
        };
        doc.history.push(PlanHistoryEntry {
            state: PlanState::Exploring,
            timestamp: doc.created_at.clone(),
            note: Some("Plan created".to_string()),
        });
        doc
    }

    /// Transition the plan to a new state. Returns error if transition is invalid.
    pub fn transition(&mut self, next: PlanState, note: Option<String>) -> anyhow::Result<()> {
        if !self.state.can_transition_to(&next) {
            anyhow::bail!(
                "Invalid plan transition: {} -> {}",
                self.state.label(),
                next.label()
            );
        }
        let now = now_iso8601();
        self.history.push(PlanHistoryEntry {
            state: next.clone(),
            timestamp: now.clone(),
            note,
        });
        self.state = next;
        self.updated_at = now;
        Ok(())
    }

    /// Update the plan content (only allowed in Drafting state).
    pub fn set_content(&mut self, content: impl Into<String>) -> anyhow::Result<()> {
        if self.state != PlanState::Drafting {
            anyhow::bail!(
                "Cannot update plan content in state: {}",
                self.state.label()
            );
        }
        self.content = content.into();
        self.updated_at = now_iso8601();
        Ok(())
    }

    /// Serialize the plan to markdown with frontmatter.
    pub fn to_markdown(&self) -> String {
        let mut md = String::new();
        md.push_str("---\n");
        md.push_str(&format!("id: {}\n", self.id));
        md.push_str(&format!("title: {}\n", self.title));
        md.push_str(&format!("state: {}\n", self.state.label()));
        md.push_str(&format!("created_at: {}\n", self.created_at));
        md.push_str(&format!("updated_at: {}\n", self.updated_at));
        md.push_str("---\n\n");
        md.push_str(&format!("# {}\n\n", self.title));
        md.push_str(&self.content);

        if !self.history.is_empty() {
            md.push_str("\n\n## History\n\n");
            for entry in &self.history {
                let note_str = entry
                    .note
                    .as_deref()
                    .map(|n| format!(" - {}", n))
                    .unwrap_or_default();
                md.push_str(&format!(
                    "- [{}] {}{}\n",
                    entry.timestamp,
                    entry.state.label(),
                    note_str
                ));
            }
        }

        md
    }

    /// Parse a plan document from markdown with frontmatter.
    pub fn from_markdown(markdown: &str) -> anyhow::Result<Self> {
        let trimmed = markdown.trim();
        if !trimmed.starts_with("---") {
            anyhow::bail!("Plan markdown must start with --- frontmatter");
        }

        let after_first = &trimmed[3..];
        let end_idx = after_first
            .find("---")
            .ok_or_else(|| anyhow::anyhow!("Missing closing --- in frontmatter"))?;
        let frontmatter = &after_first[..end_idx];
        let body = after_first[end_idx + 3..].trim();

        let mut id = String::new();
        let mut title = String::new();
        let mut state_str = String::new();
        let mut created_at = String::new();
        let mut updated_at = String::new();

        for line in frontmatter.lines() {
            let line = line.trim();
            if let Some(val) = line.strip_prefix("id:") {
                id = val.trim().to_string();
            } else if let Some(val) = line.strip_prefix("title:") {
                title = val.trim().to_string();
            } else if let Some(val) = line.strip_prefix("state:") {
                state_str = val.trim().to_string();
            } else if let Some(val) = line.strip_prefix("created_at:") {
                created_at = val.trim().to_string();
            } else if let Some(val) = line.strip_prefix("updated_at:") {
                updated_at = val.trim().to_string();
            }
        }

        let state = match state_str.as_str() {
            "Exploring" => PlanState::Exploring,
            "Drafting" => PlanState::Drafting,
            "Awaiting Approval" => PlanState::AwaitingApproval,
            "Approved" => PlanState::Approved,
            "Rejected" => PlanState::Rejected { feedback: None },
            other => anyhow::bail!("Unknown plan state: {}", other),
        };

        // Extract content (skip the title heading if present)
        let content = if let Some(rest) = body.strip_prefix(&format!("# {}", title)) {
            rest.trim_start().to_string()
        } else {
            body.to_string()
        };

        // Split off history section if present
        let (content, _history_text) = if let Some(idx) = content.find("## History") {
            (content[..idx].trim().to_string(), Some(&content[idx..]))
        } else {
            (content, None)
        };

        Ok(Self {
            id,
            title,
            content,
            state,
            history: Vec::new(), // History is not round-tripped from markdown parsing
            created_at,
            updated_at,
        })
    }
}

/// Manages plan files on disk under a plans directory.
pub struct PlanFileManager {
    /// Directory where plan files are stored.
    plans_dir: PathBuf,
}

impl PlanFileManager {
    /// Create a new manager for the given directory.
    pub fn new(plans_dir: impl Into<PathBuf>) -> Self {
        Self {
            plans_dir: plans_dir.into(),
        }
    }

    /// Default plans directory under.smartcode/plans/.
    pub fn from_project_root(root: &Path) -> Self {
        Self {
            plans_dir: root.join(".smartcode").join("plans"),
        }
    }

    /// Ensure the plans directory exists.
    pub fn ensure_dir(&self) -> anyhow::Result<()> {
        if !self.plans_dir.exists() {
            std::fs::create_dir_all(&self.plans_dir)?;
        }
        Ok(())
    }

    /// Get the file path for a plan by ID.
    pub fn plan_path(&self, plan_id: &str) -> PathBuf {
        self.plans_dir.join(format!("{}.md", plan_id))
    }

    /// Write a plan to disk.
    pub fn write_plan(&self, plan: &PlanDocument) -> anyhow::Result<()> {
        self.ensure_dir()?;
        let path = self.plan_path(&plan.id);
        let markdown = plan.to_markdown();
        std::fs::write(&path, markdown)?;
        Ok(())
    }

    /// Read a plan from disk.
    pub fn read_plan(&self, plan_id: &str) -> anyhow::Result<PlanDocument> {
        let path = self.plan_path(plan_id);
        if !path.exists() {
            anyhow::bail!("Plan file not found: {}", path.display());
        }
        let markdown = std::fs::read_to_string(&path)?;
        PlanDocument::from_markdown(&markdown)
    }

    /// List all plan IDs in the plans directory.
    pub fn list_plans(&self) -> anyhow::Result<Vec<String>> {
        if !self.plans_dir.exists() {
            return Ok(Vec::new());
        }
        let mut plans = Vec::new();
        for entry in std::fs::read_dir(&self.plans_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().map_or(false, |ext| ext == "md") {
                if let Some(stem) = path.file_stem() {
                    plans.push(stem.to_string_lossy().to_string());
                }
            }
        }
        plans.sort();
        Ok(plans)
    }

    /// Delete a plan file.
    pub fn delete_plan(&self, plan_id: &str) -> anyhow::Result<()> {
        let path = self.plan_path(plan_id);
        if path.exists() {
            std::fs::remove_file(&path)?;
        }
        Ok(())
    }

    /// Get the plans directory path.
    pub fn plans_dir(&self) -> &Path {
        &self.plans_dir
    }
}

/// Session-level plan tracker that tracks the currently active plan.
pub struct PlanSession {
    /// Current active plan, if any.
    current_plan: Option<PlanDocument>,
    /// File manager for persistence.
    file_manager: PlanFileManager,
}

impl PlanSession {
    pub fn new(file_manager: PlanFileManager) -> Self {
        Self {
            current_plan: None,
            file_manager,
        }
    }

    /// Start a new plan.
    pub fn start_plan(&mut self, id: impl Into<String>, title: impl Into<String>) -> &PlanDocument {
        let plan = PlanDocument::new(id, title);
        self.current_plan = Some(plan);
        self.current_plan.as_ref().unwrap()
    }

    /// Get the current plan.
    pub fn current_plan(&self) -> Option<&PlanDocument> {
        self.current_plan.as_ref()
    }

    /// Get the current plan mutably.
    pub fn current_plan_mut(&mut self) -> Option<&mut PlanDocument> {
        self.current_plan.as_mut()
    }

    /// Save the current plan to disk.
    pub fn save_current(&self) -> anyhow::Result<()> {
        match &self.current_plan {
            Some(plan) => self.file_manager.write_plan(plan),
            None => anyhow::bail!("No active plan to save"),
        }
    }

    /// Load a plan from disk and set it as current.
    pub fn load_plan(&mut self, plan_id: &str) -> anyhow::Result<&PlanDocument> {
        let plan = self.file_manager.read_plan(plan_id)?;
        self.current_plan = Some(plan);
        Ok(self.current_plan.as_ref().unwrap())
    }

    /// Clear the current plan without saving.
    pub fn clear(&mut self) {
        self.current_plan = None;
    }
}

fn now_iso8601() -> String {
    // Use a simple format without external chrono dependency in this module.
    // In production this would use chrono; here we use SystemTime.
    let dur = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    format!("{}s", dur.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_plan_state_labels() {
        assert_eq!(PlanState::Exploring.label(), "Exploring");
        assert_eq!(PlanState::Drafting.label(), "Drafting");
        assert_eq!(PlanState::AwaitingApproval.label(), "Awaiting Approval");
        assert_eq!(PlanState::Approved.label(), "Approved");
        assert_eq!(
            PlanState::Rejected {
                feedback: Some("bad".into())
            }
            .label(),
            "Rejected"
        );
    }

    #[test]
    fn test_plan_state_is_terminal() {
        assert!(!PlanState::Exploring.is_terminal());
        assert!(!PlanState::Drafting.is_terminal());
        assert!(!PlanState::AwaitingApproval.is_terminal());
        assert!(PlanState::Approved.is_terminal());
        assert!(PlanState::Rejected { feedback: None }.is_terminal());
    }

    #[test]
    fn test_valid_transitions() {
        assert!(PlanState::Exploring.can_transition_to(&PlanState::Drafting));
        assert!(PlanState::Drafting.can_transition_to(&PlanState::AwaitingApproval));
        assert!(PlanState::AwaitingApproval.can_transition_to(&PlanState::Approved));
        assert!(PlanState::AwaitingApproval.can_transition_to(&PlanState::Rejected {
            feedback: None
        }));
        assert!(PlanState::Rejected { feedback: None }.can_transition_to(&PlanState::Exploring));
        assert!(PlanState::Rejected { feedback: None }.can_transition_to(&PlanState::Drafting));
    }

    #[test]
    fn test_invalid_transitions() {
        assert!(!PlanState::Exploring.can_transition_to(&PlanState::Approved));
        assert!(!PlanState::Exploring.can_transition_to(&PlanState::AwaitingApproval));
        assert!(!PlanState::Drafting.can_transition_to(&PlanState::Exploring));
        assert!(!PlanState::Approved.can_transition_to(&PlanState::Exploring));
        assert!(!PlanState::Approved.can_transition_to(&PlanState::Drafting));
    }

    #[test]
    fn test_plan_document_new() {
        let plan = PlanDocument::new("plan-001", "Refactor auth module");
        assert_eq!(plan.id, "plan-001");
        assert_eq!(plan.title, "Refactor auth module");
        assert_eq!(plan.state, PlanState::Exploring);
        assert!(plan.content.is_empty());
        assert_eq!(plan.history.len(), 1);
        assert_eq!(plan.history[0].state, PlanState::Exploring);
    }

    #[test]
    fn test_plan_transition_valid() {
        let mut plan = PlanDocument::new("p1", "Test plan");
        assert!(plan.transition(PlanState::Drafting, None).is_ok());
        assert_eq!(plan.state, PlanState::Drafting);
        assert_eq!(plan.history.len(), 2);

        assert!(plan
            .transition(PlanState::AwaitingApproval, Some("Draft complete".into()))
            .is_ok());
        assert_eq!(plan.state, PlanState::AwaitingApproval);
        assert_eq!(plan.history.len(), 3);
        assert_eq!(
            plan.history[2].note.as_deref(),
            Some("Draft complete")
        );
    }

    #[test]
    fn test_plan_transition_invalid() {
        let mut plan = PlanDocument::new("p1", "Test");
        let result = plan.transition(PlanState::Approved, None);
        assert!(result.is_err());
        assert_eq!(plan.state, PlanState::Exploring); // unchanged
    }

    #[test]
    fn test_set_content_in_drafting() {
        let mut plan = PlanDocument::new("p1", "Test");
        plan.transition(PlanState::Drafting, None).unwrap();
        assert!(plan.set_content("## Steps\n1. Do X\n2. Do Y").is_ok());
        assert!(plan.content.contains("Do X"));
    }

    #[test]
    fn test_set_content_not_in_drafting() {
        let mut plan = PlanDocument::new("p1", "Test");
        // Still in Exploring
        let result = plan.set_content("content");
        assert!(result.is_err());
    }

    #[test]
    fn test_to_markdown_and_from_markdown_roundtrip() {
        let mut plan = PlanDocument::new("p1", "My Plan");
        plan.transition(PlanState::Drafting, None).unwrap();
        plan.set_content("Step 1: analyze\nStep 2: implement")
            .unwrap();
        plan.transition(PlanState::AwaitingApproval, None).unwrap();

        let md = plan.to_markdown();
        assert!(md.contains("---"));
        assert!(md.contains("id: p1"));
        assert!(md.contains("title: My Plan"));
        assert!(md.contains("state: Awaiting Approval"));
        assert!(md.contains("Step 1: analyze"));
        assert!(md.contains("## History"));

        let parsed = PlanDocument::from_markdown(&md).unwrap();
        assert_eq!(parsed.id, "p1");
        assert_eq!(parsed.title, "My Plan");
        assert_eq!(parsed.state, PlanState::AwaitingApproval);
        assert!(parsed.content.contains("Step 1: analyze"));
    }

    #[test]
    fn test_from_markdown_invalid() {
        let result = PlanDocument::from_markdown("no frontmatter here");
        assert!(result.is_err());

        let result = PlanDocument::from_markdown("---\nid: x\n");
        assert!(result.is_err()); // missing closing ---
    }

    #[test]
    fn test_plan_file_manager_write_and_read() {
        let tmp = tempfile::TempDir::new().unwrap();
        let manager = PlanFileManager::new(tmp.path().join("plans"));

        let mut plan = PlanDocument::new("test-plan", "Test Plan");
        plan.transition(PlanState::Drafting, None).unwrap();
        plan.set_content("content here").unwrap();

        manager.write_plan(&plan).unwrap();
        let loaded = manager.read_plan("test-plan").unwrap();
        assert_eq!(loaded.id, "test-plan");
        assert_eq!(loaded.title, "Test Plan");
    }

    #[test]
    fn test_plan_file_manager_list_plans() {
        let tmp = tempfile::TempDir::new().unwrap();
        let manager = PlanFileManager::new(tmp.path().join("plans"));

        // Empty initially
        assert!(manager.list_plans().unwrap().is_empty());

        let plan1 = PlanDocument::new("alpha", "Alpha Plan");
        let plan2 = PlanDocument::new("beta", "Beta Plan");
        manager.write_plan(&plan1).unwrap();
        manager.write_plan(&plan2).unwrap();

        let list = manager.list_plans().unwrap();
        assert_eq!(list.len(), 2);
        assert!(list.contains(&"alpha".to_string()));
        assert!(list.contains(&"beta".to_string()));
    }

    #[test]
    fn test_plan_file_manager_delete() {
        let tmp = tempfile::TempDir::new().unwrap();
        let manager = PlanFileManager::new(tmp.path().join("plans"));

        let plan = PlanDocument::new("deleteme", "Delete Me");
        manager.write_plan(&plan).unwrap();
        assert!(manager.plan_path("deleteme").exists());

        manager.delete_plan("deleteme").unwrap();
        assert!(!manager.plan_path("deleteme").exists());
    }

    #[test]
    fn test_plan_file_manager_read_nonexistent() {
        let tmp = tempfile::TempDir::new().unwrap();
        let manager = PlanFileManager::new(tmp.path().join("plans"));
        manager.ensure_dir().unwrap();
        let result = manager.read_plan("nonexistent");
        assert!(result.is_err());
    }

    #[test]
    fn test_plan_session_lifecycle() {
        let tmp = tempfile::TempDir::new().unwrap();
        let manager = PlanFileManager::new(tmp.path().join("plans"));
        let mut session = PlanSession::new(manager);

        assert!(session.current_plan().is_none());

        session.start_plan("s1", "Session Plan");
        assert!(session.current_plan().is_some());
        assert_eq!(session.current_plan().unwrap().id, "s1");

        // Transition and save
        session
            .current_plan_mut()
            .unwrap()
            .transition(PlanState::Drafting, None)
            .unwrap();
        session
            .current_plan_mut()
            .unwrap()
            .set_content("plan content")
            .unwrap();
        session.save_current().unwrap();

        // Clear and reload
        session.clear();
        assert!(session.current_plan().is_none());

        session.load_plan("s1").unwrap();
        assert_eq!(session.current_plan().unwrap().title, "Session Plan");
    }

    #[test]
    fn test_plan_session_save_no_plan() {
        let tmp = tempfile::TempDir::new().unwrap();
        let manager = PlanFileManager::new(tmp.path().join("plans"));
        let session = PlanSession::new(manager);
        assert!(session.save_current().is_err());
    }

    #[test]
    fn test_plan_reject_and_rework() {
        let mut plan = PlanDocument::new("p1", "Plan");
        plan.transition(PlanState::Drafting, None).unwrap();
        plan.transition(PlanState::AwaitingApproval, None).unwrap();
        plan.transition(
            PlanState::Rejected {
                feedback: Some("Need more detail".into()),
            },
            Some("User rejected".into()),
        )
        .unwrap();

        assert!(matches!(plan.state, PlanState::Rejected { .. }));

        // Can go back to Drafting
        plan.transition(PlanState::Drafting, Some("Reworking".into()))
            .unwrap();
        assert_eq!(plan.state, PlanState::Drafting);
    }

    #[test]
    fn test_plan_full_approval_flow() {
        let mut plan = PlanDocument::new("full", "Full Flow");
        plan.transition(PlanState::Drafting, None).unwrap();
        plan.set_content("## Implementation\n- Step 1\n- Step 2")
            .unwrap();
        plan.transition(PlanState::AwaitingApproval, None).unwrap();
        plan.transition(PlanState::Approved, Some("LGTM".into()))
            .unwrap();

        assert_eq!(plan.state, PlanState::Approved);
        assert!(plan.state.is_terminal());
        assert_eq!(plan.history.len(), 4); // Exploring, Drafting, AwaitingApproval, Approved
    }

    #[test]
    fn test_plan_state_serde_roundtrip() {
        let states = vec![
            PlanState::Exploring,
            PlanState::Drafting,
            PlanState::AwaitingApproval,
            PlanState::Approved,
            PlanState::Rejected {
                feedback: Some("fix X".into()),
            },
        ];
        for state in states {
            let json = serde_json::to_string(&state).unwrap();
            let parsed: PlanState = serde_json::from_str(&json).unwrap();
            assert_eq!(parsed, state);
        }
    }

    #[test]
    fn test_plan_document_serde_roundtrip() {
        let plan = PlanDocument::new("serde-test", "Serde Test");
        let json = serde_json::to_string(&plan).unwrap();
        let parsed: PlanDocument = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.id, "serde-test");
        assert_eq!(parsed.state, PlanState::Exploring);
    }

    #[test]
    fn test_from_project_root() {
        let manager = PlanFileManager::from_project_root(Path::new("/home/user/project"));
        assert_eq!(
            manager.plans_dir(),
            Path::new("/home/user/project/.smartcode/plans")
        );
    }
}
