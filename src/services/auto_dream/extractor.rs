//! 记忆提取器
//!
//! 从工具调用结果和对话内容中提取值得记忆的信息候选。
//! 支持实体提取、对话分析、去重校验、置信度评分和批量提取。

use std::collections::HashSet;

/// 提取的记忆候选
#[derive(Debug, Clone)]
pub struct MemoryCandidate {
    /// 记忆名称
    pub name: String,
    /// 记忆内容
    pub content: String,
    /// 记忆类型
    pub memory_type: String,
    /// 信心度 (0.0-1.0)
    pub confidence: f64,
    /// 来源标签（如 "tool:bash", "conversation", "entity"）
    pub source: String,
    /// 关联的实体列表
    pub entities: Vec<String>,
}

impl MemoryCandidate {
    /// 创建新的记忆候选
    pub fn new(
        name: impl Into<String>,
        content: impl Into<String>,
        memory_type: impl Into<String>,
        confidence: f64,
    ) -> Self {
        Self {
            name: name.into(),
            content: content.into(),
            memory_type: memory_type.into(),
            confidence: confidence.clamp(0.0, 1.0),
            source: String::new(),
            entities: Vec::new(),
        }
    }

    /// 设置来源
    pub fn with_source(mut self, source: impl Into<String>) -> Self {
        self.source = source.into();
        self
    }

    /// 设置关联实体
    pub fn with_entities(mut self, entities: Vec<String>) -> Self {
        self.entities = entities;
        self
    }
}

/// 提取到的实体
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ExtractedEntity {
    /// 实体文本
    pub text: String,
    /// 实体类别
    pub category: EntityCategory,
}

/// 实体类别
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum EntityCategory {
    /// 文件路径
    FilePath,
    /// 人名
    PersonName,
    /// 项目/包名
    ProjectName,
    /// 编程语言
    Language,
    /// 工具/框架名
    ToolName,
    /// URL
    Url,
    /// 配置项
    ConfigKey,
}

impl std::fmt::Display for EntityCategory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EntityCategory::FilePath => write!(f, "file_path"),
            EntityCategory::PersonName => write!(f, "person_name"),
            EntityCategory::ProjectName => write!(f, "project_name"),
            EntityCategory::Language => write!(f, "language"),
            EntityCategory::ToolName => write!(f, "tool_name"),
            EntityCategory::Url => write!(f, "url"),
            EntityCategory::ConfigKey => write!(f, "config_key"),
        }
    }
}

/// 对话轮次
#[derive(Debug, Clone)]
pub struct ConversationTurn {
    /// 用户消息
    pub user_message: String,
    /// 助手回复
    pub assistant_response: String,
    /// 工具调用结果（可选）
    pub tool_results: Vec<ToolResult>,
}

/// 工具调用结果
#[derive(Debug, Clone)]
pub struct ToolResult {
    pub tool_name: String,
    pub input: serde_json::Value,
    pub output: String,
}

/// 记忆提取器
///
/// 使用启发式规则从工具输出和对话中提取有价值的信息。
pub struct MemoryExtractor;

impl MemoryExtractor {
    /// 从工具结果中提取记忆候选
    ///
    /// # 参数
    /// - `tool_name`: 工具名称
    /// - `tool_input`: 工具输入参数
    /// - `tool_output`: 工具输出文本
    pub fn extract_from_tool_results(
        tool_name: &str,
        tool_input: &serde_json::Value,
        tool_output: &str,
    ) -> Vec<MemoryCandidate> {
        let mut candidates = Vec::new();

        match tool_name {
            "bash" => {
                Self::extract_from_bash(tool_input, tool_output, &mut candidates);
            }
            "read" => {
                Self::extract_from_read(tool_input, tool_output, &mut candidates);
            }
            "glob" | "grep" => {
                Self::extract_from_search(tool_name, tool_input, tool_output, &mut candidates);
            }
            "write" | "edit" => {
                Self::extract_from_write(tool_name, tool_input, &mut candidates);
            }
            _ => {}
        }

        // 为所有候选添加来源标签
        for c in &mut candidates {
            if c.source.is_empty() {
                c.source = format!("tool:{}", tool_name);
            }
        }

        candidates
    }

