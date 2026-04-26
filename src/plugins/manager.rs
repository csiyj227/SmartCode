use std::path::{Path, PathBuf};
use std::collections::HashMap;
use tokio::fs;

use super::loader::{LoadedPlugin, PluginLoader, PluginManifest, PluginSandbox, PluginState};
use super::marketplace::Marketplace;
use super::mcp_bridge::{PluginMcpBridge, McpServerConfig};
use crate::mcp::transport::McpTransportConfig;

/// 插件管理器 — 管理插件的完整生命周期
///
/// 职责：
/// - 扫描和加载本地插件
/// - 从 Marketplace 安装/更新/卸载插件
/// - 管理插件启用/禁用状态
/// - 执行插件沙箱策略
pub struct PluginManager {
    /// 插件安装目录
    pub plugins_dir: PathBuf,
    /// 已加载的插件 (name → plugin)
    plugins: HashMap<String, LoadedPlugin>,
    /// 插件沙箱配置 (name → sandbox)
    sandboxes: HashMap<String, PluginSandbox>,
    /// Marketplace 客户端
    marketplace: Marketplace,
    /// 插件安装锁文件内容 (name → version)
    lockfile: HashMap<String, String>,
    /// MCP 插件桥接器
    mcp_bridge: PluginMcpBridge,
}

impl PluginManager {
    pub fn new(plugins_dir: PathBuf) -> Self {
        Self {
            plugins_dir: plugins_dir.clone(),
            plugins: HashMap::new(),
            sandboxes: HashMap::new(),
            marketplace: Marketplace::new("https://registry.smartcode.dev"),
            lockfile: HashMap::new(),
            mcp_bridge: PluginMcpBridge::new(),
        }
    }

    /// 自定义 Marketplace 注册中心
    pub fn with_marketplace(mut self, marketplace: Marketplace) -> Self {
        self.marketplace = marketplace;
        self
    }

    /// 初始化：扫描并加载所有已安装的插件
    pub async fn init(&mut self) -> anyhow::Result<()> {
        // 确保插件目录存在
        if !self.plugins_dir.exists() {
            fs::create_dir_all(&self.plugins_dir).await?;
            tracing::info!("创建插件目录: {}", self.plugins_dir.display());
        }

        // 加载锁文件
        self.load_lockfile().await?;

        // 扫描并加载插件
        let plugin_dirs = PluginLoader::discover(&self.plugins_dir).await?;
        for dir in plugin_dirs {
            match PluginLoader::load(&dir).await {
                Ok(plugin) => {
                    let name = plugin.manifest.name.clone();
                    // 加载沙箱配置
                    let sandbox = PluginLoader::load_sandbox_config(&dir).await
                        .unwrap_or_default();
                    self.sandboxes.insert(name.clone(), sandbox);
                    self.plugins.insert(name, plugin);
                }
                Err(e) => {
                    tracing::warn!("加载插件失败 {}: {}", dir.display(), e);
                }
            }
        }

        tracing::info!("已加载 {} 个插件", self.plugins.len());
        Ok(())
    }

    /// 从 Marketplace 安装插件
    pub async fn install(&mut self, name: &str) -> anyhow::Result<()> {
        // 检查是否已安装
        if self.plugins.contains_key(name) {
            anyhow::bail!("插件 '{}' 已安装", name);
        }

        // 从 Marketplace 获取信息
        let entry = self.marketplace.get_plugin(name).await?;
        tracing::info!("正在安装插件 '{}' v{}", entry.name, entry.version);

        // 下载插件包
        let plugin_dir = self.plugins_dir.join(name);
        fs::create_dir_all(&plugin_dir).await?;

        let archive_bytes = self.marketplace.download_plugin(name, &entry.version).await?;

        // 解压到插件目录（tar.gz 格式）
        Self::extract_plugin_archive(&archive_bytes, &plugin_dir).await?;

        // 加载插件
        let plugin = PluginLoader::load(&plugin_dir).await?;
        let sandbox = PluginLoader::load_sandbox_config(&plugin_dir).await
            .unwrap_or_default();

        // 验证权限
        self.check_permissions(&plugin.manifest)?;

        // 注册
        let version = plugin.manifest.version.clone();
        self.sandboxes.insert(name.to_string(), sandbox);
        self.plugins.insert(name.to_string(), plugin);

        // 更新锁文件
        self.lockfile.insert(name.to_string(), version);
        self.save_lockfile().await?;

        tracing::info!("插件 '{}' 安装成功", name);
        Ok(())
    }

