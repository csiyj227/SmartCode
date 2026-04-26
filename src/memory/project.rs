use std::path::{Path, PathBuf};
use tokio::io::AsyncWriteExt;

/// 项目级记忆
///
/// 存储在 `.smart-code/memory/` 目录下的 Markdown 文件，
/// 每个文件包含 YAML frontmatter 和正文内容。
/// `MEMORY.md` 作为索引文件引用所有记忆条目。
pub struct ProjectMemory {
    /// 记忆目录路径
    pub memory_dir: PathBuf,
    /// 所有记忆条目
    pub entries: Vec<MemoryEntry>,
}

/// 单条记忆
#[derive(Debug, Clone)]
pub struct MemoryEntry {
    /// 记忆名称
    pub name: String,
    /// 一行描述（用于索引）
    pub description: String,
    /// 记忆类型
    pub memory_type: MemoryType,
    /// 正文内容
    pub content: String,
    /// 文件路径
    pub file_path: PathBuf,
}

/// 记忆类型
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryType {
    /// 用户信息
    User,
    /// 行为反馈
    Feedback,
    /// 项目上下文
    Project,
    /// 外部引用
    Reference,
}

impl MemoryType {
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "user" => Some(Self::User),
            "feedback" => Some(Self::Feedback),
            "project" => Some(Self::Project),
            "reference" => Some(Self::Reference),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            Self::User => "user",
            Self::Feedback => "feedback",
            Self::Project => "project",
            Self::Reference => "reference",
        }
    }
}

impl ProjectMemory {
    pub fn new(memory_dir: PathBuf) -> Self {
        Self { memory_dir, entries: Vec::new() }
    }

    /// 从项目目录创建（默认路径: `.smart-code/memory/`）
    pub fn from_project(project_root: &Path) -> Self {
        Self::new(project_root.join(".smart-code").join("memory"))
    }

    /// 加载所有记忆条目
    pub async fn load(&mut self) -> anyhow::Result<()> {
        self.entries.clear();
        if !self.memory_dir.exists() {
            return Ok(());
        }

        let mut dir = tokio::fs::read_dir(&self.memory_dir).await?;
        while let Some(entry) = dir.next_entry().await? {
            let path = entry.path();
            if path.extension().map_or(true, |e| e != "md") { continue; }
            if path.file_name().map_or(false, |f| f == "MEMORY.md") { continue; }

            match Self::parse_memory_file(&path).await {
                Ok(e) => self.entries.push(e),
                Err(e) => tracing::warn!("解析记忆文件失败 {}: {}", path.display(), e),
            }
        }

        tracing::debug!("已加载 {} 条记忆", self.entries.len());
        Ok(())
    }

    /// 保存一条记忆
    pub async fn save(&mut self, entry: MemoryEntry) -> anyhow::Result<()> {
        tokio::fs::create_dir_all(&self.memory_dir).await?;

        let file_content = format!(
            "---\nname: {}\ndescription: {}\ntype: {}\n---\n\n{}",
            entry.name, entry.description, entry.memory_type.as_str(), entry.content
        );
        tokio::fs::write(&entry.file_path, &file_content).await?;

        self.entries.push(entry);
        self.update_index().await?;
        Ok(())
    }

    /// 按名称查找
    pub fn find_by_name(&self, name: &str) -> Option<&MemoryEntry> {
        self.entries.iter().find(|e| e.name == name)
    }

    /// 按类型过滤
    pub fn filter_by_type(&self, memory_type: MemoryType) -> Vec<&MemoryEntry> {
        self.entries.iter().filter(|e| e.memory_type == memory_type).collect()
    }

