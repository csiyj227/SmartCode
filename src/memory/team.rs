use std::path::{Path, PathBuf};

/// 团队级共享记忆 — 存储在版本控制的项目文件中
///
/// 团队记忆来源于 SMARTCODE.md / SMARTCODE.md 文件，
/// 这些文件可以被团队所有成员访问和编辑。
/// 按目录层级发现，支持用户级、项目级和子目录级。
pub struct TeamMemory {
    /// 发现的所有 SMARTCODE.md/SMARTCODE.md 文件路径
    pub discovered_files: Vec<TeamMemoryFile>,
    /// 合并后的完整内容
    pub merged_content: String,
}

/// 单个团队记忆文件
#[derive(Debug, Clone)]
pub struct TeamMemoryFile {
    /// 文件路径
    pub path: PathBuf,
    /// 文件内容
    pub content: String,
    /// 来源范围
    pub scope: TeamMemoryScope,
}

/// 团队记忆文件的来源范围
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TeamMemoryScope {
    /// 用户级: ~/.config/smartcode/SMARTCODE.md
    User,
    /// 项目根目录: <project>/SMARTCODE.md
    ProjectRoot,
    /// 子目录: <project>/subdir/SMARTCODE.md
    Subdirectory,
}

/// 搜索的文件名列表（按优先级）
const TEAM_MEMORY_FILENAMES: &[&str] = &["SMARTCODE.md", "SMARTCODE.md"];

impl TeamMemory {
    pub fn new() -> Self {
        Self {
            discovered_files: Vec::new(),
            merged_content: String::new(),
        }
    }

    /// 发现并加载所有团队记忆文件
    ///
    /// 搜索顺序：
    /// 1. 用户级 (~/.config/smartcode/)
    /// 2. 项目根目录
    /// 3. 从 cwd 到项目根的子目录
    pub async fn load(&mut self, project_root: &Path) -> anyhow::Result<()> {
        self.discovered_files.clear();

        // 1. 用户级
        if let Some(home) = dirs::home_dir() {
            let config_dir = home.join(".config").join("smartcode");
            for filename in TEAM_MEMORY_FILENAMES {
                let path = config_dir.join(filename);
                if path.exists() {
                    if let Ok(content) = tokio::fs::read_to_string(&path).await {
                        self.discovered_files.push(TeamMemoryFile {
                            path,
                            content,
                            scope: TeamMemoryScope::User,
                        });
                    }
                    break; // 只加载第一个找到的
                }
            }
        }

        // 2. 项目根目录
        for filename in TEAM_MEMORY_FILENAMES {
            let path = project_root.join(filename);
            if path.exists() {
                if let Ok(content) = tokio::fs::read_to_string(&path).await {
                    self.discovered_files.push(TeamMemoryFile {
                        path,
                        content,
                        scope: TeamMemoryScope::ProjectRoot,
                    });
                }
                break;
            }
        }

        // 3. 子目录搜索（深度限制 3 层）
        self.discover_subdirectories(project_root, project_root, 0, 3).await;

        // 合并内容
        self.merged_content = self.discovered_files
            .iter()
            .map(|f| {
                format!(
                    "--- {} ({:?}) ---\n{}",
                    f.path.display(),
                    f.scope,
                    f.content
                )
            })
            .collect::<Vec<_>>()
            .join("\n\n");

        Ok(())
    }

