//! 系统提示词分段生成器
//!
//! 将系统提示词分为多个独立分段，按优先级组装。
//! 每个分段可以独立生成和缓存。

use crate::constants;

/// 提示词分段
///
/// 表示系统提示词的一个逻辑片段，包含内容、优先级和缓存策略。
/// 优先级越低越重要（0 为最高优先级）。
#[derive(Debug, Clone)]
pub struct PromptSection {
    /// 分段名称（用于调试和日志）
    pub name: String,
    /// 分段内容
    pub content: String,
    /// 优先级（0 最高）
    pub priority: u8,
    /// 是否可缓存（静态内容可缓存，运行时信息不可缓存）
    pub cacheable: bool,
    /// 预估 token 数（按 1 token ≈ 4 字符粗略估算）
    pub estimated_tokens: usize,
}

impl PromptSection {
    /// 创建新的提示词分段
    ///
    /// 默认标记为可缓存。预估 token 数按内容长度 / 4 计算。
    ///
    /// # 参数
    /// - `name`: 分段名称
    /// - `content`: 分段内容
    /// - `priority`: 优先级（0 最高）
    pub fn new(name: impl Into<String>, content: impl Into<String>, priority: u8) -> Self {
        let content = content.into();
        let estimated_tokens = content.len() / 4; // 粗略估算
        Self {
            name: name.into(),
            content,
            priority,
            cacheable: true,
            estimated_tokens,
        }
    }

    /// 将分段标记为不可缓存
    ///
    /// 用于每次请求都会变化的内容（如环境信息、时间戳等）。
    pub fn non_cacheable(mut self) -> Self {
        self.cacheable = false;
        self
    }
}

/// 构建身份分段
///
/// 包含产品身份定义、核心行为准则和安全规则。
/// 这是系统提示词中优先级最高的部分（priority = 0）。
pub fn build_identity_section() -> PromptSection {
    let content = format!(
        "{}\n\n{}\n\n{}",
        constants::prompts::IDENTITY_PROMPT,
        constants::prompts::BEHAVIOR_RULES,
        constants::prompts::SECURITY_RULES,
    );
    PromptSection::new("identity", content, 0)
}

/// 构建工具描述分段
///
/// 根据注册的工具列表生成工具描述，包含通用工具使用规则。
///
/// # 参数
/// - `tool_descriptions`: 工具名称和描述的元组切片
pub fn build_tool_section(tool_descriptions: &[(String, String)]) -> PromptSection {
    let mut content = String::from("# Available Tools\n\n");
    content.push_str(constants::prompts::TOOL_USAGE_RULES);
    content.push('\n');

    for (name, description) in tool_descriptions {
        content.push_str(&format!("\n## {}\n{}\n", name, description));
    }

    PromptSection::new("tools", content, 1)
}

/// 构建输出风格分段
///
/// 包含输出效率和格式要求。
pub fn build_output_style_section() -> PromptSection {
    PromptSection::new(
        "output_style",
        constants::prompts::OUTPUT_EFFICIENCY_RULES,
        2,
    )
}

/// 构建环境信息分段
///
/// 包含 OS、Shell、工作目录、日期、模型等运行时信息。
/// 此分段标记为不可缓存，因为环境信息每次会话都可能不同。
///
/// # 参数
/// - `cwd`: 当前工作目录
/// - `model`: 模型名称
/// - `provider`: 模型提供商
/// - `git_branch`: 当前 Git 分支（如果在 Git 仓库中）
/// - `is_git_repo`: 当前目录是否是 Git 仓库
pub fn build_environment_section(
    cwd: &str,
    model: &str,
    provider: &str,
    git_branch: Option<&str>,
    is_git_repo: bool,
) -> PromptSection {
    let os = constants::system::detect_os();
    let shell = constants::system::detect_shell();
    let date = constants::system::current_date();

    let mut content = constants::prompts::build_environment_prompt(os, &shell, cwd, &date);
    content.push('\n');
    content.push_str(&constants::prompts::build_model_info_prompt(model, provider));

    if is_git_repo {
        content.push_str("\n- Is a git repository: true");
        if let Some(branch) = git_branch {
            content.push_str(&format!("\n- Current git branch: {}", branch));
        }
    } else {
        content.push_str("\n- Is a git repository: false");
    }

    PromptSection::new("environment", content, 3).non_cacheable()
}

