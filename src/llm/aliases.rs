use std::collections::HashMap;

/// Maps short model aliases to full model identifiers.
pub struct ModelAliases {
    aliases: HashMap<String, String>,
}

impl ModelAliases {
    /// Create a new alias map with all built-in aliases.
    pub fn new() -> Self {
        let mut aliases = HashMap::new();
        // Primary aliases
        aliases.insert("opus".to_string(), "smartcode-opus-4-6".to_string());
        aliases.insert("sonnet".to_string(), "smartcode-sonnet-4-6".to_string());
        aliases.insert("haiku".to_string(), "smartcode-haiku-4-5".to_string());
        aliases.insert("best".to_string(), "smartcode-opus-4-6".to_string());
        // Shorthand
        aliases.insert("o".to_string(), "smartcode-opus-4-6".to_string());
        aliases.insert("s".to_string(), "smartcode-sonnet-4-6".to_string());
        aliases.insert("h".to_string(), "smartcode-haiku-4-5".to_string());
        // GPT compatibility (for users switching from other tools)
        aliases.insert("gpt-4".to_string(), "smartcode-opus-4-6".to_string());
        aliases.insert("gpt-4o".to_string(), "smartcode-sonnet-4-6".to_string());
        // Custom model support
        aliases.insert("fast".to_string(), "smartcode-sonnet-4-6".to_string());
        aliases.insert("smart".to_string(), "smartcode-opus-4-6".to_string());
        Self { aliases }
    }

    /// Resolve an alias to its full model name, if it exists.
    pub fn resolve(&self, name: &str) -> Option<&str> {
        self.aliases.get(name).map(|s| s.as_str())
    }

    /// Add a custom alias.
    pub fn add_alias(&mut self, alias: &str, model: &str) {
        self.aliases.insert(alias.to_string(), model.to_string());
    }

    /// Return all aliases.
    pub fn list(&self) -> &HashMap<String, String> {
        &self.aliases
    }
}

impl Default for ModelAliases {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_primary_aliases() {
        let aliases = ModelAliases::new();
        assert_eq!(aliases.resolve("opus"), Some("smartcode-opus-4-6"));
        assert_eq!(aliases.resolve("sonnet"), Some("smartcode-sonnet-4-6"));
        assert_eq!(aliases.resolve("haiku"), Some("smartcode-haiku-4-5"));
    }

    #[test]
    fn test_resolve_shorthand() {
        let aliases = ModelAliases::new();
        assert_eq!(aliases.resolve("o"), Some("smartcode-opus-4-6"));
        assert_eq!(aliases.resolve("s"), Some("smartcode-sonnet-4-6"));
        assert_eq!(aliases.resolve("h"), Some("smartcode-haiku-4-5"));
    }

    #[test]
    fn test_resolve_unknown() {
        let aliases = ModelAliases::new();
        assert_eq!(aliases.resolve("nonexistent"), None);
    }

    #[test]
    fn test_add_alias() {
        let mut aliases = ModelAliases::new();
        aliases.add_alias("custom", "my-model-v1");
        assert_eq!(aliases.resolve("custom"), Some("my-model-v1"));
    }

    #[test]
    fn test_list() {
        let aliases = ModelAliases::new();
        assert!(aliases.list().len() >= 11);
    }
}
