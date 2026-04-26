//! `/agents` command -- list and manage sub-agents
//!
//! Shows available agents, running agents with status, cancellation,
//! and agent tree visualization.

use async_trait::async_trait;
use super::types::*;

/// Agent status
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentStatus {
    /// Agent is currently running
    Running,
    /// Agent completed successfully
    Completed,
    /// Agent was cancelled
    Cancelled,
    /// Agent encountered an error
    Failed,
    /// Agent is idle / waiting
    Idle,
}

impl std::fmt::Display for AgentStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AgentStatus::Running => write!(f, "running"),
            AgentStatus::Completed => write!(f, "completed"),
            AgentStatus::Cancelled => write!(f, "cancelled"),
            AgentStatus::Failed => write!(f, "failed"),
            AgentStatus::Idle => write!(f, "idle"),
        }
    }
}

/// Information about a running or recent agent
#[derive(Debug, Clone)]
pub struct AgentInfo {
    /// Unique agent ID
    pub id: String,
    /// Agent type/role
    pub role: String,
    /// Current task description
    pub task: String,
    /// Current status
    pub status: AgentStatus,
    /// Parent agent ID (None for root)
    pub parent_id: Option<String>,
    /// Elapsed time in seconds
    pub elapsed_secs: u64,
}

impl AgentInfo {
    /// Create a new agent info entry
    pub fn new(
        id: &str,
        role: &str,
        task: &str,
        status: AgentStatus,
        parent_id: Option<&str>,
        elapsed_secs: u64,
    ) -> Self {
        Self {
            id: id.to_string(),
            role: role.to_string(),
            task: task.to_string(),
            status,
            parent_id: parent_id.map(|s| s.to_string()),
            elapsed_secs,
        }
    }

    /// Format for single-line display
    pub fn format_line(&self) -> String {
        let status_icon = match self.status {
            AgentStatus::Running => ">",
            AgentStatus::Completed => "+",
            AgentStatus::Cancelled => "x",
            AgentStatus::Failed => "!",
            AgentStatus::Idle => "-",
        };
        format!(
            "  [{}] {} ({}) - {} [{}s]",
            status_icon, self.id, self.role, self.task, self.elapsed_secs
        )
    }
}

/// Agent tree node for visualization
#[derive(Debug)]
struct AgentTreeNode {
    agent: AgentInfo,
    children: Vec<AgentTreeNode>,
}

impl AgentTreeNode {
    fn new(agent: AgentInfo) -> Self {
        Self {
            agent,
            children: Vec::new(),
        }
    }

    /// Render this node and its children as a tree
    fn render(&self, prefix: &str, is_last: bool) -> Vec<String> {
        let connector = if prefix.is_empty() {
            "".to_string()
        } else if is_last {
            format!("{}+-- ", prefix)
        } else {
            format!("{}|-- ", prefix)
        };

        let status_icon = match self.agent.status {
            AgentStatus::Running => ">",
            AgentStatus::Completed => "+",
            AgentStatus::Cancelled => "x",
            AgentStatus::Failed => "!",
            AgentStatus::Idle => "-",
        };

        let mut lines = vec![format!(
            "{}[{}] {} ({}) - {}",
            connector, status_icon, self.agent.id, self.agent.role, self.agent.task
        )];

        let child_prefix = if prefix.is_empty() {
            "".to_string()
        } else if is_last {
            format!("{}    ", prefix)
        } else {
            format!("{}|   ", prefix)
        };

        for (i, child) in self.children.iter().enumerate() {
            let is_last_child = i == self.children.len() - 1;
            let child_lines = child.render(&child_prefix, is_last_child);
            lines.extend(child_lines);
        }

        lines
    }
}

/// Build a tree from a flat list of agents
fn build_agent_tree(agents: &[AgentInfo]) -> Vec<AgentTreeNode> {
    // Find root agents (no parent)
    let mut roots: Vec<AgentTreeNode> = Vec::new();

    for agent in agents {
        if agent.parent_id.is_none() {
            let mut node = AgentTreeNode::new(agent.clone());
            attach_children(&mut node, agents);
            roots.push(node);
        }
    }

    roots
}

/// Recursively attach children to a tree node
fn attach_children(node: &mut AgentTreeNode, agents: &[AgentInfo]) {
    for agent in agents {
        if agent.parent_id.as_deref() == Some(&node.agent.id) {
            let mut child = AgentTreeNode::new(agent.clone());
            attach_children(&mut child, agents);
            node.children.push(child);
        }
    }
}

