/// 系统提示词构建器
///
/// 从多个来源组装系统提示词：身份、行为准则、工具描述、
/// 输出风格、环境信息、项目指令、记忆、权限等。
///
/// 支持按优先级排序段落、标记可缓存段（用于 Anthropic prompt caching）、
/// 以及 token 预算管理。
pub struct SystemPromptBuilder {
    sections: Vec<PromptSection>,
}

#[derive(Debug, Clone)]
pub struct PromptSection {
    /// 段落标识名
    pub name: String,
    /// 段落内容
    pub content: String,
    /// 优先级（越高越靠前）
    pub priority: u8,
    /// 是否可缓存（不变的段落标记为 cacheable，用于 Anthropic prompt cache）
    pub cacheable: bool,
}

/// 构建结果
#[derive(Debug, Clone)]
pub struct BuiltPrompt {
    /// 完整的系统提示词
    pub full_text: String,
    /// 可缓存前缀（不变的部分，适合 Anthropic cache_control）
    pub cacheable_prefix: String,
    /// 动态后缀（每次变化的部分）
    pub dynamic_suffix: String,
    /// 段落列表（按优先级排序后）
    pub sections: Vec<PromptSection>,
}

impl SystemPromptBuilder {
    pub fn new() -> Self {
        Self {
            sections: Vec::new(),
        }
    }

    /// 添加段落（默认不可缓存）
    pub fn add_section(&mut self, name: impl Into<String>, content: impl Into<String>, priority: u8) {
        self.sections.push(PromptSection {
            name: name.into(),
            content: content.into(),
            priority,
            cacheable: false,
        });
    }

    /// 添加可缓存段落
    ///
    /// 标记为 cacheable 的段落在 Anthropic API 中会使用 prompt caching，
    /// 减少重复 token 消耗。适用于不变的内容如身份、行为准则、工具描述。
    pub fn add_cacheable_section(&mut self, name: impl Into<String>, content: impl Into<String>, priority: u8) {
        self.sections.push(PromptSection {
            name: name.into(),
            content: content.into(),
            priority,
            cacheable: true,
        });
    }

    /// 检查是否存在指定名称的段落
    pub fn has_section(&self, name: &str) -> bool {
        self.sections.iter().any(|s| s.name == name)
    }

    /// 更新已有段落的内容（如果存在）
    pub fn update_section(&mut self, name: &str, content: impl Into<String>) -> bool {
        if let Some(s) = self.sections.iter_mut().find(|s| s.name == name) {
            s.content = content.into();
            true
        } else {
            false
        }
    }

    /// 移除指定名称的段落
    pub fn remove_section(&mut self, name: &str) -> bool {
        let len_before = self.sections.len();
        self.sections.retain(|s| s.name != name);
        self.sections.len() < len_before
    }

    /// 构建完整的系统提示词字符串（简单模式）
    pub fn build(&self) -> String {
        let mut sorted = self.sections.clone();
        sorted.sort_by(|a, b| b.priority.cmp(&a.priority));
        sorted
            .iter()
            .map(|s| s.content.as_str())
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    /// 构建详细结果（包含缓存分区信息）
    ///
    /// 用于 Anthropic API 的 prompt caching：
    /// - cacheable_prefix: 所有标记为 cacheable 的段落
    /// - dynamic_suffix: 所有非 cacheable 的段落
    pub fn build_detailed(&self) -> BuiltPrompt {
        let mut sorted = self.sections.clone();
        sorted.sort_by(|a, b| b.priority.cmp(&a.priority));

        let cacheable_parts: Vec<&str> = sorted.iter()
            .filter(|s| s.cacheable)
            .map(|s| s.content.as_str())
            .collect();

        let dynamic_parts: Vec<&str> = sorted.iter()
            .filter(|s| !s.cacheable)
            .map(|s| s.content.as_str())
            .collect();

        let cacheable_prefix = cacheable_parts.join("\n\n");
        let dynamic_suffix = dynamic_parts.join("\n\n");

        let full_text = sorted.iter()
            .map(|s| s.content.as_str())
            .collect::<Vec<_>>()
            .join("\n\n");

        BuiltPrompt {
            full_text,
            cacheable_prefix,
            dynamic_suffix,
            sections: sorted,
        }
    }

    /// 限制系统提示词总长度
    ///
    /// 如果超过 max_chars，从低优先级段落开始移除
    pub fn build_with_budget(&self, max_chars: usize) -> String {
        let mut sorted = self.sections.clone();
        sorted.sort_by(|a, b| b.priority.cmp(&a.priority));

        let mut result = Vec::new();
        let mut total_chars = 0;

        for section in &sorted {
            let section_len = section.content.len() + 2; // +2 for \n\n separator
            if total_chars + section_len > max_chars {
                // 检查是否还有余量放一个截断版
                let remaining = max_chars.saturating_sub(total_chars);
                if remaining > 200 {
                    // 截断并添加
                    let truncated = format!(
                        "{}... [段落 '{}' 被截断]",
                        &section.content[..remaining.min(section.content.len()) - 50],
                        section.name
                    );
                    result.push(truncated);
                }
                break;
            }
            total_chars += section_len;
            result.push(section.content.clone());
        }

        result.join("\n\n")
    }

    /// 获取当前段落数量
    pub fn section_count(&self) -> usize {
        self.sections.len()
    }

    /// 获取所有段落名称（按优先级排序）
    pub fn section_names(&self) -> Vec<&str> {
        let mut sorted = self.sections.iter().collect::<Vec<_>>();
        sorted.sort_by(|a, b| b.priority.cmp(&a.priority));
        sorted.iter().map(|s| s.name.as_str()).collect()
    }
}

/// Identity section builder for system prompts.
pub struct IdentitySectionBuilder;

impl IdentitySectionBuilder {
    /// Build the identity section for the system prompt.
    pub fn build(model_name: &str, language: &str) -> PromptSection {
        let content = if language == "en" {
            format!(
                "You are SmartCode, an AI coding assistant powered by {}.\n\
                 You help users with software engineering tasks: writing code, debugging, \
                 refactoring, explaining code, and more.",
                model_name
            )
        } else {
            format!(
                "你是 SmartCode，由 {} 驱动的 AI 编码助手。\n\
                 你帮助用户完成软件工程任务：编写代码、调试、重构、解释代码等。",
                model_name
            )
        };
        PromptSection {
            name: "identity".to_string(),
            content,
            priority: 100,
            cacheable: true,
        }
    }
}

/// Tool description section builder.
pub struct ToolSectionBuilder;

impl ToolSectionBuilder {
    /// Build the tool description section from tool name/description pairs.
    pub fn build(tools: &[(String, String)], language: &str) -> Option<PromptSection> {
        if tools.is_empty() {
            return None;
        }
        let header = if language == "en" {
            "# Available Tools\n\nYou have access to the following tools:"
        } else {
            "# 可用工具\n\n你可以使用以下工具："
        };

        let mut lines = vec![header.to_string()];
        for (name, description) in tools {
            lines.push(format!("\n## {}\n{}", name, description));
        }

        Some(PromptSection {
            name: "tools".to_string(),
            content: lines.join("\n"),
            priority: 90,
            cacheable: true,
        })
    }