    /// 从对话中提取用户偏好
    ///
    /// # 参数
    /// - `user_message`: 用户消息
    /// - `assistant_response`: 助手回复
    pub fn extract_user_preferences(
        user_message: &str,
        assistant_response: &str,
    ) -> Vec<MemoryCandidate> {
        let mut candidates = Vec::new();

        // 检测用户偏好关键词
        let preference_patterns = [
            ("always", "用户偏好"),
            ("never", "用户偏好"),
            ("prefer", "用户偏好"),
            ("don't like", "用户偏好"),
            ("please use", "用户偏好"),
            ("请用", "用户偏好"),
            ("总是", "用户偏好"),
            ("不要", "用户偏好"),
            ("我喜欢", "用户偏好"),
        ];

        let msg_lower = user_message.to_lowercase();
        for (pattern, pref_type) in &preference_patterns {
            if msg_lower.contains(pattern) {
                candidates.push(
                    MemoryCandidate::new(
                        format!(
                            "User preference: {}",
                            &user_message[..user_message.len().min(50)]
                        ),
                        user_message.to_string(),
                        pref_type.to_string(),
                        0.6,
                    )
                    .with_source("conversation"),
                );
                break; // 每条消息最多一个偏好候选
            }
        }

        // 检测纠错模式（用户纠正助手的行为）
        let correction_patterns = [
            "no, I meant",
            "that's wrong",
            "不对",
            "不是这样",
            "应该是",
            "correct way is",
        ];

        for pattern in &correction_patterns {
            if msg_lower.contains(&pattern.to_lowercase()) {
                candidates.push(
                    MemoryCandidate::new(
                        "User correction",
                        format!(
                            "User said: {}\nContext: {}",
                            user_message,
                            &assistant_response[..assistant_response.len().min(200)]
                        ),
                        "feedback",
                        0.7,
                    )
                    .with_source("conversation"),
                );
                break;
            }
        }

        candidates
    }

    /// 从对话中分析值得记忆的事实
    ///
    /// 识别用户明确陈述的事实性信息，如项目要求、架构决策等。
    pub fn extract_conversation_facts(
        user_message: &str,
        assistant_response: &str,
    ) -> Vec<MemoryCandidate> {
        let mut candidates = Vec::new();
        let msg_lower = user_message.to_lowercase();

        // 检测架构/设计决策
        let decision_patterns = [
            "we decided",
            "let's go with",
            "the approach is",
            "我们决定",
            "方案是",
            "架构",
            "design",
            "architecture",
        ];
        for pattern in &decision_patterns {
            if msg_lower.contains(pattern) {
                candidates.push(
                    MemoryCandidate::new(
                        "Design decision",
                        format!("Decision: {}", user_message),
                        "decision",
                        0.75,
                    )
                    .with_source("conversation"),
                );
                break;
            }
        }

        // 检测项目要求/约束
        let requirement_patterns = [
            "must",
            "should",
            "requirement",
            "constraint",
            "必须",
            "需要",
            "要求",
            "不能",
            "cannot",
        ];
        for pattern in &requirement_patterns {
            if msg_lower.contains(pattern) {
                // 排除太短或太通用的句子
                if user_message.len() > 20 {
                    candidates.push(
                        MemoryCandidate::new(
                            "Project requirement",
                            user_message.to_string(),
                            "requirement",
                            0.6,
                        )
                        .with_source("conversation"),
                    );
                    break;
                }
            }
        }

        // 检测技术栈信息
        let tech_patterns = [
            ("rust", "Rust"),
            ("python", "Python"),
            ("typescript", "TypeScript"),
            ("javascript", "JavaScript"),
            ("react", "React"),
            ("vue", "Vue"),
            ("docker", "Docker"),
            ("kubernetes", "Kubernetes"),
            ("postgres", "PostgreSQL"),
            ("redis", "Redis"),
        ];

        let mut found_techs = Vec::new();
        for (pattern, name) in &tech_patterns {
            if msg_lower.contains(pattern)
                && (msg_lower.contains("use") || msg_lower.contains("using")
                    || msg_lower.contains("用") || msg_lower.contains("项目"))
            {
                found_techs.push(name.to_string());
            }
        }

        if !found_techs.is_empty() {
            candidates.push(
                MemoryCandidate::new(
                    "Tech stack",
                    format!("Technologies mentioned: {}", found_techs.join(", ")),
                    "project",
                    0.5,
                )
                .with_source("conversation")
                .with_entities(found_techs),
            );
        }

        // 检测助手回复中确认的事实
        let resp_lower = assistant_response.to_lowercase();
        if (resp_lower.contains("i'll remember") || resp_lower.contains("noted")
            || resp_lower.contains("understood") || resp_lower.contains("记住")
            || resp_lower.contains("了解"))
            && user_message.len() > 10
        {
            candidates.push(
                MemoryCandidate::new(
                    "Acknowledged fact",
                    user_message.to_string(),
                    "fact",
                    0.65,
                )
                .with_source("conversation"),
            );
        }

        candidates
    }

