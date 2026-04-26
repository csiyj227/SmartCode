use std::path::{Path, PathBuf};
use std::collections::HashMap;
use serde::{Deserialize, Serialize};
use crate::permissions::{PermissionMode, PermissionRule, RuleSource};

/// 多层配置系统
///
/// 从多个来源加载并合并配置（优先级从高到低）：
/// 1. CLI 参数（由调用方覆盖）
/// 2. 环境变量
/// 3. 本地配置 `.smart-code/local-settings.json`
/// 4. 项目配置 `.smart-code/settings.json`
/// 5. 用户配置 `~/.config/smart-code/settings.json`
/// 6. 默认值
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub permission_mode: Option<PermissionMode>,
    #[serde(default)]
    pub max_budget_usd: Option<f64>,
    #[serde(default)]
    pub custom_instructions: Option<String>,
    #[serde(default)]
    pub theme: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub allowed_tools: Vec<String>,
    #[serde(default)]
    pub disabled_tools: Vec<String>,
    #[serde(default)]
    pub permission_rules: Vec<PermissionRule>,
    #[serde(default)]
    pub mcp_servers: Vec<McpServerConfig>,
    #[serde(default)]
    pub hooks: Vec<HookConfig>,
    /// 环境变量注入（工具执行时附加到环境中）
    #[serde(default)]
    pub env: HashMap<String, String>,

    // ── New fields ──────────────────────────────────────────────────

    /// Enable vim-style keybindings in the TUI.
    #[serde(default)]
    pub vim_mode: Option<bool>,
    /// Automatically compact context when it exceeds the model window.
    #[serde(default)]
    pub auto_compact: Option<bool>,
    /// Maximum tokens to send per request.
    #[serde(default)]
    pub max_tokens: Option<u32>,
    /// Sampling temperature (0.0 - 2.0).
    #[serde(default)]
    pub temperature: Option<f64>,
    /// Whether permission hooks are enabled.
    #[serde(default)]
    pub hooks_enabled: Option<bool>,
    /// Custom keybinding overrides (action -> key).
    #[serde(default)]
    pub keybindings: HashMap<String, String>,
    /// Output style for responses.
    #[serde(default)]
    pub output_style: Option<OutputStyle>,
}

/// Output style for assistant responses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputStyle {
    /// Full markdown rendering.
    Full,
    /// Minimal text output (no markdown decoration).
    Minimal,
    /// JSON output (structured, for tooling).
    Json,
    /// Streaming-friendly plain text.
    StreamText,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpServerConfig {
    pub name: String,
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub args: Option<Vec<String>>,
    #[serde(default)]
    pub url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HookConfig {
    pub event: String,
    pub command: String,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            model: None,
            provider: None,
            api_key: None,
            base_url: None,
            permission_mode: None,
            max_budget_usd: None,
            custom_instructions: None,
            theme: None,
            language: Some("zh".to_string()),
            allowed_tools: Vec::new(),
            disabled_tools: Vec::new(),
            permission_rules: Vec::new(),
            mcp_servers: Vec::new(),
            hooks: Vec::new(),
            env: HashMap::new(),
            vim_mode: None,
            auto_compact: None,
            max_tokens: None,
            temperature: None,
            hooks_enabled: None,
            keybindings: HashMap::new(),
            output_style: None,
        }
    }
}

impl Settings {
    /// 加载并合并所有层级的配置
    ///
    /// 按优先级从低到高依次合并：
    /// 用户级 → 项目级 → 本地级 → 环境变量
    pub fn load(project_root: Option<&PathBuf>) -> anyhow::Result<Self> {
        let mut settings = Self::default();

        // 1. 用户级配置 (~/.config/smart-code/settings.json)
        if let Some(config_dir) = dirs::config_dir() {
            let user_settings_path = config_dir.join("smart-code").join("settings.json");
            if let Some(layer) = Self::load_file(&user_settings_path, RuleSource::User) {
                settings.merge(layer);
            }
        }

        // 2. 项目级配置 (<project>/.smart-code/settings.json)
        if let Some(root) = project_root {
            let project_settings_path = root.join(".smart-code").join("settings.json");
            if let Some(layer) = Self::load_file(&project_settings_path, RuleSource::Project) {
                settings.merge(layer);
            }

            // 3. 本地配置 (<project>/.smart-code/local-settings.json)
            let local_settings_path = root.join(".smart-code").join("local-settings.json");
            if let Some(layer) = Self::load_file(&local_settings_path, RuleSource::Local) {
                settings.merge(layer);
            }
        } else {
            // 没有指定项目根目录，尝试当前目录
            let cwd = std::env::current_dir().unwrap_or_default();
            let project_settings_path = cwd.join(".smart-code").join("settings.json");
            if let Some(layer) = Self::load_file(&project_settings_path, RuleSource::Project) {
                settings.merge(layer);
            }
            let local_settings_path = cwd.join(".smart-code").join("local-settings.json");
            if let Some(layer) = Self::load_file(&local_settings_path, RuleSource::Local) {
                settings.merge(layer);
            }
        }

        // 4. 环境变量覆盖
        if let Ok(model) = std::env::var("SMARTCODE_MODEL") {
            settings.model = Some(model);
        }
        if let Ok(provider) = std::env::var("SMARTCODE_PROVIDER") {
            settings.provider = Some(provider);
        }
        if let Ok(mode) = std::env::var("SMARTCODE_PERMISSION_MODE") {
            if let Some(pm) = PermissionMode::from_str(&mode) {
                settings.permission_mode = Some(pm);
            }
        }
        if let Ok(budget) = std::env::var("SMARTCODE_MAX_BUDGET") {
            if let Ok(b) = budget.parse::<f64>() {
                settings.max_budget_usd = Some(b);
            }
        }
        if let Ok(base_url) = std::env::var("SMARTCODE_BASE_URL") {
            settings.base_url = Some(base_url);
        }
        if let Ok(lang) = std::env::var("SMARTCODE_LANGUAGE") {
            settings.language = Some(lang);
        }

        Ok(settings)
    }