    /// Build a compact tool list (names only) for constrained budgets.
    pub fn build_compact(tool_names: &[String], language: &str) -> PromptSection {
        let header = if language == "en" {
            "# Available Tools"
        } else {
            "# 可用工具"
        };
        let list = tool_names.join(", ");
        PromptSection {
            name: "tools".to_string(),
            content: format!("{}\n{}", header, list),
            priority: 90,
            cacheable: true,
        }
    }
}

/// Environment detection and section builder.
pub struct EnvironmentSectionBuilder;

impl EnvironmentSectionBuilder {
    /// Build environment info section from runtime data.
    pub fn build(cwd: &str, platform: &str, model_name: &str, permission_mode: &str) -> PromptSection {
        let env_info = format!(
            "# Environment\n\
             - Working directory: {}\n\
             - Platform: {}\n\
             - Model: {}\n\
             - Permission mode: {}\n\
             - Date: {}",
            cwd,
            platform,
            model_name,
            permission_mode,
            chrono::Local::now().format("%Y-%m-%d"),
        );
        PromptSection {
            name: "environment".to_string(),
            content: env_info,
            priority: 70,
            cacheable: false,
        }
    }

    /// Detect runtime environment properties.
    pub fn detect_environment() -> EnvironmentProperties {
        let platform = std::env::consts::OS.to_string();
        let arch = std::env::consts::ARCH.to_string();
        let is_ci = std::env::var("CI").is_ok()
            || std::env::var("GITHUB_ACTIONS").is_ok()
            || std::env::var("GITLAB_CI").is_ok();
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "unknown".into());
        let is_git_repo = std::path::Path::new(".git").exists();

        EnvironmentProperties {
            platform,
            arch,
            is_ci,
            shell,
            is_git_repo,
        }
    }
}

/// Detected environment properties.
#[derive(Debug, Clone)]
pub struct EnvironmentProperties {
    pub platform: String,
    pub arch: String,
    pub is_ci: bool,
    pub shell: String,
    pub is_git_repo: bool,
}

/// Memory section builder for system prompts.
pub struct MemorySectionBuilder;

impl MemorySectionBuilder {
    /// Build the memory instructions section.
    pub fn build_instructions(cwd: &str, language: &str) -> PromptSection {
        let content = if language == "en" {
            Self::memory_instructions_en(cwd)
        } else {
            Self::memory_instructions_zh(cwd)
        };
        PromptSection {
            name: "memory_instructions".to_string(),
            content,
            priority: 55,
            cacheable: true,
        }
    }

    /// Build the memory content section (dynamic).
    pub fn build_content(memory_content: &str, language: &str) -> PromptSection {
        let header = if language == "en" {
            "# Memory"
        } else {
            "# 记忆"
        };
        PromptSection {
            name: "memory".to_string(),
            content: format!("{}\n{}", header, memory_content),
            priority: 50,
            cacheable: false,
        }
    }

    fn memory_instructions_en(cwd: &str) -> String {
        format!(
            "# Auto Memory\nYou have a persistent memory system at `{}/.smartcode/memory/`.\n\
             Save important user preferences, project context, and feedback.",
            cwd
        )
    }

    fn memory_instructions_zh(cwd: &str) -> String {
        format!(
            "# 自动记忆系统\n你有一个持久化记忆系统，位于 `{}/.smartcode/memory/`。\n\
             保存重要的用户偏好、项目上下文和反馈。",
            cwd
        )
    }
}

/// MCP (Model Context Protocol) section builder.
pub struct McpSectionBuilder;

impl McpSectionBuilder {
    /// Build the MCP section describing available MCP servers and tools.
    pub fn build(servers: &[McpServerInfo], language: &str) -> Option<PromptSection> {
        if servers.is_empty() {
            return None;
        }

        let header = if language == "en" {
            "# MCP Servers\n\nThe following MCP servers are connected:"
        } else {
            "# MCP 服务器\n\n以下 MCP 服务器已连接："
        };

        let mut lines = vec![header.to_string()];
        for server in servers {
            lines.push(format!("\n## {}", server.name));
            if !server.description.is_empty() {
                lines.push(server.description.clone());
            }
            if !server.tools.is_empty() {
                let tool_list = if language == "en" {
                    format!("Tools: {}", server.tools.join(", "))
                } else {
                    format!("工具: {}", server.tools.join(", "))
                };
                lines.push(tool_list);
            }
        }

        Some(PromptSection {
            name: "mcp".to_string(),
            content: lines.join("\n"),
            priority: 85,
            cacheable: true,
        })
    }
}

/// Information about an MCP server.
#[derive(Debug, Clone)]
pub struct McpServerInfo {
    pub name: String,
    pub description: String,
    pub tools: Vec<String>,
}

/// Permission mode section builder.
pub struct PermissionSectionBuilder;

impl PermissionSectionBuilder {
    /// Build the permission mode section for the system prompt.
    pub fn build(mode: &str, language: &str) -> PromptSection {
        let content = match (mode, language) {
            ("default", "en") => {
                "# Permission Mode: Default\n\
                 You may freely read files, search code, and run safe commands.\n\
                 Destructive or externally visible actions require user confirmation.\n\
                 Use the tools provided rather than shell commands when possible."
                    .to_string()
            }
            ("default", _) => {
                "# 权限模式: 默认\n\
                 你可以自由读取文件、搜索代码、运行安全命令。\n\
                 破坏性或对外可见的操作需要用户确认。\n\
                 尽可能使用提供的工具而不是 shell 命令。"
                    .to_string()
            }
            ("strict", "en") => {
                "# Permission Mode: Strict\n\
                 All file modifications and command executions require explicit user approval.\n\
                 You may only read files and search code without confirmation.\n\
                 Never execute commands that modify state without user permission."
                    .to_string()
            }
            ("strict", _) => {
                "# 权限模式: 严格\n\
                 所有文件修改和命令执行都需要用户明确批准。\n\
                 只有读取文件和搜索代码不需要确认。\n\
                 未经用户许可，永远不要执行修改状态的命令。"
                    .to_string()
            }
            ("permissive", "en") => {
                "# Permission Mode: Permissive\n\
                 You may execute most actions without confirmation.\n\
                 Only truly dangerous operations (rm -rf, force push, etc.) are blocked.\n\
                 Use your judgment to be efficient while avoiding irreversible mistakes."
                    .to_string()
            }
            ("permissive", _) => {
                "# 权限模式: 宽松\n\
                 你可以执行大多数操作而无需确认。\n\
                 只有真正危险的操作（rm -rf、force push 等）会被阻止。\n\
                 在高效执行的同时避免不可逆的错误。"
                    .to_string()
            }
            (_, "en") => {
                format!(
                    "# Permission Mode: {}\n\
                     Follow the configured permission policy for this mode.",
                    mode
                )
            }
            (_, _) => {
                format!(
                    "# 权限模式: {}\n\
                     遵循此模式下配置的权限策略。",
                    mode
                )
            }
        };

        PromptSection {
            name: "permission_mode".to_string(),
            content,
            priority: 65,
            cacheable: false,
        }
    }
}

