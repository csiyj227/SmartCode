use std::collections::HashMap;
use std::time::Instant;

use super::scanner::{DiscoveredSkill, ScanResult, SkillSource};

/// A skill that has been registered in the registry.
#[derive(Debug)]
pub struct RegisteredSkill {
    pub definition: DiscoveredSkill,
    pub enabled: bool,
    pub priority: u32,
    pub loaded_at: Instant,
}

/// Central registry that tracks all known skills by name.
pub struct SkillRegistry {
    skills: HashMap<String, RegisteredSkill>,
    sources: Vec<SkillSource>,
}

impl SkillRegistry {
    /// Create an empty registry.
    pub fn new() -> Self {
        Self {
            skills: HashMap::new(),
            sources: Vec::new(),
        }
    }

    /// Register a discovered skill with a given priority.
    ///
    /// Returns `false` if a skill with the same name is already registered
    /// (the existing one is kept).
    pub fn register(&mut self, skill: DiscoveredSkill, priority: u32) -> bool {
        if self.skills.contains_key(&skill.name) {
            return false;
        }
        let source = skill.source.clone();
        let name = skill.name.clone();
        self.skills.insert(
            name,
            RegisteredSkill {
                definition: skill,
                enabled: true,
                priority,
                loaded_at: Instant::now(),
            },
        );
        if !self.sources.iter().any(|s| std::mem::discriminant(s) == std::mem::discriminant(&source)) {
            self.sources.push(source);
        }
        true
    }

    /// Remove a skill by name. Returns `true` if it existed.
    pub fn unregister(&mut self, name: &str) -> bool {
        self.skills.remove(name).is_some()
    }

    /// Look up a registered skill by exact name.
    pub fn get(&self, name: &str) -> Option<&RegisteredSkill> {
        self.skills.get(name)
    }

    /// Find all registered skills whose name starts with the given prefix.
    pub fn find_by_prefix(&self, prefix: &str) -> Vec<&RegisteredSkill> {
        self.skills
            .values()
            .filter(|rs| rs.definition.name.starts_with(prefix))
            .collect()
    }

    /// List all registered skills sorted by priority (highest first).
    pub fn list(&self) -> Vec<&RegisteredSkill> {
        let mut skills: Vec<&RegisteredSkill> = self.skills.values().collect();
        skills.sort_by(|a, b| b.priority.cmp(&a.priority));
        skills
    }

    /// List only enabled skills, sorted by priority (highest first).
    pub fn list_enabled(&self) -> Vec<&RegisteredSkill> {
        let mut skills: Vec<&RegisteredSkill> = self
            .skills
            .values()
            .filter(|rs| rs.enabled)
            .collect();
        skills.sort_by(|a, b| b.priority.cmp(&a.priority));
        skills
    }

    /// Enable a skill by name. Returns `false` if not found.
    pub fn enable(&mut self, name: &str) -> bool {
        match self.skills.get_mut(name) {
            Some(rs) => {
                rs.enabled = true;
                true
            }
            None => false,
        }
    }

    /// Disable a skill by name. Returns `false` if not found.
    pub fn disable(&mut self, name: &str) -> bool {
        match self.skills.get_mut(name) {
            Some(rs) => {
                rs.enabled = false;
                true
            }
            None => false,
        }
    }

    /// Return the total number of registered skills.
    pub fn count(&self) -> usize {
        self.skills.len()
    }

    /// Check whether a skill with the given name exists.
    pub fn is_registered(&self, name: &str) -> bool {
        self.skills.contains_key(name)
    }

