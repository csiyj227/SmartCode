use std::path::{Path, PathBuf};
use std::collections::HashMap;
use serde::{Deserialize, Serialize};
use tokio::fs;

/// 插件清单 — 从 plugin.toml 解析
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginManifest {
    pub name: String,
    pub version: String,
    pub description: String,
    /// 入口点：WASM 文件相对路径
    pub entry_point: String,
    /// 插件要求的权限列表
    pub permissions: Vec<String>,
    /// 作者
    #[serde(default)]
    pub author: String,
    /// 许可证
    #[serde(default)]
    pub license: String,
    /// 最低要求的宿主版本
    #[serde(default)]
    pub min_host_version: Option<String>,
    /// 插件导出的工具定义
    #[serde(default)]
    pub tools: Vec<PluginToolDef>,
    /// 插件钩子订阅
    #[serde(default)]
    pub hooks: Vec<String>,
    /// 插件协议类型：wasm（默认）或 mcp
    #[serde(default = "default_protocol")]
    pub protocol: String,
    /// MCP 协议模式下的启动命令（替代 entry_point）
    #[serde(default)]
    pub command: Option<String>,
    /// MCP 启动命令参数
    #[serde(default)]
    pub command_args: Vec<String>,
}

fn default_protocol() -> String {
    "wasm".to_string()
}

/// 插件工具定义
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginToolDef {
    pub name: String,
    pub description: String,
    /// 输入参数 JSON Schema（TOML 内嵌）
    #[serde(default)]
    pub input_schema: serde_json::Value,
}

/// 已加载的插件实例
#[derive(Debug)]
pub struct LoadedPlugin {
    /// 插件清单
    pub manifest: PluginManifest,
    /// 插件安装目录
    pub plugin_dir: PathBuf,
    /// WASM 字节码（加载后缓存）
    pub wasm_bytes: Vec<u8>,
    /// 插件状态
    pub state: PluginState,
    /// 插件元数据存储
    pub metadata: HashMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginState {
    /// 已加载但未激活
    Loaded,
    /// 已激活运行中
    Active,
    /// 已禁用
    Disabled,
    /// 加载出错
    Error,
}

/// 插件沙箱配置 — 限制插件能力
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginSandbox {
    /// 允许读取的路径（glob 模式）
    #[serde(default)]
    pub allow_read: Vec<String>,
    /// 允许写入的路径（glob 模式）
    #[serde(default)]
    pub allow_write: Vec<String>,
    /// 允许访问的网络域名
    #[serde(default)]
    pub allow_network: Vec<String>,
    /// 允许的环境变量
    #[serde(default)]
    pub allow_env: Vec<String>,
    /// 最大内存 (MB)
    #[serde(default = "default_max_memory")]
    pub max_memory_mb: u32,
    /// 最大执行时间 (秒)
    #[serde(default = "default_max_time")]
    pub max_execution_secs: u32,
}

fn default_max_memory() -> u32 { 256 }
fn default_max_time() -> u32 { 30 }

impl Default for PluginSandbox {
    fn default() -> Self {
        Self {
            allow_read: Vec::new(),
            allow_write: Vec::new(),
            allow_network: Vec::new(),
            allow_env: Vec::new(),
            max_memory_mb: default_max_memory(),
            max_execution_secs: default_max_time(),
        }
    }
}

/// 插件加载器 — 负责解析清单和加载 WASM 字节码
pub struct PluginLoader;

impl PluginLoader {
    /// 从插件目录加载插件
    ///
    /// 目录结构：
    /// ```text
    /// my-plugin/
    ///   plugin.toml    — 清单文件
    ///   plugin.wasm    — WASM 字节码
    ///   assets/        — 可选静态资源
    /// ```
    pub async fn load(plugin_dir: &Path) -> anyhow::Result<LoadedPlugin> {
        // 1. 读取并解析清单
        let manifest_path = plugin_dir.join("plugin.toml");
        if !manifest_path.exists() {
            anyhow::bail!(
                "插件目录缺少 plugin.toml: {}",
                plugin_dir.display()
            );
        }
        let manifest_content = fs::read_to_string(&manifest_path).await?;
        let manifest: PluginManifest = toml::from_str(&manifest_content)
            .map_err(|e| anyhow::anyhow!("解析 plugin.toml 失败: {}", e))?;

        // 2. 验证清单
        Self::validate_manifest(&manifest)?;

        // 3. 根据协议类型加载
        let wasm_bytes = if manifest.protocol == "mcp" {
            // MCP 协议插件不需要 WASM 字节码
            tracing::info!(
                "已加载 MCP 插件 '{}' v{} (command: {:?}, {} 个工具声明)",
                manifest.name,
                manifest.version,
                manifest.command,
                manifest.tools.len(),
            );
            Vec::new()
        } else {
            // WASM 协议插件
            let wasm_path = plugin_dir.join(&manifest.entry_point);
            if !wasm_path.exists() {
                anyhow::bail!(
                    "插件入口文件不存在: {} (指定于 plugin.toml entry_point)",
                    wasm_path.display()
                );
            }
            let bytes = fs::read(&wasm_path).await
                .map_err(|e| anyhow::anyhow!("读取 WASM 文件失败: {}", e))?;

            // 基本 WASM 验证（魔数检查）
            if bytes.len() < 8 || &bytes[0..4] != b"\0asm" {
                anyhow::bail!("无效的 WASM 文件: {} (缺少 WASM 魔数)", wasm_path.display());
            }

            tracing::info!(
                "已加载插件 '{}' v{} (WASM {} bytes, {} 个工具)",
                manifest.name,
                manifest.version,
                bytes.len(),
                manifest.tools.len(),
            );
            bytes
        };

        Ok(LoadedPlugin {
            manifest,
            plugin_dir: plugin_dir.to_path_buf(),
            wasm_bytes,
            state: PluginState::Loaded,
            metadata: HashMap::new(),
        })
    }

