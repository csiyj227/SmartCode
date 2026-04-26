//! Dependency resolution
//!
//! Resolves transitive plugin dependencies, detects circular dependencies,
//! and validates cross-marketplace constraints.

use std::collections::{HashMap, HashSet, VecDeque};
use anyhow::Result;

/// Resolves plugin dependencies using a directed graph model.
pub struct DependencyResolver {
    /// Plugin name -> list of dependency names.
    plugins: HashMap<String, Vec<String>>,
}

impl DependencyResolver {
    /// Create a new empty resolver.
    pub fn new() -> Self {
        Self {
            plugins: HashMap::new(),
        }
    }

    /// Register a plugin and its dependencies.
    pub fn add_plugin(&mut self, name: &str, deps: Vec<String>) {
        self.plugins.insert(name.to_string(), deps);
    }

    /// Remove a plugin from the resolver.
    pub fn remove_plugin(&mut self, name: &str) {
        self.plugins.remove(name);
    }

    /// Compute transitive closure of dependencies for a root plugin.
    ///
    /// Returns an ordered list where dependencies appear before their dependents
    /// (topological order). The root plugin itself is included at the end.
    pub fn resolve(&self, root: &str) -> Result<Vec<String>> {
        if !self.plugins.contains_key(root) {
            anyhow::bail!("Plugin '{}' not found in dependency graph", root);
        }

        // First check for cycles
        if let Some(cycle) = self.detect_cycles() {
            anyhow::bail!("Circular dependency detected: {}", cycle.join(" -> "));
        }

        // BFS to collect all transitive dependencies
        let mut visited = HashSet::new();
        let mut queue = VecDeque::new();
        let mut order = Vec::new();

        queue.push_back(root.to_string());
        visited.insert(root.to_string());

        while let Some(current) = queue.pop_front() {
            if let Some(deps) = self.plugins.get(&current) {
                for dep in deps {
                    if !visited.contains(dep) {
                        visited.insert(dep.clone());
                        queue.push_back(dep.clone());
                    }
                }
            }
            order.push(current);
        }

        // Reverse so that dependencies come before dependents (topological-ish)
        // Use a proper topological sort via DFS post-order
        let mut result = Vec::new();
        let mut visited_topo = HashSet::new();
        self.topo_visit(root, &mut visited_topo, &mut result);

        Ok(result)
    }

    /// DFS post-order visit for topological sorting.
    fn topo_visit(&self, node: &str, visited: &mut HashSet<String>, result: &mut Vec<String>) {
        if visited.contains(node) {
            return;
        }
        visited.insert(node.to_string());

        if let Some(deps) = self.plugins.get(node) {
            for dep in deps {
                self.topo_visit(dep, visited, result);
            }
        }

        result.push(node.to_string());
    }

    /// Detect circular dependencies using DFS with three-color marking.
    ///
    /// Returns `Some(cycle_path)` if a cycle is found, `None` otherwise.
    pub fn detect_cycles(&self) -> Option<Vec<String>> {
        // 0 = white (unvisited), 1 = gray (in progress), 2 = black (done)
        let mut color: HashMap<&str, u8> = HashMap::new();
        let mut parent: HashMap<&str, &str> = HashMap::new();

        for name in self.plugins.keys() {
            color.insert(name.as_str(), 0);
        }

        for name in self.plugins.keys() {
            if color.get(name.as_str()) == Some(&0) {
                if let Some(cycle) = self.dfs_cycle(name.as_str(), &mut color, &mut parent) {
                    return Some(cycle);
                }
            }
        }

        None
    }

    /// DFS helper for cycle detection.
    fn dfs_cycle<'a>(
        &'a self,
        node: &'a str,
        color: &mut HashMap<&'a str, u8>,
        parent: &mut HashMap<&'a str, &'a str>,
    ) -> Option<Vec<String>> {
        color.insert(node, 1); // gray

        if let Some(deps) = self.plugins.get(node) {
            for dep in deps {
                let dep_str = dep.as_str();
                match color.get(dep_str) {
                    Some(&0) | None => {
                        // If the dep is not in our graph, skip (unresolvable, but not a cycle)
                        if self.plugins.contains_key(dep_str) {
                            parent.insert(dep_str, node);
                            if let Some(cycle) = self.dfs_cycle(dep_str, color, parent) {
                                return Some(cycle);
                            }
                        }
                    }
                    Some(&1) => {
                        // Back edge found -- cycle
                        let mut cycle = vec![dep.clone()];
                        let mut current = node;
                        while current != dep_str {
                            cycle.push(current.to_string());
                            current = parent.get(current).copied().unwrap_or(dep_str);
                        }
                        cycle.push(dep.clone());
                        cycle.reverse();
                        return Some(cycle);
                    }
                    _ => {} // black, already processed
                }
            }
        }

        color.insert(node, 2); // black
        None
    }

    /// Validate that all dependencies in a resolved closure come from allowed marketplaces.
    pub fn validate_cross_marketplace(
        &self,
        closure: &[String],
        allowed_marketplaces: &[String],
    ) -> Result<()> {
        // For each plugin in the closure, check if it contains a marketplace qualifier
        // Format: "name@marketplace"
        for plugin in closure {
            if let Some(idx) = plugin.find('@') {
                let marketplace = &plugin[idx + 1..];
                if !allowed_marketplaces.iter().any(|m| m == marketplace) {
                    anyhow::bail!(
                        "Plugin '{}' comes from marketplace '{}' which is not in the allowed list",
                        plugin,
                        marketplace
                    );
                }
            }
        }
        Ok(())
    }

    /// Return the number of registered plugins.
    pub fn plugin_count(&self) -> usize {
        self.plugins.len()
    }

    /// Check if a plugin is registered.
    pub fn has_plugin(&self, name: &str) -> bool {
        self.plugins.contains_key(name)
    }
}