    /// 从 JSON 文件加载配置层
    fn load_file(path: &Path, _rule_source: RuleSource) -> Option<Settings> {
        if !path.exists() {
            return None;
        }

        let content = std::fs::read_to_string(path).ok()?;
        match serde_json::from_str::<Settings>(&content) {
            Ok(settings) => {
                tracing::debug!("已加载配置: {}", path.display());
                Some(settings)
            }
            Err(e) => {
                tracing::warn!("解析配置文件失败 {}: {}", path.display(), e);
                None
            }
        }
    }

    /// 合并另一层配置（higher priority 覆盖 lower priority）
    pub fn merge(&mut self, other: Settings) {
        if other.model.is_some() {
            self.model = other.model;
        }
        if other.provider.is_some() {
            self.provider = other.provider;
        }
        if other.api_key.is_some() {
            self.api_key = other.api_key;
        }
        if other.base_url.is_some() {
            self.base_url = other.base_url;
        }
        if other.permission_mode.is_some() {
            self.permission_mode = other.permission_mode;
        }
        if other.max_budget_usd.is_some() {
            self.max_budget_usd = other.max_budget_usd;
        }
        if other.custom_instructions.is_some() {
            self.custom_instructions = other.custom_instructions;
        }
        if other.theme.is_some() {
            self.theme = other.theme;
        }
        if other.language.is_some() {
            self.language = other.language;
        }
        // 列表类字段：非空时覆盖
        if !other.allowed_tools.is_empty() {
            self.allowed_tools = other.allowed_tools;
        }
        if !other.disabled_tools.is_empty() {
            self.disabled_tools = other.disabled_tools;
        }
        // 权限规则追加（不覆盖）
        self.permission_rules.extend(other.permission_rules);
        // MCP 服务器和 hooks 追加
        self.mcp_servers.extend(other.mcp_servers);
        self.hooks.extend(other.hooks);
        // 环境变量合并（higher priority 覆盖）
        self.env.extend(other.env);

        // New scalar fields
        if other.vim_mode.is_some() {
            self.vim_mode = other.vim_mode;
        }
        if other.auto_compact.is_some() {
            self.auto_compact = other.auto_compact;
        }
        if other.max_tokens.is_some() {
            self.max_tokens = other.max_tokens;
        }
        if other.temperature.is_some() {
            self.temperature = other.temperature;
        }
        if other.hooks_enabled.is_some() {
            self.hooks_enabled = other.hooks_enabled;
        }
        if other.output_style.is_some() {
            self.output_style = other.output_style;
        }
        // Keybindings merge (higher priority overwrites)
        self.keybindings.extend(other.keybindings);
    }

    /// Save the current settings to a JSON file.
    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(path, json)?;
        Ok(())
    }

    /// Reset all fields to their defaults, returning the fresh instance.
    pub fn reset_to_defaults() -> Self {
        Self::default()
    }

    /// 校验配置合法性，返回所有发现的问题
    ///
    /// 不阻止启动，仅输出警告，帮助用户排查配置问题。
    pub fn validate(&self) -> Vec<ConfigWarning> {
        let mut warnings = Vec::new();

        // 校验语言
        if let Some(lang) = &self.language {
            if !["zh", "en"].contains(&lang.as_str()) {
                warnings.push(ConfigWarning {
                    field: "language".into(),
                    message: format!("不支持的语言 '{}', 仅支持 zh/en", lang),
                });
            }
        }

        // 校验主题
        if let Some(theme) = &self.theme {
            if !["dark", "light"].contains(&theme.as_str()) {
                warnings.push(ConfigWarning {
                    field: "theme".into(),
                    message: format!("不支持的主题 '{}', 仅支持 dark/light", theme),
                });
            }
        }

        // 校验预算
        if let Some(budget) = self.max_budget_usd {
            if budget <= 0.0 {
                warnings.push(ConfigWarning {
                    field: "max_budget_usd".into(),
                    message: "预算必须大于 0".into(),
                });
            }
            if budget > 1000.0 {
                warnings.push(ConfigWarning {
                    field: "max_budget_usd".into(),
                    message: format!("预算 ${:.2} 异常偏高，请确认", budget),
                });
            }
        }

        // 校验 base_url
        if let Some(url) = &self.base_url {
            if !url.starts_with("http://") && !url.starts_with("https://") {
                warnings.push(ConfigWarning {
                    field: "base_url".into(),
                    message: format!("base_url '{}' 应以 http:// 或 https:// 开头", url),
                });
            }
        }

        // 校验 allowed_tools 和 disabled_tools 不重叠
        for tool in &self.allowed_tools {
            if self.disabled_tools.contains(tool) {
                warnings.push(ConfigWarning {
                    field: "allowed_tools/disabled_tools".into(),
                    message: format!("工具 '{}' 同时出现在 allowed 和 disabled 列表中", tool),
                });
            }
        }

        // 校验 MCP 服务器配置完整性
        for (i, server) in self.mcp_servers.iter().enumerate() {
            if server.name.is_empty() {
                warnings.push(ConfigWarning {
                    field: format!("mcp_servers[{}].name", i),
                    message: "MCP 服务器名称不能为空".into(),
                });
            }
            if server.command.is_none() && server.url.is_none() {
                warnings.push(ConfigWarning {
                    field: format!("mcp_servers[{}]", i),
                    message: format!("MCP 服务器 '{}' 必须指定 command 或 url", server.name),
                });
            }
        }

        // 校验 max_tokens
        if let Some(max_tokens) = self.max_tokens {
            if max_tokens == 0 {
                warnings.push(ConfigWarning {
                    field: "max_tokens".into(),
                    message: "max_tokens must be greater than 0".into(),
                });
            }
            if max_tokens > 1_000_000 {
                warnings.push(ConfigWarning {
                    field: "max_tokens".into(),
                    message: format!("max_tokens {} is unusually high", max_tokens),
                });
            }
        }

        // 校验 temperature
        if let Some(temp) = self.temperature {
            if temp < 0.0 || temp > 2.0 {
                warnings.push(ConfigWarning {
                    field: "temperature".into(),
                    message: format!("temperature {} out of range [0.0, 2.0]", temp),
                });
            }
        }

        // 校验 Hook 配置
        for (i, hook) in self.hooks.iter().enumerate() {
            if hook.event.is_empty() {
                warnings.push(ConfigWarning {
                    field: format!("hooks[{}].event", i),
                    message: "Hook 事件名不能为空".into(),
                });
            }
            if hook.command.is_empty() {
                warnings.push(ConfigWarning {
                    field: format!("hooks[{}].command", i),
                    message: "Hook 命令不能为空".into(),
                });
            }
        }

        warnings
    }
}