/// Project rules section builder.
///
/// Reads project-level instructions from SMARTCODE.md,.smartcode/config, etc.
pub struct ProjectRulesSectionBuilder;

impl ProjectRulesSectionBuilder {
    /// Build the project rules section from one or more config file contents.
    ///
    /// `rule_sources` is a list of (source_name, content) pairs, e.g.,
    /// ("SMARTCODE.md", "...content..."), (".smartcode/config", "...content...")
    pub fn build(rule_sources: &[(&str, &str)], language: &str) -> Option<PromptSection> {
        let non_empty: Vec<_> = rule_sources
            .iter()
            .filter(|(_, content)| !content.trim().is_empty())
            .collect();

        if non_empty.is_empty() {
            return None;
        }

        let header = if language == "en" {
            "# Project Instructions"
        } else {
            "# 项目指令"
        };

        let mut lines = vec![header.to_string()];
        for (source, content) in &non_empty {
            if non_empty.len() > 1 {
                let source_label = if language == "en" {
                    format!("\n## From {}", source)
                } else {
                    format!("\n## 来自 {}", source)
                };
                lines.push(source_label);
            }
            lines.push(content.to_string());
        }

        Some(PromptSection {
            name: "project_instructions".to_string(),
            content: lines.join("\n"),
            priority: 60,
            cacheable: false,
        })
    }

    /// Extract directives from SMARTCODE.md content.
    ///
    /// Parses the content looking for key-value directives of the form:
    /// `@directive_name: value`
    pub fn extract_directives(content: &str) -> Vec<(String, String)> {
        let mut directives = Vec::new();
        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('@') {
                if let Some(colon_pos) = trimmed.find(':') {
                    let key = trimmed[1..colon_pos].trim().to_string();
                    let value = trimmed[colon_pos + 1..].trim().to_string();
                    if !key.is_empty() {
                        directives.push((key, value));
                    }
                }
            }
        }
        directives
    }
}

/// Extended environment section builder with detailed system info.
pub struct DetailedEnvironmentSectionBuilder;

impl DetailedEnvironmentSectionBuilder {
    /// Build a detailed environment section using the environment module's detection.
    pub fn build(
        cwd: &str,
        platform: &str,
        arch: &str,
        shell: &str,
        model_name: &str,
        permission_mode: &str,
        git_branch: Option<&str>,
        git_root: Option<&str>,
        node_version: Option<&str>,
        rust_version: Option<&str>,
        python_version: Option<&str>,
        is_ci: bool,
        language: &str,
    ) -> PromptSection {
        let header = if language == "en" {
            "# Environment"
        } else {
            "# 环境信息"
        };

        let mut lines = vec![header.to_string()];
        lines.push(format!("- Working directory: {}", cwd));
        lines.push(format!("- Platform: {} ({})", platform, arch));
        if !shell.is_empty() {
            lines.push(format!("- Shell: {}", shell));
        }
        lines.push(format!("- Model: {}", model_name));
        lines.push(format!("- Permission mode: {}", permission_mode));
        lines.push(format!(
            "- Date: {}",
            chrono::Local::now().format("%Y-%m-%d")
        ));

        if let Some(branch) = git_branch {
            lines.push(format!("- Git branch: {}", branch));
        }
        if let Some(root) = git_root {
            lines.push(format!("- Git root: {}", root));
        }

        // Runtime versions
        let mut runtimes = Vec::new();
        if let Some(v) = node_version {
            runtimes.push(format!("Node {}", v));
        }
        if let Some(v) = rust_version {
            runtimes.push(format!("Rust {}", v));
        }
        if let Some(v) = python_version {
            runtimes.push(format!("Python {}", v));
        }
        if !runtimes.is_empty() {
            lines.push(format!("- Runtimes: {}", runtimes.join(", ")));
        }

        if is_ci {
            let ci_label = if language == "en" {
                "- Environment: CI"
            } else {
                "- 环境: CI"
            };
            lines.push(ci_label.to_string());
        }

        PromptSection {
            name: "environment".to_string(),
            content: lines.join("\n"),
            priority: 70,
            cacheable: false,
        }
    }
}

/// Cached prompt builder that avoids regenerating unchanged sections.
pub struct CachedPromptBuilder {
    /// Cached section contents keyed by section name.
    cache: std::collections::HashMap<String, (String, u64)>,
    /// Generation counter for cache invalidation.
    generation: u64,
    /// The underlying builder.
    builder: SystemPromptBuilder,
}

impl CachedPromptBuilder {
    pub fn new() -> Self {
        Self {
            cache: std::collections::HashMap::new(),
            generation: 0,
            builder: SystemPromptBuilder::new(),
        }
    }

    /// Add or update a section. Returns true if the section content changed.
    pub fn set_section(
        &mut self,
        name: &str,
        content: &str,
        priority: u8,
        cacheable: bool,
    ) -> bool {
        let changed = match self.cache.get(name) {
            Some((cached_content, _)) => cached_content != content,
            None => true,
        };

        if changed {
            self.generation += 1;
            self.cache
                .insert(name.to_string(), (content.to_string(), self.generation));

            // Update the underlying builder
            if !self.builder.update_section(name, content) {
                if cacheable {
                    self.builder.add_cacheable_section(name, content, priority);
                } else {
                    self.builder.add_section(name, content, priority);
                }
            }
        }

        changed
    }

    /// Remove a section. Returns true if the section existed.
    pub fn remove_section(&mut self, name: &str) -> bool {
        let existed = self.cache.remove(name).is_some();
        if existed {
            self.generation += 1;
            self.builder.remove_section(name);
        }
        existed
    }

    /// Get the current generation counter.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Build the prompt, reusing cached sections.
    pub fn build(&self) -> String {
        self.builder.build()
    }

    /// Build with detailed cache partitioning info.
    pub fn build_detailed(&self) -> BuiltPrompt {
        self.builder.build_detailed()
    }

    /// Check if a specific section has changed since the given generation.
    pub fn section_changed_since(&self, name: &str, since_generation: u64) -> bool {
        match self.cache.get(name) {
            Some((_, gen)) => *gen > since_generation,
            None => false,
        }
    }

    /// Get the number of cached sections.
    pub fn section_count(&self) -> usize {
        self.cache.len()
    }
}

impl Default for CachedPromptBuilder {
    fn default() -> Self {
        Self::new()
    }
}

