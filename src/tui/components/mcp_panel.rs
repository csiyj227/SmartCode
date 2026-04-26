//! MCP Server management panel for TUI
//!
//! Displays a list of configured MCP servers with their status,
//! supports keyboard navigation, and emits actions for server management.

use crossterm::event::{KeyCode, KeyEvent};

/// Display state for a single MCP server.
#[derive(Debug, Clone)]
pub struct McpServerDisplay {
    /// Server name / identifier.
    pub name: String,
    /// Current status: "Connected", "Disconnected", "Disabled", "Error".
    pub status: String,
    /// Transport type: "stdio", "sse", "http".
    pub transport: String,
    /// Number of tools exposed by the server.
    pub tool_count: usize,
    /// Number of resources exposed by the server.
    pub resource_count: usize,
}

impl McpServerDisplay {
    /// Render a single-line summary for the server list.
    pub fn render_line(&self, selected: bool) -> String {
        let indicator = if selected { "> " } else { "  " };
        let status_icon = match self.status.as_str() {
            "Connected" => "[+]",
            "Disconnected" => "[-]",
            "Disabled" => "[x]",
            "Error" => "[!]",
            _ => "[ ]",
        };
        format!(
            "{}{} {:<20} {:<14} {:<8} tools: {}, resources: {}",
            indicator,
            status_icon,
            self.name,
            self.status,
            self.transport,
            self.tool_count,
            self.resource_count,
        )
    }

    /// Render a detailed multi-line view.
    pub fn render_detail(&self) -> String {
        let lines = vec![
            format!("Server: {}", self.name),
            format!("  Status:     {}", self.status),
            format!("  Transport:  {}", self.transport),
            format!("  Tools:      {}", self.tool_count),
            format!("  Resources:  {}", self.resource_count),
            String::new(),
            "Actions:".to_string(),
            "  [r] Reconnect  [e] Enable/Disable  [d] Remove  [Esc] Back".to_string(),
        ];
        lines.join("\n")
    }
}

/// Actions emitted by the MCP panel in response to user input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpAction {
    /// User selected a server (pressed Enter).
    Select(String),
    /// User wants to add a new server.
    Add,
    /// User wants to remove a server.
    Remove(String),
    /// User wants to reconnect a server.
    Reconnect(String),
    /// User wants to enable a server.
    Enable(String),
    /// User wants to disable a server.
    Disable(String),
    /// User wants to view server details.
    ViewDetail(String),
    /// User wants to go back / close the panel.
    Back,
}

/// MCP server management panel.
///
/// Maintains a list of servers, tracks selection, and supports
/// toggling between list and detail views.
pub struct McpPanel {
    servers: Vec<McpServerDisplay>,
    selected_index: usize,
    detail_view: bool,
}

impl McpPanel {
    /// Create a new empty panel.
    pub fn new() -> Self {
        Self {
            servers: Vec::new(),
            selected_index: 0,
            detail_view: false,
        }
    }

    /// Replace the server list (e.g. after a refresh).
    pub fn update_servers(&mut self, servers: Vec<McpServerDisplay>) {
        self.servers = servers;
        // Clamp selection
        if self.selected_index >= self.servers.len() && !self.servers.is_empty() {
            self.selected_index = self.servers.len() - 1;
        }
    }

    /// Get the currently selected server, if any.
    pub fn selected_server(&self) -> Option<&McpServerDisplay> {
        self.servers.get(self.selected_index)
    }

    /// Whether the panel is showing a detail view.
    pub fn is_detail_view(&self) -> bool {
        self.detail_view
    }

    /// Number of servers.
    pub fn server_count(&self) -> usize {
        self.servers.len()
    }

    /// Render the panel content as a string.
    pub fn render(&self) -> String {
        if self.detail_view {
            if let Some(server) = self.selected_server() {
                return server.render_detail();
            }
        }

        self.render_list()
    }

    /// Render the list view.
    fn render_list(&self) -> String {
        let mut lines = vec![
            "MCP Servers".to_string(),
            "=".repeat(60),
            String::new(),
        ];

        if self.servers.is_empty() {
            lines.push("  No MCP servers configured.".to_string());
            lines.push(String::new());
            lines.push("  Press [a] to add a server.".to_string());
        } else {
            lines.push(format!(
                "  {:<4} {:<20} {:<14} {:<8} {}",
                "", "NAME", "STATUS", "TYPE", "DETAILS"
            ));
            lines.push(format!("  {}", "-".repeat(56)));

            for (i, server) in self.servers.iter().enumerate() {
                lines.push(server.render_line(i == self.selected_index));
            }
        }

        lines.push(String::new());
        lines.push(
            "  [j/Down] Next  [k/Up] Prev  [Enter] Details  [a] Add  [d] Remove  [Esc] Close"
                .to_string(),
        );

        lines.join("\n")
    }

