//! 启动阶段的状态管理
//!
//! 负责创建初始应用状态、加载持久化数据和保存状态到磁盘。

use std::path::Path;

use crate::state::app_state::AppState;

use super::init::BootstrapConfig;

// ── State file name ──

/// 持久化状态文件名
const STATE_FILE: &str = "session_state.json";

// ── Public API ──

/// 根据启动配置创建初始应用状态
///
/// 设置默认 model、provider、cwd 等字段。
/// 后续步骤会用 settings 和环境信息覆盖部分字段。
pub fn create_initial_state(config: &BootstrapConfig) -> AppState {
    let cwd = std::env::current_dir()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();

    let mut state = AppState::new(
        String::from("smartcode-sonnet-4-20250514"), // default model
        String::from("anthropic"),                 // default provider
        cwd,
    );

    // Apply project_dir if available
    if let Some(project_dir) = &config.project_dir {
        state.cwd = project_dir.to_string_lossy().to_string();
    }

    state
}

/// 从持久化数据恢复会话状态
///
/// 尝试读取 `data_dir/session_state.json`，将其中保存的费用、
/// 使用量等累计数据合并到当前状态中。
///
/// 如果文件不存在或解析失败，静默跳过。
pub fn apply_saved_state(state: &mut AppState, data_dir: &Path) {
    let state_file = data_dir.join(STATE_FILE);

    if !state_file.exists() {
        tracing::debug!("No saved state file found at {}", state_file.display());
        return;
    }

    let content = match std::fs::read_to_string(&state_file) {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!("Failed to read saved state {}: {}", state_file.display(), e);
            return;
        }
    };

    let saved: SavedState = match serde_json::from_str(&content) {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!(
                "Failed to parse saved state {}: {}",
                state_file.display(),
                e
            );
            return;
        }
    };

    // Merge cumulative data from saved state
    if let Some(cost) = saved.total_cost_usd {
        state.total_cost_usd = cost;
    }
    if let Some(usage) = saved.model_usage {
        state.model_usage = usage;
    }
    if let Some(count) = saved.message_count {
        state.message_count = count;
    }
    if let Some(count) = saved.tool_call_count {
        state.tool_call_count = count;
    }

    tracing::info!("Restored saved state from {}", state_file.display());
}

/// 将当前应用状态持久化到磁盘
///
/// 保存费用、使用量等累计数据，以便下次启动时恢复。
/// 写入 `data_dir/session_state.json`。
pub fn persist_state(state: &AppState, data_dir: &Path) -> anyhow::Result<()> {
    // Ensure data directory exists
    if !data_dir.exists() {
        std::fs::create_dir_all(data_dir)?;
    }

    let saved = SavedState {
        total_cost_usd: Some(state.total_cost_usd),
        model_usage: Some(state.model_usage.clone()),
        message_count: Some(state.message_count),
        tool_call_count: Some(state.tool_call_count),
        session_id: Some(state.session_id.clone()),
        model: Some(state.model.clone()),
        provider: Some(state.provider.clone()),
    };

    let json = serde_json::to_string_pretty(&saved)?;
    let state_file = data_dir.join(STATE_FILE);
    std::fs::write(&state_file, json)?;

    tracing::debug!("Persisted state to {}", state_file.display());
    Ok(())
}

// ── Internal types ──

/// 持久化状态的序列化格式
///
/// 只保存需要跨会话恢复的字段。
#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct SavedState {
    #[serde(default)]
    total_cost_usd: Option<f64>,
    #[serde(default)]
    model_usage: Option<std::collections::HashMap<String, crate::state::app_state::ModelUsage>>,
    #[serde(default)]
    message_count: Option<usize>,
    #[serde(default)]
    tool_call_count: Option<usize>,
    #[serde(default)]
    session_id: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    provider: Option<String>,
}

