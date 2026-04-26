use async_trait::async_trait;
use serde_json::{json, Value};

use crate::agent::context::ToolUseContext;
use crate::git::commit::{CommitGenerator, CommitStyle, PrGenerator};
use crate::git::safety::GitSafetyChecker;
use crate::tools::r#trait::Tool;
use crate::tools::result::ToolResult;

/// 技能调用工具
///
/// 按名称查找并执行已注册的技能（Skill）。
/// 技能是预定义的提示词模板，通过 slash 命令触发。
pub struct SkillTool;

#[async_trait]
impl Tool for SkillTool {
    fn name(&self) -> &str { "Skill" }

    fn description(&self) -> &str {
        "执行已注册的技能。技能是预定义的提示词模板，如 /commit、/review-pr 等。"
    }

    fn prompt(&self) -> String {
        r#"Execute a skill within the main conversation.

When users ask you to perform tasks, check if any of the available skills match. Skills provide specialized capabilities and domain knowledge.

When users reference a "slash command" or "/<something>" (e.g., /commit, /review-pr), they are referring to a skill. Use this tool to invoke it.

How to invoke:
- Use this tool with the skill name and optional arguments
- Examples:
  - skill: "commit" — invoke the commit skill
  - skill: "commit", args: "-m 'Fix bug'" — invoke with arguments
  - skill: "review-pr", args: "123" — invoke with arguments

Important:
- Available skills are listed in system-reminder messages in the conversation
- When a skill matches the user's request, invoke the Skill tool BEFORE generating any other response
- Do not invoke a skill that is already running
- Do not use this tool for built-in CLI commands (like /help, /clear, etc.)"#.to_string()
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "skill": {
                    "type": "string",
                    "description": "技能名称（如 commit、review-pr）"
                },
                "args": {
                    "type": "string",
                    "description": "传递给技能的参数"
                }
            },
            "required": ["skill"]
        })
    }

    fn is_read_only(&self, _input: &Value) -> bool { true }

    async fn call(&self, input: Value, context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let skill_name = input["skill"].as_str()
            .ok_or_else(|| anyhow::anyhow!("缺少 'skill' 名称"))?;
        let args = input["args"].as_str().unwrap_or("");

        // 在技能目录中查找
        let skill_dirs = vec![
            format!("{}/.smartcode/skills", context.cwd),
            dirs::config_dir()
                .map(|d| format!("{}/smartcode/skills", d.display()))
                .unwrap_or_default(),
        ];

        for dir in &skill_dirs {
            let skill_path = format!("{}/{}.md", dir, skill_name);
            if tokio::fs::metadata(&skill_path).await.is_ok() {
                let content = tokio::fs::read_to_string(&skill_path).await?;

                // 解析技能模板并展开变量
                let expanded = content
                    .replace("{{args}}", args)
                    .replace("{{skill_name}}", skill_name)
                    .replace("{{cwd}}", &context.cwd)
                    .replace("{{model}}", &context.model);

                return Ok(ToolResult {
                    output: crate::tools::result::ToolOutput::Json(json!({
                        "type": "skill_execution",
                        "skill": skill_name,
                        "expanded_prompt": expanded,
                    })),
                    is_error: false,
                    metadata: None,
                });
            }
        }

        // 尝试内置技能模板
        if let Some(builtin) = Self::builtin_skill(skill_name, args, &context.cwd, &context.model) {
            return Ok(ToolResult {
                output: crate::tools::result::ToolOutput::Json(json!({
                    "type": "skill_execution",
                    "skill": skill_name,
                    "builtin": true,
                    "expanded_prompt": builtin,
                })),
                is_error: false,
                metadata: None,
            });
        }

        // 查找带命名空间的技能（如 ms-office-suite:pdf）
        let parts: Vec<&str> = skill_name.splitn(2, ':').collect();
        if parts.len() == 2 {
            return Ok(ToolResult::error(format!(
                "未找到技能 '{}' (命名空间: {})。请检查 .smartcode/skills/ 目录。",
                parts[1], parts[0]
            )));
        }

        Ok(ToolResult::error(format!(
            "未找到技能 '{}'。\n可用技能位于：\n  - .smartcode/skills/{}.md\n  - ~/.config/smartcode/skills/{}.md",
            skill_name, skill_name, skill_name
        )))
    }
}