    /// 实体提取
    ///
    /// 从文本中提取文件路径、人名、项目名等实体。
    pub fn extract_entities(text: &str) -> Vec<ExtractedEntity> {
        let mut entities = Vec::new();
        let mut seen = HashSet::new();

        // 提取文件路径
        for word in text.split_whitespace() {
            let cleaned = word.trim_matches(|c: char| !c.is_alphanumeric() && c != '/' && c != '.' && c != '_' && c != '-');
            if Self::looks_like_file_path(cleaned) {
                let entity = ExtractedEntity {
                    text: cleaned.to_string(),
                    category: EntityCategory::FilePath,
                };
                if seen.insert(entity.text.clone()) {
                    entities.push(entity);
                }
            }
        }

        // 提取 URL
        for word in text.split_whitespace() {
            let cleaned = word.trim_matches(|c: char| c == '(' || c == ')' || c == '<' || c == '>');
            if cleaned.starts_with("http://") || cleaned.starts_with("https://") {
                let entity = ExtractedEntity {
                    text: cleaned.to_string(),
                    category: EntityCategory::Url,
                };
                if seen.insert(entity.text.clone()) {
                    entities.push(entity);
                }
            }
        }

        // 提取编程语言关键词
        let languages = [
            "Rust", "Python", "TypeScript", "JavaScript", "Go", "Java",
            "C++", "Ruby", "Swift", "Kotlin",
        ];
        let text_lower = text.to_lowercase();
        for lang in &languages {
            if text_lower.contains(&lang.to_lowercase()) {
                let entity = ExtractedEntity {
                    text: lang.to_string(),
                    category: EntityCategory::Language,
                };
                if seen.insert(entity.text.clone()) {
                    entities.push(entity);
                }
            }
        }

        // 提取工具/框架名
        let tools = [
            "Docker", "Kubernetes", "React", "Vue", "Angular",
            "Django", "Flask", "Express", "Tokio", "Actix",
        ];
        for tool in &tools {
            if text_lower.contains(&tool.to_lowercase()) {
                let entity = ExtractedEntity {
                    text: tool.to_string(),
                    category: EntityCategory::ToolName,
                };
                if seen.insert(entity.text.clone()) {
                    entities.push(entity);
                }
            }
        }

        entities
    }

    /// 判断字符串是否看起来像文件路径
    fn looks_like_file_path(s: &str) -> bool {
        if s.len() < 3 {
            return false;
        }
        // 绝对路径或包含目录分隔符的相对路径
        let has_path_sep = s.contains('/');
        // 包含文件扩展名
        let has_extension = s.rfind('.').map_or(false, |dot_pos| {
            let ext = &s[dot_pos + 1..];
            !ext.is_empty() && ext.len() <= 10 && ext.chars().all(|c| c.is_alphanumeric())
        });
        // 以常见的路径前缀开头
        let common_starts = ["src/", "lib/", "./", "../", "/", "tests/", "docs/"];
        let starts_like_path = common_starts.iter().any(|p| s.starts_with(p));

        (has_path_sep && has_extension) || (starts_like_path && has_extension)
    }

