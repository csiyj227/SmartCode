use super::diff::DiffParser;
use super::repo::CommitLog;

/// Commit 信息
#[derive(Debug, Clone)]
pub struct CommitInfo {
    /// 提交消息
    pub message: String,
    /// Co-Author 签名
    pub co_author: Option<String>,
    /// 变更类型
    pub change_type: ChangeType,
    /// 涉及的文件
    pub files: Vec<String>,
}

/// 变更类型
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeType {
    /// 新功能
    Feature,
    /// Bug 修复
    Fix,
    /// 重构
    Refactor,
    /// 文档
    Docs,
    /// 测试
    Test,
    /// 构建/依赖
    Build,
    /// 样式/格式
    Style,
    /// 性能优化
    Perf,
    /// 杂项
    Chore,
}

impl ChangeType {
    /// 从 diff 推断变更类型
    pub fn infer_from_files(files: &[String], diff_text: &str) -> Self {
        // 只有测试文件
        if files.iter().all(|f| f.contains("test") || f.contains("spec")) {
            return ChangeType::Test;
        }

        // 只有文档文件
        if files.iter().all(|f| {
            f.ends_with(".md") || f.ends_with(".txt") || f.ends_with(".rst")
                || f.contains("doc")
        }) {
            return ChangeType::Docs;
        }

        // 构建/依赖文件
        if files.iter().all(|f| {
            f == "Cargo.toml" || f == "Cargo.lock" || f == "package.json"
                || f == "package-lock.json" || f.contains("Makefile")
                || f.ends_with(".toml") || f.ends_with(".yaml") || f.ends_with(".yml")
        }) {
            return ChangeType::Build;
        }

        // diff 中有新文件标志
        if diff_text.contains("new file mode") {
            return ChangeType::Feature;
        }

        // diff 中有删除文件标志
        if diff_text.contains("deleted file mode") {
            return ChangeType::Refactor;
        }

        // 默认: 如果改动量小视为 Fix，否则 Feature
        let parsed = DiffParser::parse(diff_text);
        let stats = DiffParser::stats_summary(&parsed);
        if stats.additions < 20 && stats.deletions < 20 {
            ChangeType::Fix
        } else {
            ChangeType::Feature
        }
    }

    /// 返回类型前缀
    pub fn prefix(&self) -> &'static str {
        match self {
            ChangeType::Feature => "feat",
            ChangeType::Fix => "fix",
            ChangeType::Refactor => "refactor",
            ChangeType::Docs => "docs",
            ChangeType::Test => "test",
            ChangeType::Build => "build",
            ChangeType::Style => "style",
            ChangeType::Perf => "perf",
            ChangeType::Chore => "chore",
        }
    }
}

/// 敏感文件模式（不应提交）
const SENSITIVE_PATTERNS: &[&str] = &[
    ".env",
    ".env.local",
    ".env.production",
    "credentials",
    "secret",
    "private_key",
    "id_rsa",
    "id_ed25519",
    ".pem",
    ".key",
    ".p12",
    ".pfx",
    "token.json",
    "service_account",
    ".npmrc",
    ".pypirc",
    "aws_credentials",
];

/// Commit 生成器
///
/// 分析代码变更并生成结构化的 commit message。
pub struct CommitGenerator;

impl CommitGenerator {
    /// 检测是否包含敏感文件
    pub fn detect_sensitive_files(files: &[String]) -> Vec<String> {
        files
            .iter()
            .filter(|f| {
                let lower = f.to_lowercase();
                SENSITIVE_PATTERNS.iter().any(|pat| lower.contains(pat))
            })
            .cloned()
            .collect()
    }

    /// 分析最近 commit 的风格
    pub fn analyze_commit_style(recent: &[CommitLog]) -> CommitStyle {
        if recent.is_empty() {
            return CommitStyle::default();
        }

        let mut uses_conventional = 0;
        let mut uses_imperative = 0;
        let mut total = 0;
        let mut avg_length: usize = 0;

        for commit in recent {
            total += 1;
            avg_length += commit.subject.len();

            // conventional commits: "type: message" or "type(scope): message"
            if commit.subject.contains(": ") {
                let prefix = commit.subject.split(": ").next().unwrap_or("");
                if matches!(prefix.split('(').next().unwrap_or(""),
                    "feat" | "fix" | "refactor" | "docs" | "test" | "build"
                    | "style" | "perf" | "chore" | "ci" | "revert"
                ) {
                    uses_conventional += 1;
                }
            }

            // imperative: starts with a verb (capital letter, no -ing, -ed, -s)
            let first_word = commit.subject.split_whitespace().next().unwrap_or("");
            if first_word.chars().next().map_or(false, |c| c.is_uppercase())
                && !first_word.ends_with("ing")
                && !first_word.ends_with("ed")
            {
                uses_imperative += 1;
            }
        }

        CommitStyle {
            is_conventional: uses_conventional > total / 2,
            is_imperative: uses_imperative > total / 2,
            avg_subject_length: if total > 0 { avg_length / total } else { 50 },
        }
    }