    /// 卸载插件
    pub async fn uninstall(&mut self, name: &str) -> anyhow::Result<()> {
        if !self.plugins.contains_key(name) {
            anyhow::bail!("插件 '{}' 未安装", name);
        }

        // 移除内存状态
        self.plugins.remove(name);
        self.sandboxes.remove(name);

        // 删除插件目录
        let plugin_dir = self.plugins_dir.join(name);
        if plugin_dir.exists() {
            fs::remove_dir_all(&plugin_dir).await?;
        }

        // 更新锁文件
        self.lockfile.remove(name);
        self.save_lockfile().await?;

        tracing::info!("插件 '{}' 已卸载", name);
        Ok(())
    }

    /// 更新插件到最新版本
    pub async fn update(&mut self, name: &str) -> anyhow::Result<()> {
        let current = self.plugins.get(name)
            .ok_or_else(|| anyhow::anyhow!("插件 '{}' 未安装", name))?;
        let current_version = current.manifest.version.clone();

        // 查询最新版本
        let entry = self.marketplace.get_plugin(name).await?;
        if entry.version == current_version {
            tracing::info!("插件 '{}' 已是最新版本 (v{})", name, current_version);
            return Ok(());
        }

        tracing::info!("更新插件 '{}': v{} → v{}", name, current_version, entry.version);

        // 卸载旧版本并安装新版本
        self.uninstall(name).await?;
        self.install(name).await?;
        Ok(())
    }

    /// 启用插件
    pub fn enable(&mut self, name: &str) -> anyhow::Result<()> {
        let plugin = self.plugins.get_mut(name)
            .ok_or_else(|| anyhow::anyhow!("插件 '{}' 未安装", name))?;
        plugin.state = PluginState::Active;
        tracing::info!("插件 '{}' 已启用", name);
        Ok(())
    }

    /// 禁用插件
    pub fn disable(&mut self, name: &str) -> anyhow::Result<()> {
        let plugin = self.plugins.get_mut(name)
            .ok_or_else(|| anyhow::anyhow!("插件 '{}' 未安装", name))?;
        plugin.state = PluginState::Disabled;
        tracing::info!("插件 '{}' 已禁用", name);
        Ok(())
    }

    /// 获取已安装插件列表
    pub fn list_installed(&self) -> Vec<&PluginManifest> {
        self.plugins.values().map(|p| &p.manifest).collect()
    }

    /// 获取活跃插件列表
    pub fn list_active(&self) -> Vec<&LoadedPlugin> {
        self.plugins.values()
            .filter(|p| p.state == PluginState::Active)
            .collect()
    }

    /// 获取插件沙箱配置
    pub fn get_sandbox(&self, name: &str) -> Option<&PluginSandbox> {
        self.sandboxes.get(name)
    }

    /// 获取插件实例
    pub fn get_plugin(&self, name: &str) -> Option<&LoadedPlugin> {
        self.plugins.get(name)
    }

    /// 执行插件工具调用（带沙箱隔离）
    ///
    /// 在沙箱环境中运行插件的 WASM 入口函数，
    /// 限制其文件系统访问、网络访问和执行时间。
    pub async fn execute_tool(
        &self,
        plugin_name: &str,
        tool_name: &str,
        input: &serde_json::Value,
    ) -> anyhow::Result<serde_json::Value> {
        let plugin = self.plugins.get(plugin_name)
            .ok_or_else(|| anyhow::anyhow!("插件 '{}' 未安装", plugin_name))?;

        if plugin.state != PluginState::Active {
            anyhow::bail!("插件 '{}' 未启用 (状态: {:?})", plugin_name, plugin.state);
        }

        let sandbox = self.sandboxes.get(plugin_name)
            .cloned()
            .unwrap_or_default();

        // 在沙箱中执行
        let result = self.run_sandboxed(plugin, tool_name, input, &sandbox).await?;
        Ok(result)
    }