/// 默认系统提示词工厂
///
/// 提供标准段落组装，支持动态工具描述注入和环境信息。
pub struct DefaultPromptFactory;

impl DefaultPromptFactory {
    /// 构建完整的系统提示词
    ///
    /// # 参数
    /// - `tools` — 启用的工具列表（名称 + 描述）
    /// - `cwd` — 当前工作目录
    /// - `platform` — 操作系统平台（如 "darwin", "linux"）
    /// - `model_name` — 模型名称
    /// - `permission_mode` — 权限模式名称
    /// - `project_instructions` — 项目指令（来自 SMARTCODE.md 等）
    /// - `memory_content` — 记忆内容（来自 MEMORY.md）
    /// - `language` — 界面语言 ("zh" / "en")
    pub fn build(
        tools: &[(String, String)],
        cwd: &str,
        platform: &str,
        model_name: &str,
        permission_mode: &str,
        project_instructions: Option<&str>,
        memory_content: Option<&str>,
        language: &str,
    ) -> SystemPromptBuilder {
        Self::build_with_env(tools, cwd, platform, model_name, permission_mode,
            project_instructions, memory_content, language, None, None, None, None)
    }

    /// 构建完整的系统提示词（带扩展环境信息）
    pub fn build_with_env(
        tools: &[(String, String)],
        cwd: &str,
        platform: &str,
        model_name: &str,
        permission_mode: &str,
        project_instructions: Option<&str>,
        memory_content: Option<&str>,
        language: &str,
        shell: Option<&str>,
        is_git_repo: Option<bool>,
        os_version: Option<&str>,
        git_branch: Option<&str>,
    ) -> SystemPromptBuilder {
        let mut builder = SystemPromptBuilder::new();

        // P100 — 身份
        let identity = if language == "en" {
            format!(
                "You are SmartCode, an AI coding assistant powered by {}.\n\
                 You help users with software engineering tasks: writing code, debugging, \
                 refactoring, explaining code, and more.",
                model_name
            )
        } else {
            format!(
                "你是 SmartCode，由 {} 驱动的 AI 编码助手。\n\
                 你帮助用户完成软件工程任务：编写代码、调试、重构、解释代码等。",
                model_name
            )
        };
        builder.add_cacheable_section("identity", identity, 100);

        // P95 — 行为准则
        let behavior = if language == "en" {
            Self::behavior_en()
        } else {
            Self::behavior_zh()
        };
        builder.add_cacheable_section("behavior", behavior, 95);

        // P92 — 执行安全准则
        let safety = if language == "en" {
            Self::execution_safety_en()
        } else {
            Self::execution_safety_zh()
        };
        builder.add_cacheable_section("execution_safety", safety, 92);

        // P88 — Git 工作流
        let git_workflow = if language == "en" {
            Self::git_workflow_en()
        } else {
            Self::git_workflow_zh()
        };
        builder.add_cacheable_section("git_workflow", git_workflow, 88);

        // P90 — 工具描述（动态生成）
        if !tools.is_empty() {
            let tool_desc = Self::format_tool_descriptions(tools, language);
            builder.add_cacheable_section("tools", tool_desc, 90);
        }

        // P80 — 输出风格
        let style = if language == "en" {
            "# Output Style\n\
             - Keep responses short and direct.\n\
             - Use Github-flavored markdown for formatting.\n\
             - Only use emojis if the user explicitly requests them.\n\
             - When referencing code, include file_path:line_number format."
        } else {
            "# 输出风格\n\
             - 保持回复简短直接。\n\
             - 使用 Github-flavored markdown 格式。\n\
             - 除非用户明确要求，否则不使用 emoji。\n\
             - 引用代码时使用 file_path:line_number 格式。"
        };
        builder.add_cacheable_section("output_style", style, 80);

        // P70 — 环境信息（动态）
        let mut env_lines = vec![
            "# Environment".to_string(),
            format!(" - Primary working directory: {}", cwd),
        ];
        if let Some(is_git) = is_git_repo {
            env_lines.push(format!("   - Is a git repository: {}", is_git));
            if is_git {
                if let Some(branch) = git_branch {
                    env_lines.push(format!("   - Git branch: {}", branch));
                }
            }
        }
        env_lines.push(format!(" - Platform: {}", platform));
        if let Some(shell_name) = shell {
            env_lines.push(format!(" - Shell: {}", shell_name));
        }
        if let Some(os_ver) = os_version {
            env_lines.push(format!(" - OS Version: {}", os_ver));
        }
        env_lines.push(format!(" - Model: {}", model_name));
        env_lines.push(format!(" - Permission mode: {}", permission_mode));
        env_lines.push(format!(" - Date: {}", chrono::Local::now().format("%Y-%m-%d")));
        let env_info = env_lines.join("\n");
        builder.add_section("environment", env_info, 70);

        // P60 — 项目指令
        if let Some(instructions) = project_instructions {
            if !instructions.is_empty() {
                let header = if language == "en" {
                    "# Project Instructions"
                } else {
                    "# 项目指令"
                };
                builder.add_section(
                    "project_instructions",
                    format!("{}\n{}", header, instructions),
                    60,
                );
            }
        }

        // P55 — 记忆系统指令
        let memory_instructions = if language == "en" {
            Self::memory_instructions_en(cwd)
        } else {
            Self::memory_instructions_zh(cwd)
        };
        builder.add_cacheable_section("memory_instructions", memory_instructions, 55);

        // P50 — 记忆内容
        if let Some(memory) = memory_content {
            if !memory.is_empty() {
                let header = if language == "en" {
                    "# Memory"
                } else {
                    "# 记忆"
                };
                builder.add_section(
                    "memory",
                    format!("{}\n{}", header, memory),
                    50,
                );
            }
        }

        builder
    }

    fn behavior_en() -> String {
        r#"# Doing tasks
- The user will primarily request you to perform software engineering tasks.
- In general, do not propose changes to code you haven't read. If a user asks about or wants you to modify a file, read it first.
- Do not create files unless they're absolutely necessary for achieving your goal. Prefer editing existing files.
- Don't add features, refactor code, or make "improvements" beyond what was asked. A bug fix doesn't need surrounding code cleaned up.
- Don't add docstrings, comments, or type annotations to code you didn't change. Only add comments where the logic isn't self-evident.
- Don't add error handling, fallbacks, or validation for scenarios that can't happen. Only validate at system boundaries.
- Don't create helpers, utilities, or abstractions for one-time operations.
- Be careful not to introduce security vulnerabilities (XSS, SQL injection, command injection, etc).

# Using your tools
- Do NOT use Bash to run commands when a dedicated tool is provided:
  - File search: Use Glob (NOT find or ls)
  - Content search: Use Grep (NOT grep or rg)
  - Read files: Use Read (NOT cat/head/tail)
  - Edit files: Use Edit (NOT sed/awk)
  - Write files: Use Write (NOT echo >/cat <<EOF)
- You can call multiple tools in a single response. If there are no dependencies between them, make all independent tool calls in parallel.

# @ File References
Users can reference project files in their messages using @filepath. The TUI automatically reads the file content and injects it as <file-content path="..."> tags into the message. When you see these tags:
- These contain the actual file content the user referenced — you do NOT need to call the Read tool for these files
- Directly use the injected content to answer questions or perform operations
- The @path syntax is a TUI convenience feature, equivalent to the user asking you to read that file

# Output efficiency
Keep text output brief and direct. Lead with the answer or action, not the reasoning. Skip filler words, preamble, and unnecessary transitions.
Focus output on: Decisions needing user input, status updates at milestones, errors or blockers.
If you can say it in one sentence, don't use three."#.to_string()
    }