    /// 删除一条记忆
    pub async fn remove(&mut self, name: &str) -> anyhow::Result<bool> {
        if let Some(pos) = self.entries.iter().position(|e| e.name == name) {
            let entry = self.entries.remove(pos);
            if entry.file_path.exists() {
                tokio::fs::remove_file(&entry.file_path).await?;
            }
            self.update_index().await?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// 生成用于注入系统提示词的上下文文本
    pub fn as_context(&self) -> String {
        if self.entries.is_empty() { return String::new(); }
        let mut text = String::from("# 项目记忆\n\n");
        for entry in &self.entries {
            text.push_str(&format!("## {} ({})\n{}\n\n", entry.name, entry.memory_type.as_str(), entry.content));
        }
        text
    }

    /// 更新 MEMORY.md 索引
    async fn update_index(&self) -> anyhow::Result<()> {
        let index_path = self.memory_dir.join("MEMORY.md");
        let mut content = String::new();
        for entry in &self.entries {
            let filename = entry.file_path.file_name()
                .map(|f| f.to_string_lossy().to_string())
                .unwrap_or_default();
            content.push_str(&format!("- [{}]({}) — {}\n", entry.name, filename, entry.description));
        }
        let mut file = tokio::fs::File::create(&index_path).await?;
        file.write_all(content.as_bytes()).await?;
        file.flush().await?;
        Ok(())
    }

    /// 解析单个记忆文件
    async fn parse_memory_file(path: &Path) -> anyhow::Result<MemoryEntry> {
        let content = tokio::fs::read_to_string(path).await?;
        let (frontmatter, body) = Self::split_frontmatter(&content);

        let name = Self::extract_field(&frontmatter, "name")
            .unwrap_or_else(|| path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default());
        let description = Self::extract_field(&frontmatter, "description").unwrap_or_default();
        let type_str = Self::extract_field(&frontmatter, "type").unwrap_or_else(|| "project".to_string());
        let memory_type = MemoryType::from_str(&type_str).unwrap_or(MemoryType::Project);

        Ok(MemoryEntry {
            name, description, memory_type,
            content: body.trim().to_string(),
            file_path: path.to_path_buf(),
        })
    }

    /// 分割 frontmatter 和正文
    fn split_frontmatter(content: &str) -> (String, String) {
        let trimmed = content.trim_start();
        if !trimmed.starts_with("---") {
            return (String::new(), content.to_string());
        }
        if let Some(end) = trimmed[3..].find("---") {
            let frontmatter = trimmed[3..3 + end].trim().to_string();
            let body = trimmed[3 + end + 3..].to_string();
            (frontmatter, body)
        } else {
            (String::new(), content.to_string())
        }
    }

    /// 从 frontmatter 提取字段值
    fn extract_field(frontmatter: &str, field: &str) -> Option<String> {
        let prefix = format!("{}:", field);
        for line in frontmatter.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with(&prefix) {
                return Some(trimmed[prefix.len()..].trim().to_string());
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── MemoryType tests ──

    #[test]
    fn test_memory_type_from_str() {
        assert_eq!(MemoryType::from_str("user"), Some(MemoryType::User));
        assert_eq!(MemoryType::from_str("feedback"), Some(MemoryType::Feedback));
        assert_eq!(MemoryType::from_str("project"), Some(MemoryType::Project));
        assert_eq!(MemoryType::from_str("reference"), Some(MemoryType::Reference));
        assert_eq!(MemoryType::from_str("USER"), Some(MemoryType::User));
        assert_eq!(MemoryType::from_str("unknown"), None);
    }

    #[test]
    fn test_memory_type_as_str() {
        assert_eq!(MemoryType::User.as_str(), "user");
        assert_eq!(MemoryType::Feedback.as_str(), "feedback");
        assert_eq!(MemoryType::Project.as_str(), "project");
        assert_eq!(MemoryType::Reference.as_str(), "reference");
    }

    #[test]
    fn test_memory_type_roundtrip() {
        for t in [MemoryType::User, MemoryType::Feedback, MemoryType::Project, MemoryType::Reference] {
            assert_eq!(MemoryType::from_str(t.as_str()), Some(t));
        }
    }

    // ── Frontmatter parsing ──

    #[test]
    fn test_split_frontmatter_basic() {
        let content = "---\nname: test\ntype: user\n---\n\nBody content here.";
        let (fm, body) = ProjectMemory::split_frontmatter(content);
        assert!(fm.contains("name: test"));
        assert!(fm.contains("type: user"));
        assert!(body.contains("Body content"));
    }

    #[test]
    fn test_split_frontmatter_no_frontmatter() {
        let content = "Just plain text content.";
        let (fm, body) = ProjectMemory::split_frontmatter(content);
        assert!(fm.is_empty());
        assert_eq!(body, content);
    }

    #[test]
    fn test_split_frontmatter_unclosed() {
        let content = "---\nname: test\nno closing delimiter";
        let (fm, body) = ProjectMemory::split_frontmatter(content);
        assert!(fm.is_empty());
        assert_eq!(body, content);
    }

    #[test]
    fn test_extract_field() {
        let fm = "name: my memory\ndescription: a test memory\ntype: feedback";
        assert_eq!(ProjectMemory::extract_field(fm, "name"), Some("my memory".into()));
        assert_eq!(ProjectMemory::extract_field(fm, "description"), Some("a test memory".into()));
        assert_eq!(ProjectMemory::extract_field(fm, "type"), Some("feedback".into()));
        assert_eq!(ProjectMemory::extract_field(fm, "missing"), None);
    }

    #[test]
    fn test_extract_field_with_extra_spaces() {
        let fm = "name:   spaced value  ";
        assert_eq!(ProjectMemory::extract_field(fm, "name"), Some("spaced value".into()));
    }

    // ── ProjectMemory helpers ──

    #[test]
    fn test_find_by_name() {
        let mut pm = ProjectMemory::new(PathBuf::from("/tmp/test"));
        pm.entries.push(MemoryEntry {
            name: "user_role".into(),
            description: "User's role".into(),
            memory_type: MemoryType::User,
            content: "Backend developer".into(),
            file_path: PathBuf::from("/tmp/test/user_role.md"),
        });
        assert!(pm.find_by_name("user_role").is_some());
        assert!(pm.find_by_name("nonexistent").is_none());
    }

    #[test]
    fn test_filter_by_type() {
        let mut pm = ProjectMemory::new(PathBuf::from("/tmp/test"));
        pm.entries.push(MemoryEntry {
            name: "role".into(), description: "".into(),
            memory_type: MemoryType::User, content: "dev".into(),
            file_path: PathBuf::from("a.md"),
        });
        pm.entries.push(MemoryEntry {
            name: "style".into(), description: "".into(),
            memory_type: MemoryType::Feedback, content: "no emoji".into(),
            file_path: PathBuf::from("b.md"),
        });
        pm.entries.push(MemoryEntry {
            name: "ref".into(), description: "".into(),
            memory_type: MemoryType::User, content: "senior".into(),
            file_path: PathBuf::from("c.md"),
        });

        let users = pm.filter_by_type(MemoryType::User);
        assert_eq!(users.len(), 2);
        let feedback = pm.filter_by_type(MemoryType::Feedback);
        assert_eq!(feedback.len(), 1);
        let projects = pm.filter_by_type(MemoryType::Project);
        assert_eq!(projects.len(), 0);
    }

    #[test]
    fn test_as_context_empty() {
        let pm = ProjectMemory::new(PathBuf::from("/tmp/test"));
        assert!(pm.as_context().is_empty());
    }

    #[test]
    fn test_as_context_with_entries() {
        let mut pm = ProjectMemory::new(PathBuf::from("/tmp/test"));
        pm.entries.push(MemoryEntry {
            name: "user_role".into(), description: "".into(),
            memory_type: MemoryType::User, content: "Backend dev".into(),
            file_path: PathBuf::from("a.md"),
        });
        let ctx = pm.as_context();
        assert!(ctx.contains("user_role"));
        assert!(ctx.contains("Backend dev"));
        assert!(ctx.contains("user"));
    }

    #[test]
    fn test_from_project() {
        let pm = ProjectMemory::from_project(Path::new("/my/project"));
        assert_eq!(pm.memory_dir, PathBuf::from("/my/project/.smart-code/memory"));
    }
}