    /// 在沙箱环境中运行 WASM 插件
    ///
    /// 当前实现：通过子进程执行 WASM，限制资源使用。
    /// 未来可考虑集成 wasmtime/wasmer 实现进程内沙箱。
    async fn run_sandboxed(
        &self,
        plugin: &LoadedPlugin,
        tool_name: &str,
        input: &serde_json::Value,
        sandbox: &PluginSandbox,
    ) -> anyhow::Result<serde_json::Value> {
        let wasm_path = plugin.plugin_dir.join(&plugin.manifest.entry_point);

        // 构建沙箱化的执行命令
        // 使用 JSON 通过 stdin/stdout 通信
        let call_payload = serde_json::json!({
            "tool": tool_name,
            "input": input,
        });

        // 通过临时文件传递输入
        let tmp_input = plugin.plugin_dir.join(".call_input.json");
        let tmp_output = plugin.plugin_dir.join(".call_output.json");
        fs::write(&tmp_input, serde_json::to_string(&call_payload)?).await?;

        // 构建执行环境变量
        let mut env_vars = HashMap::new();
        env_vars.insert("PLUGIN_INPUT".to_string(), tmp_input.to_string_lossy().to_string());
        env_vars.insert("PLUGIN_OUTPUT".to_string(), tmp_output.to_string_lossy().to_string());

        // 只传递允许的环境变量
        for key in &sandbox.allow_env {
            if let Ok(val) = std::env::var(key) {
                env_vars.insert(key.clone(), val);
            }
        }

        // 使用 timeout 限制执行时间
        let timeout_duration = std::time::Duration::from_secs(sandbox.max_execution_secs as u64);

        // 尝试使用 wasmtime CLI 或 node/deno 执行 WASM
        let result = tokio::time::timeout(timeout_duration, async {
            // 优先尝试 wasmtime
            let output = tokio::process::Command::new("wasmtime")
                .arg("run")
                .arg("--dir")
                .arg(plugin.plugin_dir.to_string_lossy().as_ref())
                .arg(&wasm_path)
                .envs(&env_vars)
                .output()
                .await;

            match output {
                Ok(out) if out.status.success() => {
                    // 读取输出文件
                    if tmp_output.exists() {
                        let content = fs::read_to_string(&tmp_output).await?;
                        let result: serde_json::Value = serde_json::from_str(&content)?;
                        Ok(result)
                    } else {
                        let stdout = String::from_utf8_lossy(&out.stdout);
                        Ok(serde_json::json!({ "output": stdout.to_string() }))
                    }
                }
                Ok(out) => {
                    let stderr = String::from_utf8_lossy(&out.stderr);
                    anyhow::bail!("插件执行失败: {}", stderr)
                }
                Err(_) => {
                    anyhow::bail!(
                        "未找到 WASM 运行时。请安装 wasmtime: https://wasmtime.dev/"
                    )
                }
            }
        })
        .await
        .map_err(|_| anyhow::anyhow!(
            "插件 '{}' 执行超时 ({}s)",
            plugin.manifest.name,
            sandbox.max_execution_secs
        ))??;

        // 清理临时文件
        let _ = fs::remove_file(&tmp_input).await;
        let _ = fs::remove_file(&tmp_output).await;

        Ok(result)
    }

    /// 获取 MCP 桥接器引用（用于注册工具到 ToolRegistry）
    pub fn mcp_bridge(&self) -> &PluginMcpBridge {
        &self.mcp_bridge
    }

    /// 获取 MCP 桥接器可变引用
    pub fn mcp_bridge_mut(&mut self) -> &mut PluginMcpBridge {
        &mut self.mcp_bridge
    }