/// 构建项目指令分段
///
/// 从 SMARTCODE.md 文件加载项目特定指令。如果没有 SMARTCODE.md 或内容为空，
/// 返回空内容分段。
///
/// # 参数
/// - `smartcode_md_content`: SMARTCODE.md 文件的内容
pub fn build_project_section(smartcode_md_content: Option<&str>) -> PromptSection {
    let content = match smartcode_md_content {
        Some(md) if !md.trim().is_empty() => {
            format!(
                "# Project Instructions\n\nThe following project instructions were loaded from SMARTCODE.md:\n\n{}",
                md
            )
        }
        _ => String::new(),
    };
    PromptSection::new("project", content, 4)
}

/// 构建权限分段
///
/// 描述当前权限模式（approved/plan/default）和具体权限规则。
///
/// # 参数
/// - `mode`: 权限模式名称
/// - `rules`: 格式化后的权限规则列表
pub fn build_permission_section(mode: &str, rules: &[String]) -> PromptSection {
    let mut content = format!("# Permission Mode: {}\n\n", mode);

    match mode {
        "approved" => {
            content.push_str(
                "All tool uses are pre-approved. Execute without asking for confirmation.\n",
            );
        }
        "plan" => {
            content.push_str(
                "Plan mode is active. You MUST NOT make any edits or run non-readonly tools.\n",
            );
            content.push_str(
                "Only use read-only tools (Read, Glob, Grep, WebSearch, WebFetch, Agent with explore type).\n",
            );
        }
        _ => {
            content.push_str("Default mode. Some tool uses may require user confirmation.\n");
        }
    }

    if !rules.is_empty() {
        content.push_str("\n## Permission Rules\n");
        for rule in rules {
            content.push_str(&format!("- {}\n", rule));
        }
    }

    PromptSection::new("permissions", content, 5)
}

/// 构建 MCP 服务器分段
///
/// 描述已连接的 MCP 服务器和各服务器可用的工具列表。
/// 如果没有 MCP 服务器，返回空内容分段。
///
/// # 参数
/// - `mcp_servers`: 服务器名称和工具名称列表的元组切片
pub fn build_mcp_section(mcp_servers: &[(String, Vec<String>)]) -> PromptSection {
    if mcp_servers.is_empty() {
        return PromptSection::new("mcp", String::new(), 6);
    }

    let mut content = String::from("# MCP Servers\n\n");
    for (server_name, tools) in mcp_servers {
        content.push_str(&format!("## Server: {}\n", server_name));
        content.push_str(&format!("Available tools: {}\n\n", tools.join(", ")));
    }

    PromptSection::new("mcp", content, 6)
}

/// 构建记忆分段
///
/// 注入项目记忆内容。记忆条目是之前会话中保存的关键信息。
/// 如果没有记忆条目，返回空内容分段。
///
/// # 参数
/// - `memory_entries`: 记忆名称和摘要的元组切片
pub fn build_memory_section(memory_entries: &[(String, String)]) -> PromptSection {
    if memory_entries.is_empty() {
        return PromptSection::new("memory", String::new(), 7);
    }

    let mut content = String::from("# Project Memory\n\n");
    for (name, summary) in memory_entries {
        content.push_str(&format!("- **{}**: {}\n", name, summary));
    }

    PromptSection::new("memory", content, 7)
}

/// 构建 Git 工作流分段
///
/// 包含 Git 提交和 Pull Request 创建的指南。
pub fn build_git_section() -> PromptSection {
    let content = format!(
        "{}\n\n{}",
        constants::prompts::GIT_COMMIT_GUIDELINES,
        constants::prompts::GIT_PR_GUIDELINES,
    );
    PromptSection::new("git", content, 8)
}

/// 构建自定义系统提示词分段
///
/// 用户通过配置文件或命令行提供的自定义指令。
/// 如果没有自定义提示词或内容为空，返回空内容分段。
///
/// # 参数
/// - `custom_prompt`: 自定义提示词内容
pub fn build_custom_prompt_section(custom_prompt: Option<&str>) -> PromptSection {
    let content = match custom_prompt {
        Some(p) if !p.trim().is_empty() => {
            format!("# Custom Instructions\n\n{}", p)
        }
        _ => String::new(),
    };
    PromptSection::new("custom", content, 9)
}