    /// 生成 commit message 提示（送给 LLM 生成最终消息）
    pub fn build_commit_prompt(
        diff_text: &str,
        status_text: &str,
        style: &CommitStyle,
        recent_subjects: &[String],
    ) -> String {
        let parsed = DiffParser::parse(diff_text);
        let stats = DiffParser::stats_summary(&parsed);
        let files = DiffParser::changed_files(&parsed);

        let mut prompt = String::new();
        prompt.push_str("Generate a concise Git commit message for the following changes.\n\n");

        // 风格指导
        if style.is_conventional {
            prompt.push_str("Use Conventional Commits format: type(scope): description\n");
            prompt.push_str("Types: feat, fix, refactor, docs, test, build, style, perf, chore\n");
        }
        if style.is_imperative {
            prompt.push_str("Use imperative mood (e.g., 'Add feature' not 'Added feature').\n");
        }
        prompt.push_str(&format!(
            "Keep the subject line under {} characters.\n",
            style.avg_subject_length.max(50).min(72)
        ));
        prompt.push_str("Focus on the 'why' rather than the 'what'.\n\n");

        // 最近 commit 参考
        if !recent_subjects.is_empty() {
            prompt.push_str("Recent commit message style reference:\n");
            for subj in recent_subjects.iter().take(5) {
                prompt.push_str(&format!("  - {}\n", subj));
            }
            prompt.push('\n');
        }

        // 统计
        prompt.push_str(&format!("Changes: {}\n", stats));
        prompt.push_str(&format!("Files: {}\n\n", files.join(", ")));

        // Git status
        if !status_text.is_empty() {
            prompt.push_str("Git status:\n");
            prompt.push_str(status_text);
            prompt.push_str("\n\n");
        }

        // Diff 内容（限制长度）
        prompt.push_str("Diff:\n```\n");
        if diff_text.len() > 8000 {
            prompt.push_str(crate::utils::truncate::safe_truncate(diff_text, 8000));
            prompt.push_str("\n... (truncated)\n");
        } else {
            prompt.push_str(diff_text);
        }
        prompt.push_str("```\n\n");

        prompt.push_str("Respond with ONLY the commit message (subject line + optional body separated by blank line). ");
        prompt.push_str("End with:\n\nCo-Authored-By: SmartCode <noreply@smartcode.ai>\n");

        prompt
    }

    /// 格式化 commit message（添加 co-author 签名）
    pub fn format_message(subject: &str, body: Option<&str>, co_author: &str) -> String {
        let mut msg = subject.to_string();
        if let Some(body) = body {
            if !body.is_empty() {
                msg.push_str("\n\n");
                msg.push_str(body);
            }
        }
        msg.push_str("\n\n");
        msg.push_str(&format!("Co-Authored-By: {}", co_author));
        msg
    }
}

/// Commit 风格分析结果
#[derive(Debug, Clone)]
pub struct CommitStyle {
    /// 是否使用 Conventional Commits 格式
    pub is_conventional: bool,
    /// 是否使用祈使语气
    pub is_imperative: bool,
    /// 平均 subject 长度
    pub avg_subject_length: usize,
}

impl Default for CommitStyle {
    fn default() -> Self {
        Self {
            is_conventional: false,
            is_imperative: true,
            avg_subject_length: 50,
        }
    }
}

/// PR 创建辅助
pub struct PrGenerator;

impl PrGenerator {
    /// 生成 PR 提示（送给 LLM 生成 PR 标题和描述）
    pub fn build_pr_prompt(
        commits: &[CommitLog],
        diff_stats: &str,
        branch_name: &str,
    ) -> String {
        let mut prompt = String::new();
        prompt.push_str("Generate a Pull Request title and description.\n\n");
        prompt.push_str("Requirements:\n");
        prompt.push_str("- Title: under 70 characters, concise\n");
        prompt.push_str("- Description: ## Summary with 1-3 bullet points, ## Test plan with checklist\n\n");

        prompt.push_str(&format!("Branch: {}\n", branch_name));
        prompt.push_str(&format!("Stats: {}\n\n", diff_stats));

        prompt.push_str("Commits:\n");
        for commit in commits {
            prompt.push_str(&format!("  - {} ({})\n", commit.subject, &commit.hash[..7.min(commit.hash.len())]));
            if let Some(ref body) = commit.body {
                for line in body.lines().take(3) {
                    prompt.push_str(&format!("    {}\n", line));
                }
            }
        }
        prompt.push('\n');

        prompt.push_str("Respond with:\nTITLE: <pr title>\nBODY:\n<pr body in markdown>\n");

        prompt
    }