/// 配置校验警告
#[derive(Debug, Clone)]
pub struct ConfigWarning {
    pub field: String,
    pub message: String,
}

// ════════════════════════════════════════════════════════
// Settings sync (import/export as JSON)
// ════════════════════════════════════════════════════════

/// Portable settings bundle for import/export.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingsBundle {
    /// Schema version for migration support.
    pub version: u32,
    /// Timestamp when the bundle was created (ISO 8601).
    pub exported_at: String,
    /// The settings payload.
    pub settings: Settings,
}

impl Settings {
    /// Export settings to a portable JSON string.
    pub fn export_json(&self) -> anyhow::Result<String> {
        let bundle = SettingsBundle {
            version: SETTINGS_VERSION,
            exported_at: chrono::Utc::now().to_rfc3339(),
            settings: self.clone(),
        };
        Ok(serde_json::to_string_pretty(&bundle)?)
    }

    /// Import settings from a portable JSON string.
    /// Applies migrations if the bundle version is older than the current version.
    pub fn import_json(json: &str) -> anyhow::Result<Self> {
        let bundle: SettingsBundle = serde_json::from_str(json)?;
        let mut settings = bundle.settings;
        // Apply migrations from bundle version to current
        settings.migrate_from(bundle.version);
        Ok(settings)
    }

    /// Export settings to a file.
    pub fn export_to_file(&self, path: &Path) -> anyhow::Result<()> {
        let json = self.export_json()?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, json)?;
        Ok(())
    }

    /// Import settings from a file.
    pub fn import_from_file(path: &Path) -> anyhow::Result<Self> {
        let content = std::fs::read_to_string(path)?;
        Self::import_json(&content)
    }
}

/// Current settings schema version.
pub const SETTINGS_VERSION: u32 = 2;

// ════════════════════════════════════════════════════════
// Profile support (multiple named configs)
// ════════════════════════════════════════════════════════

/// A named settings profile.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingsProfile {
    pub name: String,
    pub description: Option<String>,
    pub settings: Settings,
}

/// Manages multiple named settings profiles.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProfileManager {
    pub active_profile: Option<String>,
    pub profiles: Vec<SettingsProfile>,
}

impl ProfileManager {
    /// Create a new profile manager.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a profile. Replaces if a profile with the same name exists.
    pub fn add_profile(&mut self, profile: SettingsProfile) {
        self.profiles.retain(|p| p.name != profile.name);
        self.profiles.push(profile);
    }

    /// Remove a profile by name. Returns true if it existed.
    pub fn remove_profile(&mut self, name: &str) -> bool {
        let before = self.profiles.len();
        self.profiles.retain(|p| p.name != name);
        if self.active_profile.as_deref() == Some(name) {
            self.active_profile = None;
        }
        self.profiles.len() < before
    }

    /// Get a profile by name.
    pub fn get_profile(&self, name: &str) -> Option<&SettingsProfile> {
        self.profiles.iter().find(|p| p.name == name)
    }

    /// Switch the active profile. Returns Err if the profile does not exist.
    pub fn switch_profile(&mut self, name: &str) -> Result<(), String> {
        if self.profiles.iter().any(|p| p.name == name) {
            self.active_profile = Some(name.to_string());
            Ok(())
        } else {
            Err(format!("Profile '{}' not found", name))
        }
    }

    /// Get the active profile's settings, if any.
    pub fn active_settings(&self) -> Option<&Settings> {
        let name = self.active_profile.as_deref()?;
        self.get_profile(name).map(|p| &p.settings)
    }

    /// List all profile names.
    pub fn profile_names(&self) -> Vec<&str> {
        self.profiles.iter().map(|p| p.name.as_str()).collect()
    }

    /// Save the profile manager state to a JSON file.
    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(path, json)?;
        Ok(())
    }

    /// Load the profile manager state from a JSON file.
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let content = std::fs::read_to_string(path)?;
        Ok(serde_json::from_str(&content)?)
    }
}

// ════════════════════════════════════════════════════════
// Settings diff
// ════════════════════════════════════════════════════════

/// A single difference between two settings.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingsDiff {
    pub field: String,
    pub left: String,
    pub right: String,
}

impl Settings {
    /// Compare two settings and return a list of differences.
    /// Each field is compared as its JSON representation.
    pub fn diff(&self, other: &Settings) -> Vec<SettingsDiff> {
        let mut diffs = Vec::new();

        macro_rules! cmp_field {
            ($field:ident) => {
                let l = serde_json::to_string(&self.$field).unwrap_or_default();
                let r = serde_json::to_string(&other.$field).unwrap_or_default();
                if l != r {
                    diffs.push(SettingsDiff {
                        field: stringify!($field).to_string(),
                        left: l,
                        right: r,
                    });
                }
            };
        }

        cmp_field!(model);
        cmp_field!(provider);
        cmp_field!(api_key);
        cmp_field!(base_url);
        cmp_field!(permission_mode);
        cmp_field!(max_budget_usd);
        cmp_field!(custom_instructions);
        cmp_field!(theme);
        cmp_field!(language);
        cmp_field!(allowed_tools);
        cmp_field!(disabled_tools);
        cmp_field!(vim_mode);
        cmp_field!(auto_compact);
        cmp_field!(max_tokens);
        cmp_field!(temperature);
        cmp_field!(hooks_enabled);
        cmp_field!(output_style);

        // Compare env maps
        let l_env = serde_json::to_string(&self.env).unwrap_or_default();
        let r_env = serde_json::to_string(&other.env).unwrap_or_default();
        if l_env != r_env {
            diffs.push(SettingsDiff {
                field: "env".to_string(),
                left: l_env,
                right: r_env,
            });
        }

        // Compare keybindings maps
        let l_kb = serde_json::to_string(&self.keybindings).unwrap_or_default();
        let r_kb = serde_json::to_string(&other.keybindings).unwrap_or_default();
        if l_kb != r_kb {
            diffs.push(SettingsDiff {
                field: "keybindings".to_string(),
                left: l_kb,
                right: r_kb,
            });
        }

        diffs
    }
}