    /// Handle a key event and return an optional action.
    pub fn handle_input(&mut self, key: KeyEvent) -> Option<McpAction> {
        if self.detail_view {
            return self.handle_detail_input(key);
        }
        self.handle_list_input(key)
    }

    /// Handle input in list view.
    fn handle_list_input(&mut self, key: KeyEvent) -> Option<McpAction> {
        match key.code {
            KeyCode::Down | KeyCode::Char('j') => {
                if !self.servers.is_empty() {
                    self.selected_index = (self.selected_index + 1) % self.servers.len();
                }
                None
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if !self.servers.is_empty() {
                    self.selected_index = if self.selected_index == 0 {
                        self.servers.len() - 1
                    } else {
                        self.selected_index - 1
                    };
                }
                None
            }
            KeyCode::Enter => {
                if let Some(server) = self.selected_server() {
                    let name = server.name.clone();
                    self.detail_view = true;
                    Some(McpAction::ViewDetail(name))
                } else {
                    None
                }
            }
            KeyCode::Char('a') => Some(McpAction::Add),
            KeyCode::Char('d') => {
                self.selected_server()
                    .map(|s| McpAction::Remove(s.name.clone()))
            }
            KeyCode::Char('r') => {
                self.selected_server()
                    .map(|s| McpAction::Reconnect(s.name.clone()))
            }
            KeyCode::Esc => Some(McpAction::Back),
            _ => None,
        }
    }

    /// Handle input in detail view.
    fn handle_detail_input(&mut self, key: KeyEvent) -> Option<McpAction> {
        let server_name = self
            .selected_server()
            .map(|s| s.name.clone())
            .unwrap_or_default();

        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => {
                self.detail_view = false;
                Some(McpAction::Back)
            }
            KeyCode::Char('r') => Some(McpAction::Reconnect(server_name)),
            KeyCode::Char('e') => {
                if let Some(server) = self.selected_server() {
                    if server.status == "Disabled" {
                        Some(McpAction::Enable(server_name))
                    } else {
                        Some(McpAction::Disable(server_name))
                    }
                } else {
                    None
                }
            }
            KeyCode::Char('d') => Some(McpAction::Remove(server_name)),
            _ => None,
        }
    }
}

impl Default for McpPanel {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    fn make_key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn sample_servers() -> Vec<McpServerDisplay> {
        vec![
            McpServerDisplay {
                name: "filesystem".to_string(),
                status: "Connected".to_string(),
                transport: "stdio".to_string(),
                tool_count: 5,
                resource_count: 2,
            },
            McpServerDisplay {
                name: "postgres".to_string(),
                status: "Disconnected".to_string(),
                transport: "stdio".to_string(),
                tool_count: 0,
                resource_count: 0,
            },
            McpServerDisplay {
                name: "github".to_string(),
                status: "Disabled".to_string(),
                transport: "stdio".to_string(),
                tool_count: 8,
                resource_count: 3,
            },
        ]
    }

    #[test]
    fn test_new_panel() {
        let panel = McpPanel::new();
        assert_eq!(panel.server_count(), 0);
        assert!(!panel.is_detail_view());
    }

    #[test]
    fn test_update_servers() {
        let mut panel = McpPanel::new();
        panel.update_servers(sample_servers());
        assert_eq!(panel.server_count(), 3);
        assert_eq!(panel.selected_server().unwrap().name, "filesystem");
    }

    #[test]
    fn test_update_servers_clamps_selection() {
        let mut panel = McpPanel::new();
        panel.update_servers(sample_servers());
        panel.selected_index = 2;
        panel.update_servers(vec![sample_servers()[0].clone()]);
        assert_eq!(panel.selected_index, 0);
    }

    #[test]
    fn test_navigate_down() {
        let mut panel = McpPanel::new();
        panel.update_servers(sample_servers());
        assert_eq!(panel.selected_index, 0);
        panel.handle_input(make_key(KeyCode::Down));
        assert_eq!(panel.selected_index, 1);
        panel.handle_input(make_key(KeyCode::Char('j')));
        assert_eq!(panel.selected_index, 2);
        // Wraps around
        panel.handle_input(make_key(KeyCode::Down));
        assert_eq!(panel.selected_index, 0);
    }

    #[test]
    fn test_navigate_up() {
        let mut panel = McpPanel::new();
        panel.update_servers(sample_servers());
        // Wraps to end
        panel.handle_input(make_key(KeyCode::Up));
        assert_eq!(panel.selected_index, 2);
        panel.handle_input(make_key(KeyCode::Char('k')));
        assert_eq!(panel.selected_index, 1);
    }

