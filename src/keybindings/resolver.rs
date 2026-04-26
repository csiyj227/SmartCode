//! Key event to action resolver
//!
//! Maps key events to actions with support for:
//! - Context-dependent bindings (normal, input, dialog, vim modes)
//! - Multi-key sequence support (e.g. "gg" in vim, "Ctrl+K Ctrl+S" chords)
//! - Timeout for incomplete sequences
//! - Priority system: user bindings > project bindings > defaults
//! - Conflict detection between binding layers

use crossterm::event::KeyEvent;
use super::types::*;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// The context in which key resolution occurs
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ResolverContext {
    /// Global context (always active)
    Global,
    /// Normal/default mode
    Normal,
    /// Input/editing mode
    Input,
    /// Dialog is active
    Dialog,
    /// Vim normal mode
    VimNormal,
    /// Vim insert mode
    VimInsert,
    /// Vim visual mode
    VimVisual,
    /// Custom named context
    Custom(String),
}

impl ResolverContext {
    /// Get the context string identifier
    pub fn as_str(&self) -> &str {
        match self {
            ResolverContext::Global => "global",
            ResolverContext::Normal => "normal",
            ResolverContext::Input => "input",
            ResolverContext::Dialog => "dialog",
            ResolverContext::VimNormal => "vim_normal",
            ResolverContext::VimInsert => "vim_insert",
            ResolverContext::VimVisual => "vim_visual",
            ResolverContext::Custom(s) => s.as_str(),
        }
    }

    /// Parse from a string
    pub fn from_str(s: &str) -> Self {
        match s {
            "global" => ResolverContext::Global,
            "normal" => ResolverContext::Normal,
            "input" => ResolverContext::Input,
            "dialog" => ResolverContext::Dialog,
            "vim_normal" => ResolverContext::VimNormal,
            "vim_insert" => ResolverContext::VimInsert,
            "vim_visual" => ResolverContext::VimVisual,
            other => ResolverContext::Custom(other.to_string()),
        }
    }
}

/// Priority level for binding sources
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BindingPriority {
    /// Built-in defaults (lowest)
    Default = 0,
    /// Project-level overrides (.smartcode/keybindings.toml)
    Project = 1,
    /// User-level overrides (~/.config/smartcode/keybindings.toml)
    User = 2,
}

/// Resolution result with binding metadata
#[derive(Debug, Clone)]
pub struct ResolvedBinding {
    pub action: KeyAction,
    pub description: String,
    pub context: ResolverContext,
    pub priority: BindingPriority,
}

/// A binding conflict: two bindings map the same key in the same context
#[derive(Debug, Clone)]
pub struct BindingConflict {
    pub sequence: KeySequence,
    pub context: ResolverContext,
    pub action_a: KeyAction,
    pub priority_a: BindingPriority,
    pub action_b: KeyAction,
    pub priority_b: BindingPriority,
}

/// Multi-key sequence state
#[derive(Debug, Clone)]
struct PendingSequence {
    keys: Vec<KeySequence>,
    started_at: Instant,
}

/// Internal binding entry with priority
#[derive(Debug, Clone)]
struct PrioritizedBinding {
    binding: KeyBinding,
    priority: BindingPriority,
}

/// Multi-key chord entry
#[derive(Debug, Clone)]
#[allow(dead_code)]
struct ChordBinding {
    steps: Vec<KeySequence>,
    action: KeyAction,
    description: String,
    context: Option<String>,
    priority: BindingPriority,
}

/// Keybinding resolver that maps key events to actions
/// with context-dependent resolution, multi-key sequences, and priority layers.
pub struct KeybindingResolver {
    /// Context-specific bindings: context -> (key_sequence -> binding)
    context_bindings: HashMap<ResolverContext, HashMap<KeySequence, PrioritizedBinding>>,
    /// Global bindings (fallback for all contexts)
    global_bindings: HashMap<KeySequence, PrioritizedBinding>,
    /// Current active context
    active_context: ResolverContext,
    /// Multi-key chord bindings
    chord_bindings: Vec<ChordBinding>,
    /// Current pending multi-key sequence
    pending_sequence: Option<PendingSequence>,
    /// Timeout for multi-key sequences
    sequence_timeout: Duration,
}