// ════════════════════════════════════════════════════════
// Sensitive field masking
// ════════════════════════════════════════════════════════

/// Fields considered sensitive and subject to masking.
static SENSITIVE_FIELDS: &[&str] = &["api_key", "base_url"];

impl Settings {
    /// Produce a display-safe copy with sensitive fields masked.
    /// API keys are replaced with the first 4 and last 4 characters, with
    /// asterisks in between. If the value is too short, it is fully masked.
    pub fn masked_for_display(&self) -> Self {
        let mut copy = self.clone();
        copy.api_key = copy.api_key.map(|k| mask_sensitive_value(&k));
        // Mask any env vars whose names suggest secrets
        let mut masked_env = copy.env.clone();
        for (key, val) in &copy.env {
            let key_lower = key.to_lowercase();
            if key_lower.contains("secret")
                || key_lower.contains("token")
                || key_lower.contains("password")
                || key_lower.contains("api_key")
                || key_lower.contains("apikey")
            {
                masked_env.insert(key.clone(), mask_sensitive_value(val));
            }
        }
        copy.env = masked_env;
        copy
    }

    /// Check if a field name is considered sensitive.
    pub fn is_sensitive_field(field: &str) -> bool {
        SENSITIVE_FIELDS.contains(&field)
            || field.to_lowercase().contains("secret")
            || field.to_lowercase().contains("token")
            || field.to_lowercase().contains("password")
    }
}

/// Mask a string value: show first 4 and last 4 chars with asterisks in between.
fn mask_sensitive_value(value: &str) -> String {
    if value.len() <= 8 {
        "*".repeat(value.len())
    } else {
        // API keys / config values are typically ASCII, but use safe truncation
        // in case a user stores non-ASCII text.
        let start = crate::utils::truncate::safe_truncate(value, 4);
        let end_start = {
            let mut i = value.len().saturating_sub(4);
            while i < value.len() && !value.is_char_boundary(i) {
                i += 1;
            }
            i
        };
        let end = &value[end_start..];
        let masked_len = value.len().saturating_sub(start.len()).saturating_sub(end.len());
        format!(
            "{}{}{}",
            start,
            "*".repeat(masked_len),
            end
        )
    }
}

// ════════════════════════════════════════════════════════
// Settings migration
// ════════════════════════════════════════════════════════

impl Settings {
    /// Apply migrations from `from_version` to the current SETTINGS_VERSION.
    pub fn migrate_from(&mut self, from_version: u32) {
        if from_version < 2 {
            self.migrate_v1_to_v2();
        }
        // Future migrations: if from_version < 3 { self.migrate_v2_to_v3(); }
    }