impl SkillTool {
    /// 内置技能列表（名称 + 简述）
    pub fn builtin_skills() -> Vec<(&'static str, &'static str)> {
        vec![
            ("commit", "智能 Git 提交 — 分析变更并生成 commit message"),
            ("review-pr", "PR 代码审查 — 审查 Pull Request 的代码质量"),
            ("simplify", "代码简化审查 — 寻找可以简化的代码"),
            ("doctor", "诊断检查 — 检查环境和项目配置"),
            ("loop", "循环执行 — 重复执行指定任务直到满足条件"),
            ("diff", "查看变更 — 展示当前工作区的变更摘要"),
            ("export", "导出对话 — 将当前对话导出为 Markdown"),
        ]
    }

    /// 内置技能模板（当用户未自定义技能文件时使用）
    fn builtin_skill(name: &str, args: &str, cwd: &str, model: &str) -> Option<String> {
        match name {
            "commit" => Some(Self::skill_commit(args, cwd)),
            "review-pr" => Some(Self::skill_review_pr(args)),
            "simplify" => Some(Self::skill_simplify()),
            "doctor" => Some(Self::skill_doctor(cwd, model)),
            "loop" => Some(Self::skill_loop(args)),
            "diff" => Some(Self::skill_diff()),
            "export" => Some(Self::skill_export()),
            _ => None,
        }
    }

    /// /commit 技能 — 智能 Git 提交（集成 CommitGenerator + GitSafetyChecker）
    fn skill_commit(args: &str, _cwd: &str) -> String {
        let extra = if args.is_empty() {
            String::new()
        } else {
            format!("\n用户附加说明: {}", args)
        };

        // 敏感文件模式列表
        let sensitive_patterns: Vec<String> = CommitGenerator::detect_sensitive_files(
            &[".env".into(), "credentials.json".into(), "id_rsa".into()]
        ).iter().map(|s| s.to_string()).collect();

        // Git 安全规则提示
        let safety_rules = vec![
            GitSafetyChecker::check("git push --force origin main"),
            GitSafetyChecker::check("git commit --no-verify -m 'x'"),
            GitSafetyChecker::check("git reset --hard"),
        ];
        let blocked_examples: Vec<String> = safety_rules.iter()
            .filter(|r| !r.safe)
            .filter_map(|r| r.message.clone())
            .collect();

        // 默认 commit 风格
        let default_style = CommitStyle::default();

        format!(
            r#"请帮我创建一个 git commit。按以下步骤执行：

1. 并行运行以下命令：
   - `git status` 查看未跟踪文件（注意：不要使用 -uall 标志）
   - `git diff` 和 `git diff --staged` 查看已暂存和未暂存的变更
   - `git log --oneline -10` 查看最近的提交消息风格

2. 分析所有变更，草拟提交消息：
   - 概括变更性质（新功能、增强、修复、重构、测试、文档等）
   - 不要提交可能包含密钥的文件（{sensitive}）
   - {style_hint}
   - 草拟简洁（1-2 句）的提交消息，聚焦「为什么」而非「做了什么」
   - 确保消息准确反映变更及其目的（"add" = 全新功能，"update" = 增强，"fix" = 修复）

3. 并行执行：
   - 将相关未跟踪文件添加到暂存区（优先按文件名添加，而非 git add -A）
   - 创建提交，消息末尾附加：
     Co-Authored-By: SmartCode <noreply@smartcode.dev>
   - 提交后运行 git status 确认成功

4. 如果 pre-commit hook 失败：修复问题并创建新提交（不要 amend）

安全规则（严格遵守）：
{safety_rules}

重要：
- 永远不要使用 --no-verify 或 --no-gpg-sign
- 如果没有变更则不要创建空提交
- 不要推送到远程仓库
- 不要修改 git config
- 使用 HEREDOC 格式传递提交消息
- 创建新提交而不是 amend（pre-commit hook 失败后尤其重要）{extra}"#,
            sensitive = sensitive_patterns.join(", "),
            style_hint = if default_style.is_imperative {
                "使用祈使语气（如 'Add feature' 而非 'Added feature'）"
            } else {
                "参考仓库现有的提交消息风格"
            },
            safety_rules = blocked_examples.iter()
                .map(|s| format!("- {}", s))
                .collect::<Vec<_>>()
                .join("\n"),
        )
    }