/// 组装后的系统提示词
///
/// 包含完整内容、可缓存/不可缓存拆分、统计信息。
#[derive(Debug, Clone)]
pub struct AssembledPrompt {
    /// 完整提示词内容
    pub full_content: String,
    /// 可缓存部分（静态内容，不随会话变化）
    pub cacheable_content: String,
    /// 不可缓存部分（每次变化的内容，如环境信息）
    pub non_cacheable_content: String,
    /// 包含的分段数
    pub section_count: usize,
    /// 预估 token 数
    pub estimated_tokens: usize,
    /// 是否因 token 限制被截断
    pub truncated: bool,
}

/// 组装完整系统提示词
///
/// 按优先级排序所有分段，过滤空分段，拼接为最终提示词。
/// 如果设置了 token 预算上限，从低优先级分段开始裁剪。
///
/// # 参数
/// - `sections`: 所有提示词分段
/// - `max_tokens`: 可选的 token 预算上限
///
/// # 返回
/// 组装后的 [`AssembledPrompt`]，包含完整内容和缓存拆分
pub fn assemble_system_prompt(
    sections: Vec<PromptSection>,
    max_tokens: Option<usize>,
) -> AssembledPrompt {
    let mut sections = sections;
    sections.sort_by_key(|s| s.priority);

    // 过滤空分段
    let sections: Vec<_> = sections.into_iter().filter(|s| !s.content.is_empty()).collect();

    let total_estimated = sections.iter().map(|s| s.estimated_tokens).sum::<usize>();

    // 如果有 token 限制，从低优先级裁剪
    let final_sections = if let Some(max) = max_tokens {
        let mut remaining = max;
        let mut kept = Vec::new();
        for section in sections {
            if section.estimated_tokens <= remaining {
                remaining -= section.estimated_tokens;
                kept.push(section);
            } else {
                // 尝试截断当前分段以适应剩余预算
                let chars_budget = remaining * 4;
                if chars_budget > 100 && !section.content.is_empty() {
                    let truncated = if section.content.len() > chars_budget {
                        format!("{}...\n[truncated]", &section.content[..chars_budget])
                    } else {
                        section.content.clone()
                    };
                    kept.push(PromptSection::new(
                        section.name.clone(),
                        truncated,
                        section.priority,
                    ));
                }
                break;
            }
        }
        kept
    } else {
        sections
    };

    let content = final_sections
        .iter()
        .map(|s| s.content.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");

    let cacheable_content: String = final_sections
        .iter()
        .filter(|s| s.cacheable)
        .map(|s| s.content.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");

    let non_cacheable_content: String = final_sections
        .iter()
        .filter(|s| !s.cacheable)
        .map(|s| s.content.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");

    AssembledPrompt {
        full_content: content,
        cacheable_content,
        non_cacheable_content,
        section_count: final_sections.len(),
        estimated_tokens: total_estimated,
        truncated: max_tokens.map(|m| total_estimated > m).unwrap_or(false),
    }
}

/// 便捷函数：构建默认的系统提示词
///
/// 组合所有标准分段，生成完整的系统提示词。
/// 这是构建系统提示词的推荐入口点。
///
/// # 参数
/// - `cwd`: 当前工作目录
/// - `model`: 模型名称
/// - `provider`: 模型提供商
/// - `permission_mode`: 权限模式
/// - `git_branch`: 当前 Git 分支
/// - `is_git_repo`: 是否是 Git 仓库
/// - `smartcode_md`: SMARTCODE.md 文件内容
/// - `custom_prompt`: 自定义提示词
/// - `tool_descriptions`: 工具描述列表
/// - `mcp_servers`: MCP 服务器列表
/// - `memory_entries`: 记忆条目列表
/// - `permission_rules`: 权限规则列表
/// - `max_tokens`: 可选的 token 预算上限
pub fn build_default_system_prompt(
    cwd: &str,
    model: &str,
    provider: &str,
    permission_mode: &str,
    git_branch: Option<&str>,
    is_git_repo: bool,
    smartcode_md: Option<&str>,
    custom_prompt: Option<&str>,
    tool_descriptions: &[(String, String)],
    mcp_servers: &[(String, Vec<String>)],
    memory_entries: &[(String, String)],
    permission_rules: &[String],
    max_tokens: Option<usize>,
) -> AssembledPrompt {
    let sections = vec![
        build_identity_section(),
        build_tool_section(tool_descriptions),
        build_output_style_section(),
        build_environment_section(cwd, model, provider, git_branch, is_git_repo),
        build_project_section(smartcode_md),
        build_permission_section(permission_mode, permission_rules),
        build_mcp_section(mcp_servers),
        build_memory_section(memory_entries),
        build_git_section(),
        build_custom_prompt_section(custom_prompt),
    ];

    assemble_system_prompt(sections, max_tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_prompt_section_new() {
        let section = PromptSection::new("test", "hello world", 5);
        assert_eq!(section.name, "test");
        assert_eq!(section.content, "hello world");
        assert_eq!(section.priority, 5);
        assert!(section.cacheable);
        assert_eq!(section.estimated_tokens, "hello world".len() / 4);
    }

    #[test]
    fn test_prompt_section_non_cacheable() {
        let section = PromptSection::new("test", "content", 0).non_cacheable();
        assert!(!section.cacheable);
        assert_eq!(section.name, "test");
        assert_eq!(section.content, "content");
    }

    #[test]
    fn test_build_identity_section_not_empty() {
        let section = build_identity_section();
        assert!(!section.content.is_empty());
        assert_eq!(section.priority, 0);
        assert!(section.cacheable);
        assert!(section.content.contains("SmartCode"));
        assert!(section.content.contains("Security"));
    }

    #[test]
    fn test_build_tool_section_includes_tools() {
        let tools = vec![
            ("Read".to_string(), "Read files from disk".to_string()),
            ("Write".to_string(), "Write files to disk".to_string()),
        ];
        let section = build_tool_section(&tools);
        assert_eq!(section.priority, 1);
        assert!(section.content.contains("Read"));
        assert!(section.content.contains("Write"));
        assert!(section.content.contains("Read files from disk"));
        assert!(section.content.contains("Available Tools"));
    }

    #[test]
    fn test_build_tool_section_empty_tools() {
        let tools: Vec<(String, String)> = vec![];
        let section = build_tool_section(&tools);
        assert!(section.content.contains("Available Tools"));
        assert!(section.content.contains("Tool Usage Rules"));
    }

    #[test]
    fn test_build_output_style_section() {
        let section = build_output_style_section();
        assert_eq!(section.priority, 2);
        assert!(!section.content.is_empty());
        assert!(section.content.contains("concise"));
    }

    #[test]
    fn test_build_environment_section_contains_os() {
        let section =
            build_environment_section("/tmp/project", "smartcode-opus-4-6", "anthropic", None, false);
        assert_eq!(section.priority, 3);
        // 应包含当前操作系统（测试机器上的实际 OS）
        let os = constants::system::detect_os();
        assert!(section.content.contains(os));
        assert!(section.content.contains("/tmp/project"));
        assert!(section.content.contains("smartcode-opus-4-6"));
        assert!(section.content.contains("anthropic"));
    }

    #[test]
    fn test_build_environment_section_non_cacheable() {
        let section =
            build_environment_section("/tmp", "model", "provider", Some("main"), true);
        assert!(!section.cacheable);
    }

    #[test]
    fn test_build_environment_section_git_info() {
        let section =
            build_environment_section("/tmp", "model", "provider", Some("feature/test"), true);
        assert!(section.content.contains("Is a git repository: true"));
        assert!(section.content.contains("Current git branch: feature/test"));

        let section_no_git =
            build_environment_section("/tmp", "model", "provider", None, false);
        assert!(section_no_git.content.contains("Is a git repository: false"));
        assert!(!section_no_git.content.contains("Current git branch"));
    }

    #[test]
    fn test_build_project_section_empty() {
        let section = build_project_section(None);
        assert!(section.content.is_empty());
        assert_eq!(section.priority, 4);

        let section_whitespace = build_project_section(Some("   "));
        assert!(section_whitespace.content.is_empty());
    }

    #[test]
    fn test_build_project_section_with_content() {
        let section = build_project_section(Some("Use Rust 2021 edition.\nRun tests with cargo test."));
        assert!(!section.content.is_empty());
        assert!(section.content.contains("Project Instructions"));
        assert!(section.content.contains("SMARTCODE.md"));
        assert!(section.content.contains("Use Rust 2021 edition"));
    }

    #[test]
    fn test_build_permission_section_default() {
        let section = build_permission_section("default", &[]);
        assert!(section.content.contains("Permission Mode: default"));
        assert!(section.content.contains("Default mode"));
        assert!(!section.content.contains("Permission Rules"));
    }

    #[test]
    fn test_build_permission_section_plan_mode() {
        let section = build_permission_section("plan", &[]);
        assert!(section.content.contains("Permission Mode: plan"));
        assert!(section.content.contains("Plan mode is active"));
        assert!(section.content.contains("MUST NOT make any edits"));
        assert!(section.content.contains("read-only tools"));
    }

    #[test]
    fn test_build_permission_section_approved() {
        let rules = vec!["Allow Bash(*) without confirmation".to_string()];
        let section = build_permission_section("approved", &rules);
        assert!(section.content.contains("Permission Mode: approved"));
        assert!(section.content.contains("pre-approved"));
        assert!(section.content.contains("Permission Rules"));
        assert!(section.content.contains("Allow Bash(*) without confirmation"));
    }

    #[test]
    fn test_build_mcp_section_empty() {
        let section = build_mcp_section(&[]);
        assert!(section.content.is_empty());
        assert_eq!(section.priority, 6);
    }

    #[test]
    fn test_build_mcp_section_with_servers() {
        let servers = vec![
            (
                "filesystem".to_string(),
                vec!["read_file".to_string(), "write_file".to_string()],
            ),
            (
                "github".to_string(),
                vec!["create_issue".to_string(), "list_prs".to_string()],
            ),
        ];
        let section = build_mcp_section(&servers);
        assert!(!section.content.is_empty());
        assert!(section.content.contains("MCP Servers"));
        assert!(section.content.contains("Server: filesystem"));
        assert!(section.content.contains("read_file, write_file"));
        assert!(section.content.contains("Server: github"));
    }

    #[test]
    fn test_build_memory_section_empty() {
        let section = build_memory_section(&[]);
        assert!(section.content.is_empty());
        assert_eq!(section.priority, 7);
    }

    #[test]
    fn test_build_memory_section_with_entries() {
        let entries = vec![
            ("architecture".to_string(), "Uses hexagonal architecture pattern".to_string()),
            ("test_command".to_string(), "Run cargo test --workspace".to_string()),
        ];
        let section = build_memory_section(&entries);
        assert!(!section.content.is_empty());
        assert!(section.content.contains("Project Memory"));
        assert!(section.content.contains("**architecture**"));
        assert!(section.content.contains("hexagonal architecture"));
        assert!(section.content.contains("**test_command**"));
    }

    #[test]
    fn test_build_git_section_not_empty() {
        let section = build_git_section();
        assert!(!section.content.is_empty());
        assert_eq!(section.priority, 8);
        assert!(section.content.contains("Commit"));
        assert!(section.content.contains("Pull Request"));
    }

    #[test]
    fn test_build_custom_prompt_section_empty() {
        let section = build_custom_prompt_section(None);
        assert!(section.content.is_empty());

        let section_whitespace = build_custom_prompt_section(Some("  \n  "));
        assert!(section_whitespace.content.is_empty());
    }

    #[test]
    fn test_build_custom_prompt_section_with_content() {
        let section = build_custom_prompt_section(Some("Always respond in Japanese."));
        assert!(section.content.contains("Custom Instructions"));
        assert!(section.content.contains("Always respond in Japanese."));
    }

    #[test]
    fn test_assemble_system_prompt_sorts_by_priority() {
        let sections = vec![
            PromptSection::new("low", "low priority content", 9),
            PromptSection::new("high", "high priority content", 0),
            PromptSection::new("mid", "mid priority content", 5),
        ];
        let assembled = assemble_system_prompt(sections, None);
        let high_pos = assembled.full_content.find("high priority").unwrap();
        let mid_pos = assembled.full_content.find("mid priority").unwrap();
        let low_pos = assembled.full_content.find("low priority").unwrap();
        assert!(high_pos < mid_pos);
        assert!(mid_pos < low_pos);
    }

    #[test]
    fn test_assemble_system_prompt_filters_empty() {
        let sections = vec![
            PromptSection::new("has_content", "some content", 0),
            PromptSection::new("empty", "", 1),
            PromptSection::new("also_content", "more content", 2),
        ];
        let assembled = assemble_system_prompt(sections, None);
        assert_eq!(assembled.section_count, 2);
        assert!(assembled.full_content.contains("some content"));
        assert!(assembled.full_content.contains("more content"));
    }

    #[test]
    fn test_assemble_system_prompt_with_token_limit() {
        // 每个分段约 5 个 token（20 字符 / 4）
        let sections = vec![
            PromptSection::new("a", "aaaa bbbb cccc dddd", 0), // ~4 tokens
            PromptSection::new("b", "eeee ffff gggg hhhh", 1), // ~4 tokens
            PromptSection::new("c", "iiii jjjj kkkk llll", 2), // ~4 tokens
        ];
        // 设置预算只够前两个分段
        let assembled = assemble_system_prompt(sections, Some(9));
        assert!(assembled.full_content.contains("aaaa"));
        assert!(assembled.full_content.contains("eeee"));
        assert!(assembled.truncated);
    }

    #[test]
    fn test_assemble_system_prompt_no_limit() {
        let sections = vec![
            PromptSection::new("a", "content a", 0),
            PromptSection::new("b", "content b", 1),
        ];
        let assembled = assemble_system_prompt(sections, None);
        assert!(!assembled.truncated);
        assert!(assembled.full_content.contains("content a"));
        assert!(assembled.full_content.contains("content b"));
        assert_eq!(assembled.section_count, 2);
    }

    #[test]
    fn test_assemble_system_prompt_cacheable_split() {
        let sections = vec![
            PromptSection::new("static", "static content", 0),
            PromptSection::new("dynamic", "dynamic content", 1).non_cacheable(),
        ];
        let assembled = assemble_system_prompt(sections, None);
        assert!(assembled.cacheable_content.contains("static content"));
        assert!(!assembled.cacheable_content.contains("dynamic content"));
        assert!(assembled.non_cacheable_content.contains("dynamic content"));
        assert!(!assembled.non_cacheable_content.contains("static content"));
    }

    #[test]
    fn test_build_default_system_prompt() {
        let tools = vec![("Bash".to_string(), "Execute shell commands".to_string())];
        let mcp: Vec<(String, Vec<String>)> = vec![];
        let memory: Vec<(String, String)> = vec![];
        let rules: Vec<String> = vec![];

        let assembled = build_default_system_prompt(
            "/tmp/project",
            "smartcode-opus-4-6",
            "anthropic",
            "default",
            Some("main"),
            true,
            Some("Use cargo test"),
            None,
            &tools,
            &mcp,
            &memory,
            &rules,
            None,
        );

        // 验证关键内容都包含在最终提示词中
        assert!(assembled.full_content.contains("SmartCode"));
        assert!(assembled.full_content.contains("Bash"));
        assert!(assembled.full_content.contains("/tmp/project"));
        assert!(assembled.full_content.contains("smartcode-opus-4-6"));
        assert!(assembled.full_content.contains("Project Instructions"));
        assert!(assembled.full_content.contains("cargo test"));
        assert!(assembled.full_content.contains("Permission Mode: default"));
        assert!(assembled.full_content.contains("Commit"));
        assert!(assembled.section_count > 0);
        assert!(!assembled.truncated);
    }

    #[test]
    fn test_build_default_system_prompt_minimal() {
        let assembled = build_default_system_prompt(
            "/tmp",
            "model",
            "provider",
            "approved",
            None,
            false,
            None,
            None,
            &[],
            &[],
            &[],
            &[],
            None,
        );

        // 即使大多数参数为空，核心分段仍应存在
        assert!(assembled.full_content.contains("SmartCode"));
        assert!(assembled.full_content.contains("pre-approved"));
        assert!(assembled.section_count > 0);
    }
}
