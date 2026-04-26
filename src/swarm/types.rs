//! Swarm 多 Agent 协作类型定义
//!
//! 复刻 SmartCode 的 Agent Swarm 系统：
//! Leader Agent 分配任务给多个 Teammate Agent 并行执行。

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

/// Swarm 后端类型
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BackendType {
    /// tmux 分屏模式
    Tmux,
    /// iTerm2 分屏模式
    Iterm2,
    /// 进程内模式（tokio task 并发）
    InProcess,
}

impl std::fmt::Display for BackendType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BackendType::Tmux => write!(f, "tmux"),
            BackendType::Iterm2 => write!(f, "iterm2"),
            BackendType::InProcess => write!(f, "in-process"),
        }
    }
}

/// Teammate 权限模式
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum TeammatePermissionMode {
    #[default]
    Default,
    Plan,
    Auto,
    Manual,
}

/// Teammate 身份信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeammateIdentity {
    /// 名称（如 "researcher"）
    pub name: String,
    /// 所属团队名
    pub team_name: String,
    /// 分配的颜色
    pub color: Option<String>,
    /// 是否要求计划模式
    pub plan_mode_required: bool,
    /// Leader 的 session ID
    pub parent_session_id: Option<String>,
}

/// Teammate 启动配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeammateSpawnConfig {
    /// 身份信息
    #[serde(flatten)]
    pub identity: TeammateIdentity,
    /// 初始提示词/任务
    pub prompt: String,
    /// 工作目录
    pub cwd: String,
    /// 使用的模型
    pub model: Option<String>,
    /// Agent 类型
    pub agent_type: Option<String>,
    /// 系统提示词覆盖
    pub system_prompt: Option<String>,
    /// Worktree 路径（隔离模式）
    pub worktree_path: Option<String>,
}

/// Teammate 启动结果
#[derive(Debug, Clone)]
pub struct TeammateSpawnResult {
    /// 是否成功
    pub success: bool,
    /// Agent ID（格式："name@team-name"）
    pub agent_id: String,
    /// Pane ID（tmux/iTerm2 模式）
    pub pane_id: Option<String>,
    /// Task ID（in-process 模式）
    pub task_id: Option<String>,
    /// 错误信息
    pub error: Option<String>,
}

/// 邮箱消息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeammateMessage {
    /// 发送者
    pub from: String,
    /// 消息文本
    pub text: String,
    /// 时间戳
    pub timestamp: u64,
    /// 发送者颜色
    pub color: Option<String>,
    /// 摘要（5-10 词）
    pub summary: Option<String>,
    /// 是否已读
    #[serde(default)]
    pub read: bool,
}

/// 空闲通知原因
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IdleReason {
    /// 可用，等待新任务
    Available,
    /// 被中断
    Interrupted,
    /// 执行失败
    Failed,
}

/// 空闲通知
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IdleNotification {
    pub idle_reason: IdleReason,
    pub summary: Option<String>,
    pub completed_task_id: Option<String>,
    pub completed_status: Option<String>,
    pub failure_reason: Option<String>,
}

/// 关闭请求
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShutdownRequest {
    #[serde(rename = "type")]
    pub request_type: String,
    pub request_id: String,
    pub from: String,
    pub reason: Option<String>,
}

/// 团队成员信息（持久化到 config.json）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamMember {
    /// Agent ID（"name@team-name"）
    pub agent_id: String,
    /// 名称
    pub name: String,
    /// Agent 类型
    pub agent_type: Option<String>,
    /// 模型
    pub model: Option<String>,
    /// 初始提示词
    pub prompt: Option<String>,
    /// 颜色
    pub color: Option<String>,
    /// 是否要求计划模式
    #[serde(default)]
    pub plan_mode_required: bool,
    /// 加入时间
    pub joined_at: u64,
    /// Pane ID（tmux/iTerm2）
    #[serde(default)]
    pub tmux_pane_id: String,
    /// 工作目录
    pub cwd: String,
    /// Worktree 路径
    pub worktree_path: Option<String>,
    /// Session ID
    pub session_id: Option<String>,
    /// 订阅的消息类型
    #[serde(default)]
    pub subscriptions: Vec<String>,
    /// 启动后端类型
    pub backend_type: Option<BackendType>,
    /// 是否活跃
    pub is_active: Option<bool>,
    /// 权限模式
    pub mode: Option<TeammatePermissionMode>,
}

