use async_trait::async_trait;
use serde_json::{json, Value};
use std::path::PathBuf;

use crate::agent::context::ToolUseContext;
use crate::tools::r#trait::Tool;
use crate::tools::result::ToolResult;

/// 文件模式匹配工具
///
/// 使用 glob 模式快速查找文件，自动尊重 .gitignore 规则，
/// 结果按修改时间倒序排列（最新的在前）。
pub struct GlobTool;

#[async_trait]
impl Tool for GlobTool {
    fn name(&self) -> &str { "Glob" }

    fn description(&self) -> &str {
        "使用 glob 模式匹配文件路径，自动尊重 .gitignore，结果按修改时间倒序排列。"
    }

    fn prompt(&self) -> String {
        r#"Fast file pattern matching tool that works with any codebase size.
- Supports glob patterns like "**/*.js" or "src/**/*.ts"
- Returns matching file paths sorted by modification time
- Use this tool when you need to find files by name patterns
- When you are doing an open ended search that may require multiple rounds of globbing and grepping, use the Agent tool instead"#.to_string()
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "pattern": {
                    "type": "string",
                    "description": "glob 模式（如 **/*.rs、src/**/*.ts）"
                },
                "path": {
                    "type": "string",
                    "description": "搜索的根目录（默认为当前目录）"
                }
            },
            "required": ["pattern"]
        })
    }

    fn is_read_only(&self, _input: &Value) -> bool { true }
    fn is_concurrency_safe(&self, _input: &Value) -> bool { true }

    async fn call(&self, input: Value, context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let pattern = input["pattern"].as_str()
            .ok_or_else(|| anyhow::anyhow!("缺少 'pattern' 字段"))?;
        let base = input["path"].as_str().unwrap_or(&context.cwd);

        // 尝试使用 ignore crate（尊重 .gitignore），失败时回退到标准 glob
        let entries = match Self::walk_with_ignore(base, pattern) {
            Ok(entries) if !entries.is_empty() => entries,
            Ok(_) => {
                // ignore walk 结果为空，回退到标准 glob（可能是因为 .gitignore 过滤太多）
                Self::walk_with_glob(base, pattern)?
            }
            Err(_) => {
                // ignore walk 失败，回退到标准 glob
                Self::walk_with_glob(base, pattern)?
            }
        };

        if entries.is_empty() {
            Ok(ToolResult::success("没有匹配的文件".to_string()))
        } else {
            let result: Vec<String> = entries
                .iter()
                .map(|(p, _)| p.display().to_string())
                .collect();
            Ok(ToolResult::success(result.join("\n")))
        }
    }
}

/// 文件类型过滤器
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileTypeFilter {
    /// 仅文件
    File,
    /// 仅目录
    Directory,
    /// 仅符号链接
    Symlink,
    /// 所有类型
    All,
}

impl FileTypeFilter {
    /// 从字符串解析
    pub fn from_str(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "file" | "f" => Self::File,
            "dir" | "directory" | "d" => Self::Directory,
            "symlink" | "link" | "l" => Self::Symlink,
            _ => Self::All,
        }
    }

    /// 检查文件元数据是否匹配此过滤器
    pub fn matches(&self, metadata: &std::fs::Metadata) -> bool {
        match self {
            Self::File => metadata.is_file(),
            Self::Directory => metadata.is_dir(),
            Self::Symlink => metadata.file_type().is_symlink(),
            Self::All => true,
        }
    }
}

/// 文件大小过滤器
#[derive(Debug, Clone)]
pub struct SizeFilter {
    /// 最小字节数（含）
    pub min_bytes: Option<u64>,
    /// 最大字节数（含）
    pub max_bytes: Option<u64>,
}

impl SizeFilter {
    /// 检查文件大小是否在范围内
    pub fn matches(&self, size: u64) -> bool {
        if let Some(min) = self.min_bytes {
            if size < min {
                return false;
            }
        }
        if let Some(max) = self.max_bytes {
            if size > max {
                return false;
            }
        }
        true
    }

    /// 从字符串解析大小值（支持 K/M/G 后缀）
    pub fn parse_size(s: &str) -> Option<u64> {
        let s = s.trim();
        if s.is_empty() {
            return None;
        }
        let (num_str, multiplier) = if s.ends_with('K') || s.ends_with('k') {
            (&s[..s.len() - 1], 1024u64)
        } else if s.ends_with('M') || s.ends_with('m') {
            (&s[..s.len() - 1], 1024 * 1024)
        } else if s.ends_with('G') || s.ends_with('g') {
            (&s[..s.len() - 1], 1024 * 1024 * 1024)
        } else {
            (s, 1u64)
        };
        num_str.trim().parse::<u64>().ok().map(|n| n * multiplier)
    }
}