    /// 启动所有 MCP 协议的插件
    ///
    /// 扫描已加载的插件，对 protocol="mcp" 的插件通过 MCP 桥接器启动。
    pub async fn start_mcp_plugins(&mut self) -> anyhow::Result<usize> {
        let mut started = 0;
        let mcp_plugins: Vec<(String, String, Vec<String>)> = self.plugins.iter()
            .filter(|(_, p)| p.manifest.protocol == "mcp" && p.state != PluginState::Disabled)
            .map(|(name, p)| {
                let cmd = p.manifest.command.clone().unwrap_or_else(|| p.manifest.entry_point.clone());
                let args = p.manifest.command_args.clone();
                (name.clone(), cmd, args)
            })
            .collect();

        for (name, command, args) in mcp_plugins {
            let config = McpServerConfig {
                name: name.clone(),
                transport: McpTransportConfig::Stdio {
                    command,
                    args,
                    env: vec![],
                },
                auto_start: false, // We start manually
                timeout_ms: 30_000,
                max_restarts: 3,
            };

            // Register config and start
            self.mcp_bridge.configs.insert(name.clone(), config);
            match self.mcp_bridge.start_server(&name).await {
                Ok(()) => {
                    started += 1;
                    tracing::info!("MCP 插件 '{}' 已启动", name);
                }
                Err(e) => {
                    tracing::warn!("MCP 插件 '{}' 启动失败: {}", name, e);
                }
            }
        }

        Ok(started)
    }

    /// 从配置文件加载 MCP 服务器（非插件目录中的独立 MCP 服务器）
    pub async fn load_mcp_servers_from_config(
        &mut self,
        config: &serde_json::Value,
    ) -> anyhow::Result<()> {
        self.mcp_bridge.load_from_config(config).await
    }

