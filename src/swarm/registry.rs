//! Swarm 团队注册表
//!
//! 管理团队生命周期：创建/读取/写入 TeamFile、
//! 邮箱读写、权限目录管理、teammates 内存状态追踪。
//!
//! 对标 CC 文件:
//! - `utils/swarm/teamHelpers.ts`
//! - `utils/teammateMailbox.ts`
//! - `utils/swarm/backends/registry.ts`

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::types::*;

/// 团队目录根路径（~/.smartcode/teams/）
fn teams_dir() -> PathBuf {
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    home.join(".smartcode").join("teams")
}

/// 获取团队目录路径
pub fn get_team_dir(team_name: &str) -> PathBuf {
    teams_dir().join(sanitize_name(team_name))
}

/// 获取团队配置文件路径
pub fn get_team_file_path(team_name: &str) -> PathBuf {
    get_team_dir(team_name).join("config.json")
}

/// 获取邮箱目录路径
pub fn get_inboxes_dir(team_name: &str) -> PathBuf {
    get_team_dir(team_name).join("inboxes")
}

/// 获取某个 agent 的收件箱路径
pub fn get_inbox_path(agent_name: &str, team_name: &str) -> PathBuf {
    get_inboxes_dir(team_name).join(format!("{}.json", sanitize_name(agent_name)))
}

/// 获取权限请求目录
pub fn get_permissions_pending_dir(team_name: &str) -> PathBuf {
    get_team_dir(team_name).join("permissions").join("pending")
}

/// 获取权限响应目录
pub fn get_permissions_resolved_dir(team_name: &str) -> PathBuf {
    get_team_dir(team_name).join("permissions").join("resolved")
}

// ============================================================================
// TeamFile 读写
// ============================================================================

/// 同步读取团队配置文件
pub fn read_team_file(team_name: &str) -> Option<TeamFile> {
    let path = get_team_file_path(team_name);
    let content = std::fs::read_to_string(&path).ok()?;
    serde_json::from_str(&content).ok()
}

/// 异步读取团队配置文件
pub async fn read_team_file_async(team_name: &str) -> Option<TeamFile> {
    let path = get_team_file_path(team_name);
    let content = tokio::fs::read_to_string(&path).await.ok()?;
    serde_json::from_str(&content).ok()
}

/// 同步写入团队配置文件
pub fn write_team_file(team_name: &str, team_file: &TeamFile) -> std::io::Result<()> {
    let dir = get_team_dir(team_name);
    std::fs::create_dir_all(&dir)?;
    let json = serde_json::to_string_pretty(team_file)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    std::fs::write(get_team_file_path(team_name), json)
}

/// 异步写入团队配置文件
pub async fn write_team_file_async(team_name: &str, team_file: &TeamFile) -> std::io::Result<()> {
    let dir = get_team_dir(team_name);
    tokio::fs::create_dir_all(&dir).await?;
    let json = serde_json::to_string_pretty(team_file)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    tokio::fs::write(get_team_file_path(team_name), json).await
}

// ============================================================================
// 邮箱读写（文件锁保护的 JSON 消息列表）
// ============================================================================

/// 确保邮箱目录存在
pub async fn ensure_inbox_dir(team_name: &str) -> std::io::Result<()> {
    tokio::fs::create_dir_all(get_inboxes_dir(team_name)).await
}