/// 团队配置文件（~/.smartcode/teams/{team-name}/config.json）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamFile {
    /// 团队名称
    pub name: String,
    /// 描述
    pub description: Option<String>,
    /// 创建时间
    pub created_at: u64,
    /// Leader Agent ID
    pub lead_agent_id: String,
    /// Leader Session ID
    pub lead_session_id: Option<String>,
    /// 隐藏的 Pane ID 列表
    #[serde(default)]
    pub hidden_pane_ids: Vec<String>,
    /// 团队允许访问的路径
    #[serde(default)]
    pub team_allowed_paths: Vec<TeamAllowedPath>,
    /// 成员列表
    #[serde(default)]
    pub members: Vec<TeamMember>,
}

/// 团队允许的路径
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamAllowedPath {
    pub path: String,
    pub permissions: Vec<String>,
}

/// Swarm 权限请求
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwarmPermissionRequest {
    /// 请求 ID
    pub id: String,
    /// Worker ID（如 "researcher@my-team"）
    pub worker_id: String,
    /// Worker 名称
    pub worker_name: String,
    /// Worker 颜色
    pub worker_color: Option<String>,
    /// 团队名
    pub team_name: String,
    /// 工具名
    pub tool_name: String,
    /// Tool Use ID
    pub tool_use_id: String,
    /// 操作描述
    pub description: String,
    /// 工具输入
    pub input: serde_json::Value,
    /// 状态
    pub status: PermissionRequestStatus,
    /// 解决者
    pub resolved_by: Option<String>,
    /// 解决时间
    pub resolved_at: Option<u64>,
    /// 反馈/拒绝原因
    pub feedback: Option<String>,
    /// 更新后的输入
    pub updated_input: Option<serde_json::Value>,
    /// 创建时间
    pub created_at: u64,
}

/// 权限请求状态
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PermissionRequestStatus {
    Pending,
    Approved,
    Rejected,
}

/// Swarm 上下文（内存中的团队状态）
#[derive(Debug, Clone, Default)]
pub struct SwarmContext {
    /// 团队名
    pub team_name: Option<String>,
    /// 团队配置文件路径
    pub team_file_path: Option<PathBuf>,
    /// Leader Agent ID
    pub lead_agent_id: Option<String>,
    /// 自身 Agent ID
    pub self_agent_id: Option<String>,
    /// 自身名称
    pub self_agent_name: Option<String>,
    /// 是否是 Leader
    pub is_leader: bool,
    /// 自身颜色
    pub self_agent_color: Option<String>,
    /// Teammates 状态
    pub teammates: HashMap<String, TeammateState>,
}

/// 内存中的 Teammate 状态
#[derive(Debug, Clone)]
pub struct TeammateState {
    pub name: String,
    pub agent_type: Option<String>,
    pub color: Option<String>,
    pub pane_id: Option<String>,
    pub cwd: String,
    pub worktree_path: Option<String>,
    pub spawned_at: u64,
    pub backend_type: BackendType,
}

/// 颜色分配表（8 种预定义颜色循环使用）
pub const TEAMMATE_COLORS: &[&str] = &[
    "blue", "green", "yellow", "magenta", "cyan", "red", "white", "bright_blue",
];

/// Leader 名称常量
pub const TEAM_LEAD_NAME: &str = "team-lead";

/// Swarm tmux session 名称
pub const SWARM_SESSION_NAME: &str = "smartcode-swarm";

/// Swarm 窗口名称
pub const SWARM_VIEW_WINDOW_NAME: &str = "swarm-view";

/// 邮箱轮询间隔（毫秒）
pub const MAILBOX_POLL_INTERVAL_MS: u64 = 500;

/// Pane 初始化延迟（毫秒）
pub const PANE_SHELL_INIT_DELAY_MS: u64 = 200;

/// 最大 teammate 数量
pub const MAX_TEAMMATES: usize = 8;

impl TeamFile {
    /// 创建新的团队配置
    pub fn new(name: &str, lead_agent_id: &str, description: Option<&str>) -> Self {
        Self {
            name: name.to_string(),
            description: description.map(|s| s.to_string()),
            created_at: now_millis(),
            lead_agent_id: lead_agent_id.to_string(),
            lead_session_id: None,
            hidden_pane_ids: Vec::new(),
            team_allowed_paths: Vec::new(),
            members: Vec::new(),
        }
    }