/// Render agent tree as a string
fn render_agent_tree(agents: &[AgentInfo]) -> String {
    let roots = build_agent_tree(agents);
    if roots.is_empty() {
        return "  (no agents running)".to_string();
    }
    let mut lines = Vec::new();
    for (i, root) in roots.iter().enumerate() {
        let is_last = i == roots.len() - 1;
        lines.extend(root.render("  ", is_last));
    }
    lines.join("\n")
}

/// Available agent definitions
const AVAILABLE_AGENTS: &[(&str, &str)] = &[
    ("coder", "Code writing and modification"),
    ("reviewer", "Code review and analysis"),
    ("architect", "Architecture design and planning"),
    ("debugger", "Debugging and error analysis"),
    ("tester", "Test writing and execution"),
];

/// Agents listing command
pub struct AgentsCommand;

impl AgentsCommand {
    /// Return command metadata
    pub fn meta() -> CommandMeta {
        CommandMeta {
            name: "agents",
            aliases: &[],
            description: "List and manage sub-agents",
            usage: "/agents [list|status|cancel <id>|tree]",
            command_type: CommandType::Local,
            hidden: false,
        }
    }

    /// Get simulated running agents for display
    fn get_running_agents() -> Vec<AgentInfo> {
        // In production, this would query the actual agent runtime.
        // Return empty to represent no active agents.
        Vec::new()
    }

    /// Format the available agents list
    fn format_available() -> String {
        let mut lines = vec!["Available agents:".to_string()];
        for (name, desc) in AVAILABLE_AGENTS {
            lines.push(format!("  - {:12} -- {}", name, desc));
        }
        lines.push(String::new());
        lines.push("Agents are selected automatically based on the task.".to_string());
        lines.join("\n")
    }

    /// Format running agents status
    fn format_status(agents: &[AgentInfo]) -> String {
        if agents.is_empty() {
            return "No agents currently running.".to_string();
        }
        let mut lines = vec![format!("Running agents ({}):", agents.len())];
        for agent in agents {
            lines.push(agent.format_line());
        }
        lines.push(String::new());
        lines.push("Use /agents cancel <id> to cancel a specific agent.".to_string());
        lines.join("\n")
    }

    /// Cancel a specific agent by ID
    fn cancel_agent(id: &str, agents: &[AgentInfo]) -> Result<String, String> {
        if id.is_empty() {
            return Err("Please specify an agent ID: /agents cancel <id>".to_string());
        }
        let found = agents.iter().any(|a| a.id == id && a.status == AgentStatus::Running);
        if found {
            Ok(format!("Agent '{}' cancellation requested.", id))
        } else {
            Err(format!(
                "No running agent with ID '{}'. Use /agents status to see active agents.",
                id
            ))
        }
    }
}