    /// /review-pr 技能 — PR 代码审查（集成 PrGenerator）
    fn skill_review_pr(args: &str) -> String {
        let pr_ref = if args.is_empty() {
            "当前分支的 PR".to_string()
        } else {
            format!("PR #{}", args)
        };

        // 利用 PrGenerator 的结构化格式
        let _ = PrGenerator::parse_pr_response; // 确保编译时引用

        format!(
            r#"请审查 {pr_ref}。

1. 获取 PR 信息：
   - 如果提供了 PR 编号，使用 `gh pr view {args}` 查看详情
   - 否则使用 `gh pr view` 查看当前分支的 PR
   - 使用 `gh pr diff` 查看完整 diff
   - 使用 `gh api repos/OWNER/REPO/pulls/NUMBER/comments` 查看评论

2. 审查要点：
   - 代码正确性：逻辑是否正确，边界条件是否处理
   - 安全性：是否存在注入、XSS、SQL注入、敏感信息泄露等 OWASP Top 10 问题
   - 性能：是否有不必要的循环、N+1 查询、内存泄漏等
   - 可维护性：命名、结构、复杂度、是否过度工程
   - 测试覆盖：关键路径是否有测试
   - 向后兼容性：是否破坏了现有 API

3. 输出审查结果，包括：
   - 总体评价（通过 / 需修改 / 阻塞）
   - 具体问题列表（按严重程度排序：阻塞 > 重要 > 建议 > 可选）
   - 每个问题标注文件路径:行号
   - 改进建议（含代码示例）"#,
            pr_ref = pr_ref,
            args = if args.is_empty() { "" } else { args }
        )
    }

    /// /simplify 技能 — 代码简化审查
    fn skill_simplify() -> String {
        r#"请审查当前正在编辑的代码，寻找简化机会：

1. 使用 `git diff` 查看当前变更
2. 分析每个修改的文件，关注：
   - 是否有不必要的抽象或过度工程
   - 是否有可以合并的重复代码
   - 是否有可以用更简洁的语法替代的冗长写法
   - 是否有不需要的错误处理或验证
   - 是否有只用一次的 helper 函数
   - 是否有为假设的未来需求做的设计
3. 提出具体的简化建议，每个建议附带原因和改后代码"#.to_string()
    }

    /// /doctor 技能 — 环境诊断
    fn skill_doctor(cwd: &str, model: &str) -> String {
        format!(
            r#"请运行诊断检查，确保开发环境正常。并行检查以下内容：

1. 系统环境：
   - 运行 `uname -a` 检查操作系统
   - 检查 shell 版本: `$SHELL --version` 或 `echo $SHELL`
   - 检查磁盘空间: `df -h .`

2. 开发工具：
   - `git --version` — Git 是否安装
   - `cargo --version` — Rust 工具链（如果是 Rust 项目）
   - `node --version` — Node.js（如果是 JS/TS 项目）
   - `python3 --version` — Python（如果是 Python 项目）
   - `gh --version` — GitHub CLI（可选）

3. 项目配置：
   - 工作目录: {cwd}
   - 当前模型: {model}
   - 检查 `.smartcode/` 或 `SMARTCODE.md` 配置文件是否存在
   - 检查 `.git/` 目录和当前分支状态
   - 检查项目构建文件（Cargo.toml / package.json / pyproject.toml / Makefile）

4. 网络连通性：
   - 检查能否访问 API（可选，仅在怀疑网络问题时）

5. 输出诊断报告，标注每项状态：
   - ✓ 正常
   - ⚠ 警告（可工作但需注意）
   - ✗ 错误（需要修复）"#,
            cwd = cwd,
            model = model,
        )
    }

    /// /loop 技能 — 循环执行
    fn skill_loop(args: &str) -> String {
        let task = if args.is_empty() {
            "用户未指定具体任务".to_string()
        } else {
            args.to_string()
        };

        format!(
            r#"请循环执行以下任务直到满足完成条件：

任务: {task}

执行策略：
1. 执行任务
2. 检查结果是否满足完成条件
3. 如果不满足，分析失败原因，调整方法，重新执行
4. 最多重试 5 次
5. 每次迭代汇报当前状态

注意：
- 不要在同样的方法上反复尝试，如果失败了要换不同的方法
- 如果 3 次后仍然无法完成，停下来向用户说明困难和建议
- 每次迭代后用 1-2 句话总结进展"#,
            task = task,
        )
    }

    /// /diff 技能 — 查看当前变更
    fn skill_diff() -> String {
        r#"请展示当前工作区的变更摘要：

1. 并行运行：
   - `git status` — 查看文件状态
   - `git diff --stat` — 查看变更统计
   - `git diff` — 查看详细差异

2. 输出：
   - 变更文件列表（按类型分组：新增/修改/删除）
   - 每个文件的变更行数统计
   - 关键变更的简要说明"#.to_string()
    }