/// Glob 结果条目
#[derive(Debug, Clone)]
pub struct GlobEntry {
    /// 文件路径
    pub path: PathBuf,
    /// 修改时间
    pub modified: std::time::SystemTime,
    /// 文件大小（字节）
    pub size: u64,
    /// 是否为目录
    pub is_dir: bool,
    /// 是否为符号链接
    pub is_symlink: bool,
}

/// 检查路径是否匹配排除模式列表中的任意一个
pub fn matches_exclude(path: &std::path::Path, exclude_patterns: &[glob::Pattern]) -> bool {
    let path_str = path.to_string_lossy();
    exclude_patterns.iter().any(|p| p.matches(&path_str))
}

impl GlobTool {
    /// 使用 ignore crate 遍历（尊重 .gitignore / .ignore / 隐藏文件规则）
    fn walk_with_ignore(base: &str, pattern: &str) -> anyhow::Result<Vec<(PathBuf, std::time::SystemTime)>> {
        use ignore::WalkBuilder;

        let glob_matcher = glob::Pattern::new(pattern)
            .map_err(|e| anyhow::anyhow!("无效的 glob 模式 '{}': {}", pattern, e))?;

        let mut entries: Vec<(PathBuf, std::time::SystemTime)> = Vec::new();

        let walker = WalkBuilder::new(base)
            .hidden(false) // 不过滤隐藏文件（由用户 glob 决定）
            .git_ignore(true) // 尊重 .gitignore
            .git_global(true) // 尊重全局 gitignore
            .git_exclude(true) // 尊重 .git/info/exclude
            .ignore(true) // 尊重 .ignore 文件
            .parents(true) // 搜索父目录的忽略规则
            .build();

        let base_path = std::path::Path::new(base);

        for entry in walker {
            let entry = match entry {
                Ok(e) => e,
                Err(_) => continue,
            };

            // 跳过目录
            if entry.file_type().map_or(true, |ft| ft.is_dir()) {
                continue;
            }

            let path = entry.path();

            // 计算相对路径用于 glob 匹配
            let rel_path = path.strip_prefix(base_path)
                .unwrap_or(path);
            let rel_str = rel_path.to_string_lossy();

            // 匹配 glob 模式
            if glob_matcher.matches(&rel_str) || glob_matcher.matches_path(rel_path) {
                let mtime = std::fs::metadata(path)
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::UNIX_EPOCH);
                entries.push((path.to_path_buf(), mtime));
            }
        }

        // 按修改时间倒序排列
        entries.sort_by(|a, b| b.1.cmp(&a.1));