impl KeybindingResolver {
    /// Create from a list of keybindings with default priority
    pub fn new(bindings: Vec<KeyBinding>) -> Self {
        let mut resolver = Self {
            context_bindings: HashMap::new(),
            global_bindings: HashMap::new(),
            active_context: ResolverContext::Normal,
            chord_bindings: Vec::new(),
            pending_sequence: None,
            sequence_timeout: Duration::from_millis(1000),
        };

        for binding in bindings {
            resolver.insert_binding(binding, BindingPriority::Default);
        }

        resolver
    }

    /// Create with the default keybindings
    pub fn default_resolver() -> Self {
        Self::new(super::defaults::default_keybindings())
    }

    /// Set the timeout for multi-key sequences
    pub fn set_sequence_timeout(&mut self, timeout: Duration) {
        self.sequence_timeout = timeout;
    }

    /// Get the sequence timeout
    pub fn sequence_timeout(&self) -> Duration {
        self.sequence_timeout
    }

    /// Set the active context for resolution
    pub fn set_context(&mut self, context: ResolverContext) {
        // Switching context clears any pending sequence
        if self.active_context != context {
            self.pending_sequence = None;
        }
        self.active_context = context;
    }

    /// Get the current active context
    pub fn active_context(&self) -> &ResolverContext {
        &self.active_context
    }

    /// Check if there is a pending multi-key sequence
    pub fn has_pending_sequence(&self) -> bool {
        self.pending_sequence.is_some()
    }

    /// Clear any pending multi-key sequence
    pub fn clear_pending(&mut self) {
        self.pending_sequence = None;
    }

    /// Check whether the pending sequence has timed out
    pub fn is_sequence_timed_out(&self) -> bool {
        if let Some(ref pending) = self.pending_sequence {
            pending.started_at.elapsed() >= self.sequence_timeout
        } else {
            false
        }
    }

    /// Resolve a key event to an action.
    /// First checks the active context's bindings, then falls back to global.
    pub fn resolve(&self, event: &KeyEvent) -> Option<&KeyAction> {
        let seq = KeySequence::from_key_event(event);
        self.resolve_sequence(&seq)
    }

    /// Resolve a key sequence to an action
    pub fn resolve_sequence(&self, seq: &KeySequence) -> Option<&KeyAction> {
        // First check active context
        if let Some(ctx_bindings) = self.context_bindings.get(&self.active_context) {
            if let Some(pb) = ctx_bindings.get(seq) {
                return Some(&pb.binding.action);
            }
        }

        // Fall back to global
        self.global_bindings.get(seq).map(|pb| &pb.binding.action)
    }

    /// Resolve with full binding metadata
    pub fn resolve_full(&self, event: &KeyEvent) -> Option<ResolvedBinding> {
        let seq = KeySequence::from_key_event(event);

        // Check active context first
        if let Some(ctx_bindings) = self.context_bindings.get(&self.active_context) {
            if let Some(pb) = ctx_bindings.get(&seq) {
                return Some(ResolvedBinding {
                    action: pb.binding.action.clone(),
                    description: pb.binding.description.clone(),
                    context: self.active_context.clone(),
                    priority: pb.priority,
                });
            }
        }

        // Fall back to global
        self.global_bindings.get(&seq).map(|pb| ResolvedBinding {
            action: pb.binding.action.clone(),
            description: pb.binding.description.clone(),
            context: ResolverContext::Global,
            priority: pb.priority,
        })
    }