    /// 递归搜索子目录中的团队记忆文件
    async fn discover_subdirectories(
        &mut self,
        dir: &Path,
        project_root: &Path,
        depth: usize,
        max_depth: usize,
    ) {
        if depth >= max_depth {
            return;
        }

        let mut entries = match tokio::fs::read_dir(dir).await {
            Ok(e) => e,
            Err(_) => return,
        };

        while let Ok(Some(entry)) = entries.next_entry().await {
            let path = entry.path();

            // 跳过隐藏目录和常见的非源码目录
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                if name.starts_with('.')
                    || name == "node_modules"
                    || name == "target"
                    || name == "vendor"
                    || name == "dist"
                    || name == "build"
                    || name == "__pycache__"
                {
                    continue;
                }
            }

            if path.is_dir() {
                // 检查此子目录是否有团队记忆文件
                for filename in TEAM_MEMORY_FILENAMES {
                    let file_path = path.join(filename);
                    if file_path.exists() {
                        if let Ok(content) = tokio::fs::read_to_string(&file_path).await {
                            self.discovered_files.push(TeamMemoryFile {
                                path: file_path,
                                content,
                                scope: TeamMemoryScope::Subdirectory,
                            });
                        }
                        break;
                    }
                }

                // 递归搜索
                Box::pin(self.discover_subdirectories(&path, project_root, depth + 1, max_depth)).await;
            }
        }
    }

    /// 获取某个范围的记忆内容
    pub fn get_by_scope(&self, scope: TeamMemoryScope) -> Vec<&TeamMemoryFile> {
        self.discovered_files
            .iter()
            .filter(|f| f.scope == scope)
            .collect()
    }

    /// 是否有任何团队记忆
    pub fn is_empty(&self) -> bool {
        self.discovered_files.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[tokio::test]
    async fn test_new_team_memory_is_empty() {
        let tm = TeamMemory::new();
        assert!(tm.is_empty());
        assert!(tm.merged_content.is_empty());
        assert!(tm.discovered_files.is_empty());
    }

    #[tokio::test]
    async fn test_load_project_root_smartcode_md() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("SMARTCODE.md"), "# 项目指令\n测试内容").unwrap();

        let mut tm = TeamMemory::new();
        tm.load(dir.path()).await.unwrap();

        assert!(!tm.is_empty());
        let root_files = tm.get_by_scope(TeamMemoryScope::ProjectRoot);
        assert_eq!(root_files.len(), 1);
        assert!(root_files[0].content.contains("测试内容"));
    }

    #[tokio::test]
    async fn test_load_project_root_smartcode_md_fallback() {
        let dir = TempDir::new().unwrap();
        // 没有 SMARTCODE.md，只有 SMARTCODE.md
        fs::write(dir.path().join("SMARTCODE.md"), "# SmartCode 指令").unwrap();

        let mut tm = TeamMemory::new();
        tm.load(dir.path()).await.unwrap();

        let root_files = tm.get_by_scope(TeamMemoryScope::ProjectRoot);
        assert_eq!(root_files.len(), 1);
        assert!(root_files[0].content.contains("SmartCode 指令"));
    }

    #[tokio::test]
    async fn test_smartcode_md_takes_priority_over_smartcode_md() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("SMARTCODE.md"), "SmartCode 版本").unwrap();
        fs::write(dir.path().join("SMARTCODE.md"), "SmartCode 版本").unwrap();

        let mut tm = TeamMemory::new();
        tm.load(dir.path()).await.unwrap();

        let root_files = tm.get_by_scope(TeamMemoryScope::ProjectRoot);
        assert_eq!(root_files.len(), 1);
        assert!(root_files[0].content.contains("SmartCode"));
    }

    #[tokio::test]
    async fn test_subdirectory_discovery() {
        let dir = TempDir::new().unwrap();
        let sub = dir.path().join("src");
        fs::create_dir(&sub).unwrap();
        fs::write(sub.join("SMARTCODE.md"), "子目录指令").unwrap();

        let mut tm = TeamMemory::new();
        tm.load(dir.path()).await.unwrap();

        let sub_files = tm.get_by_scope(TeamMemoryScope::Subdirectory);
        assert_eq!(sub_files.len(), 1);
        assert!(sub_files[0].content.contains("子目录指令"));
    }

    #[tokio::test]
    async fn test_hidden_dirs_skipped() {
        let dir = TempDir::new().unwrap();
        let hidden = dir.path().join(".hidden");
        fs::create_dir(&hidden).unwrap();
        fs::write(hidden.join("SMARTCODE.md"), "不应被发现").unwrap();

        let mut tm = TeamMemory::new();
        tm.load(dir.path()).await.unwrap();

        // 隐藏目录中的文件不应被发现
        assert!(tm.is_empty());
    }

    #[tokio::test]
    async fn test_node_modules_skipped() {
        let dir = TempDir::new().unwrap();
        let nm = dir.path().join("node_modules");
        fs::create_dir(&nm).unwrap();
        fs::write(nm.join("SMARTCODE.md"), "不应被发现").unwrap();

        let mut tm = TeamMemory::new();
        tm.load(dir.path()).await.unwrap();

        assert!(tm.is_empty());
    }

    #[tokio::test]
    async fn test_empty_project_dir() {
        let dir = TempDir::new().unwrap();

        let mut tm = TeamMemory::new();
        tm.load(dir.path()).await.unwrap();

        assert!(tm.is_empty());
        assert!(tm.merged_content.is_empty());
    }

    #[tokio::test]
    async fn test_merged_content_format() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("SMARTCODE.md"), "项目根内容").unwrap();
        let sub = dir.path().join("docs");
        fs::create_dir(&sub).unwrap();
        fs::write(sub.join("SMARTCODE.md"), "文档子目录内容").unwrap();

        let mut tm = TeamMemory::new();
        tm.load(dir.path()).await.unwrap();

        assert!(tm.merged_content.contains("项目根内容"));
        assert!(tm.merged_content.contains("文档子目录内容"));
        assert!(tm.merged_content.contains("---")); // 分隔符
    }
}