        Ok(entries)
    }

    /// 回退：使用标准 glob crate 遍历（不尊重 .gitignore）
    fn walk_with_glob(base: &str, pattern: &str) -> anyhow::Result<Vec<(PathBuf, std::time::SystemTime)>> {
        let full_pattern = format!("{}/{}", base, pattern);

        let mut entries: Vec<(PathBuf, std::time::SystemTime)> = glob::glob(&full_pattern)?
            .filter_map(|e| e.ok())
            .filter_map(|p| {
                let mtime = std::fs::metadata(&p)
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::UNIX_EPOCH);
                Some((p, mtime))
            })
            .collect();

        entries.sort_by(|a, b| b.1.cmp(&a.1));

        Ok(entries)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_glob_tool_properties() {
        let tool = GlobTool;
        assert_eq!(tool.name(), "Glob");
        assert!(tool.is_read_only(&json!({})));
        assert!(tool.is_concurrency_safe(&json!({})));
    }

    #[test]
    fn test_input_schema() {
        let tool = GlobTool;
        let schema = tool.input_schema();
        let required = schema["required"].as_array().unwrap();
        assert_eq!(required.len(), 1);
        assert_eq!(required[0], "pattern");
    }

    #[test]
    fn test_walk_with_glob_basic() {
        let dir = TempDir::new().unwrap();
        std::fs::write(dir.path().join("test.rs"), "fn main() {}").unwrap();
        std::fs::write(dir.path().join("test.txt"), "hello").unwrap();

        let entries = GlobTool::walk_with_glob(
            dir.path().to_str().unwrap(),
            "*.rs",
        ).unwrap();

        assert_eq!(entries.len(), 1);
        assert!(entries[0].0.to_str().unwrap().ends_with("test.rs"));
    }

    #[test]
    fn test_walk_with_ignore_basic() {
        let dir = TempDir::new().unwrap();
        std::fs::write(dir.path().join("main.rs"), "fn main() {}").unwrap();
        std::fs::write(dir.path().join("lib.rs"), "pub mod foo;").unwrap();
        std::fs::write(dir.path().join("readme.md"), "# Hello").unwrap();

        let entries = GlobTool::walk_with_ignore(
            dir.path().to_str().unwrap(),
            "*.rs",
        ).unwrap();

        assert_eq!(entries.len(), 2);
        // All should be .rs files
        for (p, _) in &entries {
            assert!(p.to_str().unwrap().ends_with(".rs"));
        }
    }

    #[test]
    fn test_walk_with_ignore_respects_gitignore() {
        let dir = TempDir::new().unwrap();

        // 初始化 git 仓库（ignore crate 需要 .git 目录才识别 .gitignore）
        std::process::Command::new("git")
            .args(["init"])
            .current_dir(dir.path())
            .output()
            .expect("git init failed");

        // 创建 .gitignore
        std::fs::write(dir.path().join(".gitignore"), "target/\n*.log\n").unwrap();

        // 创建被忽略的文件
        let target_dir = dir.path().join("target");
        std::fs::create_dir_all(&target_dir).unwrap();
        std::fs::write(target_dir.join("output.rs"), "ignored").unwrap();
        std::fs::write(dir.path().join("debug.log"), "log content").unwrap();

        // 创建不被忽略的文件
        std::fs::write(dir.path().join("main.rs"), "fn main() {}").unwrap();

        // .gitignore 应该过滤掉 target/ 下的文件
        let all_entries = GlobTool::walk_with_ignore(
            dir.path().to_str().unwrap(),
            "**/*.rs",
        ).unwrap();

        let paths: Vec<String> = all_entries.iter()
            .map(|(p, _)| p.display().to_string())
            .collect();

        // main.rs 应该存在
        assert!(paths.iter().any(|p| p.ends_with("main.rs")));
        // target/output.rs 应该被过滤
        assert!(!paths.iter().any(|p| p.contains("target")));
    }

    #[test]
    fn test_walk_with_ignore_no_match() {
        let dir = TempDir::new().unwrap();
        std::fs::write(dir.path().join("test.txt"), "hello").unwrap();

        let entries = GlobTool::walk_with_ignore(
            dir.path().to_str().unwrap(),
            "*.rs",
        ).unwrap();

        assert!(entries.is_empty());
    }

    #[test]
    fn test_walk_sorted_by_mtime() {
        let dir = TempDir::new().unwrap();

        // 创建文件（第二个文件时间戳更新）
        std::fs::write(dir.path().join("old.rs"), "old").unwrap();
        // 短暂等待确保 mtime 不同
        std::thread::sleep(std::time::Duration::from_millis(50));
        std::fs::write(dir.path().join("new.rs"), "new").unwrap();

        let entries = GlobTool::walk_with_glob(
            dir.path().to_str().unwrap(),
            "*.rs",
        ).unwrap();

        assert_eq!(entries.len(), 2);
        // 最新的应该排在前面
        assert!(entries[0].0.to_str().unwrap().ends_with("new.rs"));
    }

    // ── FileTypeFilter ──

    #[test]
    fn test_file_type_filter_from_str() {
        assert_eq!(FileTypeFilter::from_str("file"), FileTypeFilter::File);
        assert_eq!(FileTypeFilter::from_str("f"), FileTypeFilter::File);
        assert_eq!(FileTypeFilter::from_str("dir"), FileTypeFilter::Directory);
        assert_eq!(FileTypeFilter::from_str("directory"), FileTypeFilter::Directory);
        assert_eq!(FileTypeFilter::from_str("d"), FileTypeFilter::Directory);
        assert_eq!(FileTypeFilter::from_str("symlink"), FileTypeFilter::Symlink);
        assert_eq!(FileTypeFilter::from_str("link"), FileTypeFilter::Symlink);
        assert_eq!(FileTypeFilter::from_str("l"), FileTypeFilter::Symlink);
        assert_eq!(FileTypeFilter::from_str("all"), FileTypeFilter::All);
        assert_eq!(FileTypeFilter::from_str("unknown"), FileTypeFilter::All);
    }

    #[test]
    fn test_file_type_filter_matches_file() {
        let dir = TempDir::new().unwrap();
        let file_path = dir.path().join("test.txt");
        std::fs::write(&file_path, "content").unwrap();
        let meta = std::fs::metadata(&file_path).unwrap();
        assert!(FileTypeFilter::File.matches(&meta));
        assert!(!FileTypeFilter::Directory.matches(&meta));
        assert!(FileTypeFilter::All.matches(&meta));
    }

    #[test]
    fn test_file_type_filter_matches_dir() {
        let dir = TempDir::new().unwrap();
        let meta = std::fs::metadata(dir.path()).unwrap();
        assert!(!FileTypeFilter::File.matches(&meta));
        assert!(FileTypeFilter::Directory.matches(&meta));
        assert!(FileTypeFilter::All.matches(&meta));
    }

    // ── SizeFilter ──

    #[test]
    fn test_size_filter_matches_no_limits() {
        let f = SizeFilter { min_bytes: None, max_bytes: None };
        assert!(f.matches(0));
        assert!(f.matches(1_000_000));
    }

    #[test]
    fn test_size_filter_matches_min() {
        let f = SizeFilter { min_bytes: Some(100), max_bytes: None };
        assert!(!f.matches(50));
        assert!(f.matches(100));
        assert!(f.matches(200));
    }

    #[test]
    fn test_size_filter_matches_max() {
        let f = SizeFilter { min_bytes: None, max_bytes: Some(1000) };
        assert!(f.matches(500));
        assert!(f.matches(1000));
        assert!(!f.matches(1001));
    }

    #[test]
    fn test_size_filter_matches_range() {
        let f = SizeFilter { min_bytes: Some(100), max_bytes: Some(1000) };
        assert!(!f.matches(50));
        assert!(f.matches(100));
        assert!(f.matches(500));
        assert!(f.matches(1000));
        assert!(!f.matches(1001));
    }

    #[test]
    fn test_parse_size_bytes() {
        assert_eq!(SizeFilter::parse_size("1024"), Some(1024));
    }

    #[test]
    fn test_parse_size_kb() {
        assert_eq!(SizeFilter::parse_size("10K"), Some(10 * 1024));
        assert_eq!(SizeFilter::parse_size("10k"), Some(10 * 1024));
    }

    #[test]
    fn test_parse_size_mb() {
        assert_eq!(SizeFilter::parse_size("5M"), Some(5 * 1024 * 1024));
        assert_eq!(SizeFilter::parse_size("5m"), Some(5 * 1024 * 1024));
    }

    #[test]
    fn test_parse_size_gb() {
        assert_eq!(SizeFilter::parse_size("1G"), Some(1024 * 1024 * 1024));
    }

    #[test]
    fn test_parse_size_empty() {
        assert_eq!(SizeFilter::parse_size(""), None);
    }

    #[test]
    fn test_parse_size_invalid() {
        assert_eq!(SizeFilter::parse_size("abc"), None);
    }

    // ── matches_exclude ──

    #[test]
    fn test_matches_exclude_no_patterns() {
        let patterns: Vec<glob::Pattern> = vec![];
        assert!(!matches_exclude(std::path::Path::new("test.rs"), &patterns));
    }

    #[test]
    fn test_matches_exclude_match() {
        let patterns = vec![glob::Pattern::new("*.log").unwrap()];
        assert!(matches_exclude(std::path::Path::new("debug.log"), &patterns));
        assert!(!matches_exclude(std::path::Path::new("main.rs"), &patterns));
    }

    #[test]
    fn test_matches_exclude_multiple() {
        let patterns = vec![
            glob::Pattern::new("*.log").unwrap(),
            glob::Pattern::new("*.tmp").unwrap(),
        ];
        assert!(matches_exclude(std::path::Path::new("debug.log"), &patterns));
        assert!(matches_exclude(std::path::Path::new("cache.tmp"), &patterns));
        assert!(!matches_exclude(std::path::Path::new("main.rs"), &patterns));
    }

    // ── GlobEntry ──

    #[test]
    fn test_glob_entry_struct() {
        let entry = GlobEntry {
            path: PathBuf::from("/test/file.rs"),
            modified: std::time::UNIX_EPOCH,
            size: 1024,
            is_dir: false,
            is_symlink: false,
        };
        assert_eq!(entry.path.to_str().unwrap(), "/test/file.rs");
        assert_eq!(entry.size, 1024);
        assert!(!entry.is_dir);
        assert!(!entry.is_symlink);
    }

    #[test]
    fn test_glob_entry_dir() {
        let entry = GlobEntry {
            path: PathBuf::from("/test/subdir"),
            modified: std::time::UNIX_EPOCH,
            size: 0,
            is_dir: true,
            is_symlink: false,
        };
        assert!(entry.is_dir);
    }
}