    /// 扫描目录下的所有插件
    pub async fn discover(plugins_dir: &Path) -> anyhow::Result<Vec<PathBuf>> {
        let mut found = Vec::new();
        if !plugins_dir.exists() {
            return Ok(found);
        }

        let mut entries = fs::read_dir(plugins_dir).await?;
        while let Some(entry) = entries.next_entry().await? {
            let path = entry.path();
            if path.is_dir() && path.join("plugin.toml").exists() {
                found.push(path);
            }
        }
        found.sort();
        Ok(found)
    }

    /// 验证清单完整性
    fn validate_manifest(manifest: &PluginManifest) -> anyhow::Result<()> {
        if manifest.name.is_empty() {
            anyhow::bail!("插件 name 不能为空");
        }
        if manifest.version.is_empty() {
            anyhow::bail!("插件 version 不能为空");
        }
        if manifest.protocol == "mcp" {
            // MCP 插件需要 command
            if manifest.command.is_none() && manifest.entry_point.is_empty() {
                anyhow::bail!("MCP 插件需要指定 command 或 entry_point");
            }
        } else if manifest.entry_point.is_empty() {
            anyhow::bail!("插件 entry_point 不能为空");
        }
        // 检查名称合法性（字母数字 + 连字符）
        if !manifest.name.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_') {
            anyhow::bail!("插件名称只能包含字母、数字、连字符和下划线: {}", manifest.name);
        }
        // 检查版本号格式 (semver 宽松匹配)
        let parts: Vec<&str> = manifest.version.split('.').collect();
        if parts.len() < 2 || parts.len() > 3 {
            anyhow::bail!("插件版本号格式不正确: {} (期望 X.Y 或 X.Y.Z)", manifest.version);
        }
        Ok(())
    }