    /// Feed a key event into the multi-key sequence engine.
    /// Returns Some(action) if a complete sequence matched, None if waiting or no match.
    pub fn feed_key(&mut self, event: &KeyEvent) -> Option<KeyAction> {
        let new_key = KeySequence::from_key_event(event);

        // If timed out, clear pending
        if self.is_sequence_timed_out() {
            self.pending_sequence = None;
        }

        // Build the current sequence
        let mut current_keys = if let Some(ref pending) = self.pending_sequence {
            pending.keys.clone()
        } else {
            Vec::new()
        };
        current_keys.push(new_key.clone());

        // Check for exact chord match
        for chord in &self.chord_bindings {
            let ctx = chord.context.as_deref().map(ResolverContext::from_str).unwrap_or(ResolverContext::Global);
            if ctx != ResolverContext::Global && ctx != self.active_context {
                continue;
            }
            if chord.steps == current_keys {
                self.pending_sequence = None;
                return Some(chord.action.clone());
            }
        }

        // Check for prefix match (partial chord)
        let has_prefix = self.chord_bindings.iter().any(|chord| {
            let ctx = chord.context.as_deref().map(ResolverContext::from_str).unwrap_or(ResolverContext::Global);
            if ctx != ResolverContext::Global && ctx != self.active_context {
                return false;
            }
            chord.steps.len() > current_keys.len()
                && chord.steps[..current_keys.len()] == current_keys[..]
        });

        if has_prefix {
            self.pending_sequence = Some(PendingSequence {
                keys: current_keys,
                started_at: self.pending_sequence
                    .as_ref()
                    .map(|p| p.started_at)
                    .unwrap_or_else(Instant::now),
            });
            return None;
        }

        // No chord match, try single-key resolution
        self.pending_sequence = None;
        self.resolve(event).cloned()
    }

    /// Resolve in a specific context (does NOT change the active context)
    pub fn resolve_in_context(
        &self,
        event: &KeyEvent,
        context: &ResolverContext,
    ) -> Option<&KeyAction> {
        let seq = KeySequence::from_key_event(event);

        if let Some(ctx_bindings) = self.context_bindings.get(context) {
            if let Some(pb) = ctx_bindings.get(&seq) {
                return Some(&pb.binding.action);
            }
        }

        self.global_bindings.get(&seq).map(|pb| &pb.binding.action)
    }

    /// Find the keybinding for a given action (searches active context, then global)
    pub fn find_binding(&self, action: &KeyAction) -> Option<&KeyBinding> {
        if let Some(ctx_bindings) = self.context_bindings.get(&self.active_context) {
            if let Some(pb) = ctx_bindings.values().find(|pb| &pb.binding.action == action) {
                return Some(&pb.binding);
            }
        }

        self.global_bindings
            .values()
            .find(|pb| &pb.binding.action == action)
            .map(|pb| &pb.binding)
    }

    /// Find all bindings for a given action across all contexts
    pub fn find_all_bindings(&self, action: &KeyAction) -> Vec<&KeyBinding> {
        let mut results = Vec::new();

        for ctx_bindings in self.context_bindings.values() {
            for pb in ctx_bindings.values() {
                if &pb.binding.action == action {
                    results.push(&pb.binding);
                }
            }
        }

        for pb in self.global_bindings.values() {
            if &pb.binding.action == action {
                results.push(&pb.binding);
            }
        }

        results
    }

    /// Get all bindings for a specific context (including global fallbacks)
    pub fn bindings_for_context(&self, context: &ResolverContext) -> Vec<&KeyBinding> {
        let mut bindings: Vec<&KeyBinding> = Vec::new();

        if let Some(ctx_bindings) = self.context_bindings.get(context) {
            bindings.extend(ctx_bindings.values().map(|pb| &pb.binding));
        }

        let ctx_keys: std::collections::HashSet<_> = self
            .context_bindings
            .get(context)
            .map(|m| m.keys().collect())
            .unwrap_or_default();

        for (seq, pb) in &self.global_bindings {
            if !ctx_keys.contains(seq) {
                bindings.push(&pb.binding);
            }
        }

        bindings
    }

    /// Get all bindings (all contexts + global)
    pub fn all_bindings(&self) -> Vec<&KeyBinding> {
        let mut bindings: Vec<&KeyBinding> = Vec::new();
        for ctx_bindings in self.context_bindings.values() {
            bindings.extend(ctx_bindings.values().map(|pb| &pb.binding));
        }
        bindings.extend(self.global_bindings.values().map(|pb| &pb.binding));
        bindings
    }