    /// Bulk-register all successfully scanned skills from a `ScanResult`.
    ///
    /// Skills are registered with a default priority of 100.
    /// Duplicates are silently skipped.
    pub fn merge_scan_results(&mut self, results: &ScanResult) {
        for skill in &results.skills_found {
            self.register(skill.clone(), 100);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn make_skill(name: &str) -> DiscoveredSkill {
        DiscoveredSkill {
            name: name.to_string(),
            path: PathBuf::from(format!("/skills/{}.skill.md", name)),
            source: SkillSource::ProjectLocal,
            description: Some(format!("{} skill", name)),
            version: None,
        }
    }

    #[test]
    fn test_registry_new_is_empty() {
        let reg = SkillRegistry::new();
        assert_eq!(reg.count(), 0);
        assert!(reg.list().is_empty());
    }

    #[test]
    fn test_register_and_get() {
        let mut reg = SkillRegistry::new();
        assert!(reg.register(make_skill("commit"), 10));
        assert_eq!(reg.count(), 1);
        let skill = reg.get("commit").unwrap();
        assert_eq!(skill.definition.name, "commit");
        assert_eq!(skill.priority, 10);
        assert!(skill.enabled);
    }

    #[test]
    fn test_register_duplicate_returns_false() {
        let mut reg = SkillRegistry::new();
        assert!(reg.register(make_skill("commit"), 10));
        assert!(!reg.register(make_skill("commit"), 20));
        assert_eq!(reg.count(), 1);
        // Original priority is preserved
        assert_eq!(reg.get("commit").unwrap().priority, 10);
    }

    #[test]
    fn test_unregister() {
        let mut reg = SkillRegistry::new();
        reg.register(make_skill("commit"), 10);
        assert!(reg.unregister("commit"));
        assert!(!reg.is_registered("commit"));
        assert!(!reg.unregister("commit")); // already removed
    }

    #[test]
    fn test_find_by_prefix() {
        let mut reg = SkillRegistry::new();
        reg.register(make_skill("review-pr"), 10);
        reg.register(make_skill("review-code"), 20);
        reg.register(make_skill("commit"), 5);

        let found = reg.find_by_prefix("review");
        assert_eq!(found.len(), 2);
    }

    #[test]
    fn test_list_sorted_by_priority() {
        let mut reg = SkillRegistry::new();
        reg.register(make_skill("low"), 1);
        reg.register(make_skill("high"), 100);
        reg.register(make_skill("mid"), 50);

        let listed = reg.list();
        assert_eq!(listed[0].definition.name, "high");
        assert_eq!(listed[1].definition.name, "mid");
        assert_eq!(listed[2].definition.name, "low");
    }

    #[test]
    fn test_enable_disable() {
        let mut reg = SkillRegistry::new();
        reg.register(make_skill("commit"), 10);

        assert!(reg.disable("commit"));
        assert!(!reg.get("commit").unwrap().enabled);
        assert!(reg.list_enabled().is_empty());

        assert!(reg.enable("commit"));
        assert!(reg.get("commit").unwrap().enabled);
        assert_eq!(reg.list_enabled().len(), 1);
    }

    #[test]
    fn test_enable_disable_nonexistent() {
        let mut reg = SkillRegistry::new();
        assert!(!reg.enable("missing"));
        assert!(!reg.disable("missing"));
    }

    #[test]
    fn test_list_enabled_filters_disabled() {
        let mut reg = SkillRegistry::new();
        reg.register(make_skill("a"), 10);
        reg.register(make_skill("b"), 20);
        reg.disable("a");

        let enabled = reg.list_enabled();
        assert_eq!(enabled.len(), 1);
        assert_eq!(enabled[0].definition.name, "b");
    }

    #[test]
    fn test_merge_scan_results() {
        let mut reg = SkillRegistry::new();
        let results = ScanResult {
            skills_found: vec![make_skill("alpha"), make_skill("beta")],
            errors: vec![],
            scan_duration: std::time::Duration::from_millis(10),
        };
        reg.merge_scan_results(&results);
        assert_eq!(reg.count(), 2);
        assert!(reg.is_registered("alpha"));
        assert!(reg.is_registered("beta"));
    }

    #[test]
    fn test_merge_scan_results_skips_duplicates() {
        let mut reg = SkillRegistry::new();
        reg.register(make_skill("alpha"), 50);
        let results = ScanResult {
            skills_found: vec![make_skill("alpha"), make_skill("beta")],
            errors: vec![],
            scan_duration: std::time::Duration::from_millis(5),
        };
        reg.merge_scan_results(&results);
        assert_eq!(reg.count(), 2);
        // Original priority preserved for "alpha"
        assert_eq!(reg.get("alpha").unwrap().priority, 50);
    }

    #[test]
    fn test_is_registered() {
        let mut reg = SkillRegistry::new();
        assert!(!reg.is_registered("x"));
        reg.register(make_skill("x"), 1);
        assert!(reg.is_registered("x"));
    }
}