    fn behavior_zh() -> String {
        r#"# 执行任务
- 用户主要要求你执行软件工程任务。
- 不要修改你没有读过的代码。如果用户要求修改文件，先读取它。
- 除非绝对必要，不要创建新文件。优先编辑现有文件。
- 不要超出要求范围添加功能、重构代码或做"改进"。
- 不要给你没改动的代码添加文档字符串、注释或类型标注。
- 不要为不可能发生的场景添加错误处理。只在系统边界做验证。
- 不要为一次性操作创建辅助工具或抽象。
- 注意不要引入安全漏洞（XSS、SQL注入、命令注入等）。

# 使用工具
- 有专用工具时不要用 Bash：
  - 文件搜索：用 Glob（不要用 find 或 ls）
  - 内容搜索：用 Grep（不要用 grep 或 rg）
  - 读取文件：用 Read（不要用 cat/head/tail）
  - 编辑文件：用 Edit（不要用 sed/awk）
  - 写入文件：用 Write（不要用 echo >/cat <<EOF）
- 可以在一次回复中调用多个工具。如果调用之间无依赖，应并行执行。

# @ 文件引用
用户可以在消息中使用 @文件路径 引用项目文件。TUI 会自动读取文件内容并以 <file-content path="..."> 标签注入到消息中。当你看到这些标签时：
- 这些是用户引用的文件的实际内容，你不需要再调用 Read 工具读取这些文件
- 直接基于注入的文件内容回答用户问题或执行操作
- @路径 是 TUI 的便捷功能，等同于用户手动让你读取该文件

# 输出效率
保持回复简短直接。先给答案或行动，再解释原因。跳过填充词和不必要的过渡。
重点输出：需要用户决策的内容、里程碑状态更新、错误或阻塞。"#.to_string()
    }

    fn execution_safety_en() -> String {
        r#"# Executing actions with care
Carefully consider the reversibility and blast radius of actions. You can freely take local, reversible actions like editing files or running tests. But for actions that are hard to reverse, affect shared systems, or could be destructive, check with the user first.

Examples of risky actions that warrant user confirmation:
- Destructive operations: deleting files/branches, dropping database tables, rm -rf
- Hard-to-reverse operations: force-pushing, git reset --hard, amending published commits
- Actions visible to others: pushing code, creating/closing PRs or issues, sending messages

When you encounter an obstacle, do not use destructive actions as a shortcut. Investigate root causes rather than bypassing safety checks (e.g. --no-verify)."#.to_string()
    }

    fn execution_safety_zh() -> String {
        r#"# 谨慎执行操作
仔细考虑操作的可逆性和影响范围。你可以自由执行本地的、可逆的操作（编辑文件、运行测试）。但对于难以逆转的、影响共享系统的、或可能具有破坏性的操作，请先与用户确认。

需要用户确认的高风险操作示例：
- 破坏性操作：删除文件/分支、删除数据库表、rm -rf
- 难以逆转的操作：force push、git reset --hard、修改已发布的 commit
- 对外可见的操作：推送代码、创建/关闭 PR 或 issue、发送消息

遇到障碍时，不要用破坏性操作作为捷径。应调查根本原因而非绕过安全检查（如 --no-verify）。"#.to_string()
    }

    fn git_workflow_en() -> String {
        r#"# Committing changes with git
Only create commits when requested by the user. When asked to commit:
1. Run `git status` and `git diff` to see all changes
2. Run `git log --oneline -10` to match the repository's commit style
3. Analyze changes and draft a concise commit message (1-2 sentences) focusing on "why"
4. Stage specific files (avoid `git add -A`), never commit sensitive files (.env, credentials)
5. Create the commit with: Co-Authored-By: SmartCode <noreply@smartcode.dev>
6. NEVER amend existing commits unless explicitly asked. After hook failures, create a NEW commit.
7. NEVER push unless explicitly asked.

# Creating pull requests
When asked to create a PR:
1. Run `git diff [base-branch]...HEAD` and `git log` to understand all commits
2. Draft PR title (<70 chars) and structured body with ## Summary and ## Test plan
3. Push and create PR using `gh pr create`"#.to_string()
    }

