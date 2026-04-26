//! Plugin options storage
//!
//! Manages per-plugin configuration options stored as key-value pairs.
//! Options are persisted to disk under `~/.smartcode/plugin-options/`.

use std::collections::HashMap;
use std::path::PathBuf;
use anyhow::Result;

/// Manages per-plugin configuration options.
pub struct PluginOptionsStorage {
    /// Base directory for plugin options (e.g., ~/.smartcode/plugin-options/).
    options_dir: PathBuf,
    /// In-memory cache of loaded options: plugin_name -> (key -> value).
    cache: HashMap<String, HashMap<String, String>>,
}

impl PluginOptionsStorage {
    /// Create a new options storage using the default directory.
    pub fn new() -> Self {
        let options_dir = dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".smartcode")
            .join("plugin-options");
        Self {
            options_dir,
            cache: HashMap::new(),
        }
    }

    /// Create with a custom directory (useful for testing).
    pub fn with_dir(dir: PathBuf) -> Self {
        Self {
            options_dir: dir,
            cache: HashMap::new(),
        }
    }

    /// Get a single option value for a plugin.
    pub fn get(&self, plugin_name: &str, key: &str) -> Option<String> {
        // Check cache first
        if let Some(opts) = self.cache.get(plugin_name) {
            return opts.get(key).cloned();
        }

        // Try loading from disk
        let file = self.plugin_options_file(plugin_name);
        if file.exists() {
            if let Ok(content) = std::fs::read_to_string(&file) {
                if let Ok(map) = serde_json::from_str::<HashMap<String, String>>(&content) {
                    return map.get(key).cloned();
                }
            }
        }

        None
    }

    /// Set an option value for a plugin. Persists to disk.
    pub fn set(&mut self, plugin_name: &str, key: &str, value: &str) -> Result<()> {
        // Ensure directory exists
        let dir = self.plugin_dir(plugin_name);
        std::fs::create_dir_all(&dir)?;

        // Load or create options map
        let loaded = if !self.cache.contains_key(plugin_name) {
            Some(self.load_from_disk(plugin_name).unwrap_or_default())
        } else {
            None
        };
        if let Some(loaded) = loaded {
            self.cache.insert(plugin_name.to_string(), loaded);
        }
        let opts = self.cache.get_mut(plugin_name).unwrap();

        opts.insert(key.to_string(), value.to_string());

        // Persist
        self.save_to_disk(plugin_name)?;

        Ok(())
    }

    /// Get all options for a plugin.
    pub fn get_all(&self, plugin_name: &str) -> HashMap<String, String> {
        if let Some(opts) = self.cache.get(plugin_name) {
            return opts.clone();
        }
        self.load_from_disk(plugin_name).unwrap_or_default()
    }

    /// Clear all options for a plugin.
    pub fn clear(&mut self, plugin_name: &str) -> Result<()> {
        self.cache.remove(plugin_name);
        let file = self.plugin_options_file(plugin_name);
        if file.exists() {
            std::fs::remove_file(&file)?;
        }
        Ok(())
    }

    /// Return the directory for a plugin's options.
    fn plugin_dir(&self, plugin_name: &str) -> PathBuf {
        self.options_dir.join(plugin_name)
    }

    /// Return the file path for a plugin's options JSON.
    fn plugin_options_file(&self, plugin_name: &str) -> PathBuf {
        self.options_dir.join(plugin_name).join("options.json")
    }

    /// Load options from disk.
    fn load_from_disk(&self, plugin_name: &str) -> Result<HashMap<String, String>> {
        let file = self.plugin_options_file(plugin_name);
        if !file.exists() {
            return Ok(HashMap::new());
        }
        let content = std::fs::read_to_string(&file)?;
        let map: HashMap<String, String> = serde_json::from_str(&content)?;
        Ok(map)
    }

    /// Save cached options to disk.
    fn save_to_disk(&self, plugin_name: &str) -> Result<()> {
        if let Some(opts) = self.cache.get(plugin_name) {
            let dir = self.plugin_dir(plugin_name);
            std::fs::create_dir_all(&dir)?;
            let file = self.plugin_options_file(plugin_name);
            let content = serde_json::to_string_pretty(opts)?;
            std::fs::write(&file, content)?;
        }
        Ok(())
    }
}

impl Default for PluginOptionsStorage {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn test_storage() -> (PluginOptionsStorage, TempDir) {
        let dir = TempDir::new().unwrap();
        let storage = PluginOptionsStorage::with_dir(dir.path().to_path_buf());
        (storage, dir)
    }

    #[test]
    fn test_new_storage() {
        let (storage, _dir) = test_storage();
        assert!(storage.get("plugin", "key").is_none());
    }

    #[test]
    fn test_set_and_get() {
        let (mut storage, _dir) = test_storage();
        storage.set("my-plugin", "api_key", "secret123").unwrap();
        assert_eq!(storage.get("my-plugin", "api_key"), Some("secret123".to_string()));
    }

    #[test]
    fn test_get_all() {
        let (mut storage, _dir) = test_storage();
        storage.set("my-plugin", "key1", "val1").unwrap();
        storage.set("my-plugin", "key2", "val2").unwrap();

        let all = storage.get_all("my-plugin");
        assert_eq!(all.len(), 2);
        assert_eq!(all.get("key1"), Some(&"val1".to_string()));
        assert_eq!(all.get("key2"), Some(&"val2".to_string()));
    }

    #[test]
    fn test_clear() {
        let (mut storage, _dir) = test_storage();
        storage.set("my-plugin", "key", "val").unwrap();
        assert!(storage.get("my-plugin", "key").is_some());

        storage.clear("my-plugin").unwrap();
        assert!(storage.get("my-plugin", "key").is_none());
    }

    #[test]
    fn test_persistence() {
        let dir = TempDir::new().unwrap();
        let dir_path = dir.path().to_path_buf();

        // Write
        {
            let mut storage = PluginOptionsStorage::with_dir(dir_path.clone());
            storage.set("my-plugin", "persistent", "value").unwrap();
        }

        // Read with fresh instance
        {
            let storage = PluginOptionsStorage::with_dir(dir_path);
            assert_eq!(
                storage.get("my-plugin", "persistent"),
                Some("value".to_string())
            );
        }
    }

    #[test]
    fn test_get_nonexistent_plugin() {
        let (storage, _dir) = test_storage();
        assert!(storage.get("nonexistent", "key").is_none());
        assert!(storage.get_all("nonexistent").is_empty());
    }

    #[test]
    fn test_overwrite_value() {
        let (mut storage, _dir) = test_storage();
        storage.set("p", "key", "v1").unwrap();
        storage.set("p", "key", "v2").unwrap();
        assert_eq!(storage.get("p", "key"), Some("v2".to_string()));
    }
}