    /// Migration from v1 to v2:
    /// - Default `output_style` to Full if not set.
    /// - Default `hooks_enabled` to true if hooks are non-empty and field is unset.
    /// - Default `auto_compact` to true if not set.
    fn migrate_v1_to_v2(&mut self) {
        if self.output_style.is_none() {
            self.output_style = Some(OutputStyle::Full);
        }
        if self.hooks_enabled.is_none() && !self.hooks.is_empty() {
            self.hooks_enabled = Some(true);
        }
        if self.auto_compact.is_none() {
            self.auto_compact = Some(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::permissions::RuleBehavior;

    #[test]
    fn test_default_settings() {
        let s = Settings::default();
        assert!(s.model.is_none());
        assert!(s.provider.is_none());
        assert!(s.api_key.is_none());
        assert!(s.permission_mode.is_none());
        assert_eq!(s.language, Some("zh".to_string()));
        assert!(s.allowed_tools.is_empty());
        assert!(s.disabled_tools.is_empty());
        assert!(s.permission_rules.is_empty());
        assert!(s.mcp_servers.is_empty());
        assert!(s.hooks.is_empty());
        assert!(s.env.is_empty());
    }

    #[test]
    fn test_merge_overwrites_scalar_fields() {
        let mut base = Settings::default();
        let overlay = Settings {
            model: Some("gpt-4o".into()),
            provider: Some("openai".into()),
            theme: Some("dark".into()),
            language: Some("en".into()),
            ..Settings::default()
        };
        base.merge(overlay);
        assert_eq!(base.model, Some("gpt-4o".into()));
        assert_eq!(base.provider, Some("openai".into()));
        assert_eq!(base.theme, Some("dark".into()));
        assert_eq!(base.language, Some("en".into()));
    }

    #[test]
    fn test_merge_preserves_base_when_overlay_is_none() {
        let mut base = Settings {
            model: Some("smartcode-sonnet".into()),
            ..Settings::default()
        };
        let overlay = Settings::default();
        base.merge(overlay);
        assert_eq!(base.model, Some("smartcode-sonnet".into()));
    }

    #[test]
    fn test_merge_appends_rules() {
        let mut base = Settings {
            permission_rules: vec![PermissionRule {
                tool_name: "Bash".into(),
                rule_content: None,
                behavior: RuleBehavior::Allow,
                source: RuleSource::User,
            }],
            ..Settings::default()
        };
        let overlay = Settings {
            permission_rules: vec![PermissionRule {
                tool_name: "Edit".into(),
                rule_content: None,
                behavior: RuleBehavior::Deny,
                source: RuleSource::Project,
            }],
            ..Settings::default()
        };
        base.merge(overlay);
        assert_eq!(base.permission_rules.len(), 2);
    }

    #[test]
    fn test_merge_appends_mcp_servers() {
        let mut base = Settings {
            mcp_servers: vec![McpServerConfig {
                name: "server1".into(),
                command: Some("mcp-server".into()),
                args: None,
                url: None,
            }],
            ..Settings::default()
        };
        let overlay = Settings {
            mcp_servers: vec![McpServerConfig {
                name: "server2".into(),
                command: None,
                args: None,
                url: Some("http://localhost:3000".into()),
            }],
            ..Settings::default()
        };
        base.merge(overlay);
        assert_eq!(base.mcp_servers.len(), 2);
    }

    #[test]
    fn test_merge_env_vars() {
        let mut base = Settings::default();
        base.env.insert("KEY1".into(), "val1".into());

        let mut overlay = Settings::default();
        overlay.env.insert("KEY1".into(), "overridden".into());
        overlay.env.insert("KEY2".into(), "val2".into());

        base.merge(overlay);
        assert_eq!(base.env.get("KEY1").unwrap(), "overridden");
        assert_eq!(base.env.get("KEY2").unwrap(), "val2");
    }

    #[test]
    fn test_serialization_roundtrip() {
        let settings = Settings {
            model: Some("smartcode-sonnet-4-20250514".into()),
            provider: Some("anthropic".into()),
            permission_mode: Some(PermissionMode::AcceptEdits),
            max_budget_usd: Some(5.0),
            language: Some("en".into()),
            ..Settings::default()
        };
        let json = serde_json::to_string(&settings).unwrap();
        let deserialized: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized.model, Some("smartcode-sonnet-4-20250514".into()));
        assert_eq!(deserialized.permission_mode, Some(PermissionMode::AcceptEdits));
        assert_eq!(deserialized.max_budget_usd, Some(5.0));
    }

    #[test]
    fn test_deserialization_from_json() {
        let json = r#"{
            "model": "gpt-4o",
            "provider": "openai",
            "base_url": "http://localhost:11434/v1",
            "disabled_tools": ["Bash"],
            "hooks": [
                {"event": "before_tool_call", "command": "echo check"}
            ]
        }"#;
        let settings: Settings = serde_json::from_str(json).unwrap();
        assert_eq!(settings.model, Some("gpt-4o".into()));
        assert_eq!(settings.disabled_tools, vec!["Bash"]);
        assert_eq!(settings.hooks.len(), 1);
        assert_eq!(settings.hooks[0].event, "before_tool_call");
    }

    #[test]
    fn test_merge_list_replaces_when_nonempty() {
        let mut base = Settings {
            allowed_tools: vec!["Bash".into(), "Edit".into()],
            ..Settings::default()
        };
        let overlay = Settings {
            allowed_tools: vec!["Read".into()],
            ..Settings::default()
        };
        base.merge(overlay);
        // Non-empty overlay replaces base
        assert_eq!(base.allowed_tools, vec!["Read"]);
    }

    // ── Validation tests ──

    #[test]
    fn test_validate_default_no_warnings() {
        let s = Settings::default();
        assert!(s.validate().is_empty());
    }

    #[test]
    fn test_validate_invalid_language() {
        let s = Settings { language: Some("fr".into()), ..Settings::default() };
        let w = s.validate();
        assert_eq!(w.len(), 1);
        assert!(w[0].message.contains("fr"));
    }

    #[test]
    fn test_validate_invalid_theme() {
        let s = Settings { theme: Some("solarized".into()), ..Settings::default() };
        let w = s.validate();
        assert_eq!(w.len(), 1);
        assert!(w[0].field.contains("theme"));
    }

    #[test]
    fn test_validate_negative_budget() {
        let s = Settings { max_budget_usd: Some(-1.0), ..Settings::default() };
        let w = s.validate();
        assert!(w.iter().any(|w| w.field == "max_budget_usd"));
    }

    #[test]
    fn test_validate_excessive_budget() {
        let s = Settings { max_budget_usd: Some(5000.0), ..Settings::default() };
        let w = s.validate();
        assert!(w.iter().any(|w| w.message.contains("异常偏高")));
    }

    #[test]
    fn test_validate_bad_base_url() {
        let s = Settings { base_url: Some("localhost:3000".into()), ..Settings::default() };
        let w = s.validate();
        assert!(w.iter().any(|w| w.field == "base_url"));
    }

    #[test]
    fn test_validate_good_base_url() {
        let s = Settings { base_url: Some("https://api.openai.com/v1".into()), ..Settings::default() };
        assert!(s.validate().is_empty());
    }

    #[test]
    fn test_validate_tool_overlap() {
        let s = Settings {
            allowed_tools: vec!["Bash".into()],
            disabled_tools: vec!["Bash".into()],
            ..Settings::default()
        };
        let w = s.validate();
        assert!(w.iter().any(|w| w.message.contains("Bash")));
    }

    #[test]
    fn test_validate_mcp_missing_transport() {
        let s = Settings {
            mcp_servers: vec![McpServerConfig {
                name: "test".into(),
                command: None,
                args: None,
                url: None,
            }],
            ..Settings::default()
        };
        let w = s.validate();
        assert!(w.iter().any(|w| w.message.contains("command 或 url")));
    }

    #[test]
    fn test_validate_mcp_with_command_ok() {
        let s = Settings {
            mcp_servers: vec![McpServerConfig {
                name: "test".into(),
                command: Some("mcp-server".into()),
                args: None,
                url: None,
            }],
            ..Settings::default()
        };
        assert!(s.validate().is_empty());
    }

    #[test]
    fn test_validate_empty_hook_event() {
        let s = Settings {
            hooks: vec![HookConfig {
                event: "".into(),
                command: "echo test".into(),
                timeout_ms: None,
            }],
            ..Settings::default()
        };
        let w = s.validate();
        assert!(w.iter().any(|w| w.message.contains("事件名")));
    }

    #[test]
    fn test_validate_empty_hook_command() {
        let s = Settings {
            hooks: vec![HookConfig {
                event: "before_tool_call".into(),
                command: "".into(),
                timeout_ms: None,
            }],
            ..Settings::default()
        };
        let w = s.validate();
        assert!(w.iter().any(|w| w.message.contains("命令")));
    }

    #[test]
    fn test_validate_multiple_issues() {
        let s = Settings {
            language: Some("jp".into()),
            theme: Some("monokai".into()),
            max_budget_usd: Some(-5.0),
            ..Settings::default()
        };
        let w = s.validate();
        assert!(w.len() >= 3, "Expected at least 3 warnings, got {}", w.len());
    }

    #[test]
    fn test_merge_list_preserves_when_empty() {
        let mut base = Settings {
            allowed_tools: vec!["Bash".into()],
            ..Settings::default()
        };
        let overlay = Settings::default(); // empty allowed_tools
        base.merge(overlay);
        assert_eq!(base.allowed_tools, vec!["Bash"]);
    }

    // ── New field tests ──────────────────────────────────────────

    #[test]
    fn test_default_new_fields() {
        let s = Settings::default();
        assert!(s.vim_mode.is_none());
        assert!(s.auto_compact.is_none());
        assert!(s.max_tokens.is_none());
        assert!(s.temperature.is_none());
        assert!(s.hooks_enabled.is_none());
        assert!(s.keybindings.is_empty());
        assert!(s.output_style.is_none());
    }

    #[test]
    fn test_merge_vim_mode() {
        let mut base = Settings::default();
        let overlay = Settings { vim_mode: Some(true), ..Settings::default() };
        base.merge(overlay);
        assert_eq!(base.vim_mode, Some(true));
    }

    #[test]
    fn test_merge_auto_compact() {
        let mut base = Settings { auto_compact: Some(true), ..Settings::default() };
        let overlay = Settings { auto_compact: Some(false), ..Settings::default() };
        base.merge(overlay);
        assert_eq!(base.auto_compact, Some(false));
    }

    #[test]
    fn test_merge_max_tokens() {
        let mut base = Settings::default();
        let overlay = Settings { max_tokens: Some(4096), ..Settings::default() };
        base.merge(overlay);
        assert_eq!(base.max_tokens, Some(4096));
    }

    #[test]
    fn test_merge_temperature() {
        let mut base = Settings::default();
        let overlay = Settings { temperature: Some(0.7), ..Settings::default() };
        base.merge(overlay);
        assert_eq!(base.temperature, Some(0.7));
    }

    #[test]
    fn test_merge_hooks_enabled() {
        let mut base = Settings::default();
        let overlay = Settings { hooks_enabled: Some(false), ..Settings::default() };
        base.merge(overlay);
        assert_eq!(base.hooks_enabled, Some(false));
    }

    #[test]
    fn test_merge_output_style() {
        let mut base = Settings::default();
        let overlay = Settings { output_style: Some(OutputStyle::Json), ..Settings::default() };
        base.merge(overlay);
        assert_eq!(base.output_style, Some(OutputStyle::Json));
    }

    #[test]
    fn test_merge_keybindings() {
        let mut base = Settings::default();
        base.keybindings.insert("submit".into(), "Enter".into());
        let mut overlay = Settings::default();
        overlay.keybindings.insert("submit".into(), "Ctrl+Enter".into());
        overlay.keybindings.insert("cancel".into(), "Escape".into());
        base.merge(overlay);
        assert_eq!(base.keybindings.get("submit").unwrap(), "Ctrl+Enter");
        assert_eq!(base.keybindings.get("cancel").unwrap(), "Escape");
    }

    #[test]
    fn test_validate_temperature_out_of_range() {
        let s = Settings { temperature: Some(3.0), ..Settings::default() };
        let w = s.validate();
        assert!(w.iter().any(|w| w.field == "temperature"));
    }

    #[test]
    fn test_validate_temperature_valid() {
        let s = Settings { temperature: Some(1.0), ..Settings::default() };
        assert!(s.validate().is_empty());
    }

    #[test]
    fn test_validate_max_tokens_zero() {
        let s = Settings { max_tokens: Some(0), ..Settings::default() };
        let w = s.validate();
        assert!(w.iter().any(|w| w.field == "max_tokens"));
    }

    #[test]
    fn test_validate_max_tokens_valid() {
        let s = Settings { max_tokens: Some(4096), ..Settings::default() };
        assert!(s.validate().is_empty());
    }

    #[test]
    fn test_validate_max_tokens_very_high() {
        let s = Settings { max_tokens: Some(2_000_000), ..Settings::default() };
        let w = s.validate();
        assert!(w.iter().any(|w| w.field == "max_tokens"));
    }

    #[test]
    fn test_output_style_serde() {
        let s = Settings { output_style: Some(OutputStyle::Minimal), ..Settings::default() };
        let json = serde_json::to_string(&s).unwrap();
        assert!(json.contains("\"minimal\""));
        let de: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(de.output_style, Some(OutputStyle::Minimal));
    }

    #[test]
    fn test_save_and_reload() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("settings.json");
        let s = Settings {
            model: Some("smartcode-sonnet".into()),
            vim_mode: Some(true),
            temperature: Some(0.5),
            ..Settings::default()
        };
        s.save(&path).unwrap();

        let content = std::fs::read_to_string(&path).unwrap();
        let loaded: Settings = serde_json::from_str(&content).unwrap();
        assert_eq!(loaded.model, Some("smartcode-sonnet".into()));
        assert_eq!(loaded.vim_mode, Some(true));
        assert_eq!(loaded.temperature, Some(0.5));
    }