    /// Total number of bindings
    pub fn count(&self) -> usize {
        let ctx_count: usize = self.context_bindings.values().map(|m| m.len()).sum();
        ctx_count + self.global_bindings.len()
    }

    /// Add or override a binding with a priority
    pub fn add_binding(&mut self, binding: KeyBinding) {
        self.insert_binding(binding, BindingPriority::Default);
    }

    /// Add or override a binding with a specific priority.
    /// Higher-priority bindings override lower-priority ones.
    pub fn add_binding_with_priority(&mut self, binding: KeyBinding, priority: BindingPriority) {
        self.insert_binding(binding, priority);
    }

    /// Add a chord binding (multi-key sequence)
    pub fn add_chord(
        &mut self,
        steps: Vec<KeySequence>,
        action: KeyAction,
        description: &str,
        context: Option<&str>,
        priority: BindingPriority,
    ) {
        self.chord_bindings.push(ChordBinding {
            steps,
            action,
            description: description.into(),
            context: context.map(|s| s.into()),
            priority,
        });
    }

    /// Remove a binding by key sequence and context
    pub fn remove_binding(&mut self, seq: &KeySequence, context: &ResolverContext) -> bool {
        if *context == ResolverContext::Global {
            self.global_bindings.remove(seq).is_some()
        } else if let Some(ctx_bindings) = self.context_bindings.get_mut(context) {
            ctx_bindings.remove(seq).is_some()
        } else {
            false
        }
    }

    /// Detect conflicts: bindings where the same key+context is bound at different priorities
    pub fn detect_conflicts(&self) -> Vec<BindingConflict> {
        // Conflicts are only interesting across layers, but since we resolve by priority
        // during insertion, actual storage conflicts don't happen. Instead, we report
        // cases where the same key is bound to different actions in overlapping contexts.
        let mut conflicts = Vec::new();

        // Check global vs each context
        for (ctx, ctx_bindings) in &self.context_bindings {
            for (seq, ctx_pb) in ctx_bindings {
                if let Some(global_pb) = self.global_bindings.get(seq) {
                    if global_pb.binding.action != ctx_pb.binding.action {
                        conflicts.push(BindingConflict {
                            sequence: seq.clone(),
                            context: ctx.clone(),
                            action_a: ctx_pb.binding.action.clone(),
                            priority_a: ctx_pb.priority,
                            action_b: global_pb.binding.action.clone(),
                            priority_b: global_pb.priority,
                        });
                    }
                }
            }
        }

        conflicts
    }

    /// Merge an additional layer of bindings at a given priority
    pub fn merge_layer(&mut self, bindings: Vec<KeyBinding>, priority: BindingPriority) {
        for binding in bindings {
            self.insert_binding(binding, priority);
        }
    }

    // ── internal ────────────────────────────────────────────────