#[async_trait]
impl CommandHandler for AgentsCommand {
    async fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult, String> {
        let parts: Vec<&str> = args.trim().splitn(2, char::is_whitespace).collect();
        let subcmd = parts.first().map(|s| s.trim()).unwrap_or("");
        let sub_args = parts.get(1).map(|s| s.trim()).unwrap_or("");

        match subcmd {
            "" | "list" => Ok(CommandResult::Message(Self::format_available())),
            "status" => {
                let agents = Self::get_running_agents();
                Ok(CommandResult::Message(Self::format_status(&agents)))
            }
            "cancel" => {
                let agents = Self::get_running_agents();
                match Self::cancel_agent(sub_args, &agents) {
                    Ok(msg) => Ok(CommandResult::Message(msg)),
                    Err(e) => Err(e),
                }
            }
            "tree" => {
                let agents = Self::get_running_agents();
                let mut lines = vec!["Agent Tree:".to_string()];
                lines.push(render_agent_tree(&agents));
                Ok(CommandResult::Message(lines.join("\n")))
            }
            _ => Err(format!(
                "Unknown subcommand: {}. Available: list, status, cancel <id>, tree",
                subcmd
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_meta() {
        let meta = AgentsCommand::meta();
        assert_eq!(meta.name, "agents");
        assert_eq!(meta.command_type, CommandType::Local);
    }

    #[test]
    fn test_agent_status_display() {
        assert_eq!(format!("{}", AgentStatus::Running), "running");
        assert_eq!(format!("{}", AgentStatus::Completed), "completed");
        assert_eq!(format!("{}", AgentStatus::Cancelled), "cancelled");
        assert_eq!(format!("{}", AgentStatus::Failed), "failed");
        assert_eq!(format!("{}", AgentStatus::Idle), "idle");
    }

    #[test]
    fn test_agent_info_format_line() {
        let agent = AgentInfo::new("a1", "coder", "Write tests", AgentStatus::Running, None, 42);
        let line = agent.format_line();
        assert!(line.contains("[>]"));
        assert!(line.contains("a1"));
        assert!(line.contains("coder"));
        assert!(line.contains("42s"));
    }

    #[test]
    fn test_agent_info_completed() {
        let agent = AgentInfo::new("a2", "reviewer", "Done", AgentStatus::Completed, Some("a1"), 10);
        let line = agent.format_line();
        assert!(line.contains("[+]"));
        assert!(agent.parent_id.as_deref() == Some("a1"));
    }

    #[test]
    fn test_format_available() {
        let output = AgentsCommand::format_available();
        assert!(output.contains("coder"));
        assert!(output.contains("reviewer"));
        assert!(output.contains("architect"));
        assert!(output.contains("debugger"));
        assert!(output.contains("tester"));
    }

    #[test]
    fn test_format_status_empty() {
        let output = AgentsCommand::format_status(&[]);
        assert!(output.contains("No agents currently running"));
    }

    #[test]
    fn test_format_status_with_agents() {
        let agents = vec![
            AgentInfo::new("a1", "coder", "Implement feature", AgentStatus::Running, None, 30),
        ];
        let output = AgentsCommand::format_status(&agents);
        assert!(output.contains("Running agents (1)"));
        assert!(output.contains("a1"));
    }

    #[test]
    fn test_cancel_agent_empty_id() {
        let result = AgentsCommand::cancel_agent("", &[]);
        assert!(result.is_err());
    }

    #[test]
    fn test_cancel_agent_not_found() {
        let agents = vec![
            AgentInfo::new("a1", "coder", "task", AgentStatus::Completed, None, 10),
        ];
        let result = AgentsCommand::cancel_agent("a1", &agents);
        // a1 is Completed, not Running, so cancel should fail
        assert!(result.is_err());
    }

    #[test]
    fn test_cancel_agent_success() {
        let agents = vec![
            AgentInfo::new("a1", "coder", "task", AgentStatus::Running, None, 10),
        ];
        let result = AgentsCommand::cancel_agent("a1", &agents);
        assert!(result.is_ok());
        assert!(result.unwrap().contains("cancellation requested"));
    }

    #[test]
    fn test_build_agent_tree_empty() {
        let tree = build_agent_tree(&[]);
        assert!(tree.is_empty());
    }

    #[test]
    fn test_build_agent_tree_with_hierarchy() {
        let agents = vec![
            AgentInfo::new("root", "coder", "Main task", AgentStatus::Running, None, 60),
            AgentInfo::new("child1", "tester", "Write tests", AgentStatus::Running, Some("root"), 30),
            AgentInfo::new("child2", "reviewer", "Review", AgentStatus::Completed, Some("root"), 10),
        ];
        let tree = build_agent_tree(&agents);
        assert_eq!(tree.len(), 1);
        assert_eq!(tree[0].children.len(), 2);
    }

    #[test]
    fn test_render_agent_tree_empty() {
        let output = render_agent_tree(&[]);
        assert!(output.contains("no agents running"));
    }

    #[test]
    fn test_render_agent_tree_hierarchy() {
        let agents = vec![
            AgentInfo::new("root", "coder", "Main", AgentStatus::Running, None, 60),
            AgentInfo::new("c1", "tester", "Test", AgentStatus::Running, Some("root"), 20),
        ];
        let output = render_agent_tree(&agents);
        assert!(output.contains("root"));
        assert!(output.contains("c1"));
    }

    #[tokio::test]
    async fn test_execute_list() {
        let cmd = AgentsCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("coder")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_status() {
        let cmd = AgentsCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("status", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("No agents")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_tree() {
        let cmd = AgentsCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("tree", &mut ctx).await.unwrap();
        match result {
            CommandResult::Message(msg) => assert!(msg.contains("Agent Tree")),
            _ => panic!("Expected Message"),
        }
    }

    #[tokio::test]
    async fn test_execute_unknown_subcmd() {
        let cmd = AgentsCommand;
        let mut ctx = CommandContext::new("/tmp".into(), "m".into(), "p".into());
        let result = cmd.execute("frobnicate", &mut ctx).await;
        assert!(result.is_err());
    }
}
