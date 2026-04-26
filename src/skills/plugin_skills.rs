use std::collections::HashMap;
use std::path::PathBuf;

use super::scanner::{DiscoveredSkill, SkillSource};

/// Metadata about a single skill exposed by a plugin.
#[derive(Debug, Clone)]
pub struct PluginSkillInfo {
    pub name: String,
    pub description: String,
    pub plugin_name: String,
    pub command: Option<String>,
    pub args_schema: Option<serde_json::Value>,
}

/// Adapts a plugin's skills into the scanner/registry format.
pub struct PluginSkillAdapter {
    plugin_name: String,
    skill_prefix: String,
    available_skills: Vec<PluginSkillInfo>,
}

impl PluginSkillAdapter {
    /// Create a new adapter for the given plugin.
    pub fn new(plugin_name: &str) -> Self {
        Self {
            plugin_name: plugin_name.to_string(),
            skill_prefix: plugin_name.to_string(),
            available_skills: Vec::new(),
        }
    }

    /// Override the prefix used when generating qualified skill names.
    pub fn set_prefix(&mut self, prefix: &str) -> &mut Self {
        self.skill_prefix = prefix.to_string();
        self
    }

    /// Add a skill definition to this adapter.
    pub fn add_skill(&mut self, info: PluginSkillInfo) -> &mut Self {
        self.available_skills.push(info);
        self
    }

    /// Return the list of skills this plugin exposes.
    pub fn list_skills(&self) -> &[PluginSkillInfo] {
        &self.available_skills
    }

    /// Find a skill by its unqualified name.
    pub fn find_skill(&self, name: &str) -> Option<&PluginSkillInfo> {
        self.available_skills.iter().find(|s| s.name == name)
    }

    /// Build a fully-qualified name: `"prefix:skill_name"`.
    pub fn prefixed_name(&self, skill_name: &str) -> String {
        format!("{}:{}", self.skill_prefix, skill_name)
    }

    /// Convert all plugin skills into `DiscoveredSkill` values compatible
    /// with the scanner/registry system.
    pub fn to_discovered_skills(&self) -> Vec<DiscoveredSkill> {
        self.available_skills
            .iter()
            .map(|info| DiscoveredSkill {
                name: self.prefixed_name(&info.name),
                path: PathBuf::from(format!("plugin://{}/{}", self.plugin_name, info.name)),
                source: SkillSource::Plugin(self.plugin_name.clone()),
                description: Some(info.description.clone()),
                version: None,
            })
            .collect()
    }

    /// Validate the adapter configuration and return a list of errors
    /// (empty means valid).
    pub fn validate(&self) -> Vec<String> {
        let mut errors = Vec::new();

        if self.plugin_name.is_empty() {
            errors.push("Plugin name must not be empty".to_string());
        }

        if self.skill_prefix.is_empty() {
            errors.push("Skill prefix must not be empty".to_string());
        }

        for (i, skill) in self.available_skills.iter().enumerate() {
            if skill.name.is_empty() {
                errors.push(format!("Skill at index {} has an empty name", i));
            }
            if skill.description.is_empty() {
                errors.push(format!(
                    "Skill '{}' has an empty description",
                    skill.name
                ));
            }
        }

        // Check for duplicate skill names within this adapter.
        let mut seen = std::collections::HashSet::new();
        for skill in &self.available_skills {
            if !seen.insert(&skill.name) {
                errors.push(format!(
                    "Duplicate skill name '{}' in plugin '{}'",
                    skill.name, self.plugin_name
                ));
            }
        }

        errors
    }

    /// The name of the plugin this adapter wraps.
    pub fn plugin_name(&self) -> &str {
        &self.plugin_name
    }
}

/// Manages multiple plugin adapters and provides unified skill lookup.
pub struct PluginSkillManager {
    adapters: HashMap<String, PluginSkillAdapter>,
}

impl PluginSkillManager {
    /// Create an empty manager.
    pub fn new() -> Self {
        Self {
            adapters: HashMap::new(),
        }
    }

    /// Register a plugin adapter. Replaces any existing adapter with the same
    /// plugin name.
    pub fn register_plugin(&mut self, adapter: PluginSkillAdapter) {
        self.adapters
            .insert(adapter.plugin_name.clone(), adapter);
    }

    /// Remove a plugin adapter by name. Returns `true` if it existed.
    pub fn unregister_plugin(&mut self, name: &str) -> bool {
        self.adapters.remove(name).is_some()
    }

    /// Collect references to every skill across all registered plugins.
    pub fn all_skills(&self) -> Vec<&PluginSkillInfo> {
        self.adapters
            .values()
            .flat_map(|a| a.list_skills().iter())
            .collect()
    }