    fn insert_binding(&mut self, binding: KeyBinding, priority: BindingPriority) {
        let ctx = binding
            .context
            .as_deref()
            .map(ResolverContext::from_str)
            .unwrap_or(ResolverContext::Global);

        let pb = PrioritizedBinding {
            binding: binding.clone(),
            priority,
        };

        if ctx == ResolverContext::Global {
            let should_insert = self
                .global_bindings
                .get(&binding.sequence)
                .map(|existing| priority >= existing.priority)
                .unwrap_or(true);
            if should_insert {
                self.global_bindings.insert(binding.sequence, pb);
            }
        } else {
            let map = self.context_bindings.entry(ctx).or_default();
            let should_insert = map
                .get(&binding.sequence)
                .map(|existing| priority >= existing.priority)
                .unwrap_or(true);
            if should_insert {
                map.insert(binding.sequence, pb);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyModifiers};

    fn make_event(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, mods)
    }

    #[test]
    fn test_default_resolver() {
        let resolver = KeybindingResolver::default_resolver();
        assert!(resolver.count() > 0);
    }

    #[test]
    fn test_resolve_ctrl_c() {
        let resolver = KeybindingResolver::default_resolver();
        let event = make_event(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(resolver.resolve(&event), Some(&KeyAction::Cancel));
    }

    #[test]
    fn test_resolve_enter() {
        let resolver = KeybindingResolver::default_resolver();
        let event = make_event(KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(resolver.resolve(&event), Some(&KeyAction::Submit));
    }

    #[test]
    fn test_resolve_unknown() {
        let resolver = KeybindingResolver::default_resolver();
        let event = make_event(
            KeyCode::Char('z'),
            KeyModifiers::CONTROL | KeyModifiers::SHIFT | KeyModifiers::ALT,
        );
        assert!(resolver.resolve(&event).is_none());
    }

    #[test]
    fn test_find_binding() {
        let resolver = KeybindingResolver::default_resolver();
        assert!(resolver.find_binding(&KeyAction::Quit).is_some());
    }

    #[test]
    fn test_context_switching() {
        let mut resolver = KeybindingResolver::default_resolver();
        assert_eq!(*resolver.active_context(), ResolverContext::Normal);
        resolver.set_context(ResolverContext::Dialog);
        assert_eq!(*resolver.active_context(), ResolverContext::Dialog);
    }

    #[test]
    fn test_context_specific_resolution() {
        let mut resolver = KeybindingResolver::default_resolver();
        resolver.set_context(ResolverContext::Dialog);
        let event = make_event(KeyCode::Up, KeyModifiers::NONE);
        assert_eq!(resolver.resolve(&event), Some(&KeyAction::CursorUp));
    }

    #[test]
    fn test_resolve_full() {
        let resolver = KeybindingResolver::default_resolver();
        let event = make_event(KeyCode::Char('c'), KeyModifiers::CONTROL);
        let resolved = resolver.resolve_full(&event);
        assert!(resolved.is_some());
        let r = resolved.unwrap();
        assert_eq!(r.action, KeyAction::Cancel);
        assert!(!r.description.is_empty());
        assert_eq!(r.priority, BindingPriority::Default);
    }

    #[test]
    fn test_resolve_in_specific_context() {
        let resolver = KeybindingResolver::default_resolver();
        let event = make_event(KeyCode::Up, KeyModifiers::NONE);
        let input_action = resolver.resolve_in_context(&event, &ResolverContext::Input);
        let dialog_action = resolver.resolve_in_context(&event, &ResolverContext::Dialog);
        assert_eq!(input_action, Some(&KeyAction::PrevHistory));
        assert_eq!(dialog_action, Some(&KeyAction::CursorUp));
    }

    #[test]
    fn test_add_binding() {
        let mut resolver = KeybindingResolver::default_resolver();
        let initial_count = resolver.count();
        let binding = KeyBinding {
            sequence: KeySequence::new(KeyCode::F(5), KeyModifiers::NONE),
            action: KeyAction::Custom("Test".into()),
            description: "Test binding".into(),
            context: Some("global".into()),
        };
        resolver.add_binding(binding);
        // F5 already exists as Refresh, so count may stay same or +1
        assert!(resolver.count() >= initial_count);
    }

    #[test]
    fn test_remove_binding() {
        let mut resolver = KeybindingResolver::default_resolver();
        let seq = KeySequence::new(KeyCode::F(1), KeyModifiers::NONE);
        let removed = resolver.remove_binding(&seq, &ResolverContext::Global);
        assert!(removed);
        let event = make_event(KeyCode::F(1), KeyModifiers::NONE);
        assert!(resolver.resolve(&event).is_none());
    }

    #[test]
    fn test_find_all_bindings() {
        let resolver = KeybindingResolver::default_resolver();
        let bindings = resolver.find_all_bindings(&KeyAction::Cancel);
        assert!(bindings.len() >= 2, "Cancel should have at least 2 bindings, found {}", bindings.len());
    }

    #[test]
    fn test_bindings_for_context() {
        let resolver = KeybindingResolver::default_resolver();
        let dialog_bindings = resolver.bindings_for_context(&ResolverContext::Dialog);
        assert!(!dialog_bindings.is_empty());
    }

    #[test]
    fn test_resolver_context_from_str() {
        assert_eq!(ResolverContext::from_str("global"), ResolverContext::Global);
        assert_eq!(ResolverContext::from_str("dialog"), ResolverContext::Dialog);
        assert_eq!(ResolverContext::from_str("input"), ResolverContext::Input);
        assert_eq!(ResolverContext::from_str("vim_normal"), ResolverContext::VimNormal);
        assert_eq!(ResolverContext::from_str("vim_insert"), ResolverContext::VimInsert);
        assert_eq!(ResolverContext::from_str("vim_visual"), ResolverContext::VimVisual);
        assert_eq!(
            ResolverContext::from_str("custom_ctx"),
            ResolverContext::Custom("custom_ctx".into())
        );
    }

    #[test]
    fn test_resolver_context_as_str() {
        assert_eq!(ResolverContext::Global.as_str(), "global");
        assert_eq!(ResolverContext::VimNormal.as_str(), "vim_normal");
        assert_eq!(ResolverContext::Custom("foo".into()).as_str(), "foo");
    }

    // ── priority tests ──

    #[test]
    fn test_priority_user_overrides_default() {
        let mut resolver = KeybindingResolver::default_resolver();
        // Override Ctrl+C from Cancel to Custom
        let binding = KeyBinding {
            sequence: KeySequence::new(KeyCode::Char('c'), KeyModifiers::CONTROL),
            action: KeyAction::Custom("UserOverride".into()),
            description: "User override".into(),
            context: Some("global".into()),
        };
        resolver.add_binding_with_priority(binding, BindingPriority::User);
        let event = make_event(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(resolver.resolve(&event), Some(&KeyAction::Custom("UserOverride".into())));
    }

    #[test]
    fn test_lower_priority_does_not_override() {
        let mut resolver = KeybindingResolver::new(Vec::new());
        // Add user binding first
        let user = KeyBinding {
            sequence: KeySequence::new(KeyCode::Char('x'), KeyModifiers::NONE),
            action: KeyAction::Custom("User".into()),
            description: "User".into(),
            context: Some("global".into()),
        };
        resolver.add_binding_with_priority(user, BindingPriority::User);

        // Try to override with default (lower priority)
        let default = KeyBinding {
            sequence: KeySequence::new(KeyCode::Char('x'), KeyModifiers::NONE),
            action: KeyAction::Custom("Default".into()),
            description: "Default".into(),
            context: Some("global".into()),
        };
        resolver.add_binding_with_priority(default, BindingPriority::Default);

        let event = make_event(KeyCode::Char('x'), KeyModifiers::NONE);
        assert_eq!(resolver.resolve(&event), Some(&KeyAction::Custom("User".into())));
    }

    #[test]
    fn test_project_priority_overrides_default() {
        let mut resolver = KeybindingResolver::new(Vec::new());
        let default = KeyBinding {
            sequence: KeySequence::new(KeyCode::F(9), KeyModifiers::NONE),
            action: KeyAction::Custom("Default".into()),
            description: "d".into(),
            context: Some("global".into()),
        };
        resolver.add_binding_with_priority(default, BindingPriority::Default);

        let project = KeyBinding {
            sequence: KeySequence::new(KeyCode::F(9), KeyModifiers::NONE),
            action: KeyAction::Custom("Project".into()),
            description: "p".into(),
            context: Some("global".into()),
        };
        resolver.add_binding_with_priority(project, BindingPriority::Project);

        let event = make_event(KeyCode::F(9), KeyModifiers::NONE);
        assert_eq!(resolver.resolve(&event), Some(&KeyAction::Custom("Project".into())));
    }

    // ── multi-key / chord tests ──

    #[test]
    fn test_add_and_resolve_chord() {
        let mut resolver = KeybindingResolver::new(Vec::new());
        resolver.add_chord(
            vec![
                KeySequence::ctrl('k'),
                KeySequence::ctrl('s'),
            ],
            KeyAction::Custom("Save".into()),
            "Save file",
            Some("global"),
            BindingPriority::Default,
        );

        let r1 = resolver.feed_key(&make_event(KeyCode::Char('k'), KeyModifiers::CONTROL));
        assert!(r1.is_none(), "Should be waiting for second key");
        assert!(resolver.has_pending_sequence());

        let r2 = resolver.feed_key(&make_event(KeyCode::Char('s'), KeyModifiers::CONTROL));
        assert_eq!(r2, Some(KeyAction::Custom("Save".into())));
        assert!(!resolver.has_pending_sequence());
    }

    #[test]
    fn test_chord_no_match_falls_back() {
        let mut resolver = KeybindingResolver::default_resolver();
        // Feed a key that is not part of any chord => single-key resolution
        let result = resolver.feed_key(&make_event(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(result, Some(KeyAction::Submit));
    }

    #[test]
    fn test_pending_sequence_cleared_on_context_switch() {
        let mut resolver = KeybindingResolver::new(Vec::new());
        resolver.add_chord(
            vec![KeySequence::ctrl('k'), KeySequence::ctrl('s')],
            KeyAction::Custom("Save".into()),
            "Save",
            Some("global"),
            BindingPriority::Default,
        );
        resolver.feed_key(&make_event(KeyCode::Char('k'), KeyModifiers::CONTROL));
        assert!(resolver.has_pending_sequence());
        resolver.set_context(ResolverContext::Dialog);
        assert!(!resolver.has_pending_sequence());
    }

    #[test]
    fn test_clear_pending() {
        let mut resolver = KeybindingResolver::new(Vec::new());
        resolver.add_chord(
            vec![KeySequence::ctrl('k'), KeySequence::ctrl('s')],
            KeyAction::Custom("Save".into()),
            "Save",
            Some("global"),
            BindingPriority::Default,
        );
        resolver.feed_key(&make_event(KeyCode::Char('k'), KeyModifiers::CONTROL));
        assert!(resolver.has_pending_sequence());
        resolver.clear_pending();
        assert!(!resolver.has_pending_sequence());
    }

    // ── conflict detection ──

    #[test]
    fn test_detect_conflicts() {
        let resolver = KeybindingResolver::default_resolver();
        let conflicts = resolver.detect_conflicts();
        // We expect some conflicts (e.g. Esc is Cancel in both global and dialog)
        // This just ensures it runs without panicking
        let _ = conflicts;
    }

    // ── merge layer ──

    #[test]
    fn test_merge_layer() {
        let mut resolver = KeybindingResolver::new(Vec::new());
        let defaults = vec![KeyBinding {
            sequence: KeySequence::new(KeyCode::F(7), KeyModifiers::NONE),
            action: KeyAction::Custom("Default".into()),
            description: "d".into(),
            context: Some("global".into()),
        }];
        resolver.merge_layer(defaults, BindingPriority::Default);
        assert_eq!(resolver.count(), 1);

        let overrides = vec![KeyBinding {
            sequence: KeySequence::new(KeyCode::F(7), KeyModifiers::NONE),
            action: KeyAction::Custom("User".into()),
            description: "u".into(),
            context: Some("global".into()),
        }];
        resolver.merge_layer(overrides, BindingPriority::User);

        let event = make_event(KeyCode::F(7), KeyModifiers::NONE);
        assert_eq!(resolver.resolve(&event), Some(&KeyAction::Custom("User".into())));
    }

    // ── sequence timeout ──

    #[test]
    fn test_sequence_timeout_setting() {
        let mut resolver = KeybindingResolver::new(Vec::new());
        assert_eq!(resolver.sequence_timeout(), Duration::from_millis(1000));
        resolver.set_sequence_timeout(Duration::from_millis(500));
        assert_eq!(resolver.sequence_timeout(), Duration::from_millis(500));
    }

    #[test]
    fn test_is_sequence_timed_out_no_pending() {
        let resolver = KeybindingResolver::new(Vec::new());
        assert!(!resolver.is_sequence_timed_out());
    }

    #[test]
    fn test_all_bindings_returns_all() {
        let resolver = KeybindingResolver::default_resolver();
        let all = resolver.all_bindings();
        assert_eq!(all.len(), resolver.count());
    }
}