    /// 解析 LLM 生成的 PR 标题和描述
    pub fn parse_pr_response(response: &str) -> (String, String) {
        let mut title = String::new();
        let mut body = String::new();
        let mut in_body = false;

        for line in response.lines() {
            if line.starts_with("TITLE:") {
                title = line.strip_prefix("TITLE:").unwrap_or("").trim().to_string();
            } else if line.starts_with("BODY:") {
                in_body = true;
            } else if in_body {
                if !body.is_empty() {
                    body.push('\n');
                }
                body.push_str(line);
            }
        }

        // Fallback: 如果没有结构化格式，第一行是标题
        if title.is_empty() {
            let mut lines = response.lines();
            title = lines.next().unwrap_or("Update").to_string();
            body = lines.collect::<Vec<_>>().join("\n");
        }

        // 截断过长的标题
        if title.len() > 70 {
            title = format!("{}...", crate::utils::truncate::safe_truncate(&title, 67));
        }

        (title, body.trim().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_change_type_from_test_files() {
        let files = vec!["tests/foo_test.rs".to_string()];
        assert_eq!(ChangeType::infer_from_files(&files, ""), ChangeType::Test);
    }

    #[test]
    fn test_change_type_from_docs() {
        let files = vec!["README.md".to_string()];
        assert_eq!(ChangeType::infer_from_files(&files, ""), ChangeType::Docs);
    }

    #[test]
    fn test_change_type_from_build() {
        let files = vec!["Cargo.toml".to_string()];
        assert_eq!(ChangeType::infer_from_files(&files, ""), ChangeType::Build);
    }

    #[test]
    fn test_change_type_new_file() {
        let files = vec!["src/new.rs".to_string()];
        assert_eq!(
            ChangeType::infer_from_files(&files, "new file mode 100644"),
            ChangeType::Feature
        );
    }

    #[test]
    fn test_change_type_prefix() {
        assert_eq!(ChangeType::Feature.prefix(), "feat");
        assert_eq!(ChangeType::Fix.prefix(), "fix");
        assert_eq!(ChangeType::Refactor.prefix(), "refactor");
    }

    #[test]
    fn test_detect_sensitive_files() {
        let files = vec![
            "src/main.rs".to_string(),
            ".env".to_string(),
            "config/secrets.json".to_string(),
        ];
        let sensitive = CommitGenerator::detect_sensitive_files(&files);
        assert_eq!(sensitive.len(), 2);
        assert!(sensitive.contains(&".env".to_string()));
    }

    #[test]
    fn test_detect_no_sensitive_files() {
        let files = vec!["src/main.rs".to_string(), "Cargo.toml".to_string()];
        let sensitive = CommitGenerator::detect_sensitive_files(&files);
        assert!(sensitive.is_empty());
    }

    #[test]
    fn test_analyze_commit_style_conventional() {
        let commits = vec![
            CommitLog {
                hash: "a".to_string(),
                author_name: "A".to_string(),
                author_email: "".to_string(),
                subject: "feat: add user auth".to_string(),
                body: None,
            },
            CommitLog {
                hash: "b".to_string(),
                author_name: "B".to_string(),
                author_email: "".to_string(),
                subject: "fix: resolve login bug".to_string(),
                body: None,
            },
        ];
        let style = CommitGenerator::analyze_commit_style(&commits);
        assert!(style.is_conventional);
    }

    #[test]
    fn test_analyze_commit_style_empty() {
        let style = CommitGenerator::analyze_commit_style(&[]);
        assert!(!style.is_conventional);
        assert!(style.is_imperative);
    }

    #[test]
    fn test_format_message() {
        let msg = CommitGenerator::format_message(
            "Add new feature",
            Some("Detailed description"),
            "SmartCode <noreply@smartcode.ai>",
        );
        assert!(msg.contains("Add new feature"));
        assert!(msg.contains("Detailed description"));
        assert!(msg.contains("Co-Authored-By:"));
    }

    #[test]
    fn test_format_message_no_body() {
        let msg = CommitGenerator::format_message(
            "Fix bug",
            None,
            "SmartCode <noreply@smartcode.ai>",
        );
        assert!(msg.starts_with("Fix bug"));
        assert!(msg.contains("Co-Authored-By:"));
    }

    #[test]
    fn test_build_commit_prompt() {
        let diff = "diff --git a/f.rs b/f.rs\n--- a/f.rs\n+++ b/f.rs\n@@ -1,1 +1,2 @@\n+new\n old\n";
        let prompt = CommitGenerator::build_commit_prompt(
            diff,
            "M f.rs",
            &CommitStyle::default(),
            &["Previous commit".to_string()],
        );
        assert!(prompt.contains("commit message"));
        assert!(prompt.contains("Previous commit"));
    }

    #[test]
    fn test_parse_pr_response_structured() {
        let response = "TITLE: Add user authentication\nBODY:\n## Summary\n- Added login\n";
        let (title, body) = PrGenerator::parse_pr_response(response);
        assert_eq!(title, "Add user authentication");
        assert!(body.contains("Summary"));
    }

    #[test]
    fn test_parse_pr_response_fallback() {
        let response = "Fix the login bug\n\nThis fixes the issue where...";
        let (title, body) = PrGenerator::parse_pr_response(response);
        assert_eq!(title, "Fix the login bug");
        assert!(body.contains("fixes"));
    }

    #[test]
    fn test_parse_pr_response_long_title() {
        let long = "A".repeat(100);
        let response = format!("TITLE: {}\nBODY:\nstuff", long);
        let (title, _body) = PrGenerator::parse_pr_response(&response);
        assert!(title.len() <= 70);
        assert!(title.ends_with("..."));
    }
}