/// 读取邮箱中的全部消息
pub async fn read_mailbox(agent_name: &str, team_name: &str) -> Vec<TeammateMessage> {
    let path = get_inbox_path(agent_name, team_name);
    match tokio::fs::read_to_string(&path).await {
        Ok(content) => serde_json::from_str(&content).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

/// 读取邮箱中未读消息
pub async fn read_unread_messages(agent_name: &str, team_name: &str) -> Vec<TeammateMessage> {
    read_mailbox(agent_name, team_name)
        .await
        .into_iter()
        .filter(|m| !m.read)
        .collect()
}

/// 写入消息到某个 agent 的邮箱（追加到 JSON 数组末尾）
///
/// 使用文件锁防止多 agent 并发写入冲突。
pub async fn write_to_mailbox(
    recipient_name: &str,
    message: TeammateMessage,
    team_name: &str,
) -> std::io::Result<()> {
    ensure_inbox_dir(team_name).await?;
    let path = get_inbox_path(recipient_name, team_name);

    // 简单的文件锁：使用 .lock 文件
    let lock_path = path.with_extension("json.lock");
    let _lock = FileLock::acquire(&lock_path).await?;

    // 读取现有消息
    let mut messages: Vec<TeammateMessage> = match tokio::fs::read_to_string(&path).await {
        Ok(content) => serde_json::from_str(&content).unwrap_or_default(),
        Err(_) => Vec::new(),
    };

    messages.push(message);

    let json = serde_json::to_string_pretty(&messages)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    tokio::fs::write(&path, json).await
}

/// 标记指定索引的消息为已读
pub async fn mark_message_as_read(
    agent_name: &str,
    team_name: &str,
    index: usize,
) -> std::io::Result<()> {
    let path = get_inbox_path(agent_name, team_name);
    let lock_path = path.with_extension("json.lock");
    let _lock = FileLock::acquire(&lock_path).await?;

    let content = tokio::fs::read_to_string(&path).await?;
    let mut messages: Vec<TeammateMessage> = serde_json::from_str(&content).unwrap_or_default();

    if let Some(msg) = messages.get_mut(index) {
        msg.read = true;
    }

    let json = serde_json::to_string_pretty(&messages)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    tokio::fs::write(&path, json).await
}

/// 标记所有消息为已读
pub async fn mark_all_as_read(agent_name: &str, team_name: &str) -> std::io::Result<()> {
    let path = get_inbox_path(agent_name, team_name);
    let lock_path = path.with_extension("json.lock");
    let _lock = FileLock::acquire(&lock_path).await?;

    let content = match tokio::fs::read_to_string(&path).await {
        Ok(c) => c,
        Err(_) => return Ok(()),
    };
    let mut messages: Vec<TeammateMessage> = serde_json::from_str(&content).unwrap_or_default();

    for msg in &mut messages {
        msg.read = true;
    }

    let json = serde_json::to_string_pretty(&messages)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    tokio::fs::write(&path, json).await
}

/// 清空邮箱
pub async fn clear_mailbox(agent_name: &str, team_name: &str) -> std::io::Result<()> {
    let path = get_inbox_path(agent_name, team_name);
    if path.exists() {
        tokio::fs::remove_file(&path).await?;
    }
    Ok(())
}

// ============================================================================
// 权限同步（pending / resolved 目录）
// ============================================================================

/// 确保权限目录存在
pub async fn ensure_permissions_dirs(team_name: &str) -> std::io::Result<()> {
    tokio::fs::create_dir_all(get_permissions_pending_dir(team_name)).await?;
    tokio::fs::create_dir_all(get_permissions_resolved_dir(team_name)).await
}

/// 写入权限请求到 pending 目录
pub async fn write_permission_request(
    team_name: &str,
    request: &SwarmPermissionRequest,
) -> std::io::Result<()> {
    ensure_permissions_dirs(team_name).await?;
    let path = get_permissions_pending_dir(team_name).join(format!("{}.json", request.id));
    let json = serde_json::to_string_pretty(request)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    tokio::fs::write(&path, json).await
}

/// 读取所有待处理权限请求
pub async fn read_pending_permissions(team_name: &str) -> Vec<SwarmPermissionRequest> {
    let dir = get_permissions_pending_dir(team_name);
    let mut requests = Vec::new();

    let mut entries = match tokio::fs::read_dir(&dir).await {
        Ok(e) => e,
        Err(_) => return requests,
    };

    while let Ok(Some(entry)) = entries.next_entry().await {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("json") {
            if let Ok(content) = tokio::fs::read_to_string(&path).await {
                if let Ok(req) = serde_json::from_str::<SwarmPermissionRequest>(&content) {
                    requests.push(req);
                }
            }
        }
    }

    requests
}

/// 解决权限请求：移动到 resolved 目录
pub async fn resolve_permission_request(
    team_name: &str,
    request_id: &str,
    approved: bool,
    feedback: Option<&str>,
) -> std::io::Result<()> {
    let pending_path = get_permissions_pending_dir(team_name).join(format!("{}.json", request_id));
    let resolved_path =
        get_permissions_resolved_dir(team_name).join(format!("{}.json", request_id));

    // 读取、更新、写入 resolved
    if let Ok(content) = tokio::fs::read_to_string(&pending_path).await {
        if let Ok(mut req) = serde_json::from_str::<SwarmPermissionRequest>(&content) {
            req.status = if approved {
                PermissionRequestStatus::Approved
            } else {
                PermissionRequestStatus::Rejected
            };
            req.resolved_at = Some(now_millis());
            req.feedback = feedback.map(|s| s.to_string());

            let json = serde_json::to_string_pretty(&req)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
            tokio::fs::write(&resolved_path, json).await?;
        }
    }

    // 删除 pending
    let _ = tokio::fs::remove_file(&pending_path).await;
    Ok(())
}

/// 检查权限请求的响应（teammate 轮询调用）
pub async fn check_permission_resolved(
    team_name: &str,
    request_id: &str,
) -> Option<SwarmPermissionRequest> {
    let path = get_permissions_resolved_dir(team_name).join(format!("{}.json", request_id));
    let content = tokio::fs::read_to_string(&path).await.ok()?;
    serde_json::from_str(&content).ok()
}

// ============================================================================
// TeammateRegistry — 内存中的 teammates 状态管理
// ============================================================================

/// 团队注册表：管理内存中的 teammate 状态
///
/// 对标 CC 的 AppState.teamContext + backends/registry.ts
#[derive(Debug, Default)]
pub struct TeammateRegistry {
    /// 当前团队上下文
    pub context: SwarmContext,
    /// 会话中创建的团队（用于退出时清理）
    session_created_teams: Vec<String>,
}

impl TeammateRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// 创建新团队
    pub fn create_team(
        &mut self,
        team_name: &str,
        lead_agent_id: &str,
        team_file_path: &Path,
    ) {
        self.context = SwarmContext {
            team_name: Some(team_name.to_string()),
            team_file_path: Some(team_file_path.to_owned()),
            lead_agent_id: Some(lead_agent_id.to_string()),
            self_agent_id: Some(lead_agent_id.to_string()),
            self_agent_name: Some(TEAM_LEAD_NAME.to_string()),
            is_leader: true,
            self_agent_color: None,
            teammates: HashMap::new(),
        };
        self.session_created_teams.push(team_name.to_string());
    }

    /// 注册 teammate（在 spawn 之后调用）
    pub fn register_teammate(&mut self, agent_id: &str, state: TeammateState) {
        self.context.teammates.insert(agent_id.to_string(), state);
    }

    /// 注销 teammate
    pub fn unregister_teammate(&mut self, agent_id: &str) -> Option<TeammateState> {
        self.context.teammates.remove(agent_id)
    }

    /// 获取 teammate 状态
    pub fn get_teammate(&self, agent_id: &str) -> Option<&TeammateState> {
        self.context.teammates.get(agent_id)
    }

    /// 获取所有 teammate ID 列表
    pub fn teammate_ids(&self) -> Vec<String> {
        self.context.teammates.keys().cloned().collect()
    }

    /// 当前 teammate 数量
    pub fn teammate_count(&self) -> usize {
        self.context.teammates.len()
    }

    /// 是否已达到最大 teammate 数
    pub fn is_full(&self) -> bool {
        self.context.teammates.len() >= MAX_TEAMMATES
    }

    /// 是否在某个团队中
    pub fn is_in_team(&self) -> bool {
        self.context.team_name.is_some()
    }

    /// 获取当前团队名
    pub fn team_name(&self) -> Option<&str> {
        self.context.team_name.as_deref()
    }

    /// 是否是 leader
    pub fn is_leader(&self) -> bool {
        self.context.is_leader
    }

    /// 分配颜色给新 teammate（循环使用预定义颜色）
    pub fn assign_color(&self) -> String {
        let index = self.context.teammates.len() % TEAMMATE_COLORS.len();
        TEAMMATE_COLORS[index].to_string()
    }

    /// 生成唯一 teammate 名称（如果重名则加数字后缀）
    pub fn generate_unique_name(&self, base_name: &str) -> String {
        let existing: std::collections::HashSet<String> = self
            .context
            .teammates
            .values()
            .map(|t| t.name.to_lowercase())
            .collect();

        if !existing.contains(&base_name.to_lowercase()) {
            return base_name.to_string();
        }

        let mut suffix = 2;
        loop {
            let candidate = format!("{}-{}", base_name, suffix);
            if !existing.contains(&candidate.to_lowercase()) {
                return candidate;
            }
            suffix += 1;
        }
    }

    /// 获取会话创建的团队列表（用于退出时清理）
    pub fn session_created_teams(&self) -> &[String] {
        &self.session_created_teams
    }

    /// 记录团队创建（用于退出清理）
    pub fn register_team_for_cleanup(&mut self, team_name: &str) {
        if !self.session_created_teams.contains(&team_name.to_string()) {
            self.session_created_teams.push(team_name.to_string());
        }
    }

    /// 取消清理记录
    pub fn unregister_team_for_cleanup(&mut self, team_name: &str) {
        self.session_created_teams.retain(|t| t != team_name);
    }

    /// 清理所有会话创建的团队目录
    pub async fn cleanup_session_teams(&self) -> std::io::Result<()> {
        for team_name in &self.session_created_teams {
            let team_dir = get_team_dir(team_name);
            if team_dir.exists() {
                let _ = tokio::fs::remove_dir_all(&team_dir).await;
            }
        }
        Ok(())
    }

    /// 重置（清空所有状态）
    pub fn reset(&mut self) {
        self.context = SwarmContext::default();
        // 不清除 session_created_teams — 那是用于退出清理的
    }
}

// ============================================================================
// 空闲通知
// ============================================================================

/// 创建空闲通知消息
pub fn create_idle_notification(
    reason: IdleReason,
    summary: Option<&str>,
    task_id: Option<&str>,
    status: Option<&str>,
    failure_reason: Option<&str>,
) -> TeammateMessage {
    let notification = IdleNotification {
        idle_reason: reason,
        summary: summary.map(|s| s.to_string()),
        completed_task_id: task_id.map(|s| s.to_string()),
        completed_status: status.map(|s| s.to_string()),
        failure_reason: failure_reason.map(|s| s.to_string()),
    };

    let text = serde_json::to_string(&serde_json::json!({
        "type": "idle_notification",
        "data": notification,
    }))
    .unwrap_or_default();

    TeammateMessage {
        from: String::new(), // 由调用者设置
        text,
        timestamp: now_millis(),
        color: None,
        summary: Some("idle notification".to_string()),
        read: false,
    }
}

/// 检查消息是否是空闲通知
pub fn is_idle_notification(message: &TeammateMessage) -> bool {
    message.text.contains("\"type\":\"idle_notification\"")
        || message.text.contains("\"type\": \"idle_notification\"")
}

/// 检查消息是否是关闭请求
pub fn is_shutdown_request(message: &TeammateMessage) -> bool {
    message.text.contains("\"type\":\"shutdown_request\"")
        || message.text.contains("\"type\": \"shutdown_request\"")
}

// ============================================================================
// 团队目录清理
// ============================================================================

/// 清理团队目录（删除 config.json、inboxes/、permissions/ 等）
pub async fn cleanup_team_directories(team_name: &str) -> std::io::Result<()> {
    let team_dir = get_team_dir(team_name);
    if team_dir.exists() {
        tokio::fs::remove_dir_all(&team_dir).await?;
    }
    Ok(())
}

// ============================================================================
// 简易文件锁
// ============================================================================

/// 简易异步文件锁（基于 .lock 文件的排他锁）
struct FileLock {
    path: PathBuf,
}

impl FileLock {
    /// 尝试获取锁，最多重试 10 次，间隔指数退避
    async fn acquire(path: &Path) -> std::io::Result<Self> {
        let mut retries = 0;
        let max_retries = 10;
        let mut delay_ms = 5u64;

        loop {
            match tokio::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
                .await
            {
                Ok(_) => {
                    return Ok(FileLock {
                        path: path.to_owned(),
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    retries += 1;
                    if retries >= max_retries {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::WouldBlock,
                            format!("Failed to acquire file lock after {} retries: {:?}", max_retries, path),
                        ));
                    }
                    tokio::time::sleep(tokio::time::Duration::from_millis(delay_ms)).await;
                    delay_ms = (delay_ms * 2).min(100);
                }
                Err(e) => return Err(e),
            }
        }
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

// ============================================================================
// 格式化辅助
// ============================================================================

/// 格式化消息列表为可读文本（用于注入到 agent 上下文）
pub fn format_teammate_messages(messages: &[TeammateMessage]) -> String {
    messages
        .iter()
        .map(|m| {
            let color_tag = m.color.as_deref().unwrap_or("default");
            format!("[{}][{}] {}", m.from, color_tag, m.text)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_path_helpers() {
        let team_dir = get_team_dir("My Team");
        assert!(team_dir.ends_with("my-team"));

        let inbox = get_inbox_path("researcher", "test-team");
        assert!(inbox.ends_with("researcher.json"));
        assert!(inbox.to_str().unwrap().contains("inboxes"));

        let pending = get_permissions_pending_dir("t1");
        assert!(pending.to_str().unwrap().contains("permissions/pending")
            || pending.to_str().unwrap().contains("permissions\\pending"));
    }

    #[test]
    fn test_registry_basic() {
        let mut reg = TeammateRegistry::new();
        assert!(!reg.is_in_team());
        assert!(!reg.is_leader());
        assert_eq!(reg.teammate_count(), 0);

        let path = PathBuf::from("/tmp/config.json");
        reg.create_team("test-team", "team-lead@test-team", &path);
        assert!(reg.is_in_team());
        assert!(reg.is_leader());
        assert_eq!(reg.team_name(), Some("test-team"));

        let state = TeammateState {
            name: "researcher".to_string(),
            agent_type: None,
            color: Some("blue".to_string()),
            pane_id: None,
            cwd: "/tmp".to_string(),
            worktree_path: None,
            spawned_at: now_millis(),
            backend_type: BackendType::InProcess,
        };
        reg.register_teammate("researcher@test-team", state);
        assert_eq!(reg.teammate_count(), 1);
        assert!(reg.get_teammate("researcher@test-team").is_some());

        reg.unregister_teammate("researcher@test-team");
        assert_eq!(reg.teammate_count(), 0);
    }

    #[test]
    fn test_unique_name_generation() {
        let mut reg = TeammateRegistry::new();
        assert_eq!(reg.generate_unique_name("tester"), "tester");

        let state = TeammateState {
            name: "tester".to_string(),
            agent_type: None,
            color: None,
            pane_id: None,
            cwd: "/tmp".to_string(),
            worktree_path: None,
            spawned_at: 0,
            backend_type: BackendType::InProcess,
        };
        reg.register_teammate("tester@team", state);
        assert_eq!(reg.generate_unique_name("tester"), "tester-2");
    }

    #[test]
    fn test_color_assignment() {
        let reg = TeammateRegistry::new();
        assert_eq!(reg.assign_color(), TEAMMATE_COLORS[0]);
    }

    #[test]
    fn test_is_full() {
        let mut reg = TeammateRegistry::new();
        for i in 0..MAX_TEAMMATES {
            let state = TeammateState {
                name: format!("t{}", i),
                agent_type: None,
                color: None,
                pane_id: None,
                cwd: "/tmp".to_string(),
                worktree_path: None,
                spawned_at: 0,
                backend_type: BackendType::InProcess,
            };
            reg.register_teammate(&format!("t{}@team", i), state);
        }
        assert!(reg.is_full());
    }

    #[test]
    fn test_session_cleanup_tracking() {
        let mut reg = TeammateRegistry::new();
        reg.register_team_for_cleanup("team-a");
        reg.register_team_for_cleanup("team-b");
        assert_eq!(reg.session_created_teams().len(), 2);

        reg.unregister_team_for_cleanup("team-a");
        assert_eq!(reg.session_created_teams().len(), 1);
    }

    #[test]
    fn test_idle_notification() {
        let msg = create_idle_notification(
            IdleReason::Available,
            Some("done with task"),
            Some("task-1"),
            Some("completed"),
            None,
        );
        assert!(is_idle_notification(&msg));
        assert!(!is_shutdown_request(&msg));
    }

    #[test]
    fn test_format_messages() {
        let messages = vec![
            TeammateMessage {
                from: "alice".to_string(),
                text: "hello".to_string(),
                timestamp: 0,
                color: Some("blue".to_string()),
                summary: None,
                read: false,
            },
            TeammateMessage {
                from: "bob".to_string(),
                text: "world".to_string(),
                timestamp: 0,
                color: None,
                summary: None,
                read: false,
            },
        ];
        let formatted = format_teammate_messages(&messages);
        assert!(formatted.contains("[alice][blue] hello"));
        assert!(formatted.contains("[bob][default] world"));
    }

    #[tokio::test]
    async fn test_mailbox_roundtrip() {
        // 使用临时目录避免污染用户环境
        let tmp = tempfile::tempdir().unwrap();
        let team_name = "test-mailbox";
        let team_dir = tmp.path().join(team_name).join("inboxes");
        std::fs::create_dir_all(&team_dir).unwrap();

        // 注意：此测试使用全局 teams_dir()，仅验证序列化逻辑
        let msg = TeammateMessage {
            from: "leader".to_string(),
            text: "do task A".to_string(),
            timestamp: now_millis(),
            color: Some("green".to_string()),
            summary: Some("task assignment".to_string()),
            read: false,
        };

        let json = serde_json::to_string_pretty(&vec![&msg]).unwrap();
        let parsed: Vec<TeammateMessage> = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].from, "leader");
        assert!(!parsed[0].read);
    }
}