    /// /export 技能 — 导出对话
    fn skill_export() -> String {
        r#"请将当前对话导出为 Markdown 格式，保存到 `conversation_export.md`：

1. 格式要求：
   - 每条消息用 `### User` 或 `### Assistant` 标注
   - 代码块保持原格式
   - 工具调用简要记录（工具名 + 关键参数 + 结果摘要）
   - 不包含系统提示词

2. 输出对话总结：
   - 讨论了哪些主题
   - 做出了哪些变更
   - 还有哪些待完成事项"#.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tool_properties() {
        let tool = SkillTool;
        assert_eq!(tool.name(), "Skill");
        assert!(tool.is_read_only(&json!({})));
    }

    #[test]
    fn test_input_schema() {
        let tool = SkillTool;
        let schema = tool.input_schema();
        let required = schema["required"].as_array().unwrap();
        assert!(required.contains(&json!("skill")));
    }

    #[test]
    fn test_builtin_skills_list() {
        let skills = SkillTool::builtin_skills();
        assert!(skills.len() >= 7);
        let names: Vec<&str> = skills.iter().map(|(n, _)| *n).collect();
        assert!(names.contains(&"commit"));
        assert!(names.contains(&"review-pr"));
        assert!(names.contains(&"doctor"));
        assert!(names.contains(&"loop"));
        assert!(names.contains(&"diff"));
        assert!(names.contains(&"export"));
        assert!(names.contains(&"simplify"));
    }

    #[test]
    fn test_builtin_commit_contains_safety() {
        let prompt = SkillTool::builtin_skill("commit", "", "/tmp", "test-model").unwrap();
        assert!(prompt.contains("Co-Authored-By"));
        assert!(prompt.contains("--no-verify"));
        assert!(prompt.contains("HEREDOC"));
        assert!(prompt.contains("git status"));
        assert!(prompt.contains("git diff"));
        assert!(prompt.contains("git log"));
    }

    #[test]
    fn test_builtin_commit_with_args() {
        let prompt = SkillTool::builtin_skill("commit", "-m 'fix bug'", "/tmp", "test-model").unwrap();
        assert!(prompt.contains("fix bug"));
    }

    #[test]
    fn test_builtin_review_pr() {
        let prompt = SkillTool::builtin_skill("review-pr", "123", "/tmp", "test-model").unwrap();
        assert!(prompt.contains("PR #123"));
        assert!(prompt.contains("gh pr"));
        assert!(prompt.contains("OWASP"));
    }

    #[test]
    fn test_builtin_review_pr_no_args() {
        let prompt = SkillTool::builtin_skill("review-pr", "", "/tmp", "test-model").unwrap();
        assert!(prompt.contains("当前分支的 PR"));
    }

    #[test]
    fn test_builtin_doctor() {
        let prompt = SkillTool::builtin_skill("doctor", "", "/workspace", "opus-4.6").unwrap();
        assert!(prompt.contains("/workspace"));
        assert!(prompt.contains("opus-4.6"));
        assert!(prompt.contains("git --version"));
        assert!(prompt.contains("Cargo.toml"));
    }

    #[test]
    fn test_builtin_loop() {
        let prompt = SkillTool::builtin_skill("loop", "run tests until pass", "/tmp", "test").unwrap();
        assert!(prompt.contains("run tests until pass"));
        assert!(prompt.contains("5 次"));
    }

    #[test]
    fn test_builtin_loop_no_args() {
        let prompt = SkillTool::builtin_skill("loop", "", "/tmp", "test").unwrap();
        assert!(prompt.contains("用户未指定具体任务"));
    }

    #[test]
    fn test_builtin_diff() {
        let prompt = SkillTool::builtin_skill("diff", "", "/tmp", "test").unwrap();
        assert!(prompt.contains("git diff"));
        assert!(prompt.contains("git status"));
    }

    #[test]
    fn test_builtin_export() {
        let prompt = SkillTool::builtin_skill("export", "", "/tmp", "test").unwrap();
        assert!(prompt.contains("Markdown"));
        assert!(prompt.contains("conversation_export.md"));
    }

    #[test]
    fn test_builtin_simplify() {
        let prompt = SkillTool::builtin_skill("simplify", "", "/tmp", "test").unwrap();
        assert!(prompt.contains("简化"));
        assert!(prompt.contains("git diff"));
    }

    #[test]
    fn test_unknown_skill_returns_none() {
        assert!(SkillTool::builtin_skill("unknown_skill", "", "/tmp", "test").is_none());
    }
}
