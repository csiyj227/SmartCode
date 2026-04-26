//! SmartCode 数据迁移模块
//!
//! 管理配置和数据文件的版本升级。

pub mod types;
pub mod registry;
pub mod runner;

use std::path::Path;

/// 迁移运行器
///
/// 检测当前数据版本，按顺序执行未完成的迁移。
pub struct MigrationRunner {
    migrations: Vec<Box<dyn types::Migration>>,
    version_file: std::path::PathBuf,
}

impl MigrationRunner {
    /// 创建新的迁移运行器
    pub fn new(config_dir: &Path) -> Self {
        let version_file = config_dir.join("version");
        let migrations = registry::all_migrations();
        Self { migrations, version_file }
    }

    /// 获取当前版本
    pub fn current_version(&self) -> String {
        std::fs::read_to_string(&self.version_file)
            .unwrap_or_else(|_| "0.0.0".to_string())
            .trim()
            .to_string()
    }

    /// 执行所有待处理的迁移
    pub async fn run(&self, config_dir: &Path) -> anyhow::Result<MigrationReport> {
        let current = self.current_version();
        let mut applied = Vec::new();
        let mut errors = Vec::new();

        for migration in &self.migrations {
            if Self::version_gt(migration.version(), &current) {
                match migration.migrate(config_dir) {
                    Ok(()) => {
                        tracing::info!("迁移 {} 完成: {}", migration.version(), migration.description());
                        applied.push(migration.version().to_string());
                    }
                    Err(e) => {
                        tracing::error!("迁移 {} 失败: {}", migration.version(), e);
                        errors.push((migration.version().to_string(), e.to_string()));
                        break; // 停止后续迁移
                    }
                }
            }
        }

        // 更新版本文件
        if let Some(last) = applied.last() {
            if let Some(parent) = self.version_file.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            std::fs::write(&self.version_file, last)?;
        }

        Ok(MigrationReport { applied, errors })
    }

    /// 版本比较
    fn version_gt(a: &str, b: &str) -> bool {
        let parse = |v: &str| -> Vec<u32> {
            v.split('.').filter_map(|s| s.parse().ok()).collect()
        };
        let va = parse(a);
        let vb = parse(b);
        va > vb
    }

    /// 获取待处理的迁移列表
    pub fn pending_migrations(&self) -> Vec<(&str, &str)> {
        let current = self.current_version();
        self.migrations.iter()
            .filter(|m| Self::version_gt(m.version(), &current))
            .map(|m| (m.version(), m.description()))
            .collect()
    }
}

/// 迁移报告
#[derive(Debug)]
pub struct MigrationReport {
    pub applied: Vec<String>,
    pub errors: Vec<(String, String)>,
}

impl MigrationReport {
    pub fn is_success(&self) -> bool { self.errors.is_empty() }
    pub fn applied_count(&self) -> usize { self.applied.len() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_version_gt() {
        assert!(MigrationRunner::version_gt("0.1.0", "0.0.0"));
        assert!(MigrationRunner::version_gt("1.0.0", "0.9.9"));
        assert!(!MigrationRunner::version_gt("0.1.0", "0.1.0"));
        assert!(!MigrationRunner::version_gt("0.0.1", "0.1.0"));
    }

    #[test]
    fn test_migration_runner_new() {
        let tmp = tempfile::TempDir::new().unwrap();
        let runner = MigrationRunner::new(tmp.path());
        assert_eq!(runner.current_version(), "0.0.0");
    }

    #[test]
    fn test_migration_report() {
        let report = MigrationReport { applied: vec!["0.1.0".into()], errors: vec![] };
        assert!(report.is_success());
        assert_eq!(report.applied_count(), 1);
    }

    #[tokio::test]
    async fn test_run_migrations() {
        let tmp = tempfile::TempDir::new().unwrap();
        let runner = MigrationRunner::new(tmp.path());
        let report = runner.run(tmp.path()).await.unwrap();
        assert!(report.is_success());
    }

    #[test]
    fn test_pending_migrations() {
        let tmp = tempfile::TempDir::new().unwrap();
        let runner = MigrationRunner::new(tmp.path());
        let pending = runner.pending_migrations();
        // All migrations are pending since version is 0.0.0
        assert!(!pending.is_empty());
    }
}