    #[test]
    fn test_save_creates_parent_dirs() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("nested").join("deep").join("settings.json");
        let s = Settings::default();
        s.save(&path).unwrap();
        assert!(path.exists());
    }

    #[test]
    fn test_reset_to_defaults() {
        let s = Settings::reset_to_defaults();
        assert!(s.model.is_none());
        assert_eq!(s.language, Some("zh".to_string()));
        assert!(s.vim_mode.is_none());
    }

    #[test]
    fn test_keybindings_serde() {
        let mut s = Settings::default();
        s.keybindings.insert("submit".into(), "Enter".into());
        let json = serde_json::to_string(&s).unwrap();
        let de: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(de.keybindings.get("submit").unwrap(), "Enter");
    }

    #[test]
    fn test_full_serde_roundtrip_with_new_fields() {
        let s = Settings {
            model: Some("gpt-4o".into()),
            vim_mode: Some(true),
            auto_compact: Some(false),
            max_tokens: Some(8192),
            temperature: Some(0.3),
            hooks_enabled: Some(true),
            output_style: Some(OutputStyle::Full),
            ..Settings::default()
        };
        let json = serde_json::to_string(&s).unwrap();
        let de: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(de.vim_mode, Some(true));
        assert_eq!(de.auto_compact, Some(false));
        assert_eq!(de.max_tokens, Some(8192));
        assert_eq!(de.temperature, Some(0.3));
        assert_eq!(de.hooks_enabled, Some(true));
        assert_eq!(de.output_style, Some(OutputStyle::Full));
    }

    // ════════════════════════════════════════════════════════
    // Settings sync (import/export) tests
    // ════════════════════════════════════════════════════════

    #[test]
    fn test_export_import_roundtrip() {
        let s = Settings {
            model: Some("smartcode-sonnet".into()),
            temperature: Some(0.5),
            vim_mode: Some(true),
            ..Settings::default()
        };
        let json = s.export_json().unwrap();
        let imported = Settings::import_json(&json).unwrap();
        assert_eq!(imported.model, Some("smartcode-sonnet".into()));
        assert_eq!(imported.temperature, Some(0.5));
        assert_eq!(imported.vim_mode, Some(true));
    }

    #[test]
    fn test_export_contains_version() {
        let s = Settings::default();
        let json = s.export_json().unwrap();
        let bundle: SettingsBundle = serde_json::from_str(&json).unwrap();
        assert_eq!(bundle.version, SETTINGS_VERSION);
        assert!(!bundle.exported_at.is_empty());
    }

    #[test]
    fn test_export_import_file_roundtrip() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("export.json");
        let s = Settings {
            model: Some("gpt-4o".into()),
            language: Some("en".into()),
            ..Settings::default()
        };
        s.export_to_file(&path).unwrap();
        let imported = Settings::import_from_file(&path).unwrap();
        assert_eq!(imported.model, Some("gpt-4o".into()));
        assert_eq!(imported.language, Some("en".into()));
    }

    #[test]
    fn test_import_invalid_json() {
        let result = Settings::import_json("not valid json");
        assert!(result.is_err());
    }

    #[test]
    fn test_import_v1_applies_migration() {
        // Simulate a v1 bundle (no output_style, hooks present)
        let json = r#"{
            "version": 1,
            "exported_at": "2024-01-01T00:00:00Z",
            "settings": {
                "hooks": [{"event": "pre", "command": "echo hi"}]
            }
        }"#;
        let imported = Settings::import_json(json).unwrap();
        // v1->v2 migration should set output_style, hooks_enabled, auto_compact
        assert_eq!(imported.output_style, Some(OutputStyle::Full));
        assert_eq!(imported.hooks_enabled, Some(true));
        assert_eq!(imported.auto_compact, Some(true));
    }

    // ════════════════════════════════════════════════════════
    // Profile manager tests
    // ════════════════════════════════════════════════════════

    #[test]
    fn test_profile_manager_add_and_get() {
        let mut pm = ProfileManager::new();
        pm.add_profile(SettingsProfile {
            name: "work".into(),
            description: Some("Work config".into()),
            settings: Settings { model: Some("gpt-4o".into()), ..Settings::default() },
        });
        assert_eq!(pm.profile_names(), vec!["work"]);
        let profile = pm.get_profile("work").unwrap();
        assert_eq!(profile.settings.model, Some("gpt-4o".into()));
    }

    #[test]
    fn test_profile_manager_switch() {
        let mut pm = ProfileManager::new();
        pm.add_profile(SettingsProfile {
            name: "dev".into(),
            description: None,
            settings: Settings { model: Some("smartcode".into()), ..Settings::default() },
        });
        assert!(pm.switch_profile("dev").is_ok());
        assert_eq!(pm.active_profile, Some("dev".into()));
        assert_eq!(
            pm.active_settings().unwrap().model,
            Some("smartcode".into())
        );
    }

    #[test]
    fn test_profile_manager_switch_nonexistent() {
        let mut pm = ProfileManager::new();
        assert!(pm.switch_profile("nope").is_err());
    }

    #[test]
    fn test_profile_manager_remove() {
        let mut pm = ProfileManager::new();
        pm.add_profile(SettingsProfile {
            name: "temp".into(),
            description: None,
            settings: Settings::default(),
        });
        pm.switch_profile("temp").unwrap();
        assert!(pm.remove_profile("temp"));
        assert!(pm.active_profile.is_none());
        assert!(pm.get_profile("temp").is_none());
    }

    #[test]
    fn test_profile_manager_replace_existing() {
        let mut pm = ProfileManager::new();
        pm.add_profile(SettingsProfile {
            name: "x".into(),
            description: None,
            settings: Settings { model: Some("a".into()), ..Settings::default() },
        });
        pm.add_profile(SettingsProfile {
            name: "x".into(),
            description: None,
            settings: Settings { model: Some("b".into()), ..Settings::default() },
        });
        assert_eq!(pm.profiles.len(), 1);
        assert_eq!(pm.get_profile("x").unwrap().settings.model, Some("b".into()));
    }

    #[test]
    fn test_profile_manager_save_load() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("profiles.json");
        let mut pm = ProfileManager::new();
        pm.add_profile(SettingsProfile {
            name: "prod".into(),
            description: Some("Production".into()),
            settings: Settings { model: Some("gpt-4o".into()), ..Settings::default() },
        });
        pm.switch_profile("prod").unwrap();
        pm.save(&path).unwrap();

        let loaded = ProfileManager::load(&path).unwrap();
        assert_eq!(loaded.active_profile, Some("prod".into()));
        assert_eq!(loaded.profiles.len(), 1);
    }

    // ════════════════════════════════════════════════════════
    // Settings diff tests
    // ════════════════════════════════════════════════════════

    #[test]
    fn test_diff_identical() {
        let a = Settings::default();
        let b = Settings::default();
        assert!(a.diff(&b).is_empty());
    }

    #[test]
    fn test_diff_different_model() {
        let a = Settings { model: Some("a".into()), ..Settings::default() };
        let b = Settings { model: Some("b".into()), ..Settings::default() };
        let diffs = a.diff(&b);
        assert_eq!(diffs.len(), 1);
        assert_eq!(diffs[0].field, "model");
    }

    #[test]
    fn test_diff_multiple_fields() {
        let a = Settings::default();
        let b = Settings {
            model: Some("x".into()),
            temperature: Some(0.9),
            vim_mode: Some(true),
            ..Settings::default()
        };
        let diffs = a.diff(&b);
        assert!(diffs.len() >= 3);
        let fields: Vec<&str> = diffs.iter().map(|d| d.field.as_str()).collect();
        assert!(fields.contains(&"model"));
        assert!(fields.contains(&"temperature"));
        assert!(fields.contains(&"vim_mode"));
    }

    #[test]
    fn test_diff_env_changes() {
        let mut a = Settings::default();
        a.env.insert("K".into(), "v1".into());
        let mut b = Settings::default();
        b.env.insert("K".into(), "v2".into());
        let diffs = a.diff(&b);
        assert!(diffs.iter().any(|d| d.field == "env"));
    }

    #[test]
    fn test_diff_keybindings_changes() {
        let mut a = Settings::default();
        a.keybindings.insert("submit".into(), "Enter".into());
        let b = Settings::default();
        let diffs = a.diff(&b);
        assert!(diffs.iter().any(|d| d.field == "keybindings"));
    }

    // ════════════════════════════════════════════════════════
    // Sensitive field masking tests
    // ════════════════════════════════════════════════════════

    #[test]
    fn test_mask_api_key() {
        let s = Settings {
            api_key: Some("sk-1234567890abcdef".into()),
            ..Settings::default()
        };
        let masked = s.masked_for_display();
        let key = masked.api_key.unwrap();
        assert!(key.starts_with("sk-1"));
        assert!(key.ends_with("cdef"));
        assert!(key.contains("*"));
        assert_eq!(key.len(), "sk-1234567890abcdef".len());
    }

    #[test]
    fn test_mask_short_api_key() {
        let s = Settings {
            api_key: Some("short".into()),
            ..Settings::default()
        };
        let masked = s.masked_for_display();
        assert_eq!(masked.api_key.unwrap(), "*****");
    }

    #[test]
    fn test_mask_env_secrets() {
        let mut s = Settings::default();
        s.env.insert("MY_SECRET".into(), "supersecretvalue123".into());
        s.env.insert("NORMAL_VAR".into(), "normal".into());
        let masked = s.masked_for_display();
        let secret = masked.env.get("MY_SECRET").unwrap();
        assert!(secret.contains("*"));
        let normal = masked.env.get("NORMAL_VAR").unwrap();
        assert_eq!(normal, "normal");
    }

    #[test]
    fn test_is_sensitive_field() {
        assert!(Settings::is_sensitive_field("api_key"));
        assert!(Settings::is_sensitive_field("base_url"));
        assert!(Settings::is_sensitive_field("my_secret_var"));
        assert!(Settings::is_sensitive_field("auth_token"));
        assert!(!Settings::is_sensitive_field("model"));
        assert!(!Settings::is_sensitive_field("language"));
    }

    #[test]
    fn test_mask_none_api_key_stays_none() {
        let s = Settings::default();
        let masked = s.masked_for_display();
        assert!(masked.api_key.is_none());
    }

    // ════════════════════════════════════════════════════════
    // Settings migration tests
    // ════════════════════════════════════════════════════════

    #[test]
    fn test_migrate_v1_to_v2_defaults() {
        let mut s = Settings::default();
        s.migrate_from(1);
        assert_eq!(s.output_style, Some(OutputStyle::Full));
        assert_eq!(s.auto_compact, Some(true));
        // hooks_enabled stays None because hooks is empty
        assert!(s.hooks_enabled.is_none());
    }

    #[test]
    fn test_migrate_v1_to_v2_with_hooks() {
        let mut s = Settings {
            hooks: vec![HookConfig { event: "pre".into(), command: "echo".into(), timeout_ms: None }],
            ..Settings::default()
        };
        s.migrate_from(1);
        assert_eq!(s.hooks_enabled, Some(true));
    }

    #[test]
    fn test_migrate_v2_noop() {
        let mut s = Settings::default();
        s.migrate_from(2);
        // Already at v2, no changes
        assert!(s.output_style.is_none());
        assert!(s.auto_compact.is_none());
    }

    #[test]
    fn test_migrate_preserves_existing_values() {
        let mut s = Settings {
            output_style: Some(OutputStyle::Json),
            auto_compact: Some(false),
            ..Settings::default()
        };
        s.migrate_from(1);
        // Migration should not overwrite existing values
        assert_eq!(s.output_style, Some(OutputStyle::Json));
        assert_eq!(s.auto_compact, Some(false));
    }

    #[test]
    fn test_migrate_v1_only_sets_unset_fields() {
        let mut s = Settings {
            hooks_enabled: Some(false),
            hooks: vec![HookConfig { event: "x".into(), command: "y".into(), timeout_ms: None }],
            ..Settings::default()
        };
        s.migrate_from(1);
        // hooks_enabled was already set, should not be overwritten
        assert_eq!(s.hooks_enabled, Some(false));
    }
}