// ── Tests ──

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn test_create_initial_state_defaults() {
        let config = BootstrapConfig::default();
        let state = create_initial_state(&config);

        assert_eq!(state.model, "smartcode-sonnet-4-20250514");
        assert_eq!(state.provider, "anthropic");
        assert!(!state.session_id.is_empty());
        assert_eq!(state.total_cost_usd, 0.0);
        assert!(state.model_usage.is_empty());
    }

    #[test]
    fn test_create_initial_state_with_project_dir() {
        let config = BootstrapConfig {
            project_dir: Some(std::path::PathBuf::from("/tmp/my-project")),
            ..BootstrapConfig::default()
        };
        let state = create_initial_state(&config);
        assert_eq!(state.cwd, "/tmp/my-project");
    }

    #[test]
    fn test_apply_saved_state_no_file() {
        let tmp = tempfile::TempDir::new().unwrap();
        let mut state = AppState::default();
        // Should not panic when file doesn't exist
        apply_saved_state(&mut state, tmp.path());
        assert_eq!(state.total_cost_usd, 0.0);
    }

    #[test]
    fn test_apply_saved_state_with_data() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state_file = tmp.path().join(STATE_FILE);

        let saved = serde_json::json!({
            "total_cost_usd": 2.5,
            "message_count": 42,
            "tool_call_count": 15
        });
        std::fs::write(&state_file, serde_json::to_string(&saved).unwrap()).unwrap();

        let mut state = AppState::default();
        apply_saved_state(&mut state, tmp.path());

        assert_eq!(state.total_cost_usd, 2.5);
        assert_eq!(state.message_count, 42);
        assert_eq!(state.tool_call_count, 15);
    }

    #[test]
    fn test_apply_saved_state_malformed_json() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state_file = tmp.path().join(STATE_FILE);
        std::fs::write(&state_file, "not valid json {{{").unwrap();

        let mut state = AppState::default();
        // Should not panic on malformed data
        apply_saved_state(&mut state, tmp.path());
        assert_eq!(state.total_cost_usd, 0.0);
    }

    #[test]
    fn test_persist_state() {
        let tmp = tempfile::TempDir::new().unwrap();
        let mut state = AppState::new(
            "smartcode-opus-4".to_string(),
            "anthropic".to_string(),
            "/tmp".to_string(),
        );
        state.total_cost_usd = 3.14;
        state.message_count = 10;
        state.tool_call_count = 5;

        persist_state(&state, tmp.path()).unwrap();

        // Verify the file was written
        let state_file = tmp.path().join(STATE_FILE);
        assert!(state_file.exists());

        // Parse it back
        let content = std::fs::read_to_string(&state_file).unwrap();
        let saved: serde_json::Value = serde_json::from_str(&content).unwrap();
        assert_eq!(saved["total_cost_usd"], 3.14);
        assert_eq!(saved["message_count"], 10);
        assert_eq!(saved["tool_call_count"], 5);
    }

    #[test]
    fn test_persist_state_creates_dir() {
        let tmp = tempfile::TempDir::new().unwrap();
        let nested_dir = tmp.path().join("nested").join("deep");

        let state = AppState::default();
        persist_state(&state, &nested_dir).unwrap();

        assert!(nested_dir.join(STATE_FILE).exists());
    }

    #[test]
    fn test_persist_and_restore_roundtrip() {
        let tmp = tempfile::TempDir::new().unwrap();

        // Create state with some data
        let mut original = AppState::new(
            "gpt-4o".to_string(),
            "openai".to_string(),
            "/projects/test".to_string(),
        );
        original.total_cost_usd = 1.23;
        original.message_count = 99;
        original.tool_call_count = 33;

        let mut usage = crate::state::app_state::ModelUsage::default();
        usage.input_tokens = 5000;
        usage.output_tokens = 2000;
        usage.cost_usd = 0.50;
        usage.request_count = 10;
        original
            .model_usage
            .insert("gpt-4o".to_string(), usage);

        // Persist
        persist_state(&original, tmp.path()).unwrap();

        // Restore into a fresh state
        let mut restored = AppState::default();
        apply_saved_state(&mut restored, tmp.path());

        assert_eq!(restored.total_cost_usd, 1.23);
        assert_eq!(restored.message_count, 99);
        assert_eq!(restored.tool_call_count, 33);
        assert!(restored.model_usage.contains_key("gpt-4o"));
        let u = &restored.model_usage["gpt-4o"];
        assert_eq!(u.input_tokens, 5000);
        assert_eq!(u.output_tokens, 2000);
    }
}