    /// 去重校验：过滤掉与现有记忆重复的候选
    ///
    /// # 参数
    /// - `candidates`: 待校验的候选列表
    /// - `existing_memories`: 已存在的记忆内容列表
    /// - `similarity_threshold`: 相似度阈值 (0.0-1.0)
    pub fn dedup_against_existing(
        candidates: Vec<MemoryCandidate>,
        existing_memories: &[String],
        similarity_threshold: f64,
    ) -> Vec<MemoryCandidate> {
        candidates
            .into_iter()
            .filter(|candidate| {
                !existing_memories.iter().any(|existing| {
                    Self::text_similarity(&candidate.content, existing) >= similarity_threshold
                })
            })
            .collect()
    }

    /// 简单的文本相似度计算（基于共同词语比例）
    fn text_similarity(a: &str, b: &str) -> f64 {
        let words_a: HashSet<&str> = a.split_whitespace().collect();
        let words_b: HashSet<&str> = b.split_whitespace().collect();

        if words_a.is_empty() && words_b.is_empty() {
            return 1.0;
        }
        if words_a.is_empty() || words_b.is_empty() {
            return 0.0;
        }

        let intersection = words_a.intersection(&words_b).count();
        let union = words_a.union(&words_b).count();

        if union == 0 {
            0.0
        } else {
            intersection as f64 / union as f64
        }
    }

    /// 批量提取：从多轮对话中提取记忆候选
    ///
    /// 综合分析多轮对话，提取偏好、事实、实体和工具结果。
    pub fn batch_extract(
        turns: &[ConversationTurn],
        confidence_threshold: f64,
    ) -> Vec<MemoryCandidate> {
        let mut all_candidates = Vec::new();

        for turn in turns {
            // 用户偏好
            let prefs = Self::extract_user_preferences(
                &turn.user_message,
                &turn.assistant_response,
            );
            all_candidates.extend(prefs);

            // 对话事实
            let facts = Self::extract_conversation_facts(
                &turn.user_message,
                &turn.assistant_response,
            );
            all_candidates.extend(facts);

            // 工具结果
            for tool_result in &turn.tool_results {
                let tool_candidates = Self::extract_from_tool_results(
                    &tool_result.tool_name,
                    &tool_result.input,
                    &tool_result.output,
                );
                all_candidates.extend(tool_candidates);
            }

            // 实体提取
            let entities = Self::extract_entities(&turn.user_message);
            if !entities.is_empty() {
                let entity_names: Vec<String> = entities.iter().map(|e| e.text.clone()).collect();
                let entity_descs: Vec<String> = entities
                    .iter()
                    .map(|e| format!("{} ({})", e.text, e.category))
                    .collect();
                all_candidates.push(
                    MemoryCandidate::new(
                        "Entities mentioned",
                        entity_descs.join(", "),
                        "entity",
                        0.4,
                    )
                    .with_source("entity_extraction")
                    .with_entities(entity_names),
                );
            }
        }

        // 跨轮次去重
        all_candidates = Self::dedup_candidates(all_candidates);

        // 按信心度过滤
        Self::filter_candidates(all_candidates, confidence_threshold)
    }

    /// 在候选列表内部去重
    fn dedup_candidates(candidates: Vec<MemoryCandidate>) -> Vec<MemoryCandidate> {
        let mut seen_keys = HashSet::new();
        let mut result = Vec::new();

        for candidate in candidates {
            // 使用名称+类型作为去重键
            let key = format!("{}:{}", candidate.memory_type, candidate.name);
            if seen_keys.insert(key) {
                result.push(candidate);
            }
        }

        result
    }

    /// 置信度评分调整
    ///
    /// 根据上下文信号调整候选的置信度。
    pub fn adjust_confidence(candidates: &mut [MemoryCandidate], context_signals: &ContextSignals) {
        for candidate in candidates.iter_mut() {
            let mut score = candidate.confidence;

            // 如果用户重复提到，提高置信度
            if context_signals.mention_count > 1 {
                score += 0.1 * (context_signals.mention_count as f64 - 1.0).min(3.0);
            }

            // 如果有实体关联，轻微提高
            if !candidate.entities.is_empty() {
                score += 0.05;
            }

            // 如果是近期对话，轻微提高
            if context_signals.is_recent {
                score += 0.05;
            }

            // 如果内容太短，降低置信度
            if candidate.content.len() < 20 {
                score -= 0.1;
            }

            candidate.confidence = score.clamp(0.0, 1.0);
        }
    }