    /// 获取所有 MCP 工具（用于注册到 ToolRegistry）
    pub fn get_mcp_tools(&self) -> Vec<std::sync::Arc<dyn crate::tools::r#trait::Tool>> {
        self.mcp_bridge.all_tools()
    }

    /// 关闭所有 MCP 连接
    pub async fn shutdown_mcp(&mut self) {
        self.mcp_bridge.shutdown().await;
    }

    /// 检查插件权限是否可接受
    fn check_permissions(&self, manifest: &PluginManifest) -> anyhow::Result<()> {
        let dangerous_perms = ["fs:write:*", "net:*", "env:*", "exec:*"];
        let mut warnings = Vec::new();

        for perm in &manifest.permissions {
            for dangerous in &dangerous_perms {
                if perm == *dangerous {
                    warnings.push(format!("⚠ 危险权限: {}", perm));
                }
            }
        }

        if !warnings.is_empty() {
            tracing::warn!(
                "插件 '{}' 请求了以下敏感权限:\n{}",
                manifest.name,
                warnings.join("\n")
            );
        }
        Ok(())
    }

    /// 解压插件归档文件
    async fn extract_plugin_archive(archive_bytes: &[u8], dest: &Path) -> anyhow::Result<()> {
        // 将归档写入临时文件后用 tar 解压
        let tmp_archive = dest.join(".download.tar.gz");
        fs::write(&tmp_archive, archive_bytes).await?;

        let output = tokio::process::Command::new("tar")
            .args(["xzf", &tmp_archive.to_string_lossy(), "-C", &dest.to_string_lossy()])
            .output()
            .await?;

        // 清理
        let _ = fs::remove_file(&tmp_archive).await;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            anyhow::bail!("解压插件归档失败: {}", stderr);
        }

        Ok(())
    }

    /// 加载锁文件
    async fn load_lockfile(&mut self) -> anyhow::Result<()> {
        let lockfile_path = self.plugins_dir.join("plugins.lock");
        if lockfile_path.exists() {
            let content = fs::read_to_string(&lockfile_path).await?;
            self.lockfile = toml::from_str(&content).unwrap_or_default();
        }
        Ok(())
    }

    /// 保存锁文件
    async fn save_lockfile(&self) -> anyhow::Result<()> {
        let lockfile_path = self.plugins_dir.join("plugins.lock");
        let content = toml::to_string_pretty(&self.lockfile)?;
        fs::write(&lockfile_path, content).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn test_manifest(name: &str) -> PluginManifest {
        PluginManifest {
            name: name.into(),
            version: "1.0.0".into(),
            description: "test".into(),
            entry_point: "main.wasm".into(),
            permissions: vec![],
            author: String::new(),
            license: String::new(),
            min_host_version: None,
            tools: vec![],
            hooks: vec![],
            protocol: "wasm".into(),
            command: None,
            command_args: vec![],
        }
    }

    fn test_loaded_plugin(name: &str, dir: &Path, state: PluginState) -> LoadedPlugin {
        LoadedPlugin {
            manifest: test_manifest(name),
            plugin_dir: dir.to_path_buf(),
            wasm_bytes: vec![],
            state,
            metadata: HashMap::new(),
        }
    }

    #[test]
    fn test_plugin_manager_new() {
        let dir = TempDir::new().unwrap();
        let mgr = PluginManager::new(dir.path().to_path_buf());
        assert!(mgr.list_installed().is_empty());
        assert!(mgr.list_active().is_empty());
    }

    #[test]
    fn test_plugin_manager_plugins_dir() {
        let dir = TempDir::new().unwrap();
        let mgr = PluginManager::new(dir.path().to_path_buf());
        assert_eq!(mgr.plugins_dir, dir.path());
    }

    #[test]
    fn test_get_plugin_nonexistent() {
        let dir = TempDir::new().unwrap();
        let mgr = PluginManager::new(dir.path().to_path_buf());
        assert!(mgr.get_plugin("nonexistent").is_none());
    }

    #[test]
    fn test_get_sandbox_nonexistent() {
        let dir = TempDir::new().unwrap();
        let mgr = PluginManager::new(dir.path().to_path_buf());
        assert!(mgr.get_sandbox("nonexistent").is_none());
    }

    #[test]
    fn test_enable_nonexistent_fails() {
        let dir = TempDir::new().unwrap();
        let mut mgr = PluginManager::new(dir.path().to_path_buf());
        assert!(mgr.enable("nonexistent").is_err());
    }

    #[test]
    fn test_disable_nonexistent_fails() {
        let dir = TempDir::new().unwrap();
        let mut mgr = PluginManager::new(dir.path().to_path_buf());
        assert!(mgr.disable("nonexistent").is_err());
    }

    #[test]
    fn test_check_permissions_safe() {
        let dir = TempDir::new().unwrap();
        let mgr = PluginManager::new(dir.path().to_path_buf());
        let mut manifest = test_manifest("safe-plugin");
        manifest.permissions = vec!["fs:read".into()];
        assert!(mgr.check_permissions(&manifest).is_ok());
    }

    #[test]
    fn test_check_permissions_dangerous_warns_but_ok() {
        let dir = TempDir::new().unwrap();
        let mgr = PluginManager::new(dir.path().to_path_buf());
        let mut manifest = test_manifest("dangerous-plugin");
        manifest.permissions = vec!["fs:write:*".into(), "net:*".into(), "exec:*".into()];
        assert!(mgr.check_permissions(&manifest).is_ok());
    }

    #[test]
    fn test_mcp_bridge_accessor() {
        let dir = TempDir::new().unwrap();
        let mgr = PluginManager::new(dir.path().to_path_buf());
        assert!(mgr.mcp_bridge().all_tools().is_empty());
    }

    #[test]
    fn test_get_mcp_tools_empty() {
        let dir = TempDir::new().unwrap();
        let mgr = PluginManager::new(dir.path().to_path_buf());
        assert!(mgr.get_mcp_tools().is_empty());
    }

    #[tokio::test]
    async fn test_init_creates_dir() {
        let dir = TempDir::new().unwrap();
        let plugins_dir = dir.path().join("plugins");
        let mut mgr = PluginManager::new(plugins_dir.clone());
        mgr.init().await.unwrap();
        assert!(plugins_dir.exists());
    }

    #[tokio::test]
    async fn test_init_empty_dir() {
        let dir = TempDir::new().unwrap();
        let mut mgr = PluginManager::new(dir.path().to_path_buf());
        mgr.init().await.unwrap();
        assert!(mgr.list_installed().is_empty());
    }

    #[tokio::test]
    async fn test_uninstall_nonexistent_fails() {
        let dir = TempDir::new().unwrap();
        let mut mgr = PluginManager::new(dir.path().to_path_buf());
        assert!(mgr.uninstall("nonexistent").await.is_err());
    }

    #[tokio::test]
    async fn test_install_already_installed_fails() {
        let dir = TempDir::new().unwrap();
        let mut mgr = PluginManager::new(dir.path().to_path_buf());
        // Manually insert a plugin
        mgr.plugins.insert("test-plugin".into(), test_loaded_plugin("test-plugin", dir.path(), PluginState::Active));
        let result = mgr.install("test-plugin").await;
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("已安装"));
    }

    #[tokio::test]
    async fn test_enable_disable_cycle() {
        let dir = TempDir::new().unwrap();
        let mut mgr = PluginManager::new(dir.path().to_path_buf());
        mgr.plugins.insert("p".into(), test_loaded_plugin("p", dir.path(), PluginState::Active));

        mgr.disable("p").unwrap();
        assert!(mgr.list_active().is_empty());
        assert_eq!(mgr.list_installed().len(), 1);

        mgr.enable("p").unwrap();
        assert_eq!(mgr.list_active().len(), 1);
    }

    #[tokio::test]
    async fn test_execute_tool_plugin_not_installed() {
        let dir = TempDir::new().unwrap();
        let mgr = PluginManager::new(dir.path().to_path_buf());
        let result = mgr.execute_tool("nope", "tool", &serde_json::json!({})).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_execute_tool_plugin_disabled() {
        let dir = TempDir::new().unwrap();
        let mut mgr = PluginManager::new(dir.path().to_path_buf());
        mgr.plugins.insert("p".into(), test_loaded_plugin("p", dir.path(), PluginState::Disabled));
        let result = mgr.execute_tool("p", "tool", &serde_json::json!({})).await;
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("未启用"));
    }

    #[tokio::test]
    async fn test_load_lockfile_empty() {
        let dir = TempDir::new().unwrap();
        let mut mgr = PluginManager::new(dir.path().to_path_buf());
        mgr.load_lockfile().await.unwrap();
        assert!(mgr.lockfile.is_empty());
    }

    #[tokio::test]
    async fn test_save_and_load_lockfile() {
        let dir = TempDir::new().unwrap();
        let mut mgr = PluginManager::new(dir.path().to_path_buf());
        mgr.lockfile.insert("my-plugin".into(), "1.2.3".into());
        mgr.save_lockfile().await.unwrap();

        let mut mgr2 = PluginManager::new(dir.path().to_path_buf());
        mgr2.load_lockfile().await.unwrap();
        assert_eq!(mgr2.lockfile.get("my-plugin").unwrap(), "1.2.3");
    }

    #[tokio::test]
    async fn test_shutdown_mcp_empty() {
        let dir = TempDir::new().unwrap();
        let mut mgr = PluginManager::new(dir.path().to_path_buf());
        mgr.shutdown_mcp().await;
        // No panic
    }

    #[tokio::test]
    async fn test_start_mcp_plugins_no_mcp() {
        let dir = TempDir::new().unwrap();
        let mut mgr = PluginManager::new(dir.path().to_path_buf());
        let count = mgr.start_mcp_plugins().await.unwrap();
        assert_eq!(count, 0);
    }

    #[tokio::test]
    async fn test_load_mcp_servers_empty_config() {
        let dir = TempDir::new().unwrap();
        let mut mgr = PluginManager::new(dir.path().to_path_buf());
        mgr.load_mcp_servers_from_config(&serde_json::json!({})).await.unwrap();
        assert!(mgr.get_mcp_tools().is_empty());
    }

    #[test]
    fn test_with_marketplace() {
        let dir = TempDir::new().unwrap();
        let marketplace = Marketplace::new("https://custom.registry.dev");
        let mgr = PluginManager::new(dir.path().to_path_buf())
            .with_marketplace(marketplace);
        assert!(mgr.list_installed().is_empty());
    }
}