    /// Find a skill by qualified name (`"plugin:skill"`).
    pub fn find_skill(&self, qualified_name: &str) -> Option<&PluginSkillInfo> {
        let (plugin_part, skill_part) = qualified_name.split_once(':')?;
        let adapter = self.adapters.get(plugin_part)?;
        adapter.find_skill(skill_part)
    }

    /// Number of registered plugin adapters.
    pub fn plugin_count(&self) -> usize {
        self.adapters.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_info(name: &str, plugin: &str) -> PluginSkillInfo {
        PluginSkillInfo {
            name: name.to_string(),
            description: format!("{} description", name),
            plugin_name: plugin.to_string(),
            command: None,
            args_schema: None,
        }
    }

    #[test]
    fn test_adapter_new() {
        let adapter = PluginSkillAdapter::new("my-plugin");
        assert_eq!(adapter.plugin_name(), "my-plugin");
        assert!(adapter.list_skills().is_empty());
    }

    #[test]
    fn test_adapter_add_and_find() {
        let mut adapter = PluginSkillAdapter::new("test");
        adapter.add_skill(sample_info("deploy", "test"));
        adapter.add_skill(sample_info("rollback", "test"));

        assert_eq!(adapter.list_skills().len(), 2);
        assert!(adapter.find_skill("deploy").is_some());
        assert!(adapter.find_skill("missing").is_none());
    }

    #[test]
    fn test_prefixed_name() {
        let adapter = PluginSkillAdapter::new("docker");
        assert_eq!(adapter.prefixed_name("build"), "docker:build");
    }

    #[test]
    fn test_set_prefix() {
        let mut adapter = PluginSkillAdapter::new("docker");
        adapter.set_prefix("dk");
        assert_eq!(adapter.prefixed_name("build"), "dk:build");
    }

    #[test]
    fn test_to_discovered_skills() {
        let mut adapter = PluginSkillAdapter::new("git");
        adapter.add_skill(sample_info("status", "git"));
        adapter.add_skill(sample_info("diff", "git"));

        let discovered = adapter.to_discovered_skills();
        assert_eq!(discovered.len(), 2);
        assert_eq!(discovered[0].name, "git:status");
        assert_eq!(discovered[1].name, "git:diff");
        assert_eq!(discovered[0].source, SkillSource::Plugin("git".to_string()));
    }

    #[test]
    fn test_validate_valid() {
        let mut adapter = PluginSkillAdapter::new("ok");
        adapter.add_skill(sample_info("s1", "ok"));
        assert!(adapter.validate().is_empty());
    }

    #[test]
    fn test_validate_errors() {
        let mut adapter = PluginSkillAdapter::new("");
        adapter.add_skill(PluginSkillInfo {
            name: "".to_string(),
            description: "".to_string(),
            plugin_name: "".to_string(),
            command: None,
            args_schema: None,
        });
        let errors = adapter.validate();
        assert!(errors.len() >= 2); // empty plugin name + empty skill name + empty description
    }

    #[test]
    fn test_validate_duplicate_names() {
        let mut adapter = PluginSkillAdapter::new("dup");
        adapter.add_skill(sample_info("same", "dup"));
        adapter.add_skill(sample_info("same", "dup"));
        let errors = adapter.validate();
        assert!(errors.iter().any(|e| e.contains("Duplicate")));
    }

    #[test]
    fn test_manager_register_and_find() {
        let mut mgr = PluginSkillManager::new();
        let mut adapter = PluginSkillAdapter::new("docker");
        adapter.add_skill(sample_info("build", "docker"));
        adapter.add_skill(sample_info("push", "docker"));
        mgr.register_plugin(adapter);

        assert_eq!(mgr.plugin_count(), 1);
        assert_eq!(mgr.all_skills().len(), 2);

        let found = mgr.find_skill("docker:build");
        assert!(found.is_some());
        assert_eq!(found.unwrap().name, "build");

        assert!(mgr.find_skill("docker:nonexistent").is_none());
        assert!(mgr.find_skill("unknown:build").is_none());
    }

    #[test]
    fn test_manager_unregister() {
        let mut mgr = PluginSkillManager::new();
        mgr.register_plugin(PluginSkillAdapter::new("temp"));
        assert_eq!(mgr.plugin_count(), 1);
        assert!(mgr.unregister_plugin("temp"));
        assert_eq!(mgr.plugin_count(), 0);
        assert!(!mgr.unregister_plugin("temp"));
    }

    #[test]
    fn test_manager_all_skills_across_plugins() {
        let mut mgr = PluginSkillManager::new();

        let mut a1 = PluginSkillAdapter::new("p1");
        a1.add_skill(sample_info("s1", "p1"));
        let mut a2 = PluginSkillAdapter::new("p2");
        a2.add_skill(sample_info("s2", "p2"));
        a2.add_skill(sample_info("s3", "p2"));

        mgr.register_plugin(a1);
        mgr.register_plugin(a2);

        assert_eq!(mgr.all_skills().len(), 3);
    }
}