    /// 过滤低信心候选
    pub fn filter_candidates(
        candidates: Vec<MemoryCandidate>,
        threshold: f64,
    ) -> Vec<MemoryCandidate> {
        candidates
            .into_iter()
            .filter(|c| c.confidence >= threshold)
            .collect()
    }

    /// 从 bash 命令输出中提取信息
    fn extract_from_bash(
        tool_input: &serde_json::Value,
        tool_output: &str,
        candidates: &mut Vec<MemoryCandidate>,
    ) {
        let command = tool_input
            .get("command")
            .and_then(|c| c.as_str())
            .unwrap_or("");

        // 检测项目结构发现（如 package.json, Cargo.toml 等）
        if command.contains("cat") || command.contains("head") {
            if tool_output.contains("\"name\"") || tool_output.contains("[package]") {
                candidates.push(
                    MemoryCandidate::new(
                        "Project configuration discovered",
                        format!(
                            "Command: {}\nOutput snippet: {}",
                            command,
                            &tool_output[..tool_output.len().min(500)]
                        ),
                        "project",
                        0.5,
                    )
                    .with_source("tool:bash"),
                );
            }
        }

        // 检测版本信息
        if command.contains("--version") || command.contains("-v") {
            if !tool_output.is_empty() && tool_output.len() < 200 {
                candidates.push(
                    MemoryCandidate::new(
                        format!(
                            "Tool version: {}",
                            command.split_whitespace().next().unwrap_or("unknown")
                        ),
                        tool_output.trim().to_string(),
                        "reference",
                        0.4,
                    )
                    .with_source("tool:bash"),
                );
            }
        }

        // 检测错误模式
        if tool_output.contains("error") || tool_output.contains("Error") || tool_output.contains("ERROR") {
            if command.len() > 3 && tool_output.len() < 1000 {
                candidates.push(
                    MemoryCandidate::new(
                        format!("Error encountered: {}", &command[..command.len().min(50)]),
                        format!("Command: {}\nError: {}", command, &tool_output[..tool_output.len().min(300)]),
                        "error",
                        0.45,
                    )
                    .with_source("tool:bash"),
                );
            }
        }

        // 检测 git 相关信息
        if command.starts_with("git ") {
            if command.contains("remote") || command.contains("config") {
                candidates.push(
                    MemoryCandidate::new(
                        "Git configuration",
                        format!("Command: {}\nOutput: {}", command, &tool_output[..tool_output.len().min(300)]),
                        "project",
                        0.45,
                    )
                    .with_source("tool:bash"),
                );
            }
        }
    }

    /// 从文件读取中提取信息
    fn extract_from_read(
        tool_input: &serde_json::Value,
        _tool_output: &str,
        candidates: &mut Vec<MemoryCandidate>,
    ) {
        let path = tool_input
            .get("file_path")
            .or_else(|| tool_input.get("path"))
            .and_then(|p| p.as_str())
            .unwrap_or("");

        // 配置文件读取
        let config_files = [
            "Cargo.toml",
            "package.json",
            "pyproject.toml",
            "tsconfig.json",
            ".eslintrc",
            "Makefile",
        ];

        for config in &config_files {
            if path.ends_with(config) {
                candidates.push(
                    MemoryCandidate::new(
                        format!("Project uses {}", config),
                        format!("Configuration file found at: {}", path),
                        "project",
                        0.4,
                    )
                    .with_source("tool:read")
                    .with_entities(vec![path.to_string()]),
                );
                break;
            }
        }
    }