    /// 解析插件的沙箱配置
    ///
    /// 从 plugin.toml 的 [sandbox] 段读取，缺失时使用默认值。
    pub async fn load_sandbox_config(plugin_dir: &Path) -> anyhow::Result<PluginSandbox> {
        let manifest_path = plugin_dir.join("plugin.toml");
        let content = fs::read_to_string(&manifest_path).await?;
        let table: toml::Value = toml::from_str(&content)?;

        if let Some(sandbox_val) = table.get("sandbox") {
            let sandbox: PluginSandbox = sandbox_val.clone().try_into()
                .map_err(|e| anyhow::anyhow!("解析 [sandbox] 配置失败: {}", e))?;
            Ok(sandbox)
        } else {
            Ok(PluginSandbox::default())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── PluginState ──

    #[test]
    fn test_plugin_state_eq() {
        assert_eq!(PluginState::Loaded, PluginState::Loaded);
        assert_ne!(PluginState::Active, PluginState::Disabled);
    }

    // ── PluginSandbox ──

    #[test]
    fn test_plugin_sandbox_default() {
        let sb = PluginSandbox::default();
        assert_eq!(sb.max_memory_mb, 256);
        assert_eq!(sb.max_execution_secs, 30);
        assert!(sb.allow_read.is_empty());
        assert!(sb.allow_write.is_empty());
        assert!(sb.allow_network.is_empty());
        assert!(sb.allow_env.is_empty());
    }

    #[test]
    fn test_plugin_sandbox_serde() {
        let json = r#"{
            "allow_read": ["/tmp/**"],
            "allow_write": ["/tmp/output"],
            "allow_network": ["api.example.com"],
            "allow_env": ["PATH"],
            "max_memory_mb": 512,
            "max_execution_secs": 60
        }"#;
        let sb: PluginSandbox = serde_json::from_str(json).unwrap();
        assert_eq!(sb.allow_read, vec!["/tmp/**"]);
        assert_eq!(sb.max_memory_mb, 512);
        assert_eq!(sb.max_execution_secs, 60);
    }

    // ── PluginManifest ──

    #[test]
    fn test_plugin_manifest_serde() {
        let toml_str = r#"
            name = "my-plugin"
            version = "1.0.0"
            description = "A test plugin"
            entry_point = "plugin.wasm"
            permissions = ["fs:read"]
            author = "Test"
            license = "MIT"
        "#;
        let manifest: PluginManifest = toml::from_str(toml_str).unwrap();
        assert_eq!(manifest.name, "my-plugin");
        assert_eq!(manifest.version, "1.0.0");
        assert_eq!(manifest.entry_point, "plugin.wasm");
        assert_eq!(manifest.permissions, vec!["fs:read"]);
        assert!(manifest.tools.is_empty());
        assert!(manifest.hooks.is_empty());
    }

    #[test]
    fn test_plugin_manifest_with_tools() {
        let toml_str = r#"
            name = "tool-plugin"
            version = "0.1"
            description = "Has tools"
            entry_point = "main.wasm"
            permissions = []

            [[tools]]
            name = "search"
            description = "Search files"
        "#;
        let manifest: PluginManifest = toml::from_str(toml_str).unwrap();
        assert_eq!(manifest.tools.len(), 1);
        assert_eq!(manifest.tools[0].name, "search");
    }

    // ── validate_manifest ──

    #[test]
    fn test_validate_manifest_valid() {
        let m = PluginManifest {
            name: "good-plugin".into(),
            version: "1.0.0".into(),
            description: "desc".into(),
            entry_point: "plugin.wasm".into(),
            permissions: vec![],
            author: "".into(),
            license: "".into(),
            min_host_version: None,
            tools: vec![],
            hooks: vec![],
            protocol: "wasm".into(),
            command: None,
            command_args: vec![],
        };
        assert!(PluginLoader::validate_manifest(&m).is_ok());
    }

    #[test]
    fn test_validate_manifest_empty_name() {
        let m = PluginManifest {
            name: "".into(),
            version: "1.0".into(),
            description: "".into(),
            entry_point: "p.wasm".into(),
            permissions: vec![],
            author: "".into(),
            license: "".into(),
            min_host_version: None,
            tools: vec![],
            hooks: vec![],
            protocol: "wasm".into(),
            command: None,
            command_args: vec![],
        };
        assert!(PluginLoader::validate_manifest(&m).is_err());
    }

    #[test]
    fn test_validate_manifest_empty_version() {
        let m = PluginManifest {
            name: "test".into(),
            version: "".into(),
            description: "".into(),
            entry_point: "p.wasm".into(),
            permissions: vec![],
            author: "".into(),
            license: "".into(),
            min_host_version: None,
            tools: vec![],
            hooks: vec![],
            protocol: "wasm".into(),
            command: None,
            command_args: vec![],
        };
        assert!(PluginLoader::validate_manifest(&m).is_err());
    }

    #[test]
    fn test_validate_manifest_empty_entry_point() {
        let m = PluginManifest {
            name: "test".into(),
            version: "1.0".into(),
            description: "".into(),
            entry_point: "".into(),
            permissions: vec![],
            author: "".into(),
            license: "".into(),
            min_host_version: None,
            tools: vec![],
            hooks: vec![],
            protocol: "wasm".into(),
            command: None,
            command_args: vec![],
        };
        assert!(PluginLoader::validate_manifest(&m).is_err());
    }

    #[test]
    fn test_validate_manifest_mcp_with_command() {
        let m = PluginManifest {
            name: "mcp-plugin".into(),
            version: "1.0".into(),
            description: "MCP plugin".into(),
            entry_point: "".into(),
            permissions: vec![],
            author: "".into(),
            license: "".into(),
            min_host_version: None,
            tools: vec![],
            hooks: vec![],
            protocol: "mcp".into(),
            command: Some("node".into()),
            command_args: vec!["server.js".into()],
        };
        assert!(PluginLoader::validate_manifest(&m).is_ok());
    }

    #[test]
    fn test_validate_manifest_mcp_without_command() {
        let m = PluginManifest {
            name: "bad-mcp".into(),
            version: "1.0".into(),
            description: "".into(),
            entry_point: "".into(),
            permissions: vec![],
            author: "".into(),
            license: "".into(),
            min_host_version: None,
            tools: vec![],
            hooks: vec![],
            protocol: "mcp".into(),
            command: None,
            command_args: vec![],
        };
        assert!(PluginLoader::validate_manifest(&m).is_err());
    }

    #[test]
    fn test_validate_manifest_invalid_name_chars() {
        let m = PluginManifest {
            name: "bad plugin!".into(),
            version: "1.0".into(),
            description: "".into(),
            entry_point: "p.wasm".into(),
            permissions: vec![],
            author: "".into(),
            license: "".into(),
            min_host_version: None,
            tools: vec![],
            hooks: vec![],
            protocol: "wasm".into(),
            command: None,
            command_args: vec![],
        };
        assert!(PluginLoader::validate_manifest(&m).is_err());
    }

    #[test]
    fn test_validate_manifest_bad_version_format() {
        let m = PluginManifest {
            name: "test".into(),
            version: "1".into(), // needs at least X.Y
            description: "".into(),
            entry_point: "p.wasm".into(),
            permissions: vec![],
            author: "".into(),
            license: "".into(),
            min_host_version: None,
            tools: vec![],
            hooks: vec![],
            protocol: "wasm".into(),
            command: None,
            command_args: vec![],
        };
        assert!(PluginLoader::validate_manifest(&m).is_err());
    }

    #[test]
    fn test_validate_manifest_semver_two_parts() {
        let m = PluginManifest {
            name: "test".into(),
            version: "1.0".into(),
            description: "".into(),
            entry_point: "p.wasm".into(),
            permissions: vec![],
            author: "".into(),
            license: "".into(),
            min_host_version: None,
            tools: vec![],
            hooks: vec![],
            protocol: "wasm".into(),
            command: None,
            command_args: vec![],
        };
        assert!(PluginLoader::validate_manifest(&m).is_ok());
    }

    // ── discover ──

    #[tokio::test]
    async fn test_discover_nonexistent_dir() {
        let result = PluginLoader::discover(Path::new("/nonexistent/path")).await.unwrap();
        assert!(result.is_empty());
    }
}