    /// 添加成员
    pub fn add_member(&mut self, member: TeamMember) {
        self.members.push(member);
    }

    /// 根据 agent_id 移除成员
    pub fn remove_member(&mut self, agent_id: &str) -> bool {
        let before = self.members.len();
        self.members.retain(|m| m.agent_id != agent_id);
        self.members.len() < before
    }

    /// 根据名称查找成员
    pub fn find_member(&self, name: &str) -> Option<&TeamMember> {
        self.members.iter().find(|m| m.name == name)
    }

    /// 获取活跃成员列表
    pub fn active_members(&self) -> Vec<&TeamMember> {
        self.members.iter().filter(|m| m.is_active != Some(false)).collect()
    }

    /// 设置成员活跃状态
    pub fn set_member_active(&mut self, name: &str, active: bool) {
        if let Some(member) = self.members.iter_mut().find(|m| m.name == name) {
            member.is_active = Some(active);
        }
    }
}

impl TeammateSpawnResult {
    pub fn success(agent_id: String, pane_id: Option<String>, task_id: Option<String>) -> Self {
        Self { success: true, agent_id, pane_id, task_id, error: None }
    }

    pub fn failure(error: String) -> Self {
        Self { success: false, agent_id: String::new(), pane_id: None, task_id: None, error: Some(error) }
    }
}

/// 当前时间戳（毫秒）
pub fn now_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// 清理名称：只保留字母数字和连字符，转小写
pub fn sanitize_name(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

/// 生成 Agent ID
pub fn make_agent_id(name: &str, team_name: &str) -> String {
    format!("{}@{}", sanitize_name(name), sanitize_name(team_name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sanitize_name() {
        assert_eq!(sanitize_name("My Team"), "my-team");
        assert_eq!(sanitize_name("test_123"), "test-123");
        assert_eq!(sanitize_name("--hello--"), "hello");
    }

    #[test]
    fn test_make_agent_id() {
        assert_eq!(make_agent_id("researcher", "my-team"), "researcher@my-team");
        assert_eq!(make_agent_id("team-lead", "Project Alpha"), "team-lead@project-alpha");
    }

    #[test]
    fn test_team_file_new() {
        let tf = TeamFile::new("test-team", "team-lead@test-team", Some("A test team"));
        assert_eq!(tf.name, "test-team");
        assert_eq!(tf.lead_agent_id, "team-lead@test-team");
        assert_eq!(tf.description, Some("A test team".to_string()));
        assert!(tf.members.is_empty());
    }

    #[test]
    fn test_team_file_members() {
        let mut tf = TeamFile::new("test", "lead@test", None);
        let member = TeamMember {
            agent_id: "researcher@test".to_string(),
            name: "researcher".to_string(),
            agent_type: None,
            model: None,
            prompt: None,
            color: Some("blue".to_string()),
            plan_mode_required: false,
            joined_at: now_millis(),
            tmux_pane_id: String::new(),
            cwd: "/tmp".to_string(),
            worktree_path: None,
            session_id: None,
            subscriptions: Vec::new(),
            backend_type: Some(BackendType::InProcess),
            is_active: Some(true),
            mode: None,
        };
        tf.add_member(member);
        assert_eq!(tf.members.len(), 1);
        assert!(tf.find_member("researcher").is_some());
        assert_eq!(tf.active_members().len(), 1);

        tf.set_member_active("researcher", false);
        assert_eq!(tf.active_members().len(), 0);

        assert!(tf.remove_member("researcher@test"));
        assert!(tf.members.is_empty());
    }

    #[test]
    fn test_backend_type_display() {
        assert_eq!(BackendType::Tmux.to_string(), "tmux");
        assert_eq!(BackendType::InProcess.to_string(), "in-process");
    }

    #[test]
    fn test_teammate_spawn_result() {
        let ok = TeammateSpawnResult::success("r@t".into(), None, Some("task-1".into()));
        assert!(ok.success);
        assert_eq!(ok.agent_id, "r@t");

        let err = TeammateSpawnResult::failure("boom".into());
        assert!(!err.success);
        assert_eq!(err.error, Some("boom".into()));
    }

    #[test]
    fn test_serialization() {
        let tf = TeamFile::new("test", "lead@test", None);
        let json = serde_json::to_string(&tf).unwrap();
        let parsed: TeamFile = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.name, "test");
    }
}
