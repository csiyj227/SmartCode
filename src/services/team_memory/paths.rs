//! 团队记忆路径管理
//!
//! 对标 CC: `memdir/teamMemPaths.ts`

use std::path::{Path, PathBuf};

/// 团队记忆路径
pub struct TeamMemoryPaths {
    /// 项目根目录
    project_root: PathBuf,
}

impl TeamMemoryPaths {
    pub fn new(project_root: impl Into<PathBuf>) -> Self {
        Self {
            project_root: project_root.into(),
        }
    }

    /// 团队记忆目录
    pub fn team_dir(&self) -> PathBuf {
        self.project_root.join(".smartcode").join("team-memory")
    }

    /// 共享记忆文件
    pub fn shared_memories(&self) -> PathBuf {
        self.team_dir().join("shared")
    }

    /// 个人记忆目录
    pub fn personal_dir(&self, user: &str) -> PathBuf {
        self.team_dir().join("personal").join(user)
    }

    /// 同步状态文件
    pub fn sync_state(&self) -> PathBuf {
        self.team_dir().join(".sync-state.json")
    }

    /// 冲突日志
    pub fn conflict_log(&self) -> PathBuf {
        self.team_dir().join(".conflicts.log")
    }

    /// 特定记忆文件路径
    pub fn memory_file(&self, id: &str) -> PathBuf {
        self.shared_memories().join(format!("{}.md", id))
    }

    /// 检查团队记忆是否已初始化
    pub fn is_initialized(&self) -> bool {
        self.team_dir().exists()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_paths() {
        let paths = TeamMemoryPaths::new("/project");
        assert_eq!(
            paths.team_dir(),
            PathBuf::from("/project/.smartcode/team-memory")
        );
        assert_eq!(
            paths.shared_memories(),
            PathBuf::from("/project/.smartcode/team-memory/shared")
        );
        assert_eq!(
            paths.personal_dir("alice"),
            PathBuf::from("/project/.smartcode/team-memory/personal/alice")
        );
    }

    #[test]
    fn test_memory_file() {
        let paths = TeamMemoryPaths::new("/project");
        assert_eq!(
            paths.memory_file("m1"),
            PathBuf::from("/project/.smartcode/team-memory/shared/m1.md")
        );
    }
}