impl Default for DependencyResolver {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_resolver() {
        let resolver = DependencyResolver::new();
        assert_eq!(resolver.plugin_count(), 0);
    }

    #[test]
    fn test_add_and_has_plugin() {
        let mut resolver = DependencyResolver::new();
        resolver.add_plugin("a", vec![]);
        assert!(resolver.has_plugin("a"));
        assert!(!resolver.has_plugin("b"));
    }

    #[test]
    fn test_resolve_no_deps() {
        let mut resolver = DependencyResolver::new();
        resolver.add_plugin("root", vec![]);
        let result = resolver.resolve("root").unwrap();
        assert_eq!(result, vec!["root"]);
    }

    #[test]
    fn test_resolve_linear_deps() {
        let mut resolver = DependencyResolver::new();
        resolver.add_plugin("a", vec!["b".to_string()]);
        resolver.add_plugin("b", vec!["c".to_string()]);
        resolver.add_plugin("c", vec![]);

        let result = resolver.resolve("a").unwrap();
        // c before b before a
        assert_eq!(result, vec!["c", "b", "a"]);
    }

    #[test]
    fn test_resolve_diamond_deps() {
        let mut resolver = DependencyResolver::new();
        resolver.add_plugin("a", vec!["b".to_string(), "c".to_string()]);
        resolver.add_plugin("b", vec!["d".to_string()]);
        resolver.add_plugin("c", vec!["d".to_string()]);
        resolver.add_plugin("d", vec![]);

        let result = resolver.resolve("a").unwrap();
        // d must come before b and c, a must be last
        assert_eq!(*result.last().unwrap(), "a");
        let d_pos = result.iter().position(|x| x == "d").unwrap();
        let b_pos = result.iter().position(|x| x == "b").unwrap();
        let c_pos = result.iter().position(|x| x == "c").unwrap();
        assert!(d_pos < b_pos);
        assert!(d_pos < c_pos);
    }

    #[test]
    fn test_resolve_unknown_plugin() {
        let resolver = DependencyResolver::new();
        assert!(resolver.resolve("nonexistent").is_err());
    }

    #[test]
    fn test_detect_no_cycles() {
        let mut resolver = DependencyResolver::new();
        resolver.add_plugin("a", vec!["b".to_string()]);
        resolver.add_plugin("b", vec![]);
        assert!(resolver.detect_cycles().is_none());
    }

    #[test]
    fn test_detect_simple_cycle() {
        let mut resolver = DependencyResolver::new();
        resolver.add_plugin("a", vec!["b".to_string()]);
        resolver.add_plugin("b", vec!["a".to_string()]);
        let cycle = resolver.detect_cycles();
        assert!(cycle.is_some());
    }

    #[test]
    fn test_detect_three_way_cycle() {
        let mut resolver = DependencyResolver::new();
        resolver.add_plugin("a", vec!["b".to_string()]);
        resolver.add_plugin("b", vec!["c".to_string()]);
        resolver.add_plugin("c", vec!["a".to_string()]);
        let cycle = resolver.detect_cycles();
        assert!(cycle.is_some());
    }

    #[test]
    fn test_resolve_with_cycle_fails() {
        let mut resolver = DependencyResolver::new();
        resolver.add_plugin("a", vec!["b".to_string()]);
        resolver.add_plugin("b", vec!["a".to_string()]);
        assert!(resolver.resolve("a").is_err());
    }

    #[test]
    fn test_validate_cross_marketplace_ok() {
        let resolver = DependencyResolver::new();
        let closure = vec![
            "plugin-a@official".to_string(),
            "plugin-b@official".to_string(),
        ];
        let allowed = vec!["official".to_string()];
        assert!(resolver.validate_cross_marketplace(&closure, &allowed).is_ok());
    }

    #[test]
    fn test_validate_cross_marketplace_denied() {
        let resolver = DependencyResolver::new();
        let closure = vec![
            "plugin-a@official".to_string(),
            "plugin-b@untrusted".to_string(),
        ];
        let allowed = vec!["official".to_string()];
        assert!(resolver.validate_cross_marketplace(&closure, &allowed).is_err());
    }

    #[test]
    fn test_validate_cross_marketplace_no_qualifier() {
        let resolver = DependencyResolver::new();
        let closure = vec!["plugin-a".to_string()];
        let allowed = vec!["official".to_string()];
        // No marketplace qualifier -- should pass
        assert!(resolver.validate_cross_marketplace(&closure, &allowed).is_ok());
    }

    #[test]
    fn test_remove_plugin() {
        let mut resolver = DependencyResolver::new();
        resolver.add_plugin("a", vec![]);
        assert!(resolver.has_plugin("a"));
        resolver.remove_plugin("a");
        assert!(!resolver.has_plugin("a"));
    }
}
