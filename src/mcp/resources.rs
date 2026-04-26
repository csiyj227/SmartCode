use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::Instant;

/// MCP resource descriptor
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpResource {
    /// Resource URI (e.g., "file:///path/to/file")
    pub uri: String,
    /// Human-readable name
    pub name: String,
    /// Optional description
    #[serde(default)]
    pub description: Option<String>,
    /// MIME type of the resource content
    #[serde(rename = "mimeType", default)]
    pub mime_type: Option<String>,
}

/// Content of a resource read from the server
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpResourceContent {
    /// Resource URI
    pub uri: String,
    /// MIME type
    #[serde(rename = "mimeType", default)]
    pub mime_type: Option<String>,
    /// Text content (for text resources)
    #[serde(default)]
    pub text: Option<String>,
    /// Base64-encoded binary content (for binary resources)
    #[serde(default)]
    pub blob: Option<String>,
}

/// Tracks an active subscription to a resource for change notifications
pub struct ResourceSubscription {
    /// URI of the subscribed resource
    pub resource_uri: String,
    /// Identifier for the callback/handler
    pub callback_id: String,
    /// When the resource was last updated (if known)
    pub last_updated: Option<Instant>,
    /// Whether this subscription is currently active
    pub active: bool,
}

/// Manages MCP resources, subscriptions, and a local content cache
pub struct ResourceManager {
    /// Known resources from the server
    resources: Vec<McpResource>,
    /// Active resource subscriptions
    subscriptions: Vec<ResourceSubscription>,
    /// Cached resource contents keyed by URI
    cache: HashMap<String, McpResourceContent>,
}

impl ResourceManager {
    /// Create a new empty resource manager
    pub fn new() -> Self {
        Self {
            resources: Vec::new(),
            subscriptions: Vec::new(),
            cache: HashMap::new(),
        }
    }

    /// Register a resource
    pub fn add_resource(&mut self, resource: McpResource) {
        // Avoid duplicates by URI
        if !self.resources.iter().any(|r| r.uri == resource.uri) {
            self.resources.push(resource);
        }
    }

    /// Remove a resource by URI. Returns true if a resource was removed.
    pub fn remove_resource(&mut self, uri: &str) -> bool {
        let before = self.resources.len();
        self.resources.retain(|r| r.uri != uri);
        // Also clean up subscription and cache for this URI
        self.subscriptions.retain(|s| s.resource_uri != uri);
        self.cache.remove(uri);
        self.resources.len() < before
    }

    /// Find a resource by URI
    pub fn find_resource(&self, uri: &str) -> Option<&McpResource> {
        self.resources.iter().find(|r| r.uri == uri)
    }

    /// List all known resources
    pub fn list_resources(&self) -> &[McpResource] {
        &self.resources
    }

    /// Subscribe to change notifications for a resource.
    /// Returns true if the subscription was created, false if already subscribed.
    pub fn subscribe(&mut self, uri: &str, callback_id: &str) -> bool {
        if self.is_subscribed(uri) {
            return false;
        }
        self.subscriptions.push(ResourceSubscription {
            resource_uri: uri.to_string(),
            callback_id: callback_id.to_string(),
            last_updated: None,
            active: true,
        });
        true
    }

    /// Unsubscribe from a resource. Returns true if a subscription was removed.
    pub fn unsubscribe(&mut self, uri: &str) -> bool {
        let before = self.subscriptions.len();
        self.subscriptions.retain(|s| s.resource_uri != uri);
        self.subscriptions.len() < before
    }

    /// Check whether a resource is currently subscribed
    pub fn is_subscribed(&self, uri: &str) -> bool {
        self.subscriptions
            .iter()
            .any(|s| s.resource_uri == uri && s.active)
    }

    /// Return all active subscriptions
    pub fn active_subscriptions(&self) -> Vec<&ResourceSubscription> {
        self.subscriptions.iter().filter(|s| s.active).collect()
    }

    /// Cache resource content (overwrites any previous entry for the same URI)
    pub fn cache_content(&mut self, content: McpResourceContent) {
        self.cache.insert(content.uri.clone(), content);
    }

    /// Retrieve cached content for a URI
    pub fn get_cached(&self, uri: &str) -> Option<&McpResourceContent> {
        self.cache.get(uri)
    }

    /// Clear the entire content cache
    pub fn clear_cache(&mut self) {
        self.cache.clear();
    }
}