    /// 从搜索结果中提取信息
    fn extract_from_search(
        tool_name: &str,
        tool_input: &serde_json::Value,
        tool_output: &str,
        candidates: &mut Vec<MemoryCandidate>,
    ) {
        let pattern = tool_input
            .get("pattern")
            .and_then(|p| p.as_str())
            .unwrap_or("");

        // 如果搜索返回大量结果，可能揭示项目结构
        let result_lines = tool_output.lines().count();
        if result_lines > 10 {
            candidates.push(
                MemoryCandidate::new(
                    format!("Search pattern '{}' has many matches", pattern),
                    format!(
                        "Tool: {}, Pattern: {}, Result count: {}",
                        tool_name, pattern, result_lines
                    ),
                    "reference",
                    0.3,
                )
                .with_source(format!("tool:{}", tool_name)),
            );
        }

        // 提取搜索结果中的文件路径
        let mut unique_dirs = HashSet::new();
        for line in tool_output.lines().take(50) {
            if let Some(colon_pos) = line.find(':') {
                let file_path = &line[..colon_pos];
                if let Some(last_slash) = file_path.rfind('/') {
                    unique_dirs.insert(file_path[..last_slash].to_string());
                }
            }
        }
        if unique_dirs.len() > 3 {
            let dirs: Vec<String> = unique_dirs.into_iter().take(10).collect();
            candidates.push(
                MemoryCandidate::new(
                    format!("Project directories for '{}'", pattern),
                    format!("Directories: {}", dirs.join(", ")),
                    "project",
                    0.35,
                )
                .with_source(format!("tool:{}", tool_name)),
            );
        }
    }

    /// 从写入/编辑操作中提取信息
    fn extract_from_write(
        tool_name: &str,
        tool_input: &serde_json::Value,
        candidates: &mut Vec<MemoryCandidate>,
    ) {
        let path = tool_input
            .get("file_path")
            .or_else(|| tool_input.get("path"))
            .and_then(|p| p.as_str())
            .unwrap_or("");

        if !path.is_empty() {
            candidates.push(
                MemoryCandidate::new(
                    format!("File modified: {}", path),
                    format!("File {} via {}", path, tool_name),
                    "activity",
                    0.35,
                )
                .with_source(format!("tool:{}", tool_name))
                .with_entities(vec![path.to_string()]),
            );
        }
    }
}

/// 上下文信号，用于调整置信度
#[derive(Debug, Clone, Default)]
pub struct ContextSignals {
    /// 此话题被提到的次数
    pub mention_count: usize,
    /// 是否在近期对话中（最近 5 轮）
    pub is_recent: bool,
    /// 用户是否主动提及
    pub user_initiated: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_memory_candidate_creation() {
        let c = MemoryCandidate::new("test", "content", "user", 0.8);
        assert_eq!(c.name, "test");
        assert_eq!(c.confidence, 0.8);
    }

    #[test]
    fn test_confidence_clamping() {
        let c = MemoryCandidate::new("test", "content", "user", 1.5);
        assert_eq!(c.confidence, 1.0);
        let c = MemoryCandidate::new("test", "content", "user", -0.5);
        assert_eq!(c.confidence, 0.0);
    }

    #[test]
    fn test_extract_from_bash_version() {
        let input = json!({"command": "rustc --version"});
        let output = "rustc 1.80.0 (2024-07-25)";
        let candidates = MemoryExtractor::extract_from_tool_results("bash", &input, output);
        assert!(!candidates.is_empty());
        assert!(candidates.iter().any(|c| c.memory_type == "reference"));
    }

    #[test]
    fn test_extract_from_read_config() {
        let input = json!({"file_path": "/project/Cargo.toml"});
        let output = "[package]\nname = \"test\"";
        let candidates = MemoryExtractor::extract_from_tool_results("read", &input, output);
        assert!(!candidates.is_empty());
        assert!(candidates.iter().any(|c| c.name.contains("Cargo.toml")));
    }

    #[test]
    fn test_extract_user_preferences() {
        let candidates = MemoryExtractor::extract_user_preferences(
            "I always prefer to use tabs over spaces",
            "Sure, I'll use tabs.",
        );
        assert!(!candidates.is_empty());
    }