    #[test]
    fn test_enter_detail_view() {
        let mut panel = McpPanel::new();
        panel.update_servers(sample_servers());
        let action = panel.handle_input(make_key(KeyCode::Enter));
        assert_eq!(action, Some(McpAction::ViewDetail("filesystem".to_string())));
        assert!(panel.is_detail_view());
    }

    #[test]
    fn test_escape_from_detail() {
        let mut panel = McpPanel::new();
        panel.update_servers(sample_servers());
        panel.handle_input(make_key(KeyCode::Enter)); // enter detail
        assert!(panel.is_detail_view());
        let action = panel.handle_input(make_key(KeyCode::Esc));
        assert_eq!(action, Some(McpAction::Back));
        assert!(!panel.is_detail_view());
    }

    #[test]
    fn test_add_action() {
        let mut panel = McpPanel::new();
        panel.update_servers(sample_servers());
        let action = panel.handle_input(make_key(KeyCode::Char('a')));
        assert_eq!(action, Some(McpAction::Add));
    }

    #[test]
    fn test_remove_action() {
        let mut panel = McpPanel::new();
        panel.update_servers(sample_servers());
        let action = panel.handle_input(make_key(KeyCode::Char('d')));
        assert_eq!(action, Some(McpAction::Remove("filesystem".to_string())));
    }

    #[test]
    fn test_reconnect_action() {
        let mut panel = McpPanel::new();
        panel.update_servers(sample_servers());
        let action = panel.handle_input(make_key(KeyCode::Char('r')));
        assert_eq!(action, Some(McpAction::Reconnect("filesystem".to_string())));
    }

    #[test]
    fn test_escape_list_view() {
        let mut panel = McpPanel::new();
        let action = panel.handle_input(make_key(KeyCode::Esc));
        assert_eq!(action, Some(McpAction::Back));
    }

    #[test]
    fn test_detail_enable_disable_toggle() {
        let mut panel = McpPanel::new();
        panel.update_servers(sample_servers());
        // Navigate to "github" which is Disabled
        panel.handle_input(make_key(KeyCode::Down));
        panel.handle_input(make_key(KeyCode::Down));
        panel.handle_input(make_key(KeyCode::Enter)); // enter detail
        let action = panel.handle_input(make_key(KeyCode::Char('e')));
        assert_eq!(action, Some(McpAction::Enable("github".to_string())));
    }

    #[test]
    fn test_detail_disable_connected() {
        let mut panel = McpPanel::new();
        panel.update_servers(sample_servers());
        // "filesystem" is Connected
        panel.handle_input(make_key(KeyCode::Enter));
        let action = panel.handle_input(make_key(KeyCode::Char('e')));
        assert_eq!(action, Some(McpAction::Disable("filesystem".to_string())));
    }

    #[test]
    fn test_render_list_empty() {
        let panel = McpPanel::new();
        let output = panel.render();
        assert!(output.contains("No MCP servers configured"));
        assert!(output.contains("[a] to add"));
    }

    #[test]
    fn test_render_list_with_servers() {
        let mut panel = McpPanel::new();
        panel.update_servers(sample_servers());
        let output = panel.render();
        assert!(output.contains("filesystem"));
        assert!(output.contains("postgres"));
        assert!(output.contains("github"));
        assert!(output.contains("> ")); // selection indicator
    }

    #[test]
    fn test_render_detail_view() {
        let mut panel = McpPanel::new();
        panel.update_servers(sample_servers());
        panel.handle_input(make_key(KeyCode::Enter));
        let output = panel.render();
        assert!(output.contains("Server: filesystem"));
        assert!(output.contains("Status:"));
        assert!(output.contains("Actions:"));
    }

    #[test]
    fn test_server_display_render_line() {
        let server = McpServerDisplay {
            name: "test".to_string(),
            status: "Connected".to_string(),
            transport: "stdio".to_string(),
            tool_count: 3,
            resource_count: 1,
        };
        let line = server.render_line(true);
        assert!(line.starts_with("> "));
        assert!(line.contains("[+]"));
        assert!(line.contains("test"));

        let unselected = server.render_line(false);
        assert!(unselected.starts_with("  "));
    }

    #[test]
    fn test_empty_list_navigation_no_panic() {
        let mut panel = McpPanel::new();
        panel.handle_input(make_key(KeyCode::Down));
        panel.handle_input(make_key(KeyCode::Up));
        panel.handle_input(make_key(KeyCode::Enter));
        // Should not panic
    }

    #[test]
    fn test_default_impl() {
        let panel = McpPanel::default();
        assert_eq!(panel.server_count(), 0);
    }
}