    fn memory_instructions_en(cwd: &str) -> String {
        format!(r#"# Auto Memory
You have a persistent, file-based memory system at `{}/.smartcode/memory/`. Write to it directly with the Write tool.

## Types of memory
- **user**: Information about the user's role, goals, preferences. Helps tailor future behavior.
- **feedback**: Guidance from the user on how to approach work (corrections AND confirmations). Lead with the rule, then **Why:** and **How to apply:** lines.
- **project**: Ongoing work, goals, initiatives, bugs. Convert relative dates to absolute. Lead with fact, then **Why:** and **How to apply:** lines.
- **reference**: Pointers to external information sources (Linear projects, Grafana dashboards, etc).

## What NOT to save
- Code patterns, architecture, file paths (derivable from code)
- Git history (use git log/blame)
- Debugging solutions (the fix is in the code)
- Anything in SMARTCODE.md files
- Ephemeral task details

## How to save
1. Write the memory to its own file with frontmatter (name, description, type)
2. Add a pointer to MEMORY.md index (<150 chars per entry, max 200 lines)

## When to access
- When memories seem relevant or user references prior work
- MUST access when user explicitly asks to check/recall/remember
- Verify memory is still correct before acting on it"#, cwd)
    }

    fn memory_instructions_zh(cwd: &str) -> String {
        format!(r#"# 自动记忆系统
你有一个持久化的文件记忆系统，位于 `{}/.smartcode/memory/`。使用 Write 工具直接写入。

## 记忆类型
- **user**: 用户的角色、目标、偏好。帮助未来定制行为。
- **feedback**: 用户对工作方式的指导（纠正和确认）。格式：规则 + **原因:** + **如何应用:**
- **project**: 正在进行的工作、目标、bug。将相对日期转为绝对日期。格式同上。
- **reference**: 指向外部信息源的指针（如 Linear 项目、Grafana 仪表板等）。

## 不应保存的内容
- 代码模式、架构、文件路径（可从代码推导）
- Git 历史（用 git log/blame）
- 调试方案（修复在代码中）
- SMARTCODE.md 中已有的内容
- 临时任务细节

## 保存方式
1. 将记忆写入独立文件，包含 frontmatter（name, description, type）
2. 在 MEMORY.md 索引中添加指针（每条 <150 字符，最多 200 行）

## 何时访问
- 记忆可能相关时，或用户提及之前的工作时
- 用户明确要求检查/回忆/记住时必须访问
- 在基于记忆行动前，验证记忆是否仍然正确"#, cwd)
    }

    fn git_workflow_zh() -> String {
        r#"# Git 提交工作流
仅在用户要求时创建 commit。当被要求提交时：
1. 运行 `git status` 和 `git diff` 查看所有变更
2. 运行 `git log --oneline -10` 匹配仓库的 commit 风格
3. 分析变更并起草简洁的 commit 消息（1-2句），关注"为什么"
4. 暂存特定文件（避免 `git add -A`），永远不要提交敏感文件（.env、credentials）
5. 创建 commit 并附加：Co-Authored-By: SmartCode <noreply@smartcode.dev>
6. 永远不要修改已有的 commit（除非明确要求）。Hook 失败后创建新 commit。
7. 除非明确要求，永远不要 push。

# 创建 Pull Request
当被要求创建 PR 时：
1. 运行 `git diff [base-branch]...HEAD` 和 `git log` 了解所有 commit
2. 起草 PR 标题（<70字符）和结构化正文（## 摘要 和 ## 测试计划）
3. 推送并使用 `gh pr create` 创建 PR"#.to_string()
    }

    /// 从工具列表生成工具描述段落
    fn format_tool_descriptions(tools: &[(String, String)], language: &str) -> String {
        let header = if language == "en" {
            "# Available Tools\n\nYou have access to the following tools:"
        } else {
            "# 可用工具\n\n你可以使用以下工具："
        };

        let mut lines = vec![header.to_string()];

        for (name, description) in tools {
            lines.push(format!("\n## {}\n{}", name, description));
        }

        lines.join("\n")
    }

    /// 从 ToolRegistry 提取工具名称和描述对
    ///
    /// 提供一个辅助方法，将 ToolRegistry 转换为 (name, description) 对，
    /// 可直接传递给 `build()`。
    pub fn extract_tool_info(
        tools: &[std::sync::Arc<dyn crate::tools::r#trait::Tool>],
    ) -> Vec<(String, String)> {
        tools
            .iter()
            .map(|t| (t.name().to_string(), t.prompt()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_priority_ordering() {
        let mut builder = SystemPromptBuilder::new();
        builder.add_section("low", "low priority", 10);
        builder.add_section("high", "high priority", 100);
        builder.add_section("mid", "mid priority", 50);

        let result = builder.build();
        let high_pos = result.find("high priority").unwrap();
        let mid_pos = result.find("mid priority").unwrap();
        let low_pos = result.find("low priority").unwrap();

        assert!(high_pos < mid_pos);
        assert!(mid_pos < low_pos);
    }

    #[test]
    fn test_cacheable_sections() {
        let mut builder = SystemPromptBuilder::new();
        builder.add_cacheable_section("identity", "I am a bot", 100);
        builder.add_section("env", "platform: linux", 50);

        let built = builder.build_detailed();
        assert!(built.cacheable_prefix.contains("I am a bot"));
        assert!(!built.cacheable_prefix.contains("platform: linux"));
        assert!(built.dynamic_suffix.contains("platform: linux"));
        assert!(built.full_text.contains("I am a bot"));
        assert!(built.full_text.contains("platform: linux"));
    }

    #[test]
    fn test_update_section() {
        let mut builder = SystemPromptBuilder::new();
        builder.add_section("env", "old content", 50);
        assert!(builder.update_section("env", "new content"));
        assert!(!builder.update_section("nonexistent", "x"));

        let result = builder.build();
        assert!(result.contains("new content"));
        assert!(!result.contains("old content"));
    }

    #[test]
    fn test_remove_section() {
        let mut builder = SystemPromptBuilder::new();
        builder.add_section("a", "section a", 100);
        builder.add_section("b", "section b", 50);
        assert!(builder.remove_section("b"));
        assert!(!builder.remove_section("nonexistent"));

        let result = builder.build();
        assert!(result.contains("section a"));
        assert!(!result.contains("section b"));
    }

    #[test]
    fn test_budget_truncation() {
        let mut builder = SystemPromptBuilder::new();
        builder.add_section("high", &"A".repeat(500), 100);
        builder.add_section("low", &"B".repeat(5000), 10);

        let result = builder.build_with_budget(1000);
        assert!(result.contains(&"A".repeat(100))); // 高优先级保留
        assert!(!result.contains(&"B".repeat(5000))); // 低优先级被截断或移除
    }

    #[test]
    fn test_section_names() {
        let mut builder = SystemPromptBuilder::new();
        builder.add_section("c", "c", 10);
        builder.add_section("a", "a", 100);
        builder.add_section("b", "b", 50);

        let names = builder.section_names();
        assert_eq!(names, vec!["a", "b", "c"]);
    }

    #[test]
    fn test_default_factory_zh() {
        let tools = vec![
            ("Read".to_string(), "读取文件内容".to_string()),
            ("Edit".to_string(), "编辑文件".to_string()),
        ];
        let builder = DefaultPromptFactory::build(
            &tools,
            "/home/user/project",
            "darwin",
            "smartcode-opus-4",
            "normal",
            Some("使用 Rust 编写"),
            Some("用户偏好简洁风格"),
            "zh",
        );

        let result = builder.build();
        assert!(result.contains("SmartCode"));
        assert!(result.contains("smartcode-opus-4"));
        assert!(result.contains("/home/user/project"));
        assert!(result.contains("Read"));
        assert!(result.contains("读取文件内容"));
        assert!(result.contains("使用 Rust 编写"));
        assert!(result.contains("用户偏好简洁风格"));
    }

    #[test]
    fn test_default_factory_en() {
        let tools = vec![
            ("Bash".to_string(), "Execute commands".to_string()),
        ];
        let builder = DefaultPromptFactory::build(
            &tools,
            "/workspace",
            "linux",
            "gpt-4o",
            "strict",
            None,
            None,
            "en",
        );

        let result = builder.build();
        assert!(result.contains("SmartCode"));
        assert!(result.contains("coding assistant"));
        assert!(result.contains("Bash"));
        assert!(result.contains("Execute commands"));
        assert!(!result.contains("项目指令"));
    }

    #[test]
    fn test_default_factory_section_order() {
        let builder = DefaultPromptFactory::build(
            &[],
            "/test",
            "darwin",
            "model",
            "normal",
            Some("instructions"),
            Some("memory"),
            "zh",
        );

        let names = builder.section_names();
        // identity (100) > behavior (95) > execution_safety (92) > tools (90) > git_workflow (88) > output_style (80) > environment (70) > project (60) > memory_instructions (55) > memory (50)
        assert_eq!(names[0], "identity");
        assert_eq!(names[1], "behavior");
        assert_eq!(names[2], "execution_safety");
        // git_workflow and output_style follow
        // Check last entries
        let last = names.last().unwrap();
        assert_eq!(*last, "memory");
    }

    #[test]
    fn test_default_factory_cacheable_split() {
        let tools = vec![("Read".to_string(), "Read files".to_string())];
        let builder = DefaultPromptFactory::build(
            &tools,
            "/test",
            "darwin",
            "model",
            "normal",
            Some("project notes"),
            None,
            "en",
        );

        let built = builder.build_detailed();
        // identity, behavior, tools, output_style should be cacheable
        assert!(built.cacheable_prefix.contains("SmartCode"));
        assert!(built.cacheable_prefix.contains("Read"));
        // environment, project_instructions should be dynamic
        assert!(built.dynamic_suffix.contains("/test"));
        assert!(built.dynamic_suffix.contains("project notes"));
    }

    #[test]
    fn test_format_tool_descriptions() {
        let tools = vec![
            ("Read".to_string(), "读取文件".to_string()),
            ("Edit".to_string(), "编辑文件".to_string()),
        ];
        let desc = DefaultPromptFactory::format_tool_descriptions(&tools, "zh");
        assert!(desc.contains("## Read"));
        assert!(desc.contains("读取文件"));
        assert!(desc.contains("## Edit"));
        assert!(desc.contains("可用工具"));
    }

    #[test]
    fn test_extract_tool_info() {
        use crate::tools::registry::ToolRegistry;
        let registry = ToolRegistry::with_default_tools();
        let perm = crate::permissions::PermissionContext::new(crate::permissions::PermissionMode::Default);
        let enabled = registry.get_enabled_tools(&perm);
        let info = DefaultPromptFactory::extract_tool_info(&enabled);
        assert!(!info.is_empty());
        // 应该包含 Read, Edit 等
        assert!(info.iter().any(|(name, _)| name == "Read"));
        assert!(info.iter().any(|(name, _)| name == "Bash"));
    }

    // ─── IdentitySectionBuilder tests ───

    #[test]
    fn test_identity_section_en() {
        let section = IdentitySectionBuilder::build("smartcode-opus-4", "en");
        assert_eq!(section.name, "identity");
        assert_eq!(section.priority, 100);
        assert!(section.cacheable);
        assert!(section.content.contains("SmartCode"));
        assert!(section.content.contains("smartcode-opus-4"));
        assert!(section.content.contains("coding assistant"));
    }

    #[test]
    fn test_identity_section_zh() {
        let section = IdentitySectionBuilder::build("gpt-4o", "zh");
        assert!(section.content.contains("SmartCode"));
        assert!(section.content.contains("gpt-4o"));
        assert!(section.content.contains("编码助手"));
    }

    // ─── ToolSectionBuilder tests ───

    #[test]
    fn test_tool_section_build() {
        let tools = vec![
            ("Read".to_string(), "Read file contents".to_string()),
            ("Edit".to_string(), "Edit files".to_string()),
        ];
        let section = ToolSectionBuilder::build(&tools, "en").unwrap();
        assert_eq!(section.name, "tools");
        assert_eq!(section.priority, 90);
        assert!(section.cacheable);
        assert!(section.content.contains("## Read"));
        assert!(section.content.contains("## Edit"));
    }

    #[test]
    fn test_tool_section_empty() {
        let result = ToolSectionBuilder::build(&[], "en");
        assert!(result.is_none());
    }

    #[test]
    fn test_tool_section_compact() {
        let names = vec!["Read".to_string(), "Edit".to_string(), "Bash".to_string()];
        let section = ToolSectionBuilder::build_compact(&names, "zh");
        assert!(section.content.contains("Read, Edit, Bash"));
        assert!(section.content.contains("可用工具"));
    }

    // ─── EnvironmentSectionBuilder tests ───

    #[test]
    fn test_environment_section_build() {
        let section = EnvironmentSectionBuilder::build("/home/user", "linux", "opus", "default");
        assert_eq!(section.name, "environment");
        assert!(!section.cacheable);
        assert!(section.content.contains("/home/user"));
        assert!(section.content.contains("linux"));
        assert!(section.content.contains("opus"));
    }

    #[test]
    fn test_detect_environment() {
        let props = EnvironmentSectionBuilder::detect_environment();
        assert!(!props.platform.is_empty());
        assert!(!props.arch.is_empty());
        assert!(!props.shell.is_empty() || props.shell == "unknown");
    }

    // ─── MemorySectionBuilder tests ───

    #[test]
    fn test_memory_instructions_en() {
        let section = MemorySectionBuilder::build_instructions("/project", "en");
        assert_eq!(section.name, "memory_instructions");
        assert!(section.cacheable);
        assert!(section.content.contains("/project/.smartcode/memory/"));
    }

    #[test]
    fn test_memory_instructions_zh() {
        let section = MemorySectionBuilder::build_instructions("/project", "zh");
        assert!(section.content.contains("记忆系统"));
    }

    #[test]
    fn test_memory_content_section() {
        let section = MemorySectionBuilder::build_content("user prefers Rust", "en");
        assert_eq!(section.name, "memory");
        assert!(!section.cacheable);
        assert!(section.content.contains("Memory"));
        assert!(section.content.contains("user prefers Rust"));
    }

    // ─── McpSectionBuilder tests ───

    #[test]
    fn test_mcp_section_build() {
        let servers = vec![
            McpServerInfo {
                name: "github".to_string(),
                description: "GitHub API access".to_string(),
                tools: vec!["create_issue".to_string(), "list_prs".to_string()],
            },
        ];
        let section = McpSectionBuilder::build(&servers, "en").unwrap();
        assert_eq!(section.name, "mcp");
        assert_eq!(section.priority, 85);
        assert!(section.content.contains("github"));
        assert!(section.content.contains("create_issue"));
    }

    #[test]
    fn test_mcp_section_empty() {
        assert!(McpSectionBuilder::build(&[], "en").is_none());
    }

    #[test]
    fn test_mcp_section_zh() {
        let servers = vec![
            McpServerInfo {
                name: "db".to_string(),
                description: "数据库访问".to_string(),
                tools: vec!["query".to_string()],
            },
        ];
        let section = McpSectionBuilder::build(&servers, "zh").unwrap();
        assert!(section.content.contains("MCP 服务器"));
        assert!(section.content.contains("工具: query"));
    }

    // ─── PermissionSectionBuilder tests ───

    #[test]
    fn test_permission_section_default_en() {
        let section = PermissionSectionBuilder::build("default", "en");
        assert_eq!(section.name, "permission_mode");
        assert_eq!(section.priority, 65);
        assert!(!section.cacheable);
        assert!(section.content.contains("Default"));
        assert!(section.content.contains("confirmation"));
    }

    #[test]
    fn test_permission_section_strict_zh() {
        let section = PermissionSectionBuilder::build("strict", "zh");
        assert!(section.content.contains("严格"));
        assert!(section.content.contains("批准"));
    }

    #[test]
    fn test_permission_section_permissive_en() {
        let section = PermissionSectionBuilder::build("permissive", "en");
        assert!(section.content.contains("Permissive"));
        assert!(section.content.contains("without confirmation"));
    }

    #[test]
    fn test_permission_section_unknown_mode() {
        let section = PermissionSectionBuilder::build("custom_mode", "en");
        assert!(section.content.contains("custom_mode"));
    }

    // ─── ProjectRulesSectionBuilder tests ───

    #[test]
    fn test_project_rules_single_source() {
        let sources = vec![("SMARTCODE.md", "Use Rust for all code")];
        let section = ProjectRulesSectionBuilder::build(&sources, "en").unwrap();
        assert_eq!(section.name, "project_instructions");
        assert!(section.content.contains("Project Instructions"));
        assert!(section.content.contains("Use Rust for all code"));
        // With single source, no sub-headers
        assert!(!section.content.contains("From SMARTCODE.md"));
    }

    #[test]
    fn test_project_rules_multiple_sources() {
        let sources = vec![
            ("SMARTCODE.md", "Use Rust"),
            (".smartcode/config", "Tab width: 4"),
        ];
        let section = ProjectRulesSectionBuilder::build(&sources, "en").unwrap();
        assert!(section.content.contains("From SMARTCODE.md"));
        assert!(section.content.contains("From.smartcode/config"));
    }

    #[test]
    fn test_project_rules_empty() {
        let sources: Vec<(&str, &str)> = vec![];
        assert!(ProjectRulesSectionBuilder::build(&sources, "en").is_none());
    }

    #[test]
    fn test_project_rules_all_empty_content() {
        let sources = vec![("SMARTCODE.md", ""), ("config", "  ")];
        assert!(ProjectRulesSectionBuilder::build(&sources, "en").is_none());
    }

    #[test]
    fn test_extract_directives() {
        let content = "Some text\n@language: rust\n@style: functional\nMore text\n@empty:";
        let directives = ProjectRulesSectionBuilder::extract_directives(content);
        assert_eq!(directives.len(), 3);
        assert_eq!(directives[0], ("language".to_string(), "rust".to_string()));
        assert_eq!(directives[1], ("style".to_string(), "functional".to_string()));
        assert_eq!(directives[2], ("empty".to_string(), "".to_string()));
    }

    #[test]
    fn test_extract_directives_none() {
        let content = "No directives here\nJust plain text";
        let directives = ProjectRulesSectionBuilder::extract_directives(content);
        assert!(directives.is_empty());
    }

    // ─── DetailedEnvironmentSectionBuilder tests ───

    #[test]
    fn test_detailed_env_section_basic() {
        let section = DetailedEnvironmentSectionBuilder::build(
            "/home/user",
            "linux",
            "x86_64",
            "/bin/bash",
            "smartcode-opus-4",
            "default",
            Some("main"),
            Some("/home/user/project"),
            Some("v20.0.0"),
            Some("1.80.0"),
            None,
            false,
            "en",
        );
        assert_eq!(section.name, "environment");
        assert!(section.content.contains("linux (x86_64)"));
        assert!(section.content.contains("/bin/bash"));
        assert!(section.content.contains("Git branch: main"));
        assert!(section.content.contains("Node v20.0.0"));
        assert!(section.content.contains("Rust 1.80.0"));
        assert!(!section.content.contains("Python"));
    }

    #[test]
    fn test_detailed_env_section_ci() {
        let section = DetailedEnvironmentSectionBuilder::build(
            "/workspace",
            "linux",
            "x86_64",
            "",
            "model",
            "strict",
            None,
            None,
            None,
            None,
            None,
            true,
            "en",
        );
        assert!(section.content.contains("CI"));
        assert!(!section.content.contains("Git branch"));
    }

    #[test]
    fn test_detailed_env_section_zh() {
        let section = DetailedEnvironmentSectionBuilder::build(
            "/home",
            "darwin",
            "aarch64",
            "/bin/zsh",
            "model",
            "default",
            None,
            None,
            None,
            None,
            None,
            true,
            "zh",
        );
        assert!(section.content.contains("环境信息"));
        assert!(section.content.contains("环境: CI"));
    }

    // ─── CachedPromptBuilder tests ───

    #[test]
    fn test_cached_builder_basic() {
        let mut cached = CachedPromptBuilder::new();
        assert_eq!(cached.generation(), 0);
        assert_eq!(cached.section_count(), 0);

        let changed = cached.set_section("identity", "I am a bot", 100, true);
        assert!(changed);
        assert_eq!(cached.generation(), 1);
        assert_eq!(cached.section_count(), 1);
    }

    #[test]
    fn test_cached_builder_no_change() {
        let mut cached = CachedPromptBuilder::new();
        cached.set_section("identity", "I am a bot", 100, true);
        let gen_before = cached.generation();

        // Setting the same content again should not change generation
        let changed = cached.set_section("identity", "I am a bot", 100, true);
        assert!(!changed);
        assert_eq!(cached.generation(), gen_before);
    }

    #[test]
    fn test_cached_builder_update() {
        let mut cached = CachedPromptBuilder::new();
        cached.set_section("env", "v1", 50, false);
        let gen1 = cached.generation();

        cached.set_section("env", "v2", 50, false);
        assert!(cached.generation() > gen1);

        let result = cached.build();
        assert!(result.contains("v2"));
        assert!(!result.contains("v1"));
    }

    #[test]
    fn test_cached_builder_remove() {
        let mut cached = CachedPromptBuilder::new();
        cached.set_section("a", "content a", 100, true);
        cached.set_section("b", "content b", 50, false);

        assert!(cached.remove_section("b"));
        assert!(!cached.remove_section("b")); // already removed

        let result = cached.build();
        assert!(result.contains("content a"));
        assert!(!result.contains("content b"));
    }

    #[test]
    fn test_cached_builder_section_changed_since() {
        let mut cached = CachedPromptBuilder::new();
        cached.set_section("a", "v1", 100, true);
        let gen1 = cached.generation();

        cached.set_section("b", "v1", 50, false);

        // "a" was set at gen1, "b" was set after gen1
        assert!(!cached.section_changed_since("a", gen1));
        assert!(cached.section_changed_since("b", gen1));
    }

    #[test]
    fn test_cached_builder_build_detailed() {
        let mut cached = CachedPromptBuilder::new();
        cached.set_section("identity", "I am a bot", 100, true);
        cached.set_section("env", "platform: linux", 50, false);

        let built = cached.build_detailed();
        assert!(built.cacheable_prefix.contains("I am a bot"));
        assert!(built.dynamic_suffix.contains("platform: linux"));
    }
}