    #[test]
    fn test_extract_user_correction() {
        let candidates = MemoryExtractor::extract_user_preferences(
            "No, that's wrong, the function should return Option",
            "I used Result for the return type...",
        );
        assert!(!candidates.is_empty());
        assert!(candidates.iter().any(|c| c.memory_type == "feedback"));
    }

    #[test]
    fn test_no_preferences_in_normal_message() {
        let candidates = MemoryExtractor::extract_user_preferences(
            "What is the current time?",
            "It's 3pm.",
        );
        assert!(candidates.is_empty());
    }

    #[test]
    fn test_filter_candidates() {
        let candidates = vec![
            MemoryCandidate::new("high", "c", "t", 0.9),
            MemoryCandidate::new("low", "c", "t", 0.3),
            MemoryCandidate::new("medium", "c", "t", 0.6),
        ];
        let filtered = MemoryExtractor::filter_candidates(candidates, 0.5);
        assert_eq!(filtered.len(), 2);
        assert!(filtered.iter().all(|c| c.confidence >= 0.5));
    }

    #[test]
    fn test_extract_from_search_many_results() {
        let input = json!({"pattern": "TODO"});
        let output = (0..20)
            .map(|i| format!("file{}.rs:10: TODO item", i))
            .collect::<Vec<_>>()
            .join("\n");
        let candidates = MemoryExtractor::extract_from_tool_results("grep", &input, &output);
        assert!(!candidates.is_empty());
    }

    #[test]
    fn test_extract_from_unknown_tool() {
        let candidates =
            MemoryExtractor::extract_from_tool_results("unknown_tool", &json!({}), "output");
        assert!(candidates.is_empty());
    }

    // --- 新增测试 ---

    #[test]
    fn test_extract_entities_file_paths() {
        let text = "Please edit src/main.rs and check tests/test_util.rs";
        let entities = MemoryExtractor::extract_entities(text);
        let file_paths: Vec<_> = entities
            .iter()
            .filter(|e| e.category == EntityCategory::FilePath)
            .collect();
        assert!(file_paths.len() >= 2);
    }

    #[test]
    fn test_extract_entities_urls() {
        let text = "Check https://github.com/example/repo for details";
        let entities = MemoryExtractor::extract_entities(text);
        let urls: Vec<_> = entities
            .iter()
            .filter(|e| e.category == EntityCategory::Url)
            .collect();
        assert_eq!(urls.len(), 1);
        assert!(urls[0].text.contains("github.com"));
    }

    #[test]
    fn test_extract_entities_languages() {
        let text = "This project uses Rust and Python";
        let entities = MemoryExtractor::extract_entities(text);
        let langs: Vec<_> = entities
            .iter()
            .filter(|e| e.category == EntityCategory::Language)
            .collect();
        assert_eq!(langs.len(), 2);
    }

