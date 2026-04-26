use std::collections::HashMap;

/// Provides shell command completion suggestions.
pub struct ShellCompletion {
    commands: HashMap<String, Vec<String>>,
}

impl ShellCompletion {
    /// Create a new completion provider with built-in command knowledge.
    pub fn new() -> Self {
        let mut commands = HashMap::new();

        // Git completions
        commands.insert(
            "git".to_string(),
            vec![
                "add", "commit", "push", "pull", "fetch", "checkout", "branch", "merge",
                "rebase", "stash", "status", "diff", "log", "reset", "tag", "remote", "clone",
                "init",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
        );

        // Cargo completions
        commands.insert(
            "cargo".to_string(),
            vec![
                "build", "test", "run", "check", "clippy", "fmt", "doc", "bench", "clean",
                "update", "publish", "install",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
        );

        // NPM completions
        commands.insert(
            "npm".to_string(),
            vec![
                "install", "run", "test", "start", "build", "publish", "init", "outdated",
                "update", "audit", "ci",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
        );

        // Docker completions
        commands.insert(
            "docker".to_string(),
            vec![
                "build", "run", "ps", "images", "pull", "push", "exec", "stop", "rm", "rmi",
                "compose", "logs",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
        );

        Self { commands }
    }

    /// Get completion suggestions for a partial command.
    pub fn complete(&self, partial: &str) -> Vec<String> {
        let parts: Vec<&str> = partial.split_whitespace().collect();
        match parts.len() {
            0 => vec![],
            1 => {
                // Complete command name
                let mut results: Vec<String> = self
                    .commands
                    .keys()
                    .filter(|k| k.starts_with(parts[0]))
                    .cloned()
                    .collect();
                results.sort();
                results
            }
            2 => {
                // Complete subcommand
                if let Some(subs) = self.commands.get(parts[0]) {
                    let mut results: Vec<String> = subs
                        .iter()
                        .filter(|s| s.starts_with(parts[1]))
                        .cloned()
                        .collect();
                    results.sort();
                    results
                } else {
                    vec![]
                }
            }
            _ => vec![],
        }
    }

    /// Add a custom command with its subcommands.
    pub fn add_command(&mut self, name: &str, subcommands: Vec<String>) {
        self.commands.insert(name.to_string(), subcommands);
    }
}

impl Default for ShellCompletion {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_complete_command_name() {
        let sc = ShellCompletion::new();
        let results = sc.complete("gi");
        assert!(results.contains(&"git".to_string()));
    }

    #[test]
    fn test_complete_subcommand() {
        let sc = ShellCompletion::new();
        let results = sc.complete("git co");
        assert!(results.contains(&"commit".to_string()));
    }

    #[test]
    fn test_complete_cargo() {
        let sc = ShellCompletion::new();
        let results = sc.complete("cargo t");
        assert!(results.contains(&"test".to_string()));
    }

    #[test]
    fn test_complete_empty() {
        let sc = ShellCompletion::new();
        let results = sc.complete("");
        assert!(results.is_empty());
    }

    #[test]
    fn test_complete_unknown_command() {
        let sc = ShellCompletion::new();
        let results = sc.complete("zzz sub");
        assert!(results.is_empty());
    }

    #[test]
    fn test_complete_too_many_parts() {
        let sc = ShellCompletion::new();
        let results = sc.complete("git commit -m hello");
        assert!(results.is_empty());
    }

    #[test]
    fn test_add_command() {
        let mut sc = ShellCompletion::new();
        sc.add_command("kubectl", vec!["get".to_string(), "apply".to_string()]);
        let results = sc.complete("kubectl g");
        assert!(results.contains(&"get".to_string()));
    }
}
