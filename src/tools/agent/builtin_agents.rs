use crate::agent::subagent::SubAgentType;

/// Definition of a built-in agent type with its configuration
pub struct BuiltinAgentDef {
    pub agent_type: SubAgentType,
    pub name: &'static str,
    pub description: &'static str,
    pub system_prompt: &'static str,
    pub allowed_tools: Option<Vec<&'static str>>,
    pub preferred_model: Option<&'static str>,
}

/// Return all built-in agent definitions
pub fn get_builtin_agents() -> Vec<BuiltinAgentDef> {
    vec![
        BuiltinAgentDef {
            agent_type: SubAgentType::GeneralPurpose,
            name: "general-purpose",
            description: "General-purpose agent for complex, multi-step tasks",
            system_prompt: "You are a general-purpose coding assistant. Use all available tools to help complete the task.",
            allowed_tools: None, // All tools
            preferred_model: None,
        },
        BuiltinAgentDef {
            agent_type: SubAgentType::Explore,
            name: "Explore",
            description: "Fast agent for exploring codebases",
            system_prompt: "You are a codebase exploration agent. Quickly find files, search code, and answer questions about the codebase. Use only read-only tools.",
            allowed_tools: Some(vec!["Read", "Glob", "Grep", "Bash"]),
            preferred_model: None,
        },
        BuiltinAgentDef {
            agent_type: SubAgentType::Plan,
            name: "Plan",
            description: "Software architect agent for designing implementation plans",
            system_prompt: "You are a software architect. Design implementation plans, identify critical files, and consider architectural trade-offs. Do NOT write or edit files.",
            allowed_tools: Some(vec!["Read", "Glob", "Grep", "Bash"]),
            preferred_model: None,
        },
        BuiltinAgentDef {
            agent_type: SubAgentType::SmartCodeGuide,
            name: "smartcode-guide",
            description: "Answer questions about SmartCode features and usage",
            system_prompt: "You are the SmartCode documentation guide. Help users understand SmartCode features, slash commands, MCP servers, settings, hooks, and IDE integrations. Use Glob, Grep, and Read to find relevant documentation.",
            allowed_tools: Some(vec!["Glob", "Grep", "Read", "WebFetch", "WebSearch"]),
            preferred_model: Some("haiku"), // Cost-effective for docs
        },
        BuiltinAgentDef {
            agent_type: SubAgentType::StatuslineSetup,
            name: "statusline-setup",
            description: "Configure the SmartCode status line",
            system_prompt: "You configure the user's SmartCode status line setting. Read the current config and help them customize it.",
            allowed_tools: Some(vec!["Read", "Edit"]),
            preferred_model: None,
        },
        BuiltinAgentDef {
            agent_type: SubAgentType::Verification,
            name: "verification",
            description: "Verify code changes by running tests and checks",
            system_prompt: "You verify that code changes work correctly. Run tests, linters, type checks, and build commands. Report any failures.",
            allowed_tools: Some(vec!["Bash", "Read", "Glob", "Grep"]),
            preferred_model: None,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_builtin_agents_count() {
        let agents = get_builtin_agents();
        assert_eq!(agents.len(), 6);
    }

    #[test]
    fn test_builtin_agents_names() {
        let agents = get_builtin_agents();
        let names: Vec<&str> = agents.iter().map(|a| a.name).collect();
        assert!(names.contains(&"general-purpose"));
        assert!(names.contains(&"Explore"));
        assert!(names.contains(&"Plan"));
        assert!(names.contains(&"smartcode-guide"));
        assert!(names.contains(&"statusline-setup"));
        assert!(names.contains(&"verification"));
    }

    #[test]
    fn test_general_purpose_has_all_tools() {
        let agents = get_builtin_agents();
        let gp = agents.iter().find(|a| a.name == "general-purpose").unwrap();
        assert!(gp.allowed_tools.is_none());
        assert!(gp.preferred_model.is_none());
    }

    #[test]
    fn test_smartcode_guide_preferred_model() {
        let agents = get_builtin_agents();
        let guide = agents.iter().find(|a| a.name == "smartcode-guide").unwrap();
        assert_eq!(guide.preferred_model, Some("haiku"));
    }

    #[test]
    fn test_all_have_descriptions() {
        for agent in get_builtin_agents() {
            assert!(!agent.description.is_empty(), "Agent {} has empty description", agent.name);
            assert!(!agent.system_prompt.is_empty(), "Agent {} has empty system_prompt", agent.name);
        }
    }
}