    #[test]
    fn test_dedup_against_existing() {
        let candidates = vec![
            MemoryCandidate::new("dup", "this is duplicate content", "test", 0.8),
            MemoryCandidate::new("new", "completely new information here", "test", 0.7),
        ];
        let existing = vec!["this is duplicate content".to_string()];
        let result = MemoryExtractor::dedup_against_existing(candidates, &existing, 0.8);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].name, "new");
    }

    #[test]
    fn test_text_similarity() {
        let sim = MemoryExtractor::text_similarity("hello world", "hello world");
        assert!((sim - 1.0).abs() < f64::EPSILON);

        let sim = MemoryExtractor::text_similarity("hello world", "goodbye moon");
        assert!(sim < 0.5);

        let sim = MemoryExtractor::text_similarity("", "");
        assert!((sim - 1.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_batch_extract() {
        let turns = vec![
            ConversationTurn {
                user_message: "I always prefer spaces over tabs".to_string(),
                assistant_response: "Understood, I'll use spaces.".to_string(),
                tool_results: vec![],
            },
            ConversationTurn {
                user_message: "Check the file src/lib.rs".to_string(),
                assistant_response: "Let me read that file.".to_string(),
                tool_results: vec![ToolResult {
                    tool_name: "read".to_string(),
                    input: json!({"file_path": "src/lib.rs"}),
                    output: "pub fn main() {}".to_string(),
                }],
            },
        ];
        let candidates = MemoryExtractor::batch_extract(&turns, 0.3);
        assert!(!candidates.is_empty());
    }

    #[test]
    fn test_conversation_facts_design_decision() {
        let candidates = MemoryExtractor::extract_conversation_facts(
            "We decided to use a microservices architecture",
            "Great choice for scalability.",
        );
        assert!(candidates.iter().any(|c| c.memory_type == "decision"));
    }

    #[test]
    fn test_conversation_facts_tech_stack() {
        let candidates = MemoryExtractor::extract_conversation_facts(
            "We are using Rust for this project",
            "Rust is a great choice for performance.",
        );
        assert!(candidates.iter().any(|c| c.memory_type == "project"));
    }

    #[test]
    fn test_adjust_confidence() {
        let mut candidates = vec![MemoryCandidate::new("test", "some content here for testing", "ref", 0.5)];
        let signals = ContextSignals {
            mention_count: 3,
            is_recent: true,
            user_initiated: true,
        };
        MemoryExtractor::adjust_confidence(&mut candidates, &signals);
        assert!(candidates[0].confidence > 0.5);
    }

    #[test]
    fn test_adjust_confidence_short_content() {
        let mut candidates = vec![MemoryCandidate::new("test", "short", "ref", 0.5)];
        let signals = ContextSignals::default();
        MemoryExtractor::adjust_confidence(&mut candidates, &signals);
        assert!(candidates[0].confidence < 0.5);
    }

    #[test]
    fn test_looks_like_file_path() {
        assert!(MemoryExtractor::looks_like_file_path("src/main.rs"));
        assert!(MemoryExtractor::looks_like_file_path("./config.toml"));
        assert!(MemoryExtractor::looks_like_file_path("/usr/local/bin/test.sh"));
        assert!(!MemoryExtractor::looks_like_file_path("hello"));
        assert!(!MemoryExtractor::looks_like_file_path("ab"));
    }

    #[test]
    fn test_extract_from_write_tool() {
        let input = json!({"file_path": "/project/src/new_file.rs"});
        let candidates = MemoryExtractor::extract_from_tool_results("write", &input, "");
        assert!(!candidates.is_empty());
        assert!(candidates.iter().any(|c| c.memory_type == "activity"));
    }

    #[test]
    fn test_extract_from_bash_error() {
        let input = json!({"command": "cargo build"});
        let output = "error[E0308]: mismatched types";
        let candidates = MemoryExtractor::extract_from_tool_results("bash", &input, output);
        assert!(candidates.iter().any(|c| c.memory_type == "error"));
    }

    #[test]
    fn test_extract_from_bash_git() {
        let input = json!({"command": "git remote -v"});
        let output = "origin\thttps://github.com/user/repo.git (fetch)";
        let candidates = MemoryExtractor::extract_from_tool_results("bash", &input, output);
        assert!(candidates.iter().any(|c| c.memory_type == "project"));
    }

    #[test]
    fn test_entity_category_display() {
        assert_eq!(EntityCategory::FilePath.to_string(), "file_path");
        assert_eq!(EntityCategory::Url.to_string(), "url");
        assert_eq!(EntityCategory::Language.to_string(), "language");
    }

    #[test]
    fn test_memory_candidate_with_source() {
        let c = MemoryCandidate::new("test", "content", "type", 0.5)
            .with_source("conversation");
        assert_eq!(c.source, "conversation");
    }

    #[test]
    fn test_memory_candidate_with_entities() {
        let c = MemoryCandidate::new("test", "content", "type", 0.5)
            .with_entities(vec!["entity1".into(), "entity2".into()]);
        assert_eq!(c.entities.len(), 2);
    }

    #[test]
    fn test_dedup_candidates_internal() {
        let candidates = vec![
            MemoryCandidate::new("same_name", "content1", "same_type", 0.8),
            MemoryCandidate::new("same_name", "content2", "same_type", 0.7),
            MemoryCandidate::new("different", "content3", "same_type", 0.6),
        ];
        let deduped = MemoryExtractor::dedup_candidates(candidates);
        assert_eq!(deduped.len(), 2);
    }
}
