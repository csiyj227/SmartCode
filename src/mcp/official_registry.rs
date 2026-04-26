use serde::{Deserialize, Serialize};

/// Registry of officially supported MCP servers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfficialRegistryEntry {
    /// Short server name (e.g. "filesystem").
    pub name: String,
    /// Human-readable description.
    pub description: String,
    /// npm package or binary name.
    pub package: String,
    /// Transport type: "stdio" or "sse".
    pub transport: String,
    /// Project homepage URL.
    pub homepage: Option<String>,
    /// Server category.
    pub category: ServerCategory,
}

/// Broad categories for MCP servers.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum ServerCategory {
    FileSystem,
    Database,
    Cloud,
    DevTools,
    Communication,
    Search,
    Custom,
}

impl ServerCategory {
    /// Display label for the category.
    pub fn label(&self) -> &'static str {
        match self {
            Self::FileSystem => "File System",
            Self::Database => "Database",
            Self::Cloud => "Cloud",
            Self::DevTools => "Dev Tools",
            Self::Communication => "Communication",
            Self::Search => "Search",
            Self::Custom => "Custom",
        }
    }
}

/// Return the built-in registry of well-known MCP servers.
pub fn get_official_servers() -> Vec<OfficialRegistryEntry> {
    vec![
        OfficialRegistryEntry {
            name: "filesystem".to_string(),
            description: "Read, write, and manage files on the local filesystem".to_string(),
            package: "@modelcontextprotocol/server-filesystem".to_string(),
            transport: "stdio".to_string(),
            homepage: Some("https://github.com/modelcontextprotocol/servers".to_string()),
            category: ServerCategory::FileSystem,
        },
        OfficialRegistryEntry {
            name: "postgres".to_string(),
            description: "Query and manage PostgreSQL databases".to_string(),
            package: "@modelcontextprotocol/server-postgres".to_string(),
            transport: "stdio".to_string(),
            homepage: Some("https://github.com/modelcontextprotocol/servers".to_string()),
            category: ServerCategory::Database,
        },
        OfficialRegistryEntry {
            name: "github".to_string(),
            description: "Interact with GitHub repositories, issues, and PRs".to_string(),
            package: "@modelcontextprotocol/server-github".to_string(),
            transport: "stdio".to_string(),
            homepage: Some("https://github.com/modelcontextprotocol/servers".to_string()),
            category: ServerCategory::DevTools,
        },
        OfficialRegistryEntry {
            name: "slack".to_string(),
            description: "Send and receive Slack messages".to_string(),
            package: "@modelcontextprotocol/server-slack".to_string(),
            transport: "stdio".to_string(),
            homepage: Some("https://github.com/modelcontextprotocol/servers".to_string()),
            category: ServerCategory::Communication,
        },
        OfficialRegistryEntry {
            name: "brave-search".to_string(),
            description: "Search the web using Brave Search API".to_string(),
            package: "@modelcontextprotocol/server-brave-search".to_string(),
            transport: "stdio".to_string(),
            homepage: Some("https://github.com/modelcontextprotocol/servers".to_string()),
            category: ServerCategory::Search,
        },
        OfficialRegistryEntry {
            name: "memory".to_string(),
            description: "Persistent memory storage using a knowledge graph".to_string(),
            package: "@modelcontextprotocol/server-memory".to_string(),
            transport: "stdio".to_string(),
            homepage: Some("https://github.com/modelcontextprotocol/servers".to_string()),
            category: ServerCategory::DevTools,
        },
        OfficialRegistryEntry {
            name: "puppeteer".to_string(),
            description: "Browser automation for web scraping and testing".to_string(),
            package: "@modelcontextprotocol/server-puppeteer".to_string(),
            transport: "stdio".to_string(),
            homepage: Some("https://github.com/modelcontextprotocol/servers".to_string()),
            category: ServerCategory::DevTools,
        },
    ]
}

/// Search the official registry by name or description.
pub fn search_registry(query: &str) -> Vec<OfficialRegistryEntry> {
    let query_lower = query.to_lowercase();
    get_official_servers()
        .into_iter()
        .filter(|entry| {
            entry.name.to_lowercase().contains(&query_lower)
                || entry.description.to_lowercase().contains(&query_lower)
        })
        .collect()
}

/// Look up a single entry by exact name.
pub fn find_by_name(name: &str) -> Option<OfficialRegistryEntry> {
    let name_lower = name.to_lowercase();
    get_official_servers()
        .into_iter()
        .find(|entry| entry.name.to_lowercase() == name_lower)
}

/// List all entries in a given category.
pub fn list_by_category(category: &ServerCategory) -> Vec<OfficialRegistryEntry> {
    get_official_servers()
        .into_iter()
        .filter(|entry| &entry.category == category)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_get_official_servers_not_empty() {
        let servers = get_official_servers();
        assert!(!servers.is_empty());
        assert!(servers.len() >= 7);
    }

    #[test]
    fn test_search_by_name() {
        let results = search_registry("filesystem");
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].name, "filesystem");
    }

    #[test]
    fn test_search_by_description() {
        let results = search_registry("PostgreSQL");
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].name, "postgres");
    }

    #[test]
    fn test_search_case_insensitive() {
        let results = search_registry("GITHUB");
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].name, "github");
    }

    #[test]
    fn test_search_no_results() {
        let results = search_registry("nonexistent_server_xyz");
        assert!(results.is_empty());
    }

    #[test]
    fn test_find_by_name_found() {
        let entry = find_by_name("slack");
        assert!(entry.is_some());
        assert_eq!(entry.unwrap().category, ServerCategory::Communication);
    }

    #[test]
    fn test_find_by_name_not_found() {
        assert!(find_by_name("nonexistent").is_none());
    }

    #[test]
    fn test_list_by_category() {
        let dev_tools = list_by_category(&ServerCategory::DevTools);
        assert!(dev_tools.len() >= 3);
        for entry in &dev_tools {
            assert_eq!(entry.category, ServerCategory::DevTools);
        }
    }

    #[test]
    fn test_server_category_label() {
        assert_eq!(ServerCategory::FileSystem.label(), "File System");
        assert_eq!(ServerCategory::Database.label(), "Database");
        assert_eq!(ServerCategory::Custom.label(), "Custom");
    }

    #[test]
    fn test_all_servers_have_transport() {
        for server in get_official_servers() {
            assert!(
                server.transport == "stdio" || server.transport == "sse",
                "Unexpected transport: {}",
                server.transport
            );
        }
    }

    #[test]
    fn test_all_servers_have_homepage() {
        for server in get_official_servers() {
            assert!(server.homepage.is_some());
        }
    }

    #[test]
    fn test_registry_entry_serialization() {
        let entry = &get_official_servers()[0];
        let json = serde_json::to_string(entry).unwrap();
        assert!(json.contains(&entry.name));
        let deserialized: OfficialRegistryEntry = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized.name, entry.name);
    }
}