impl Default for ResourceManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_resource(uri: &str, name: &str) -> McpResource {
        McpResource {
            uri: uri.to_string(),
            name: name.to_string(),
            description: None,
            mime_type: None,
        }
    }

    fn sample_content(uri: &str, text: &str) -> McpResourceContent {
        McpResourceContent {
            uri: uri.to_string(),
            mime_type: Some("text/plain".to_string()),
            text: Some(text.to_string()),
            blob: None,
        }
    }

    #[test]
    fn test_new_manager_is_empty() {
        let mgr = ResourceManager::new();
        assert!(mgr.list_resources().is_empty());
        assert!(mgr.active_subscriptions().is_empty());
    }

    #[test]
    fn test_add_and_find_resource() {
        let mut mgr = ResourceManager::new();
        mgr.add_resource(sample_resource("file:///a.txt", "a.txt"));
        assert_eq!(mgr.list_resources().len(), 1);
        let found = mgr.find_resource("file:///a.txt").unwrap();
        assert_eq!(found.name, "a.txt");
    }

    #[test]
    fn test_add_duplicate_resource_ignored() {
        let mut mgr = ResourceManager::new();
        mgr.add_resource(sample_resource("file:///a.txt", "a.txt"));
        mgr.add_resource(sample_resource("file:///a.txt", "a_dup.txt"));
        assert_eq!(mgr.list_resources().len(), 1);
        assert_eq!(mgr.find_resource("file:///a.txt").unwrap().name, "a.txt");
    }

    #[test]
    fn test_remove_resource() {
        let mut mgr = ResourceManager::new();
        mgr.add_resource(sample_resource("file:///a.txt", "a.txt"));
        mgr.add_resource(sample_resource("file:///b.txt", "b.txt"));
        assert!(mgr.remove_resource("file:///a.txt"));
        assert_eq!(mgr.list_resources().len(), 1);
        assert!(mgr.find_resource("file:///a.txt").is_none());
    }

    #[test]
    fn test_remove_nonexistent_resource() {
        let mut mgr = ResourceManager::new();
        assert!(!mgr.remove_resource("file:///nope"));
    }

    #[test]
    fn test_subscribe_and_unsubscribe() {
        let mut mgr = ResourceManager::new();
        assert!(mgr.subscribe("file:///a.txt", "cb1"));
        assert!(mgr.is_subscribed("file:///a.txt"));
        assert_eq!(mgr.active_subscriptions().len(), 1);
        assert_eq!(mgr.active_subscriptions()[0].callback_id, "cb1");

        assert!(mgr.unsubscribe("file:///a.txt"));
        assert!(!mgr.is_subscribed("file:///a.txt"));
        assert!(mgr.active_subscriptions().is_empty());
    }

    #[test]
    fn test_subscribe_duplicate_returns_false() {
        let mut mgr = ResourceManager::new();
        assert!(mgr.subscribe("file:///a.txt", "cb1"));
        assert!(!mgr.subscribe("file:///a.txt", "cb2"));
        assert_eq!(mgr.active_subscriptions().len(), 1);
    }

    #[test]
    fn test_unsubscribe_nonexistent() {
        let mut mgr = ResourceManager::new();
        assert!(!mgr.unsubscribe("file:///nope"));
    }

    #[test]
    fn test_cache_content_and_retrieve() {
        let mut mgr = ResourceManager::new();
        mgr.cache_content(sample_content("file:///a.txt", "hello"));
        let cached = mgr.get_cached("file:///a.txt").unwrap();
        assert_eq!(cached.text.as_deref(), Some("hello"));
    }

    #[test]
    fn test_cache_overwrite() {
        let mut mgr = ResourceManager::new();
        mgr.cache_content(sample_content("file:///a.txt", "v1"));
        mgr.cache_content(sample_content("file:///a.txt", "v2"));
        assert_eq!(
            mgr.get_cached("file:///a.txt").unwrap().text.as_deref(),
            Some("v2")
        );
    }

    #[test]
    fn test_clear_cache() {
        let mut mgr = ResourceManager::new();
        mgr.cache_content(sample_content("file:///a.txt", "data"));
        mgr.cache_content(sample_content("file:///b.txt", "data"));
        mgr.clear_cache();
        assert!(mgr.get_cached("file:///a.txt").is_none());
        assert!(mgr.get_cached("file:///b.txt").is_none());
    }

    #[test]
    fn test_remove_resource_cleans_subscription_and_cache() {
        let mut mgr = ResourceManager::new();
        mgr.add_resource(sample_resource("file:///a.txt", "a"));
        mgr.subscribe("file:///a.txt", "cb1");
        mgr.cache_content(sample_content("file:///a.txt", "data"));

        mgr.remove_resource("file:///a.txt");
        assert!(!mgr.is_subscribed("file:///a.txt"));
        assert!(mgr.get_cached("file:///a.txt").is_none());
    }

    #[test]
    fn test_resource_serde_roundtrip() {
        let resource = McpResource {
            uri: "file:///test.rs".to_string(),
            name: "test.rs".to_string(),
            description: Some("A test file".to_string()),
            mime_type: Some("text/x-rust".to_string()),
        };
        let json = serde_json::to_value(&resource).unwrap();
        assert_eq!(json["uri"], "file:///test.rs");
        assert_eq!(json["mimeType"], "text/x-rust");
        let de: McpResource = serde_json::from_value(json).unwrap();
        assert_eq!(de.uri, resource.uri);
        assert_eq!(de.mime_type, resource.mime_type);
    }

    #[test]
    fn test_resource_content_serde_roundtrip() {
        let content = McpResourceContent {
            uri: "file:///data.bin".to_string(),
            mime_type: Some("application/octet-stream".to_string()),
            text: None,
            blob: Some("SGVsbG8=".to_string()),
        };
        let json = serde_json::to_string(&content).unwrap();
        let de: McpResourceContent = serde_json::from_str(&json).unwrap();
        assert_eq!(de.blob.as_deref(), Some("SGVsbG8="));
        assert!(de.text.is_none());
    }
}
